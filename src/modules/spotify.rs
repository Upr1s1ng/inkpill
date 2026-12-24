//! Spotify's *own* volume slider via the Spotify Web API (Authorization Code + PKCE).
//!
//! Windows only exposes the mixer volume of Spotify.exe; the in-app slider is separate and can
//! only be read or set through the Web API (Premium account, one-time link). The user creates a
//! free developer app once, copies its Client ID, presses **Connect** in Inkpill, and approves in
//! the browser. Tokens live in `%LOCALAPPDATA%\Inkpill\spotify_token.json` and refresh silently.
//! PKCE means there is no client secret to handle.

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::config::app_data_dir;
use crate::json_mini::{self, JsonVal};
use crate::modules::lyrics::{url_encode, winhttp_api, winhttp_api_body, winhttp_post_form};

/// Must be registered verbatim in the Spotify developer app (loopback HTTP is allowed there).
pub const REDIRECT_URI: &str = "http://127.0.0.1:43821/callback";
pub const DASHBOARD_URL: &str = "https://developer.spotify.com/dashboard/create";
const SCOPES: &str = "user-read-playback-state user-modify-playback-state playlist-read-private playlist-read-collaborative user-library-read user-library-modify playlist-modify-private playlist-modify-public user-read-recently-played";
const POLL_EVERY: Duration = Duration::from_millis(1800);

#[derive(Debug, Clone, PartialEq, Default)]
pub enum SpStatus {
    /// No Client ID / token yet.
    #[default]
    NeedsSetup,
    /// Browser opened, waiting for the user to approve.
    Waiting,
    Connected,
    Error(String),
}

#[derive(Debug, Clone, Default)]
pub struct SpotifyState {
    pub status: SpStatus,
    /// Spotify's in-app volume (0..1) of the active device, when known.
    pub volume: Option<f32>,
    /// Name of the active Spotify device.
    pub device: String,
    pub shuffle: bool,
    /// 0 = off, 1 = repeat the playlist/album, 2 = repeat the track.
    pub repeat: u8,
    /// Id of the playing track (for the like button).
    pub track_id: String,
    /// Id of the playlist the current track is playing from (empty for albums, search, radio...).
    pub context_playlist: String,
    pub liked: Option<bool>,
    /// The user's playlists (fetched on demand) and the ones they pinned.
    pub playlists: Vec<Playlist>,
    pub pins: Vec<Playlist>,
    pub playlists_loaded: bool,
    /// The saved link predates the playlist/library permissions: Connect again to grant them.
    pub scope_missing: bool,
    /// What the drawer shows; its lists are fetched while they are open.
    pub view: SpView,
    pub queue: Vec<QueueItem>,
    pub queue_loaded: bool,
    pub recent: Vec<QueueItem>,
    pub recent_loaded: bool,
    /// The saved link predates the "recently played" permission.
    pub recent_denied: bool,
    pub devices: Vec<Device>,
    pub devices_loaded: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpView {
    #[default]
    Playlists,
    Queue,
    Recent,
    Devices,
}

/// Something Spotify can play on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// "Computer", "Smartphone", "Speaker"...
    pub kind: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueueItem {
    pub title: String,
    pub artist: String,
    pub uri: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    /// Cover image URL (smallest one Spotify offers that is still usable).
    pub image: String,
}

/// A decoded playlist cover (premultiplied BGRA).
pub struct CoverImg {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

static COVERS: Mutex<Option<std::collections::HashMap<String, Option<Arc<CoverImg>>>>> = Mutex::new(None);

/// The cover once downloaded; the first call starts the download in the background.
pub fn cover_for(p: &Playlist) -> Option<Arc<CoverImg>> {
    if p.image.is_empty() {
        return None;
    }
    {
        let mut g = COVERS.lock().ok()?;
        let map = g.get_or_insert_with(Default::default);
        if let Some(v) = map.get(&p.image) {
            return v.clone();
        }
        map.insert(p.image.clone(), None);
    }
    let url = p.image.clone();
    std::thread::spawn(move || {
        let Some(rest) = url.strip_prefix("https://") else { return };
        let Some((host, path)) = rest.split_once('/') else { return };
        let Some(bytes) = crate::modules::lyrics::winhttp_bytes(host, &format!("/{path}")) else { return };
        unsafe {
            use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wic: Result<windows::Win32::Graphics::Imaging::IWICImagingFactory, _> =
                CoCreateInstance(&windows::Win32::Graphics::Imaging::CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER);
            let Ok(wic) = wic else { return };
            if let Some((w, h, bgra)) = crate::modules::media::decode_image(&wic, &bytes, 96) {
                if let Ok(mut g) = COVERS.lock() {
                    g.get_or_insert_with(Default::default).insert(url, Some(Arc::new(CoverImg { w, h, bgra })));
                }
            }
        }
    });
    None
}

/// Pinned playlists first, then the rest, each with its pinned flag (what the drawer lists).
/// Name of the playlist the current track is playing from, when it is one of the user's.
pub fn playing_from(s: &SpotifyState) -> Option<String> {
    if s.context_playlist.is_empty() {
        return None;
    }
    s.pins.iter().chain(s.playlists.iter()).find(|p| p.id == s.context_playlist).map(|p| p.name.clone())
}

pub fn playlist_rows(s: &SpotifyState) -> Vec<(Playlist, bool)> {
    let mut v: Vec<(Playlist, bool)> = s.pins.iter().map(|p| (p.clone(), true)).collect();
    for p in &s.playlists {
        if !s.pins.iter().any(|x| x.id == p.id) {
            v.push((p.clone(), false));
        }
    }
    v
}

enum Cmd {
    Auth(String),
    Volume(f32),
    Disconnect,
    Shuffle(bool),
    Repeat(u8),
    Like(String, bool),
    Play(String),
    Playlists,
    Queue,
    Recent,
    Devices,
    /// Play one track (uri) / move playback to a device (id).
    PlayTrack(String),
    UseDevice(String),
    /// Add a track id to a playlist id.
    AddTo(String, String),
    /// Search and play the best match / add it to the queue / move playback to a device.
    SearchPlay(String),
    SearchQueue(String),
    Transfer(String),
}

#[derive(Clone)]
struct Token {
    access: String,
    refresh: String,
    expires_at: u64,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn id_path() -> std::path::PathBuf {
    app_data_dir().join("spotify.json")
}
fn token_path() -> std::path::PathBuf {
    app_data_dir().join("spotify_token.json")
}

fn jget<'a>(v: &'a JsonVal, k: &str) -> Option<&'a JsonVal> {
    match v {
        JsonVal::Obj(m) => m.get(k),
        _ => None,
    }
}

/// A Spotify Client ID is 32 hex characters; tolerate pasted quotes and spaces.
pub fn parse_client_id(s: &str) -> Option<String> {
    let id = s.trim().trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace());
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| id.to_ascii_lowercase())
}

fn load_client_id() -> Option<String> {
    let v = json_mini::parse(&fs::read_to_string(id_path()).ok()?).ok()?;
    parse_client_id(jget(&v, "client_id")?.as_str()?)
}

fn save_client_id(id: &str) {
    let _ = crate::util::write_atomic(id_path(), format!("{{\"client_id\":\"{id}\"}}"));
}

fn load_token() -> Option<Token> {
    let v = json_mini::parse(&crate::util::read_secret(token_path())?).ok()?;
    Some(Token {
        access: jget(&v, "access_token")?.as_str()?.to_string(),
        refresh: jget(&v, "refresh_token")?.as_str()?.to_string(),
        expires_at: jget(&v, "expires_at").and_then(JsonVal::as_f64).unwrap_or(0.0) as u64,
    })
}

fn save_token(t: &Token) {
    let body = format!(
        "{{\"access_token\":\"{}\",\"refresh_token\":\"{}\",\"expires_at\":{}}}",
        t.access, t.refresh, t.expires_at
    );
    crate::util::write_secret(token_path(), &body);
}

// ---- PKCE helpers -----------------------------------------------------------

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
        0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
        0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
        0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[i * 4..i * 4 + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

fn base64url(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        if c.len() > 1 {
            out.push(T[(n >> 6) as usize & 63] as char);
        }
        if c.len() > 2 {
            out.push(T[n as usize & 63] as char);
        }
    }
    out
}

/// Random URL-safe string from the OS-seeded std hasher.
fn random_token(bytes: usize) -> String {
    let rs = RandomState::new();
    let raw: Vec<u8> = (0..bytes.div_ceil(8))
        .flat_map(|i| {
            let mut h = rs.build_hasher();
            h.write_u64(i as u64 ^ now_secs());
            h.finish().to_le_bytes()
        })
        .take(bytes)
        .collect();
    base64url(&raw)
}

// ---- Token endpoint ---------------------------------------------------------

fn parse_token(resp: &str, old_refresh: &str) -> Result<Token, String> {
    let v = json_mini::parse(resp).map_err(|_| "bad token response".to_string())?;
    if let Some(e) = jget(&v, "error_description").or_else(|| jget(&v, "error")).and_then(JsonVal::as_str) {
        return Err(e.to_string());
    }
    let access = jget(&v, "access_token").and_then(JsonVal::as_str).ok_or("no access token")?.to_string();
    let refresh = jget(&v, "refresh_token").and_then(JsonVal::as_str).unwrap_or(old_refresh).to_string();
    let ttl = jget(&v, "expires_in").and_then(JsonVal::as_f64).unwrap_or(3600.0) as u64;
    Ok(Token { access, refresh, expires_at: now_secs() + ttl.saturating_sub(120) })
}

fn refresh_token(client_id: &str, t: &Token) -> Result<Token, String> {
    let body = format!(
        "grant_type=refresh_token&refresh_token={}&client_id={}",
        url_encode(&t.refresh),
        url_encode(client_id)
    );
    parse_token(&winhttp_post_form("accounts.spotify.com", "/api/token", &body)?, &t.refresh)
}

/// Opens the browser, waits for the redirect on the loopback port and exchanges the code.
fn authorize(client_id: &str, stop: &AtomicBool) -> Result<Token, String> {
    let verifier = random_token(48);
    let challenge = base64url(&sha256(verifier.as_bytes()));
    let state = random_token(12);
    let listener = TcpListener::bind("127.0.0.1:43821").map_err(|_| "Port 43821 is busy".to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let url = format!(
        "https://accounts.spotify.com/authorize?client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge_method=S256&code_challenge={}&state={}",
        url_encode(client_id),
        url_encode(REDIRECT_URI),
        url_encode(SCOPES),
        challenge,
        state
    );
    // rundll32 avoids cmd's `&` parsing.
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn();

    let deadline = Instant::now() + Duration::from_secs(240);
    let code = loop {
        if stop.load(Ordering::Relaxed) || Instant::now() > deadline {
            return Err("Timed out waiting for approval".into());
        }
        let Ok((mut s, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let query = req
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|p| p.strip_prefix("/callback?"))
            .map(str::to_string);
        let reply = |s: &mut std::net::TcpStream, ok: bool| {
            let body = if ok {
                "<html><body style=\"font-family:Segoe UI,sans-serif;background:#111;color:#fff;text-align:center;padding-top:20vh\"><h2>Inkpill is linked to Spotify</h2><p>You can close this tab.</p></body></html>"
            } else {
                "<html><body style=\"font-family:Segoe UI,sans-serif;background:#111;color:#fff;text-align:center;padding-top:20vh\"><h2>Spotify link was not approved</h2><p>Go back to Inkpill and try again.</p></body></html>"
            };
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        };
        let Some(q) = query else {
            let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        };
        let param = |k: &str| q.split('&').find_map(|kv| kv.strip_prefix(&format!("{k}=")).map(str::to_string));
        if param("state").as_deref() != Some(state.as_str()) {
            reply(&mut s, false);
            continue;
        }
        if let Some(c) = param("code") {
            reply(&mut s, true);
            break c;
        }
        reply(&mut s, false);
        return Err(param("error").unwrap_or_else(|| "access denied".into()));
    };
    let body = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}",
        url_encode(&code),
        url_encode(REDIRECT_URI),
        url_encode(client_id),
        verifier
    );
    parse_token(&winhttp_post_form("accounts.spotify.com", "/api/token", &body)?, "")
}

// ---- Player API -------------------------------------------------------------

enum Api {
    Ok(u32, String),
    Unauthorized,
    #[allow(dead_code)]
    Failed(String),
}

fn call(token: &str, verb: &str, path: &str) -> Api {
    match winhttp_api("api.spotify.com", path, verb, token) {
        Ok((401, _)) => Api::Unauthorized,
        Ok((s, b)) => Api::Ok(s, b),
        Err(e) => Api::Failed(e),
    }
}

fn pins_path() -> std::path::PathBuf {
    app_data_dir().join("spotify_pins.txt")
}

fn load_pins() -> Vec<Playlist> {
    fs::read_to_string(pins_path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let id = f.next()?;
            let name = f.next()?;
            let image = f.next().unwrap_or("");
            (!id.is_empty()).then(|| Playlist { id: id.into(), name: name.into(), image: image.into() })
        })
        .collect()
}

fn save_pins(p: &[Playlist]) {
    let text: String = p.iter().map(|x| format!("{}\t{}\t{}\n", x.id, x.name.replace(['\t', '\n', '\r'], " "), x.image)).collect();
    let _ = fs::write(pins_path(), text);
}

/// `/v1/me/playlists` -> playlists (null entries skipped).
/// (id, name) of the user's playlists, for the command bar's `play <name>`.
pub static PLAYLIST_NAMES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Best playlist match for typed text: exact name, then prefix, then substring (case-insensitive).
pub fn find_playlist(q: &str) -> Option<(String, String)> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let names = PLAYLIST_NAMES.lock().ok()?;
    let rank = |n: &str| {
        let n = n.to_lowercase();
        if n == q { Some(0) } else if n.starts_with(&q) { Some(1) } else if n.contains(&q) { Some(2) } else { None }
    };
    names.iter().filter_map(|(i, n)| rank(n).map(|r| (r, i, n))).min_by_key(|(r, _, _)| *r).map(|(_, i, n)| (i.clone(), n.clone()))
}

/// URI of the first track in a `/v1/search?type=track` response.
fn parse_search_uri(body: &str) -> Option<String> {
    let v = json_mini::parse(body).ok()?;
    let items = match jget(jget(&v, "tracks")?, "items")? {
        JsonVal::Arr(a) => a,
        _ => return None,
    };
    let uri = jget(items.first()?, "uri")?.as_str()?;
    uri.starts_with("spotify:track:").then(|| uri.to_string())
}

/// Id of the first device whose name contains `name` (case-insensitive) in `/v1/me/player/devices`.
fn find_device(body: &str, name: &str) -> Option<String> {
    let v = json_mini::parse(body).ok()?;
    let JsonVal::Arr(devs) = jget(&v, "devices")? else { return None };
    let q = name.trim().to_lowercase();
    devs.iter().find_map(|d| {
        let n = jget(d, "name")?.as_str()?.to_lowercase();
        if q.is_empty() || n.contains(&q) {
            Some(jget(d, "id")?.as_str()?.to_string())
        } else {
            None
        }
    })
}

fn parse_playlists(body: &str) -> Vec<Playlist> {
    let Ok(v) = json_mini::parse(body) else { return Vec::new() };
    let Some(JsonVal::Arr(items)) = jget(&v, "items") else { return Vec::new() };
    items
        .iter()
        .filter_map(|it| {
            let id = jget(it, "id")?.as_str()?.to_string();
            let name = jget(it, "name").and_then(JsonVal::as_str).unwrap_or("Playlist").to_string();
            // Last image is the smallest on Spotify's list; fall back to whatever exists.
            let image = match jget(it, "images") {
                Some(JsonVal::Arr(a)) => a.iter().rev().find_map(|i| jget(i, "url").and_then(JsonVal::as_str)).unwrap_or("").to_string(),
                _ => String::new(),
            };
            Some(Playlist { id, name, image })
        })
        .collect()
}

fn parse_track(it: &JsonVal) -> Option<QueueItem> {
    let title = jget(it, "name")?.as_str()?.to_string();
    let artist = match jget(it, "artists") {
        Some(JsonVal::Arr(a)) => a.first().and_then(|x| jget(x, "name")).and_then(JsonVal::as_str).unwrap_or("").to_string(),
        _ => String::new(),
    };
    // It goes into a JSON body later: only take what looks like a Spotify uri.
    let uri = jget(it, "uri").and_then(JsonVal::as_str).unwrap_or("");
    let uri = if uri.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':') { uri } else { "" };
    Some(QueueItem { title, artist, uri: uri.to_string() })
}

/// Up-next tracks from a `/v1/me/player/queue` body.
fn parse_queue(body: &str) -> Vec<QueueItem> {
    let Ok(v) = json_mini::parse(body) else { return Vec::new() };
    let Some(JsonVal::Arr(items)) = jget(&v, "queue") else { return Vec::new() };
    items.iter().filter_map(parse_track).collect()
}

/// Tracks from `/v1/me/player/recently-played`, newest first, each once.
fn parse_recent(body: &str) -> Vec<QueueItem> {
    let Ok(v) = json_mini::parse(body) else { return Vec::new() };
    let Some(JsonVal::Arr(items)) = jget(&v, "items") else { return Vec::new() };
    let mut out: Vec<QueueItem> = Vec::new();
    for t in items.iter().filter_map(|i| parse_track(jget(i, "track")?)) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// Devices from `/v1/me/player/devices` that accept commands.
fn parse_devices(body: &str) -> Vec<Device> {
    let Ok(v) = json_mini::parse(body) else { return Vec::new() };
    let Some(JsonVal::Arr(items)) = jget(&v, "devices") else { return Vec::new() };
    let text = |d: &JsonVal, k: &str| jget(d, k).and_then(JsonVal::as_str).unwrap_or("").to_string();
    items
        .iter()
        .map(|d| Device {
            id: text(d, "id"),
            name: text(d, "name"),
            kind: text(d, "type"),
            active: jget(d, "is_active").and_then(JsonVal::as_bool).unwrap_or(false),
        })
        .filter(|d| !d.id.is_empty() && d.id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .collect()
}

/// (shuffle, repeat 0/1/2, track id) from a `/v1/me/player` body.
fn parse_extras(body: &str) -> (bool, u8, String) {
    let Ok(v) = json_mini::parse(body) else { return (false, 0, String::new()) };
    let shuffle = jget(&v, "shuffle_state").and_then(JsonVal::as_bool).unwrap_or(false);
    let repeat = match jget(&v, "repeat_state").and_then(JsonVal::as_str) {
        Some("context") => 1,
        Some("track") => 2,
        _ => 0,
    };
    let id = jget(&v, "item").and_then(|i| jget(i, "id")).and_then(JsonVal::as_str).unwrap_or("").to_string();
    (shuffle, repeat, id)
}

/// Playlist id from the player's `context` (`spotify:playlist:ID`), empty otherwise.
fn parse_context_playlist(body: &str) -> String {
    let Ok(v) = json_mini::parse(body) else { return String::new() };
    let uri = jget(&v, "context").and_then(|c| jget(c, "uri")).and_then(JsonVal::as_str).unwrap_or("");
    uri.strip_prefix("spotify:playlist:").unwrap_or("").to_string()
}

/// (volume 0..1, device name) of the active device, `Ok(None)` when nothing is active.
fn parse_player(body: &str) -> Option<(f32, String)> {
    let v = json_mini::parse(body).ok()?;
    let d = jget(&v, "device")?;
    let vol = jget(d, "volume_percent")?.as_f64()? as f32 / 100.0;
    let name = jget(d, "name").and_then(JsonVal::as_str).unwrap_or("").to_string();
    Some((vol.clamp(0.0, 1.0), name))
}

pub struct SpotifyController {
    pub state: Arc<Mutex<SpotifyState>>,
    stop: Arc<AtomicBool>,
    poll: Arc<AtomicBool>,
    tx: Sender<Cmd>,
    rx: Mutex<Option<std::sync::mpsc::Receiver<Cmd>>>,
}

impl SpotifyController {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        let status = if load_token().is_some() { SpStatus::Connected } else { SpStatus::NeedsSetup };
        Self {
            state: Arc::new(Mutex::new(SpotifyState { status, pins: load_pins(), ..Default::default() })),
            stop: Arc::new(AtomicBool::new(false)),
            poll: Arc::new(AtomicBool::new(false)),
            tx,
            rx: Mutex::new(Some(rx)),
        }
    }

    pub fn snapshot(&self) -> SpotifyState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn is_connected(&self) -> bool {
        self.state.lock().map(|g| g.status == SpStatus::Connected).unwrap_or(false)
    }

    /// Asks the worker for a fresh reading (call while the volume slider is on screen).
    pub fn request_poll(&self) {
        self.poll.store(true, Ordering::Relaxed);
    }

    pub fn set_volume(&self, ratio: f32) {
        let _ = self.tx.send(Cmd::Volume(ratio.clamp(0.0, 1.0)));
        if let Ok(mut g) = self.state.lock() {
            g.volume = Some(ratio.clamp(0.0, 1.0));
        }
    }

    pub fn disconnect(&self) {
        let _ = self.tx.send(Cmd::Disconnect);
    }

    pub fn set_shuffle(&self, on: bool) {
        let _ = self.tx.send(Cmd::Shuffle(on));
        if let Ok(mut g) = self.state.lock() {
            g.shuffle = on;
        }
    }

    /// Cycles off -> playlist -> track -> off.
    pub fn cycle_repeat(&self) {
        let next = {
            let Ok(mut g) = self.state.lock() else { return };
            g.repeat = (g.repeat + 1) % 3;
            g.repeat
        };
        let _ = self.tx.send(Cmd::Repeat(next));
    }

    pub fn toggle_like(&self) {
        let (id, to) = {
            let Ok(mut g) = self.state.lock() else { return };
            if g.track_id.is_empty() {
                return;
            }
            let to = !g.liked.unwrap_or(false);
            g.liked = Some(to);
            (g.track_id.clone(), to)
        };
        let _ = self.tx.send(Cmd::Like(id, to));
    }

    /// Switches what the drawer lists.
    pub fn set_view(&self, view: SpView) {
        if let Ok(mut g) = self.state.lock() {
            g.view = view;
        }
        let _ = self.tx.send(match view {
            SpView::Playlists => return,
            SpView::Queue => Cmd::Queue,
            SpView::Recent => Cmd::Recent,
            SpView::Devices => Cmd::Devices,
        });
    }

    pub fn play_track(&self, uri: &str) {
        let _ = self.tx.send(Cmd::PlayTrack(uri.to_string()));
    }

    /// Moves playback to device `id`; the list shows it as active straight away.
    pub fn use_device(&self, id: &str) {
        if let Ok(mut g) = self.state.lock() {
            g.devices.iter_mut().for_each(|d| d.active = d.id == id);
        }
        let _ = self.tx.send(Cmd::UseDevice(id.to_string()));
    }

    /// Adds the playing track to playlist `id`. Returns false when nothing is playing.
    pub fn add_current_to(&self, id: &str) -> bool {
        let tid = self.state.lock().map(|g| g.track_id.clone()).unwrap_or_default();
        if tid.is_empty() {
            return false;
        }
        let _ = self.tx.send(Cmd::AddTo(id.to_string(), tid));
        true
    }

    pub fn refresh_playlists(&self) {
        let _ = self.tx.send(Cmd::Playlists);
    }

    /// Searches for `q` and plays the top track.
    pub fn search_play(&self, q: &str) {
        let _ = self.tx.send(Cmd::SearchPlay(q.to_string()));
    }

    /// Searches for `q` and adds the top track to the queue.
    pub fn search_queue(&self, q: &str) {
        let _ = self.tx.send(Cmd::SearchQueue(q.to_string()));
    }

    /// Moves playback to the device whose name contains `name`.
    pub fn transfer_to(&self, name: &str) {
        let _ = self.tx.send(Cmd::Transfer(name.to_string()));
    }

    pub fn play_playlist(&self, id: &str) {
        let _ = self.tx.send(Cmd::Play(id.to_string()));
    }

    /// Pins or unpins a playlist and remembers it on disk.
    pub fn toggle_pin(&self, p: &Playlist) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(i) = g.pins.iter().position(|x| x.id == p.id) {
                g.pins.remove(i);
            } else {
                g.pins.push(p.clone());
            }
            save_pins(&g.pins);
        }
    }

    /// The "Connect" button. `clipboard` is the current clipboard text: a pasted Client ID is
    /// picked up from it. Returns `true` when the browser approval started; `false` when the
    /// user still has to create the developer app (the dashboard was opened for them).
    pub fn connect(&self, clipboard: &str) -> bool {
        if let Some(id) = parse_client_id(clipboard) {
            save_client_id(&id);
        }
        let Some(id) = load_client_id() else {
            let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", DASHBOARD_URL]).spawn();
            if let Ok(mut g) = self.state.lock() {
                g.status = SpStatus::NeedsSetup;
            }
            return false;
        };
        if let Ok(mut g) = self.state.lock() {
            g.status = SpStatus::Waiting;
        }
        let _ = self.tx.send(Cmd::Auth(id));
        true
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn start(&self) {
        let Some(rx) = self.rx.lock().ok().and_then(|mut g| g.take()) else { return };
        let st = self.state.clone();
        let stop = self.stop.clone();
        let poll = self.poll.clone();
        std::thread::Builder::new()
            .name("inkpill-spotify".into())
            .spawn(move || worker(rx, st, stop, poll))
            .ok();
    }
}

fn set_status(st: &Mutex<SpotifyState>, s: SpStatus) {
    if let Ok(mut g) = st.lock() {
        g.status = s;
        if g.status != SpStatus::Connected {
            g.volume = None;
            g.liked = None;
            g.playlists.clear();
            g.playlists_loaded = false;
        }
    }
}

/// One-off player commands. A 401 expires the token so the loop refreshes it; 403 on the
/// playlist/library calls means the saved link lacks those permissions.
fn put_json(access: &str, path: &str, body: &str) -> Api {
    match winhttp_api_body("api.spotify.com", path, "PUT", access, body) {
        Ok((401, _)) => Api::Unauthorized,
        Ok((s, b)) => Api::Ok(s, b),
        Err(e) => Api::Failed(e),
    }
}

fn run_action(access: &str, c: Cmd, st: &Mutex<SpotifyState>, token: &mut Option<Token>) {
    let c_kind = u8::from(matches!(c, Cmd::SearchQueue(_)));
    let r = match c {
        Cmd::Shuffle(on) => call(access, "PUT", &format!("/v1/me/player/shuffle?state={on}")),
        Cmd::Repeat(n) => {
            let m = ["off", "context", "track"][(n as usize).min(2)];
            call(access, "PUT", &format!("/v1/me/player/repeat?state={m}"))
        }
        Cmd::Like(id, on) => {
            let verb = if on { "PUT" } else { "DELETE" };
            // Newer "library" endpoint first, the older tracks endpoint as fallback.
            match call(access, verb, &format!("/v1/me/library?uris=spotify:track:{id}")) {
                Api::Ok(s, _) if (200..300).contains(&s) => Api::Ok(s, String::new()),
                _ => {
                    let r = call(access, verb, &format!("/v1/me/tracks?ids={id}"));
                    if !matches!(r, Api::Ok(s, _) if (200..300).contains(&s)) {
                        // Failed: drop the optimistic state so the real one is re-read.
                        if let Ok(mut g) = st.lock() {
                            g.liked = None;
                        }
                    }
                    r
                }
            }
        }
        Cmd::Play(id) => {
            put_json(access, "/v1/me/player/play", &format!("{{\"context_uri\":\"spotify:playlist:{id}\"}}"))
        }
        Cmd::SearchPlay(q) | Cmd::SearchQueue(q) => {
            let queue = matches!(c_kind, 1);
            let r = call(access, "GET", &format!("/v1/search?type=track&limit=1&q={}", url_encode(&q)));
            match &r {
                Api::Ok(200, b) => match parse_search_uri(b) {
                    Some(uri) if queue => call(access, "POST", &format!("/v1/me/player/queue?uri={}", url_encode(&uri))),
                    Some(uri) => put_json(access, "/v1/me/player/play", &format!("{{\"uris\":[\"{uri}\"]}}")),
                    None => r,
                },
                _ => r,
            }
        }
        Cmd::Transfer(name) => {
            let r = call(access, "GET", "/v1/me/player/devices");
            match &r {
                Api::Ok(200, b) => match find_device(b, &name) {
                    Some(id) => put_json(access, "/v1/me/player", &format!("{{\"device_ids\":[\"{id}\"],\"play\":true}}")),
                    None => r,
                },
                _ => r,
            }
        }
        Cmd::PlayTrack(uri) => put_json(access, "/v1/me/player/play", &format!("{{\"uris\":[\"{uri}\"]}}")),
        Cmd::UseDevice(id) => put_json(access, "/v1/me/player", &format!("{{\"device_ids\":[\"{id}\"],\"play\":true}}")),
        Cmd::Devices => {
            let r = call(access, "GET", "/v1/me/player/devices");
            if let (Api::Ok(200, b), Ok(mut g)) = (&r, st.lock()) {
                g.devices = parse_devices(b);
                g.devices_loaded = true;
            }
            r
        }
        Cmd::Recent => {
            let r = call(access, "GET", "/v1/me/player/recently-played?limit=30");
            if let (Api::Ok(s, b), Ok(mut g)) = (&r, st.lock()) {
                g.recent_denied = *s == 403;
                g.recent_loaded = true;
                if *s == 200 {
                    g.recent = parse_recent(b);
                }
            }
            // An older link only lacks this one permission; the playlists still work.
            if matches!(r, Api::Ok(403, _)) {
                return;
            }
            r
        }
        Cmd::Queue => {
            let r = call(access, "GET", "/v1/me/player/queue");
            if let Api::Ok(200, b) = &r {
                if let Ok(mut g) = st.lock() {
                    g.queue = parse_queue(b);
                    g.queue_loaded = true;
                }
            }
            r
        }
        Cmd::AddTo(pid, tid) => {
            let uri = format!("spotify:track:{tid}");
            // Newer "items" endpoint first, the older "tracks" one as fallback.
            match call(access, "POST", &format!("/v1/playlists/{pid}/items?uris={}", url_encode(&uri))) {
                Api::Ok(s, b) if (200..300).contains(&s) => Api::Ok(s, b),
                _ => call(access, "POST", &format!("/v1/playlists/{pid}/tracks?uris={}", url_encode(&uri))),
            }
        }
        Cmd::Playlists => {
            let r = call(access, "GET", "/v1/me/playlists?limit=50");
            if let Api::Ok(200, b) = &r {
                if let Ok(mut g) = st.lock() {
                    g.playlists = parse_playlists(b);
                    if let Ok(mut n) = PLAYLIST_NAMES.lock() {
                        *n = g.playlists.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
                    }
                    g.playlists_loaded = true;
                    g.scope_missing = false;
                }
            }
            r
        }
        _ => return,
    };
    match r {
        Api::Unauthorized => {
            if let Some(tk) = token.as_mut() {
                tk.expires_at = 0;
            }
        }
        Api::Ok(403, _) => {
            if let Ok(mut g) = st.lock() {
                g.scope_missing = true;
                g.playlists_loaded = true;
            }
        }
        _ => {}
    }
}

fn worker(rx: std::sync::mpsc::Receiver<Cmd>, st: Arc<Mutex<SpotifyState>>, stop: Arc<AtomicBool>, poll: Arc<AtomicBool>) {
    let mut token = load_token();
    let mut pending: Option<f32> = None;
    let mut actions: Vec<Cmd> = Vec::new();
    let mut last_liked_for = String::new();
    let mut last_send = Instant::now() - Duration::from_secs(5);
    let mut next_poll = Instant::now();
    let mut hold_until = Instant::now();
    let mut backoff_until = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(Cmd::Volume(v)) => pending = Some(v),
            Ok(c @ (Cmd::Shuffle(_) | Cmd::Repeat(_) | Cmd::Like(..) | Cmd::Play(_) | Cmd::Playlists | Cmd::Queue | Cmd::Recent | Cmd::Devices | Cmd::PlayTrack(_) | Cmd::UseDevice(_) | Cmd::AddTo(..) | Cmd::SearchPlay(_) | Cmd::SearchQueue(_) | Cmd::Transfer(_))) => actions.push(c),
            Ok(Cmd::Disconnect) => {
                let _ = fs::remove_file(token_path());
                let _ = fs::remove_file(id_path());
                token = None;
                pending = None;
                set_status(&st, SpStatus::NeedsSetup);
            }
            Ok(Cmd::Auth(id)) => match authorize(&id, &stop) {
                Ok(t) => {
                    save_token(&t);
                    token = Some(t);
                    set_status(&st, SpStatus::Connected);
                    next_poll = Instant::now();
                    poll.store(true, Ordering::Relaxed);
                }
                Err(e) => set_status(&st, SpStatus::Error(e)),
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Take the newest slider value from anything still queued.
        while let Ok(c) = rx.try_recv() {
            match c {
                Cmd::Volume(v) => pending = Some(v),
                Cmd::Shuffle(_) | Cmd::Repeat(_) | Cmd::Like(..) | Cmd::Play(_) | Cmd::Playlists | Cmd::Queue | Cmd::Recent | Cmd::Devices | Cmd::PlayTrack(_) | Cmd::UseDevice(_) | Cmd::AddTo(..) | Cmd::SearchPlay(_) | Cmd::SearchQueue(_) | Cmd::Transfer(_) => actions.push(c),
                _ => {}
            }
        }
        let Some(t) = token.clone() else { continue };
        if Instant::now() < backoff_until {
            continue;
        }
        let client_id = load_client_id().unwrap_or_default();
        // Keep the access token fresh.
        let mut t = t;
        if now_secs() >= t.expires_at {
            match refresh_token(&client_id, &t) {
                Ok(n) => {
                    save_token(&n);
                    token = Some(n.clone());
                    t = n;
                }
                Err(e) => {
                    let _ = fs::remove_file(token_path());
                    token = None;
                    set_status(&st, SpStatus::Error(format!("Link expired ({e}). Connect again.")));
                    continue;
                }
            }
        }

        if !actions.is_empty() {
            for c in std::mem::take(&mut actions) {
                run_action(&t.access, c, &st, &mut token);
            }
            hold_until = Instant::now() + Duration::from_millis(900);
            next_poll = hold_until;
            poll.store(true, Ordering::Relaxed);
            continue;
        }

        if let Some(v) = pending {
            if last_send.elapsed() >= Duration::from_millis(140) {
                pending = None;
                last_send = Instant::now();
                let path = format!("/v1/me/player/volume?volume_percent={}", (v * 100.0).round() as i32);
                match call(&t.access, "PUT", &path) {
                    Api::Ok(s, _) if s < 300 => {
                        hold_until = Instant::now() + Duration::from_millis(1500);
                    }
                    Api::Ok(403, _) => set_status(&st, SpStatus::Error("Spotify Premium is needed to change volume".into())),
                    Api::Ok(429, _) => backoff_until = Instant::now() + Duration::from_secs(4),
                    Api::Unauthorized => {
                        if let Some(tk) = token.as_mut() {
                            tk.expires_at = 0;
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }

        if poll.load(Ordering::Relaxed) && Instant::now() >= next_poll && Instant::now() >= hold_until {
            poll.store(false, Ordering::Relaxed);
            next_poll = Instant::now() + POLL_EVERY;
            match call(&t.access, "GET", "/v1/me/player") {
                Api::Ok(200, body) => {
                    if let Ok(mut g) = st.lock() {
                        if g.status == SpStatus::Connected || matches!(g.status, SpStatus::Error(_)) {
                            g.status = SpStatus::Connected;
                        }
                        match parse_player(&body) {
                            Some((v, name)) => {
                                g.volume = Some(v);
                                g.device = name;
                            }
                            None => g.volume = None,
                        }
                        let (sh, rp, id) = parse_extras(&body);
                        g.context_playlist = parse_context_playlist(&body);
                        g.shuffle = sh;
                        g.repeat = rp;
                        if id != g.track_id {
                            g.track_id = id;
                            g.liked = None;
                            match g.view {
                                SpView::Queue => actions.push(Cmd::Queue),
                                SpView::Recent => actions.push(Cmd::Recent),
                                _ => {}
                            }
                        }
                    }
                    // Is the current track in the user's library? Asked once per track.
                    let want = st.lock().ok().filter(|g| g.liked.is_none() && !g.track_id.is_empty()).map(|g| g.track_id.clone());
                    if let Some(id) = want.filter(|id| *id != last_liked_for) {
                        last_liked_for = id.clone();
                        let mut r = call(&t.access, "GET", &format!("/v1/me/library/contains?uris=spotify:track:{id}"));
                        if !matches!(r, Api::Ok(200, _)) {
                            r = call(&t.access, "GET", &format!("/v1/me/tracks/contains?ids={id}"));
                        }
                        if !matches!(r, Api::Ok(200, _)) {
                            last_liked_for.clear(); // retry on the next poll
                        }
                        if let Api::Ok(200, b) = r {
                            let liked = matches!(json_mini::parse(&b), Ok(JsonVal::Arr(a)) if a.first().and_then(JsonVal::as_bool) == Some(true));
                            if let Ok(mut g) = st.lock() {
                                if g.track_id == id {
                                    g.liked = Some(liked);
                                }
                            }
                        }
                    }
                }
                Api::Ok(204, _) => {
                    if let Ok(mut g) = st.lock() {
                        g.volume = None;
                    }
                }
                Api::Ok(429, _) => backoff_until = Instant::now() + Duration::from_secs(6),
                Api::Unauthorized => {
                    if let Some(tk) = token.as_mut() {
                        tk.expires_at = 0;
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn queue_parses() {
        let b = r#"{"currently_playing":{"name":"x"},"queue":[{"name":"A","artists":[{"name":"Z"}]},{"name":"B","artists":[]}]}"#;
        let q = parse_queue(b);
        assert_eq!(q.len(), 2);
        assert_eq!((q[0].title.as_str(), q[0].artist.as_str()), ("A", "Z"));
        assert_eq!(q[1].artist, "");
        assert!(parse_queue("nope").is_empty());
    }

    #[test]
    fn recent_and_devices_parse() {
        let t = |n: &str, u: &str| format!(r#"{{"track":{{"name":"{n}","uri":"{u}","artists":[{{"name":"Z"}}]}}}}"#);
        let b = format!(r#"{{"items":[{},{},{}]}}"#, t("A", "spotify:track:1"), t("B", "x\\\"y"), t("A", "spotify:track:1"));
        let r = parse_recent(&b);
        assert_eq!(r.iter().map(|q| (q.title.as_str(), q.uri.as_str())).collect::<Vec<_>>(), [("A", "spotify:track:1"), ("B", "")]);
        let d = parse_devices(r#"{"devices":[{"id":"ab1","name":"TV","type":"TV","is_active":true},{"id":null,"name":"x"}]}"#);
        assert_eq!(d, [Device { id: "ab1".into(), name: "TV".into(), kind: "TV".into(), active: true }]);
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }

    #[test]
    fn pkce_rfc7636_example() {
        let c = base64url(&sha256(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
        assert_eq!(c, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn client_id_parsing() {
        assert!(parse_client_id("  \"0123456789ABCDEF0123456789abcdef\" ").is_some());
        assert!(parse_client_id("http://127.0.0.1:43821/callback").is_none());
        assert!(parse_client_id("0123456789abcdef").is_none());
    }

    #[test]
    fn player_parse() {
        let b = r#"{"device":{"name":"PC","volume_percent":35,"supports_volume":true},"is_playing":true}"#;
        let (v, n) = parse_player(b).unwrap();
        assert!((v - 0.35).abs() < 1e-6 && n == "PC");
        assert!(parse_player("{}").is_none());
    }

    #[test]
    fn extras_and_playlists_parse() {
        let b = r#"{"shuffle_state":true,"repeat_state":"track","item":{"id":"abc123"},"device":{}}"#;
        assert_eq!(parse_extras(b), (true, 2, "abc123".to_string()));
        assert_eq!(parse_extras("{}"), (false, 0, String::new()));
        assert_eq!(parse_context_playlist(r#"{"context":{"type":"playlist","uri":"spotify:playlist:37i9"}}"#), "37i9");
        assert_eq!(parse_context_playlist(r#"{"context":{"uri":"spotify:album:x"}}"#), "");
        let p = r#"{"items":[{"id":"p1","name":"Mix"},null,{"id":"p2","name":"Gym"}]}"#;
        let v = parse_playlists(p);
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].name, "Gym");
    }

    #[test]
    fn pinned_rows_first() {
        let pl = |i: &str| Playlist { id: i.into(), name: i.into(), image: String::new() };
        let s = SpotifyState { playlists: vec![pl("a"), pl("b")], pins: vec![pl("b")], ..Default::default() };
        let rows = playlist_rows(&s);
        assert_eq!(rows.iter().map(|r| (r.0.id.as_str(), r.1)).collect::<Vec<_>>(), vec![("b", true), ("a", false)]);
    }

    #[test]
    fn random_tokens_differ() {
        assert_ne!(random_token(32), random_token(32));
        assert!(random_token(48).len() >= 43);
    }
}

#[cfg(test)]
mod find_tests {
    use super::*;
    #[test]
    fn finds_playlist_by_rank() {
        *PLAYLIST_NAMES.lock().unwrap() = vec![("a".into(), "Late Night Drive".into()), ("b".into(), "Drive".into()), ("c".into(), "Gym".into())];
        assert_eq!(find_playlist("drive").unwrap().0, "b");
        assert_eq!(find_playlist("late").unwrap().0, "a");
        assert!(find_playlist("zzz").is_none());
    }

    #[test]
    fn search_and_device_parsers() {
        let b = r#"{"tracks":{"items":[{"uri":"spotify:track:abc","name":"x"}]}}"#;
        assert_eq!(parse_search_uri(b).as_deref(), Some("spotify:track:abc"));
        assert_eq!(parse_search_uri(r#"{"tracks":{"items":[]}}"#), None);
        assert_eq!(parse_search_uri("garbage"), None);
        let d = r#"{"devices":[{"id":"1","name":"Living Room"},{"id":"2","name":"My Phone"}]}"#;
        assert_eq!(find_device(d, "phone").as_deref(), Some("2"));
        assert_eq!(find_device(d, "tv"), None);
    }
}
