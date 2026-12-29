use std::path::PathBuf;
use std::sync::Arc;

use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

use crate::config::app_data_dir;
use crate::json_mini::{self, JsonVal};
use crate::modules::screenshot::ClipImage;
use crate::modules::spotify::CoverImg;

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

#[derive(Clone, Default)]
pub struct ClipEntry {
    /// Empty for a picture.
    pub text: String,
    pub preview: String,
    pub pinned: bool,
    pub image: Option<ClipPic>,
}

/// A copied picture: the pixels wait in a PNG in the app's data folder, only a thumbnail is held.
#[derive(Clone)]
pub struct ClipPic {
    pub path: String,
    pub fp: u64,
    pub thumb: Arc<CoverImg>,
}

impl ClipEntry {
    pub fn text(s: &str) -> Self {
        let preview = s.trim().replace('\n', " ").chars().take(46).collect();
        Self { text: s.to_string(), preview, ..Default::default() }
    }

    /// Does it contain every word of `query`? Pictures answer to "image" and their size.
    pub fn matches(&self, query: &str) -> bool {
        let hay = if self.image.is_some() { self.preview.to_lowercase() } else { self.text.to_lowercase() };
        query.to_lowercase().split_whitespace().all(|w| hay.contains(w))
    }
}

/// Unpinned entries kept, and how many of them may be pictures.
const KEEP: usize = 50;
/// Characters kept in unpinned entries; the newest one may be longer.
const KEEP_CHARS: usize = 1 << 20;
const KEEP_PICS: usize = 6;

fn pics_dir() -> PathBuf {
    app_data_dir().join("clips")
}

fn pins_path() -> PathBuf {
    app_data_dir().join("clip_pins.json")
}

#[derive(Default)]
pub struct ClipboardHistory {
    pub entries: Vec<ClipEntry>,
}

impl ClipboardHistory {
    /// Restores the pinned entries and deletes the pictures of the last run that were not pinned.
    pub fn load() -> Self {
        let mut me = Self::default();
        if let Some(JsonVal::Arr(items)) = crate::util::read_secret(pins_path()).and_then(|s| json_mini::parse(&s).ok()) {
            for it in items.iter().filter_map(JsonVal::as_str) {
                let entry = match it.strip_prefix("pic:") {
                    Some(name) => pinned_picture(name),
                    None => it.strip_prefix("txt:").map(ClipEntry::text),
                };
                me.entries.extend(entry.map(|e| ClipEntry { pinned: true, ..e }));
            }
        }
        for f in std::fs::read_dir(pics_dir()).into_iter().flatten().flatten() {
            let p = f.path().to_string_lossy().into_owned();
            if !me.entries.iter().any(|e| e.image.as_ref().is_some_and(|i| i.path == p)) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        me
    }

    fn save_pins(&self) {
        let pins = self.entries.iter().filter(|e| e.pinned).map(|e| {
            JsonVal::Str(match &e.image {
                Some(p) => format!("pic:{}", p.path.rsplit('\\').next().unwrap_or("")),
                None => format!("txt:{}", e.text),
            })
        });
        crate::util::write_secret(pins_path(), &json_mini::to_string_pretty(&JsonVal::Arr(pins.collect())));
    }

    pub fn toggle_pin(&mut self, idx: usize) {
        if let Some(e) = self.entries.get_mut(idx) {
            e.pinned = !e.pinned;
            self.tidy();
            self.save_pins();
        }
    }

    /// Pinned first, then the newest; forgets what is over the limits.
    fn tidy(&mut self) {
        self.entries.sort_by_key(|e| !e.pinned);
        let (mut n, mut pics, mut chars) = (0, 0, 0);
        self.entries.retain(|e| {
            if e.pinned {
                return true;
            }
            n += 1;
            pics += e.image.is_some() as usize;
            chars += e.text.len();
            let keep = n <= KEEP && (n == 1 || chars <= KEEP_CHARS) && (e.image.is_none() || pics <= KEEP_PICS);
            if !keep {
                forget(e);
            }
            keep
        });
    }

    pub fn has_image(&self, fp: u64) -> bool {
        self.entries.iter().any(|e| e.image.as_ref().is_some_and(|i| i.fp == fp))
    }

    /// Adds a copied picture unless its source asked to be left out.
    pub fn add_image(&mut self, owner: HWND, img: ClipImage) {
        let fp = img.fingerprint();
        if self.has_image(fp) || is_sensitive_source() || !history_allowed(owner) {
            return;
        }
        let t = img.thumbnail(64);
        let path = pics_dir().join(format!("{fp:016x}.png"));
        self.entries.push(ClipEntry {
            preview: format!("Image · {} × {}", img.w, img.h),
            image: Some(ClipPic {
                path: path.to_string_lossy().into_owned(),
                fp,
                thumb: Arc::new(CoverImg { w: t.w, h: t.h, bgra: t.bgra }),
            }),
            ..Default::default()
        });
        self.entries.rotate_right(1);
        self.tidy();
        // Packing a large screenshot takes a while.
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = std::fs::create_dir_all(pics_dir());
            let _ = img.save_png(&path);
        });
    }

    /// Drops a text from the history, for example a secret link that was taken from it.
    pub fn forget_text(&mut self, text: &str) {
        let pinned = self.entries.iter().any(|e| e.pinned && e.text == text);
        self.entries.retain(|e| e.image.is_some() || e.text != text);
        if pinned {
            self.save_pins();
        }
    }

    pub fn copy_entry(&self, owner: HWND, e: &ClipEntry) {
        match &e.image {
            Some(p) => {
                if let Some(img) = std::fs::read(&p.path).ok().and_then(|b| decode(&b, u32::MAX)) {
                    set_clipboard(owner, &[(CF_DIB, &crate::modules::screenshot::to_dib(img.w, img.h, &img.bgra))]);
                }
            }
            None => self.copy_to_clipboard(owner, &e.text),
        }
    }

    pub fn capture_if_safe(&mut self, owner: HWND) {
        if is_sensitive_source() {
            return;
        }
        unsafe {
            if !IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() {
                return;
            }
            if !history_allowed(owner) || OpenClipboard(Some(owner)).is_err() {
                return;
            }

            let mut captured = None;
            if let Ok(h) = GetClipboardData(CF_UNICODETEXT) {
                let hmem = windows::Win32::Foundation::HGLOBAL(h.0);
                let sz = GlobalSize(hmem);
                let ptr = GlobalLock(hmem) as *const u16;
                if !ptr.is_null() && sz >= 2 {
                    let slice = std::slice::from_raw_parts(ptr, sz / 2);
                    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                    let txt = String::from_utf16_lossy(&slice[..end]);
                    if !txt.trim().is_empty() {
                        captured = Some(txt);
                    }
                }
                let _ = GlobalUnlock(hmem);
            }
            let _ = CloseClipboard();

            if let Some(text) = captured {
                if self.entries.iter().any(|e| e.pinned && e.text == text) {
                    return;
                }
                self.entries.retain(|e| e.image.is_some() || e.text != text);
                self.entries.insert(0, ClipEntry::text(&text));
                self.tidy();
            }
        }
    }

    pub fn remove(&mut self, idx: usize) {
        if idx < self.entries.len() {
            let e = self.entries.remove(idx);
            forget(&e);
            if e.pinned {
                self.save_pins();
            }
        }
    }

    /// Forgets everything that is not pinned.
    pub fn clear(&mut self) {
        self.entries.retain(|e| {
            if !e.pinned {
                forget(e);
            }
            e.pinned
        });
    }

    pub fn copy_to_clipboard(&self, owner: HWND, text: &str) {
        let bytes: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect();
        set_clipboard(owner, &[(CF_UNICODETEXT, &bytes)]);
    }

    /// Copies a one-time code. The marks keep it out of our own history, out of Windows'
    /// (Win + V) and off the user's other devices.
    pub fn copy_private(&self, owner: HWND, text: &str) {
        let bytes: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect();
        let mark = |name| unsafe { RegisterClipboardFormatW(name) };
        let no = 0u32.to_le_bytes();
        set_clipboard(
            owner,
            &[
                (mark(w!("ExcludeClipboardContentFromMonitorProcessing")), &no),
                (mark(w!("CanIncludeInClipboardHistory")), &no),
                (mark(w!("CanUploadToCloudClipboard")), &no),
                (CF_UNICODETEXT, &bytes),
            ],
        );
    }
}

fn forget(e: &ClipEntry) {
    if let Some(p) = &e.image {
        let _ = std::fs::remove_file(&p.path);
    }
}

fn decode(png: &[u8], max: u32) -> Option<CoverImg> {
    let wic: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let (w, h, bgra) = crate::modules::media::decode_image(&wic, png, max)?;
    Some(CoverImg { w, h, bgra })
}

fn pinned_picture(name: &str) -> Option<ClipEntry> {
    let fp = u64::from_str_radix(name.strip_suffix(".png")?, 16).ok()?;
    let path = pics_dir().join(name);
    let thumb = Arc::new(decode(&std::fs::read(&path).ok()?, 64)?);
    let image = Some(ClipPic { path: path.to_string_lossy().into_owned(), fp, thumb });
    Some(ClipEntry { preview: "Image".into(), image, ..Default::default() })
}

/// False when the copying app marked the content as not for clipboard histories.
fn history_allowed(owner: HWND) -> bool {
    unsafe {
        let has = |name| {
            let f = RegisterClipboardFormatW(name);
            (f != 0 && IsClipboardFormatAvailable(f).is_ok()).then_some(f)
        };
        if has(w!("ExcludeClipboardContentFromMonitorProcessing")).is_some() || has(w!("Clipboard Viewer Ignore")).is_some() {
            return false;
        }
        let Some(fmt) = has(w!("CanIncludeInClipboardHistory")) else { return true };
        if OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let mut allow = true;
        if let Ok(h) = GetClipboardData(fmt) {
            let hmem = windows::Win32::Foundation::HGLOBAL(h.0);
            let ptr = GlobalLock(hmem) as *const u32;
            allow = ptr.is_null() || *ptr != 0;
            let _ = GlobalUnlock(hmem);
        }
        let _ = CloseClipboard();
        allow
    }
}

/// Puts one content on the clipboard in several formats.
fn set_clipboard(owner: HWND, parts: &[(u32, &[u8])]) {
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        for (format, bytes) in parts.iter().filter(|(f, _)| *f != 0) {
            let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { continue };
            let ptr = GlobalLock(hmem) as *mut u8;
            let mut taken = false;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                let _ = GlobalUnlock(hmem);
                taken = SetClipboardData(*format, Some(windows::Win32::Foundation::HANDLE(hmem.0))).is_ok();
            }
            if !taken {
                let _ = windows::Win32::Foundation::GlobalFree(Some(hmem));
            }
        }
        let _ = CloseClipboard();
    }
}

/// True when the copy came from a password manager or from a program on the user's own list.
/// Both the clipboard's owner and the window in front are looked at: an app may copy through a
/// helper process.
fn is_sensitive_source() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        let exes = [GetClipboardOwner().unwrap_or_default(), fg].map(|h| (!h.is_invalid()).then(|| crate::util::window_exe_name(h)).flatten());
        if exes.iter().flatten().any(|e| is_password_app(e) || crate::util::in_app_list(2, e)) {
            return true;
        }
        if fg.is_invalid() {
            return false;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(fg, &mut buf) as usize;
        let title = String::from_utf16_lossy(&buf[..len]).to_ascii_lowercase();
        ["keepass", "bitwarden", "1password", "lastpass", "dashlane", "proton pass", "enpass", "keeper"]
            .iter()
            .any(|k| title.contains(k))
    }
}

/// Programs whose copies are secrets, by part of their file name.
fn is_password_app(exe: &str) -> bool {
    let exe = exe.to_ascii_lowercase();
    [
        "keepass", "bitwarden", "1password", "lastpass", "dashlane", "protonpass", "proton pass", "enpass", "keeper",
        "nordpass", "roboform", "passwordsafe", "pwsafe", "stickypassword", "authy", "winauth", "credentialuibroker",
    ]
    .iter()
    .any(|k| exe.contains(k))
}

/// Reads plain text from the clipboard (used for Ctrl+V in island inputs).
pub fn read_clipboard_text(owner: HWND) -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() || OpenClipboard(Some(owner)).is_err() {
            return None;
        }
        let mut out = None;
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT) {
            let hmem = windows::Win32::Foundation::HGLOBAL(h.0);
            let sz = GlobalSize(hmem);
            let ptr = GlobalLock(hmem) as *const u16;
            if !ptr.is_null() && sz >= 2 {
                let slice = std::slice::from_raw_parts(ptr, sz / 2);
                let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                out = Some(String::from_utf16_lossy(&slice[..end]));
            }
            let _ = GlobalUnlock(hmem);
        }
        let _ = CloseClipboard();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_managers_are_known_by_their_program() {
        for exe in ["KeePassXC.exe", "Bitwarden.exe", "1Password.exe", "ProtonPass.exe", "Keeper Password Manager.exe"] {
            assert!(is_password_app(exe), "{exe}");
        }
        for exe in ["chrome.exe", "code.exe", "Notepad.exe", "inkpill.exe"] {
            assert!(!is_password_app(exe), "{exe}");
        }
    }

    #[test]
    fn search_wants_every_word_and_long_histories_are_trimmed() {
        let e = ClipEntry::text("Table for four,\n7 pm on Friday");
        assert!(e.matches("friday TABLE") && e.matches("") && !e.matches("table monday"));
        let entries = (0..KEEP + 9).map(|i| ClipEntry::text(&i.to_string())).collect();
        let mut h = ClipboardHistory { entries };
        h.tidy();
        assert_eq!((h.entries.len(), h.entries[0].text.as_str()), (KEEP, "0"));
        let big = "x".repeat(KEEP_CHARS);
        h.entries = [&*big, "a", &*big].map(ClipEntry::text).to_vec();
        h.tidy();
        assert_eq!(h.entries.len(), 1);
        h.forget_text(&big);
        assert!(h.entries.is_empty());
    }

    fn pic(n: u64) -> ClipEntry {
        let thumb = Arc::new(CoverImg { w: 1, h: 1, bgra: vec![0; 4] });
        ClipEntry { image: Some(ClipPic { path: format!("no-such-{n}.png"), fp: n, thumb }), ..Default::default() }
    }

    #[test]
    fn pins_stay_on_top_and_outlive_the_limits() {
        let mut h = ClipboardHistory { entries: (0..KEEP + 4).map(|i| ClipEntry::text(&format!("t{i}"))).collect() };
        h.entries[KEEP - 1].pinned = true;
        h.tidy();
        assert_eq!((h.entries.len(), h.entries[0].text.as_str(), h.entries[1].text.as_str()), (KEEP + 1, "t49", "t0"));
        h.entries = (0..9).map(pic).collect();
        h.entries[8].pinned = true;
        h.tidy();
        assert_eq!(h.entries.len(), KEEP_PICS + 1);
        assert!(h.has_image(8) && !h.has_image(7));
        h.clear();
        assert_eq!(h.entries.len(), 1);
    }

    #[test]
    fn preview_is_one_short_line() {
        let e = ClipEntry::text("  first\nsecond  ");
        assert_eq!((e.text.as_str(), e.preview.as_str()), ("  first\nsecond  ", "first second"));
    }

    /// `cargo test private_copy_live -- --ignored`: replaces what is on the clipboard, so run it
    /// in a window station of its own, never on a desktop somebody uses.
    #[test]
    #[ignore = "overwrites the clipboard"]
    fn private_copy_live() {
        let used = unsafe { windows::Win32::System::DataExchange::CountClipboardFormats() };
        assert_eq!(used, 0, "somebody's clipboard: run this in a window station of its own");
        let mut h = ClipboardHistory::default();
        // Whoever fills the clipboard has to own a window.
        let own = unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE};
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap()
        };
        let kept = h.entries.len();
        h.copy_private(own, "482913");
        for (name, there) in [
            (w!("ExcludeClipboardContentFromMonitorProcessing"), true),
            (w!("CanIncludeInClipboardHistory"), true),
            (w!("CanUploadToCloudClipboard"), true),
            (w!("Something else"), false),
        ] {
            assert_eq!(unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(name)).is_ok() }, there);
        }
        assert!(unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() });
        assert!(!history_allowed(own));
        h.capture_if_safe(own);
        assert_eq!(h.entries.len(), kept, "a code must not reach the history");
        h.copy_to_clipboard(own, "plain");
        assert!(history_allowed(own));
    }
}
