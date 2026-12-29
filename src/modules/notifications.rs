//! Mirrors Windows toast notifications as peeks (opt-in). Reads the Action Center through
//! `UserNotificationListener`. Its change event needs a packaged app, so a small thread polls
//! while the option is on; nothing is stored and nothing leaves the PC.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{NotificationKinds, ToastNotificationManager, ToastNotificationMode, UserNotification};

const POLL: Duration = Duration::from_millis(1500);
const MAX_LEN: usize = 120;

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
}

/// Windows 11's Do Not Disturb, also when Windows turned it on by itself for a game or a focus
/// session. Windows 10 and the first Windows 11 releases don't report it, so there it reads as off.
/// (`QUNS_QUIET_TIME` is something else: the first hour after someone's first sign-in.)
pub fn do_not_disturb() -> bool {
    ToastNotificationManager::GetDefault()
        .and_then(|m| m.NotificationMode())
        .is_ok_and(|m| m != ToastNotificationMode::Unrestricted)
}

/// One line, no control characters, capped.
fn tidy(s: &str) -> String {
    let one: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let one = one.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > MAX_LEN {
        one.chars().take(MAX_LEN - 1).collect::<String>() + "…"
    } else {
        one
    }
}

/// `list` holds one app name per line (case-insensitive, `#` starts a comment).
pub fn is_muted(list: &str, app: &str) -> bool {
    list.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .any(|l| l.to_lowercase() == app.to_lowercase())
}

fn mute_file() -> std::path::PathBuf {
    crate::config::app_data_dir().join("muted_apps.txt")
}

pub fn mute_app(app: &str) {
    let mut list = std::fs::read_to_string(mute_file()).unwrap_or_default();
    if app.is_empty() || is_muted(&list, app) {
        return;
    }
    if !list.is_empty() && !list.ends_with('\n') {
        list.push('\n');
    }
    list.push_str(app);
    list.push('\n');
    let _ = crate::util::write_atomic(mute_file(), list);
}

fn read(n: &UserNotification) -> windows::core::Result<Toast> {
    let info = n.AppInfo()?;
    let app = info.DisplayInfo()?.DisplayName()?.to_string();
    let binding = n.Notification()?.Visual()?.GetBinding(&HSTRING::from("ToastGeneric"))?;
    let mut texts = Vec::new();
    for t in binding.GetTextElements()? {
        texts.push(tidy(&t.Text()?.to_string()));
    }
    let mut it = texts.into_iter().filter(|t| !t.is_empty());
    let title = it.next().unwrap_or_else(|| app.clone());
    Ok(Toast {
        id: n.Id()?,
        aumid: info.AppUserModelId().map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: it.collect::<Vec<_>>().join(" · "),
        app: tidy(&app),
    })
}

fn list(l: &UserNotificationListener) -> windows::core::Result<Vec<UserNotification>> {
    Ok(l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?.into_iter().collect())
}

/// Opens the app a toast came from.
pub fn open_app(aumid: &str) -> bool {
    !aumid.is_empty()
        && !aumid.contains(['"', '\n'])
        && crate::modules::command::launch(&format!("shell:AppsFolder\\{aumid}"))
}

/// Removes one toast from the Action Center.
pub fn dismiss(id: u32) {
    std::thread::spawn(move || {
        if let Ok(l) = UserNotificationListener::Current() {
            let _ = l.RemoveNotification(id);
        }
    });
}

pub struct ToastFeed {
    rx: Receiver<Toast>,
    on: Arc<AtomicBool>,
    denied: Arc<AtomicBool>,
    thread: std::thread::Thread,
}

impl ToastFeed {
    pub fn spawn(hwnd: HWND, msg: u32, enabled: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let on = Arc::new(AtomicBool::new(enabled));
        let denied = Arc::new(AtomicBool::new(false));
        let (on2, denied2, raw) = (on.clone(), denied.clone(), hwnd.0 as isize);
        let handle = std::thread::Builder::new()
            .name("inkpill-toasts".into())
            .spawn(move || {
                let mut listener: Option<UserNotificationListener> = None;
                let mut seen: Option<HashSet<u32>> = None;
                loop {
                    if !on2.load(Ordering::Relaxed) {
                        (listener, seen) = (None, None);
                        // Costs nothing while the option is off.
                        std::thread::park();
                        continue;
                    }
                    if listener.is_none() {
                        listener = UserNotificationListener::Current().ok().filter(|l| {
                            l.RequestAccessAsync().and_then(|o| o.join()).ok()
                                == Some(UserNotificationListenerAccessStatus::Allowed)
                        });
                        denied2.store(listener.is_none(), Ordering::Relaxed);
                        if listener.is_none() {
                            crate::log::warn("notification access was not granted");
                            std::thread::park_timeout(Duration::from_secs(60));
                            continue;
                        }
                    }
                    if let Some(Ok(all)) = listener.as_ref().map(list) {
                        let ids: HashSet<u32> = all.iter().filter_map(|n| n.Id().ok()).collect();
                        // Whatever was already in the Action Center when we started is old news.
                        if let Some(old) = &seen {
                            let mute = std::fs::read_to_string(mute_file()).unwrap_or_default();
                            let mut any = false;
                            for n in all.iter().filter(|n| n.Id().is_ok_and(|i| !old.contains(&i))) {
                                if let Ok(t) = read(n) {
                                    if !is_muted(&mute, &t.app) {
                                        any |= tx.send(t).is_ok();
                                    }
                                }
                            }
                            if any {
                                unsafe {
                                    let _ = PostMessageW(Some(HWND(raw as *mut _)), msg, WPARAM(0), LPARAM(0));
                                }
                            }
                        }
                        seen = Some(ids);
                    }
                    std::thread::park_timeout(POLL);
                }
            })
            .expect("spawn toast thread");
        Self { rx, on, denied, thread: handle.thread().clone() }
    }

    pub fn set_enabled(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
        self.thread.unpark();
    }

    pub fn denied(&self) -> bool {
        self.denied.load(Ordering::Relaxed)
    }

    pub fn drain(&self) -> Vec<Toast> {
        self.rx.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_list_matches_whole_names() {
        let l = "# quiet\nSlack\n  WhatsApp  \n";
        assert!(is_muted(l, "slack"));
        assert!(is_muted(l, "WhatsApp"));
        assert!(!is_muted(l, "Slack Beta"));
        assert!(!is_muted("", "Slack"));
    }

    #[test]
    fn text_is_single_line_and_capped() {
        assert_eq!(tidy("a\r\n b\tc"), "a b c");
        assert_eq!(tidy(&"é".repeat(400)).chars().count(), MAX_LEN);
    }

    /// `cargo test toast_live -- --ignored --nocapture`: only counts, never prints contents.
    #[test]
    #[ignore]
    fn toast_live() {
        let l = UserNotificationListener::Current().expect("listener");
        println!("access: {:?}", l.GetAccessStatus());
        let all = list(&l).expect("list");
        let ok = all.iter().filter(|n| read(n).is_ok()).count();
        println!("{} toasts, {} readable", all.len(), ok);
    }
}
