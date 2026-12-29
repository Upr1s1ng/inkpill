//! The search list under the command bar: feeds it, moves through it and opens what was picked.

use super::*;
use crate::modules::finder::{Do, FileHit, Sources, MAX};
use crate::modules::{lookup, winlist};

impl WindowInner {
    /// The box got the keyboard.
    pub(super) fn open_search(&mut self) {
        lookup::warm_up();
        self.find_rows = None;
    }

    fn with_sources(&mut self, f: impl FnOnce(&mut crate::modules::finder::List, &Sources)) {
        let mut list = std::mem::take(&mut self.live_info.finder);
        let (apps, windows) = (lookup::apps(), winlist::list());
        let src = Sources {
            apps: &apps,
            windows: &windows,
            settings: self.find_rows.as_deref().unwrap_or(&[]),
            clips: self
                .clipboard
                .entries
                .iter()
                .filter(|e| e.image.is_none())
                .map(|e| e.text.as_str())
                .collect(),
        };
        f(&mut list, &src);
        lookup::want_icons(list.hits.iter().filter_map(|h| h.icon()).collect());
        self.live_info.finder = list;
    }

    /// The text in the box changed.
    pub(super) fn search_changed(&mut self) {
        let q = self.search_text.clone();
        self.with_sources(|l, src| l.search(&q, src));
        if !q.trim_start().starts_with('?') && !q.trim().is_empty() {
            lookup::files(&q);
        }
    }

    /// Apps or icons came in.
    pub(super) fn refresh_search(&mut self) {
        if self.searching() {
            let q = self.search_text.clone();
            self.with_sources(|l, src| l.search(&q, src));
        }
    }

    pub(super) fn on_files(&mut self, query: &str, files: Vec<FileHit>) {
        self.with_sources(|l, src| l.files(query, files, src));
    }

    pub(super) fn searching(&self) -> bool {
        self.focused_input == Some(0)
            && self.sm.state == IslandState::Expanded
            && self.sm.active_tab == ExpandedTab::Today
            && !self.search_text.trim().is_empty()
    }

    /// Panel height the list needs; 0 while nobody searches.
    pub(super) fn search_height(&self) -> f32 {
        if !self.searching() {
            return 0.0;
        }
        116.0
            + 16.0
            + crate::ui::shell::FIND_ROW * MAX as f32
            + if self.command().is_some() { 48.0 } else { 0.0 }
    }

    fn command(&self) -> Option<Command> {
        command::parse(&self.search_text, &self.shortcuts.items)
    }

    /// Up or Down in the search box. False = the key is not for the list.
    pub(super) fn step_search(&mut self, back: bool) -> bool {
        if !self.searching() {
            return false;
        }
        let rows = self.live_info.finder.hits.len() + self.command().is_some() as usize;
        self.live_info.finder.step(rows, back);
        self.paint();
        true
    }

    /// Enter in the search box: the chosen row, or its folder with Ctrl held.
    pub(super) fn submit_search(&mut self, folder: bool) {
        let above = self.command().is_some() as usize;
        match self.live_info.finder.sel.checked_sub(above) {
            None => self.handle_action(UiAction::SubmitSearch),
            Some(i) if folder => self.handle_action(UiAction::FoundFolder(i as u8)),
            Some(i) if i < self.live_info.finder.hits.len() => {
                self.handle_action(UiAction::Found(i as u8))
            }
            Some(_) => self.handle_action(UiAction::SubmitSearch),
        }
    }

    pub(super) fn open_found(&mut self, i: u8, cfg: &AppConfig) {
        let Some(hit) = self.live_info.finder.hits.get(i as usize).cloned() else {
            return;
        };
        let done = match hit.act {
            Do::Launch(id) => command::launch(&format!("{}{id}", crate::modules::finder::APPS)),
            Do::Open(path) => command::launch(&path),
            Do::Window(h) => winlist::focus(h),
            Do::Fill(i) => return self.handle_action(UiAction::FillSearch(i)),
            Do::Web => {
                open_google_search(command::search_query(&self.search_text));
                true
            }
            Do::Setting(page, y) => {
                self.live_info.find.clear();
                (self.settings_page, self.settings_scroll) = (page, y as usize);
                self.open_settings_window();
                true
            }
            Do::Clip(text) => {
                self.clipboard.copy_to_clipboard(self.hwnd, &text);
                self.search_text.clear();
                self.paste_back(cfg);
                true
            }
        };
        self.end_search(cfg);
        if !done {
            self.sm
                .show_peek(PeekKind::Notice, "Couldn't open", hit.title, cfg);
        }
    }

    pub(super) fn show_found_folder(&mut self, i: u8, cfg: &AppConfig) {
        let path = match self.live_info.finder.hits.get(i as usize).map(|h| &h.act) {
            Some(Do::Open(p)) => Some(p.clone()),
            Some(Do::Launch(id)) => lookup::app_file(id),
            _ => None,
        };
        if let Some(p) = path {
            self.shelf.reveal_item(&p);
            self.end_search(cfg);
        }
    }

    fn end_search(&mut self, cfg: &AppConfig) {
        self.search_text.clear();
        self.live_info.finder = Default::default();
        self.set_smart_focus(None);
        self.sm.collapse(cfg);
    }
}
