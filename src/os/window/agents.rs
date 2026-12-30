//! AI agents on the window's side: takes in what their hooks report, holds permission requests
//! while their card is up, and answers them. A request always gets an answer: the user's, or
//! "pass", after which the agent asks in its own way.

use super::*;
use crate::modules::activity::Card;
use crate::modules::agent_pipe::{AgentFeed, Answer, Door, Msg};
use crate::modules::agent_setup as setup;
use crate::modules::agents::{
    Agent, Ask, Event, Kind, Limits, Link, Session, Tracker, ASK_GUARD, HOLD_SECS,
};
use crate::modules::question::Question;
use crate::modules::winlist;
use std::collections::VecDeque;

/// With less time than this left a waiting request is not shown any more.
const TOO_LATE: Duration = Duration::from_secs(3);

struct Request {
    id: u32,
    event: Event,
    answer: Sender<Answer>,
    hold: Duration,
    until: Instant,
}

/// A script that waits for an answer.
struct Asked {
    id: u32,
    question: Question,
    answer: Sender<Answer>,
    until: Instant,
}

/// Questions of scripts. Unlike the requests of agents, which go back to the agent, these wait
/// until the island is free.
#[derive(Default)]
pub(super) struct Questions {
    feed: Option<AgentFeed>,
    waiting: VecDeque<Asked>,
}

/// More than this at once is a script gone wrong.
const MAX_QUESTIONS: usize = 8;

#[derive(Default)]
pub(super) struct Agents {
    feed: Option<AgentFeed>,
    tracker: Tracker,
    /// The first one is on the card.
    asks: VecDeque<Request>,
    limits: Limits,
    /// When the mouse button last went down.
    pub(super) pressed: Option<Instant>,
}

/// Is a window of this program, or the terminal it runs in, in front?
fn in_front(e: &Event) -> bool {
    // Tests are run from a terminal that may well be in front.
    if offscreen() {
        return false;
    }
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return false;
    }
    fg.0 as isize == e.win || e.pids.contains(&pid_of(fg))
}

fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(h) => {
                let running = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
                let _ = CloseHandle(h);
                running
            }
            // Gone, unless it is only that we may not look at it.
            Err(e) => e.code() == windows::Win32::Foundation::E_ACCESSDENIED,
        }
    }
}

/// The window a session runs in.
fn window_of(s: &Session) -> Option<isize> {
    let usable = |h: isize| {
        h != 0
            && unsafe {
                windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(HWND(h as *mut _))
            }
            .as_bool()
    };
    if usable(s.win) {
        return Some(s.win);
    }
    let all = winlist::list();
    let project = s.project.to_lowercase();
    s.pids.iter().find_map(|pid| {
        let mut own = all
            .iter()
            .filter(|w| pid_of(HWND(w.0 as *mut _)) == *pid)
            .peekable();
        let first = own.peek().map(|w| w.0);
        own.find(|w| !project.is_empty() && w.1.to_lowercase().contains(&project))
            .map(|w| w.0)
            .or(first)
    })
}

impl WindowInner {
    /// Listens as long as an agent is connected. Off unless the user pressed Connect.
    pub(super) fn start_agents(&mut self) {
        let v = &mut self.live_info.agents;
        v.links = Agent::ALL.map(setup::link);
        v.limits_link = setup::limits_link();
        let linked = v
            .links
            .iter()
            .chain([&v.limits_link])
            .any(|l| matches!(l, Link::On | Link::Broken));
        if !linked {
            // Pending requests fall through when their answer channel closes.
            self.agents = Agents::default();
            self.live_info.agents.limits = Limits::default();
            self.show_agents();
        } else if self.agents.feed.is_none() {
            self.agents.feed = Some(AgentFeed::spawn(self.hwnd, WM_AGENTS, Door::Agents));
        }
    }

    pub(super) fn start_questions(&mut self) {
        self.questions.feed = Some(AgentFeed::spawn(self.hwnd, WM_AGENTS, Door::Scripts));
    }

    fn take_questions(&mut self) {
        let msgs = self
            .questions
            .feed
            .as_ref()
            .map(AgentFeed::drain)
            .unwrap_or_default();
        for m in msgs {
            match m {
                Msg::Question(question, id, answer) => {
                    let wait = Duration::from_secs(question.secs as u64);
                    let room = self.questions.waiting.len() < MAX_QUESTIONS;
                    if room && answer.send(Answer::Hold(wait.as_millis() as u32)).is_ok() {
                        self.questions.waiting.push_back(Asked {
                            id,
                            question,
                            answer,
                            until: Instant::now() + wait,
                        });
                    }
                }
                Msg::Gone { id, .. } => self.questions.waiting.retain(|a| a.id != id),
                _ => {}
            }
        }
    }

    /// Before the agents' card: what became of the question on screen.
    fn check_question(&mut self) {
        let up = self.live_info.question.as_ref().map(|c| c.id);
        if up.is_some() && self.sm.asking() != up {
            self.live_info.question = None;
            // Swept away. Otherwise the island was opened or hidden, and it comes back after that.
            if matches!(self.sm.state, IslandState::Collapsed | IslandState::Peek) {
                self.questions.waiting.retain(|a| {
                    let swept = Some(a.id) == up;
                    if swept {
                        let _ = a.answer.send(Answer::Pass);
                    }
                    !swept
                });
            }
        }
        let now = Instant::now();
        self.questions.waiting.retain(|a| {
            let left = a.until > now;
            if !left {
                let _ = a.answer.send(Answer::Pass);
            }
            left
        });
    }

    /// Puts the first waiting question up, if nothing speaks against it.
    fn show_question(&mut self) {
        let up = self.live_info.question.as_ref().map(|c| c.id);
        let more = self.questions.waiting.len().saturating_sub(1);
        match self.questions.waiting.front() {
            Some(a) if Some(a.id) == up => {
                if let Some(c) = &mut self.live_info.question {
                    c.more = more;
                }
            }
            Some(a) if self.can_ask() => {
                let rows = crate::ui::shell::question_rows(&self.d2d, &a.question.text);
                let size = crate::ui::shell::question_size(rows.len());
                let (id, title) = (a.id, a.question.text.clone());
                let sub = a.question.buttons.join(", ");
                self.live_info.question = Some(Card {
                    id,
                    rows,
                    buttons: a.question.buttons.clone(),
                    shown: Instant::now(),
                    more,
                });
                let cfg = self.cfg.clone();
                self.sm.show_ask(id, title, sub, size, &cfg);
            }
            _ => {
                self.live_info.question = None;
                if self.sm.asking().is_some() {
                    let cfg = self.cfg.clone();
                    self.sm.dismiss_peek(&cfg);
                }
            }
        }
    }

    pub(super) fn answer_question(&mut self, id: u32, button: u8) {
        let Some(card) = self
            .live_info
            .question
            .as_ref()
            .filter(|c| c.id == id && self.sm.asking() == Some(id))
        else {
            return;
        };
        if self
            .agents
            .pressed
            .is_none_or(|t| t < card.shown + ASK_GUARD)
        {
            return;
        }
        if let Some(a) = self.questions.waiting.pop_front_if(|a| a.id == id) {
            let _ = a.answer.send(Answer::Pick(button));
        }
        self.live_info.question = None;
        self.show_agents();
    }

    pub(super) fn on_agents(&mut self) {
        self.take_questions();
        let msgs = self
            .agents
            .feed
            .as_ref()
            .map(AgentFeed::drain)
            .unwrap_or_default();
        let now = Instant::now();
        for m in msgs {
            match m {
                Msg::Question(..) => {}
                Msg::Limits(l) => self.agents.limits = l,
                Msg::Event(e) => {
                    let asking =
                        |r: &Request| r.event.agent == e.agent && r.event.session == e.session;
                    match e.kind {
                        // Another tool that ran beside the one in question.
                        Kind::Tool if self.agents.asks.iter().any(asking) => continue,
                        Kind::Tool | Kind::Notice | Kind::Ask => {}
                        // It went on without us.
                        _ => self.agents.asks.retain(|r| {
                            let same = asking(r);
                            if same {
                                let _ = r.answer.send(Answer::Pass);
                            }
                            !same
                        }),
                    }
                    self.agents.tracker.apply(&e, now);
                    self.calm_if_seen(&e);
                }
                Msg::Ask(e, id, answer) => {
                    self.agents.tracker.apply(&e, now);
                    self.calm_if_seen(&e);
                    let hold = Duration::from_secs(
                        HOLD_SECS[self.cfg.pick(Pick::AgentHold) as usize % HOLD_SECS.len()] as u64,
                    );
                    if hold.is_zero() || !self.can_ask() || in_front(&e) {
                        let _ = answer.send(Answer::Pass);
                    } else if answer.send(Answer::Hold(hold.as_millis() as u32)).is_ok() {
                        self.agents.asks.push_back(Request {
                            id,
                            event: e,
                            answer,
                            hold,
                            until: now + hold,
                        });
                    }
                }
                Msg::Gone { id, heard } => {
                    if let Some(i) = self.agents.asks.iter().position(|r| r.id == id) {
                        if let (Some(r), true) = (self.agents.asks.remove(i), heard) {
                            self.agents
                                .tracker
                                .answered(r.event.agent, &r.event.session, now);
                        }
                    }
                }
            }
        }
        self.show_agents();
    }

    /// Nothing calls for attention to a window the user is looking at.
    fn calm_if_seen(&mut self, e: &Event) {
        if in_front(e) {
            let t = &mut self.agents.tracker;
            if let Some(i) = t
                .sessions
                .iter()
                .position(|s| s.agent == e.agent && s.id == e.session)
            {
                t.calm(i);
            }
        }
    }

    /// May a request take the island now?
    fn can_ask(&self) -> bool {
        matches!(self.sm.state, IslandState::Collapsed | IslandState::Peek)
            && !self.sm.fullscreen_hidden
            && !self.sm.manual_hidden
            && !self.over_fullscreen
            && !self.sm.silenced(&PeekKind::Ask(0), &self.cfg)
    }

    /// Brings the card in line with the requests: the first one shows, expired ones go, and if
    /// the card was put away all of them go back to their agents.
    fn sync_card(&mut self) {
        self.check_question();
        let now = Instant::now();
        let up = self.live_info.agents.ask.as_ref().map(|a| a.id);
        if up.is_some() && self.sm.asking() != up {
            for r in self.agents.asks.drain(..) {
                let _ = r.answer.send(Answer::Pass);
            }
        }
        self.agents.asks.retain(|r| {
            let left = r.until.saturating_duration_since(now);
            let keep = if Some(r.id) == up {
                !left.is_zero()
            } else {
                left > TOO_LATE || r.hold <= Duration::from_secs(5) && !left.is_zero()
            };
            keep || {
                let _ = r.answer.send(Answer::Pass);
                false
            }
        });
        let cfg = self.cfg.clone();
        let more = self.agents.asks.len().saturating_sub(1);
        match self.agents.asks.front() {
            None => {
                self.live_info.agents.ask = None;
                self.show_question();
            }
            Some(r) if Some(r.id) == up => {
                if let Some(a) = &mut self.live_info.agents.ask {
                    a.more = more;
                }
            }
            Some(r) => {
                // It comes back after the agents.
                self.live_info.question = None;
                let (e, id) = (&r.event, r.id);
                let rows = crate::ui::shell::ask_rows(&self.d2d, &e.text);
                let size = crate::ui::shell::ask_size(rows.len());
                let title = format!("{} wants to use {}", e.agent.name(), e.tool);
                let sub = e.project.clone();
                self.live_info.agents.ask = Some(Ask {
                    id,
                    agent: e.agent,
                    project: e.project.clone(),
                    tool: e.tool.clone(),
                    rows,
                    top: 0,
                    shown: now,
                    until: r.until,
                    hold: r.hold,
                    more,
                });
                self.sm.show_ask(id, title, sub, size, &cfg);
            }
        }
    }

    /// Passes the agents' state on to what is drawn.
    pub(super) fn show_agents(&mut self) {
        self.sync_card();
        let v = &mut self.live_info.agents;
        v.summary = self.agents.tracker.summary(Instant::now());
        v.limits = self.agents.limits.at(crate::util::unix_now());
        self.update_live_width();
        self.tick();
        if self.visible || self.game.on {
            self.paint();
        }
        self.paint_settings();
    }

    /// Every 100 ms, while a request waits.
    pub(super) fn agents_fast(&mut self) {
        let up = |l: &LiveInfo| {
            (
                l.agents.ask.as_ref().map(|a| a.id),
                l.question.as_ref().map(|c| c.id),
            )
        };
        if !self.agents.asks.is_empty() || !self.questions.waiting.is_empty() {
            let before = up(&self.live_info);
            self.sync_card();
            // The buttons light up once they can be pressed.
            let woke = self
                .live_info
                .question
                .as_ref()
                .is_some_and(|c| (400..600).contains(&c.shown.elapsed().as_millis()));
            if woke || before != up(&self.live_info) {
                self.show_agents();
            }
        }
    }

    /// Every second: notes that have been up long enough, agents that were closed.
    pub(super) fn agents_slow(&mut self) {
        if self.agents.feed.is_none() {
            return;
        }
        let now = Instant::now();
        if self.slow_ticks.is_multiple_of(5) {
            self.agents
                .tracker
                .prune(now, |s| s.pids.first().is_none_or(|p| alive(*p)));
        }
        let (sum, lim) = (
            self.agents.tracker.summary(now),
            self.agents.limits.at(crate::util::unix_now()),
        );
        // Drawn by the slow timer, which this is part of.
        (self.live_info.agents.summary, self.live_info.agents.limits) = (sum, lim);
    }

    /// Was the mouse button pressed before the card had time to be seen? Then the click was meant
    /// for something else.
    fn too_soon(&self) -> bool {
        let card = self.live_info.agents.ask.as_ref();
        card.is_some_and(|a| self.agents.pressed.is_none_or(|t| t < a.shown + ASK_GUARD))
    }

    pub(super) fn answer_agent(&mut self, id: u32, allow: bool) {
        let Some(card) = self
            .live_info
            .agents
            .ask
            .as_ref()
            .filter(|a| a.id == id && self.sm.asking() == Some(id))
        else {
            return;
        };
        if self.too_soon() || Instant::now() >= card.until {
            return;
        }
        if let Some(r) = self.agents.asks.pop_front_if(|r| r.id == id) {
            let _ = r
                .answer
                .send(if allow { Answer::Allow } else { Answer::Deny });
            self.agents
                .tracker
                .answered(r.event.agent, &r.event.session, Instant::now());
        }
        // The card is gone because it was answered, not because it was put away.
        self.live_info.agents.ask = None;
        self.show_agents();
    }

    /// Scrolls the request on the card.
    pub(super) fn scroll_ask(&mut self, up: bool) {
        if let Some(a) = &mut self.live_info.agents.ask {
            let max = a.rows.len().saturating_sub(crate::ui::shell::ASK_ROWS);
            a.top = if up {
                a.top.saturating_sub(2)
            } else {
                (a.top + 2).min(max)
            };
            self.paint();
        }
    }

    /// Brings the agent's own window forward and leaves the question to it. False when that
    /// window can't be found.
    pub(super) fn open_agent(&mut self) -> bool {
        if self.too_soon() {
            return true;
        }
        let now = Instant::now();
        let t = &self.agents.tracker;
        let on_card = self
            .agents
            .asks
            .front()
            .map(|r| (r.event.agent, r.event.session.clone()));
        let i = match &on_card {
            Some((a, id)) => t.sessions.iter().position(|s| s.agent == *a && s.id == *id),
            None => t.foremost(now),
        };
        let Some(i) = i else { return false };
        let Some(h) = window_of(&t.sessions[i]) else {
            crate::log::info("agents: no window found");
            return false;
        };
        if let Some((a, id)) = on_card {
            self.agents.asks.retain(|r| {
                let same = r.event.agent == a && r.event.session == id;
                if same {
                    let _ = r.answer.send(Answer::Pass);
                }
                !same
            });
            self.live_info.agents.ask = None;
        }
        self.agents.tracker.calm(i);
        if offscreen() {
            crate::log::info("agents: window found");
        } else {
            winlist::focus(h);
        }
        self.show_agents();
        true
    }

    pub(super) fn preview_agent(&mut self, agent: Agent, limits: bool) {
        self.settings_scroll = 0;
        let v = &mut self.live_info.agents;
        v.error.clear();
        match setup::preview(agent, limits) {
            Ok(p) => v.preview = Some(p),
            Err(e) => v.error = e.into(),
        }
    }

    pub(super) fn connect_agent(&mut self) {
        self.settings_scroll = 0;
        if let Some(p) = self.live_info.agents.preview.take() {
            self.live_info.agents.error = setup::connect(&p).err().unwrap_or_default().into();
            self.start_agents();
        }
    }

    pub(super) fn disconnect_agent(&mut self, agent: Agent, limits: bool) {
        self.live_info.agents.error = setup::disconnect(agent, limits)
            .err()
            .unwrap_or_default()
            .into();
        self.agents
            .tracker
            .sessions
            .retain(|s| limits || s.agent != agent);
        if limits {
            self.agents.limits = Limits::default();
        }
        self.start_agents();
        self.show_agents();
    }

    /// An agent waits for the user, and the island says so in so many words.
    pub(super) fn agent_calls(&self) -> bool {
        self.stage().main == Some(Live::Agent)
    }
}
