#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{GENERIC_WRITE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1GradientStopCollection,
    ID2D1HwndRenderTarget, ID2D1LinearGradientBrush, ID2D1PathGeometry, ID2D1RadialGradientBrush,
    ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    GetDC, ReleaseDC, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppPBGRA, IWICBitmap,
    IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapEncoderNoCache, WICBitmapLockRead, WICRect,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows_numerics::{Matrix3x2, Vector2};

/// D2DERR_RECREATE_TARGET: the GPU device was lost (sleep, driver update, TDR).
const D2DERR_RECREATE_TARGET: i32 = 0x8899_000Cu32 as i32;

fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

/// Picks the first installed font family from a preference list.
fn pick_family(dwrite: &IDWriteFactory, prefs: &[&'static str]) -> &'static str {
    unsafe {
        let mut coll = None;
        if dwrite.GetSystemFontCollection(&mut coll, false).is_ok() {
            if let Some(coll) = coll {
                for fam in prefs {
                    let mut idx = 0u32;
                    let mut exists = windows::core::BOOL(0);
                    if coll
                        .FindFamilyName(&HSTRING::from(*fam), &mut idx, &mut exists)
                        .is_ok()
                        && exists.as_bool()
                    {
                        return fam;
                    }
                }
            }
        }
    }
    prefs.last().copied().unwrap_or("Segoe UI")
}

/// What the UI code calls these; the website's renderer (site/engine) has its own.
pub type Bitmap = ID2D1Bitmap;
pub type TextFormat = IDWriteTextFormat;

/// Height in DIPs of what the closed island and its alerts are drawn into.
const STRIP: f32 = 96.0;

/// A part of the window: left, top, right, bottom in pixels.
pub type Part = (i32, i32, i32, i32);

/// Where frames go.
enum Screen {
    /// The graphics card draws the whole window.
    Gpu(ID2D1HwndRenderTarget),
    /// The processor draws into this bitmap and what it drew is copied to the window. Direct2D's
    /// own window target in software mode costs more than twice as much per frame. This one has
    /// only the top `STRIP` of the window, all the closed island needs: each frame moves the
    /// whole bitmap around. `D2dRenderer::tall` is there while the island is open.
    Cpu(IWICBitmap),
    /// A bitmap in memory.
    Memory,
}

pub struct D2dRenderer {
    pub factory: ID2D1Factory,
    pub dwrite: IDWriteFactory,
    target: ID2D1RenderTarget,
    screen: Screen,
    /// Bitmap for the whole window, made when something taller than the strip is drawn.
    tall: RefCell<Option<(ID2D1RenderTarget, IWICBitmap)>>,
    use_tall: Cell<bool>,
    /// The outline drawn last: an island needs it two or three times per frame.
    outline: RefCell<Option<([f32; 6], ID2D1PathGeometry)>>,
    hwnd: HWND,
    /// The part being drawn.
    part: Cell<Part>,
    px_size: Cell<(u32, u32)>,
    dpi: Cell<f32>,
    /// Changes every time the device-dependent target is recreated and differs between
    /// renderers, so cached bitmaps know whose they are.
    pub generation: Cell<u32>,
    solid: RefCell<Option<ID2D1SolidColorBrush>>,
    /// Two-stop gradient collections keyed by colour bits; creating one per draw call was
    /// the most expensive part of a frame.
    stops: RefCell<HashMap<[u32; 8], ID2D1GradientStopCollection>>,
    round_cap: Option<ID2D1StrokeStyle>,
    pub font_regular: IDWriteTextFormat,
    pub font_bold: IDWriteTextFormat,
    pub font_small: IDWriteTextFormat,
    pub font_tiny: IDWriteTextFormat,
    pub font_semibold: IDWriteTextFormat,
    pub font_lyric: IDWriteTextFormat,
    font_lyric_alt: [IDWriteTextFormat; 2],
    pub font_title: IDWriteTextFormat,
    pub font_hero: IDWriteTextFormat,
    pub font_mono: IDWriteTextFormat,
    /// Widths by (format, text): layout is the costliest call of a frame without gradients.
    widths: RefCell<HashMap<(usize, String), f32>>,
    force_gpu: bool,
}

/// Draw with the graphics card. Its driver alone costs about 100 MB of memory in the process.
pub static USE_GPU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The setting, unless `INKPILL_RENDER=gpu|cpu` overrides it (measurements).
fn on_gpu() -> bool {
    static FORCED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    FORCED
        .get_or_init(|| std::env::var("INKPILL_RENDER").ok().map(|v| v == "gpu"))
        .unwrap_or_else(|| USE_GPU.load(std::sync::atomic::Ordering::Relaxed))
}

/// One factory for all windows, so they share what Direct2D keeps per factory.
fn shared_factory() -> windows::core::Result<ID2D1Factory> {
    thread_local!(static FACTORY: std::cell::RefCell<Option<ID2D1Factory>> = const { std::cell::RefCell::new(None) });
    FACTORY.with(|f| {
        let mut f = f.borrow_mut();
        if f.is_none() {
            *f = Some(unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? });
        }
        Ok(f.clone().unwrap())
    })
}

fn next_generation() -> u32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl D2dRenderer {
    fn rt_props(dpi: f32, software: bool) -> D2D1_RENDER_TARGET_PROPERTIES {
        D2D1_RENDER_TARGET_PROPERTIES {
            r#type: if software {
                D2D1_RENDER_TARGET_TYPE_SOFTWARE
            } else {
                Default::default()
            },
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        }
    }

    fn make_target(
        factory: &ID2D1Factory,
        hwnd: HWND,
        (w, h): (u32, u32),
        dpi: f32,
        force_gpu: bool,
    ) -> windows::core::Result<(ID2D1RenderTarget, Screen)> {
        if !force_gpu && !on_gpu() {
            let strip = (STRIP * dpi / 96.0).ceil() as u32;
            let (target, bmp, _) = Self::make_bitmap(factory, w, h.min(strip), dpi)?;
            return Ok((target, Screen::Cpu(bmp)));
        }
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: w.max(1),
                height: h.max(1),
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let t = unsafe { factory.CreateHwndRenderTarget(&Self::rt_props(dpi, false), &hwnd_props)? };
        Ok((t.cast()?, Screen::Gpu(t)))
    }

    fn make_bitmap(
        factory: &ID2D1Factory,
        w: u32,
        h: u32,
        dpi: f32,
    ) -> windows::core::Result<(ID2D1RenderTarget, IWICBitmap, IWICImagingFactory)> {
        unsafe {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bmp = wic.CreateBitmap(
                w.max(1),
                h.max(1),
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let target = factory.CreateWicBitmapRenderTarget(&bmp, &Self::rt_props(dpi, true))?;
            Ok((target, bmp, wic))
        }
    }

    /// Creates a renderer bound to a window. `dpi` is the window DPI (96 = 100%);
    /// all drawing coordinates are then in DIPs.
    pub fn new(hwnd: HWND, width_px: u32, height_px: u32, dpi: f32) -> windows::core::Result<Self> {
        Self::for_window(hwnd, width_px, height_px, dpi, false)
    }

    /// Like `new`, but always on the graphics card.
    pub fn new_gpu(hwnd: HWND, width_px: u32, height_px: u32, dpi: f32) -> windows::core::Result<Self> {
        Self::for_window(hwnd, width_px, height_px, dpi, true)
    }

    fn for_window(hwnd: HWND, width_px: u32, height_px: u32, dpi: f32, gpu: bool) -> windows::core::Result<Self> {
        let factory = shared_factory()?;
        let (target, screen) = Self::make_target(&factory, hwnd, (width_px, height_px), dpi, gpu)?;
        let mut me = Self::finish(factory, target, screen, hwnd, (width_px, height_px), dpi)?;
        me.force_gpu = gpu;
        Ok(me)
    }

    /// Creates an offscreen renderer drawing into a WIC bitmap (used by `--snapshot`).
    pub fn new_offscreen(
        width_px: u32,
        height_px: u32,
        dpi: f32,
    ) -> windows::core::Result<(Self, IWICBitmap, IWICImagingFactory)> {
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let (target, bmp, wic) = Self::make_bitmap(&factory, width_px, height_px, dpi)?;
        let me = Self::finish(
            factory,
            target,
            Screen::Memory,
            HWND::default(),
            (width_px, height_px),
            dpi,
        )?;
        Ok((me, bmp, wic))
    }

    fn finish(
        factory: ID2D1Factory,
        target: ID2D1RenderTarget,
        screen: Screen,
        hwnd: HWND,
        px: (u32, u32),
        dpi: f32,
    ) -> windows::core::Result<Self> {
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let (text_family, display_family) = Self::families(&dwrite);
        let mk = |fam: &str, size: f32, weight: DWRITE_FONT_WEIGHT| {
            Self::make_font(&dwrite, fam, size, weight)
        };
        let font_regular = mk(text_family, 13.0, DWRITE_FONT_WEIGHT_NORMAL)?;
        let font_bold = mk(text_family, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let font_small = mk(text_family, 11.5, DWRITE_FONT_WEIGHT_NORMAL)?;
        let font_tiny = mk(text_family, 10.0, DWRITE_FONT_WEIGHT_NORMAL)?;
        let font_semibold = mk(text_family, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let font_lyric = mk(text_family, 14.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let font_lyric_alt = [
            mk(text_family, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            mk(text_family, 16.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
        ];
        let font_title = mk(display_family, 16.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let font_hero = mk(display_family, 30.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let font_mono = mk("Consolas", 12.5, DWRITE_FONT_WEIGHT_BOLD)?;
        let round_cap = unsafe {
            factory
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        ..Default::default()
                    },
                    None,
                )
                .ok()
        };
        unsafe { target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
        Ok(Self {
            factory,
            dwrite,
            target,
            screen,
            tall: RefCell::new(None),
            use_tall: Cell::new(false),
            outline: RefCell::new(None),
            hwnd,
            part: Cell::new((0, 0, 0, 0)),
            px_size: Cell::new(px),
            dpi: Cell::new(dpi),
            generation: Cell::new(next_generation()),
            solid: RefCell::new(None),
            stops: RefCell::new(HashMap::new()),
            round_cap,
            font_regular,
            font_bold,
            font_small,
            font_tiny,
            font_semibold,
            font_lyric,
            font_lyric_alt,
            font_title,
            font_hero,
            font_mono,
            widths: RefCell::new(HashMap::new()),
            force_gpu: false,
        })
    }

    /// (text, display) families for the user's font choice.
    fn families(dwrite: &IDWriteFactory) -> (&'static str, &'static str) {
        let alt: &[&'static str] = match crate::state::FONT.load(std::sync::atomic::Ordering::Relaxed) {
            1 => &["Bahnschrift", "Segoe UI"],
            2 => &["Georgia", "Segoe UI"],
            3 => &["Cascadia Mono", "Consolas", "Segoe UI"],
            _ => {
                return (
                    pick_family(dwrite, &["Segoe UI Variable Text", "Segoe UI"]),
                    pick_family(dwrite, &["Segoe UI Variable Display", "Segoe UI"]),
                )
            }
        };
        let f = pick_family(dwrite, alt);
        (f, f)
    }

    /// Rebuilds the text formats after the font setting changed.
    pub fn reload_fonts(&mut self) {
        let made = (|| -> windows::core::Result<()> {
            let (text, display) = Self::families(&self.dwrite);
            let dw = self.dwrite.clone();
            let mk = |fam: &str, size: f32, weight| Self::make_font(&dw, fam, size, weight);
            let (n, sb) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            self.font_regular = mk(text, 13.0, n)?;
            self.font_bold = mk(text, 13.0, sb)?;
            self.font_small = mk(text, 11.5, n)?;
            self.font_tiny = mk(text, 10.0, n)?;
            self.font_semibold = mk(text, 11.5, sb)?;
            self.font_lyric = mk(text, 14.5, sb)?;
            self.font_lyric_alt = [mk(text, 12.5, sb)?, mk(text, 16.5, sb)?];
            self.font_title = mk(display, 16.0, sb)?;
            self.font_hero = mk(display, 30.0, sb)?;
            Ok(())
        })();
        if let Err(e) = made {
            crate::log::warn(&format!("font change failed: {e}"));
        }
        self.widths.borrow_mut().clear();
    }

    /// Lyric font for the user's size setting (0 small, 1 regular, 2 large).
    pub fn lyric_font(&self) -> &IDWriteTextFormat {
        match crate::state::LYRIC_SIZE.load(std::sync::atomic::Ordering::Relaxed) {
            0 => &self.font_lyric_alt[0],
            2 => &self.font_lyric_alt[1],
            _ => &self.font_lyric,
        }
    }

    fn make_font(
        dwrite: &IDWriteFactory,
        family: &str,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
    ) -> windows::core::Result<IDWriteTextFormat> {
        unsafe {
            let fmt = dwrite.CreateTextFormat(
                &HSTRING::from(family),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                &HSTRING::from("en-US"),
            )?;
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if let Ok(sign) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = fmt.SetTrimming(&trim, &sign);
            }
            Ok(fmt)
        }
    }

    pub fn dpi(&self) -> f32 {
        self.dpi.get()
    }

    /// Resizes the window target (pixels) and updates its DPI.
    pub fn resize(&mut self, width_px: u32, height_px: u32, dpi: f32) {
        let same = self.px_size.replace((width_px, height_px)) == (width_px, height_px);
        self.dpi.set(dpi);
        unsafe { self.target.SetDpi(dpi, dpi) };
        *self.tall.borrow_mut() = None;
        match &self.screen {
            Screen::Gpu(h) => unsafe {
                let _ = h.Resize(&D2D_SIZE_U {
                    width: width_px.max(1),
                    height: height_px.max(1),
                });
            },
            Screen::Cpu(_) if !same => {
                self.recreate();
            }
            _ => {}
        }
    }

    /// Recreates the GPU target after device loss. Returns true on success.
    pub fn recreate(&mut self) -> bool {
        if matches!(self.screen, Screen::Memory) {
            return false;
        }
        match Self::make_target(&self.factory, self.hwnd, self.px_size.get(), self.dpi.get(), self.force_gpu) {
            Ok((rt, screen)) => {
                unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                self.target = rt;
                self.screen = screen;
                *self.tall.borrow_mut() = None;
                self.use_tall.set(false);
                *self.solid.borrow_mut() = None;
                self.stops.borrow_mut().clear();
                self.generation.set(next_generation());
                true
            }
            Err(_) => false,
        }
    }

    pub fn begin_draw(&self) {
        let (w, h) = self.px_size.get();
        self.begin_part((0, 0, w as i32, h as i32));
    }

    /// The target of the frame being drawn. All of them can use the same brushes and pictures.
    fn with_target<R>(&self, f: impl FnOnce(&ID2D1RenderTarget) -> R) -> R {
        match &*self.tall.borrow() {
            Some((t, _)) if self.use_tall.get() => f(t),
            _ => f(&self.target),
        }
    }

    fn rt(&self) -> ID2D1RenderTarget {
        self.with_target(Clone::clone)
    }

    /// Starts a frame that draws only this part of the window. The graphics card always draws
    /// all of it.
    pub fn begin_part(&self, px: Part) {
        let (w, h) = self.px_size.get();
        let px = (px.0.max(0), px.1.max(0), px.2.min(w as i32), px.3.min(h as i32));
        self.part.set(px);
        if self.draws_parts() {
            let strip = (STRIP * self.dpi.get() / 96.0).ceil() as i32;
            self.use_tall.set(px.3 > strip);
            let mut tall = self.tall.borrow_mut();
            if self.use_tall.get() && tall.is_none() {
                *tall = Self::make_bitmap(&self.factory, w, h, self.dpi.get()).ok().map(|(t, b, _)| {
                    unsafe { t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                    (t, b)
                });
            }
        }
        let rt = self.rt();
        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            if self.draws_parts() {
                let k = 96.0 / self.dpi.get();
                let r = D2D_RECT_F { left: px.0 as f32 * k, top: px.1 as f32 * k, right: px.2 as f32 * k, bottom: px.3 as f32 * k };
                rt.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    /// Does the processor draw? Then a frame can be a part of the window, and be `capture`d.
    pub fn draws_parts(&self) -> bool {
        matches!(self.screen, Screen::Cpu(_))
    }

    /// Lets go of the big bitmap while only the closed island is drawn.
    pub fn trim(&self) {
        if !self.use_tall.get() {
            *self.tall.borrow_mut() = None;
        }
    }

    /// Draws a part without showing it and returns its pixels, row by row (premultiplied BGRA).
    pub fn capture(&self, px: Part, draw: impl FnOnce()) -> Option<Vec<u32>> {
        self.begin_part(px);
        draw();
        self.finish_frame().ok()?;
        let (l, t, r, b) = self.part.get();
        let mut out = Vec::with_capacity(((r - l).max(0) * (b - t).max(0)) as usize);
        self.read_rows(|row| out.extend_from_slice(row)).ok()?;
        Some(out)
    }

    /// Puts `area` of `pixels`, a picture of `part`, on the window.
    pub fn show(&self, area: Part, pixels: &[u32], part: Part) {
        let stride = part.2 - part.0;
        let first = ((area.1 - part.1) * stride + area.0 - part.0).max(0) as usize;
        let last = ((area.3 - 1 - part.1) * stride + area.2 - part.0).max(0) as usize;
        if area.2 > area.0 && area.3 > area.1 && last <= pixels.len() && first < last {
            // Safe to read from the start of the first row to the end of the last.
            self.to_window(area, pixels[(area.1 - part.1) as usize * stride as usize..].as_ptr(), stride, area.0 - part.0);
        }
    }

    /// `from_x`: where in each row of `stride` pixels the area begins.
    fn to_window(&self, area: Part, rows: *const u32, stride: i32, from_x: i32) {
        let (w, h) = (area.2 - area.0, area.3 - area.1);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: stride,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = GetDC(Some(self.hwnd));
            SetDIBitsToDevice(dc, area.0, area.1, w as u32, h as u32, from_x, 0, 0, h as u32, rows as *const _, &info, DIB_RGB_COLORS);
            ReleaseDC(Some(self.hwnd), dc);
        }
    }

    /// Hands out each row of the part just drawn.
    fn read_rows(&self, mut row: impl FnMut(&[u32])) -> windows::core::Result<()> {
        let (l, t, r, b) = self.part.get();
        self.with_pixels(t, b, |bits, stride| {
            for y in 0..(b - t) as usize {
                // Inside the rows that are locked.
                row(unsafe { std::slice::from_raw_parts(bits.add(y * stride + l as usize), (r - l).max(0) as usize) });
            }
        })
    }

    /// Locks the rows `t..b` of the bitmap in use: a pointer to the first and their width.
    fn with_pixels(&self, t: i32, b: i32, f: impl FnOnce(*const u32, usize)) -> windows::core::Result<()> {
        let tall = self.tall.borrow();
        let bmp = match (&*tall, &self.screen) {
            (Some((_, bmp)), _) if self.use_tall.get() => bmp,
            (_, Screen::Cpu(bmp)) => bmp,
            _ => return Ok(()),
        };
        unsafe {
            let (mut w, mut h) = (0, 0);
            bmp.GetSize(&mut w, &mut h)?;
            let b = b.min(h as i32);
            if b <= t {
                return Ok(());
            }
            let lock = bmp.Lock(&WICRect { X: 0, Y: t, Width: w as i32, Height: b - t }, WICBitmapLockRead.0 as u32)?;
            let (mut len, mut bits) = (0u32, std::ptr::null_mut());
            lock.GetDataPointer(&mut len, &mut bits)?;
            f(bits as *const u32, lock.GetStride()? as usize / 4);
        }
        Ok(())
    }

    /// Waits for the screen's next refresh. The graphics card does that inside `end_draw`; the
    /// processor does not, and chained frames would run as fast as they can.
    pub fn pace(&self) {
        if !self.force_gpu && !on_gpu() {
            unsafe {
                let _ = windows::Win32::Graphics::Dwm::DwmFlush();
            }
        }
    }

    /// Ends the frame. Returns `Err(true)` when the target must be recreated.
    pub fn end_draw(&self) -> Result<(), bool> {
        self.finish_frame()?;
        if self.draws_parts() {
            let part = self.part.get();
            let shown = self.with_pixels(part.1, part.3, |bits, stride| {
                self.to_window(part, bits, stride as i32, part.0);
            });
            return shown.map_err(|_| false);
        }
        Ok(())
    }

    fn finish_frame(&self) -> Result<(), bool> {
        let rt = self.rt();
        unsafe {
            if self.draws_parts() {
                rt.PopAxisAlignedClip();
            }
            rt.EndDraw(None, None).map_err(|e| e.code().0 == D2DERR_RECREATE_TARGET)
        }
    }

    /// Writes a WIC bitmap to a PNG file (snapshot mode).
    pub fn save_png(
        wic: &IWICImagingFactory,
        bmp: &IWICBitmap,
        path: &str,
    ) -> windows::core::Result<()> {
        unsafe {
            let (mut w, mut h) = (0u32, 0u32);
            bmp.GetSize(&mut w, &mut h)?;
            let stream = wic.CreateStream()?;
            stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
            let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(windows::core::Error::empty)?;
            frame.Initialize(None)?;
            frame.SetSize(w, h)?;
            let mut fmt = GUID_WICPixelFormat32bppPBGRA;
            frame.SetPixelFormat(&mut fmt)?;
            frame.WriteSource(bmp, std::ptr::null())?;
            frame.Commit()?;
            enc.Commit()?;
        }
        Ok(())
    }

    /// Returns the shared solid brush recolored to `color`.
    pub fn brush(&self, color: D2D1_COLOR_F) -> windows::core::Result<ID2D1SolidColorBrush> {
        let color = crate::ui::theme::themed(color);
        let mut slot = self.solid.borrow_mut();
        if let Some(b) = slot.as_ref() {
            unsafe { b.SetColor(&color) };
            return Ok(b.clone());
        }
        let b = unsafe { self.target.CreateSolidColorBrush(&color, None)? };
        *slot = Some(b.clone());
        Ok(b)
    }

    /// Cached two-stop gradient collection for the pair of colours.
    fn stop_collection(
        &self,
        c0: D2D1_COLOR_F,
        c1: D2D1_COLOR_F,
    ) -> windows::core::Result<ID2D1GradientStopCollection> {
        let (c0, c1) = (crate::ui::theme::themed(c0), crate::ui::theme::themed(c1));
        let key = [
            c0.r.to_bits(),
            c0.g.to_bits(),
            c0.b.to_bits(),
            c0.a.to_bits(),
            c1.r.to_bits(),
            c1.g.to_bits(),
            c1.b.to_bits(),
            c1.a.to_bits(),
        ];
        let mut map = self.stops.borrow_mut();
        if let Some(c) = map.get(&key) {
            return Ok(c.clone());
        }
        if map.len() >= 384 {
            map.clear();
        }
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: c0,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: c1,
            },
        ];
        let coll = unsafe {
            self.target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?
        };
        map.insert(key, coll.clone());
        Ok(coll)
    }

    pub fn linear_gradient(
        &self,
        y0: f32,
        y1: f32,
        top: D2D1_COLOR_F,
        bottom: D2D1_COLOR_F,
    ) -> windows::core::Result<ID2D1LinearGradientBrush> {
        self.linear_gradient_xy((0.0, y0), (0.0, y1), top, bottom)
    }

    pub fn linear_gradient_xy(
        &self,
        p0: (f32, f32),
        p1: (f32, f32),
        c0: D2D1_COLOR_F,
        c1: D2D1_COLOR_F,
    ) -> windows::core::Result<ID2D1LinearGradientBrush> {
        unsafe {
            let coll = self.stop_collection(c0, c1)?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: pt(p0.0, p0.1),
                endPoint: pt(p1.0, p1.1),
            };
            self.target.CreateLinearGradientBrush(&props, None, &coll)
        }
    }

    pub fn radial_gradient(
        &self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        inner: D2D1_COLOR_F,
        outer: D2D1_COLOR_F,
    ) -> windows::core::Result<ID2D1RadialGradientBrush> {
        unsafe {
            let coll = self.stop_collection(inner, outer)?;
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: pt(cx, cy),
                gradientOriginOffset: pt(0.0, 0.0),
                radiusX: rx,
                radiusY: ry,
            };
            self.target.CreateRadialGradientBrush(&props, None, &coll)
        }
    }

    /// Soft radial glow (used for ambient album-art tint).
    pub fn fill_glow(&self, cx: f32, cy: f32, rx: f32, ry: f32, color: D2D1_COLOR_F) {
        let mut clear = color;
        clear.a = 0.0;
        if let Ok(b) = self.radial_gradient(cx, cy, rx, ry, color, clear) {
            let ell = D2D1_ELLIPSE {
                point: pt(cx, cy),
                radiusX: rx,
                radiusY: ry,
            };
            unsafe { self.rt().FillEllipse(&ell, &b) };
        }
    }

    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: D2D1_COLOR_F) {
        if let Ok(b) = self.brush(color) {
            unsafe { self.rt().FillRectangle(&rect(x, y, w, h), &b) };
        }
    }

    pub fn fill_round_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: D2D1_COLOR_F) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Ok(b) = self.brush(color) {
            let r = r.min(w * 0.5).min(h * 0.5);
            let rr = D2D1_ROUNDED_RECT {
                rect: rect(x, y, w, h),
                radiusX: r,
                radiusY: r,
            };
            unsafe { self.rt().FillRoundedRectangle(&rr, &b) };
        }
    }

    pub fn draw_round_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        color: D2D1_COLOR_F,
        stroke: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Ok(b) = self.brush(color) {
            // Inset by half the stroke so hairlines land on pixel centers.
            let i = stroke * 0.5;
            let r = r.min(w * 0.5).min(h * 0.5);
            let rr = D2D1_ROUNDED_RECT {
                rect: rect(x + i, y + i, (w - stroke).max(0.0), (h - stroke).max(0.0)),
                radiusX: (r - i).max(0.0),
                radiusY: (r - i).max(0.0),
            };
            unsafe { self.rt().DrawRoundedRectangle(&rr, &b, stroke, None) };
        }
    }

    /// Rounded rect filled with a top-to-bottom gradient.
    pub fn fill_round_rect_v(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        top: D2D1_COLOR_F,
        bottom: D2D1_COLOR_F,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Ok(b) = self.linear_gradient(y, y + h, top, bottom) {
            let r = r.min(w * 0.5).min(h * 0.5);
            let rr = D2D1_ROUNDED_RECT {
                rect: rect(x, y, w, h),
                radiusX: r,
                radiusY: r,
            };
            unsafe { self.rt().FillRoundedRectangle(&rr, &b) };
        }
    }

    /// Rounded rect filled with a diagonal (top-left to bottom-right) gradient.
    pub fn fill_round_rect_diag(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        c0: D2D1_COLOR_F,
        c1: D2D1_COLOR_F,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Ok(b) = self.linear_gradient_xy((x, y), (x + w, y + h), c0, c1) {
            let r = r.min(w * 0.5).min(h * 0.5);
            let rr = D2D1_ROUNDED_RECT {
                rect: rect(x, y, w, h),
                radiusX: r,
                radiusY: r,
            };
            unsafe { self.rt().FillRoundedRectangle(&rr, &b) };
        }
    }

    /// Hairline border whose colour fades top to bottom (a lit glass edge).
    pub fn draw_round_rect_v(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        top: D2D1_COLOR_F,
        bottom: D2D1_COLOR_F,
        stroke: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Ok(b) = self.linear_gradient(y, y + h, top, bottom) {
            let i = stroke * 0.5;
            let r = r.min(w * 0.5).min(h * 0.5);
            let rr = D2D1_ROUNDED_RECT {
                rect: rect(x + i, y + i, (w - stroke).max(0.0), (h - stroke).max(0.0)),
                radiusX: (r - i).max(0.0),
                radiusY: (r - i).max(0.0),
            };
            unsafe { self.rt().DrawRoundedRectangle(&rr, &b, stroke, None) };
        }
    }

    /// Pixel-snapped clip: adjacent strips tile without anti-aliased seams.
    pub fn push_clip_aliased(&self, x: f32, y: f32, w: f32, h: f32) {
        let r = rect(x, y, w.max(1.0), h.max(1.0));
        unsafe {
            self.rt().PushAxisAlignedClip(
                &r,
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED,
            );
        }
    }

    pub fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        let r = rect(x, y, w.max(1.0), h.max(1.0));
        unsafe {
            self.rt()
                .PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn pop_clip(&self) {
        unsafe { self.rt().PopAxisAlignedClip() };
    }

    /// Pushes a layer that fades everything drawn until `pop_layer`.
    pub fn push_opacity(&self, opacity: f32) -> bool {
        if opacity >= 0.999 {
            return false;
        }
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F {
                left: -1.0e6,
                top: -1.0e6,
                right: 1.0e6,
                bottom: 1.0e6,
            },
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: opacity.clamp(0.0, 1.0),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
            ..Default::default()
        };
        unsafe { self.rt().PushLayer(&params, None) };
        true
    }

    pub fn pop_layer(&self) {
        unsafe { self.rt().PopLayer() };
    }

    /// Translates subsequent drawing (used for slide-in content transitions).
    /// Uniform scale about (cx, cy); reset with `set_offset(0.0, 0.0)`.
    pub fn set_scale_around(&self, s: f32, cx: f32, cy: f32) {
        let m = Matrix3x2 {
            M11: s,
            M12: 0.0,
            M21: 0.0,
            M22: s,
            M31: cx * (1.0 - s),
            M32: cy * (1.0 - s),
        };
        unsafe { self.rt().SetTransform(&m) };
    }

    pub fn set_offset(&self, dx: f32, dy: f32) {
        unsafe {
            self.rt().SetTransform(&Matrix3x2::translation(dx, dy));
        }
    }

    /// Builds the top-edge outline: inverted "ears" at the top corners
    /// flowing into rounded bottom corners.
    fn top_edge_path(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        bottom_r: f32,
        ear_r: f32,
    ) -> Option<ID2D1PathGeometry> {
        let key = [x, y, w, h, bottom_r, ear_r];
        if let Some((k, path)) = &*self.outline.borrow() {
            if *k == key {
                return Some(path.clone());
            }
        }
        let path: ID2D1PathGeometry = unsafe { self.factory.CreatePathGeometry() }.ok()?;
        let sink = unsafe { path.Open() }.ok()?;
        let ear = ear_r.min(h * 0.45).max(2.0);
        let br = bottom_r.min(w * 0.45).min(h * 0.9).max(2.0);
        // Circular-ish corners: cubic control offset for a quarter circle.
        let k = 0.5523;
        unsafe {
            sink.BeginFigure(pt(x - ear, y), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(x - ear + ear * k, y),
                point2: pt(x, y + ear - ear * k),
                point3: pt(x, y + ear),
            });
            sink.AddLine(pt(x, y + h - br));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(x, y + h - br + br * k),
                point2: pt(x + br - br * k, y + h),
                point3: pt(x + br, y + h),
            });
            sink.AddLine(pt(x + w - br, y + h));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(x + w - br + br * k, y + h),
                point2: pt(x + w, y + h - br + br * k),
                point3: pt(x + w, y + h - br),
            });
            sink.AddLine(pt(x + w, y + ear));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(x + w, y + ear - ear * k),
                point2: pt(x + w + ear - ear * k, y),
                point3: pt(x + w + ear, y),
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
        }
        *self.outline.borrow_mut() = Some((key, path.clone()));
        Some(path)
    }

    /// Radial glow painted only inside a rounded rectangle (pill style counterpart of `glow_in_edge`).
    pub fn glow_in_round_rect(
        &self,
        rr: (f32, f32, f32, f32, f32),
        glow: (f32, f32, f32, f32),
        color: D2D1_COLOR_F,
    ) {
        let (x, y, w, h, r) = rr;
        let mut clear = color;
        clear.a = 0.0;
        if let Ok(b) = self.radial_gradient(glow.0, glow.1, glow.2, glow.3, color, clear) {
            let shape = D2D1_ROUNDED_RECT {
                rect: rect(x, y, w, h),
                radiusX: r,
                radiusY: r,
            };
            unsafe { self.rt().FillRoundedRectangle(&shape, &b) };
        }
    }

    /// Radial glow painted only inside the top-edge outline (so it never bleeds past the rounded corners).
    pub fn glow_in_edge(
        &self,
        outline: (f32, f32, f32, f32, f32, f32),
        glow: (f32, f32, f32, f32),
        color: D2D1_COLOR_F,
    ) {
        let (x, y, w, h, bottom_r, ear_r) = outline;
        let Some(path) = self.top_edge_path(x, y, w, h, bottom_r, ear_r) else {
            return;
        };
        let mut clear = color;
        clear.a = 0.0;
        if let Ok(b) = self.radial_gradient(glow.0, glow.1, glow.2, glow.3, color, clear) {
            unsafe { self.rt().FillGeometry(&path, &b, None) };
        }
    }

    /// Draws a top-edge attached island with inverted-ear top corners and smooth rounded bottom corners.
    pub fn draw_top_edge_island(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        bottom_r: f32,
        ear_r: f32,
        top_col: D2D1_COLOR_F,
        bot_col: D2D1_COLOR_F,
        border_col: D2D1_COLOR_F,
    ) {
        let Some(path) = self.top_edge_path(x, y, w, h, bottom_r, ear_r) else {
            return;
        };
        unsafe {
            if let Ok(grad) = self.linear_gradient(y, y + h, top_col, bot_col) {
                self.rt().FillGeometry(&path, &grad, None);
            }
            if border_col.a > 0.0 {
                if let Ok(b) = self.brush(border_col) {
                    self.rt().DrawGeometry(&path, &b, 1.0, None);
                }
            }
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F) {
        if let Ok(b) = self.brush(color) {
            let ell = D2D1_ELLIPSE {
                point: pt(cx, cy),
                radiusX: r,
                radiusY: r,
            };
            unsafe { self.rt().FillEllipse(&ell, &b) };
        }
    }

    pub fn draw_circle(&self, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F, stroke: f32) {
        if let Ok(b) = self.brush(color) {
            let ell = D2D1_ELLIPSE {
                point: pt(cx, cy),
                radiusX: r,
                radiusY: r,
            };
            unsafe { self.rt().DrawEllipse(&ell, &b, stroke, None) };
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: D2D1_COLOR_F, stroke: f32) {
        if let Ok(b) = self.brush(color) {
            unsafe {
                self.rt()
                    .DrawLine(pt(x1, y1), pt(x2, y2), &b, stroke, self.round_cap.as_ref());
            }
        }
    }

    pub fn draw_arc_ring(
        &self,
        cx: f32,
        cy: f32,
        r: f32,
        start_deg: f32,
        sweep_deg: f32,
        color: D2D1_COLOR_F,
        stroke: f32,
    ) {
        let sweep = sweep_deg.clamp(0.0, 360.0);
        if sweep < 0.5 || r <= 0.5 {
            return;
        }
        if sweep >= 359.5 {
            self.draw_circle(cx, cy, r, color, stroke);
            return;
        }
        let Ok(path): windows::core::Result<ID2D1PathGeometry> =
            (unsafe { self.factory.CreatePathGeometry() })
        else {
            return;
        };
        let Ok(sink) = (unsafe { path.Open() }) else {
            return;
        };
        let a0 = start_deg.to_radians();
        let a1 = (start_deg + sweep).to_radians();
        let p0 = pt(cx + r * a0.cos(), cy + r * a0.sin());
        let p1 = pt(cx + r * a1.cos(), cy + r * a1.sin());
        let arc_size = if sweep > 180.0 {
            D2D1_ARC_SIZE_LARGE
        } else {
            D2D1_ARC_SIZE_SMALL
        };
        unsafe {
            sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p1,
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: arc_size,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            if let Ok(b) = self.brush(color) {
                self.rt()
                    .DrawGeometry(&path, &b, stroke, self.round_cap.as_ref());
            }
        }
    }

    pub fn fill_triangle(
        &self,
        p1: (f32, f32),
        p2: (f32, f32),
        p3: (f32, f32),
        color: D2D1_COLOR_F,
    ) {
        let Ok(path): windows::core::Result<ID2D1PathGeometry> =
            (unsafe { self.factory.CreatePathGeometry() })
        else {
            return;
        };
        let Ok(sink) = (unsafe { path.Open() }) else {
            return;
        };
        unsafe {
            sink.BeginFigure(pt(p1.0, p1.1), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(p2.0, p2.1));
            sink.AddLine(pt(p3.0, p3.1));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            if let Ok(b) = self.brush(color) {
                self.rt().FillGeometry(&path, &b, None);
            }
        }
    }

    pub fn draw_polyline(&self, pts: &[(f32, f32)], color: D2D1_COLOR_F, stroke: f32) {
        if pts.len() < 2 {
            return;
        }
        let Ok(path): windows::core::Result<ID2D1PathGeometry> =
            (unsafe { self.factory.CreatePathGeometry() })
        else {
            return;
        };
        let Ok(sink) = (unsafe { path.Open() }) else {
            return;
        };
        unsafe {
            sink.BeginFigure(pt(pts[0].0, pts[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
            for &(x, y) in &pts[1..] {
                sink.AddLine(pt(x, y));
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            if let Ok(b) = self.brush(color) {
                self.rt()
                    .DrawGeometry(&path, &b, stroke, self.round_cap.as_ref());
            }
        }
    }

    /// align: 0 = left, 1 = center, 2 = right. Overflowing text is trimmed with an ellipsis.
    pub fn draw_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: D2D1_COLOR_F,
        fmt: &IDWriteTextFormat,
        align: u8,
    ) {
        self.draw_as_is(crate::i18n::tr(text), x, y, w, h, color, fmt, align);
    }

    /// Text that is not ours to translate, word for word.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_as_is(&self, text: &str, x: f32, y: f32, w: f32, h: f32, color: D2D1_COLOR_F, fmt: &IDWriteTextFormat, align: u8) {
        if text.is_empty() || w <= 1.0 {
            return;
        }
        let Ok(b) = self.brush(crate::ui::theme::text_color(color)) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let _ = fmt.SetTextAlignment(match align {
                1 => DWRITE_TEXT_ALIGNMENT_CENTER,
                2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            });
            self.rt().DrawText(
                &wide,
                fmt,
                &rect(x, y, w, h.max(1.0)),
                &b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Measures the natural (untrimmed) width of a single line of text in DIPs.
    pub fn measure_text(&self, text: &str, fmt: &IDWriteTextFormat) -> f32 {
        let text = crate::i18n::tr(text);
        if text.is_empty() {
            return 0.0;
        }
        let key = (fmt.as_raw() as usize, text.to_string());
        if let Some(w) = self.widths.borrow().get(&key) {
            return *w;
        }
        let w = self.measure_uncached(text, fmt);
        let mut map = self.widths.borrow_mut();
        if map.len() >= 512 {
            map.clear();
        }
        map.insert(key, w);
        w
    }

    fn measure_uncached(&self, text: &str, fmt: &IDWriteTextFormat) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide, fmt, 10_000.0, 100.0) else {
                return 0.0;
            };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                m.widthIncludingTrailingWhitespace
            } else {
                0.0
            }
        }
    }

    /// Creates a device bitmap from premultiplied BGRA pixels.
    pub fn create_bitmap(&self, w: u32, h: u32, bgra: &[u8]) -> Option<ID2D1Bitmap> {
        if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
            return None;
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        unsafe {
            self.target
                .CreateBitmap(
                    D2D_SIZE_U {
                        width: w,
                        height: h,
                    },
                    Some(bgra.as_ptr() as *const _),
                    w * 4,
                    &props,
                )
                .ok()
        }
    }

    /// Draws a bitmap scaled to fill (center-crop) a rounded rectangle.
    pub fn draw_bitmap_rounded(
        &self,
        bmp: &ID2D1Bitmap,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        opacity: f32,
    ) {
        unsafe {
            let size = bmp.GetSize();
            if size.width <= 0.0 || size.height <= 0.0 {
                return;
            }
            let scale = (w / size.width).max(h / size.height);
            let ox = x + (w - size.width * scale) * 0.5;
            let oy = y + (h - size.height * scale) * 0.5;
            let props = D2D1_BITMAP_BRUSH_PROPERTIES {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            };
            let Ok(brush) = self.target.CreateBitmapBrush(bmp, Some(&props), None) else {
                return;
            };
            brush.SetTransform(&Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: ox,
                M32: oy,
            });
            brush.SetOpacity(opacity.clamp(0.0, 1.0));
            let rr = D2D1_ROUNDED_RECT {
                rect: rect(x, y, w, h),
                radiusX: r,
                radiusY: r,
            };
            self.rt().FillRoundedRectangle(&rr, &brush);
        }
    }
}
