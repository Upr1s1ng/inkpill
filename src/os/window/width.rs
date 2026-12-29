//! How wide the collapsed island is: lyric / title sizing and the text-synced glide.

use super::*;

impl WindowInner {
    /// (line being sung, line due within `LOOKAHEAD`): the island grows for the next line before
    /// it appears, so a long line is never shown cropped while the width catches up.
    pub(super) fn lyric_key(&self) -> (Option<usize>, Option<usize>) {
        let (lines, pos) = (
            &self.lyrics_res.synced,
            self.media_snap.live_position_secs(),
        );
        (
            active_line_index(lines, pos),
            active_line_index(lines, pos + LOOKAHEAD),
        )
    }

    /// Re-sizes the island when the sung lyric line changed since the last look.
    pub(super) fn refresh_ticker_width(&mut self) {
        if self.show_lyrics
            && self.media_snap.is_playing
            && !self.lyrics_res.synced.is_empty()
            && self.lyric_key() != self.ticker_idx
        {
            self.update_live_width();
        }
    }

    /// The current media comes from Spotify and the Web API link is up.
    pub(super) fn spotify_source(&self) -> bool {
        self.spotify.is_connected()
            && self
                .media_snap
                .source_app_id
                .to_ascii_lowercase()
                .contains("spotify")
    }

    /// Lyrics or the playlist drawer is open under the Music tab's player.
    pub(super) fn lists_open(&self) -> bool {
        self.show_lists && self.spotify_source()
    }

    pub(super) fn drawer_open(&self) -> bool {
        self.show_lyrics || (self.show_lists && self.spotify_source())
    }

    /// ...and Spotify reports an active device, so its own slider can be driven.
    pub(super) fn spotify_active(&self) -> bool {
        self.spotify_source() && self.spotify.snapshot().volume.is_some()
    }

    pub(super) fn update_live_width(&mut self) {
        self.sm.slow_hover = self.agent_calls();
        // The minimal bar shows no text, so nothing may widen it: the lyric glide used to write
        // straight to the width and stretch the bar along with every line.
        if self.cfg.style == IslandStyle::Minimal {
            self.ticker_idx = self.lyric_key();
            self.glide = None;
            self.sm.width_glide = false;
            let cfg = self.cfg.clone();
            self.sm.set_live_width(None, &cfg);
            self.sm.set_live_tall(false, &cfg);
            self.sm.set_bubble(false);
            return;
        }
        let old_idx = self.ticker_idx;
        let mut tall = false;
        let stage = self.stage();
        self.sm.set_bubble(stage.side.is_some());
        // Keep the mic badge, the bubble and the speaker avatars inside the window: the island
        // may not grow so wide that their ears fall outside the canvas.
        let left: f32 = if self.last_badge { 44.0 } else { 12.0 };
        let right = if stage.side.is_some() { crate::ui::shell::BUBBLE } else { 0.0 }
            + if self.last_slots > 0 { 18.0 + self.last_slots as f32 * crate::ui::shell::SPEAKER_SLOT } else { 12.0 };
        let max_w = (self.cfg.expanded_width + 36.0).min(self.canvas_dip().0 - 2.0 * left.max(right)).max(252.0);
        let w = if matches!(stage.main, Some(Live::Timer | Live::Stopwatch)) {
            Some(250.0)
        } else if let Some(a) = stage.main.and_then(|l| self.live_info.activity(l)) {
            let tw = self.d2d.measure_text(&a.label, &self.d2d.font_small);
            let dw = if a.detail.is_empty() { 44.0 } else { self.d2d.measure_text(&a.detail, &self.d2d.font_semibold) };
            // Whole steps, so a changing number does not make the island tremble.
            Some(((tw + dw + 82.0) / 12.0).ceil().mul_add(12.0, 0.0).clamp(220.0, 400.0))
        } else if let (Some(Live::Agent), Some(s)) = (stage.main, &self.live_info.agents.summary) {
            Some(crate::ui::shell::agent_live_width(&self.d2d, s).min(max_w))
        } else if stage.main == Some(Live::Music) {
            // The island hugs whatever it shows: the sung lyric line, else the title, and
            // springs to the new width whenever that text changes.
            let text = if lyric_ticker_active(&self.lyrics_res, self.show_lyrics, true) {
                let lines = &self.lyrics_res.synced;
                self.ticker_idx = self.lyric_key();
                let text_of = |i: Option<usize>| match i.map(|i| lines[i].text.trim()) {
                    Some(t) if !t.is_empty() => t.to_string(),
                    _ => self.media_snap.title.clone(),
                };
                let (now, ahead) = self.ticker_idx;
                // Size for whichever of the current / upcoming line is wider.
                let (a, b) = (text_of(now), text_of(ahead));
                let m = |t: &str| self.d2d.measure_text(t, self.d2d.lyric_font());
                if m(&b) > m(&a) {
                    b
                } else {
                    a
                }
            } else {
                self.ticker_idx = (None, None);
                self.media_snap.title.clone()
            };
            crate::state::MAX_ISLAND_W
                .store(max_w.to_bits(), std::sync::atomic::Ordering::Relaxed);
            let max_text = max_w - 2.0 * 46.0 - 10.0;
            let (l1, l2) =
                crate::ui::shell::wrap_lyric(&self.d2d, &text, self.d2d.lyric_font(), max_text);
            tall = l2.is_some();
            let tw = self
                .d2d
                .measure_text(&l1, self.d2d.lyric_font())
                .max(l2.map_or(0.0, |s| self.d2d.measure_text(&s, self.d2d.lyric_font())));
            Some((tw + 2.0 * 46.0 + 10.0).clamp(252.0, max_w))
        } else {
            // The slots, measured when they were last drawn.
            Some(self.hits.rest_w.ceil().min(max_w)).filter(|w| *w > self.cfg.collapsed_width)
        };
        // Room for the privacy dots.
        let dots = self.sensors.mic as u8 + self.sensors.camera as u8;
        let agent = crate::ui::shell::agent_dot_w(&self.live_info, &stage);
        let awake = crate::ui::shell::awake_mark_w(&self.live_info);
        let w = if dots > 0 || agent + awake > 0.0 {
            let privacy = if dots > 0 { 6.0 + 9.0 * dots as f32 } else { 0.0 };
            Some(w.unwrap_or(self.cfg.collapsed_width) + privacy + agent + awake)
        } else {
            w
        };
        // Decide whether this width change should glide in sync with the text change.
        let to = w
            .map(|v| v.max(self.cfg.collapsed_width))
            .unwrap_or(self.cfg.collapsed_width);
        let line_changed = self.ticker_idx != old_idx && self.ticker_idx.1.is_some();
        let from = self.sm.width.value;
        let cfg = self.cfg.clone();
        self.sm.set_live_width(w, &cfg);
        self.sm.set_live_tall(tall, &cfg);
        if self.sm.state == IslandState::Collapsed
            && (to - from).abs() > 1.5
            && (to - self.sm.live_width.unwrap_or(0.0)).abs() < 0.5
        {
            let kind = if line_changed {
                let (now, ahead) = self.ticker_idx;
                let lines = &self.lyrics_res.synced;
                match (now, ahead) {
                    // Growing for the next line: start early so it is fully open when it lands.
                    (n, Some(a)) if n != Some(a) => Some(GlideKind::Line {
                        time: lines[a].time_secs - LOOKAHEAD,
                    }),
                    (Some(n), _) => Some(GlideKind::Line {
                        time: lines[n].time_secs,
                    }),
                    _ => None,
                }
            } else if self.swap_progress() < 1.0 {
                Some(GlideKind::Timed {
                    t0: self.swap_t0,
                    dur: SWAP_SECS,
                })
            } else {
                None
            };
            if let Some(kind) = kind {
                self.glide = Some(Glide { from, to, kind });
                self.sm.width_glide = true;
            }
        }
    }

    /// Advances an active width glide; called at the start of every paint.
    pub(super) fn apply_glide(&mut self) {
        let Some(g) = &self.glide else { return };
        let (p, ends) = match g.kind {
            GlideKind::Line { time } => (
                ((self.media_snap.live_position_secs() + crate::modules::lyrics::lyric_lead()
                    - time)
                    / 0.38) as f32,
                !self.media_snap.is_playing,
            ),
            GlideKind::Timed { t0, dur } => (t0.elapsed().as_secs_f32() / dur, false),
        };
        let p = p.clamp(0.0, 1.0);
        let e = if ends || self.sm.state != IslandState::Collapsed {
            1.0
        } else {
            1.0 - (1.0 - p).powi(3)
        };
        if e >= 1.0 {
            self.sm.width.velocity = 0.0;
            if self.sm.state == IslandState::Collapsed {
                self.sm.width.value = g.to + (self.sm.width.target - g.to);
            }
            self.glide = None;
            self.sm.width_glide = false;
        } else {
            self.sm.width.value = g.from + (g.to - g.from) * e;
            self.sm.width.velocity = 0.0;
        }
    }
}
