use std::time::Instant;

use windows::Win32::System::SystemInformation::GetLocalTime;

/// Longest one-shot countdown (24 h).
pub const QUICK_MAX_SECS: u64 = 24 * 3600;

/// The countdown to show on the collapsed island: whichever running timer
/// ends first (a 5-minute tea beats a 25-minute focus round).
pub fn live_timer<'a>(pomodoro: &'a TimerState, quick: &'a TimerState) -> Option<&'a TimerState> {
    match (pomodoro.running, quick.running) {
        (true, true) => Some(if quick.remaining_secs < pomodoro.remaining_secs { quick } else { pomodoro }),
        (true, false) => Some(pomodoro),
        (false, true) => Some(quick),
        (false, false) => None,
    }
}

pub struct TimerState {
    pub label: String,
    pub total_secs: u64,
    pub remaining_secs: f64,
    pub running: bool,
    pub round: u32,
    pub total_rounds: u32,
    pub is_break: bool,
    pub focus_secs: u64,
    pub break_secs: u64,
    /// A one-shot countdown (no focus/break cycle): stops and resets when it ends.
    pub quick: bool,
    last_tick: Instant,
}

impl Default for TimerState {
    fn default() -> Self {
        Self {
            label: "Focus".into(),
            total_secs: 25 * 60,
            remaining_secs: (25 * 60) as f64,
            running: false,
            round: 1,
            total_rounds: 4,
            is_break: false,
            focus_secs: 25 * 60,
            break_secs: 5 * 60,
            quick: false,
            last_tick: Instant::now(),
        }
    }
}

impl TimerState {
    /// A idle one-shot countdown, kept apart from the Pomodoro so the two never
    /// overwrite each other.
    pub fn new_quick() -> Self {
        let mut t = Self { quick: true, label: "Timer".into(), ..Self::default() };
        t.set_duration(5 * 60);
        t
    }

    fn set_duration(&mut self, secs: u64) {
        self.total_secs = secs.clamp(1, QUICK_MAX_SECS);
        self.remaining_secs = self.total_secs as f64;
        self.last_tick = Instant::now();
    }

    /// Loads a one-shot countdown and starts it right away.
    pub fn start_quick(&mut self, secs: u64, label: &str) {
        self.quick = true;
        self.is_break = false;
        let label = label.trim();
        self.label = if label.is_empty() { "Timer".into() } else { label.chars().take(18).collect() };
        self.set_duration(secs);
        self.running = true;
    }

    pub fn configure(&mut self, focus_mins: u32, break_mins: u32) {
        self.focus_secs = focus_mins.max(1) as u64 * 60;
        self.break_secs = break_mins.max(1) as u64 * 60;
        if !self.quick && !self.running && self.remaining_secs as u64 == self.total_secs {
            let secs = if self.is_break { self.break_secs } else { self.focus_secs };
            self.total_secs = secs;
            self.remaining_secs = secs as f64;
        }
    }

    pub fn set_preset(&mut self, secs: u64, label: &str) {
        self.is_break = label.to_ascii_lowercase().contains("break");
        self.total_secs = secs.max(1);
        self.remaining_secs = self.total_secs as f64;
        self.label = label.to_string();
        self.running = false;
        self.last_tick = Instant::now();
    }

    pub fn toggle(&mut self) {
        self.running = !self.running;
        self.last_tick = Instant::now();
    }

    /// Adds (or removes) whole minutes to the current countdown.
    pub fn adjust_minutes(&mut self, delta: i64) {
        let max = if self.quick { QUICK_MAX_SECS as f64 } else { 4.0 * 3600.0 };
        let new_rem = (self.remaining_secs + (delta * 60) as f64).clamp(60.0, max);
        let grow = new_rem - self.remaining_secs;
        self.remaining_secs = new_rem;
        self.total_secs = ((self.total_secs as f64 + grow).max(new_rem)) as u64;
        self.last_tick = Instant::now();
    }

    pub fn reset(&mut self) {
        self.remaining_secs = self.total_secs as f64;
        self.running = false;
        self.last_tick = Instant::now();
    }

    /// Returns true if the timer just finished this tick.
    pub fn tick(&mut self) -> bool {
        if !self.running {
            return false;
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f64();
        self.last_tick = now;
        self.remaining_secs = (self.remaining_secs - dt).max(0.0);
        if self.remaining_secs <= 0.0 {
            self.running = false;
            if self.quick {
                // One-shot: stay ready to run the same duration again.
                self.remaining_secs = self.total_secs as f64;
                return true;
            }
            // Pomodoro cycle: focus -> break -> next focus round.
            if self.is_break {
                self.round = if self.round >= self.total_rounds {
                    1
                } else {
                    self.round + 1
                };
                let s = self.focus_secs;
                self.set_preset(s, "Focus");
            } else {
                let s = self.break_secs;
                self.set_preset(s, "Short Break");
            }
            return true;
        }
        false
    }

    pub fn formatted_remaining(&self) -> String {
        let s = self.remaining_secs.ceil() as u64;
        if s >= 3600 {
            format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
        } else {
            format!("{:02}:{:02}", s / 60, s % 60)
        }
    }

    pub fn until_done_clock(&self) -> String {
        unsafe {
            let lt = GetLocalTime();
            let now_secs = (lt.wHour as u64) * 3600 + (lt.wMinute as u64) * 60 + lt.wSecond as u64;
            let done_secs = now_secs + self.remaining_secs.ceil() as u64;
            let done_mins = (done_secs / 60) % (24 * 60);
            format!("{:02}:{:02}", done_mins / 60, done_mins % 60)
        }
    }

    pub fn progress(&self) -> f32 {
        let total = self.total_secs.max(1) as f64;
        (1.0 - (self.remaining_secs / total)).clamp(0.0, 1.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pomodoro_cycles_focus_break_focus() {
        let mut t = TimerState::default();
        t.configure(25, 5);
        assert!(!t.is_break);
        t.running = true;
        t.remaining_secs = 0.0;
        assert!(t.tick());
        assert!(t.is_break && !t.running);
        assert_eq!(t.total_secs, 5 * 60);
        let round = t.round;
        t.running = true;
        t.remaining_secs = 0.0;
        assert!(t.tick());
        assert!(!t.is_break);
        assert_eq!(t.total_secs, 25 * 60);
        assert!(t.round == round + 1 || t.round == 1);
    }

    #[test]
    fn idle_timer_does_not_fire() {
        let mut t = TimerState::default();
        assert!(!t.tick());
    }

    #[test]
    fn quick_timer_is_one_shot_and_keeps_its_duration() {
        let mut t = TimerState::new_quick();
        t.start_quick(90, "tea");
        assert!(t.running && t.quick && t.label == "tea");
        assert_eq!(t.total_secs, 90);
        t.remaining_secs = 0.0;
        assert!(t.tick());
        // No break phase: it just stops, ready to go again.
        assert!(!t.running && !t.is_break && t.quick);
        assert_eq!(t.remaining_secs as u64, 90);
    }

    #[test]
    fn quick_timer_clamps_and_labels() {
        let mut t = TimerState::new_quick();
        t.start_quick(10 * 24 * 3600, "   ");
        assert_eq!(t.total_secs, QUICK_MAX_SECS);
        assert_eq!(t.label, "Timer");
        t.start_quick(0, "a very long label that should be cut");
        assert_eq!(t.total_secs, 1);
        assert_eq!(t.label.chars().count(), 18);
    }

    #[test]
    fn quick_and_pomodoro_do_not_share_state() {
        let mut pomo = TimerState::default();
        pomo.configure(25, 5);
        let mut quick = TimerState::new_quick();
        quick.start_quick(60, "x");
        assert!(!pomo.running && !pomo.quick);
        assert_eq!(pomo.total_secs, 25 * 60);
    }

    #[test]
    fn long_countdowns_show_hours() {
        let mut t = TimerState::new_quick();
        t.start_quick(3725, "");
        assert_eq!(t.formatted_remaining(), "1:02:05");
    }

    #[test]
    fn adjust_is_bounded_and_progress_stays_in_range() {
        let mut t = TimerState::new_quick();
        t.adjust_minutes(-10_000);
        assert!(t.remaining_secs >= 60.0);
        t.adjust_minutes(1_000_000);
        assert!(t.remaining_secs <= QUICK_MAX_SECS as f64);
        let p = t.progress();
        assert!((0.0..=1.0).contains(&p));
        let mut pomo = TimerState::default();
        pomo.adjust_minutes(i64::MAX / 120);
        assert!(pomo.remaining_secs <= 4.0 * 3600.0);
    }

    #[test]
    fn tick_uses_a_monotonic_clock_and_never_goes_negative() {
        let mut t = TimerState::new_quick();
        t.start_quick(5, "x");
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(!t.tick());
        assert!(t.remaining_secs < 5.0 && t.remaining_secs > 4.0);
        t.remaining_secs = -3.0;
        t.tick();
        assert!(t.remaining_secs >= 0.0);
    }

    #[test]
    fn formatted_remaining_never_panics() {
        let mut t = TimerState::default();
        for v in [0.0, 0.4, 59.9, 3599.5, 86_399.0, 1e12] {
            t.remaining_secs = v;
            assert!(!t.formatted_remaining().is_empty());
        }
    }
}
