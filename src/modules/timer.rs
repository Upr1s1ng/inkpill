use std::time::Instant;

use windows::Win32::System::SystemInformation::GetLocalTime;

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
            last_tick: Instant::now(),
        }
    }
}

impl TimerState {
    pub fn configure(&mut self, focus_mins: u32, break_mins: u32) {
        self.focus_secs = focus_mins.max(1) as u64 * 60;
        self.break_secs = break_mins.max(1) as u64 * 60;
        if !self.running && self.remaining_secs as u64 == self.total_secs {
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
        let new_rem = (self.remaining_secs + (delta * 60) as f64).clamp(60.0, 4.0 * 3600.0);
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
        format!("{:02}:{:02}", s / 60, s % 60)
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
}
