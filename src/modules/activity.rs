//! Live activities of the collapsed island besides timers and music: calls, scripts, downloads.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Call,
    /// Progress or status pushed through the live pipe.
    Job,
    Download,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    pub kind: ActivityKind,
    pub label: String,
    /// Right-hand text; empty = time since `since`.
    pub detail: String,
    pub frac: Option<f32>,
    pub since: Instant,
    pub updated: Instant,
}

impl Activity {
    pub fn new(kind: ActivityKind, label: String) -> Self {
        let now = Instant::now();
        Self { kind, label, detail: String::new(), frac: None, since: now, updated: now }
    }
}

/// A script that dies without finishing must not pin its progress to the island for good.
const JOB_STALE: Duration = Duration::from_secs(15 * 60);

/// Everything the shell shows that is not worth its own field in `ShellData`.
#[derive(Default)]
pub struct LiveInfo {
    pub call: Option<Activity>,
    pub job: Option<Activity>,
    pub download: Option<Activity>,
    /// App behind the toast on screen.
    pub toast_app: String,
    pub toast_denied: bool,
    pub monitors: usize,
    pub weather: Option<crate::modules::weather::Report>,
    pub battery_health: Option<f32>,
    /// Shortcuts another app holds, one bit per action (see `hotkeys`).
    pub keys_taken: u16,
    /// Shortcut being recorded in Settings, and why the last try was refused.
    pub key_rec: Option<u8>,
    pub key_note: &'static str,
    /// Text in the Settings search box.
    pub find: String,
    /// Last lines of the log (About page).
    pub log_tail: Vec<String>,
    /// Data sent and received so far, per host (About page).
    pub net: Vec<String>,
}

impl LiveInfo {
    /// The activity for the island's main slot, by priority.
    pub fn main(&self) -> Option<&Activity> {
        self.call.as_ref().or(self.background())
    }

    /// The one that shrinks to a ring beside the music.
    pub fn background(&self) -> Option<&Activity> {
        self.job.as_ref().or(self.download.as_ref())
    }

    pub fn expire(&mut self) {
        if self.job.as_ref().is_some_and(|j| j.updated.elapsed() > JOB_STALE) {
            self.job = None;
        }
    }
}

/// Name to show when `exe` (from the microphone privacy store) is a calling app. Discord is left
/// out: it has its own tab and badge.
pub fn meeting_app(exe: &str) -> Option<&'static str> {
    const APPS: [(&str, &str); 9] = [
        ("zoom", "Zoom"),
        ("ms-teams", "Teams"),
        ("msteams", "Teams"),
        ("teams", "Teams"),
        ("ciscocollabhost", "Webex"),
        ("webexmta", "Webex"),
        ("slack", "Slack"),
        ("skype", "Skype"),
        ("whatsapp", "WhatsApp"),
    ];
    let l = exe.to_lowercase();
    APPS.iter().find(|(k, _)| l.starts_with(k)).map(|a| a.1)
}

/// "12.4 MB"
pub fn fmt_size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..=999 => format!("{bytes} B"),
        1_000..=999_999 => format!("{:.0} KB", b / 1e3),
        1_000_000..=999_999_999 => format!("{:.1} MB", b / 1e6),
        _ => format!("{:.2} GB", b / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_come_first_and_stale_jobs_go() {
        let mut l = LiveInfo { download: Some(Activity::new(ActivityKind::Download, "a.zip".into())), ..Default::default() };
        assert_eq!(l.main().unwrap().kind, ActivityKind::Download);
        l.job = Some(Activity::new(ActivityKind::Job, "Build".into()));
        l.call = Some(Activity::new(ActivityKind::Call, "Zoom".into()));
        assert_eq!(l.main().unwrap().kind, ActivityKind::Call);
        assert_eq!(l.background().unwrap().kind, ActivityKind::Job);
        if let Some(old) = Instant::now().checked_sub(JOB_STALE * 2) {
            l.job.as_mut().unwrap().updated = old;
            l.expire();
            assert!(l.job.is_none());
        }
    }

    #[test]
    fn meeting_apps_and_sizes() {
        assert_eq!(meeting_app("Zoom"), Some("Zoom"));
        assert_eq!(meeting_app("ms-teams"), Some("Teams"));
        assert_eq!(meeting_app("WhatsAppDesktop"), Some("WhatsApp"));
        assert_eq!(meeting_app("Discord"), None);
        assert_eq!(meeting_app("obs64"), None);
        assert_eq!((fmt_size(512), fmt_size(12_400_000)), ("512 B".into(), "12.4 MB".into()));
    }
}
