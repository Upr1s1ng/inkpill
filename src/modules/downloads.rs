//! Watches the user's Downloads folder and reports finished downloads.
//!
//! Browsers write to a temporary name (`.crdownload`, `.part`, ...) and rename
//! it when the download completes, so a file that appears under (or is renamed
//! to) a final name with some content is treated as a finished download. The
//! watcher thread blocks in `ReadDirectoryChangesW`, so it costs nothing while
//! nothing is downloading.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_RENAMED_NEW_NAME,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub struct DownloadWatcher {
    rx: Receiver<PathBuf>,
    /// The partial file that appeared last, while it still exists.
    partial: Arc<Mutex<Option<Partial>>>,
}

struct Partial {
    path: PathBuf,
    size: u64,
    rate: f64,
    at: Instant,
    grew: Instant,
}

/// A paused or abandoned download leaves the island after this long without growing.
const STALLED: Duration = Duration::from_secs(20);

/// "movie.mkv.crdownload" -> "movie.mkv"; browsers that hide the name give "Download".
pub fn partial_label(name: &str) -> String {
    let base = name.rsplit_once('.').map_or(name, |(b, _)| b);
    if base.is_empty() || base.to_ascii_lowercase().starts_with("unconfirmed ") {
        "Download".into()
    } else {
        base.into()
    }
}

impl DownloadWatcher {
    pub fn spawn(hwnd: HWND, msg: u32) -> Self {
        let (tx, rx) = mpsc::channel();
        let raw = hwnd.0 as isize;
        let partial = Arc::new(Mutex::new(None));
        let shared = partial.clone();
        std::thread::Builder::new()
            .name("inkpill-downloads".into())
            .spawn(move || {
                if let Some(dir) = downloads_dir() {
                    watch(&dir, &tx, raw, msg, &shared);
                }
            })
            .ok();
        Self { rx, partial }
    }

    /// (name, bytes so far, bytes per second) of a download still arriving. Costs one file query.
    pub fn progress(&self) -> Option<(String, u64, f64)> {
        let mut slot = self.partial.lock().unwrap_or_else(|e| e.into_inner());
        let p = slot.as_mut()?;
        let Ok(meta) = std::fs::metadata(&p.path) else {
            *slot = None;
            return None;
        };
        let dt = p.at.elapsed().as_secs_f64();
        if dt >= 0.5 {
            let now = meta.len().saturating_sub(p.size) as f64 / dt;
            p.rate = if p.rate > 0.0 { p.rate * 0.6 + now * 0.4 } else { now };
            if meta.len() != p.size {
                p.grew = Instant::now();
            }
            (p.size, p.at) = (meta.len(), Instant::now());
        }
        if p.grew.elapsed() > STALLED {
            return None;
        }
        let name = p.path.file_name()?.to_string_lossy();
        Some((partial_label(&name), p.size, p.rate))
    }

    /// Finished downloads since the last call (oldest first).
    pub fn drain(&self) -> Vec<PathBuf> {
        self.rx.try_iter().collect()
    }
}

fn downloads_dir() -> Option<PathBuf> {
    unsafe {
        let p: PWSTR = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// True for names browsers and download managers use while a file is still arriving.
pub fn is_partial_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with('~') || lower.starts_with('.') || lower.starts_with("unconfirmed ") {
        return true;
    }
    const TEMP: [&str; 9] = [".crdownload", ".part", ".partial", ".tmp", ".download", ".opdownload", ".!ut", ".temp", ".aria2"];
    TEMP.iter().any(|ext| lower.ends_with(ext))
}

fn watch(dir: &Path, tx: &Sender<PathBuf>, hwnd: isize, msg: u32, partial: &Mutex<Option<Partial>>) {
    let handle = unsafe {
        CreateFileW(
            &HSTRING::from(dir.as_os_str()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    let Ok(handle) = handle else {
        return;
    };
    // u32-aligned buffer, as ReadDirectoryChangesW requires DWORD alignment.
    let mut buf = vec![0u32; 16 * 1024];
    let mut recent: HashMap<String, Instant> = HashMap::new();
    loop {
        let mut returned = 0u32;
        let ok = unsafe {
            ReadDirectoryChangesW(
                handle,
                buf.as_mut_ptr() as *mut _,
                (buf.len() * 4) as u32,
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME,
                Some(&mut returned),
                None,
                None,
            )
        };
        if ok.is_err() {
            break;
        }
        if returned == 0 {
            // Buffer overflow: changes were lost, just keep watching.
            continue;
        }
        let mut names = Vec::new();
        let base = buf.as_ptr() as *const u8;
        let mut offset = 0usize;
        loop {
            let info = unsafe { &*(base.add(offset) as *const FILE_NOTIFY_INFORMATION) };
            let len = info.FileNameLength as usize / 2;
            let name = unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(info.FileName.as_ptr(), len)) };
            if info.Action == FILE_ACTION_ADDED || info.Action == FILE_ACTION_RENAMED_NEW_NAME {
                if !is_partial_name(&name) {
                    names.push(name);
                } else if !name.starts_with(['~', '.']) {
                    let path = dir.join(&name);
                    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    *partial.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(Partial { path, size, rate: 0.0, at: Instant::now(), grew: Instant::now() });
                }
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            offset += info.NextEntryOffset as usize;
        }
        if names.is_empty() {
            continue;
        }
        // Give the browser a moment to finish the rename/cleanup dance (Firefox
        // first creates an empty placeholder under the final name).
        std::thread::sleep(Duration::from_millis(700));
        recent.retain(|_, t| t.elapsed() < Duration::from_secs(10));
        let mut sent = false;
        for name in names {
            let path = dir.join(&name);
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            if !meta.is_file() || meta.len() == 0 || recent.contains_key(&name) {
                continue;
            }
            recent.insert(name, Instant::now());
            if tx.send(path).is_err() {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                return;
            }
            sent = true;
        }
        if sent {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
            }
        }
    }
    unsafe {
        let _ = CloseHandle(handle);
    }
}

#[cfg(test)]
mod tests {
    use super::{is_partial_name, partial_label};

    #[test]
    fn partial_labels() {
        assert_eq!(partial_label("movie.mkv.crdownload"), "movie.mkv");
        assert_eq!(partial_label("Unconfirmed 1234.crdownload"), "Download");
        assert_eq!(partial_label("setup.exe.part"), "setup.exe");
    }

    #[test]
    fn partial_names() {
        assert!(is_partial_name("Unconfirmed 123456.crdownload"));
        assert!(is_partial_name("setup.exe.part"));
        assert!(is_partial_name("movie.mkv.crdownload"));
        assert!(is_partial_name("~$report.docx"));
        assert!(is_partial_name(".DS_Store"));
        assert!(!is_partial_name("report.pdf"));
        assert!(!is_partial_name("partition-tool.zip"));
    }
}
