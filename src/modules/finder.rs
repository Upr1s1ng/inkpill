//! Search from the command bar: one ranked list out of apps, windows, files, the clipboard,
//! settings and commands. Pure logic; `lookup` asks Windows for the raw material.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    App,
    Window,
    File,
    Folder,
    Clip,
    Setting,
    Command,
    Web,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Window => "Window",
            Self::File => "File",
            Self::Folder => "Folder",
            Self::Clip => "Clipboard",
            Self::Setting => "Setting",
            Self::Command => "Command",
            Self::Web => "Web search",
        }
    }
}

/// What Enter does with a result.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    /// An app, by its name in the shell's Applications folder.
    Launch(String),
    Open(String),
    Window(isize),
    /// Paste this text.
    Clip(String),
    /// A page of the Settings window, scrolled down to a row.
    Setting(u8, u16),
    /// Put the start of a command into the box (index into `command::HINTS`).
    Fill(u8),
    Web,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    pub act: Do,
    score: u32,
}

impl Hit {
    /// Where the picture beside it comes from: something the shell can draw an icon for.
    pub fn icon(&self) -> Option<String> {
        match &self.act {
            Do::Launch(id) => Some(format!("{APPS}{id}")),
            Do::Open(p) => Some(p.clone()),
            _ => None,
        }
    }
}

/// Prefix of an app's place in the shell.
pub const APPS: &str = "shell:AppsFolder\\";

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub name: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileHit {
    pub path: String,
    pub folder: bool,
}

/// A row of the Settings window: page, its name, the row's title and where it sits.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingRow {
    pub page: u8,
    pub page_name: &'static str,
    pub title: String,
    pub desc: String,
    pub y: u16,
}

/// What is searched besides files, which arrive on their own.
#[derive(Default)]
pub struct Sources<'a> {
    pub apps: &'a [App],
    pub windows: &'a [(isize, String)],
    pub settings: &'a [SettingRow],
    pub clips: Vec<&'a str>,
}

/// Results shown at once.
pub const MAX: usize = 8;
const WEB: u32 = 62;
/// Results that come in this soon after a key may still take the first place. Later ones line up
/// below it, so that Enter never opens something that slipped in under the finger.
const SETTLE: Duration = Duration::from_millis(150);

/// How well `text` answers `q` (lower case, trimmed); 0 = not at all.
fn score(q: &str, text: &str) -> u32 {
    let t = text.to_lowercase();
    if q.is_empty() || t.is_empty() {
        return 0;
    }
    if t == q {
        return 100;
    }
    if t.starts_with(q) {
        return 90;
    }
    let edge = |i: usize| {
        !t[..i]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    };
    if t.match_indices(q).any(|(i, _)| edge(i)) {
        return 80;
    }
    let words = || {
        t.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
    };
    let mut asked = q
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .peekable();
    if asked.peek().is_some() && asked.all(|a| words().any(|w| w.starts_with(a))) {
        return 70;
    }
    if q.chars().count() > 1
        && !q.contains(' ')
        && words()
            .filter_map(|w| w.chars().next())
            .collect::<String>()
            .starts_with(q)
    {
        return 65;
    }
    if q.chars().count() > 1 && t.contains(q) {
        return 45;
    }
    0
}

fn gather(query: &str, src: &Sources, files: &[FileHit]) -> Vec<Hit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let web = Hit {
        kind: Kind::Web,
        title: query.trim().trim_start_matches('?').trim().into(),
        detail: String::new(),
        act: Do::Web,
        score: WEB,
    };
    if q.starts_with('?') {
        return vec![web];
    }
    let mut all: Vec<Hit> = vec![web];
    let mut push = |kind, most: usize, mut found: Vec<Hit>| {
        found.retain(|h| h.score > 0);
        found.sort_by_key(|h| (std::cmp::Reverse(h.score), h.title.chars().count()));
        found.truncate(most);
        found.iter_mut().for_each(|h| h.kind = kind);
        all.append(&mut found);
    };
    let hit = |title: &str, detail: &str, act: Do, score: u32| Hit {
        kind: Kind::Web,
        title: title.into(),
        detail: detail.into(),
        act,
        score,
    };
    push(
        Kind::App,
        4,
        src.apps
            .iter()
            .map(|a| {
                let s = score(&q, &a.name);
                // Nobody looks for these by typing the program's name.
                let away = ["uninstall", "readme", "help"]
                    .iter()
                    .any(|w| a.name.to_lowercase().contains(w) && !q.contains(w));
                hit(
                    &a.name,
                    "",
                    Do::Launch(a.id.clone()),
                    if s == 0 {
                        0
                    } else if away {
                        20
                    } else {
                        s + 8
                    },
                )
            })
            .collect(),
    );
    push(
        Kind::Window,
        3,
        src.windows
            .iter()
            .map(|(h, t)| {
                hit(
                    t,
                    "",
                    Do::Window(*h),
                    match score(&q, t) {
                        0 => 0,
                        s => s + 4,
                    },
                )
            })
            .collect(),
    );
    push(
        Kind::Setting,
        2,
        src.settings
            .iter()
            .map(|r| {
                let s = score(&q, &r.title)
                    .max(score(&q, crate::i18n::tr(&r.title)))
                    .saturating_sub(6);
                let s = if s == 0 && q.len() > 3 {
                    score(&q, &r.desc).min(30)
                } else {
                    s
                };
                hit(&r.title, r.page_name, Do::Setting(r.page, r.y), s)
            })
            .collect(),
    );
    if q.chars().count() > 2 {
        push(
            Kind::Clip,
            2,
            src.clips
                .iter()
                .map(|c| {
                    let line = c
                        .trim()
                        .replace(['\r', '\n'], " ")
                        .chars()
                        .take(60)
                        .collect::<String>();
                    // Only the start of a long text is searched: this runs with every key.
                    let head: String = c.chars().take(4000).collect::<String>().to_lowercase();
                    hit(
                        &line,
                        "",
                        Do::Clip(c.to_string()),
                        if head.contains(&q) { 40 } else { 0 },
                    )
                })
                .collect(),
        );
    }
    let hints = crate::modules::command::suggest(query, 3);
    push(
        Kind::Command,
        3,
        hints
            .into_iter()
            .map(|i| {
                let h = &crate::modules::command::HINTS[i];
                // Typed past the command's name: filling it in would lose the rest.
                let s = if q.len() > h.fill.len() {
                    30
                } else if h.fill.starts_with(q.as_str()) {
                    85
                } else {
                    55
                };
                hit(h.example, h.what, Do::Fill(i as u8), s)
            })
            .collect(),
    );
    for (kind, folder, less) in [(Kind::File, false, 4), (Kind::Folder, true, 6)] {
        push(
            kind,
            4,
            files
                .iter()
                .filter(|f| f.folder == folder)
                .map(|f| {
                    let (dir, name) = f.path.rsplit_once('\\').unwrap_or(("", &f.path));
                    // Windows found it, if only by a word we would not have matched.
                    hit(
                        name,
                        dir,
                        Do::Open(f.path.clone()),
                        score(&q, name).max(34) - less,
                    )
                })
                .collect(),
        );
    }
    all.sort_by_key(|h| std::cmp::Reverse(h.score));
    // The web stays on offer however much this PC has.
    if let Some(i) = all
        .iter()
        .position(|h| h.kind == Kind::Web)
        .filter(|i| *i >= MAX)
    {
        all.swap(MAX - 1, i);
    }
    all.truncate(MAX);
    all
}

/// The list under the search box.
#[derive(Default)]
pub struct List {
    pub hits: Vec<Hit>,
    /// Row the arrow keys are on.
    pub sel: usize,
    query: String,
    files: Vec<FileHit>,
    typed: Option<Instant>,
}

impl List {
    /// The text in the box changed.
    pub fn search(&mut self, query: &str, src: &Sources) {
        if query != self.query {
            // The last files stay while the new ones are on their way, as far as they still fit.
            let q = query.trim().to_lowercase();
            self.files
                .retain(|f| score(&q, f.path.rsplit('\\').next().unwrap_or("")) > 0);
            self.query = query.into();
            self.typed = Some(Instant::now());
            self.sel = 0;
        }
        self.hits = gather(query, src, &self.files);
    }

    /// Files for `query` came in.
    pub fn files(&mut self, query: &str, files: Vec<FileHit>, src: &Sources) {
        if query != self.query {
            return;
        }
        self.files = files;
        let settled = self.typed.is_none_or(|t| t.elapsed() > SETTLE);
        let new = gather(query, src, &self.files);
        let old = std::mem::replace(&mut self.hits, new);
        if settled || self.sel > 0 {
            self.keep_place(&old);
        }
    }

    /// Leaves the first row and the chosen one where they were.
    fn keep_place(&mut self, old: &[Hit]) {
        for row in [0, self.sel] {
            let Some(was) = old.get(row) else { continue };
            let now = match self.hits.iter().position(|h| h.act == was.act) {
                Some(i) => self.hits.remove(i),
                None => was.clone(),
            };
            self.hits.insert(row.min(self.hits.len()), now);
        }
        self.hits.truncate(MAX);
    }

    pub fn step(&mut self, rows: usize, back: bool) {
        if rows > 0 {
            self.sel = (self.sel + if back { rows - 1 } else { 1 }) % rows;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> Vec<App> {
        [
            "Google Chrome",
            "Visual Studio Code",
            "Calculator",
            "Uninstall Chrome",
            "WhatsApp",
            "Paint",
        ]
        .map(|n| App {
            name: n.into(),
            id: format!("id.{n}"),
        })
        .to_vec()
    }

    fn file(p: &str) -> FileHit {
        FileHit {
            path: p.into(),
            folder: false,
        }
    }

    fn titles(q: &str, src: &Sources, files: &[FileHit]) -> Vec<String> {
        gather(q, src, files).into_iter().map(|h| h.title).collect()
    }

    #[test]
    fn better_matches_score_higher() {
        let s: Vec<u32> = [
            "Code",
            "Codec Pack",
            "VS Code",
            "Visual Studio Code Insiders",
            "Barcode",
        ]
        .iter()
        .map(|t| score("code", t))
        .collect();
        assert_eq!(s, [100, 90, 80, 80, 45]);
        assert_eq!(score("vsc", "Visual Studio Code"), 65);
        assert_eq!(score("studio vis", "Visual Studio Code"), 70);
        assert_eq!(score("é", "Écran"), 90);
        for (q, t) in [("zzz", "Code"), ("", "Code"), ("c", "abc"), ("--", "Code")] {
            assert_eq!(score(q, t), 0, "{q} {t}");
        }
    }

    #[test]
    fn apps_come_first_and_uninstallers_last() {
        let a = apps();
        let src = Sources {
            apps: &a,
            windows: &[(7, "Inbox - Google Chrome".into())],
            ..Default::default()
        };
        let t = titles("chrome", &src, &[file("C:\\x\\chrome notes.txt")]);
        assert_eq!(
            t[..3],
            ["Google Chrome", "chrome notes.txt", "Inbox - Google Chrome"]
        );
        assert_eq!(t.last().unwrap(), "Uninstall Chrome");
        let many: Vec<FileHit> = (0..9).map(|i| file(&format!("C:\\x\\paint {i}"))).collect();
        let windows: Vec<(isize, String)> = (0..9).map(|i| (i, format!("Paint {i}"))).collect();
        let full = gather(
            "paint",
            &Sources {
                apps: &a,
                windows: &windows,
                ..Default::default()
            },
            &many,
        );
        assert_eq!((full.len(), full[MAX - 1].kind), (MAX, Kind::Web));
        assert_eq!(titles("vsc", &src, &[])[0], "Visual Studio Code");
    }

    #[test]
    fn a_question_goes_to_the_web() {
        let a = apps();
        let src = Sources {
            apps: &a,
            ..Default::default()
        };
        for q in [
            "how tall is the eiffel tower",
            "atsa",
            "? paint",
            "play some jazz",
        ] {
            assert_eq!(
                gather(q, &src, &[file("C:\\eiffel.txt")])[0].act,
                Do::Web,
                "{q}"
            );
        }
        assert_eq!(titles("? paint", &src, &[]), ["paint"]);
        assert!(gather("  ", &src, &[]).is_empty());
    }

    #[test]
    fn clips_settings_and_commands_are_found() {
        let rows = [SettingRow {
            page: 3,
            page_name: "Alerts",
            title: "Quiet hours".into(),
            desc: "No peeks at night".into(),
            y: 40,
        }];
        let src = Sources {
            settings: &rows,
            clips: vec!["Table for four\n7 pm", "x"],
            ..Default::default()
        };
        assert_eq!(gather("quiet", &src, &[])[0].act, Do::Setting(3, 40));
        assert!(gather("four", &src, &[])
            .iter()
            .any(|h| h.kind == Kind::Clip && h.title == "Table for four 7 pm"));
        assert_eq!(gather("snip", &src, &[])[0].kind, Kind::Command);
        // What was typed after a command's name is not thrown away by Enter.
        assert_eq!(gather("weather in rome", &src, &[])[0].kind, Kind::Web);
    }

    #[test]
    fn late_files_do_not_push_the_first_row_away() {
        let src = Sources::default();
        let mut l = List::default();
        l.search("invoice", &src);
        assert_eq!(l.hits[0].act, Do::Web);
        l.files("invoice", vec![file("C:\\d\\invoice.pdf")], &src);
        assert_eq!(l.hits[0].title, "invoice.pdf", "quick answers may lead");
        l.typed = Instant::now().checked_sub(SETTLE * 2);
        l.files(
            "invoice",
            vec![file("C:\\d\\invoice.pdf"), file("C:\\a\\invoice")],
            &src,
        );
        assert_eq!(l.hits[0].title, "invoice.pdf", "later ones line up");
        l.sel = 2;
        let on = l.hits[2].clone();
        l.files(
            "invoice",
            vec![
                file("C:\\d\\invoice.pdf"),
                file("C:\\a\\invoice"),
                file("C:\\a\\invoice 2"),
            ],
            &src,
        );
        assert_eq!(l.hits[2], on, "the chosen row stays under the finger");
        l.files("other", vec![], &src);
        assert_eq!(l.hits[2], on, "answers to an older question are ignored");
    }

    #[test]
    fn arrows_wrap() {
        let mut l = List::default();
        l.step(3, true);
        assert_eq!(l.sel, 2);
        l.step(3, false);
        assert_eq!(l.sel, 0);
        l.step(0, false);
        assert_eq!(l.sel, 0);
    }
}
