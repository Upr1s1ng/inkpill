//! The two-way pipe between the island and the hooks that agents run (`agent_hook`). Unlike
//! `live`, which only listens, this one answers, so only programs of the same Windows user can
//! open it, none from other computers, and it exists only while an agent is connected in Settings.
//! Questions of scripts (`question`) come in through a second one that is always there.
//!
//! A hook writes one line and is done. For a permission request it stays:
//!
//! ```text
//! hook    {"kind":"ask", ...}
//! island  hold 8000            the card is on screen (or "pass": it isn't)
//! hook    y                    read that in time
//! island  allow | deny | pass | pick 1
//! ```

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, HWND,
    INVALID_HANDLE_VALUE, LPARAM, WPARAM,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    FlushFileBuffers, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PeekNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use super::agents::{Event, Kind, Limits};
use super::question::Question;

/// A request may be 48 KB long before its quotes are escaped.
const MAX_LINE: usize = 512 * 1024;
/// Hooks served at the same time.
const MAX_CLIENTS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The card is up; the agent waits this many milliseconds for a click.
    Hold(u32),
    /// Decide it in the agent.
    Pass,
    Allow,
    Deny,
    /// The button of a script's question.
    Pick(u8),
}

pub enum Msg {
    Event(Event),
    /// A permission request: its number, and where the answer goes.
    Ask(Event, u32, Sender<Answer>),
    Question(Question, u32, Sender<Answer>),
    /// The hook of request `id` is gone: answered in the agent, or (`!heard`) it gave up before
    /// it knew about the card.
    Gone {
        id: u32,
        heard: bool,
    },
    Limits(Limits),
}

/// The Windows account a process runs under, as text. `None` = this process.
pub fn account(pid: Option<u32>) -> Option<String> {
    unsafe {
        let own = windows::Win32::System::Threading::GetCurrentProcess();
        let process = match pid {
            Some(p) => OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p).ok()?,
            None => own,
        };
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        if pid.is_some() {
            let _ = CloseHandle(process);
        }
        opened.ok()?;
        // Aligned for the structure that comes back.
        let mut buf = [0u64; 32];
        let mut n = 0;
        let got = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut _),
            size_of_val(&buf) as u32,
            &mut n,
        );
        let _ = CloseHandle(token);
        got.ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut s).ok()?;
        let out = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as *mut _)));
        out
    }
}

/// Who a pipe is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Door {
    Agents,
    Scripts,
}

/// Each Windows user has their own; off-screen test copies too.
pub fn pipe_name(account: &str, door: Door) -> String {
    let door = match door {
        Door::Agents => "agents",
        Door::Scripts => "ask",
    };
    let test = if std::env::var_os("INKPILL_OFFSCREEN").is_some() {
        "-test"
    } else {
        ""
    };
    format!(r"\\.\pipe\inkpill-{door}{test}-{account}")
}

pub struct AgentFeed {
    rx: Receiver<Msg>,
    stop: Arc<AtomicBool>,
    door: Door,
}

/// What each connection needs.
#[derive(Clone)]
struct Desk {
    door: Door,
    tx: Sender<Msg>,
    hwnd: isize,
    msg: u32,
}

impl Desk {
    fn post(&self, m: Msg) -> bool {
        let ok = self.tx.send(m).is_ok();
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                self.msg,
                WPARAM(0),
                LPARAM(0),
            );
        }
        ok
    }
}

/// Handles are plain numbers and may move between threads.
struct Pipe(HANDLE);
unsafe impl Send for Pipe {}

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            let _ = DisconnectNamedPipe(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

impl Pipe {
    fn open(name: &str, account: &str, first: bool) -> Option<Self> {
        unsafe {
            // Full access for this user and nobody else.
            let mut sd = PSECURITY_DESCRIPTOR::default();
            let rule = HSTRING::from(format!("D:P(A;;GA;;;{account})"));
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &rule,
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .ok()?;
            let sa = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            };
            let mode = if first {
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                PIPE_ACCESS_DUPLEX
            };
            let h = CreateNamedPipeW(
                &HSTRING::from(name),
                mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                256,
                64 * 1024,
                0,
                Some(&sa),
            );
            let _ = LocalFree(Some(HLOCAL(sd.0)));
            (h != INVALID_HANDLE_VALUE).then_some(Self(h))
        }
    }

    fn wait(&self) -> bool {
        unsafe { ConnectNamedPipe(self.0, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED }
    }

    fn line(&self) -> Option<String> {
        let mut data = Vec::new();
        let mut buf = [0u8; 4096];
        while !data.ends_with(b"\n") {
            let mut n = 0u32;
            unsafe { ReadFile(self.0, Some(&mut buf), Some(&mut n), None) }.ok()?;
            data.extend_from_slice(&buf[..n as usize]);
            if n == 0 || data.len() > MAX_LINE {
                return None;
            }
        }
        String::from_utf8(data).ok()
    }

    fn say(&self, a: Answer) -> bool {
        let s = match a {
            Answer::Hold(ms) => format!("hold {ms}\n"),
            Answer::Pass => "pass\n".into(),
            Answer::Allow => "allow\n".into(),
            Answer::Deny => "deny\n".into(),
            Answer::Pick(i) => format!("pick {i}\n"),
        };
        unsafe { WriteFile(self.0, Some(s.as_bytes()), None, None).is_ok() }
    }

    fn skip(&self) -> bool {
        unsafe { ReadFile(self.0, Some(&mut [0u8; 64]), Some(&mut 0), None) }.is_ok()
    }

    /// Bytes waiting to be read; `None` once the other side is gone.
    fn waiting(&self) -> Option<u32> {
        let mut n = 0u32;
        unsafe { PeekNamedPipe(self.0, None, 0, None, Some(&mut n), None) }.ok()?;
        Some(n)
    }
}

fn serve(pipe: Pipe, desk: &Desk) {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let Some(line) = pipe.line() else { return };
    let id = NEXT.fetch_add(1, SeqCst);
    let (tx, rx) = mpsc::channel();
    let msg = if desk.door == Door::Scripts {
        let Some(q) = Question::from_line(&line) else {
            return;
        };
        Msg::Question(q, id, tx)
    } else {
        if let Some(l) = Limits::from_line(&line) {
            desk.post(Msg::Limits(l));
            return;
        }
        let Some(e) = Event::from_line(&line) else {
            return;
        };
        if e.kind != Kind::Ask || e.there {
            desk.post(Msg::Event(e));
            return;
        }
        Msg::Ask(e, id, tx)
    };
    if !desk.post(msg) {
        return;
    }
    let mut heard = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(a @ Answer::Hold(_)) => {
                if !pipe.say(a) {
                    break;
                }
            }
            Ok(a) => {
                if pipe.say(a) {
                    // Returns once the hook has read it.
                    let _ = unsafe { FlushFileBuffers(pipe.0) };
                } else if a != Answer::Pass {
                    break;
                }
                return;
            }
            Err(RecvTimeoutError::Timeout) => match pipe.waiting() {
                Some(0) => {}
                // Taken out, because what is left unread hides that the other side is gone.
                Some(_) => heard |= pipe.skip(),
                None => break,
            },
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
    desk.post(Msg::Gone { id, heard });
}

impl AgentFeed {
    pub fn spawn(hwnd: HWND, msg: u32, door: Door) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let desk = Desk {
            door,
            tx,
            hwnd: hwnd.0 as isize,
            msg,
        };
        let off = stop.clone();
        let _ = std::thread::Builder::new()
            .name("inkpill-agents".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                let Some(account) = account(None) else { return };
                let name = pipe_name(&account, door);
                let busy = Arc::new(AtomicUsize::new(0));
                while !off.load(SeqCst) {
                    let Some(mut pipe) = Pipe::open(&name, &account, true) else {
                        // Somebody holds the name. Try again, for as long as we are wanted.
                        crate::log::warn(&format!("{name} is taken"));
                        std::thread::sleep(Duration::from_secs(10));
                        continue;
                    };
                    while pipe.wait() && !off.load(SeqCst) {
                        // The next one stands ready before this caller is served, so that nobody
                        // finds the door closed.
                        let Some(next) = Pipe::open(&name, &account, false) else {
                            break;
                        };
                        let caller = std::mem::replace(&mut pipe, next);
                        if busy.load(SeqCst) >= MAX_CLIENTS {
                            continue;
                        }
                        busy.fetch_add(1, SeqCst);
                        let (desk, count) = (desk.clone(), busy.clone());
                        let work = std::thread::Builder::new()
                            .name("inkpill-hook".into())
                            .stack_size(256 * 1024)
                            .spawn(move || {
                                serve(caller, &desk);
                                count.fetch_sub(1, SeqCst);
                            });
                        if work.is_err() {
                            busy.fetch_sub(1, SeqCst);
                        }
                    }
                }
            });
        Self { rx, stop, door }
    }

    pub fn drain(&self) -> Vec<Msg> {
        self.rx.try_iter().collect()
    }
}

impl Drop for AgentFeed {
    /// Closes the pipe. The thread sits waiting for a caller, so it gets one.
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        if let Some(a) = account(None) {
            let _ = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(pipe_name(&a, self.door));
        }
    }
}
