//! Connects an agent: adds Inkpill's entries to its settings file, and takes them out again.
//! The rest of the file keeps its order and its values, a copy of it is saved first, and a file
//! that can't be read is left alone.

use std::path::{Path, PathBuf};

use super::agents::{Agent, Link, Preview};
use crate::json_mini::escape_str;

// ---- JSON that keeps its order and spelling ---------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Node {
    /// A string, number, true, false or null exactly as written.
    Raw(String),
    Arr(Vec<Node>),
    /// Keys as written, quotes included.
    Obj(Vec<(String, Node)>),
}

struct Reader<'a> {
    s: &'a str,
    i: usize,
}

const MAX_DEPTH: usize = 100;

impl<'a> Reader<'a> {
    fn ws(&mut self) -> Option<u8> {
        let b = self.s.as_bytes();
        while matches!(b.get(self.i), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.i += 1;
        }
        b.get(self.i).copied()
    }

    fn string(&mut self) -> Option<String> {
        let (b, from) = (self.s.as_bytes(), self.i);
        if b.get(from) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        loop {
            match b.get(self.i)? {
                b'"' => break,
                b'\\' => self.i += 2,
                c if *c < 0x20 => return None,
                _ => self.i += 1,
            }
        }
        self.i += 1;
        Some(self.s.get(from..self.i)?.to_string())
    }

    fn node(&mut self, depth: usize) -> Option<Node> {
        if depth > MAX_DEPTH {
            return None;
        }
        match self.ws()? {
            b'"' => self.string().map(Node::Raw),
            b'{' => {
                let mut out = Vec::new();
                self.list(b'}', |r| {
                    r.ws();
                    let k = r.string()?;
                    (r.ws()? == b':').then_some(())?;
                    r.i += 1;
                    out.push((k, r.node(depth + 1)?));
                    Some(())
                })?;
                Some(Node::Obj(out))
            }
            b'[' => {
                let mut out = Vec::new();
                self.list(b']', |r| {
                    out.push(r.node(depth + 1)?);
                    Some(())
                })?;
                Some(Node::Arr(out))
            }
            _ => {
                let b = self.s.as_bytes();
                let from = self.i;
                while b
                    .get(self.i)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'+' | b'.'))
                {
                    self.i += 1;
                }
                let w = &self.s[from..self.i];
                let number = w.starts_with(|c: char| c == '-' || c.is_ascii_digit())
                    && w.parse::<f64>().is_ok();
                (matches!(w, "true" | "false" | "null") || number).then(|| Node::Raw(w.to_string()))
            }
        }
    }

    fn list(&mut self, end: u8, mut item: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        self.i += 1;
        if self.ws()? == end {
            self.i += 1;
            return Some(());
        }
        loop {
            item(self)?;
            let c = self.ws()?;
            self.i += 1;
            if c == end {
                return Some(());
            }
            (c == b',').then_some(())?;
        }
    }
}

fn read(s: &str) -> Option<Node> {
    let mut r = Reader { s, i: 0 };
    let n = r.node(0)?;
    r.ws().is_none().then_some(n)
}

impl Node {
    fn write(&self, out: &mut String, tab: &str, depth: usize) {
        let nl = |out: &mut String, d: usize| {
            out.push('\n');
            (0..d).for_each(|_| out.push_str(tab));
        };
        match self {
            Node::Raw(s) => out.push_str(s),
            Node::Arr(v) if v.is_empty() => out.push_str("[]"),
            Node::Obj(v) if v.is_empty() => out.push_str("{}"),
            Node::Arr(v) => {
                out.push('[');
                for (i, n) in v.iter().enumerate() {
                    out.push_str(if i > 0 { "," } else { "" });
                    nl(out, depth + 1);
                    n.write(out, tab, depth + 1);
                }
                nl(out, depth);
                out.push(']');
            }
            Node::Obj(v) => {
                out.push('{');
                for (i, (k, n)) in v.iter().enumerate() {
                    out.push_str(if i > 0 { "," } else { "" });
                    nl(out, depth + 1);
                    out.push_str(k);
                    out.push_str(": ");
                    n.write(out, tab, depth + 1);
                }
                nl(out, depth);
                out.push('}');
            }
        }
    }

    /// On one line, for the preview.
    fn line(&self) -> String {
        match self {
            Node::Raw(s) => s.clone(),
            Node::Arr(v) => format!(
                "[{}]",
                v.iter().map(Node::line).collect::<Vec<_>>().join(", ")
            ),
            Node::Obj(v) => {
                format!(
                    "{{{}}}",
                    v.iter()
                        .map(|(k, n)| format!("{k}: {}", n.line()))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
    }

    /// The last one counts when a key is there twice, as in the agents themselves.
    fn get(&self, key: &str) -> Option<&Node> {
        let Node::Obj(v) = self else { return None };
        v.iter().rev().find(|(k, _)| text(k) == key).map(|(_, n)| n)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut Node> {
        let Node::Obj(v) = self else { return None };
        v.iter_mut()
            .rev()
            .find(|(k, _)| text(k) == key)
            .map(|(_, n)| n)
    }

    fn str(&self) -> Option<String> {
        match self {
            Node::Raw(s) if s.starts_with('"') => Some(text(s)),
            _ => None,
        }
    }

    /// The value of `key`, added as `new` if it is missing.
    fn entry(&mut self, key: &str, new: Node) -> Option<&mut Node> {
        if self.get(key).is_none() {
            let Node::Obj(v) = self else { return None };
            v.push((escape_str(key), new));
        }
        self.get_mut(key)
    }
}

/// What a quoted string says.
fn text(raw: &str) -> String {
    match crate::json_mini::parse(raw) {
        Ok(crate::json_mini::JsonVal::Str(s)) => s,
        _ => String::new(),
    }
}

/// A settings file, and how it was laid out.
struct Doc {
    root: Node,
    tab: String,
    crlf: bool,
    bom: bool,
    end: bool,
}

impl Doc {
    fn new(src: &str) -> Option<Self> {
        let body = src.trim_start_matches('\u{feff}');
        let root = if body.trim().is_empty() {
            Node::Obj(Vec::new())
        } else {
            read(body)?
        };
        matches!(root, Node::Obj(_)).then_some(())?;
        let tab: String = body
            .lines()
            .skip(1)
            .find(|l| !l.trim().is_empty())
            .map(|l| l.chars().take_while(|c| matches!(c, ' ' | '\t')).collect())
            .filter(|t: &String| !t.is_empty())
            .unwrap_or_else(|| "  ".into());
        Some(Self {
            root,
            tab,
            crlf: body.contains("\r\n"),
            bom: src.len() != body.len(),
            end: body.is_empty() || body.ends_with('\n'),
        })
    }

    fn text(&self) -> String {
        let mut s = String::from(if self.bom { "\u{feff}" } else { "" });
        self.root.write(&mut s, &self.tab, 0);
        s.push_str(if self.end { "\n" } else { "" });
        if self.crlf {
            s.replace('\n', "\r\n")
        } else {
            s
        }
    }
}

// ---- our entries ------------------------------------------------------------

/// (event, runs beside the agent instead of making it wait, seconds)
type Entry = (&'static str, bool, u32);
/// The ones that end a turn are waited for (a few hundredths of a second), so that they are not
/// lost when the agent quits right after.
const CLAUDE: [Entry; 9] = [
    ("UserPromptSubmit", true, 5),
    ("PermissionRequest", false, 60),
    ("Notification", true, 5),
    ("PostToolUse", true, 5),
    ("PostToolUseFailure", true, 5),
    ("Stop", false, 5),
    ("StopFailure", false, 5),
    ("Interrupt", false, 2),
    ("SessionEnd", false, 2),
];
const CODEX: [Entry; 6] = [
    ("UserPromptSubmit", true, 5),
    ("PermissionRequest", false, 60),
    ("PostToolUse", true, 5),
    ("Stop", false, 5),
    ("Interrupt", false, 2),
    ("SessionEnd", false, 2),
];

fn entries(agent: Agent, exe: &str) -> Vec<(&'static str, Node)> {
    let list: &[Entry] = if agent == Agent::Claude {
        &CLAUDE
    } else {
        &CODEX
    };
    list.iter()
        .map(|(event, beside, secs)| {
            let run = match agent {
                // Started directly, without a shell in between.
                Agent::Claude => format!(r#""command": {}, "args": ["--hook"]"#, escape_str(exe)),
                Agent::Codex => format!(r#""command": {}"#, escape_str(&format!("{exe} --hook codex"))),
            };
            let run_beside = if *beside { r#", "async": true"# } else { "" };
            let filter = if *event == "Notification" {
                r#""matcher": "permission_prompt|elicitation_dialog|elicitation_url_dialog|agent_needs_input", "#
            } else {
                ""
            };
            let s = format!(r#"{{{filter}"hooks": [{{"type": "command", {run}, "timeout": {secs}{run_beside}}}]}}"#);
            (*event, read(&s).expect("our own entry is valid"))
        })
        .collect()
}

fn file_name(path: &str) -> &str {
    path.trim_matches('"')
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
}

/// Is this file Inkpill, under its own name or the one this copy goes by?
fn is_app(path: &str) -> bool {
    let f = file_name(path).to_lowercase();
    let me = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    f == "inkpill.exe" || (me.as_deref() == Some(f.as_str()) && !cfg!(test))
}

fn is_ours(hook: &Node) -> bool {
    let Some(cmd) = hook.get("command").and_then(Node::str) else {
        return false;
    };
    if let Some(Node::Arr(args)) = hook.get("args") {
        return is_app(&cmd) && args.first().and_then(Node::str).as_deref() == Some("--hook");
    }
    cmd.split_once(" --hook")
        .is_some_and(|(exe, _)| is_app(exe.trim()))
}

/// Takes our entries out, and what is left empty by that.
fn remove_ours(root: &mut Node) -> bool {
    let mut any = false;
    let Some(Node::Obj(events)) = root.get_mut("hooks") else {
        return false;
    };
    events.retain_mut(|(_, groups)| {
        let Node::Arr(groups) = groups else {
            return true;
        };
        let mut here = false;
        groups.retain_mut(|g| {
            let Some(Node::Arr(hooks)) = g.get_mut("hooks") else {
                return true;
            };
            let before = hooks.len();
            hooks.retain(|h| !is_ours(h));
            let gone = hooks.len() != before;
            here |= gone;
            !(gone && hooks.is_empty())
        });
        any |= here;
        !(here && groups.is_empty())
    });
    if any && events.is_empty() {
        if let Node::Obj(v) = root {
            v.retain(|(k, n)| text(k) != "hooks" || !matches!(n, Node::Obj(e) if e.is_empty()));
        }
    }
    any
}

/// The file with our entries in it, and those entries one per line. `None` if it can't be read or
/// is laid out in a way we don't know.
fn connect_text(src: &str, agent: Agent, exe: &str) -> Option<(String, Vec<String>)> {
    let mut doc = Doc::new(src)?;
    remove_ours(&mut doc.root);
    let mut added = Vec::new();
    let hooks = doc.root.entry("hooks", Node::Obj(Vec::new()))?;
    for (event, group) in entries(agent, exe) {
        added.push(format!("\"{event}\": [{}]", group.line()));
        match hooks.entry(event, Node::Arr(Vec::new()))? {
            Node::Arr(groups) => groups.push(group),
            _ => return None,
        }
    }
    Some((doc.text(), added))
}

/// The entries as the preview shows them, for a copy installed at `exe`.
pub fn sample(agent: Agent, exe: &str) -> Preview {
    let file = r"C:\Users\Alex\.claude\settings.json".to_string();
    let backup = format!("{file}.inkpill-20261230-101500.bak");
    let rows = connect_text("", agent, exe)
        .map(|t| t.1)
        .unwrap_or_default();
    Preview {
        agent,
        limits: false,
        file,
        backup,
        rows,
        note: SAME,
    }
}

fn disconnect_text(src: &str) -> Option<String> {
    let mut doc = Doc::new(src)?;
    Some(if remove_ours(&mut doc.root) {
        doc.text()
    } else {
        src.to_string()
    })
}

fn link_of(src: &str, agent: Agent, exe: &str) -> Link {
    let Some(doc) = Doc::new(src) else {
        return Link::Unreadable;
    };
    let ours = |event: &str| -> Vec<Node> {
        let Some(Node::Arr(groups)) = doc.root.get("hooks").and_then(|h| h.get(event)) else {
            return Vec::new();
        };
        groups
            .iter()
            .filter(|g| matches!(g.get("hooks"), Some(Node::Arr(h)) if h.iter().any(is_ours)))
            .cloned()
            .collect()
    };
    let mut without = doc.root.clone();
    if !remove_ours(&mut without) {
        return Link::Off;
    }
    let whole = entries(agent, exe)
        .iter()
        .all(|(event, want)| ours(event).iter().any(|g| g.line() == want.line()));
    if whole {
        Link::On
    } else {
        Link::Broken
    }
}

// ---- the status line --------------------------------------------------------

const STATUS_ARG: &str = " --statusline";

/// Letters a command line leaves alone in every shell.
fn encode(s: &str) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in s.as_bytes().chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..=c.len() {
            out.push(ABC[(n >> (18 - 6 * k) & 63) as usize] as char);
        }
    }
    out
}

pub fn decode(s: &str) -> Option<String> {
    let mut out = Vec::new();
    let (mut n, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        n = (n << 6 | v as u32) & 0xFFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    String::from_utf8(out).ok()
}

/// Our status line command, if that is what it is: the program, and the command it runs as well.
fn ours_status(cmd: &str) -> Option<(&str, Option<String>)> {
    let (exe, rest) = cmd.split_once(STATUS_ARG)?;
    is_app(exe.trim()).then_some(())?;
    let rest = rest.trim();
    Some((
        exe.trim(),
        if rest.is_empty() {
            None
        } else {
            Some(decode(rest)?)
        },
    ))
}

/// Puts us in front of the status line that is there, which goes on working. `exe` must need no
/// quotes.
fn status_on(src: &str, exe: &str) -> Option<(String, Vec<String>)> {
    let mut doc = Doc::new(src)?;
    let own = || read(r#"{"type": "command", "command": ""}"#).unwrap_or(Node::Obj(Vec::new()));
    let line = doc.root.entry("statusLine", own())?;
    // Another kind of status line than the one we know how to run.
    (line.get("type").and_then(Node::str).as_deref() == Some("command")).then_some(())?;
    let old = line.get("command").and_then(Node::str)?;
    let old = match ours_status(&old) {
        Some((_, inner)) => inner.unwrap_or_default(),
        None => old,
    };
    let cmd = format!(
        "{exe}{STATUS_ARG}{}{}",
        if old.is_empty() { "" } else { " " },
        encode(&old)
    );
    *line.get_mut("command")? = Node::Raw(escape_str(&cmd));
    let mut rows = vec![format!("\"statusLine\": {}", line.line())];
    if !old.is_empty() {
        rows.push(format!("It goes on running yours: {old}"));
    }
    Some((doc.text(), rows))
}

fn status_off(src: &str) -> Option<String> {
    let mut doc = Doc::new(src)?;
    let cmd = doc
        .root
        .get("statusLine")
        .and_then(|l| l.get("command"))
        .and_then(Node::str)
        .unwrap_or_default();
    let Some((_, inner)) = ours_status(&cmd) else {
        return Some(src.to_string());
    };
    match inner {
        Some(old) => {
            *doc.root.get_mut("statusLine")?.get_mut("command")? = Node::Raw(escape_str(&old))
        }
        None => {
            if let Node::Obj(v) = &mut doc.root {
                v.retain(|(k, _)| text(k) != "statusLine");
            }
        }
    }
    Some(doc.text())
}

fn status_link(src: &str, exe: &str) -> Link {
    let Some(doc) = Doc::new(src) else {
        return Link::Unreadable;
    };
    let cmd = doc
        .root
        .get("statusLine")
        .and_then(|l| l.get("command"))
        .and_then(Node::str)
        .unwrap_or_default();
    match ours_status(&cmd) {
        None => Link::Off,
        Some((at, _)) if at.eq_ignore_ascii_case(exe) => Link::On,
        Some(_) => Link::Broken,
    }
}

// ---- files ------------------------------------------------------------------

/// The agent's settings folder. Test copies of the app get one of their own, so that they can
/// never touch the real one.
fn home(agent: Agent) -> PathBuf {
    let (var, dir) = match agent {
        Agent::Claude => ("CLAUDE_CONFIG_DIR", ".claude"),
        Agent::Codex => ("CODEX_HOME", ".codex"),
    };
    let test = ["INKPILL_OFFSCREEN", "INKPILL_MULTI"]
        .iter()
        .any(|v| std::env::var_os(v).is_some());
    if test || cfg!(test) {
        return crate::config::app_data_dir().join("agent-home").join(dir);
    }
    let set = |v: &str| {
        std::env::var_os(v)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    set(var).unwrap_or_else(|| set("USERPROFILE").unwrap_or_default().join(dir))
}

fn settings_file(agent: Agent) -> PathBuf {
    let f = home(agent).join(if agent == Agent::Claude {
        "settings.json"
    } else {
        "hooks.json"
    });
    // People keep these in a dotfiles folder and link to them.
    std::fs::canonicalize(&f)
        .map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\")))
        .unwrap_or(f)
}

/// `Ok("")` when there is no such file yet.
fn load(path: &Path) -> Result<String, ()> {
    match std::fs::read(path) {
        Ok(b) => String::from_utf8(b).map_err(drop),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(_) => Err(()),
    }
}

/// Our own path. For commands that go through a shell: one that needs no quotes, if there is one.
fn own_path(shell: bool) -> Option<String> {
    let p = std::env::current_exe()
        .ok()?
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    if !shell {
        return Some(p);
    }
    let easy = |p: &str| {
        p.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, ':' | '\\' | '/' | '.' | '-' | '_' | '~')
        })
    };
    if easy(&p) {
        return Some(p);
    }
    short_path(&p).filter(|p| easy(p) && is_app(p))
}

/// The 8.3 name of the folder, with the file's own name.
fn short_path(p: &str) -> Option<String> {
    let (dir, file) = p.rsplit_once('\\')?;
    let mut buf = [0u16; 600];
    let n = unsafe {
        windows::Win32::Storage::FileSystem::GetShortPathNameW(
            &windows::core::HSTRING::from(dir),
            Some(&mut buf),
        )
    } as usize;
    (n > 0 && n < buf.len()).then(|| format!("{}\\{file}", String::from_utf16_lossy(&buf[..n])))
}

fn hook_exe(agent: Agent) -> Option<String> {
    own_path(agent == Agent::Codex)
}

fn status_exe() -> Option<String> {
    // Git Bash takes a backslash for something else.
    own_path(true).map(|p| p.replace('\\', "/"))
}

pub fn link(agent: Agent) -> Link {
    if !home(agent).is_dir() {
        return Link::Missing;
    }
    match load(&settings_file(agent)) {
        Ok(s) => link_of(&s, agent, &hook_exe(agent).unwrap_or_default()),
        Err(()) => Link::Unreadable,
    }
}

pub fn limits_link() -> Link {
    if !home(Agent::Claude).is_dir() {
        return Link::Missing;
    }
    match load(&settings_file(Agent::Claude)) {
        Ok(s) => status_link(&s, &status_exe().unwrap_or_default()),
        Err(()) => Link::Unreadable,
    }
}

const SAME: &str = "Nothing else in the file changes.";
const UNREADABLE: &str = "Its settings file can't be read, so nothing was changed";
const NO_PATH: &str = "Move Inkpill to a folder without spaces in its name first";

struct Plan {
    path: PathBuf,
    old: String,
    new: String,
    rows: Vec<String>,
}

fn plan(agent: Agent, limits: bool) -> Result<Plan, &'static str> {
    let path = settings_file(agent);
    let old = load(&path).map_err(|_| UNREADABLE)?;
    let (new, rows) = if limits {
        status_on(&old, &status_exe().ok_or(NO_PATH)?)
    } else {
        connect_text(&old, agent, &hook_exe(agent).ok_or(NO_PATH)?)
    }
    .ok_or(UNREADABLE)?;
    Ok(Plan {
        path,
        old,
        new,
        rows,
    })
}

fn backup_of(path: &Path) -> PathBuf {
    let t = crate::util::local_now();
    let stamp = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    );
    let mut n = path.as_os_str().to_owned();
    n.push(format!(".inkpill-{stamp}.bak"));
    n.into()
}

/// What connecting would change, without changing it.
pub fn preview(agent: Agent, limits: bool) -> Result<Preview, &'static str> {
    let p = plan(agent, limits)?;
    let doc = Doc::new(&p.old);
    let off = !limits
        && doc.as_ref().and_then(|d| d.root.get("disableAllHooks"))
            == Some(&Node::Raw("true".into()));
    let tidy = doc.is_some_and(|d| d.text() != p.old) && !p.old.trim().is_empty();
    Ok(Preview {
        agent,
        limits,
        file: p.path.to_string_lossy().into(),
        backup: if p.old.is_empty() {
            String::new()
        } else {
            backup_of(&p.path).to_string_lossy().into()
        },
        rows: p.rows,
        note: if off {
            "This file switches all hooks off (disableAllHooks), so nothing will arrive until that is changed."
        } else if tidy {
            "The rest keeps its order and values; only its line breaks are tidied."
        } else {
            SAME
        },
    })
}

fn save(path: &Path, old: &str, new: &str) -> Result<(), &'static str> {
    if old == new {
        return Ok(());
    }
    // The agent may have written to it in the meantime.
    if load(path).as_deref() != Ok(old) {
        return Err("The file changed just now, please try again");
    }
    const FAILED: &str = "The file couldn't be written, so nothing was changed";
    if !old.is_empty() {
        std::fs::write(backup_of(path), old).map_err(|_| FAILED)?;
    }
    crate::util::write_atomic(path, new).map_err(|_| FAILED)
}

/// Makes the change that `seen` showed, or none if it would no longer be the same one.
pub fn connect(seen: &Preview) -> Result<(), &'static str> {
    let p = plan(seen.agent, seen.limits)?;
    if p.rows != seen.rows || p.path.to_string_lossy() != seen.file {
        return Err("The file changed just now, please look again");
    }
    save(&p.path, &p.old, &p.new)
}

pub fn disconnect(agent: Agent, limits: bool) -> Result<(), &'static str> {
    let path = settings_file(agent);
    let old = load(&path).map_err(|_| UNREADABLE)?;
    let new = if limits {
        status_off(&old)
    } else {
        disconnect_text(&old)
    }
    .ok_or(UNREADABLE)?;
    save(&path, &old, &new)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Inkpill\inkpill.exe";
    /// Laid out the way Claude Code writes it.
    const FILE: &str = r#"{
  "model": "opus",
  "cleanupPeriodDays": 1e2,
  "permissions": {
    "allow": [
      "Bash(npm run \"x\")",
      "WebFetch"
    ],
    "deny": []
  },
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "node mine.js"
          }
        ]
      }
    ],
    "PreToolUse": []
  },
  "env": {}
}
"#;

    #[test]
    fn connecting_adds_and_disconnecting_restores() {
        for agent in Agent::ALL {
            assert_eq!(link_of(FILE, agent, EXE), Link::Off);
            let (on, rows) = connect_text(FILE, agent, EXE).unwrap();
            assert_eq!(link_of(&on, agent, EXE), Link::On);
            assert_eq!(rows.len(), if agent == Agent::Claude { 9 } else { 6 });
            // Every row of the old file is still there, in its order.
            let mut lines = on.lines().map(|l| l.trim_end_matches(','));
            for l in FILE.lines().map(|l| l.trim_end_matches(',')) {
                assert!(lines.any(|n| n == l), "{l}");
            }
            assert_eq!(disconnect_text(&on).as_deref(), Some(FILE));
            // Twice is the same as once.
            assert_eq!(connect_text(&on, agent, EXE).unwrap().0, on);
            // It moved: repaired in place, never doubled.
            let moved = r"D:\Tools\inkpill.exe";
            assert_eq!(link_of(&on, agent, moved), Link::Broken);
            let fixed = connect_text(&on, agent, moved).unwrap().0;
            assert_eq!(link_of(&fixed, agent, moved), Link::On);
            assert_eq!(disconnect_text(&fixed).as_deref(), Some(FILE));
        }
        assert_eq!(disconnect_text(FILE).as_deref(), Some(FILE));
    }

    #[test]
    fn the_entry_is_what_the_agent_expects() {
        let on = connect_text("", Agent::Claude, EXE).unwrap().0;
        let doc = read(&on).unwrap();
        let hook = |event: &str| match doc.get("hooks").and_then(|h| h.get(event)) {
            Some(Node::Arr(g)) => g[0].line(),
            _ => panic!("{event}"),
        };
        assert_eq!(
            hook("PermissionRequest"),
            r#"{"hooks": [{"type": "command", "command": "C:\\Program Files\\Inkpill\\inkpill.exe", "args": ["--hook"], "timeout": 60}]}"#
        );
        assert!(hook("PostToolUse").contains(r#""async": true"#));
        let codex = connect_text("", Agent::Codex, r"C:\inkpill.exe").unwrap().0;
        assert!(codex.contains(r#""command": "C:\\inkpill.exe --hook codex""#));
        // Naming this tool in a filter would switch off a part of Claude Code.
        assert!(!on.contains("ExitPlanMode"));
    }

    #[test]
    fn layouts_are_kept_and_odd_files_refused() {
        let crlf = FILE.replace('\n', "\r\n").replace("  ", "\t");
        let bom = format!("\u{feff}{}", crlf.trim_end());
        for f in [FILE, &crlf, &bom] {
            let on = connect_text(f, Agent::Claude, EXE).unwrap().0;
            assert_eq!(disconnect_text(&on).as_deref(), Some(f));
        }
        for bad in [
            "{",
            "[]",
            "// hi\n{}",
            r#"{"a":1,}"#,
            r#"{"hooks":[]}"#,
            r#"{"hooks":{"Stop":{}}}"#,
            r#"{"a":nope}"#,
            r#"{"a":1} x"#,
            r#"{"a":"b"#,
            r#"{"a":"\"#,
        ] {
            assert!(connect_text(bad, Agent::Claude, EXE).is_none(), "{bad}");
        }
        assert!(read(&"[".repeat(100_000)).is_none());
        assert_eq!(link_of("{", Agent::Claude, EXE), Link::Unreadable);
    }

    #[test]
    fn only_our_own_entries_go() {
        // One of ours in a group with somebody else's.
        let src = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"C:\\inkpill.exe","args":["--hook"]},{"type":"command","command":"C:\\inkpill.exe","args":["--notify","done"]},{"type":"command","command":"echo --hook"}]}]}}"#;
        let out = disconnect_text(src).unwrap();
        assert!(
            !out.contains(r#""--hook"]"#)
                && out.contains("--notify")
                && out.contains("echo --hook"),
            "{out}"
        );
    }

    #[test]
    fn the_status_line_wraps_and_comes_back() {
        let exe = "C:/Apps/inkpill.exe";
        let mine = r#"{
  "statusLine": {
    "type": "command",
    "command": "node ~/.claude/s.js \"é\" | head -1",
    "padding": 0
  },
  "model": "x"
}
"#;
        let (on, rows) = status_on(mine, exe).unwrap();
        assert_eq!(status_link(&on, exe), Link::On);
        assert!(on.contains("\"padding\": 0") && rows.len() == 2);
        assert_eq!(status_on(&on, exe).unwrap().0, on);
        assert_eq!(status_link(&on, "D:/inkpill.exe"), Link::Broken);
        assert_eq!(status_off(&on).as_deref(), Some(mine));
        // None before: none after.
        let (on, rows) = status_on("{\n  \"model\": \"x\"\n}\n", exe).unwrap();
        assert!(on.contains(r#""command": "C:/Apps/inkpill.exe --statusline""#) && rows.len() == 1);
        assert_eq!(
            status_off(&on).as_deref(),
            Some("{\n  \"model\": \"x\"\n}\n")
        );
        assert_eq!(status_off(mine).as_deref(), Some(mine));
        assert!(status_on(r#"{"statusLine":"x"}"#, exe).is_none());
    }

    #[test]
    fn commands_survive_encoding() {
        for s in ["", "a", "ab", "abc", "node \"x y\" | é 🎵 \\ $HOME"] {
            let e = encode(s);
            assert!(e
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'));
            assert_eq!(decode(&e).as_deref(), Some(s));
        }
        assert_eq!(decode("a b"), None);
    }

    /// The whole way through real files, in the test copy's own folder.
    #[test]
    fn files_are_backed_up_and_put_back() {
        let dir = home(Agent::Claude);
        assert!(
            dir.starts_with(crate::config::app_data_dir()),
            "never the real one"
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(link(Agent::Claude), Link::Missing);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(&file, FILE).unwrap();
        let p = plan(Agent::Claude, false).unwrap();
        // Changed behind our back.
        assert!(save(&p.path, "{}", &p.new).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), FILE);
        save(&p.path, &p.old, &p.new).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), p.new);
        let copies: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".bak"))
            .collect();
        assert_eq!(copies.len(), 1);
        assert_eq!(std::fs::read_to_string(copies[0].path()).unwrap(), FILE);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
