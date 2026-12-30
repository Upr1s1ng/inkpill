//! Live activities of the collapsed island besides timers and music: calls, scripts, downloads.

use std::time::{Duration, Instant};

use crate::modules::agents::{AgentsView, Show};
use crate::modules::media::MediaSnapshot;
use crate::modules::stopwatch::Stopwatch;
use crate::modules::timer::{live_timer, TimerState};

/// What can take the closed island.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Live {
    /// AI agents (see `agents`).
    Agent,
    Call,
    Timer,
    /// Something in the calendar is about to start.
    Meeting,
    Music,
    Job,
    Download,
    Stopwatch,
}

/// A countdown this close to its end (seconds) goes before music.
const ENDING: f64 = 60.0;

/// What is going on right now.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Running {
    pub call: bool,
    /// Seconds left on the running countdown.
    pub timer: Option<f64>,
    /// Minutes until the next meeting, when it is close.
    pub meeting: Option<i64>,
    pub music: bool,
    pub job: bool,
    pub download: bool,
    pub stopwatch: bool,
    /// What the agents have to say, unless it is only worth a dot.
    pub agent: Option<Show>,
}

impl Running {
    pub fn now(live: &LiveInfo, media: &MediaSnapshot, timer: &TimerState, quick: &TimerState, sw: &Stopwatch) -> Self {
        Self {
            call: live.call.is_some(),
            timer: live_timer(timer, quick).map(|t| t.remaining_secs),
            meeting: live.meeting.as_ref().map(|m| m.0),
            music: media.is_playing && media.has_track(),
            job: live.job.is_some(),
            download: live.download.is_some(),
            stopwatch: sw.running,
            agent: live.agents.summary.as_ref().filter(|s| s.loud).map(|s| s.show),
        }
    }

    /// Most important first.
    fn ranked(&self) -> impl Iterator<Item = Live> {
        let ending = self.timer.is_some_and(|s| s <= ENDING);
        [
            // Somebody waits for the user.
            (Live::Agent, self.agent == Some(Show::Needs)),
            (Live::Call, self.call),
            (Live::Timer, ending),
            (Live::Meeting, self.meeting.is_some_and(|m| m <= 1)),
            (Live::Music, self.music),
            (Live::Agent, self.agent.is_some_and(|s| s != Show::Needs)),
            (Live::Meeting, self.meeting.is_some_and(|m| m > 1)),
            (Live::Job, self.job),
            (Live::Download, self.download),
            (Live::Timer, self.timer.is_some() && !ending),
            (Live::Stopwatch, self.stopwatch),
        ]
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(l, _)| l)
    }
}

/// Who has the closed island, and who sits in the bubble beside it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stage {
    pub main: Option<Live>,
    pub side: Option<Live>,
}

/// The two most important activities. `swap` is the user's click on the bubble, `(over, chosen)`:
/// `chosen` stays in front for as long as `over` is what would otherwise be there.
pub fn stage(r: &Running, swap: Option<(Live, Live)>) -> Stage {
    let mut it = r.ranked();
    let (main, side) = (it.next(), it.next());
    if let Some((over, chosen)) = swap {
        if main == Some(over) && over != chosen && r.ranked().any(|l| l == chosen) {
            return Stage { main: Some(chosen), side: main };
        }
    }
    Stage { main, side }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Call,
    /// Progress or status pushed through the live pipe.
    Job,
    Download,
    Meeting,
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

/// The question a script asks, as it is on screen.
#[derive(Debug, Clone)]
pub struct Card {
    pub id: u32,
    pub rows: Vec<String>,
    pub buttons: Vec<String>,
    pub shown: Instant,
    /// Questions waiting behind this one.
    pub more: usize,
}

/// Everything the shell shows that is not worth its own field in `ShellData`.
#[derive(Default)]
pub struct LiveInfo {
    pub call: Option<Activity>,
    pub job: Option<Activity>,
    pub download: Option<Activity>,
    /// Mirrored Windows notifications.
    pub toasts: crate::modules::notifications::History,
    pub toast_denied: bool,
    /// The notification whose code was copied last.
    pub copied: Option<u32>,
    /// Quick controls of the Controls tab.
    pub quick: crate::modules::quick::Quick,
    pub monitors: usize,
    pub weather: Option<crate::modules::weather::Report>,
    /// Next meeting and when, for its slot on the closed island.
    pub next_event: Option<(String, String)>,
    /// Minutes until a meeting that is about to start.
    pub meeting: Option<(i64, Activity)>,
    /// What is left of today, and how the linked calendar is doing.
    pub day: crate::modules::agenda::Day,
    pub calendar: crate::modules::agenda::LinkStatus,
    /// The file whose actions are open on the shelf, whether one is running, and how the last went.
    pub shelf_menu: Option<String>,
    /// Step of the setup in the Settings window, 1-3; 0 = it isn't running.
    pub setup: u8,
    pub shelf_busy: bool,
    pub shelf_note: &'static str,
    /// The page that is up for the phone.
    pub phone: Option<crate::modules::phone::View>,
    /// What the search box found.
    pub finder: crate::modules::finder::List,
    /// Why the last pasted text was no calendar link.
    pub calendar_note: &'static str,
    /// Slot being changed in Settings: 0 left, 1 centre, 2 right.
    pub slot_edit: u8,
    pub battery_health: Option<f32>,
    /// Shortcuts another app holds, one bit per action (see `hotkeys`).
    pub keys_taken: u16,
    /// Shortcut being recorded in Settings, and why the last try was refused.
    pub key_rec: Option<u8>,
    pub key_note: &'static str,
    pub agents: AgentsView,
    /// The question of a script that is on screen.
    pub question: Option<Card>,
    /// Text in the Settings search box.
    pub find: String,
    /// Last lines of the log (About page).
    pub log_tail: Vec<String>,
    /// Data sent and received so far, per host (About page).
    pub net: Vec<String>,
}

impl LiveInfo {
    /// The call, job or download behind `l`.
    pub fn activity(&self, l: Live) -> Option<&Activity> {
        match l {
            Live::Call => self.call.as_ref(),
            Live::Meeting => self.meeting.as_ref().map(|m| &m.1),
            Live::Job => self.job.as_ref(),
            Live::Download => self.download.as_ref(),
            _ => None,
        }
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
    fn the_two_most_important_things_show() {
        let all = Running { call: true, timer: Some(600.0), music: true, job: true, download: true, stopwatch: true, agent: None, meeting: None };
        let two = |r: Running| {
            let s = stage(&r, None);
            (s.main, s.side)
        };
        assert_eq!(two(Running::default()), (None, None));
        assert_eq!(two(all), (Some(Live::Call), Some(Live::Music)));
        let r = Running { call: false, ..all };
        assert_eq!(two(r), (Some(Live::Music), Some(Live::Job)));
        assert_eq!(two(Running { timer: Some(59.0), ..r }), (Some(Live::Timer), Some(Live::Music)));
        let r = Running { music: false, ..r };
        assert_eq!(two(r), (Some(Live::Job), Some(Live::Download)));
        let r = Running { job: false, download: false, ..r };
        assert_eq!(two(r), (Some(Live::Timer), Some(Live::Stopwatch)));
        assert_eq!(two(Running { timer: None, ..r }), (Some(Live::Stopwatch), None));
        // A meeting shows beside the music, and in front of it in the last minute.
        let r = Running { call: false, meeting: Some(5), ..all };
        assert_eq!(two(r), (Some(Live::Music), Some(Live::Meeting)));
        assert_eq!(two(Running { meeting: Some(1), ..r }), (Some(Live::Meeting), Some(Live::Music)));
        // An agent that needs you goes before everything, its other news after music.
        assert_eq!(two(Running { agent: Some(Show::Needs), ..all }), (Some(Live::Agent), Some(Live::Call)));
        assert_eq!(two(Running { agent: Some(Show::Done), call: false, ..all }), (Some(Live::Music), Some(Live::Agent)));
    }

    #[test]
    fn a_swap_lasts_until_something_more_important_happens() {
        let r = Running { music: true, timer: Some(600.0), ..Default::default() };
        let swap = Some((Live::Music, Live::Timer));
        assert_eq!(stage(&r, swap), Stage { main: Some(Live::Timer), side: Some(Live::Music) });
        // A call comes in: it takes the island, whatever was chosen before.
        let c = Running { call: true, ..r };
        assert_eq!(stage(&c, swap).main, Some(Live::Call));
        // The chosen one ended.
        assert_eq!(stage(&Running { timer: None, ..r }, swap), Stage { main: Some(Live::Music), side: None });
        // Two countdown ranks never put the timer in both places.
        let e = Running { timer: Some(10.0), ..r };
        assert_eq!(stage(&e, swap), Stage { main: Some(Live::Timer), side: Some(Live::Music) });
    }

    #[test]
    fn stale_jobs_go() {
        let mut l = LiveInfo { job: Some(Activity::new(ActivityKind::Job, "Build".into())), ..Default::default() };
        l.expire();
        assert!(l.activity(Live::Job).is_some());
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
