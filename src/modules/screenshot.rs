//! Images on the clipboard (Win+Shift+S snips, "Copy image" in a browser):
//! read them as BGRA, make a small thumbnail for the peek, and save them as
//! PNG on request so they can sit on the shelf and be dragged anywhere.

use std::path::PathBuf;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{GENERIC_WRITE, HGLOBAL, HWND};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{
    FOLDERID_Pictures, FOLDERID_Screenshots, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

/// Top-down BGRA pixels with opaque alpha.
pub struct ClipImage {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

/// True when the clipboard holds just an image (not text, not copied files).
pub fn clipboard_has_only_image() -> bool {
    unsafe {
        IsClipboardFormatAvailable(CF_DIB).is_ok()
            && IsClipboardFormatAvailable(CF_UNICODETEXT).is_err()
            && IsClipboardFormatAvailable(CF_HDROP).is_err()
    }
}

pub fn read_clipboard_image(owner: HWND) -> Option<ClipImage> {
    unsafe {
        if IsClipboardFormatAvailable(CF_DIB).is_err() || OpenClipboard(Some(owner)).is_err() {
            return None;
        }
        let mut out = None;
        if let Ok(h) = GetClipboardData(CF_DIB) {
            let hmem = HGLOBAL(h.0);
            let size = GlobalSize(hmem);
            let ptr = GlobalLock(hmem) as *const u8;
            if !ptr.is_null() && size > 40 {
                out = parse_dib(std::slice::from_raw_parts(ptr, size));
            }
            let _ = GlobalUnlock(hmem);
        }
        let _ = CloseClipboard();
        out
    }
}

fn rd_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Parses a packed DIB (BITMAPINFOHEADER + optional masks + pixels), 24/32 bpp only.
pub fn parse_dib(b: &[u8]) -> Option<ClipImage> {
    if b.len() < 40 {
        return None;
    }
    let hdr = rd_u32(b, 0) as usize;
    let w = rd_u32(b, 4) as i32;
    let h_raw = rd_u32(b, 8) as i32;
    let bpp = u16::from_le_bytes([b[14], b[15]]);
    let compression = rd_u32(b, 16);
    let clr_used = rd_u32(b, 32) as usize;
    if w <= 0 || h_raw == 0 || w > 16384 || h_raw.unsigned_abs() > 16384 || !(bpp == 24 || bpp == 32) {
        return None;
    }
    // BI_RGB = 0, BI_BITFIELDS = 3 (masks follow a 40-byte header).
    if compression != 0 && compression != 3 {
        return None;
    }
    let masks = if compression == 3 && hdr == 40 { 12 } else { 0 };
    let offset = hdr + masks + clr_used * 4;
    let (w, h) = (w as usize, h_raw.unsigned_abs() as usize);
    let stride = (w * bpp as usize).div_ceil(32) * 4;
    if b.len() < offset + stride * h {
        return None;
    }
    let bottom_up = h_raw > 0;
    let px = bpp as usize / 8;
    let mut bgra = vec![0u8; w * h * 4];
    for y in 0..h {
        let src_row = if bottom_up { h - 1 - y } else { y };
        let src = &b[offset + src_row * stride..];
        let dst = &mut bgra[y * w * 4..(y + 1) * w * 4];
        for x in 0..w {
            let s = &src[x * px..x * px + 3];
            dst[x * 4] = s[0];
            dst[x * 4 + 1] = s[1];
            dst[x * 4 + 2] = s[2];
            dst[x * 4 + 3] = 255;
        }
    }
    Some(ClipImage { w: w as u32, h: h as u32, bgra })
}

/// Packed 32 bpp DIB (what `CF_DIB` holds) from top-down BGRA pixels.
pub fn to_dib(w: u32, h: u32, bgra: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(40 + bgra.len());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&h.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(&[0u8; 24]);
    // Rows go bottom-up: some programs cannot read the other order.
    bgra.chunks_exact((w * 4) as usize).rev().for_each(|row| b.extend_from_slice(row));
    b
}

impl ClipImage {
    /// Box-filtered thumbnail no larger than `max` on either side.
    pub fn thumbnail(&self, max: u32) -> ClipImage {
        let scale = (max as f32 / self.w.max(self.h) as f32).min(1.0);
        let tw = ((self.w as f32 * scale).round() as u32).max(1);
        let th = ((self.h as f32 * scale).round() as u32).max(1);
        let mut out = vec![0u8; (tw * th * 4) as usize];
        for ty in 0..th {
            let y0 = ty * self.h / th;
            let y1 = ((ty + 1) * self.h / th).max(y0 + 1);
            for tx in 0..tw {
                let x0 = tx * self.w / tw;
                let x1 = ((tx + 1) * self.w / tw).max(x0 + 1);
                let mut acc = [0u32; 3];
                let mut n = 0u32;
                // Sample at most a 4x4 grid per output pixel to stay cheap on 4K snips.
                let sy = ((y1 - y0) / 4).max(1);
                let sx = ((x1 - x0) / 4).max(1);
                let mut y = y0;
                while y < y1 {
                    let mut x = x0;
                    while x < x1 {
                        let i = ((y * self.w + x) * 4) as usize;
                        acc[0] += self.bgra[i] as u32;
                        acc[1] += self.bgra[i + 1] as u32;
                        acc[2] += self.bgra[i + 2] as u32;
                        n += 1;
                        x += sx;
                    }
                    y += sy;
                }
                let o = ((ty * tw + tx) * 4) as usize;
                out[o] = (acc[0] / n) as u8;
                out[o + 1] = (acc[1] / n) as u8;
                out[o + 2] = (acc[2] / n) as u8;
                out[o + 3] = 255;
            }
        }
        ClipImage { w: tw, h: th, bgra: out }
    }

    /// Cheap fingerprint to ignore repeated clipboard notifications for one snip.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ ((self.w as u64) << 32 | self.h as u64);
        for chunk in self.bgra.iter().step_by(97) {
            h = (h ^ *chunk as u64).wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    pub fn save_png(&self, path: &std::path::Path) -> windows::core::Result<()> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = wic.CreateStream()?;
            stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
            let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(windows::core::Error::empty)?;
            frame.Initialize(None)?;
            frame.SetSize(self.w, self.h)?;
            let mut fmt = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut fmt)?;
            frame.WritePixels(self.h, self.w * 4, &self.bgra)?;
            frame.Commit()?;
            enc.Commit()?;
        }
        Ok(())
    }
}

/// Pictures\Screenshots (falls back to Pictures, then the app data folder).
pub fn screenshots_dir() -> PathBuf {
    for id in [&FOLDERID_Screenshots, &FOLDERID_Pictures] {
        unsafe {
            if let Ok(p) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) {
                let p: PWSTR = p;
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const _));
                if let Some(s) = s {
                    let dir = PathBuf::from(s);
                    if std::fs::create_dir_all(&dir).is_ok() {
                        return dir;
                    }
                }
            }
        }
    }
    crate::config::app_data_dir()
}

#[cfg(test)]
mod tests {
    use super::{parse_dib, to_dib};

    #[test]
    fn dib_round_trip() {
        let px: Vec<u8> = (0..24).map(|i| if i % 4 == 3 { 255 } else { i }).collect();
        let img = parse_dib(&to_dib(2, 3, &px)).unwrap();
        assert_eq!((img.w, img.h, &img.bgra), (2, 3, &px));
    }

    fn dib(w: i32, h: i32, bpp: u16, pixels: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&40u32.to_le_bytes());
        b.extend_from_slice(&w.to_le_bytes());
        b.extend_from_slice(&h.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&bpp.to_le_bytes());
        b.extend_from_slice(&[0u8; 24]);
        b.extend_from_slice(pixels);
        b
    }

    #[test]
    fn bottom_up_24bpp_with_padding() {
        // 1x2 image, rows padded to 4 bytes; bottom row first.
        let px = [1, 2, 3, 0, 4, 5, 6, 0];
        let img = parse_dib(&dib(1, 2, 24, &px)).unwrap();
        assert_eq!((img.w, img.h), (1, 2));
        assert_eq!(&img.bgra, &[4, 5, 6, 255, 1, 2, 3, 255]);
    }

    #[test]
    fn top_down_32bpp_forces_opaque() {
        let px = [9, 8, 7, 0, 6, 5, 4, 0];
        let img = parse_dib(&dib(2, -1, 32, &px)).unwrap();
        assert_eq!(&img.bgra, &[9, 8, 7, 255, 6, 5, 4, 255]);
        assert_eq!(img.thumbnail(1).w, 1);
    }

    #[test]
    fn rejects_truncated() {
        assert!(parse_dib(&dib(4, 4, 32, &[0; 8])).is_none());
    }
}
