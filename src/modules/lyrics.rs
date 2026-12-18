use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_FLAG_SECURE,
};

use crate::config::app_data_dir;
use crate::json_mini::{self, JsonVal};

#[derive(Debug, Clone)]
pub struct LrcLine {
    pub time_secs: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct LyricsResult {
    pub track_key: String,
    pub synced: Vec<LrcLine>,
    pub plain: Vec<String>,
    pub loading: bool,
    #[allow(dead_code)] // kept for diagnostics
    pub error: String,
}

pub fn parse_lrc(raw: &str) -> Vec<LrcLine> {
    let mut out = Vec::new();
    for line in raw.lines() {
        // A line may carry several stamps: "[00:10.00][01:20.00]chorus".
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        while let Some(r) = rest.strip_prefix('[') {
            let Some((ts, after)) = r.split_once(']') else { break };
            let parsed = ts.split_once(':').and_then(|(m, s)| {
                Some(m.trim().parse::<f64>().ok()? * 60.0 + s.trim().parse::<f64>().ok()?)
            });
            match parsed {
                Some(t) if t >= 0.0 => stamps.push(t),
                _ => break, // metadata tag like [ar:Artist]
            }
            rest = after;
        }
        let text = rest.trim();
        for t in stamps {
            // Empty text is kept: it marks an instrumental gap.
            out.push(LrcLine { time_secs: t, text: text.to_string() });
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

pub fn active_line_index(lines: &[LrcLine], pos_secs: f64) -> Option<usize> {
    // Before the first line is due (song intro) nothing is being sung yet.
    if lines.is_empty() || lines[0].time_secs > pos_secs + 0.15 {
        return None;
    }
    let mut idx = 0;
    for (i, line) in lines.iter().enumerate() {
        if line.time_secs <= pos_secs + 0.15 {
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
    let lead = pos_secs + 0.15;
    let Some(idx) = active_line_index(lines, pos_secs) else {
        // Intro: the first line is about to land.
        return lines.first().is_some_and(|l| l.time_secs - lead < 0.05);
    };
    let since = lead - lines[idx].time_secs;
    let until_next = lines.get(idx + 1).map(|l| l.time_secs - lead).unwrap_or(f64::MAX);
    (0.0..0.45).contains(&since) || until_next < 0.05
}

fn cache_path(track_key: &str) -> PathBuf {
    let dir = app_data_dir().join("lyrics_cache");
    let _ = fs::create_dir_all(&dir);
    let mut hash: u64 = 14695981039346656037;
    for b in track_key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    dir.join(format!("{hash:016x}.json"))
}

fn url_encode(s: &str) -> String {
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
    unsafe {
        let agent = HSTRING::from("NotchWindows/0.1");
        let h_session = WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let h_host = HSTRING::from(host);
        let h_conn = WinHttpConnect(h_session, &h_host, 443, 0);
        if h_conn.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpConnect failed".into());
        }
        let h_verb = HSTRING::from("GET");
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
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpOpenRequest failed".into());
        }
        let ok = WinHttpSendRequest(h_req, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_req, std::ptr::null_mut()).is_ok();
        let mut body = Vec::new();
        if ok {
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
            }
        }
        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_conn);
        let _ = WinHttpCloseHandle(h_session);
        if body.is_empty() {
            return Err("empty response".into());
        }
        String::from_utf8(body).map_err(|_| "invalid utf8".into())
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
    if title.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let cpath = cache_path(&key);
        if let Ok(cached) = fs::read_to_string(&cpath) {
            if let Some(res) = decode_lrclib_json(&key, &cached) {
                let _ = tx.send(res);
                return;
            }
        }
        // Browsers often report no duration; lrclib's /api/get treats duration
        // as an exact match, so leave it out rather than sending 0.
        let mut query = format!(
            "/api/get?track_name={}&artist_name={}&album_name={}",
            url_encode(&title),
            url_encode(&artist),
            url_encode(&album),
        );
        if duration_secs >= 1.0 {
            query.push_str(&format!("&duration={}", duration_secs.round() as i64));
        }
        let search = format!(
            "/api/search?track_name={}&artist_name={}",
            url_encode(&title),
            url_encode(&artist),
        );
        let mut result = winhttp_get("lrclib.net", &query);
        let mut found = result.as_ref().ok().and_then(|b| decode_lrclib_json(&key, b).map(|r| (b.clone(), r)));
        if found.is_none() {
            // Exact match failed (different album name, duration off by a few
            // seconds...): fall back to the fuzzy search and take the first hit.
            if let Ok(body) = winhttp_get("lrclib.net", &search) {
                if let Ok(JsonVal::Arr(items)) = json_mini::parse(&body) {
                    found = items.iter().find_map(|it| {
                        let raw = json_mini::to_string_pretty(it);
                        decode_lrclib_json(&key, &raw).map(|r| (raw, r))
                    });
                }
                result = Ok(body);
            }
        }
        match result {
            Ok(_) => {
                if let Some((raw, res)) = found {
                    // Only real lyrics are cached, never 404 / error bodies.
                    let _ = crate::util::write_atomic(&cpath, &raw);
                    let _ = tx.send(res);
                } else {
                    let _ = tx.send(LyricsResult {
                        track_key: key,
                        error: "No lyrics found".into(),
                        ..Default::default()
                    });
                }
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
    let _ = BTreeMap::<String, JsonVal>::new();
    Some(LyricsResult {
        track_key: track_key.to_string(),
        synced,
        plain,
        loading: false,
        error: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
