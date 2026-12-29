//! Takes the parts of the app's modules that have nothing to do with Windows and writes them to
//! `$OUT_DIR/app.rs`, so the website draws with the same code and data types as the app.
//! If an item listed here is renamed in the app, this fails and says which one.

use quote::{quote, ToTokens};
use std::collections::BTreeSet;
use syn::{ImplItem, Item, UseTree};

enum Pick {
    /// Everything but these.
    Except(&'static [&'static str]),
    /// Only these. A type brings its `impl` blocks along; `Type!` leaves them out.
    Only(&'static [&'static str]),
}
use Pick::*;

/// (module, what to take, code that replaces what was left out)
const MODULES: &[(&str, Pick, &str)] = &[
    ("activity", Except(&[]), ""),
    (
        "agenda",
        Only(&["LinkStatus", "DayEvent", "Day"]),
        "pub fn summary() -> (String, Option<String>) { (\"Nothing coming up\".into(), None) }",
    ),
    ("agents", Except(&[]), ""),
    ("audio", Only(&["AppAudioSession", "SoundDevice", "looks_like_headphones"]), ""),
    ("bluetooth", Only(&["BtDevice", "LOW"]), ""),
    ("brightness", Only(&["BrightnessState"]), ""),
    ("clipboard", Only(&["ClipEntry", "ClipPic"]), ""),
    ("cmdtools", Except(&[]), ""),
    ("command", Except(&["shutdown", "launch", "PowerAction::run"]), ""),
    ("devices", Only(&["NetKind"]), ""),
    (
        "discord",
        Only(&["RpcStatus", "VoiceUser", "AvatarImg", "avatar_key", "DiscordVoiceState"]),
        "pub fn avatar_for(_: &VoiceUser) -> Option<Arc<AvatarImg>> { None }",
    ),
    (
        "lyrics",
        Only(&["LrcLine", "LyricsResult", "parse_stamp", "split_word_stamps", "parse_lrc", "LEAD_MS", "lyric_lead", "set_lyric_lead_ms", "active_line_index", "line_transition_near", "is_long_form"]),
        "",
    ),
    ("file_actions", Only(&["Action", "is_picture", "offered"]), ""),
    ("finder", Except(&[]), ""),
    ("media", Only(&["ArtImage", "MediaSnapshot", "accent_color"]), ""),
    ("notifications", Only(&["Toast", "History", "Row", "KEEP"]), "pub fn logo(_: &str) -> Option<Arc<CoverImg>> { None }"),
    ("phone", Only(&["View"]), ""),
    ("privacy", Only(&["SensorUse"]), ""),
    ("qr", Except(&[]), ""),
    ("quick", Only(&["SoundView", "AWAKE_MINS", "Awake", "Quick"]), ""),
    ("rates", Except(&["ensure_fresh", "is_currency"]), "pub fn is_currency(_: &str) -> bool { false }"),
    ("romanize", Except(&[]), ""),
    ("shelf", Only(&["ShelfItem"]), ""),
    ("slots", Except(&[]), ""),
    ("shortcuts", Only(&["AppShortcut"]), ""),
    ("spectrum", Only(&["ENABLED"]), "pub fn level(_: usize, _: usize) -> Option<f32> { None }"),
    (
        "spotify",
        Only(&["SpStatus", "SpotifyState", "SpView", "Device", "QueueItem", "Playlist", "CoverImg", "playing_from", "playlist_rows", "PLAYLIST_NAMES", "find_playlist"]),
        "pub fn cover_for(p: &Playlist) -> Option<Arc<CoverImg>> { crate::covers::cover(&p.image) }",
    ),
    ("stopwatch", Except(&[]), ""),
    (
        "sysstats",
        Only(&["SysStats", "HIST_LEN", "fmt_rate"]),
        "pub fn battery_text() -> String { \"Battery 78%\".into() }
         pub fn uptime_text() -> String { \"Up 3 h 12 min\".into() }
         pub fn memory_text() -> String { \"RAM 9.2 of 16 GB used\".into() }",
    ),
    ("system_events", Only(&["PowerInfo"]), ""),
    ("tasks", Except(&[]), ""),
    ("thumbs", Only(&["FileInfo!"]), "pub fn info(_: &str) -> FileInfo { FileInfo::default() }"),
    ("timer", Except(&[]), ""),
    ("translate", Only(&["LANGS", "LYRICS_TO", "set_lyrics", "lang", "parse_request"]), ""),
    (
        "updater",
        Only(&["UpStatus", "UpdateState"]),
        "pub const CURRENT: &str = \"\"; pub fn latest_notes() -> Vec<&'static str> { Vec::new() }",
    ),
    ("water", Except(&[]), ""),
    (
        "weather",
        Only(&["Report", "code_text"]),
        "pub fn lookup_city(c: &str) -> (String, bool) { (format!(\"Weather for {c} (in the app)\"), false) }",
    ),
];

const EXTRA: &str = "
    pub mod lookup {
        pub fn icon(_: &str) -> Option<std::sync::Arc<super::spotify::CoverImg>> { None }
    }
    pub mod winlist {
        pub fn list() -> Vec<(isize, String)> { Vec::new() }
        pub fn filter(_: &[(isize, String)], _: &str) -> Option<(isize, String)> { None }
    }
";

const STATE: Pick = Except(&["windows_uses_light"]);
const UTIL: Pick = Except(&["protect_secret", "unprotect_secret", "read_secret", "write_secret", "SECRET_PREFIX", "window_exe_name", "window_exe_path", "in_app_list", "exe_listed", "debug_report"]);

fn name_of(i: &Item) -> Option<String> {
    Some(match i {
        Item::Fn(f) => f.sig.ident.to_string(),
        Item::Struct(s) => s.ident.to_string(),
        Item::Enum(e) => e.ident.to_string(),
        Item::Const(c) => c.ident.to_string(),
        Item::Static(s) => s.ident.to_string(),
        Item::Type(t) => t.ident.to_string(),
        Item::Mod(m) => m.ident.to_string(),
        Item::Impl(i) => match &*i.self_ty {
            syn::Type::Path(p) => p.path.segments.last()?.ident.to_string(),
            _ => return None,
        },
        _ => return None,
    })
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("cfg") && a.meta.to_token_stream().to_string().contains("test"))
}

/// `use` lines that only make sense on Windows, or that reach for something left out.
fn foreign(t: &UseTree) -> bool {
    let s = t.to_token_stream().to_string().replace(' ', "");
    (s.starts_with("windows") && !s.contains("GetLocalTime") && !s.contains("SYSTEMTIME"))
        || s.starts_with("std::os")
        || s.contains("winhttp")
        || s.contains("DeviceEvent")
        || s.contains("screenshot")
        || s.contains("modules::jobs")
        || s.contains("modules::zip")
        || s.contains("timezone")
        || s.contains("std::net")
}

fn slice(file: &str, pick: &Pick, extra: &str) -> String {
    let path = format!("../../src/{file}.rs");
    println!("cargo:rerun-if-changed={path}");
    let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let parsed = syn::parse_file(&src).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut missing: BTreeSet<&str> = match pick {
        Except(n) | Only(n) => n.iter().copied().collect(),
    };
    let mut out = String::new();
    for mut item in parsed.items {
        if let Item::Use(u) = &item {
            if !foreign(&u.tree) {
                out += &quote!(#[allow(unused_imports)] #item).to_string();
            }
            continue;
        }
        let Some(name) = name_of(&item) else {
            if matches!(pick, Except(_)) {
                out += &item.to_token_stream().to_string();
            }
            continue;
        };
        if matches!(&item, Item::Mod(m) if test_only(&m.attrs)) {
            continue;
        }
        let is_impl = matches!(item, Item::Impl(_));
        let keep = match pick {
            Except(n) => {
                missing.remove(name.as_str());
                !n.contains(&name.as_str())
            }
            Only(n) => {
                let bare = format!("{name}!");
                let hit = n.iter().find(|x| **x == name || **x == bare);
                if let Some(h) = hit {
                    missing.remove(h);
                }
                hit.is_some_and(|h| !(is_impl && h.ends_with('!')))
            }
        };
        if !keep {
            continue;
        }
        if let (Item::Impl(b), Except(n)) = (&mut item, pick) {
            b.items.retain(|m| match m {
                ImplItem::Fn(f) => {
                    let full = format!("{name}::{}", f.sig.ident);
                    let hit = n.iter().find(|x| **x == full);
                    if let Some(h) = hit {
                        missing.remove(h);
                    }
                    hit.is_none()
                }
                _ => true,
            });
        }
        out += &item.to_token_stream().to_string();
    }
    assert!(missing.is_empty(), "{path} no longer has {missing:?}: update site/engine/build.rs");
    out + "\n" + extra + "\n"
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut out = String::from("pub mod modules {\n");
    for (m, pick, extra) in MODULES {
        out += &format!("pub mod {m} {{\n{}}}\n", slice(&format!("modules/{m}"), pick, extra));
    }
    out += EXTRA;
    out += "}\n";
    out += &format!("pub mod state {{\n{}}}\n", slice("state", &STATE, "pub fn windows_uses_light() -> bool { false }"));
    out += &format!("pub mod util {{\n{}}}\n", slice("util", &UTIL, ""));
    let dir = std::env::var("OUT_DIR").unwrap();
    std::fs::write(format!("{dir}/app.rs"), out).unwrap();
}
