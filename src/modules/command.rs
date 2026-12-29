//! The Home search box as a command bar.
//!
//! Anything typed there is first tried as, in order: a timer (`t 20m tea`), the
//! stopwatch (`sw`), `open <app>`, a unit or currency conversion (`5 km to mi`,
//! `100 usd to eur`), `X% of Y`, and plain maths (`12*8.5`, `sqrt(2)^3`).
//! Anything else is a normal web search, and a leading `?` forces one.
//!
//! [`parse`] is pure (it only reads the exchange-rate cache), so the result row
//! can be recomputed on every repaint while the user types.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::modules::rates;
use crate::modules::shortcuts::AppShortcut;
use crate::modules::timer::QUICK_MAX_SECS;

#[derive(Debug, Clone, PartialEq)]
pub enum CmdKind {
    /// Custom accent colour (0xRRGGBB).
    Accent(u32),
    /// City for the Home weather card; empty switches it off.
    City(String),
    Calc,
    Convert,
    Timer { secs: u64, label: String },
    Stopwatch,
    Open { target: String },
    Power(PowerAction),
    Focus { hwnd: isize },
    PlayPlaylist { id: String },
    /// Spotify: search and play / queue the top match, or move playback to a device.
    SpotifySearch { query: String, queue: bool },
    SpotifyDevice { name: String },
    /// Take a colour from the screen.
    PickColor,
    /// Translate `text` to language code `to`.
    Translate { text: String, to: &'static str },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PowerAction {
    Lock,
    Sleep,
    Restart,
    Shutdown,
    SignOut,
}

impl PowerAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock this PC",
            Self::Sleep => "Sleep",
            Self::Restart => "Restart in 10 s",
            Self::Shutdown => "Shut down in 10 s",
            Self::SignOut => "Sign out",
        }
    }

    /// Runs the action. Restart / shutdown wait 10 s so `shutdown /a` can still cancel them.
    pub fn run(self) -> bool {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        let args: &[&str] = match self {
            Self::Lock => &["user32.dll,LockWorkStation"],
            Self::Sleep => &["powrprof.dll,SetSuspendState", "0,1,0"],
            Self::Restart => return shutdown(&["/r", "/t", "10"]),
            Self::Shutdown => return shutdown(&["/s", "/t", "10"]),
            Self::SignOut => return shutdown(&["/l"]),
        };
        std::process::Command::new("rundll32.exe").args(args).creation_flags(NO_WINDOW).spawn().is_ok()
    }
}

fn shutdown(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("shutdown.exe").args(args).creation_flags(0x0800_0000).spawn().is_ok()
}

fn parse_power(s: &str) -> Option<Command> {
    let a = match s.to_ascii_lowercase().as_str() {
        "lock" => PowerAction::Lock,
        "sleep" => PowerAction::Sleep,
        "restart" | "reboot" => PowerAction::Restart,
        "shutdown" | "shut down" | "power off" => PowerAction::Shutdown,
        "sign out" | "signout" | "log out" | "logout" => PowerAction::SignOut,
        _ => return None,
    };
    Some(Command::new(CmdKind::Power(a), a.label().into(), "Enter to run"))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub kind: CmdKind,
    /// Headline of the result row: "= 102", "= 3.106856 mi", "Start 20m timer".
    pub title: String,
    /// What Enter does, shown at the right of the row.
    pub hint: &'static str,
    /// Text Enter puts on the clipboard (maths and conversions).
    pub copy: Option<String>,
    /// Needs exchange rates (a fetch may be in flight).
    pub uses_rates: bool,
}

impl Command {
    fn new(kind: CmdKind, title: String, hint: &'static str) -> Self {
        Self { kind, title, hint, copy: None, uses_rates: false }
    }
}

/// The command the text means, or `None` for a plain web search.
pub fn parse(input: &str, shortcuts: &[AppShortcut]) -> Option<Command> {
    let s = input.trim();
    if s.is_empty() || s.starts_with('?') {
        return None;
    }
    parse_timer(s)
        .or_else(|| parse_setting(s))
        .or_else(|| parse_power(s))
        .or_else(|| parse_tool(s))
        .or_else(|| parse_open(s, shortcuts))
        .or_else(|| parse_convert(s))
        .or_else(|| parse_percent_of(s))
        .or_else(|| parse_calc(s))
}

/// Something the command bar can do, for the list that shows while typing.
pub struct Hint {
    /// What a click puts in the box.
    pub fill: &'static str,
    pub example: &'static str,
    pub what: &'static str,
    /// More words that lead here.
    words: &'static str,
}

const fn hint(fill: &'static str, example: &'static str, what: &'static str, words: &'static str) -> Hint {
    Hint { fill, example, what, words }
}

#[rustfmt::skip]
pub const HINTS: [Hint; 41] = [
    hint("t ", "t 20m tea", "Start a timer", "timer countdown alarm remind"),
    hint("sw", "sw", "Start the stopwatch", "stopwatch"),
    hint("12*8.5", "12*8.5", "Work something out", "calculate calculator maths sum"),
    hint("5 km to mi", "5 km to mi", "Convert units", "units miles kg pounds celsius"),
    hint("20 usd to eur", "20 usd to eur", "Convert money", "currency exchange rate money"),
    hint("open ", "open notepad", "Open an app or a website", "app launch run website"),
    hint("win ", "win chrome", "Switch to a window", "window switch"),
    hint("next", "next", "Next event in your calendar", "agenda calendar event meeting"),
    hint("join", "join", "Join the next meeting", "meeting call teams zoom"),
    hint("sp ", "sp clair de lune", "Play a song on Spotify", "spotify song music"),
    hint("play ", "play road trip", "Play one of your playlists", "playlist spotify"),
    hint("queue ", "queue clair de lune", "Add a song to the queue", "spotify"),
    hint("device ", "device kitchen", "Move Spotify to another device", "spotify speaker"),
    hint("weather ", "weather paris", "Weather in a city", "forecast rain temperature"),
    hint("tr ", "tr good night to german", "Translate", "translate language"),
    hint("snip", "snip", "Take a screenshot", "screenshot capture"),
    hint("pick", "pick", "Pick a colour from the screen", "colour color eyedropper"),
    hint("color ", "color #ff8800", "Colour as hex, RGB and HSL", "colour hex rgb"),
    hint(":", ":fire", "Emoji", "emoji smiley"),
    hint("date +30d", "date +30d", "Date in a while", "days weeks"),
    hint("days until ", "days until 2030-01-01", "Days until a date", "countdown"),
    hint("battery", "battery", "Battery level", "charge"),
    hint("ram", "ram", "Memory and disk in use", "memory disk space"),
    hint("uptime", "uptime", "Time since the last start", ""),
    hint("pw 20", "pw 20", "Random password", "password"),
    hint("uuid", "uuid", "Random id", "guid"),
    hint("flip", "flip", "Flip a coin", "coin toss"),
    hint("roll 2d6", "roll 2d6", "Roll dice", "dice"),
    hint("count ", "count some words", "Count words and letters", "words characters"),
    hint("upper ", "upper hello", "Change upper and lower case", "lower title slug case"),
    hint("b64 ", "b64 hello", "Encode as Base64", "base64 encode"),
    hint("255 to hex", "255 to hex", "Convert a number to hex or binary", "hex binary"),
    hint("set city ", "set city paris", "City for the weather card", "weather"),
    hint("set accent #", "set accent #ff8800", "Accent colour", "colour color theme"),
    hint("lock", "lock", "Lock this PC", ""),
    hint("sleep", "sleep", "Put this PC to sleep", ""),
    hint("restart", "restart", "Restart this PC", "reboot"),
    hint("shutdown", "shutdown", "Shut this PC down", "power off"),
    hint("sign out", "sign out", "Sign out of Windows", "log out logout"),
    hint("lorem 20", "lorem 20", "Filler text", ""),
    hint("epoch", "epoch", "Unix time", "timestamp"),
];

/// Indices into `HINTS` that fit what is typed so far, best first, at most `max`.
pub fn suggest(input: &str, max: usize) -> Vec<usize> {
    let q = input.trim_start().to_lowercase();
    let word = q.trim_end();
    if word.is_empty() || word.starts_with('?') {
        return Vec::new();
    }
    let begins = |h: &Hint| h.fill.starts_with(q.as_str()) || (h.fill.ends_with(' ') && q.starts_with(h.fill));
    let about = |h: &Hint| {
        !word.contains(' ') && word.len() > 1 && h.what.to_lowercase().split(' ').chain(h.words.split(' ')).any(|w| w.starts_with(word))
    };
    let mut out: Vec<usize> = (0..HINTS.len()).filter(|i| begins(&HINTS[*i])).collect();
    out.extend((0..HINTS.len()).filter(|i| !begins(&HINTS[*i]) && about(&HINTS[*i])));
    out.truncate(max);
    out
}

#[cfg(test)]
mod hint_tests {
    use super::*;

    fn fills(q: &str) -> Vec<&'static str> {
        suggest(q, 5).into_iter().map(|i| HINTS[i].fill).collect()
    }

    #[test]
    fn typing_finds_commands_by_name_and_by_what_they_do() {
        assert_eq!(fills("t")[0], "t ");
        assert_eq!(fills("sp")[0], "sp ");
        assert_eq!(fills("timer"), ["t "]);
        assert_eq!(fills("screenshot"), ["snip"]);
        assert!(fills("colour").contains(&"pick"));
        assert_eq!(fills("SP clair"), ["sp "]);
        assert!(fills("s").len() == 5);
        for none in ["", "  ", "?timer", "how tall is the eiffel tower"] {
            assert!(fills(none).is_empty(), "{none}");
        }
    }

    /// The list may only promise what the command bar does. Left out: commands that need this
    /// PC's windows, calendar or playlists, or the network.
    #[test]
    fn every_example_is_a_real_command() {
        for h in HINTS.iter().filter(|h| !["win ", "next", "join", "play ", "weather ", "20 usd to eur"].contains(&h.fill)) {
            assert!(parse(h.example, &[]).is_some(), "{}", h.example);
        }
    }
}

/// The web-search text for `input` (a leading `?` is dropped).
pub fn search_query(input: &str) -> &str {
    let s = input.trim();
    s.strip_prefix('?').map(str::trim).unwrap_or(s)
}

/// Opens a path, URL, protocol (`ms-settings:`) or program. True on success.
pub fn launch(target: &str) -> bool {
    if target.trim().is_empty() {
        return false;
    }
    let t = HSTRING::from(target);
    let r = unsafe { ShellExecuteW(Some(HWND::default()), PCWSTR::null(), &t, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    r.0 as isize > 32
}

fn split_word(s: &str) -> (&str, &str) {
    match s.find(char::is_whitespace) {
        Some(i) => (&s[..i], s[i..].trim_start()),
        None => (s, ""),
    }
}

/// `set accent #ff8800` and `set city colombo`: settings that need typing.
fn parse_setting(s: &str) -> Option<Command> {
    let (set, rest) = split_word(s);
    if !set.eq_ignore_ascii_case("set") {
        return None;
    }
    let (word, rest) = split_word(rest);
    match word.to_ascii_lowercase().as_str() {
        "accent" => {
            let hex = rest.trim_start_matches('#');
            let ok = hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit());
            let rgb = u32::from_str_radix(hex, 16).ok().filter(|_| ok)?;
            Some(Command::new(CmdKind::Accent(rgb), format!("Use #{} as the accent colour", hex.to_uppercase()), "Enter to apply"))
        }
        "city" if rest.eq_ignore_ascii_case("off") => {
            Some(Command::new(CmdKind::City(String::new()), "Turn Home weather off".into(), "Enter to apply"))
        }
        "city" if rest.len() > 1 => {
            let city: String = rest.chars().filter(|c| !c.is_control()).take(60).collect();
            Some(Command::new(CmdKind::City(city.clone()), format!("Show {city}'s weather on Home"), "Enter to apply"))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Timers
// ---------------------------------------------------------------------------

fn parse_timer(s: &str) -> Option<Command> {
    let (word, rest) = split_word(s);
    match word.to_ascii_lowercase().as_str() {
        "sw" | "stopwatch" if rest.is_empty() || rest.eq_ignore_ascii_case("start") => {
            Some(Command::new(CmdKind::Stopwatch, "Start stopwatch".into(), "Enter to start"))
        }
        "t" | "timer" => {
            let (secs, label) = parse_duration_prefix(rest)?;
            let words = fmt_words(secs);
            let title = if label.is_empty() { format!("Start {words} timer") } else { format!("Start {words} timer · {label}") };
            Some(Command::new(CmdKind::Timer { secs, label }, title, "Enter to start"))
        }
        _ => None,
    }
}

fn unit_secs(u: &str) -> Option<u64> {
    Some(match u {
        "s" | "sec" | "secs" | "second" | "seconds" => 1,
        "m" | "min" | "mins" | "minute" | "minutes" => 60,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
        _ => return None,
    })
}

/// One duration word: "20m", "1h30m", "1.5h", "90s", "1:30" or a bare "25"
/// (minutes). The flag is true for the bare form.
fn duration_token(tok: &str) -> Option<(f64, bool)> {
    if tok.contains(':') {
        let parts = tok.split(':').map(|p| p.parse::<u64>().ok()).collect::<Option<Vec<u64>>>()?;
        let secs = match parts.as_slice() {
            [m, s] if *s < 60 => m.saturating_mul(60).saturating_add(*s),
            [h, m, s] if *m < 60 && *s < 60 => h.saturating_mul(3600).saturating_add(m * 60 + s),
            _ => return None,
        };
        return Some((secs as f64, false));
    }
    let b = tok.as_bytes();
    let (mut i, mut total, mut groups, mut bare) = (0usize, 0.0f64, 0, false);
    while i < b.len() {
        let st = i;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
            i += 1;
        }
        if st == i {
            return None;
        }
        let num: f64 = tok[st..i].parse().ok()?;
        let ust = i;
        while i < b.len() && b[i].is_ascii_alphabetic() {
            i += 1;
        }
        let unit = tok[ust..i].to_ascii_lowercase();
        let mult = if unit.is_empty() {
            if groups == 0 && i == b.len() {
                bare = true;
                60
            } else {
                return None;
            }
        } else {
            unit_secs(&unit)?
        };
        total += num * mult as f64;
        groups += 1;
    }
    (groups > 0).then_some((total, bare))
}

/// The leading duration of `rest` and whatever follows it as a label.
fn parse_duration_prefix(rest: &str) -> Option<(u64, String)> {
    let toks: Vec<&str> = rest.split_whitespace().collect();
    let (mut total, bare) = duration_token(toks.first()?)?;
    let mut used = 1;
    if bare {
        // "20 min": a bare number followed by a unit word.
        if let Some(mult) = toks.get(1).and_then(|u| unit_secs(&u.to_ascii_lowercase())) {
            total *= mult as f64 / 60.0;
            used = 2;
        }
    } else {
        // "1h 30m": further parts that carry a unit add up.
        while let Some((extra, false)) = toks.get(used).and_then(|t| duration_token(t)) {
            total += extra;
            used += 1;
        }
    }
    let secs = total.round();
    if !(1.0..=QUICK_MAX_SECS as f64).contains(&secs) {
        return None;
    }
    Some((secs as u64, toks[used..].join(" ")))
}

/// "1h 30m", "20m", "45s".
pub fn fmt_words(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(format!("{h}h"));
    }
    if m > 0 {
        parts.push(format!("{m}m"));
    }
    if s > 0 || parts.is_empty() {
        parts.push(format!("{s}s"));
    }
    parts.join(" ")
}

// ---------------------------------------------------------------------------
// open <something>
// ---------------------------------------------------------------------------

const ALIASES: &[(&[&str], &str, &str)] = &[
    (&["settings"], "ms-settings:", "Settings"),
    (&["task manager", "taskmgr"], "taskmgr.exe", "Task Manager"),
    (&["calculator", "calc"], "calc.exe", "Calculator"),
    (&["notepad"], "notepad.exe", "Notepad"),
    (&["paint", "mspaint"], "mspaint.exe", "Paint"),
    (&["terminal", "windows terminal"], "wt.exe", "Terminal"),
    (&["cmd", "command prompt"], "cmd.exe", "Command Prompt"),
    (&["powershell"], "powershell.exe", "PowerShell"),
    (&["explorer", "files", "file explorer"], "explorer.exe", "File Explorer"),
    (&["control panel", "control"], "control.exe", "Control Panel"),
    (&["snipping tool", "snip"], "ms-screenclip:", "Snipping Tool"),
    (&["downloads"], "shell:Downloads", "Downloads"),
    (&["documents"], "shell:Personal", "Documents"),
    (&["pictures"], "shell:My Pictures", "Pictures"),
    (&["desktop"], "shell:Desktop", "Desktop"),
];

const FILE_EXTS: &[&str] = &[
    "exe", "msc", "cpl", "lnk", "txt", "bat", "cmd", "ps1", "pdf", "doc", "docx", "xls", "xlsx", "png", "jpg", "jpeg", "gif", "zip",
    "msi", "dll", "log", "ini", "json", "md", "csv",
];

fn parse_open(s: &str, shortcuts: &[AppShortcut]) -> Option<Command> {
    let (word, rest) = split_word(s);
    if rest.is_empty() || !matches!(word.to_ascii_lowercase().as_str(), "open" | "launch" | "run") {
        return None;
    }
    let (name, target) = resolve_open(rest, shortcuts);
    Some(Command::new(CmdKind::Open { target }, format!("Open {name}"), "Enter to open"))
}

/// (display name, what to hand to ShellExecute).
fn resolve_open(query: &str, shortcuts: &[AppShortcut]) -> (String, String) {
    let q = query.trim();
    let lq = q.to_lowercase();
    // 1. A pinned quick-launch entry (exact name first, then prefix).
    let pinned = shortcuts
        .iter()
        .find(|s| s.name.to_lowercase() == lq)
        .or_else(|| shortcuts.iter().find(|s| s.name.to_lowercase().starts_with(&lq)));
    if let Some(sc) = pinned {
        return (sc.name.clone(), sc.target.clone());
    }
    // 2. Well-known Windows tools and folders.
    for (names, target, label) in ALIASES {
        if names.contains(&lq.as_str()) {
            return ((*label).to_string(), (*target).to_string());
        }
    }
    // 3. A bare domain like "github.com" is a website, not a file.
    if looks_like_domain(&lq) {
        return (q.to_string(), format!("https://{q}"));
    }
    // 4. Whatever was typed: a URL, a path or a program name (unknown URL schemes are refused).
    let target = if scheme_allowed(q) { q.to_string() } else { String::new() };
    (q.to_string(), target)
}

/// Typed text may be a path or program, or a URL with a known-safe scheme; `javascript:`,
/// `ms-msdt:`, `search-ms:` and friends are not launched.
fn scheme_allowed(t: &str) -> bool {
    let Some((scheme, _)) = t.split_once(':') else { return true };
    // `C:\dir` (single letter) and anything with a path separator first is a file path.
    if scheme.len() == 1 || scheme.contains(['/', '\\']) || scheme.contains(char::is_whitespace) {
        return true;
    }
    matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "mailto" | "ms-settings" | "steam" | "spotify" | "discord")
}

fn looks_like_domain(s: &str) -> bool {
    if s.contains(char::is_whitespace) || s.contains('\\') || s.contains(':') {
        return false;
    }
    let host = s.split('/').next().unwrap_or(s);
    let Some((name, tld)) = host.rsplit_once('.') else {
        return false;
    };
    !name.is_empty()
        && (2..=6).contains(&tld.len())
        && tld.chars().all(|c| c.is_ascii_alphabetic())
        && !FILE_EXTS.contains(&tld)
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

// ---------------------------------------------------------------------------
// Number formatting
// ---------------------------------------------------------------------------

fn trim_zeros(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

/// `v` with about `sig` significant digits and no trailing zeros.
pub fn fmt_sig(v: f64, sig: i32) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let a = v.abs();
    if a >= 1e15 || a < 1e-6 {
        let s = format!("{:.6e}", v);
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        return format!("{}e{}", trim_zeros(m), e);
    }
    let mag = a.log10().floor() as i32;
    let decimals = (sig - 1 - mag).clamp(0, 12) as usize;
    let s = trim_zeros(&format!("{v:.decimals$}"));
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

/// Adds thousands separators to the integer part ("1234567.5" -> "1,234,567.5").
pub fn group(s: &str) -> String {
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", s),
    };
    if rest.contains('e') {
        return s.to_string();
    }
    let (int, frac) = match rest.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (rest, None),
    };
    let mut out = String::new();
    for (n, ch) in int.chars().enumerate() {
        if n > 0 && (int.len() - n) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    match frac {
        Some(f) => format!("{sign}{out}.{f}"),
        None => format!("{sign}{out}"),
    }
}

fn fmt_money(v: f64) -> String {
    if v.abs() >= 1.0 {
        group(&format!("{v:.2}"))
    } else {
        fmt_sig(v, 4)
    }
}

fn parse_num(s: &str) -> Option<f64> {
    let v: f64 = s.trim().replace(',', "").parse().ok()?;
    v.is_finite().then_some(v)
}

// ---------------------------------------------------------------------------
// Maths
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Id(String),
    Op(char),
    LParen,
    RParen,
}

fn tokenize(s: &str) -> Option<Vec<Tok>> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        match c {
            c if c.is_whitespace() => i += 1,
            '0'..='9' | '.' => {
                let mut num = String::new();
                while i < cs.len() {
                    let d = cs[i];
                    if d.is_ascii_digit() || d == '.' {
                        num.push(d);
                        i += 1;
                    } else if d == ',' && cs.get(i + 1..i + 4).is_some_and(|g| g.iter().all(char::is_ascii_digit)) && !cs.get(i + 4).is_some_and(char::is_ascii_digit) {
                        i += 1; // thousands separator: 1,200
                    } else {
                        break;
                    }
                }
                // Exponent: 1e3, 2.5E-4 (only when digits follow).
                if matches!(cs.get(i), Some('e' | 'E')) {
                    let mut j = i + 1;
                    if matches!(cs.get(j), Some('+' | '-')) {
                        j += 1;
                    }
                    if cs.get(j).is_some_and(char::is_ascii_digit) {
                        num.extend(&cs[i..j]);
                        i = j;
                        while cs.get(i).is_some_and(char::is_ascii_digit) {
                            num.push(cs[i]);
                            i += 1;
                        }
                    }
                }
                out.push(Tok::Num(num.parse().ok()?));
            }
            'a'..='z' | 'A'..='Z' | '_' => {
                let st = i;
                while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                    i += 1;
                }
                out.push(Tok::Id(cs[st..i].iter().collect::<String>().to_ascii_lowercase()));
            }
            '*' if cs.get(i + 1) == Some(&'*') => {
                out.push(Tok::Op('^'));
                i += 2;
            }
            '+' | '-' | '*' | '/' | '%' | '^' => {
                out.push(Tok::Op(c));
                i += 1;
            }
            '×' | '·' => {
                out.push(Tok::Op('*'));
                i += 1;
            }
            '÷' => {
                out.push(Tok::Op('/'));
                i += 1;
            }
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            _ => return None,
        }
    }
    Some(out)
}

fn constant(name: &str) -> Option<f64> {
    match name {
        "pi" => Some(std::f64::consts::PI),
        "e" => Some(std::f64::consts::E),
        "tau" => Some(std::f64::consts::TAU),
        _ => None,
    }
}

fn function(name: &str) -> Option<fn(f64) -> f64> {
    match name {
        "sqrt" => Some(f64::sqrt),
        "cbrt" => Some(f64::cbrt),
        "abs" => Some(f64::abs),
        "sin" => Some(f64::sin),
        "cos" => Some(f64::cos),
        "tan" => Some(f64::tan),
        "asin" => Some(f64::asin),
        "acos" => Some(f64::acos),
        "atan" => Some(f64::atan),
        "ln" => Some(f64::ln),
        "log" => Some(f64::log10),
        "log2" => Some(f64::log2),
        "exp" => Some(f64::exp),
        "round" => Some(f64::round),
        "floor" => Some(f64::floor),
        "ceil" => Some(f64::ceil),
        _ => None,
    }
}

struct Parser {
    t: Vec<Tok>,
    p: usize,
    /// Operators, functions and percent signs seen: zero means "just a number".
    ops: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.p)
    }

    /// Can a number, name or "(" start at token `i`?
    fn operand_at(&self, i: usize) -> bool {
        matches!(self.t.get(i), Some(Tok::Num(_) | Tok::Id(_) | Tok::LParen))
    }

    fn expr(&mut self) -> Option<f64> {
        let (mut v, _) = self.term()?;
        while let Some(Tok::Op(c @ ('+' | '-'))) = self.peek() {
            let c = *c;
            self.p += 1;
            self.ops += 1;
            let (r, only_pct) = self.term()?;
            // "100 + 10%" means 100 + 10% of 100.
            let r = if only_pct { v * r } else { r };
            v = if c == '+' { v + r } else { v - r };
        }
        Some(v)
    }

    /// Returns the value and whether the term was nothing but a percentage.
    fn term(&mut self) -> Option<(f64, bool)> {
        let (mut v, mut only_pct) = self.factor()?;
        loop {
            match self.peek() {
                Some(Tok::Op(c @ ('*' | '/' | '%'))) => {
                    let c = *c;
                    self.p += 1;
                    self.ops += 1;
                    let (r, _) = self.factor()?;
                    v = match c {
                        '*' => v * r,
                        '/' => v / r,
                        _ => v % r,
                    };
                    only_pct = false;
                }
                // Implicit multiplication: "2pi", "3(4+5)".
                Some(Tok::LParen) => {
                    self.ops += 1;
                    let (r, _) = self.factor()?;
                    v *= r;
                    only_pct = false;
                }
                Some(Tok::Id(n)) if constant(n).is_some() => {
                    self.ops += 1;
                    let (r, _) = self.factor()?;
                    v *= r;
                    only_pct = false;
                }
                _ => return Some((v, only_pct)),
            }
        }
    }

    /// A unary expression with an optional postfix percent ("15%").
    fn factor(&mut self) -> Option<(f64, bool)> {
        let mut v = self.unary()?;
        let mut pct = false;
        // "%" is a modulo only when an operand follows; otherwise it is "percent".
        if matches!(self.peek(), Some(Tok::Op('%'))) && !self.operand_at(self.p + 1) {
            self.p += 1;
            self.ops += 1;
            v /= 100.0;
            pct = true;
        }
        Some((v, pct))
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.p += 1;
                Some(-self.unary()?)
            }
            Some(Tok::Op('+')) => {
                self.p += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.primary()?;
        if matches!(self.peek(), Some(Tok::Op('^'))) {
            self.p += 1;
            self.ops += 1;
            // Right associative, and "2^-1" works because the exponent is a unary.
            let exp = self.unary()?;
            return Some(base.powf(exp));
        }
        Some(base)
    }

    fn primary(&mut self) -> Option<f64> {
        match self.t.get(self.p)?.clone() {
            Tok::Num(n) => {
                self.p += 1;
                Some(n)
            }
            Tok::LParen => {
                self.p += 1;
                let v = self.expr()?;
                self.close()?;
                Some(v)
            }
            Tok::Id(name) => {
                self.p += 1;
                if let Some(c) = constant(&name) {
                    return Some(c);
                }
                let f = function(&name)?;
                self.ops += 1;
                let arg = if matches!(self.peek(), Some(Tok::LParen)) {
                    self.p += 1;
                    let v = self.expr()?;
                    self.close()?;
                    v
                } else {
                    self.unary()?
                };
                Some(f(arg))
            }
            _ => None,
        }
    }

    fn close(&mut self) -> Option<()> {
        if matches!(self.peek(), Some(Tok::RParen)) {
            self.p += 1;
            Some(())
        } else {
            None
        }
    }
}

/// Evaluates `s`. The flag says the expression did real work (an operator or
/// function) rather than being a lone number or constant.
pub fn eval(s: &str) -> Option<(f64, bool)> {
    let fixed = decimal_commas(s);
    let t = tokenize(&fixed)?;
    if t.is_empty() {
        return None;
    }
    let mut p = Parser { t, p: 0, ops: 0 };
    let v = p.expr()?;
    (p.p == p.t.len() && v.is_finite()).then_some((v, p.ops > 0))
}

/// Locale decimal commas: "2,5*2" -> "2.5*2". Only a comma between digits with 1-2 digits
/// after it (and no dot anywhere) is a decimal mark; "1,000" stays a thousands separator.
fn decimal_commas(s: &str) -> String {
    if s.contains('.') || s.matches(',').count() != 1 {
        return s.to_string();
    }
    let i = s.find(',').unwrap();
    let (a, b) = (&s[..i], &s[i + 1..]);
    let after = b.chars().take_while(|c| c.is_ascii_digit()).count();
    if a.ends_with(|c: char| c.is_ascii_digit()) && (1..=2).contains(&after) {
        format!("{a}.{b}")
    } else {
        s.to_string()
    }
}

/// A tool result that is copied on Enter (shown like a calculation).
fn copy_command(title: String, copy: String) -> Command {
    let mut c = Command::new(CmdKind::Calc, title, "Enter to copy");
    c.copy = Some(copy);
    c
}

/// Small utilities: colours, emoji, ids, passwords, number bases, base64.
fn parse_tool(s: &str) -> Option<Command> {
    let (w, rest) = split_word(s);
    let rest = rest.trim();
    match w.to_ascii_lowercase().as_str() {
        "snip" | "screenshot" if rest.is_empty() => {
            Some(Command::new(CmdKind::Open { target: "ms-screenclip:".into() }, "Take a screenshot".into(), "Enter to snip"))
        }
        "pick" | "picker" | "eyedropper" if rest.is_empty() => {
            Some(Command::new(CmdKind::PickColor, "Pick a colour from the screen".into(), "Enter, then click"))
        }
        "tr" | "translate" if !rest.is_empty() => {
            let (text, to, name) = crate::modules::translate::parse_request(rest)?;
            let shown: String = text.chars().take(36).collect();
            Some(Command::new(CmdKind::Translate { text, to }, format!("Translate \"{shown}\" to {}{}", name[..1].to_uppercase(), &name[1..]), "Enter to translate"))
        }
        "win" | "window" | "switch" if !rest.is_empty() => {
            let (h, t) = crate::modules::winlist::filter(&crate::modules::winlist::list(), rest)?;
            Some(Command::new(CmdKind::Focus { hwnd: h }, format!("Switch to {}", t.chars().take(44).collect::<String>()), "Enter to switch"))
        }
        "sp" | "spotify" if !rest.is_empty() => {
            let q: String = rest.chars().take(80).collect();
            Some(Command::new(CmdKind::SpotifySearch { query: q.clone(), queue: false }, format!("Play \"{}\"", q.chars().take(40).collect::<String>()), "Enter to search Spotify and play"))
        }
        "queue" | "q" if !rest.is_empty() => {
            let q: String = rest.chars().take(80).collect();
            Some(Command::new(CmdKind::SpotifySearch { query: q.clone(), queue: true }, format!("Queue \"{}\"", q.chars().take(40).collect::<String>()), "Enter to add to the Spotify queue"))
        }
        "device" | "dev" if !rest.is_empty() => {
            let n: String = rest.chars().take(40).collect();
            Some(Command::new(CmdKind::SpotifyDevice { name: n.clone() }, format!("Play on {n}"), "Enter to move Spotify playback"))
        }
        "play" if !rest.is_empty() => {
            let (id, name) = crate::modules::spotify::find_playlist(rest)?;
            Some(Command::new(CmdKind::PlayPlaylist { id }, format!("Play {}", name.chars().take(44).collect::<String>()), "Enter to play on Spotify"))
        }
        "battery" | "bat" | "power" if rest.is_empty() => {
            let t = crate::modules::sysstats::battery_text();
            Some(copy_command(t.clone(), t))
        }
        "uptime" if rest.is_empty() => {
            let t = crate::modules::sysstats::uptime_text();
            Some(copy_command(t.clone(), t))
        }
        "ram" | "mem" | "memory" | "disk" if rest.is_empty() => {
            let t = crate::modules::sysstats::memory_text();
            Some(copy_command(t.clone(), t))
        }
        "next" | "agenda" | "meeting" if rest.is_empty() => {
            let (t, _) = crate::modules::agenda::summary();
            Some(copy_command(t.clone(), t))
        }
        "join" if rest.is_empty() => {
            let (t, link) = crate::modules::agenda::summary();
            let link = link?;
            Some(Command::new(CmdKind::Open { target: link }, format!("Join: {t}"), "Enter to join"))
        }
        "weather" if !rest.is_empty() => {
            let (t, done) = crate::modules::weather::lookup_city(rest);
            let mut c = copy_command(t.clone(), t);
            if !done {
                c.copy = None;
            }
            Some(c)
        }
        "color" | "colour" | "hex" if !rest.is_empty() && w != "hex" => parse_color(rest),
        "uuid" | "guid" if rest.is_empty() => {
            let u = random_uuid();
            Some(copy_command(u.clone(), u))
        }
        "pw" | "password" => {
            let n = if rest.is_empty() { 16 } else { rest.parse::<usize>().ok()? };
            if !(4..=64).contains(&n) {
                return None;
            }
            let p = random_password(n);
            Some(copy_command(p.clone(), p))
        }
        "b64" | "base64" if !rest.is_empty() => {
            let e = base64_encode(rest.as_bytes());
            Some(copy_command(e.clone(), e))
        }
        "unb64" | "b64d" if !rest.is_empty() => {
            let d = base64_decode(rest)?;
            Some(copy_command(d.clone(), d))
        }
        _ => parse_emoji(s).or_else(|| parse_base(s)).or_else(|| crate::modules::cmdtools::parse(s).map(|(t, c)| copy_command(t, c))),
    }
}

/// `255 to hex`, `0xff to dec`, `1010 to dec`, `42 to bin`.
fn parse_base(s: &str) -> Option<Command> {
    let low = s.to_ascii_lowercase();
    let (left, right) = low.split_once(" to ")?;
    let (left, right) = (left.trim(), right.trim());
    let n: u64 = if let Some(h) = left.strip_prefix("0x") {
        u64::from_str_radix(h, 16).ok()?
    } else if let Some(b) = left.strip_prefix("0b") {
        u64::from_str_radix(b, 2).ok()?
    } else if left.chars().all(|c| c.is_ascii_digit()) && !left.is_empty() {
        left.parse().ok()?
    } else {
        return None;
    };
    let out = match right {
        "hex" => format!("0x{:X}", n),
        "bin" | "binary" => format!("0b{:b}", n),
        "oct" | "octal" => format!("0o{:o}", n),
        "dec" | "decimal" if left.starts_with("0x") || left.starts_with("0b") => n.to_string(),
        _ => return None,
    };
    Some(copy_command(format!("= {out}"), out))
}

fn parse_hex_color(t: &str) -> Option<(u8, u8, u8)> {
    let h = t.strip_prefix('#').unwrap_or(t);
    let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    if !h.is_ascii() {
        return None;
    }
    match h.len() {
        6 => Some((v(0)?, v(2)?, v(4)?)),
        3 => {
            let d = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|x| x * 17);
            Some((d(0)?, d(1)?, d(2)?))
        }
        _ => None,
    }
}

fn parse_rgb_color(t: &str) -> Option<(u8, u8, u8)> {
    let inner = t.strip_prefix("rgb(")?.strip_suffix(')')?;
    let p: Vec<u8> = inner.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    (p.len() == 3).then(|| (p[0], p[1], p[2]))
}

pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (u32, u32, u32) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let l = (mx + mn) / 2.0;
    let d = mx - mn;
    if d == 0.0 {
        return (0, 0, (l * 100.0).round() as u32);
    }
    let sat = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (h.round() as u32 % 360, (sat * 100.0).round() as u32, (l * 100.0).round() as u32)
}

fn parse_color(rest: &str) -> Option<Command> {
    let t = rest.trim().to_ascii_lowercase();
    let (r, g, b) = parse_hex_color(&t).or_else(|| parse_rgb_color(&t))?;
    let (h, sa, l) = rgb_to_hsl(r, g, b);
    let hex = format!("#{:02X}{:02X}{:02X}", r, g, b);
    let title = format!("{hex}  rgb({r}, {g}, {b})  hsl({h}, {sa}%, {l}%)");
    let copy = if t.starts_with("rgb(") { hex } else { format!("rgb({r}, {g}, {b})") };
    Some(copy_command(title, copy))
}

const EMOJI: &[(&str, &str)] = &[
    ("smile", "\u{1F604}"), ("grin", "\u{1F601}"), ("joy", "\u{1F602}"), ("wink", "\u{1F609}"),
    ("heart", "\u{2764}\u{FE0F}"), ("fire", "\u{1F525}"), ("thumbsup", "\u{1F44D}"),
    ("thumbsdown", "\u{1F44E}"), ("clap", "\u{1F44F}"), ("party", "\u{1F389}"),
    ("think", "\u{1F914}"), ("cry", "\u{1F622}"), ("sob", "\u{1F62D}"), ("cool", "\u{1F60E}"),
    ("eyes", "\u{1F440}"), ("pray", "\u{1F64F}"), ("ok", "\u{1F44C}"), ("100", "\u{1F4AF}"),
    ("star", "\u{2B50}"), ("check", "\u{2705}"), ("x", "\u{274C}"), ("warning", "\u{26A0}\u{FE0F}"),
    ("rocket", "\u{1F680}"), ("skull", "\u{1F480}"), ("sparkles", "\u{2728}"),
    ("shrug", "\u{1F937}"), ("wave", "\u{1F44B}"), ("muscle", "\u{1F4AA}"), ("sun", "\u{2600}\u{FE0F}"),
    ("moon", "\u{1F319}"), ("coffee", "\u{2615}"), ("pizza", "\u{1F355}"), ("music", "\u{1F3B5}"),
    ("game", "\u{1F3AE}"), ("bug", "\u{1F41B}"), ("lock", "\u{1F512}"), ("bulb", "\u{1F4A1}"),
];

/// `:fire` -> the emoji (prefix match, first hit).
fn parse_emoji(s: &str) -> Option<Command> {
    let q = s.strip_prefix(':')?.trim().to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    let (name, e) = EMOJI
        .iter()
        .find(|(n, _)| *n == q)
        .or_else(|| EMOJI.iter().find(|(n, _)| n.starts_with(&q)))?;
    Some(copy_command(format!("{e}  :{name}"), (*e).to_string()))
}

pub fn random_u64() -> u64 {
    u64::from_le_bytes(random_bytes::<8>())
}

fn random_bytes<const N: usize>() -> [u8; N] {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = [0u8; N];
    let mut i = 0;
    while i < N {
        let mut h = RandomState::new().build_hasher();
        h.write_usize(i);
        for b in h.finish().to_le_bytes() {
            if i < N {
                out[i] = b;
                i += 1;
            }
        }
    }
    out
}

fn random_uuid() -> String {
    let mut b = random_bytes::<16>();
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    let h: Vec<String> = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", h[0..4].concat(), h[4..6].concat(), h[6..8].concat(), h[8..10].concat(), h[10..16].concat())
}

fn random_password(n: usize) -> String {
    const SET: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789!@#$%^&*-_";
    let mut out = String::new();
    let mut buf = Vec::new();
    while out.len() < n {
        if buf.is_empty() {
            buf = random_bytes::<64>().to_vec();
        }
        let b = buf.pop().unwrap_or(0) as usize;
        // Reject the biased tail so every symbol is equally likely.
        if b < 256 - 256 % SET.len() {
            out.push(SET[b % SET.len()] as char);
        }
    }
    out
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= ch.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn base64_decode(s: &str) -> Option<String> {
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = Vec::new();
    for c in s.trim_end_matches('=').bytes() {
        let v = B64.iter().position(|&x| x == c)? as u32;
        bits = bits << 6 | v;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n & 0xFF) as u8);
        }
    }
    String::from_utf8(out).ok()
}

fn calc_command(v: f64) -> Command {
    let raw = fmt_sig(v, 12);
    let mut c = Command::new(CmdKind::Calc, format!("= {}", group(&raw)), "Enter to copy");
    c.copy = Some(raw);
    c
}

fn parse_calc(s: &str) -> Option<Command> {
    let (v, worked) = eval(s)?;
    worked.then(|| calc_command(v))
}

/// "15% of 80".
fn parse_percent_of(s: &str) -> Option<Command> {
    let lower = s.to_ascii_lowercase();
    let pos = lower.find(" of ")?;
    let pct = parse_num(s[..pos].trim().strip_suffix('%')?)?;
    let (base, _) = eval(s[pos + 4..].trim())?;
    let v = pct / 100.0 * base;
    v.is_finite().then(|| calc_command(v))
}

// ---------------------------------------------------------------------------
// Unit and currency conversion
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cat {
    Length,
    Mass,
    Volume,
    Time,
    Data,
    Speed,
    Area,
    Temp,
}

struct Unit {
    names: &'static [&'static str],
    sym: &'static str,
    cat: Cat,
    /// Size in the category's base unit (m, kg, L, s, B, m/s, m²). Unused for temperature.
    f: f64,
}

const fn u(names: &'static [&'static str], sym: &'static str, cat: Cat, f: f64) -> Unit {
    Unit { names, sym, cat, f }
}

const UNITS: &[Unit] = &[
    u(&["mm", "millimeter", "millimeters", "millimetre", "millimetres"], "mm", Cat::Length, 0.001),
    u(&["cm", "centimeter", "centimeters", "centimetre", "centimetres"], "cm", Cat::Length, 0.01),
    u(&["m", "meter", "meters", "metre", "metres"], "m", Cat::Length, 1.0),
    u(&["km", "kilometer", "kilometers", "kilometre", "kilometres"], "km", Cat::Length, 1000.0),
    u(&["in", "inch", "inches"], "in", Cat::Length, 0.0254),
    u(&["ft", "foot", "feet"], "ft", Cat::Length, 0.3048),
    u(&["yd", "yard", "yards"], "yd", Cat::Length, 0.9144),
    u(&["mi", "mile", "miles"], "mi", Cat::Length, 1609.344),
    u(&["nmi", "nautical mile", "nautical miles"], "nmi", Cat::Length, 1852.0),
    u(&["mg", "milligram", "milligrams"], "mg", Cat::Mass, 1e-6),
    u(&["g", "gram", "grams", "gramme", "grammes"], "g", Cat::Mass, 0.001),
    u(&["kg", "kilo", "kilos", "kilogram", "kilograms"], "kg", Cat::Mass, 1.0),
    u(&["t", "tonne", "tonnes", "metric ton", "metric tons"], "t", Cat::Mass, 1000.0),
    u(&["oz", "ounce", "ounces"], "oz", Cat::Mass, 0.028349523125),
    u(&["lb", "lbs", "pound", "pounds"], "lb", Cat::Mass, 0.45359237),
    u(&["st", "stone", "stones"], "st", Cat::Mass, 6.35029318),
    u(&["ml", "milliliter", "milliliters", "millilitre", "millilitres"], "ml", Cat::Volume, 0.001),
    u(&["cl", "centiliter", "centiliters", "centilitre", "centilitres"], "cl", Cat::Volume, 0.01),
    u(&["l", "liter", "liters", "litre", "litres"], "L", Cat::Volume, 1.0),
    u(&["gal", "gallon", "gallons"], "gal", Cat::Volume, 3.785411784),
    u(&["qt", "quart", "quarts"], "qt", Cat::Volume, 0.946352946),
    u(&["pt", "pint", "pints"], "pt", Cat::Volume, 0.473176473),
    u(&["cup", "cups"], "cup", Cat::Volume, 0.2365882365),
    u(&["fl oz", "floz", "fluid ounce", "fluid ounces"], "fl oz", Cat::Volume, 0.0295735295625),
    u(&["tbsp", "tablespoon", "tablespoons"], "tbsp", Cat::Volume, 0.01478676478125),
    u(&["tsp", "teaspoon", "teaspoons"], "tsp", Cat::Volume, 0.00492892159375),
    u(&["ms", "millisecond", "milliseconds"], "ms", Cat::Time, 0.001),
    u(&["s", "sec", "secs", "second", "seconds"], "s", Cat::Time, 1.0),
    u(&["min", "mins", "minute", "minutes"], "min", Cat::Time, 60.0),
    u(&["h", "hr", "hrs", "hour", "hours"], "h", Cat::Time, 3600.0),
    u(&["d", "day", "days"], "d", Cat::Time, 86_400.0),
    u(&["wk", "wks", "week", "weeks"], "wk", Cat::Time, 604_800.0),
    u(&["yr", "yrs", "year", "years"], "yr", Cat::Time, 31_557_600.0),
    u(&["b", "byte", "bytes"], "B", Cat::Data, 1.0),
    u(&["kb", "kilobyte", "kilobytes"], "KB", Cat::Data, 1e3),
    u(&["mb", "megabyte", "megabytes"], "MB", Cat::Data, 1e6),
    u(&["gb", "gigabyte", "gigabytes"], "GB", Cat::Data, 1e9),
    u(&["tb", "terabyte", "terabytes"], "TB", Cat::Data, 1e12),
    u(&["kib", "kibibyte", "kibibytes"], "KiB", Cat::Data, 1024.0),
    u(&["mib", "mebibyte", "mebibytes"], "MiB", Cat::Data, 1_048_576.0),
    u(&["gib", "gibibyte", "gibibytes"], "GiB", Cat::Data, 1_073_741_824.0),
    u(&["tib", "tebibyte", "tebibytes"], "TiB", Cat::Data, 1_099_511_627_776.0),
    u(&["bit", "bits"], "bit", Cat::Data, 0.125),
    u(&["kbit", "kilobit", "kilobits"], "Kbit", Cat::Data, 125.0),
    u(&["mbit", "megabit", "megabits"], "Mbit", Cat::Data, 125_000.0),
    u(&["gbit", "gigabit", "gigabits"], "Gbit", Cat::Data, 125_000_000.0),
    u(&["m/s", "mps"], "m/s", Cat::Speed, 1.0),
    u(&["km/h", "kmh", "kph", "kmph"], "km/h", Cat::Speed, 1.0 / 3.6),
    u(&["mph"], "mph", Cat::Speed, 0.44704),
    u(&["kn", "knot", "knots"], "kn", Cat::Speed, 0.514_444_444_4),
    u(&["ft/s"], "ft/s", Cat::Speed, 0.3048),
    u(&["m2", "m²", "sqm", "square meter", "square meters", "square metre", "square metres"], "m²", Cat::Area, 1.0),
    u(&["cm2", "cm²", "sqcm"], "cm²", Cat::Area, 1e-4),
    u(&["km2", "km²", "sqkm"], "km²", Cat::Area, 1e6),
    u(&["ha", "hectare", "hectares"], "ha", Cat::Area, 1e4),
    u(&["acre", "acres", "ac"], "acre", Cat::Area, 4046.8564224),
    u(&["ft2", "ft²", "sqft", "square foot", "square feet"], "ft²", Cat::Area, 0.09290304),
    u(&["in2", "in²", "sqin"], "in²", Cat::Area, 6.4516e-4),
    u(&["yd2", "yd²", "sqyd"], "yd²", Cat::Area, 0.83612736),
    u(&["mi2", "mi²", "sqmi"], "mi²", Cat::Area, 2_589_988.110336),
    u(&["c", "°c", "celsius", "degc", "deg c", "degrees celsius"], "°C", Cat::Temp, 0.0),
    u(&["f", "°f", "fahrenheit", "degf", "deg f", "degrees fahrenheit"], "°F", Cat::Temp, 0.0),
    u(&["k", "kelvin"], "K", Cat::Temp, 0.0),
];

enum Found {
    Phys(&'static Unit),
    Money(String),
}

fn find_unit(text: &str) -> Option<Found> {
    let t = text.trim().trim_end_matches('.').to_lowercase();
    if t.is_empty() {
        return None;
    }
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    for unit in UNITS {
        if unit.names.contains(&t.as_str()) {
            return Some(Found::Phys(unit));
        }
    }
    let code = match t.as_str() {
        "$" => "USD".to_string(),
        "€" => "EUR".to_string(),
        "£" => "GBP".to_string(),
        "¥" => "JPY".to_string(),
        other => other.to_ascii_uppercase(),
    };
    rates::is_currency(&code).then_some(Found::Money(code))
}

fn temp_to_k(sym: &str, v: f64) -> f64 {
    match sym {
        "°C" => v + 273.15,
        "°F" => (v - 32.0) * 5.0 / 9.0 + 273.15,
        _ => v,
    }
}

fn temp_from_k(sym: &str, k: f64) -> f64 {
    match sym {
        "°C" => k - 273.15,
        "°F" => (k - 273.15) * 9.0 / 5.0 + 32.0,
        _ => k,
    }
}

/// "5 km", "20c", "$50", "100 usd" -> (number, unit text).
fn parse_amount_unit(left: &str) -> Option<(f64, String)> {
    let left = left.trim();
    for sym in ['$', '€', '£', '¥'] {
        if let Some(rest) = left.strip_prefix(sym) {
            return Some((parse_num(rest)?, sym.to_string()));
        }
    }
    let end = left.find(char::is_whitespace).unwrap_or(left.len());
    if let Some(v) = parse_num(&left[..end]) {
        return Some((v, left[end..].trim().to_string()));
    }
    // Glued unit: "5km", "20c", "100°f".
    let split = left.find(|c: char| c.is_alphabetic() || c == '°')?;
    Some((parse_num(&left[..split])?, left[split..].trim().to_string()))
}

fn conversion(left: &str, right: &str) -> Option<Command> {
    let (value, from_text) = parse_amount_unit(left)?;
    let from = find_unit(&from_text)?;
    let to = find_unit(right)?;
    let (out, label, uses_rates) = match (from, to) {
        (Found::Phys(a), Found::Phys(b)) if a.cat == b.cat => {
            let mut out = if a.cat == Cat::Temp { temp_from_k(b.sym, temp_to_k(a.sym, value)) } else { value * a.f / b.f };
            if out.abs() < 1e-9 {
                out = 0.0; // float dust from the Kelvin round trip
            }
            (Some((fmt_sig(out, 7), group(&fmt_sig(out, 7)))), b.sym.to_string(), false)
        }
        (Found::Money(a), Found::Money(b)) => {
            let out = rates::convert(value, &a, &b).filter(|v| v.is_finite());
            let shown = out.map(|v| {
                let money = fmt_money(v);
                (money.replace(',', ""), money)
            });
            (shown, b, true)
        }
        _ => return None,
    };
    let Some((raw, shown)) = out else {
        // No rates yet: show a placeholder while the fetch runs.
        let mut c = Command::new(CmdKind::Convert, "Fetching exchange rates…".into(), "");
        c.uses_rates = uses_rates;
        return Some(c);
    };
    let mut c = Command::new(CmdKind::Convert, format!("= {shown} {label}"), "Enter to copy");
    c.copy = Some(format!("{raw} {label}"));
    c.uses_rates = uses_rates;
    Some(c)
}

fn parse_convert(s: &str) -> Option<Command> {
    let lower = s.to_ascii_lowercase();
    let lb = lower.as_bytes();
    // Every separator position (overlaps allowed, so "5 in in cm" works), rightmost first.
    let mut seps: Vec<(usize, usize)> = Vec::new();
    for needle in [" to ", " in ", " as ", " into ", "->", "=>"] {
        let nb = needle.as_bytes();
        for i in 0..lb.len().saturating_sub(nb.len() - 1) {
            if lb[i..].starts_with(nb) {
                seps.push((i, nb.len()));
            }
        }
    }
    seps.sort_by_key(|s| std::cmp::Reverse(s.0));
    seps.into_iter().find_map(|(pos, len)| conversion(&s[..pos], &s[pos + len..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calc(s: &str) -> Option<String> {
        parse_calc(s).and_then(|c| c.copy)
    }

    fn sc(name: &str, target: &str) -> AppShortcut {
        AppShortcut { id: 1, name: name.into(), target: target.into() }
    }

    #[test]
    fn screen_and_translate_tools() {
        assert_eq!(parse("pick", &[]).unwrap().kind, CmdKind::PickColor);
        assert!(matches!(parse("snip", &[]).unwrap().kind, CmdKind::Open { .. }));
        let c = parse("tr good night to german", &[]).unwrap();
        assert_eq!(c.kind, CmdKind::Translate { text: "good night".into(), to: "de" });
        assert_eq!(c.title, "Translate \"good night\" to German");
        assert!(!matches!(parse("tr", &[]).map(|c| c.kind), Some(CmdKind::Translate { .. })));
    }

    #[test]
    fn typed_settings() {
        assert_eq!(parse("set accent #FF8800", &[]).unwrap().kind, CmdKind::Accent(0xFF8800));
        assert!(!matches!(parse("set accent +12345", &[]), Some(Command { kind: CmdKind::Accent(_), .. })));
        assert_eq!(parse("set city Colombo", &[]).unwrap().kind, CmdKind::City("Colombo".into()));
        assert_eq!(parse("set city off", &[]).unwrap().kind, CmdKind::City(String::new()));
    }

    #[test]
    fn power_words() {
        assert_eq!(parse_power("Lock").map(|c| c.kind), Some(CmdKind::Power(PowerAction::Lock)));
        assert_eq!(parse_power("shut down").map(|c| c.kind), Some(CmdKind::Power(PowerAction::Shutdown)));
        assert!(parse_power("lock screen now").is_none());
    }

    #[test]
    fn arithmetic() {
        assert_eq!(calc("12*8.5").as_deref(), Some("102"));
        assert_eq!(calc("2 + 2").as_deref(), Some("4"));
        assert_eq!(calc("(1+2)*3").as_deref(), Some("9"));
        assert_eq!(calc("2^10").as_deref(), Some("1024"));
        assert_eq!(calc("2**3").as_deref(), Some("8"));
        assert_eq!(calc("7 % 3").as_deref(), Some("1"));
        assert_eq!(calc("10/4").as_deref(), Some("2.5"));
        assert_eq!(calc("0.1+0.2").as_deref(), Some("0.3"));
        assert_eq!(calc("1/3").as_deref(), Some("0.333333333333"));
        assert_eq!(calc("1,000+5").as_deref(), Some("1005"));
        assert_eq!(calc("6 × 7").as_deref(), Some("42"));
        assert_eq!(calc("1e3 + 1").as_deref(), Some("1001"));
    }

    #[test]
    fn precedence_and_unary_minus() {
        assert_eq!(calc("2+3*4").as_deref(), Some("14"));
        assert_eq!(calc("-2^2").as_deref(), Some("-4"));
        assert_eq!(calc("2^-1").as_deref(), Some("0.5"));
        assert_eq!(calc("2^3^2").as_deref(), Some("512"));
        assert_eq!(calc("-5+2").as_deref(), Some("-3"));
        assert_eq!(calc("3*-2").as_deref(), Some("-6"));
    }

    #[test]
    fn functions_and_constants() {
        assert_eq!(calc("sqrt(16)").as_deref(), Some("4"));
        assert_eq!(calc("sqrt 81").as_deref(), Some("9"));
        assert_eq!(calc("abs(-3.5)").as_deref(), Some("3.5"));
        assert_eq!(calc("2pi").as_deref(), Some("6.28318530718"));
        assert_eq!(calc("3(4+5)").as_deref(), Some("27"));
        assert_eq!(calc("log(1000)").as_deref(), Some("3"));
        assert_eq!(calc("round(2.6)").as_deref(), Some("3"));
    }

    #[test]
    fn percentages() {
        assert_eq!(calc("100 + 10%").as_deref(), Some("110"));
        assert_eq!(calc("100 - 10%").as_deref(), Some("90"));
        assert_eq!(calc("50%").as_deref(), Some("0.5"));
        assert_eq!(parse_percent_of("15% of 80").unwrap().copy.as_deref(), Some("12"));
        assert_eq!(parse_percent_of("12.5% of 2*40").unwrap().copy.as_deref(), Some("10"));
        assert!(parse_percent_of("what of 80").is_none());
    }

    #[test]
    fn plain_text_is_not_maths() {
        for s in ["2024", "pi", "e", "-5", "rust lifetimes", "iphone 15 pro", "1920x1080", "3 +", "(1+2", "2 2", "sqrt()", "1/0"] {
            assert!(parse(s, &[]).is_none(), "{s} should be a plain search");
        }
        assert!(parse("", &[]).is_none());
        assert!(parse("   ", &[]).is_none());
    }

    /// Every example in the README's command-bar table must actually work.
    #[test]
    fn readme_examples_all_parse() {
        for q in [
            "12*8+3", "2^10", "sqrt(144)", "15% of 80", "100+10%", "5 km to mi", "72 f in c", "2 gb to mb", "90 min to h",
            "20 usd to eur", "£50 to jpy", "t 20m", "timer 1h30m tea", "t 90s", "sw", "open notepad", "open settings", "open github.com",
        ] {
            assert!(parse(q, &[]).is_some(), "README example `{q}` is not understood");
        }
        let val = |s: &str| parse(s, &[]).and_then(|c| c.copy).unwrap_or_default();
        assert_eq!(val("12*8+3"), "99");
        assert_eq!(val("2^10"), "1024");
        assert_eq!(val("sqrt(144)"), "12");
        assert_eq!(val("15% of 80"), "12");
        assert_eq!(val("100+10%"), "110");
        assert_eq!(val("90 min to h"), "1.5 h");
    }

    #[test]
    fn question_mark_forces_search() {
        assert!(parse("?2+2", &[]).is_none());
        assert_eq!(search_query("?2+2"), "2+2");
        assert_eq!(search_query("  weather  "), "weather");
    }

    #[test]
    fn unit_conversions() {
        let conv = |s: &str| parse(s, &[]).and_then(|c| c.copy);
        assert_eq!(conv("5 km to mi").as_deref(), Some("3.106856 mi"));
        assert_eq!(conv("1 mi to km").as_deref(), Some("1.609344 km"));
        assert_eq!(conv("2.5 kg in lb").as_deref(), Some("5.511557 lb"));
        assert_eq!(conv("1 gb to mb").as_deref(), Some("1000 MB"));
        assert_eq!(conv("1 gib to mib").as_deref(), Some("1024 MiB"));
        assert_eq!(conv("90 min to h").as_deref(), Some("1.5 h"));
        assert_eq!(conv("100 km/h to mph").as_deref(), Some("62.13712 mph"));
        assert_eq!(conv("1 acre to m2").as_deref(), Some("4046.856 m²"));
        assert_eq!(conv("5km to m").as_deref(), Some("5000 m"));
        assert_eq!(conv("1 cup to ml").as_deref(), Some("236.5882 ml"));
    }

    #[test]
    fn temperatures() {
        let conv = |s: &str| parse(s, &[]).and_then(|c| c.copy);
        assert_eq!(conv("100 c to f").as_deref(), Some("212 °F"));
        assert_eq!(conv("32 f to c").as_deref(), Some("0 °C"));
        assert_eq!(conv("0 k to c").as_deref(), Some("-273.15 °C"));
        assert_eq!(conv("20c to f").as_deref(), Some("68 °F"));
    }

    #[test]
    fn inch_vs_the_word_in() {
        let conv = |s: &str| parse(s, &[]).and_then(|c| c.copy);
        assert_eq!(conv("5 in in cm").as_deref(), Some("12.7 cm"));
        assert_eq!(conv("10 in to cm").as_deref(), Some("25.4 cm"));
    }

    #[test]
    fn mismatched_units_are_not_a_conversion() {
        assert!(parse("5 kg to km", &[]).is_none());
        assert!(parse("5 to 10", &[]).is_none());
        assert!(parse("how to in", &[]).is_none());
        assert!(parse("km to mi", &[]).is_none());
    }

    #[test]
    fn grouping_shows_thousands_but_copies_raw() {
        let c = parse("1 mi to ft", &[]).unwrap();
        assert_eq!(c.title, "= 5,280 ft");
        assert_eq!(c.copy.as_deref(), Some("5280 ft"));
        assert_eq!(parse("1000*1000", &[]).unwrap().title, "= 1,000,000");
        assert_eq!(group("-1234567.5"), "-1,234,567.5");
        assert_eq!(group("999"), "999");
    }

    #[test]
    fn currency_asks_for_rates_instead_of_guessing() {
        // Whether rates are cached on this machine or not, it must be a rates command.
        let c = parse("100 usd to eur", &[]).unwrap();
        assert!(c.uses_rates && c.kind == CmdKind::Convert);
        let c = parse("$50 to gbp", &[]).unwrap();
        assert!(c.uses_rates);
        assert!(parse("100 usd to kg", &[]).is_none());
    }

    #[test]
    fn timers() {
        let t = |s: &str| match parse(s, &[]).map(|c| c.kind) {
            Some(CmdKind::Timer { secs, label }) => Some((secs, label)),
            _ => None,
        };
        assert_eq!(t("t 20m"), Some((1200, String::new())));
        assert_eq!(t("timer 1h30m"), Some((5400, String::new())));
        assert_eq!(t("t 1h 30m"), Some((5400, String::new())));
        assert_eq!(t("t 90s"), Some((90, String::new())));
        assert_eq!(t("t 25"), Some((1500, String::new())));
        assert_eq!(t("t 20 min"), Some((1200, String::new())));
        assert_eq!(t("t 1:30"), Some((90, String::new())));
        assert_eq!(t("t 1.5h"), Some((5400, String::new())));
        assert_eq!(t("T 5m boil eggs"), Some((300, "boil eggs".into())));
        assert_eq!(t("t 10 tea"), Some((600, "tea".into())));
        assert_eq!(t("t"), None);
        assert_eq!(t("t soon"), None);
        assert_eq!(t("t 0"), None);
        assert_eq!(t("t 99h"), None);
        assert_eq!(t("tea time"), None);
    }

    #[test]
    fn stopwatch_words() {
        for s in ["sw", "stopwatch", "SW start", "stopwatch start"] {
            assert_eq!(parse(s, &[]).map(|c| c.kind), Some(CmdKind::Stopwatch), "{s}");
        }
        assert!(parse("sw boots", &[]).is_none());
    }

    #[test]
    fn duration_words() {
        assert_eq!(fmt_words(1200), "20m");
        assert_eq!(fmt_words(5400), "1h 30m");
        assert_eq!(fmt_words(45), "45s");
        assert_eq!(fmt_words(3725), "1h 2m 5s");
    }

    #[test]
    fn open_resolves_pins_aliases_and_sites() {
        let pins = [sc("GitHub", "https://github.com"), sc("Notepad", "notepad.exe")];
        let target = |s: &str| match parse(s, &pins).map(|c| c.kind) {
            Some(CmdKind::Open { target }) => Some(target),
            _ => None,
        };
        assert_eq!(target("open github").as_deref(), Some("https://github.com"));
        assert_eq!(target("open GIT").as_deref(), Some("https://github.com"));
        assert_eq!(target("open settings").as_deref(), Some("ms-settings:"));
        assert_eq!(target("open task manager").as_deref(), Some("taskmgr.exe"));
        assert_eq!(target("open example.com").as_deref(), Some("https://example.com"));
        assert_eq!(target("run notepad.exe").as_deref(), Some("notepad.exe"));
        assert_eq!(target("open C:\\Windows").as_deref(), Some("C:\\Windows"));
        assert_eq!(target("open readme.txt").as_deref(), Some("readme.txt"));
        assert_eq!(target("open"), None);
        assert_eq!(parse("open settings", &pins).unwrap().title, "Open Settings");
    }
}

#[cfg(test)]
mod open_guard_tests {
    use super::*;
    #[test]
    fn tools() {
        let c = parse_tool("color #ff8800").unwrap();
        assert_eq!(c.copy.as_deref(), Some("rgb(255, 136, 0)"));
        assert!(c.title.contains("hsl(32, 100%, 50%)"));
        assert_eq!(parse_tool("color rgb(255,0,0)").unwrap().copy.as_deref(), Some("#FF0000"));
        assert_eq!(parse_tool(":fire").unwrap().copy.as_deref(), Some("\u{1F525}"));
        assert_eq!(parse_tool("255 to hex").unwrap().copy.as_deref(), Some("0xFF"));
        assert_eq!(parse_tool("0xff to dec").unwrap().copy.as_deref(), Some("255"));
        assert_eq!(parse_tool("pw 20").unwrap().copy.unwrap().len(), 20);
        assert!(parse_tool("pw 2").is_none());
        let u = parse_tool("uuid").unwrap().copy.unwrap();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert_eq!(base64_encode(b"Hello"), "SGVsbG8=");
        assert_eq!(base64_decode("SGVsbG8=").as_deref(), Some("Hello"));
        assert_eq!(parse_tool("b64 hi").unwrap().copy.as_deref(), Some("aGk="));
    }

    use super::scheme_allowed;
    #[test]
    fn schemes() {
        assert!(scheme_allowed("notepad"));
        assert!(scheme_allowed("C:\\Windows"));
        assert!(scheme_allowed("https://x.com"));
        assert!(scheme_allowed("ms-settings:display"));
        assert!(!scheme_allowed("javascript:alert(1)"));
        assert!(!scheme_allowed("ms-msdt:/id x"));
        assert!(!scheme_allowed("search-ms:query=a"));
    }

    #[test]
    fn decimal_comma_is_understood() {
        assert_eq!(decimal_commas("2,5*2"), "2.5*2");
        assert_eq!(decimal_commas("1,000"), "1,000");
        assert_eq!(decimal_commas("1.5,2"), "1.5,2");
        assert_eq!(eval("2,5*2").map(|v| v.0), Some(5.0));
    }
}
