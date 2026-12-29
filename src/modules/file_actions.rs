//! What can be done with a file on the shelf. Everything makes a new file beside the original,
//! which is never written to; only "Recycle Bin" touches it, and Windows can bring it back.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use windows::core::{Interface, HSTRING};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FILEOPERATION_FLAGS,
    FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING,
};

use crate::modules::jobs::{self, JobDone};
use crate::modules::zip::{self, ZipError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Zip,
    CopyPath,
    Share,
    Recycle,
    Half,
    /// Longer side in pixels.
    Fit(u16),
    ToJpg,
    ToPng,
    ReadText,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// A new file, ready for the shelf.
    Made(String),
    /// Text found in a picture.
    Text(String),
    /// Moved to the Recycle Bin.
    Gone(String),
    /// Ready for the Windows share window.
    Share(String),
    Failed(&'static str),
}

const NO_WRITE: &str = "That folder can't be written to";
const NO_READ: &str = "That file can't be read";
const NO_PICTURE: &str = "Windows can't read that picture";

/// Pictures up to this many pixels are worked on (400 MB unpacked).
const MAX_PIXELS: u64 = 100_000_000;

pub fn is_picture(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "jfif"
            | "bmp"
            | "gif"
            | "webp"
            | "tif"
            | "tiff"
            | "heic"
            | "heif"
            | "avif"
    )
}

/// What the shelf offers for a file, two in a row.
pub fn offered(path: &str, folder: bool) -> Vec<(&'static str, Action)> {
    let mut v = vec![("Zip", Action::Zip), ("Copy path", Action::CopyPath)];
    if !folder {
        v.push(("Share", Action::Share));
    }
    v.push(("Recycle Bin", Action::Recycle));
    if is_picture(path) {
        let png = path.to_ascii_lowercase().ends_with(".png");
        v.extend([
            ("Half size", Action::Half),
            ("Fit 1920 px", Action::Fit(1920)),
            if png {
                ("Save as JPG", Action::ToJpg)
            } else {
                ("Save as PNG", Action::ToPng)
            },
            ("Copy its text", Action::ReadText),
        ]);
    }
    v
}

/// Runs `what` on a thread of its own; the result comes back as `JobDone::File`.
pub fn start(what: Action, paths: Vec<String>) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        jobs::finish(JobDone::File(
            run(what, &paths).unwrap_or_else(Outcome::Failed),
        ));
    });
}

fn run(what: Action, paths: &[String]) -> Result<Outcome, &'static str> {
    let first = paths.first().ok_or(NO_READ)?;
    let src = Path::new(first);
    if paths.iter().any(|p| !Path::new(p).exists()) {
        return Err("That file is gone");
    }
    match what {
        Action::CopyPath => Ok(Outcome::Text(first.clone())),
        Action::Share => Ok(Outcome::Share(first.clone())),
        Action::Recycle => recycle(first).map(|()| Outcome::Gone(first.clone())),
        Action::Zip => {
            let name = match paths.len() {
                1 if src.is_dir() => file_name(src),
                1 => stem(src),
                _ => "Shelf".into(),
            };
            let out = fresh(src, &format!("{name}.zip"))?;
            let list: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
            let packed = OpenOptions::new()
                .write(true)
                .open(&out)
                .map_err(ZipError::Io)
                .and_then(|mut f| zip::pack(&list, &mut f));
            finish(
                out,
                packed.map_err(|e| match e {
                    ZipError::TooBig => "Too big for a zip file",
                    ZipError::Io(e) if e.kind() == std::io::ErrorKind::StorageFull => {
                        "The disk is full"
                    }
                    ZipError::Io(_) => NO_READ,
                }),
            )
        }
        Action::Half | Action::Fit(_) | Action::ToJpg | Action::ToPng => {
            let img = load(src, what)?;
            let was_jpg = matches!(ext(src).as_str(), "jpg" | "jpeg" | "jfif");
            let jpg = what == Action::ToJpg || (what != Action::ToPng && was_jpg);
            let tag = match what {
                Action::Half | Action::Fit(_) => format!(" {}x{}", img.w, img.h),
                _ => String::new(),
            };
            let out = fresh(
                src,
                &format!("{}{tag}.{}", stem(src), if jpg { "jpg" } else { "png" }),
            )?;
            let saved = save(&img, &out, jpg).map_err(|_| NO_WRITE);
            finish(out, saved)
        }
        Action::ReadText => {
            let img = load(src, what)?;
            let text = read_text(&img)?;
            if text.is_empty() {
                Err("No text found in that picture")
            } else {
                Ok(Outcome::Text(text))
            }
        }
    }
}

fn finish(out: PathBuf, done: Result<(), &'static str>) -> Result<Outcome, &'static str> {
    match done {
        Ok(()) => Ok(Outcome::Made(out.to_string_lossy().into_owned())),
        Err(e) => {
            // Ours: `fresh` made it a moment ago.
            let _ = std::fs::remove_file(&out);
            Err(e)
        }
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map_or_else(|| "files".into(), |n| n.to_string_lossy().into_owned())
}

fn stem(p: &Path) -> String {
    p.file_stem()
        .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned())
}

fn ext(p: &Path) -> String {
    p.extension()
        .map_or_else(String::new, |n| n.to_string_lossy().to_ascii_lowercase())
}

/// Makes an empty file beside `src` under a name nobody has yet: "photo.png", "photo (2).png"...
fn fresh(src: &Path, name: &str) -> Result<PathBuf, &'static str> {
    let dir = src.parent().ok_or(NO_WRITE)?;
    for n in 1..1000 {
        let p = dir.join(if n == 1 {
            name.to_string()
        } else {
            zip::numbered(name, n)
        });
        match OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(NO_WRITE),
        }
    }
    Err(NO_WRITE)
}

struct Picture {
    w: u32,
    h: u32,
    bgra: Vec<u8>,
}

/// Longer side of the result.
fn target(w: u32, h: u32, what: Action, ocr_max: u32) -> u32 {
    let long = w.max(h);
    match what {
        Action::Half => (long / 2).max(1),
        Action::Fit(px) => long.min(px as u32),
        Action::ReadText => long.min(ocr_max),
        _ => long,
    }
}

fn wic() -> windows::core::Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// Decodes a picture the right way up, at the size `what` asks for.
fn load(path: &Path, what: Action) -> Result<Picture, &'static str> {
    unsafe {
        let open = || -> windows::core::Result<(IWICImagingFactory, IWICBitmapFrameDecode)> {
            let wic = wic()?;
            let dec = wic.CreateDecoderFromFilename(
                &HSTRING::from(path.as_os_str()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?;
            let frame = dec.GetFrame(0)?;
            Ok((wic, frame))
        };
        let (wic, frame) = open().map_err(|_| NO_PICTURE)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).map_err(|_| NO_PICTURE)?;
        if w == 0 || h == 0 {
            return Err(NO_PICTURE);
        }
        if w as u64 * h as u64 > MAX_PIXELS {
            return Err("That picture is too large");
        }
        let long = target(w, h, what, OcrEngine::MaxImageDimension().unwrap_or(2600));
        let scale = long as f64 / w.max(h) as f64;
        let (tw, th) = (
            ((w as f64 * scale).round() as u32).max(1),
            ((h as f64 * scale).round() as u32).max(1),
        );
        let turn = orientation(&frame);
        let read = || -> windows::core::Result<Picture> {
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)?;
            let conv = wic.CreateFormatConverter()?;
            conv.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            // Turning a picture reads it out of order, so it has to be unpacked first.
            let flat = wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad)?;
            let rot = wic.CreateBitmapFlipRotator()?;
            rot.Initialize(&flat, turn)?;
            let (mut w, mut h) = (0, 0);
            rot.GetSize(&mut w, &mut h)?;
            let mut bgra = vec![0u8; w as usize * h as usize * 4];
            rot.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
            Ok(Picture { w, h, bgra })
        };
        read().map_err(|_| NO_PICTURE)
    }
}

/// How a camera's picture has to be turned: the note in the file is lost when it is saved anew.
unsafe fn orientation(frame: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    use windows::Win32::System::Com::StructuredStorage::PropVariantToUInt16WithDefault;
    let Ok(meta) = frame.GetMetadataQueryReader() else {
        return WICBitmapTransformRotate0;
    };
    let mut v = Default::default();
    let found = ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"]
        .iter()
        .any(|q| meta.GetMetadataByName(&HSTRING::from(*q), &mut v).is_ok());
    if !found {
        return WICBitmapTransformRotate0;
    }
    turned(PropVariantToUInt16WithDefault(&v, 1))
}

fn turned(exif: u16) -> WICBitmapTransformOptions {
    let both = |a: WICBitmapTransformOptions, b: WICBitmapTransformOptions| {
        WICBitmapTransformOptions(a.0 | b.0)
    };
    match exif {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => both(
            WICBitmapTransformRotate270,
            WICBitmapTransformFlipHorizontal,
        ),
        6 => WICBitmapTransformRotate90,
        7 => both(WICBitmapTransformRotate90, WICBitmapTransformFlipHorizontal),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

fn save(img: &Picture, path: &Path, jpg: bool) -> windows::core::Result<()> {
    unsafe {
        let stream = wic()?.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        let format = if jpg {
            &GUID_ContainerFormatJpeg
        } else {
            &GUID_ContainerFormatPng
        };
        let enc = wic()?.CreateEncoder(format, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(None)?;
        frame.SetSize(img.w, img.h)?;
        if jpg {
            let mut f = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut f)?;
            frame.WritePixels(img.h, img.w * 3, &on_white(&img.bgra))?;
        } else {
            let mut f = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut f)?;
            frame.WritePixels(img.h, img.w * 4, &img.bgra)?;
        }
        frame.Commit()?;
        enc.Commit()
    }
}

/// JPG has no transparency: what shows through becomes white.
fn on_white(bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bgra.len() / 4 * 3);
    for p in bgra.as_chunks::<4>().0 {
        let a = p[3] as u32;
        out.extend(
            [p[0], p[1], p[2]].map(|c| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8),
        );
    }
    out
}

/// Windows' own text recognition, on this PC, in the user's languages.
fn read_text(img: &Picture) -> Result<String, &'static str> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| "Windows has no text recognition for your language")?;
    let read = || -> windows::core::Result<Vec<String>> {
        let w = DataWriter::new()?;
        w.WriteBytes(&img.bgra)?;
        let bmp = SoftwareBitmap::CreateCopyFromBuffer(
            &w.DetachBuffer()?,
            BitmapPixelFormat::Bgra8,
            img.w as i32,
            img.h as i32,
        )?;
        let lines = engine.RecognizeAsync(&bmp)?.join()?.Lines()?;
        lines
            .into_iter()
            .map(|l| Ok(l.Text()?.to_string()))
            .collect()
    };
    Ok(read()
        .map_err(|_| NO_PICTURE)?
        .join("\r\n")
        .trim()
        .to_string())
}

fn recycle(path: &str) -> Result<(), &'static str> {
    const FIXED: u32 = 3;
    let root: String = path.chars().take(3).collect();
    // Memory sticks and network drives have no bin: there Windows would delete for good.
    if !root.ends_with(":\\") || unsafe { GetDriveTypeW(&HSTRING::from(root)) } != FIXED {
        return Err("That drive has no Recycle Bin");
    }
    let run = || -> windows::core::Result<bool> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            let quiet =
                FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_WANTNUKEWARNING.0;
            op.SetOperationFlags(FILEOPERATION_FLAGS(quiet) | FOFX_RECYCLEONDELETE)?;
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            op.DeleteItem(&item, None)?;
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool())
        }
    };
    if run().unwrap_or(false) && !Path::new(path).exists() {
        Ok(())
    } else {
        Err("Windows couldn't move it")
    }
}

/// Opens the Windows share window for a file. UI thread only: the window belongs to `hwnd`.
pub fn share(hwnd: windows::Win32::Foundation::HWND, path: &str) -> windows::core::Result<()> {
    use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
    use windows::Foundation::TypedEventHandler;
    use windows::Storage::{IStorageItem, StorageFile};
    use windows::Win32::UI::Shell::IDataTransferManagerInterop;
    use windows_collections::IIterable;
    let interop = windows::core::factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd) }?;
    let path = path.to_string();
    thread_local! {
        /// One handler at a time: every request would otherwise be answered by the old ones too.
        static HANDLER: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
    }
    if let Some(old) = HANDLER.take() {
        let _ = manager.RemoveDataRequested(old);
    }
    let token = manager.DataRequested(&TypedEventHandler::<
        DataTransferManager,
        DataRequestedEventArgs,
    >::new(move |_, args| {
        let Some(args) = args.as_ref() else {
            return Ok(());
        };
        let request = args.Request()?;
        let wait = request.GetDeferral()?;
        let path = path.clone();
        std::thread::spawn(move || {
            let fill = || -> windows::core::Result<()> {
                let data = request.Data()?;
                data.Properties()?
                    .SetTitle(&HSTRING::from(file_name(Path::new(&path))))?;
                let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(&path))?.join()?;
                let items: IIterable<IStorageItem> =
                    vec![Some(file.cast::<IStorageItem>()?)].into();
                data.SetStorageItemsReadOnly(&items)
            };
            if fill().is_err() {
                let _ = request.FailWithDisplayText(&HSTRING::from(NO_READ));
            }
            let _ = wait.Complete();
        });
        Ok(())
    }))?;
    HANDLER.set(Some(token));
    unsafe { interop.ShowShareUIForWindow(hwnd) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let dir = std::env::temp_dir().join(format!("inkpill-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn size(p: &str) -> (u32, u32) {
        let i = load(Path::new(p), Action::ToPng).unwrap();
        (i.w, i.h)
    }

    #[test]
    fn pictures_are_copied_and_the_original_stays_as_it_was() {
        let dir = scratch("pic");
        let src = dir.join("icon.png");
        std::fs::copy(
            concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icon.png"),
            &src,
        )
        .unwrap();
        let before = std::fs::read(&src).unwrap();
        let path = src.to_string_lossy().into_owned();
        let (w, h) = size(&path);
        let made = |a| match run(a, std::slice::from_ref(&path)) {
            Ok(Outcome::Made(p)) => p,
            o => panic!("{a:?}: {o:?}"),
        };
        assert_eq!(size(&made(Action::Half)), (w / 2, h / 2));
        assert_eq!(size(&made(Action::Fit(64))), (64, 64));
        // Never larger than it was, and never over an existing file.
        assert_eq!(size(&made(Action::Fit(60_000))), (w, h));
        let (a, b) = (made(Action::ToPng), made(Action::ToPng));
        assert!(
            a.ends_with("icon (2).png") && b.ends_with("icon (3).png"),
            "{a} {b}"
        );
        let jpg = made(Action::ToJpg);
        assert!(jpg.ends_with("icon.jpg"));
        assert_eq!(std::fs::read(&jpg).unwrap()[..2], [0xFF, 0xD8]);
        assert!(made(Action::Zip).ends_with("icon.zip"));
        assert_eq!(std::fs::read(&src).unwrap(), before);
        assert_eq!(
            run(Action::Zip, &["C:\\no\\such.txt".into()]),
            Err("That file is gone")
        );
        std::fs::write(dir.join("bad.png"), "not a picture").unwrap();
        let n = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(
            run(
                Action::ToJpg,
                &[dir.join("bad.png").to_string_lossy().into_owned()]
            ),
            Err(NO_PICTURE)
        );
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            n,
            "a failed job leaves nothing behind"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn camera_pictures_are_turned_upright() {
        // A 3x2 picture whose note says "turn right".
        let dir = scratch("turn");
        let p = dir.join("a.jpg");
        let img = Picture {
            w: 3,
            h: 2,
            bgra: vec![255; 24],
        };
        save(&img, &p, true).unwrap();
        let jpg = std::fs::read(&p).unwrap();
        let exif = b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        std::fs::write(&p, [&jpg[..2], exif, &jpg[2..]].concat()).unwrap();
        assert_eq!(size(&p.to_string_lossy()), (2, 3));
        assert_eq!(turned(1), WICBitmapTransformRotate0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_parts_turn_white_in_a_jpg() {
        assert_eq!(
            on_white(&[10, 20, 30, 255, 10, 20, 30, 0]),
            [10, 20, 30, 255, 255, 255]
        );
    }

    #[test]
    fn menu_fits_the_file() {
        let has = |p: &str, folder, a| offered(p, folder).iter().any(|x| x.1 == a);
        assert!(
            has("C:\\a.txt", false, Action::Share) && !has("C:\\a.txt", false, Action::ReadText)
        );
        assert!(!has("C:\\dir", true, Action::Share));
        assert!(has("C:\\A.PNG", false, Action::ToJpg) && !has("C:\\A.PNG", false, Action::ToPng));
        assert!(has("C:\\a.webp", false, Action::ToPng));
        assert_eq!(target(4000, 3000, Action::Fit(1920), 0), 1920);
        assert_eq!(target(800, 600, Action::Fit(1920), 0), 800);
        assert_eq!(target(20_000, 3, Action::ReadText, 10_000), 10_000);
    }

    #[test]
    fn network_drives_and_odd_paths_are_not_recycled() {
        assert!(recycle("\\\\server\\share\\a.txt").is_err());
        assert!(recycle("a.txt").is_err());
    }

    /// Puts one small file in the real Recycle Bin.
    #[test]
    #[ignore = "uses the Recycle Bin"]
    fn recycle_live() {
        let dir = scratch("bin");
        let p = dir.join("inkpill-recycle-test.txt");
        std::fs::write(&p, "x").unwrap();
        recycle(&p.to_string_lossy()).unwrap();
        assert!(!p.exists());
    }

    /// INKPILL_OCR=<picture> prints the text found in it.
    #[test]
    #[ignore = "needs a picture with text"]
    fn ocr_live() {
        let Ok(p) = std::env::var("INKPILL_OCR") else {
            return;
        };
        scratch("ocr");
        println!("{:?}", run(Action::ReadText, &[p]));
    }
}
