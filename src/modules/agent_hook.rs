//! `inkpill.exe --hook`: what an agent runs at every step. It passes the news on to the island and
//! ends. It must never hold the agent up: without an island, or with a slow one, it ends within
//! 200 ms, says nothing, and the agent goes on as if it weren't there.
//!
//! `inkpill.exe --statusline`: the status line of Claude Code, which is told the plan's limits.
//! It hands them to the island and runs the status line that was there before.

use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::Duration;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE, HWND,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Console::{
    AttachConsole, FreeConsole, GetConsoleWindow, ATTACH_PARENT_PROCESS,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, IsWindowVisible, GA_ROOTOWNER};

use super::agent_pipe::{account, pipe_name, Door};
use super::agents::{Agent, Event, Kind, Limits};

/// From the start of the process to its end when nobody answers. The rest of the 200 ms is for
/// Windows to start and end it.
const BUDGET_MS: u64 = 140;
/// Past the time the island said the agent may wait.
const MARGIN_MS: u64 = 700;
const MAX_INPUT: u64 = 16 * 1024 * 1024;

/// When to give up, in 100 ns steps since 1601.
static DEADLINE: AtomicU64 = AtomicU64::new(u64::MAX);

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

fn now() -> u64 {
    ticks(unsafe { GetSystemTimeAsFileTime() })
}

/// When a process started, if it can be asked.
fn born(h: HANDLE) -> Option<u64> {
    let (mut c, mut e, mut k, mut u) = Default::default();
    unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) }.ok()?;
    Some(ticks(c))
}

/// Ends this process at once.
pub(super) fn give_up(code: u32) -> ! {
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code);
    }
    std::process::exit(code as i32)
}

pub(super) fn give_up_in(ms: u64) {
    DEADLINE.store(now() + ms * 10_000, SeqCst);
}

/// Ends this process with `code` when its time is up.
pub(super) fn watch_the_clock(code: u32) {
    let _ = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || loop {
            let left = DEADLINE.load(SeqCst).saturating_sub(now()) / 10_000;
            if left == 0 {
                give_up(code);
            }
            // Short steps: the deadline moves.
            std::thread::sleep(Duration::from_millis(left.min(50)));
        });
}

/// The island's pipe, if one of this user's own programs is behind it.
pub(super) fn call(account: &str, door: Door) -> Option<std::fs::File> {
    let name = HSTRING::from(pipe_name(account, door));
    unsafe {
        // The island may learn who we are but not act for us.
        let open = || {
            CreateFileW(
                &name,
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        };
        let h = loop {
            match open() {
                Ok(h) => break h,
                Err(e) if e.code() == windows::Win32::Foundation::ERROR_PIPE_BUSY.to_hresult() => {
                    let _ = WaitNamedPipeW(&name, 20);
                }
                Err(_) => return None,
            }
        };
        let file = std::fs::File::from(OwnedHandle::from_raw_handle(h.0));
        let mut pid = 0;
        GetNamedPipeServerProcessId(h, &mut pid).ok()?;
        (self::account(Some(pid)).as_deref() == Some(account)).then_some(file)
    }
}

/// Runs one hook. Never returns.
pub fn run(agent: Agent) -> ! {
    std::panic::set_hook(Box::new(|_| give_up(0)));
    let start = born(unsafe { GetCurrentProcess() }).unwrap_or_else(now);
    DEADLINE.store(
        (start + BUDGET_MS * 10_000).max(now() + 20 * 10_000),
        SeqCst,
    );
    watch_the_clock(0);
    let _ = work(agent, start);
    give_up(0)
}

fn work(agent: Agent, start: u64) -> Option<()> {
    let mut input = Vec::new();
    std::io::stdin()
        .take(MAX_INPUT)
        .read_to_end(&mut input)
        .ok()?;
    let mut e = Event::from_hook(agent, std::str::from_utf8(&input).ok()?)?;
    drop(input);
    e.stamp = start;
    let mut pipe = call(&account(None)?, Door::Agents)?;
    if e.kind != Kind::Tool {
        // These come at every step, and the island knows the session by then.
        e.pids = family();
        e.win = console_window();
    }
    pipe.write_all(e.to_line().as_bytes()).ok()?;
    if e.kind != Kind::Ask || e.there {
        return None;
    }
    let mut lines = Lines::new(pipe.try_clone().ok()?);
    let hold: u64 = lines.next()?.strip_prefix("hold ")?.parse().ok()?;
    give_up_in(hold + MARGIN_MS);
    pipe.write_all(b"y").ok()?;
    let behaviour = match lines.next()?.as_str() {
        "allow" => r#""allow""#,
        "deny" => r#""deny","message":"The user pressed Deny in Inkpill.""#,
        _ => return None,
    };
    // Not to be cut off half-way.
    give_up_in(3000);
    let mut out = std::io::stdout();
    let _ = out.write_all(format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PermissionRequest","decision":{{"behavior":{behaviour}}}}}}}"#).as_bytes());
    let _ = out.flush();
    None
}

pub(super) struct Lines {
    from: std::fs::File,
    rest: Vec<u8>,
}

impl Lines {
    pub(super) fn new(from: std::fs::File) -> Self {
        Self {
            from,
            rest: Vec::new(),
        }
    }

    pub(super) fn next(&mut self) -> Option<String> {
        loop {
            if let Some(i) = self.rest.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.rest.drain(..=i).collect();
                return String::from_utf8(line).ok().map(|s| s.trim().to_string());
            }
            let mut buf = [0u8; 64];
            let n = self.from.read(&mut buf).ok().filter(|n| *n > 0)?;
            self.rest.extend_from_slice(&buf[..n]);
        }
    }
}

/// Name and start of a running process.
fn who(pid: u32) -> Option<(String, u64)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let named =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let at = born(h);
        let _ = CloseHandle(h);
        named.ok()?;
        Some((String::from_utf16_lossy(&buf[..len as usize]), at?))
    }
}

/// The agent's process and the ones it was started from, up to the desktop.
fn family() -> Vec<u32> {
    let mut parents = std::collections::HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return Vec::new();
        };
        let mut p = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snap, &mut p).is_ok();
        while more {
            parents.insert(p.th32ProcessID, p.th32ParentProcessID);
            more = Process32NextW(snap, &mut p).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    let mut out = Vec::new();
    let mut child = (std::process::id(), u64::MAX);
    while let Some(&pid) = parents.get(&child.0).filter(|p| **p != 0 && out.len() < 10) {
        let Some((path, at)) = who(pid) else { break };
        let exe = path.rsplit('\\').next().unwrap_or("").to_lowercase();
        // A number used again by a newer process is no parent.
        if at > child.1 || exe == "explorer.exe" {
            break;
        }
        child = (pid, at);
        // The shell a hook may have been started through is gone in a moment.
        let shell = [
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "bash.exe",
            "sh.exe",
        ]
        .contains(&exe.as_str());
        if !(out.is_empty() && shell) {
            out.push(pid);
        }
    }
    out
}

/// The window of the terminal the agent runs in. Windows Terminal owns the hidden window of the
/// console inside it.
fn console_window() -> isize {
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return 0;
        }
        let root = GetAncestor(GetConsoleWindow(), GA_ROOTOWNER);
        let _ = FreeConsole();
        if root != HWND::default() && IsWindowVisible(root).as_bool() {
            root.0 as isize
        } else {
            0
        }
    }
}

/// Runs the status line. `inner` is the command it stands in front of, encoded.
pub fn status_line(inner: Option<&str>) -> ! {
    std::panic::set_hook(Box::new(|_| give_up(0)));
    let mut input = Vec::new();
    let _ = std::io::stdin().take(MAX_INPUT).read_to_end(&mut input);
    let limits = std::str::from_utf8(&input)
        .ok()
        .and_then(Limits::from_status);
    let tell = std::thread::spawn(move || {
        if let Some(l) = limits {
            if let Some(mut p) = account(None).and_then(|a| call(&a, Door::Agents)) {
                let _ = p.write_all(l.to_line().as_bytes());
            }
        }
    });
    let code = inner
        .and_then(super::agent_setup::decode)
        .filter(|c| !c.trim().is_empty())
        .and_then(|c| run_theirs(&c, &input));
    for _ in 0..15 {
        if tell.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    give_up(code.unwrap_or(0) as u32)
}

/// Runs a command in the shell this one was run in, with the same input. Its output is ours.
fn run_theirs(cmd: &str, input: &[u8]) -> Option<i32> {
    use std::process::{Command, Stdio};
    let mut run = if std::env::var_os("MSYSTEM").is_some() {
        let mut c = Command::new(git_bash()?);
        c.arg("-c").arg(cmd);
        c
    } else {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-Command", cmd]);
        c
    };
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut child = run
        .stdin(Stdio::piped())
        .creation_flags(NO_WINDOW)
        .spawn()
        .ok()?;
    // Ends with us: Claude Code stops a status line that is still running when it wants a new one.
    unsafe {
        if let Ok(job) = CreateJobObjectW(None, None) {
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let _ = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size_of_val(&info) as u32,
            );
            let _ = AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()));
        }
    }
    let mut to = child.stdin.take()?;
    let copy = input.to_vec();
    std::thread::spawn(move || to.write_all(&copy));
    child.wait().ok()?.code()
}

/// Where Claude Code would find it: the variable it knows, then beside `git` or a tool of its own.
fn git_bash() -> Option<std::path::PathBuf> {
    let set = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(std::path::PathBuf::from);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let near = std::env::split_paths(&path).flat_map(|d| {
        [
            d.join("bash.exe"),
            d.join(r"..\bin\bash.exe"),
            d.join(r"..\..\bin\bash.exe"),
        ]
        .into_iter()
        // The one in System32 belongs to WSL.
        .filter(|p| {
            !p.to_string_lossy().to_lowercase().contains(r"\system32\")
                && !p
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(r"\windowsapps\")
        })
    });
    set.into_iter().chain(near).find(|p| p.is_file())
}
