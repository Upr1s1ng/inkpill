//! AI coding agents (Claude Code, Codex): what their hooks report and what the island makes of it.
//! Nothing here touches Windows: `agent_hook` is the program the agent runs, `agent_pipe` listens
//! to it and `agent_setup` edits the agent's settings.

use std::time::{Duration, Instant};

use crate::json_mini::{escape_str, parse, JsonVal};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Agent {
    #[default]
    Claude,
    Codex,
}

impl Agent {
    pub const ALL: [Agent; 2] = [Agent::Claude, Agent::Codex];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// Its name on the command line (`inkpill.exe --hook codex`).
    pub fn key(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The user sent something: work begins.
    Prompt,
    /// A tool finished, so whatever it waited for is settled.
    Tool,
    /// It asks for permission.
    Ask,
    /// It waits for the user in some other way.
    Notice,
    Stop,
    Failed,
    Interrupt,
    End,
}

impl Kind {
    const ALL: [(Kind, &'static str); 8] = [
        (Kind::Prompt, "prompt"),
        (Kind::Tool, "tool"),
        (Kind::Ask, "ask"),
        (Kind::Notice, "notice"),
        (Kind::Stop, "stop"),
        (Kind::Failed, "failed"),
        (Kind::Interrupt, "interrupt"),
        (Kind::End, "end"),
    ];
}

/// Longest request the card shows. Anything longer is left to the agent's own prompt, because a
/// shortened one must never be allowed from here.
pub const MAX_ASK: usize = 48 * 1024;

/// One hook call, cut down to what the island needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub agent: Agent,
    pub kind: Kind,
    pub session: String,
    /// When the hook program started (100 ns steps). Hooks that run in the background may arrive
    /// out of order.
    pub stamp: u64,
    pub project: String,
    pub tool: String,
    /// What is asked, or why it failed.
    pub text: String,
    /// Sent by a subagent.
    pub sub: bool,
    /// Stopped, but its own helpers are still at it.
    pub busy: bool,
    /// Has to be answered in the agent itself (a question, a plan, or too long to show).
    pub there: bool,
    /// The agent's process first, then its parents.
    pub pids: Vec<u32>,
    /// The window it runs in, if the hook could tell.
    pub win: isize,
}

impl Default for Event {
    fn default() -> Self {
        Self {
            agent: Agent::Claude,
            kind: Kind::Tool,
            session: String::new(),
            stamp: 0,
            project: String::new(),
            tool: String::new(),
            text: String::new(),
            sub: false,
            busy: false,
            there: false,
            pids: Vec::new(),
            win: 0,
        }
    }
}

fn text_of(v: &JsonVal, key: &str) -> String {
    v.as_obj()
        .and_then(|o| o.get(key))
        .and_then(JsonVal::as_str)
        .unwrap_or_default()
        .to_string()
}

fn flag_of(v: &JsonVal, key: &str) -> bool {
    v.as_obj()
        .and_then(|o| o.get(key))
        .and_then(JsonVal::as_bool)
        == Some(true)
}

fn cut(s: String, max: usize) -> String {
    if s.len() <= max {
        s
    } else {
        s.chars().take(max / 4).collect()
    }
}

impl Event {
    /// From the JSON an agent gives its hooks. `None` for events the island has no use for.
    pub fn from_hook(agent: Agent, json: &str) -> Option<Self> {
        let v = parse(json.trim_start_matches('\u{feff}')).ok()?;
        let tool = text_of(&v, "tool_name");
        let kind = match text_of(&v, "hook_event_name").as_str() {
            "UserPromptSubmit" => Kind::Prompt,
            "PostToolUse" | "PostToolUseFailure" => Kind::Tool,
            "PermissionRequest" => Kind::Ask,
            "Notification" => Kind::Notice,
            "Stop" => Kind::Stop,
            "StopFailure" => Kind::Failed,
            "Interrupt" => Kind::Interrupt,
            "SessionEnd" => Kind::End,
            _ => return None,
        };
        let session = text_of(&v, "session_id");
        if session.is_empty() {
            return None;
        }
        let cwd = text_of(&v, "cwd");
        let project = cwd
            .trim_end_matches(['\\', '/'])
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or_default()
            .to_string();
        let mut e = Self {
            agent,
            kind,
            session: cut(session, 200),
            project: cut(project, 200),
            tool: cut(tool, 200),
            ..Default::default()
        };
        e.sub = !text_of(&v, "agent_id").is_empty();
        match kind {
            Kind::Ask => {
                // These two want an answer in words, not a yes or no.
                e.there = matches!(e.tool.as_str(), "AskUserQuestion" | "ExitPlanMode");
                if !e.there {
                    e.text = describe(
                        v.as_obj()?.get("tool_input").unwrap_or(&JsonVal::Null),
                        &cwd,
                    );
                    if e.text.len() > MAX_ASK {
                        (e.there, e.text) = (true, String::new());
                    }
                }
            }
            Kind::Stop => e.busy = helpers_running(&v),
            Kind::Failed => e.text = cut(text_of(&v, "error"), 200),
            _ => {}
        }
        Some(e)
    }

    /// One line for the pipe.
    pub fn to_line(&self) -> String {
        let kind = Kind::ALL
            .iter()
            .find(|k| k.0 == self.kind)
            .map_or("", |k| k.1);
        let pids: Vec<String> = self.pids.iter().map(u32::to_string).collect();
        format!(
            "{{\"agent\":\"{}\",\"kind\":\"{kind}\",\"session\":{},\"stamp\":\"{}\",\"project\":{},\"tool\":{},\"text\":{},\"sub\":{},\"busy\":{},\"there\":{},\"pids\":[{}],\"win\":{}}}\n",
            self.agent.key(),
            escape_str(&self.session),
            self.stamp,
            escape_str(&self.project),
            escape_str(&self.tool),
            escape_str(&self.text),
            self.sub,
            self.busy,
            self.there,
            pids.join(","),
            self.win
        )
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let v = parse(line.trim()).ok()?;
        let kind = text_of(&v, "kind");
        let pids = match v.as_obj()?.get("pids") {
            Some(JsonVal::Arr(a)) => a
                .iter()
                .filter_map(JsonVal::as_f64)
                .map(|n| n as u32)
                .take(16)
                .collect(),
            _ => Vec::new(),
        };
        let e = Self {
            agent: Agent::from_key(&text_of(&v, "agent"))?,
            kind: Kind::ALL.iter().find(|k| k.1 == kind)?.0,
            session: text_of(&v, "session"),
            stamp: text_of(&v, "stamp").parse().ok()?,
            project: text_of(&v, "project"),
            tool: text_of(&v, "tool"),
            text: text_of(&v, "text"),
            sub: flag_of(&v, "sub"),
            busy: flag_of(&v, "busy"),
            there: flag_of(&v, "there"),
            pids,
            win: v
                .as_obj()?
                .get("win")
                .and_then(JsonVal::as_f64)
                .unwrap_or(0.0) as isize,
        };
        (!e.session.is_empty()).then_some(e)
    }
}

/// Subagents and the like keep working after the main agent stopped. A dev server left running in
/// a shell does not count as work.
fn helpers_running(v: &JsonVal) -> bool {
    let Some(JsonVal::Arr(tasks)) = v.as_obj().and_then(|o| o.get("background_tasks")) else {
        return false;
    };
    tasks.iter().any(|t| {
        let ended = matches!(
            text_of(t, "status").as_str(),
            "completed" | "failed" | "killed" | "stopped"
        );
        !ended
            && matches!(
                text_of(t, "type").as_str(),
                "subagent" | "workflow" | "teammate" | "cloud session"
            )
    })
}

/// Everything a tool was given, the part that matters first. Nothing is left out.
fn describe(input: &JsonVal, cwd: &str) -> String {
    let mut out = String::new();
    let whole = |v: &JsonVal| match v {
        JsonVal::Str(s) => s.clone(),
        v => crate::json_mini::to_string_pretty(v).trim_end().to_string(),
    };
    match input {
        JsonVal::Obj(map) => {
            let lead = [
                "command",
                "file_path",
                "notebook_path",
                "path",
                "url",
                "query",
            ]
            .into_iter()
            .find(|k| map.contains_key(*k));
            if let Some(v) = lead.and_then(|k| map.get(k)) {
                out.push_str(&whole(v));
            }
            for (k, v) in map.iter().filter(|(k, _)| Some(k.as_str()) != lead) {
                let v = whole(v);
                let gap = if v.contains('\n') { "\n" } else { " " };
                out.push_str(&format!(
                    "{}{k}:{gap}{v}",
                    if out.is_empty() { "" } else { "\n" }
                ));
            }
        }
        JsonVal::Null => {}
        v => out = whole(v),
    }
    if !cwd.is_empty() {
        out.push_str(&format!(
            "{}folder: {cwd}",
            if out.is_empty() { "" } else { "\n" }
        ));
    }
    out
}

/// Text as it really is: characters that are invisible, or that make text read differently from
/// what it is, are spelled out.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' if it.peek() == Some(&'\n') => {}
            '\n' => out.push('\n'),
            '\t' => out.push_str("    "),
            c if c.is_control() || odd(c) => out.push_str(&format!("<U+{:04X}>", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Direction marks, zero-width and look-alike blank characters, and letters written from right to
/// left, which change the order of everything around them.
fn odd(c: char) -> bool {
    matches!(c as u32,
        0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF |
        0xA0 | 0xAD | 0x34F | 0x115F | 0x1160 | 0x1680 | 0x17B4 | 0x17B5 | 0x180B..=0x180F
        | 0x2000..=0x200F | 0x2028..=0x202F | 0x205F..=0x206F | 0x2800 | 0x3000 | 0x3164
        | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFFB | 0xE0000..=0xE0FFF)
}

/// Breaks text into rows no wider than `max`, at a space where there is one. Loses nothing but
/// that space.
pub fn wrap(text: &str, max: f32, width: impl Fn(char) -> f32) -> Vec<String> {
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let mut row = String::new();
        let mut w = 0.0;
        for c in line.chars() {
            let cw = width(c);
            if w + cw > max && !row.is_empty() {
                // Only a break near the end keeps the rows full.
                let at = row.rfind(' ').filter(|i| *i * 3 > row.len() * 2);
                let rest = at.map(|i| row.split_off(i)).unwrap_or_default();
                rows.push(std::mem::take(&mut row));
                row = rest.trim_start_matches(' ').to_string();
                w = row.chars().map(&width).sum();
            }
            row.push(c);
            w += cw;
        }
        rows.push(row);
    }
    rows
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Working,
    Waiting { tool: String },
    Done,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct Session {
    pub agent: Agent,
    pub id: String,
    pub project: String,
    pub state: State,
    since: Instant,
    seen: Instant,
    stamp: u64,
    /// The user looked at it, so it stops calling.
    calm: bool,
    pub pids: Vec<u32>,
    pub win: isize,
}

const DONE_FOR: Duration = Duration::from_secs(6);
const FAILED_FOR: Duration = Duration::from_secs(20);
/// After this it still says that it needs you, but quietly.
const LOUD_FOR: Duration = Duration::from_secs(120);
/// Work without a word for this long: the agent is probably gone.
const LOST: Duration = Duration::from_secs(3 * 3600);
const MAX_SESSIONS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    Needs,
    Failed,
    Done,
    Working,
}

/// What the closed island says about all sessions together.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub show: Show,
    /// Sessions in that state.
    pub count: usize,
    /// Wide on the island rather than a dot.
    pub loud: bool,
    pub label: String,
    pub detail: &'static str,
}

#[derive(Default)]
pub struct Tracker {
    pub sessions: Vec<Session>,
}

impl Tracker {
    /// Takes in one report.
    pub fn apply(&mut self, e: &Event, now: Instant) {
        let i = self
            .sessions
            .iter()
            .position(|s| s.agent == e.agent && s.id == e.session);
        if matches!(e.kind, Kind::End | Kind::Interrupt) {
            if let Some(i) = i.filter(|i| self.sessions[*i].stamp <= e.stamp) {
                self.sessions.remove(i);
            }
            return;
        }
        let i = i.unwrap_or_else(|| {
            if self.sessions.len() >= MAX_SESSIONS {
                self.sessions.remove(0);
            }
            self.sessions.push(Session {
                agent: e.agent,
                id: e.session.clone(),
                project: String::new(),
                state: State::Working,
                since: now,
                seen: now,
                stamp: 0,
                calm: false,
                pids: Vec::new(),
                win: 0,
            });
            self.sessions.len() - 1
        });
        let s = &mut self.sessions[i];
        if e.stamp < s.stamp {
            return;
        }
        s.seen = now;
        if !e.project.is_empty() {
            s.project = e.project.clone();
        }
        if !e.pids.is_empty() {
            (s.pids, s.win) = (e.pids.clone(), e.win);
        }
        let next = match e.kind {
            Kind::Prompt => State::Working,
            Kind::Tool => match &s.state {
                // Tools run side by side: one that ends says nothing about the one that waits.
                State::Waiting { tool }
                    if *tool != e.tool && now.duration_since(s.since) < Duration::from_secs(5) =>
                {
                    return
                }
                // A helper left running after the answer.
                State::Done | State::Failed(_) if e.sub => return,
                _ => State::Working,
            },
            Kind::Ask => State::Waiting {
                tool: e.tool.clone(),
            },
            Kind::Notice if matches!(s.state, State::Waiting { .. }) => return,
            Kind::Notice => State::Waiting {
                tool: String::new(),
            },
            Kind::Stop if e.busy => State::Working,
            Kind::Stop => State::Done,
            Kind::Failed => State::Failed(e.text.clone()),
            Kind::Interrupt | Kind::End => return,
        };
        if next != s.state || matches!(e.kind, Kind::Ask | Kind::Prompt | Kind::Stop) {
            (s.state, s.since, s.calm) = (next, now, false);
        }
        s.stamp = e.stamp;
    }

    /// The request was settled, here or in the agent's own window.
    pub fn answered(&mut self, agent: Agent, id: &str, now: Instant) {
        if let Some(s) = self
            .sessions
            .iter_mut()
            .find(|s| s.agent == agent && s.id == id)
        {
            if matches!(s.state, State::Waiting { .. }) {
                (s.state, s.since) = (State::Working, now);
            }
        }
    }

    /// Forgets sessions whose program has ended and ones that went silent.
    pub fn prune(&mut self, now: Instant, alive: impl Fn(&Session) -> bool) {
        self.sessions
            .retain(|s| alive(s) && now.duration_since(s.seen) < LOST);
    }

    /// The session a click should lead to: the one that has waited longest, else the latest news.
    pub fn foremost(&self, now: Instant) -> Option<usize> {
        let show = self.summary(now)?.show;
        let of = |s: &&(usize, &Session)| shown(s.1, now) == Some(show);
        let all: Vec<(usize, &Session)> = self.sessions.iter().enumerate().collect();
        if show == Show::Needs {
            all.iter()
                .filter(of)
                .min_by_key(|s| (s.1.calm, s.1.since))
                .map(|s| s.0)
        } else {
            all.iter().filter(of).max_by_key(|s| s.1.since).map(|s| s.0)
        }
    }

    pub fn calm(&mut self, i: usize) {
        if let Some(s) = self.sessions.get_mut(i) {
            s.calm = true;
        }
    }

    pub fn summary(&self, now: Instant) -> Option<Summary> {
        let of = |w: Show| {
            self.sessions
                .iter()
                .filter(move |s| shown(s, now) == Some(w))
        };
        let show = [Show::Needs, Show::Failed, Show::Done, Show::Working]
            .into_iter()
            .find(|w| of(*w).next().is_some())?;
        let count = of(show).count();
        let first = of(show).next()?;
        let loud = match show {
            Show::Needs => of(show).any(|s| !s.calm && now.duration_since(s.since) < LOUD_FOR),
            Show::Working => false,
            _ => true,
        };
        let label = match count {
            1 if !first.project.is_empty() => first.project.clone(),
            1 => first.agent.name().to_string(),
            n => format!("{n} agents"),
        };
        let detail = match (show, &first.state) {
            (Show::Needs, _) if count > 1 => "need you",
            (Show::Needs, State::Waiting { tool }) if tool == "ExitPlanMode" => "plan ready",
            (Show::Needs, State::Waiting { tool }) if tool == "AskUserQuestion" => "has a question",
            (Show::Needs, _) => "needs you",
            (Show::Done, _) => "done",
            (Show::Failed, State::Failed(e)) if e == "rate_limit" => "limit reached",
            (Show::Failed, _) => "stopped",
            _ => "working",
        };
        Some(Summary {
            show,
            count,
            loud,
            label,
            detail,
        })
    }
}

fn shown(s: &Session, now: Instant) -> Option<Show> {
    let age = now.duration_since(s.since);
    match s.state {
        State::Working => Some(Show::Working),
        State::Waiting { .. } => Some(Show::Needs),
        State::Done | State::Failed(_) if s.calm => None,
        State::Done => (age < DONE_FOR).then_some(Show::Done),
        State::Failed(_) => (age < FAILED_FOR).then_some(Show::Failed),
    }
}

/// One of the subscription's limits: percent used, and when it starts again (unix seconds).
pub type Limit = Option<(f32, u64)>;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Limits {
    pub five_hour: Limit,
    pub seven_day: Limit,
}

impl Limits {
    /// From the JSON a status line gets. Only on subscriptions, and only after the first answer.
    pub fn from_status(json: &str) -> Option<Self> {
        let v = parse(json.trim_start_matches('\u{feff}')).ok()?;
        let all = v.as_obj()?.get("rate_limits")?.as_obj()?;
        let one = |k: &str| {
            let w = all.get(k)?.as_obj()?;
            let used = w.get("used_percentage")?.as_f64()?;
            let resets = w.get("resets_at").and_then(JsonVal::as_f64).unwrap_or(0.0);
            Some((used.clamp(0.0, 100.0) as f32, resets.max(0.0) as u64))
        };
        let l = Self {
            five_hour: one("five_hour"),
            seven_day: one("seven_day"),
        };
        (l != Self::default()).then_some(l)
    }

    pub fn to_line(self) -> String {
        let one = |l: Limit| l.map_or("-".to_string(), |(p, r)| format!("{p}@{r}"));
        format!("limits {} {}\n", one(self.five_hour), one(self.seven_day))
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let mut it = line.trim().strip_prefix("limits ")?.split(' ').map(|w| {
            let (p, r) = w.split_once('@')?;
            Some((
                p.parse::<f32>()
                    .ok()
                    .filter(|p| p.is_finite())?
                    .clamp(0.0, 100.0),
                r.parse().ok()?,
            ))
        });
        Some(Self {
            five_hour: it.next()?,
            seven_day: it.next()?,
        })
    }

    /// Without the windows that have started again since.
    pub fn at(self, unix: u64) -> Self {
        let live = |l: Limit| l.filter(|(_, r)| *r == 0 || *r > unix);
        Self {
            five_hour: live(self.five_hour),
            seven_day: live(self.seven_day),
        }
    }
}

/// How long the agent waits for a click on the island, by `Pick::AgentHold`.
pub const HOLD_SECS: [u32; 5] = [8, 0, 5, 15, 30];
/// Clicks this soon after a request appeared were meant for something else.
pub const ASK_GUARD: Duration = Duration::from_millis(400);

/// The permission card on screen.
#[derive(Debug, Clone)]
pub struct Ask {
    pub id: u32,
    pub agent: Agent,
    pub project: String,
    pub tool: String,
    pub rows: Vec<String>,
    /// First row shown.
    pub top: usize,
    pub shown: Instant,
    pub until: Instant,
    pub hold: Duration,
    /// Requests waiting behind this one.
    pub more: usize,
}

/// Is an agent set up to report to this copy?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    /// The agent isn't on this PC.
    #[default]
    Missing,
    Off,
    On,
    /// Our entries are there but incomplete, or lead to another place.
    Broken,
    /// Its settings can't be read, so they are left alone.
    Unreadable,
}

/// A change to an agent's settings, shown before it is made.
#[derive(Debug, Clone, Default)]
pub struct Preview {
    pub agent: Agent,
    pub limits: bool,
    pub file: String,
    pub backup: String,
    /// What is added, line by line.
    pub rows: Vec<String>,
    pub note: &'static str,
}

/// All of it, for the shell.
#[derive(Debug, Clone, Default)]
pub struct AgentsView {
    pub summary: Option<Summary>,
    pub ask: Option<Ask>,
    pub limits: Limits,
    /// By `Agent`.
    pub links: [Link; 2],
    pub limits_link: Link,
    pub preview: Option<Preview>,
    /// Why the last change didn't happen.
    pub error: String,
}

impl AgentsView {
    pub fn needs_you(&self) -> bool {
        self.summary.as_ref().is_some_and(|s| s.show == Show::Needs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: Kind, stamp: u64) -> Event {
        Event {
            kind,
            stamp,
            session: "s".into(),
            project: "demo".into(),
            tool: "Bash".into(),
            ..Default::default()
        }
    }

    fn show(t: &Tracker, now: Instant) -> Option<(Show, bool)> {
        t.summary(now).map(|s| (s.show, s.loud))
    }

    #[test]
    fn a_session_from_start_to_end() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut t = Tracker::default();
        assert_eq!(show(&t, t0), None);
        t.apply(&ev(Kind::Prompt, 1), t0);
        assert_eq!(show(&t, t0), Some((Show::Working, false)));
        t.apply(&ev(Kind::Ask, 2), at(1));
        assert_eq!(show(&t, at(2)), Some((Show::Needs, true)));
        assert_eq!(
            show(&t, at(200)),
            Some((Show::Needs, false)),
            "quieter after two minutes"
        );
        t.apply(&ev(Kind::Tool, 3), at(3));
        assert_eq!(show(&t, at(3)), Some((Show::Working, false)));
        t.apply(&ev(Kind::Stop, 4), at(4));
        assert_eq!(show(&t, at(5)), Some((Show::Done, true)));
        assert_eq!(show(&t, at(11)), None);
        t.apply(
            &Event {
                text: "rate_limit".into(),
                ..ev(Kind::Failed, 5)
            },
            at(20),
        );
        assert_eq!(t.summary(at(21)).unwrap().detail, "limit reached");
        t.apply(&ev(Kind::End, 6), at(22));
        assert!(t.sessions.is_empty());
    }

    #[test]
    fn late_reports_change_nothing() {
        let t0 = Instant::now();
        let mut t = Tracker::default();
        t.apply(&ev(Kind::Stop, 10), t0);
        t.apply(&ev(Kind::Tool, 9), t0);
        assert_eq!(show(&t, t0), Some((Show::Done, true)));
        // A helper that ends after the answer does not reopen the session, the main agent does.
        t.apply(
            &Event {
                sub: true,
                ..ev(Kind::Tool, 11)
            },
            t0,
        );
        assert_eq!(show(&t, t0), Some((Show::Done, true)));
        t.apply(&ev(Kind::Tool, 12), t0);
        assert_eq!(show(&t, t0), Some((Show::Working, false)));
        t.apply(
            &Event {
                busy: true,
                ..ev(Kind::Stop, 13)
            },
            t0,
        );
        assert_eq!(show(&t, t0), Some((Show::Working, false)));
    }

    #[test]
    fn another_tool_ending_does_not_clear_a_request() {
        let t0 = Instant::now();
        let mut t = Tracker::default();
        t.apply(&ev(Kind::Ask, 1), t0);
        let read = Event {
            tool: "Read".into(),
            ..ev(Kind::Tool, 2)
        };
        t.apply(&read, t0 + Duration::from_secs(1));
        assert!(matches!(show(&t, t0), Some((Show::Needs, _))));
        t.apply(&Event { stamp: 3, ..read }, t0 + Duration::from_secs(9));
        assert_eq!(
            show(&t, t0 + Duration::from_secs(9)),
            Some((Show::Working, false))
        );
        t.apply(&ev(Kind::Ask, 4), t0);
        t.answered(Agent::Claude, "s", t0);
        assert_eq!(show(&t, t0), Some((Show::Working, false)));
    }

    #[test]
    fn several_sessions_become_a_count() {
        let t0 = Instant::now();
        let mut t = Tracker::default();
        for i in 0..3 {
            t.apply(
                &Event {
                    session: format!("s{i}"),
                    ..ev(Kind::Prompt, 1)
                },
                t0,
            );
        }
        let s = t.summary(t0).unwrap();
        assert_eq!(
            (s.show, s.count, s.label.as_str()),
            (Show::Working, 3, "3 agents")
        );
        for i in 1..3 {
            t.apply(
                &Event {
                    session: format!("s{i}"),
                    ..ev(Kind::Ask, 2)
                },
                t0 + Duration::from_secs(i),
            );
        }
        let s = t.summary(t0 + Duration::from_secs(3)).unwrap();
        assert_eq!(
            (s.show, s.count, s.label.as_str(), s.detail),
            (Show::Needs, 2, "2 agents", "need you")
        );
        // The one that waits longest, and once looked at, the other.
        assert_eq!(t.foremost(t0 + Duration::from_secs(3)), Some(1));
        t.calm(1);
        assert_eq!(t.foremost(t0 + Duration::from_secs(3)), Some(2));
        t.calm(2);
        assert!(!t.summary(t0 + Duration::from_secs(3)).unwrap().loud);
        // The same id from another agent is another session.
        t.apply(
            &Event {
                agent: Agent::Codex,
                session: "s0".into(),
                ..ev(Kind::Prompt, 1)
            },
            t0,
        );
        assert_eq!(t.sessions.len(), 4);
        t.prune(t0, |s| s.agent == Agent::Codex);
        assert_eq!(t.sessions.len(), 1);
    }

    #[test]
    fn hook_input_is_read() {
        let e = Event::from_hook(
            Agent::Claude,
            r#"{"session_id":"a1","cwd":"C:\\Projects\\My App\\","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"rm -rf \"x\"","dangerouslyDisableSandbox":true}}"#,
        )
        .unwrap();
        assert_eq!(
            (e.kind, e.project.as_str(), e.tool.as_str(), e.there),
            (Kind::Ask, "My App", "Bash", false)
        );
        assert_eq!(
            e.text,
            "rm -rf \"x\"\ndangerouslyDisableSandbox: true\nfolder: C:\\Projects\\My App\\"
        );
        let stop = |tasks: &str| {
            Event::from_hook(
                Agent::Claude,
                &format!(
                    r#"{{"session_id":"a","hook_event_name":"Stop","background_tasks":[{tasks}]}}"#
                ),
            )
            .unwrap()
            .busy
        };
        assert!(!stop("") && !stop(r#"{"type":"shell","status":"running"}"#));
        assert!(
            stop(r#"{"type":"subagent","status":"running"}"#)
                && !stop(r#"{"type":"subagent","status":"completed"}"#)
        );
        for bad in [
            "",
            "{}",
            "[]",
            r#"{"session_id":"a","hook_event_name":"PreCompact"}"#,
            r#"{"hook_event_name":"Stop"}"#,
        ] {
            assert_eq!(Event::from_hook(Agent::Claude, bad), None, "{bad}");
        }
    }

    #[test]
    fn questions_plans_and_long_requests_are_answered_in_the_agent() {
        let ask = |tool: &str, input: &str| {
            Event::from_hook(Agent::Codex, &format!(r#"{{"session_id":"a","hook_event_name":"PermissionRequest","tool_name":"{tool}","tool_input":{input}}}"#)).unwrap()
        };
        assert!(ask("ExitPlanMode", "{}").there && ask("AskUserQuestion", "{}").there);
        let long = ask(
            "Bash",
            &format!(r#"{{"command":"{}"}}"#, "x".repeat(MAX_ASK + 1)),
        );
        assert!(long.there && long.text.is_empty());
        // A file and what goes into it; a tool nobody has heard of.
        assert_eq!(
            ask("Write", r#"{"content":"a\nb","file_path":"C:\\x.txt"}"#).text,
            "C:\\x.txt\ncontent:\na\nb"
        );
        assert_eq!(
            ask("mcp__x__y", r#"{"n":{"deep":[1,2]}}"#).text,
            "n:\n{\n  \"deep\": [\n    1,\n    2\n  ]\n}"
        );
    }

    #[test]
    fn events_survive_the_pipe() {
        let e = Event {
            text: "line one\n\"two\" \u{202e}\t".into(),
            stamp: 134_000_000_000_000_001,
            pids: vec![4, 70_000],
            win: 0x1234_5678,
            sub: true,
            there: true,
            ..ev(Kind::Ask, 0)
        };
        let line = e.to_line();
        assert_eq!(line.matches('\n').count(), 1);
        assert_eq!(Event::from_line(&line), Some(e));
        for bad in [
            "",
            "{}",
            "limits - -",
            r#"{"agent":"claude","kind":"nope","session":"s","stamp":"1"}"#,
        ] {
            assert_eq!(Event::from_line(bad), None, "{bad}");
        }
    }

    #[test]
    fn nothing_hides_in_a_request() {
        assert_eq!(
            plain("a\u{202e}b\u{200b}c\u{7}\td\r\ne"),
            "a<U+202E>b<U+200B>c<U+0007>    d\ne"
        );
        assert_eq!(plain("è 日本 🎵"), "è 日本 🎵");
        let text = format!("git commit -m 'one two three'\n{}\n\nend", "y".repeat(95));
        let rows = wrap(&text, 20.0, |_| 1.0);
        assert!(rows.iter().all(|r| r.chars().count() <= 20), "{rows:?}");
        let squeeze = |s: &str| s.replace([' ', '\n'], "");
        assert_eq!(squeeze(&rows.concat()), squeeze(&text));
        assert_eq!(rows[0], "git commit -m 'one");
        // A character wider than the row still gets one.
        assert_eq!(wrap("ab", 0.5, |_| 1.0), ["a", "b"]);
    }

    #[test]
    fn limits_are_read_and_run_out() {
        let l = Limits::from_status(r#"{"rate_limits":{"five_hour":{"used_percentage":42.5,"resets_at":1000},"seven_day":{"used_percentage":7,"resets_at":9000}}}"#).unwrap();
        assert_eq!(
            l,
            Limits {
                five_hour: Some((42.5, 1000)),
                seven_day: Some((7.0, 9000))
            }
        );
        assert_eq!(Limits::from_line(&l.to_line()), Some(l));
        assert_eq!(l.at(1000).five_hour, None);
        assert!(l.at(1000).seven_day.is_some());
        let one = Limits {
            five_hour: None,
            ..l
        };
        assert_eq!(Limits::from_line(&one.to_line()), Some(one));
        for none in [
            "{}",
            r#"{"rate_limits":{}}"#,
            r#"{"rate_limits":null}"#,
            "x",
        ] {
            assert_eq!(Limits::from_status(none), None, "{none}");
        }
        assert_eq!(Limits::from_line("limits x y z"), Some(Limits::default()));
    }
}
