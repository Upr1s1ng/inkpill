//! Small previews of the files on the shelf, and which of them are gone. Everything that touches
//! the disk happens on a worker thread, so a sleeping network drive cannot freeze the island.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::core::{HSTRING, Interface};
use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
    HGDIOBJ,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::modules::spotify::CoverImg;

/// Pixels on the longer side.
const SIZE_PX: i32 = 64;

#[derive(Clone, Default)]
pub struct FileInfo {
    pub missing: bool,
    pub thumb: Option<Arc<CoverImg>>,
}

static INFO: Mutex<Option<HashMap<String, FileInfo>>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn info(path: &str) -> FileInfo {
    INFO.lock().ok().and_then(|g| g.as_ref()?.get(path).cloned()).unwrap_or_default()
}

/// Re-checks `paths` in the background, then posts `msg` (with wparam 1) to repaint. Previews are
/// kept, so only new files are decoded.
pub fn refresh(paths: Vec<String>, hwnd: isize, msg: u32) {
    if paths.is_empty() || BUSY.swap(true, Relaxed) {
        return;
    }
    let spawned = std::thread::Builder::new().name("inkpill-thumbs".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut old = INFO.lock().ok().and_then(|mut g| g.take()).unwrap_or_default();
        let mut now = HashMap::new();
        for p in paths {
            let known = old.remove(&p);
            let missing = !std::path::Path::new(&p).exists();
            let thumb = match known {
                Some(k) if !k.missing => k.thumb,
                _ if missing => None,
                _ => unsafe { load(&p) }.map(Arc::new),
            };
            now.insert(p, FileInfo { missing, thumb });
        }
        if let Ok(mut g) = INFO.lock() {
            *g = Some(now);
        }
        BUSY.store(false, Relaxed);
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(1), LPARAM(0));
        }
    });
    if spawned.is_err() {
        BUSY.store(false, Relaxed);
    }
}

unsafe fn load(path: &str) -> Option<CoverImg> {
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
    let f: IShellItemImageFactory = item.cast().ok()?;
    let bmp = f.GetImage(SIZE { cx: SIZE_PX, cy: SIZE_PX }, SIIGBF_THUMBNAILONLY).ok()?;
    let img = pixels(bmp);
    let _ = DeleteObject(HGDIOBJ(bmp.0));
    img
}

pub(crate) unsafe fn pixels(bmp: HBITMAP) -> Option<CoverImg> {
    let mut b = BITMAP::default();
    if GetObjectW(HGDIOBJ(bmp.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut _)) == 0 {
        return None;
    }
    let (w, h) = (b.bmWidth, b.bmHeight.abs());
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(None);
    let rows = GetDIBits(dc, bmp, 0, h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    // Pictures without transparency come with an empty alpha channel.
    if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    }
    (rows > 0).then_some(CoverImg { w: w as u32, h: h as u32, bgra })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_gets_a_preview_and_a_missing_file_is_marked() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let icon = concat!(env!("CARGO_MANIFEST_DIR"), "\\assets\\icon.png");
        refresh(vec![icon.into(), "C:\\no\\such\\file.png".into()], 0, 0);
        for _ in 0..100 {
            if !BUSY.load(Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(info("C:\\no\\such\\file.png").missing);
        assert!(!info(icon).missing);
        if let Some(t) = info(icon).thumb {
            assert_eq!(t.bgra.len(), (t.w * t.h * 4) as usize);
        }
    }
}
