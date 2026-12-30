//! The thin line over fullscreen games (`Flag::GameBar`). It is the island's own window, which was
//! hidden for the game, shown again with other contents: it lets every click through, takes no
//! focus and is never raised, so it cannot get between the player and Alt+Tab (see v0.1.2).

use super::*;

/// Time for a game to settle after it comes to the front.
const WAIT: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct GameBar {
    pub(super) on: bool,
    /// Window in front, whether it is a game, and since when.
    front: Option<(isize, bool, Instant)>,
    talking: String,
}

impl WindowInner {
    /// Asked only while something fills the screen.
    pub(super) fn game_in_front(&mut self) -> bool {
        if !self.cfg.on(Flag::GameBar) {
            return false;
        }
        let fg = unsafe { GetForegroundWindow() };
        let id = fg.0 as isize;
        match self.game.front {
            Some((h, game, _)) if h == id => game,
            _ => {
                let game = crate::util::window_exe_path(fg)
                    .is_some_and(|p| crate::modules::games::is_game(&p));
                self.game.front = Some((id, game, Instant::now()));
                game
            }
        }
    }

    /// Runs once a second, never from the foreground hook.
    pub(super) fn game_bar_tick(&mut self) {
        let ready = matches!(self.game.front, Some((_, true, t)) if t.elapsed() >= WAIT);
        let want = ready
            && self.sm.fullscreen_hidden
            && !self.sm.manual_hidden
            && self.cfg.on(Flag::GameBar);
        if want && !self.game.on {
            self.game.on = true;
            self.aside = Default::default();
            self.set_click_through(true);
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ASIDE_ID);
                let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), 255, LWA_ALPHA);
            }
            self.paint();
        } else if !want {
            self.end_game_bar();
        }
    }

    pub(super) fn end_game_bar(&mut self) {
        self.game.front = None;
        if self.game.on {
            self.game.on = false;
            self.set_visible(false);
            self.set_click_through(false);
            self.last_region = (0, 0, 0, 0);
        }
    }

    /// People start and stop talking between two seconds.
    pub(super) fn game_bar_talkers(&mut self) {
        if self.game.on {
            let now = crate::ui::shell::talkers(&self.discord.snapshot());
            if now != self.game.talking {
                self.game.talking = now;
                self.paint();
            }
        }
    }

    pub(super) fn paint_game_bar(&mut self) {
        let f = self.frame();
        let data = self.shell_data(&f, &[]);
        self.d2d.begin_draw();
        let b = draw_game_bar(&self.d2d, &data, self.canvas_dip().0);
        let lost = matches!(self.d2d.end_draw(), Err(true));
        drop(data);
        self.last_part = (0, 0, self.canvas_px.0, self.canvas_px.1);
        if lost {
            self.d2d.recreate();
        }
        let s = self.scale();
        let r = (
            (b.x * s) as i32,
            0,
            ((b.x + b.w) * s).ceil() as i32,
            (b.h * s).ceil() as i32,
        );
        if r != self.last_region {
            self.last_region = r;
            unsafe {
                let _ = SetWindowRgn(self.hwnd, Some(CreateRectRgn(r.0, r.1, r.2, r.3)), false);
            }
        }
        self.set_visible(true);
    }
}
