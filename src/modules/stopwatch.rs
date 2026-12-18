//! A plain stopwatch with lap splits. It keeps no thread or timer of its own:
//! elapsed time is derived from `Instant`, so it costs nothing while idle.

use std::time::{Duration, Instant};

const MAX_LAPS: usize = 99;

#[derive(Default)]
pub struct Stopwatch {
    pub running: bool,
    /// Time accumulated before the current run started.
    base: Duration,
    started: Option<Instant>,
    /// Cumulative elapsed time at each lap press, oldest first.
    pub laps: Vec<Duration>,
}

impl Stopwatch {
    /// A paused stopwatch that already shows `elapsed` with these lap marks (for `--snapshot`).
    pub fn paused_at(elapsed: Duration, laps: Vec<Duration>) -> Self {
        Self { running: false, base: elapsed, started: None, laps }
    }

    pub fn elapsed(&self) -> Duration {
        self.base + self.started.map(|s| s.elapsed()).unwrap_or_default()
    }

    /// Untouched since the last reset.
    pub fn is_idle(&self) -> bool {
        !self.running && self.base.is_zero() && self.laps.is_empty()
    }

    pub fn start(&mut self) {
        if !self.running {
            self.running = true;
            self.started = Some(Instant::now());
        }
    }

    pub fn pause(&mut self) {
        if let Some(s) = self.started.take() {
            self.base += s.elapsed();
        }
        self.running = false;
    }

    pub fn toggle(&mut self) {
        if self.running {
            self.pause();
        } else {
            self.start();
        }
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.started = None;
        self.base = Duration::ZERO;
        self.laps.clear();
    }

    /// Records a lap; only meaningful while running.
    pub fn lap(&mut self) {
        if self.running && self.laps.len() < MAX_LAPS {
            self.laps.push(self.elapsed());
        }
    }

    /// Splits for display: (lap number, split, cumulative), newest first.
    pub fn lap_rows(&self) -> Vec<(usize, Duration, Duration)> {
        let mut prev = Duration::ZERO;
        let mut rows: Vec<_> = self
            .laps
            .iter()
            .enumerate()
            .map(|(i, total)| {
                let split = total.saturating_sub(prev);
                prev = *total;
                (i + 1, split, *total)
            })
            .collect();
        rows.reverse();
        rows
    }
}

/// "MM:SS", or "H:MM:SS" from one hour up.
pub fn format_clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

/// Hundredths of a second as ".07".
pub fn format_centis(d: Duration) -> String {
    format!(".{:02}", d.subsec_millis() / 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64, millis: u32) -> Duration {
        Duration::new(secs, millis * 1_000_000)
    }

    #[test]
    fn idle_until_started() {
        let sw = Stopwatch::default();
        assert!(sw.is_idle());
        assert_eq!(sw.elapsed(), Duration::ZERO);
    }

    #[test]
    fn pause_keeps_time_and_reset_clears_it() {
        let mut sw = Stopwatch::default();
        sw.start();
        assert!(sw.running);
        sw.base = at(75, 0);
        sw.pause();
        assert!(!sw.running);
        assert!(sw.elapsed() >= at(75, 0) && sw.elapsed() < at(76, 0));
        assert!(!sw.is_idle());
        sw.reset();
        assert!(sw.is_idle());
    }

    #[test]
    fn laps_only_count_while_running() {
        let mut sw = Stopwatch::default();
        sw.lap();
        assert!(sw.laps.is_empty());
        sw.start();
        sw.lap();
        assert_eq!(sw.laps.len(), 1);
        sw.pause();
        sw.lap();
        assert_eq!(sw.laps.len(), 1);
    }

    #[test]
    fn lap_rows_are_splits_newest_first() {
        let sw = Stopwatch { laps: vec![at(10, 0), at(25, 0), at(31, 500)], ..Stopwatch::default() };
        let rows = sw.lap_rows();
        assert_eq!(rows[0], (3, at(6, 500), at(31, 500)));
        assert_eq!(rows[1], (2, at(15, 0), at(25, 0)));
        assert_eq!(rows[2], (1, at(10, 0), at(10, 0)));
    }

    #[test]
    fn clock_formats() {
        assert_eq!(format_clock(at(0, 0)), "00:00");
        assert_eq!(format_clock(at(75, 0)), "01:15");
        assert_eq!(format_clock(at(3725, 0)), "1:02:05");
        assert_eq!(format_centis(at(1, 70)), ".07");
        assert_eq!(format_centis(at(1, 990)), ".99");
    }
}
