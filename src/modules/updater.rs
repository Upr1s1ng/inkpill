//! In-app updater: checks the latest GitHub release, downloads `inkpill.exe`, verifies it against
//! the release's `SHA256SUMS.txt`, swaps it in place and relaunches.
//!
//! A running exe can be renamed on Windows but not overwritten, so the current exe becomes
//! `inkpill.old.exe` (deleted on the next start) and the new file is copied to the original path.
//! Network and hashing go through the built-in `curl.exe` / `certutil.exe` (hidden windows).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

use crate::config::app_data_dir;
use crate::json_mini::{self, JsonVal};
use crate::modules::lyrics::winhttp_get;

const REPO: &str = "Upr1s1ng/inkpill";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const NO_WINDOW: u32 = 0x0800_0000;
const AUTO_EVERY: Duration = Duration::from_secs(12 * 3600);

#[derive(Debug, Clone, PartialEq, Default)]
pub enum UpStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// A newer version (without the leading `v`) is published.
    Available(String),
    Downloading,
    Error(String),
}

#[derive(Debug, Clone, Default)]
pub struct UpdateState {
    pub status: UpStatus,
}

#[derive(Default)]
struct Inner {
    status: UpStatus,
    exe_url: String,
    sums_url: String,
    busy: bool,
}

pub struct Updater {
    inner: Arc<Mutex<Inner>>,
    auto: Arc<AtomicBool>,
    hwnd: isize,
    msg: u32,
}

impl Updater {
    pub fn new(hwnd: HWND, msg: u32, auto: bool) -> Self {
        remove_leftovers();
        Updater { inner: Arc::new(Mutex::new(Inner::default())), auto: Arc::new(AtomicBool::new(auto)), hwnd: hwnd.0 as isize, msg }
    }

    pub fn snapshot(&self) -> UpdateState {
        UpdateState { status: self.inner.lock().map(|i| i.status.clone()).unwrap_or_default() }
    }

    pub fn set_beta(&self, on: bool) {
        BETA.store(on, Ordering::Relaxed);
    }

    pub fn set_auto(&self, on: bool) {
        self.auto.store(on, Ordering::Relaxed);
    }

    /// Background loop: first look shortly after startup, then twice a day.
    pub fn start_auto(&self) {
        let (inner, auto, hwnd, msg) = (self.inner.clone(), self.auto.clone(), self.hwnd, self.msg);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(25));
            loop {
                if auto.load(Ordering::Relaxed) {
                    run_check(&inner, hwnd, msg);
                }
                std::thread::sleep(AUTO_EVERY);
            }
        });
    }

    pub fn check(&self) {
        let (inner, hwnd, msg) = (self.inner.clone(), self.hwnd, self.msg);
        std::thread::spawn(move || run_check(&inner, hwnd, msg));
    }

    /// Downloads, verifies and swaps in the new exe, then restarts the app.
    pub fn install(&self) {
        let (inner, hwnd, msg) = (self.inner.clone(), self.hwnd, self.msg);
        std::thread::spawn(move || {
            let (exe_url, sums_url) = {
                let Ok(mut i) = inner.lock() else { return };
                if i.busy || !matches!(i.status, UpStatus::Available(_)) {
                    return;
                }
                i.busy = true;
                i.status = UpStatus::Downloading;
                (i.exe_url.clone(), i.sums_url.clone())
            };
            notify(hwnd, msg);
            let result = download_and_swap(&exe_url, &sums_url);
            let Ok(mut i) = inner.lock() else { return };
            i.busy = false;
            match result {
                Ok(()) => {
                    drop(i);
                    unsafe {
                        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
                Err(e) => {
                    crate::log::warn(&format!("update install failed: {e}"));
                    i.status = UpStatus::Error(e);
                    drop(i);
                    notify(hwnd, msg);
                }
            }
        });
    }
}

fn notify(hwnd: isize, msg: u32) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
    }
}

fn run_check(inner: &Arc<Mutex<Inner>>, hwnd: isize, msg: u32) {
    {
        let Ok(mut i) = inner.lock() else { return };
        if i.busy {
            return;
        }
        i.busy = true;
        i.status = UpStatus::Checking;
    }
    notify(hwnd, msg);
    let res = fetch_latest();
    if let Ok(mut i) = inner.lock() {
        i.busy = false;
        match res {
            Ok(Some((ver, exe, sums))) => {
                i.status = UpStatus::Available(ver);
                i.exe_url = exe;
                i.sums_url = sums;
            }
            Ok(None) => i.status = UpStatus::UpToDate,
            Err(e) => {
                crate::log::warn(&format!("update check failed: {e}"));
                i.status = UpStatus::Error(e)
            }
        }
    }
    notify(hwnd, msg);
}

/// Offer pre-releases too.
static BETA: AtomicBool = AtomicBool::new(false);

/// `Some((version, exe_url, sums_url))` when a newer release exists.
fn fetch_latest() -> Result<Option<(String, String, String)>, String> {
    // The newest release of any kind, or `latest`, which skips pre-releases.
    let what = if BETA.load(Ordering::Relaxed) { "?per_page=1" } else { "/latest" };
    let body = winhttp_get("api.github.com", &format!("/repos/{REPO}/releases{what}")).map_err(|_| "Couldn't reach GitHub".to_string())?;
    let json = json_mini::parse(&body).map_err(|_| "Unexpected reply".to_string())?;
    let first = match &json {
        JsonVal::Arr(a) => a.first().ok_or("No release published yet")?,
        one => one,
    };
    let obj = first.as_obj().ok_or("Unexpected reply")?;
    let tag = obj.get("tag_name").and_then(JsonVal::as_str).ok_or("No release published yet")?;
    if !is_newer(tag, CURRENT) {
        return Ok(None);
    }
    let mut exe = String::new();
    let mut sums = String::new();
    if let Some(JsonVal::Arr(assets)) = obj.get("assets") {
        for a in assets {
            let Some(m) = a.as_obj() else { continue };
            let name = m.get("name").and_then(JsonVal::as_str).unwrap_or("");
            let url = m.get("browser_download_url").and_then(JsonVal::as_str).unwrap_or("");
            if !trusted_asset_url(url) {
                continue;
            }
            match name {
                "inkpill.exe" => exe = url.to_string(),
                "SHA256SUMS.txt" => sums = url.to_string(),
                _ => {}
            }
        }
    }
    if exe.is_empty() || sums.is_empty() {
        return Err("Release has no inkpill.exe".into());
    }
    Ok(Some((tag.trim_start_matches(['v', 'V']).to_string(), exe, sums)))
}

/// Only GitHub-hosted https asset URLs are ever downloaded (the API reply is untrusted input).
pub fn trusted_asset_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.contains('@') && !host.contains(':') && (host == "github.com" || host == "objects.githubusercontent.com" || host.ends_with(".githubusercontent.com"))
}

fn parse_ver(s: &str) -> Vec<u64> {
    s.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// Semver-ish comparison on the numeric core (`v0.2.0` > `0.1.9`).
pub fn is_newer(tag: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse_ver(tag), parse_ver(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

fn curl(url: &str, out: &Path) -> Result<(), String> {
    let status = Command::new("curl.exe")
        .args(["-fsSL", "--proto", "=https", "--max-time", "180", "--max-filesize", "100000000", "-A", "InkpillUpdater", "-o"])
        .arg(out)
        .arg(url)
        .creation_flags(NO_WINDOW)
        .status()
        .map_err(|_| "curl.exe not found".to_string())?;
    if status.success() { Ok(()) } else { Err("Download failed".into()) }
}

fn sha256_of(path: &Path) -> Result<String, String> {
    let out = Command::new("certutil.exe").args(["-hashfile"]).arg(path).arg("SHA256").creation_flags(NO_WINDOW).output().map_err(|_| "certutil failed".to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().nth(1).map(|l| l.replace(' ', "").to_lowercase()).filter(|h| h.len() == 64).ok_or_else(|| "Couldn't hash download".into())
}

/// Expected hash for the release exe from a `sha256sum`-style file (`<hash>  <name>`).
fn expected_hash(sums: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let (h, n) = (it.next()?, it.next()?);
        (n.trim_start_matches('*') == "inkpill.exe").then(|| h.trim_start_matches('\u{feff}').to_lowercase())
    })
}

fn update_dir() -> PathBuf {
    let d = app_data_dir().join("update");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn old_exe_path(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}

fn remove_leftovers() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_exe_path(&exe));
    }
    let _ = std::fs::remove_dir_all(app_data_dir().join("update"));
}

/// Installed by something that keeps track of the file and has to replace it itself.
fn managed_by(exe: &str) -> Option<&'static str> {
    let exe = exe.to_lowercase();
    [
        (r"\windowsapps\", "Store installs update via the Store"),
        (r"\scoop\", "Installed with Scoop: scoop update inkpill"),
        (r"\winget\", "Installed with winget: winget upgrade inkpill"),
    ]
    .into_iter()
    .find(|(part, _)| exe.contains(part))
    .map(|(_, how)| how)
}

fn download_and_swap(exe_url: &str, sums_url: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|_| "Can't locate Inkpill".to_string())?;
    if let Some(how) = managed_by(&exe.to_string_lossy()) {
        return Err(how.into());
    }
    let dir = update_dir();
    let (new, sums) = (dir.join("inkpill-new.exe"), dir.join("SHA256SUMS.txt"));
    curl(sums_url, &sums)?;
    curl(exe_url, &new)?;
    let want = expected_hash(&std::fs::read_to_string(&sums).map_err(|_| "No checksum file".to_string())?).ok_or("Checksum missing")?;
    if sha256_of(&new)? != want {
        let _ = std::fs::remove_file(&new);
        return Err("Checksum mismatch, update discarded".into());
    }
    if std::fs::read(&new).map(|b| b.len() < 4096 || &b[..2] != b"MZ").unwrap_or(true) {
        let _ = std::fs::remove_file(&new);
        return Err("Download is not a valid program".into());
    }
    // Swap: running exe -> inkpill.old.exe, new file into the original path.
    let old = old_exe_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("Can't replace exe: {e}"))?;
    if let Err(e) = std::fs::copy(&new, &exe) {
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("Can't write new exe: {e}"));
    }
    let _ = std::fs::remove_file(&new);
    // Relaunch once this process has exited and released the single-instance mutex.
    Command::new("cmd")
        .arg("/C")
        .raw_arg(format!("ping -n 3 127.0.0.1 >nul & start \"\" \"{}\"", exe.display()))
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|_| "Updated, but couldn't restart. Launch Inkpill again.".to_string())?;
    Ok(())
}

/// The newest section of the changelog, one line per entry.
pub fn latest_notes() -> Vec<&'static str> {
    notes_of(include_str!("../../CHANGELOG.md"))
}

fn notes_of(md: &str) -> Vec<&str> {
    md.split("\n## ").nth(1).unwrap_or("").lines().skip(1).filter_map(|l| l.trim().strip_prefix("- ")).take(8).collect()
}

pub const WELCOME: &str = "Welcome to Inkpill";

/// What to tell the user at start-up: `prev` is the version recorded on the last run.
pub fn whats_new(prev: Option<&str>, current: &str) -> Option<(String, String)> {
    match prev.map(str::trim).filter(|p| !p.is_empty()) {
        None => Some((WELCOME.into(), "Hover the island to explore".into())),
        Some(p) if is_newer(current, p) => Some((format!("Updated to v{current}"), format!("from v{}", p.trim_start_matches(['v', 'V'])))),
        _ => None,
    }
}

/// Reads and refreshes the stored version, returning the peek to show (if any).
pub fn whats_new_once() -> Option<(String, String)> {
    let path = crate::config::app_data_dir().join("last_version.txt");
    let cur = env!("CARGO_PKG_VERSION");
    let prev = std::fs::read_to_string(&path).ok();
    let out = whats_new(prev.as_deref(), cur);
    if prev.as_deref().map(str::trim) != Some(cur) {
        let _ = crate::util::write_atomic(&path, cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changelog_starts_with_this_version() {
        assert!(!latest_notes().is_empty());
        let head = include_str!("../../CHANGELOG.md").split("\n## ").nth(1).unwrap();
        assert!(head.starts_with(CURRENT), "add a CHANGELOG section for {CURRENT}");
        assert_eq!(notes_of("# C\n\n## 2\n\n- a\n- b\n\n## 1\n\n- c\n"), ["a", "b"]);
    }

    #[test]
    fn package_managers_update_their_own_files() {
        assert!(managed_by(r"C:\Users\a\scoop\apps\inkpill\current\inkpill.exe").unwrap().contains("scoop update"));
        assert!(managed_by(r"C:\Users\a\AppData\Local\Microsoft\WinGet\Links\inkpill.exe").unwrap().contains("winget upgrade"));
        assert!(managed_by(r"C:\Program Files\WindowsApps\Inkpill\inkpill.exe").is_some());
        assert_eq!(managed_by(r"D:\Tools\Inkpill\inkpill.exe"), None);
    }

    #[test]
    fn whats_new_cases() {
        assert_eq!(whats_new(None, "0.1.36").unwrap().0, "Welcome to Inkpill");
        assert_eq!(whats_new(Some("0.1.35\n"), "0.1.36").unwrap().0, "Updated to v0.1.36");
        assert!(whats_new(Some("0.1.36"), "0.1.36").is_none());
        assert!(whats_new(Some("0.2.0"), "0.1.36").is_none());
    }

    #[test]
    fn version_compare() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("v0.1.0-beta", "0.1.0"));
    }

    #[test]
    fn asset_urls_are_pinned_to_github() {
        assert!(trusted_asset_url("https://github.com/Upr1s1ng/inkpill/releases/download/v1/inkpill.exe"));
        assert!(trusted_asset_url("https://objects.githubusercontent.com/x"));
        assert!(!trusted_asset_url("http://github.com/x"));
        assert!(!trusted_asset_url("https://github.com@evil.com/x"));
        assert!(!trusted_asset_url("https://evil.com/github.com"));
        assert!(!trusted_asset_url("https://githubusercontent.com.evil.com/x"));
    }

    #[test]
    fn sums_parse() {
        let s = "\u{feff}ABC123  inkpill.exe\r\ndef  Inkpill_x64.msix\r\n";
        assert_eq!(expected_hash(s).as_deref(), Some("abc123"));
        assert_eq!(expected_hash("def  other.zip"), None);
    }
}
