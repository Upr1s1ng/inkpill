use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_OPTION_DECOMPRESSION, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

use crate::config::app_data_dir;
use crate::json_mini::{self, JsonVal};

/// Hard cap on any HTTP response body we buffer (a hostile or broken server can't balloon memory).
pub(crate) const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct LrcLine {
    pub time_secs: f64,
    pub text: String,
    /// (time, byte offset in `text`) of every word, when the source has word timing.
    pub words: Vec<(f64, usize)>,
}

#[derive(Debug, Clone, Default)]
pub struct LyricsResult {
    pub track_key: String,
    pub synced: Vec<LrcLine>,
    pub plain: Vec<String>,
    /// One per synced line ("" = none), empty until a translation arrives.
    pub translated: Vec<String>,
    pub loading: bool,
    #[allow(dead_code)] // kept for diagnostics
    pub error: String,
}

fn parse_stamp(ts: &str) -> Option<f64> {
    let (m, s) = ts.split_once(':')?;
    Some(m.trim().parse::<f64>().ok()? * 60.0 + s.trim().parse::<f64>().ok()?).filter(|t| t.is_finite())
}

/// Enhanced LRC marks every word ("<00:12.10>Hello <00:12.60>there"): takes the marks out and
/// returns where and when each word starts.
fn split_word_stamps(s: &str) -> (String, Vec<(f64, usize)>) {
    let mut out = String::with_capacity(s.len());
    let mut words = Vec::new();
    let push = |out: &mut String, part: &str| {
        for w in part.split_inclusive(char::is_whitespace) {
            let word = w.trim();
            if !word.is_empty() {
                out.push_str(word);
            }
            if word.len() < w.len() && !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        }
    };
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        let (head, tail) = rest.split_at(i);
        push(&mut out, head);
        match tail[1..].split_once('>').and_then(|(ts, after)| Some((parse_stamp(ts)?, after))) {
            Some((t, after)) => {
                words.push((t, out.len()));
                rest = after;
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    push(&mut out, rest);
    out.truncate(out.trim_end().len());
    // A mark behind the last word only says when it ends.
    words.retain(|w| w.1 < out.len());
    (out, words)
}

pub fn parse_lrc(raw: &str) -> Vec<LrcLine> {
    let mut out = Vec::new();
    // Standard `[offset:+250]` tag (ms): positive = lyrics appear sooner.
    let tag_offset = raw
        .lines()
        .find_map(|l| l.trim().strip_prefix("[offset:").and_then(|r| r.split_once(']')).and_then(|(v, _)| v.trim().parse::<f64>().ok()))
        .unwrap_or(0.0)
        / 1000.0;
    for line in raw.lines() {
        // A line may carry several stamps: "[00:10.00][01:20.00]chorus".
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        while let Some(r) = rest.strip_prefix('[') {
            let Some((ts, after)) = r.split_once(']') else { break };
            match parse_stamp(ts) {
                Some(t) if t >= 0.0 => stamps.push(t),
                _ => break, // metadata tag like [ar:Artist]
            }
            rest = after;
        }
        let (text, mut words) = split_word_stamps(rest);
        words.iter_mut().for_each(|w| w.0 -= tag_offset);
        // Word times belong to one place in the song, and to the original spelling.
        let romanize = crate::modules::romanize::enabled();
        if stamps.len() > 1 || romanize {
            words.clear();
        }
        for t in stamps {
            // Empty text is kept: it marks an instrumental gap.
            let shown = if romanize { crate::modules::romanize::romanize(&text) } else { text.clone() };
            out.push(LrcLine { time_secs: (t - tag_offset).max(0.0), text: shown, words: words.clone() });
        }
    }
    out.sort_by(|a, b| a.time_secs.partial_cmp(&b.time_secs).unwrap_or(std::cmp::Ordering::Equal));
    // Collapse runs of gaps and drop leading gaps.
    out.dedup_by(|b, a| a.text.is_empty() && b.text.is_empty());
    while out.first().is_some_and(|l| l.text.is_empty()) {
        out.remove(0);
    }
    out
}

/// Milliseconds added to the reported playback position before matching lyric lines. Spotify's
/// reported position lags what is audible by up to ~1 s, so lines are brought forward; the user
/// can nudge it (Music tab drawer, saved as `lyric_offset_ms`).
static LEAD_MS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(900);

pub fn lyric_lead() -> f64 {
    LEAD_MS.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0
}

pub fn set_lyric_lead_ms(ms: i32) {
    LEAD_MS.store(ms.clamp(-3000, 3000), std::sync::atomic::Ordering::Relaxed);
}

/// Per-song sync offsets (ms), remembered between runs: a nudge made on one song applies to that
/// song only, other songs keep the default.
static SONG_OFFSETS: std::sync::Mutex<Option<std::collections::HashMap<String, i32>>> = std::sync::Mutex::new(None);

fn offsets_path() -> std::path::PathBuf {
    crate::config::app_data_dir().join("lyric_offsets.json")
}

fn with_offsets<R>(f: impl FnOnce(&mut std::collections::HashMap<String, i32>) -> R) -> R {
    let mut g = SONG_OFFSETS.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(|| {
        let mut m = std::collections::HashMap::new();
        if let Ok(txt) = std::fs::read_to_string(offsets_path()) {
            if let Ok(JsonVal::Obj(o)) = json_mini::parse(&txt) {
                for (k, v) in o {
                    if let Some(n) = v.as_f64() {
                        m.insert(k, n as i32);
                    }
                }
            }
        }
        m
    });
    f(map)
}

/// Switches the active lead to this song's saved offset, or `default_ms` when it has none.
pub fn apply_song_offset(key: &str, default_ms: i32) {
    let ms = with_offsets(|m| m.get(key).copied()).unwrap_or(default_ms);
    set_lyric_lead_ms(ms);
}

/// Remembers the current lead for this song.
pub fn save_song_offset(key: &str) {
    let ms = (lyric_lead() * 1000.0).round() as i32;
    with_offsets(|m| {
        m.insert(key.to_string(), ms);
        if m.len() > 2000 {
            if let Some(k) = m.keys().next().cloned() {
                m.remove(&k);
            }
        }
        let obj: std::collections::BTreeMap<String, JsonVal> = m.iter().map(|(k, v)| (k.clone(), JsonVal::Num(*v as f64))).collect();
        let _ = crate::util::write_atomic(offsets_path(), json_mini::to_string_pretty(&JsonVal::Obj(obj.into_iter().collect())));
    });
}

pub fn active_line_index(lines: &[LrcLine], pos_secs: f64) -> Option<usize> {
    // Before the first line is due (song intro) nothing is being sung yet.
    if lines.is_empty() || lines[0].time_secs > pos_secs + lyric_lead() {
        return None;
    }
    let mut idx = 0;
    for (i, line) in lines.iter().enumerate() {
        if line.time_secs <= pos_secs + lyric_lead() {
            idx = i;
        } else {
            break;
        }
    }
    Some(idx)
}

/// True while a line change is animating (or about to start), i.e. when the
/// collapsed ticker needs 60 fps; between changes 30 fps is plenty.
pub fn line_transition_near(lines: &[LrcLine], pos_secs: f64) -> bool {
    let lead = pos_secs + lyric_lead();
    let Some(idx) = active_line_index(lines, pos_secs) else {
        // Intro: the first line is about to land.
        return lines.first().is_some_and(|l| l.time_secs - lead < 0.05);
    };
    let since = lead - lines[idx].time_secs;
    let until_next = lines.get(idx + 1).map(|l| l.time_secs - lead).unwrap_or(f64::MAX);
    (0.0..0.45).contains(&since) || until_next < 0.5
}

/// Keep only the `max` most recently written cache files.
fn evict_cache(dir: Option<&std::path::Path>, max: usize) {
    let Some(dir) = dir else { return };
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut files: Vec<_> = rd.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if files.len() <= max {
        return;
    }
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, p) in files.into_iter().skip(max) {
        let _ = fs::remove_file(p);
    }
}

/// Characters Windows forbids in file names are dropped so "AC/DC" maps to "ACDC".
pub fn override_file_name(artist: &str, title: &str) -> String {
    let bad = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let clean = |s: &str| s.chars().filter(|c| !bad.contains(c) && !c.is_control()).collect::<String>().trim().to_string();
    format!("{} - {}.lrc", clean(artist), clean(title))
}

fn override_lyrics(key: &str, title: &str, artist: &str) -> Option<LyricsResult> {
    let path = app_data_dir().join("lyrics").join(override_file_name(artist, title));
    let raw = fs::read_to_string(path).ok()?;
    let synced = parse_lrc(&raw);
    let plain: Vec<String> = if synced.is_empty() { raw.lines().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect() } else { Vec::new() };
    if synced.is_empty() && plain.is_empty() {
        return None;
    }
    Some(LyricsResult { track_key: key.to_string(), synced, plain, ..Default::default() })
}

fn cache_path(track_key: &str) -> PathBuf {
    let dir = app_data_dir().join("lyrics_cache");
    let _ = fs::create_dir_all(&dir);
    let mut hash: u64 = 14695981039346656037 ^ 0x5; // v4: completeness-scored lyrics
    for b in track_key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    dir.join(format!("{hash:016x}.json"))
}

pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub(crate) fn winhttp_get(host: &str, path_and_query: &str) -> Result<String, String> {
    winhttp_do(host, path_and_query, "GET", None)
}

/// POST of an `application/x-www-form-urlencoded` body (used for OAuth token exchange).
pub(crate) fn winhttp_post_form(host: &str, path: &str, body: &str) -> Result<String, String> {
    winhttp_do(host, path, "POST", Some(body))
}

fn winhttp_do(host: &str, path_and_query: &str, verb: &str, body_out: Option<&str>) -> Result<String, String> {
    let (_, body) = winhttp_full(host, path_and_query, verb, body_out, None)?;
    if body.is_empty() {
        return Err("empty response".into());
    }
    Ok(body)
}

/// Authenticated JSON API call: returns (HTTP status, body); the body may be empty (204).
pub(crate) fn winhttp_api(host: &str, path_and_query: &str, verb: &str, bearer: &str) -> Result<(u32, String), String> {
    winhttp_full(host, path_and_query, verb, None, Some(bearer))
}

/// Authenticated request with a body; a body starting with `{` is sent as JSON.
pub(crate) fn winhttp_api_body(host: &str, path_and_query: &str, verb: &str, bearer: &str, body: &str) -> Result<(u32, String), String> {
    winhttp_full(host, path_and_query, verb, Some(body), Some(bearer))
}

fn winhttp_full(
    host: &str,
    path_and_query: &str,
    verb: &str,
    body_out: Option<&str>,
    bearer: Option<&str>,
) -> Result<(u32, String), String> {
    let (status, body) = winhttp_raw(host, path_and_query, verb, body_out, bearer)?;
    String::from_utf8(body).map(|b| (status, b)).map_err(|_| "invalid utf8".into())
}

/// GET returning raw bytes (images); `None` unless HTTP 200.
pub(crate) fn winhttp_bytes(host: &str, path_and_query: &str) -> Option<Vec<u8>> {
    match winhttp_raw(host, path_and_query, "GET", None, None) {
        Ok((200, b)) if !b.is_empty() => Some(b),
        _ => None,
    }
}

/// GET returning the status and raw bytes.
pub(crate) fn winhttp_status(host: &str, path_and_query: &str) -> Result<(u32, Vec<u8>), String> {
    winhttp_raw(host, path_and_query, "GET", None, None)
}

/// One session for the whole run, so connections are reused instead of opened for every request.
fn session() -> Option<*mut core::ffi::c_void> {
    static SESSION: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let h = *SESSION.get_or_init(|| unsafe {
        let agent = HSTRING::from("InkpillWindows/0.1");
        let h = WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if !h.is_null() {
            // Ask for compressed answers; a server that has none sends plain text.
            let _ = WinHttpSetOption(Some(h), WINHTTP_OPTION_DECOMPRESSION, Some(&WINHTTP_DECOMPRESSION_FLAG_GZIP.to_ne_bytes()));
        }
        h as usize
    });
    (h != 0).then_some(h as *mut _)
}

fn winhttp_raw(
    host: &str,
    path_and_query: &str,
    verb: &str,
    body_out: Option<&str>,
    bearer: Option<&str>,
) -> Result<(u32, Vec<u8>), String> {
    unsafe {
        let h_session = session().ok_or("WinHttpOpen failed")?;
        let h_host = HSTRING::from(host);
        let h_conn = WinHttpConnect(h_session, &h_host, 443, 0);
        if h_conn.is_null() {
            return Err("WinHttpConnect failed".into());
        }
        let h_verb = HSTRING::from(verb);
        let h_path = HSTRING::from(path_and_query);
        let h_req = WinHttpOpenRequest(
            h_conn,
            &h_verb,
            &h_path,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_conn);
            return Err("WinHttpOpenRequest failed".into());
        }
        let mut hdr_text = String::new();
        if let Some(t) = bearer {
            hdr_text.push_str(&format!("Authorization: Bearer {t}\r\n"));
        }
        let sent = match body_out {
            Some(b) => {
                let ct = if b.starts_with('{') { "application/json" } else { "application/x-www-form-urlencoded" };
                hdr_text.push_str(&format!("Content-Type: {ct}\r\n"));
                let hdr: Vec<u16> = hdr_text.encode_utf16().collect();
                WinHttpSendRequest(h_req, Some(&hdr), Some(b.as_ptr() as *const _), b.len() as u32, b.len() as u32, 0).is_ok()
            }
            None => {
                if verb != "GET" {
                    hdr_text.push_str("Content-Length: 0\r\n");
                }
                let hdr: Vec<u16> = hdr_text.encode_utf16().collect();
                let h = if hdr.is_empty() { None } else { Some(&hdr[..]) };
                WinHttpSendRequest(h_req, h, None, 0, 0, 0).is_ok()
            }
        };
        let ok = sent
            && WinHttpReceiveResponse(h_req, std::ptr::null_mut()).is_ok();
        let mut body = Vec::new();
        let mut status: u32 = 0;
        if ok {
            let mut len = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut _),
                &mut len,
                std::ptr::null_mut(),
            );
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(h_req, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let mut buf = vec![0u8; avail as usize];
                let mut read: u32 = 0;
                if WinHttpReadData(h_req, buf.as_mut_ptr() as *mut _, avail, &mut read).is_err()
                    || read == 0
                {
                    break;
                }
                body.extend_from_slice(&buf[..read as usize]);
                if body.len() > MAX_RESPONSE_BYTES {
                    break;
                }
            }
        }
        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_conn);
        crate::modules::net::record(host, path_and_query.len() + hdr_text.len() + body_out.map_or(0, str::len), body.len());
        if !ok {
            return Err("request failed".into());
        }
        Ok((status, body))
    }
}

static ALT: std::sync::Mutex<Option<std::collections::HashMap<String, usize>>> = std::sync::Mutex::new(None);

fn alt_index(key: &str) -> usize {
    ALT.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(key).copied())).unwrap_or(0)
}

/// Switches to the next lyric version of the song (different upload / timing) and refetches.
pub fn next_version(title: String, artist: String, album: String, duration_secs: f64, tx: Sender<LyricsResult>) {
    let key = format!("{title}|{artist}|{album}");
    if let Ok(mut g) = ALT.lock() {
        *g.get_or_insert_with(Default::default).entry(key.clone()).or_insert(0) += 1;
    }
    let _ = fs::remove_file(cache_path(&key));
    fetch_lyrics_async(title, artist, album, duration_secs, tx);
}

/// Spotify (free tier) reports ads as a session too; never look lyrics up for them.
pub fn is_ad(title: &str, artist: &str) -> bool {
    let t = title.trim().to_ascii_lowercase();
    let a = artist.trim().to_ascii_lowercase();
    t == "advertisement" || t == "spotify" || (a == "spotify" && (t.is_empty() || t.contains("ad")))
}

/// Podcasts, mixes and films have no lyrics to look up; they get skip buttons instead.
pub fn is_long_form(duration_secs: f64) -> bool {
    duration_secs >= 20.0 * 60.0
}

/// Sends the lyrics, and once more with a translation when that is switched on.
fn deliver(res: LyricsResult, tx: &Sender<LyricsResult>) {
    let _ = tx.send(res.clone());
    let Some(to) = crate::modules::translate::lyrics_target() else { return };
    if res.synced.is_empty() {
        return;
    }
    let path = cache_path(&format!("{}|tr|{to}", res.track_key));
    let cached: Option<Vec<String>> = fs::read_to_string(&path).ok().and_then(|s| match json_mini::parse(&s) {
        Ok(JsonVal::Arr(a)) => Some(a.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect()),
        _ => None,
    });
    // Another version of the lyrics has other lines.
    let known = cached.filter(|c| c.len() == res.synced.len());
    let lines = known.or_else(|| {
        let t = crate::modules::translate::translate_lines(&res.synced, to)?;
        let json = JsonVal::Arr(t.iter().cloned().map(JsonVal::Str).collect());
        let _ = crate::util::write_atomic(&path, json_mini::to_string_pretty(&json));
        Some(t)
    });
    if let Some(translated) = lines {
        let _ = tx.send(LyricsResult { translated, ..res });
    }
}

pub fn fetch_lyrics_async(
    title: String,
    artist: String,
    album: String,
    duration_secs: f64,
    tx: Sender<LyricsResult>,
) {
    let key = format!("{title}|{artist}|{album}");
    if title.is_empty() || is_ad(&title, &artist) || is_long_form(duration_secs) {
        let _ = tx.send(LyricsResult { track_key: key, ..Default::default() });
        return;
    }
    std::thread::spawn(move || {
        // A hand-made `Artist - Title.lrc` in %LOCALAPPDATA%\Inkpill\lyrics wins over every online source.
        if let Some(res) = override_lyrics(&key, &title, &artist) {
            deliver(res, &tx);
            return;
        }
        let cpath = cache_path(&key);
        if let Ok(cached) = fs::read_to_string(&cpath) {
            if let Some(res) = decode_lrclib_json(&key, &cached) {
                deliver(res, &tx);
                return;
            }
        }
        match fetch_chain(&key, &title, &artist, &album, duration_secs) {
            Ok(Some((raw, res))) => {
                // Only real lyrics are cached, never 404 / error bodies.
                let _ = crate::util::write_atomic(&cpath, &raw);
                evict_cache(cpath.parent(), 600);
                deliver(res, &tx);
            }
            Ok(None) => {
                let _ = tx.send(LyricsResult {
                    track_key: key,
                    error: "No lyrics found".into(),
                    ..Default::default()
                });
            }
            Err(e) => {
                let _ = tx.send(LyricsResult {
                    track_key: key,
                    error: e,
                    ..Default::default()
                });
            }
        }
    });
}

/// "Song (feat. X) - Remastered 2011" -> "Song"; keeps the core title for fuzzy lookups.
fn clean_title(t: &str) -> String {
    let mut s = t.to_string();
    for sep in [
        " (", " [", " - ", " – ", " | ", " feat", " ft.", " with ", " official", " lyrics", " audio",
    ] {
        // ASCII lowercase keeps byte offsets valid for non-ASCII titles (to_lowercase can change lengths).
        if let Some(i) = s.to_ascii_lowercase().find(sep) {
            if i >= 2 && s.is_char_boundary(i) {
                s.truncate(i);
            }
        }
    }
    s.trim().to_string()
}

#[cfg(test)]
mod clean_title_tests {
    use super::clean_title;

    #[test]
    fn strips_noise() {
        assert_eq!(clean_title("Song (feat. X) - Remastered 2011"), "Song");
        assert_eq!(clean_title("Blinding Lights | Official Video"), "Blinding Lights");
        assert_eq!(clean_title("Hello Official Audio"), "Hello");
        assert_eq!(clean_title("Plain"), "Plain");
    }

    #[test]
    fn non_ascii_never_panics() {
        for t in ["İstanbul (live)", "夜に駆ける - YOASOBI", "Ünïcode ẞ [x]", "ᾈ - x"] {
            let _ = clean_title(t);
        }
        assert_eq!(clean_title("夜に駆ける - YOASOBI"), "夜に駆ける");
    }
}

/// Fuzzy results must be by the same artist; otherwise another song (or a cover) gets shown.
fn artist_matches(want: &str, got: &str) -> bool {
    let (w, g) = (norm(want), norm(got));
    w.is_empty() || (!g.is_empty() && (g.contains(&w) || w.contains(&g)))
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

fn to_raw(synced: &str, plain: &str) -> String {
    let mut m = BTreeMap::new();
    m.insert("syncedLyrics".to_string(), JsonVal::Str(synced.to_string()));
    m.insert("plainLyrics".to_string(), JsonVal::Str(plain.to_string()));
    json_mini::to_string_pretty(&JsonVal::Obj(m))
}

/// Picks the best lrclib hit: has synced lyrics, duration closest to the playing track.
fn best_lrclib(key: &str, body: &str, duration: f64, artist: &str) -> Option<(String, LyricsResult)> {
    let Ok(JsonVal::Arr(items)) = json_mini::parse(body) else {
        return None;
    };
    // Many uploads of the same song differ in timing; collect every plausible one.
    let mut cands: Vec<(f64, f64, String, LyricsResult)> = Vec::new(); // (dur diff, first_ts, raw, res)
    let mut plain: Option<(f64, String, LyricsResult)> = None;
    for it in &items {
        let raw = json_mini::to_string_pretty(it);
        let Some(res) = decode_lrclib_json(key, &raw) else { continue };
        let mut d = 0.0;
        if let JsonVal::Obj(m) = it {
            if !artist_matches(artist, m.get("artistName").and_then(JsonVal::as_str).unwrap_or("")) {
                continue;
            }
            d = m.get("duration").and_then(JsonVal::as_f64).unwrap_or(0.0);
        }
        if duration >= 1.0 && d > 0.0 && (d - duration).abs() > 3.5 {
            continue;
        }
        let diff = if duration >= 1.0 && d > 0.0 { (d - duration).abs() } else { 5.0 };
        if let Some(first) = res.synced.first() {
            let ts = first.time_secs;
            cands.push((diff, ts, raw, res));
        } else if plain.as_ref().is_none_or(|p| diff < p.0) {
            plain = Some((diff, raw, res));
        }
    }
    if cands.is_empty() {
        return plain.map(|(_, r, l)| (r, l));
    }
    // Copies of one upload prove nothing, so don't vote. Prefer the most complete
    // timeline: it should run close to the track's end and have the most lines.
    let score = |c: &(f64, f64, String, LyricsResult)| {
        let last = c.3.synced.last().map_or(0.0, |l| l.time_secs);
        let gap = if duration >= 1.0 { (duration - last).abs() } else { 0.0 };
        c.0 * 3.0 + gap * 0.5 - c.3.synced.len() as f64 * 0.05
    };
    cands.sort_by(|a, b| score(a).partial_cmp(&score(b)).unwrap_or(std::cmp::Ordering::Equal));
    let n = cands.len();
    let pick = cands.remove(alt_index(key) % n);
    Some((pick.2, pick.3))
}

/// NetEase Cloud Music: free, keyless, large catalogue with synced lyrics.
fn netease(key: &str, title: &str, artist: &str, duration: f64) -> Option<(String, LyricsResult)> {
    let q = format!("{} {}", clean_title(title), artist);
    let body = winhttp_get(
        "music.163.com",
        &format!("/api/search/get?s={}&type=1&offset=0&limit=8", url_encode(&q)),
    )
    .ok()?;
    let JsonVal::Obj(root) = json_mini::parse(&body).ok()? else { return None };
    let JsonVal::Obj(result) = root.get("result")? else { return None };
    let JsonVal::Arr(songs) = result.get("songs")? else { return None };
    let want = norm(&clean_title(title));
    for song in songs {
        let JsonVal::Obj(m) = song else { continue };
        let name = norm(m.get("name").and_then(JsonVal::as_str).unwrap_or(""));
        if name.is_empty() || !(name.contains(&want) || want.contains(&name)) {
            continue;
        }
        if let Some(JsonVal::Arr(arts)) = m.get("artists") {
            let ok = arts.iter().any(|a| matches!(a, JsonVal::Obj(o) if artist_matches(artist, o.get("name").and_then(JsonVal::as_str).unwrap_or(""))));
            if !ok {
                continue;
            }
        }
        let dur = m.get("duration").and_then(JsonVal::as_f64).unwrap_or(0.0) / 1000.0;
        if duration >= 1.0 && dur > 0.0 && (dur - duration).abs() > 3.5 {
            continue;
        }
        let Some(id) = m.get("id").and_then(JsonVal::as_f64) else { continue };
        let Ok(lb) = winhttp_get("music.163.com", &format!("/api/song/lyric?id={}&lv=1&kv=1&tv=-1", id as i64)) else { continue };
        let Ok(JsonVal::Obj(lo)) = json_mini::parse(&lb) else { continue };
        let Some(JsonVal::Obj(lrc)) = lo.get("lrc") else { continue };
        let text = lrc.get("lyric").and_then(JsonVal::as_str).unwrap_or("");
        // Drop the credit lines ("作词 : x", "Lyrics by : x") that open most NetEase files.
        let text: String = text
            .lines()
            .filter(|l| {
                let body = l.rsplit(']').next().unwrap_or(l);
                !(body.contains(" : ") || body.contains("：")) || body.chars().count() > 40
            })
            .collect::<Vec<_>>()
            .join("\n");
        let raw = to_raw(&text, "");
        if let Some(res) = decode_lrclib_json(key, &raw) {
            if res.synced.len() >= 3 {
                return Some((raw, res));
            }
        }
    }
    None
}

/// lrclib exact -> lrclib fuzzy (several spellings) -> NetEase -> plain lrclib text.
fn fetch_chain(key: &str, title: &str, artist: &str, album: &str, duration: f64) -> Result<Option<(String, LyricsResult)>, String> {
    // Browsers often report no duration; lrclib's /api/get treats duration
    // as an exact match, so leave it out rather than sending 0.
    let mut query = format!(
        "/api/get?track_name={}&artist_name={}&album_name={}",
        url_encode(title),
        url_encode(artist),
        url_encode(album),
    );
    if duration >= 1.0 {
        query.push_str(&format!("&duration={}", duration.round() as i64));
    }
    let mut net_ok = false;
    let clean = clean_title(title);
    let main_artist = artist.split([',', '&', ';']).next().unwrap_or(artist).trim().to_string();
    let searches = [
        format!("/api/search?track_name={}&artist_name={}", url_encode(title), url_encode(artist)),
        format!("/api/search?track_name={}&artist_name={}", url_encode(&clean), url_encode(&main_artist)),
        format!("/api/search?q={}", url_encode(&format!("{clean} {main_artist}"))),
        format!("/api/search?q={}", url_encode(&clean)),
    ];
    let mut plain_fallback: Option<(String, LyricsResult)> = None;
    for path in &searches {
        if let Ok(body) = winhttp_get("lrclib.net", path) {
            net_ok = true;
            if let Some((raw, res)) = best_lrclib(key, &body, duration, &main_artist) {
                if !res.synced.is_empty() {
                    return Ok(Some((raw, res)));
                }
                plain_fallback.get_or_insert((raw, res));
            }
        }
    }
    let first = winhttp_get("lrclib.net", &query);
    net_ok |= first.is_ok();
    if let Some(hit) = first.ok().and_then(|b| decode_lrclib_json(key, &b).filter(|r| !r.synced.is_empty()).map(|r| (b, r))) {
        return Ok(Some(hit));
    }
    if let Some(hit) = netease(key, title, &main_artist, duration) {
        return Ok(Some(hit));
    }
    if plain_fallback.is_some() {
        return Ok(plain_fallback);
    }
    if net_ok {
        Ok(None)
    } else {
        Err("Lyrics unavailable (offline?)".into())
    }
}

fn decode_lrclib_json(track_key: &str, raw: &str) -> Option<LyricsResult> {
    let JsonVal::Obj(map) = json_mini::parse(raw).ok()? else {
        return None;
    };
    let synced_raw = map
        .get("syncedLyrics")
        .and_then(JsonVal::as_str)
        .unwrap_or("");
    let plain_raw = map
        .get("plainLyrics")
        .and_then(JsonVal::as_str)
        .unwrap_or("");
    let synced = parse_lrc(synced_raw);
    let plain: Vec<String> = plain_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if synced.is_empty() && plain.is_empty() {
        return None;
    }
    Some(LyricsResult {
        track_key: track_key.to_string(),
        synced,
        plain,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live probe: `cargo test lyrics_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn lyrics_live() {
        for (t, a, d) in [("Blinding Lights", "The Weeknd", 200.0), ("Lose Yourself", "Eminem", 326.0), ("Mockingbird", "Eminem", 250.0), ("Immortals", "Fall Out Boy", 193.0)] {
            let r = fetch_chain("k", t, a, "", d);
            println!("{t}: {:?}", r.as_ref().map(|o| o.as_ref().map(|(_, l)| (l.synced.len(), l.plain.len()))));
        }
        let n = netease("k", "Blinding Lights", "The Weeknd", 200.0);
        println!("netease: {:?}", n.map(|(_, l)| l.synced.len()));
    }

    #[test]
    fn word_stamps_are_dropped() {
        let l = parse_lrc("[00:12.00]<00:12.00>Hello <00:12.60> there <3");
        assert_eq!(l[0].text, "Hello there <3");
        assert_eq!(l[0].words, vec![(12.0, 0), (12.6, 6)]);
        assert!(parse_lrc("[00:01.00][00:09.00]<00:01.00>la")[1].words.is_empty());
    }

    #[test]
    fn parses_basic_and_sorts() {
        let l = parse_lrc("[ar:Someone]\n[00:12.50]Second\n[00:02.00]First\n");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].text, "First");
        assert!((l[1].time_secs - 12.5).abs() < 1e-9);
    }

    #[test]
    fn expands_multi_stamp_lines() {
        let l = parse_lrc("[00:10.00][01:20.00]Chorus\n[00:30.00]Verse");
        let texts: Vec<_> = l.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["Chorus", "Verse", "Chorus"]);
    }

    #[test]
    fn keeps_single_gap_markers() {
        let l = parse_lrc("[00:01.00]\n[00:05.00]A\n[00:09.00]\n[00:10.00]\n[00:15.00]B");
        let texts: Vec<_> = l.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["A", "", "B"]);
    }

    #[test]
    fn active_line_tracks_position() {
        let l = parse_lrc("[00:05.00]A\n[00:10.00]B");
        assert_eq!(active_line_index(&l, 0.0), None); // intro: nothing sung yet
        assert_eq!(active_line_index(&l, 5.0), Some(0));
        assert_eq!(active_line_index(&l, 9.0), Some(0));
        assert_eq!(active_line_index(&l, 10.0), Some(1));
        assert_eq!(active_line_index(&[], 3.0), None);
    }
}

#[cfg(test)]
mod override_tests {
    use super::override_file_name;
    #[test]
    fn names_are_filesystem_safe() {
        assert_eq!(override_file_name("AC/DC", "Back In Black"), "ACDC - Back In Black.lrc");
        assert_eq!(override_file_name(" A ", "What?"), "A - What.lrc");
    }

    #[test]
    fn ads_are_skipped() {
        assert!(crate::modules::lyrics::is_ad("Advertisement", "Spotify"));
        assert!(crate::modules::lyrics::is_ad("Spotify", ""));
        assert!(!crate::modules::lyrics::is_ad("Wagwan", "Central Cee"));
    }
}
