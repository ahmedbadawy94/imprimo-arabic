//! Fast preview (the same idea as the Python preview.py): every source page is rendered
//! once by pdfium into a bitmap and cached; sheets are composed from those bitmaps with
//! affine transforms (tiny-skia). Only the marks (crop marks, targets, slug, guides) are
//! rendered as a small PDF per sheet. Changing settings never decodes the images again.
//!
//! All pdfium work happens in one worker thread; the UI sends requests and gets images
//! back. Only the newest request is rendered (older ones are dropped).

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use imprimo_core::analyze::PageInfo;
use imprimo_core::geom::{chain, compose, map_rect, translate, Matrix, Rect};
use imprimo_core::plan::{bleed_patches, Plan, Side};
use imprimo_core::render::{render_sources, PageMap, RenderOptions};
use imprimo_core::Settings;
use pdfium_render::prelude::*;
use tiny_skia::{FilterQuality, Paint, Pattern, Pixmap, PixmapPaint, SpreadMode, Transform};

const LEVELS: [f64; 9] = [0.25, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0]; // pixels per point
const MAX_SIDE: f64 = 8000.0;
const BUDGET: usize = 700 << 20;

/// One PDF drawn in the preview: the print or a layer.
#[derive(Clone)]
pub struct PreviewSource {
    pub path: PathBuf,
    pub infos: Arc<Vec<PageInfo>>,
    pub map: PageMap,
    pub opacity: f32,
    pub fill: (String, f64), // generated bleed: (method, bleed in pt)
}

impl PreviewSource {
    fn page_for(&self, i: usize) -> Option<usize> {
        match self.map {
            PageMap::Same => Some(i),
            PageMap::Upto => (i < self.infos.len()).then_some(i),
            PageMap::First => (!self.infos.is_empty()).then_some(0),
        }
    }
}

#[derive(Clone)]
pub struct Frame {
    pub plan: Arc<Plan>,
    pub settings: Settings,
    pub sources: Vec<PreviewSource>,
    pub guides: bool,
    pub filename: String,
}

pub enum Request {
    /// One side at the given view: device px size, sheet→device matrix (y down).
    Sheet { frame: Frame, side: usize, w: u32, h: u32, s2w: Matrix, bg: [u8; 3], token: u64 },
    /// Thumbnails of all sides (each fitted into `size` px).
    Overview { frame: Frame, size: u32, token: u64 },
    /// Forget the cached bitmaps (a file was closed or replaced).
    Clear,
}

pub enum Reply {
    Sheet { img: Pixmap, token: u64 },
    Thumb { index: usize, img: Pixmap, token: u64 },
    Error(String),
}

pub struct Preview {
    tx: Sender<Request>,
}

impl Preview {
    pub fn start(on_reply: impl Fn(Reply) + Send + 'static) -> Result<Preview, String> {
        let lib = load_pdfium()?;
        let (tx, rx) = channel::<Request>();
        std::thread::Builder::new()
            .name("preview".into())
            .spawn(move || worker(lib, rx, on_reply))
            .map_err(|e| e.to_string())?;
        Ok(Preview { tx })
    }

    pub fn send(&self, r: Request) {
        let _ = self.tx.send(r);
    }
}

/// pdfium next to the executable (app bundle / zip), in vendor/ (development) or system-wide.
fn load_pdfium() -> Result<Box<dyn PdfiumLibraryBindings>, String> {
    let name = Pdfium::pdfium_platform_library_name();
    let mut dirs: Vec<PathBuf> = vec![];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.to_path_buf());
            dirs.push(d.join("lib"));
            dirs.push(d.join("../Frameworks")); // macOS .app
        }
    }
    let plat = if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") { "mac-arm64" } else { "mac-x64" }
    } else if cfg!(windows) {
        "win-x64"
    } else {
        "linux-x64"
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium").join(plat);
    dirs.push(root.join("lib"));
    dirs.push(root.join("bin"));
    for d in &dirs {
        let p = d.join(&name);
        if p.exists() {
            return Pdfium::bind_to_library(&p).map_err(|e| format!("pdfium {}: {e}", p.display()));
        }
    }
    Pdfium::bind_to_system_library().map_err(|e| format!("pdfium not found ({e})"))
}

struct Doc {
    handle: FPDF_DOCUMENT,
    _bytes: Option<Vec<u8>>,
}

struct Raster {
    img: Arc<Pixmap>,
    media: Rect,
}

struct Worker {
    b: Box<dyn PdfiumLibraryBindings>,
    docs: HashMap<PathBuf, Doc>,
    cache: Vec<((PathBuf, usize, u32), Raster)>, // LRU: oldest first; level as ‰
    size: usize,
}

fn worker(b: Box<dyn PdfiumLibraryBindings>, rx: Receiver<Request>, on_reply: impl Fn(Reply)) {
    unsafe { b.FPDF_InitLibrary() };
    let mut w = Worker { b, docs: HashMap::new(), cache: vec![], size: 0 };
    while let Ok(first) = rx.recv() {
        // only the newest request of each kind counts
        let mut sheet = None;
        let mut overview = None;
        let mut clear = false;
        for r in std::iter::once(first).chain(rx.try_iter()) {
            match r {
                Request::Clear => {
                    clear = true;
                }
                r @ Request::Sheet { .. } => sheet = Some(r),
                r @ Request::Overview { .. } => overview = Some(r),
            }
        }
        if clear {
            w.clear();
        }
        if let Some(Request::Sheet { frame, side, w: pw, h: ph, s2w, bg, token }) = sheet {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| w.sheet(&frame, side, pw, ph, &s2w, bg)));
            match res {
                Ok(Ok(img)) => on_reply(Reply::Sheet { img, token }),
                Ok(Err(e)) => on_reply(Reply::Error(e)),
                Err(_) => on_reply(Reply::Error("preview crashed".into())),
            }
        }
        if let Some(Request::Overview { frame, size, token }) = overview {
            for i in 0..frame.plan.sides.len() {
                // a newer request waits: stop drawing old thumbnails
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| w.thumb(&frame, i, size)));
                if let Ok(Ok(img)) = res {
                    on_reply(Reply::Thumb { index: i, img, token });
                }
            }
        }
    }
}

impl Worker {
    fn clear(&mut self) {
        for (_, d) in self.docs.drain() {
            unsafe { self.b.FPDF_CloseDocument(d.handle) };
        }
        self.cache.clear();
        self.size = 0;
    }

    fn doc(&mut self, path: &Path) -> Result<FPDF_DOCUMENT, String> {
        if let Some(d) = self.docs.get(path) {
            return Ok(d.handle);
        }
        let h = unsafe { self.b.FPDF_LoadDocument(&path.to_string_lossy(), None) };
        if h.is_null() {
            return Err(format!("pdfium: cannot open {}", path.display()));
        }
        self.docs.insert(path.to_path_buf(), Doc { handle: h, _bytes: None });
        Ok(h)
    }

    fn level_for(ppt: f64, media: &Rect) -> f64 {
        let (w, h) = (media[2] - media[0], media[3] - media[1]);
        let cap = MAX_SIDE / w.max(h).max(1.0);
        for lv in LEVELS {
            if lv >= ppt * 0.95 {
                return lv.min(cap);
            }
        }
        LEVELS[LEVELS.len() - 1].min(cap)
    }

    fn raster(&mut self, path: &Path, page: usize, level: f64) -> Result<(Arc<Pixmap>, Rect), String> {
        let key = (path.to_path_buf(), page, (level * 1000.0).round() as u32);
        if let Some(pos) = self.cache.iter().position(|(k, _)| *k == key) {
            let item = self.cache.remove(pos);
            let out = (item.1.img.clone(), item.1.media);
            self.cache.push(item);
            return Ok(out);
        }
        let doc = self.doc(path)?;
        let b = &self.b;
        let (pix, media) = unsafe {
            let pg = b.FPDF_LoadPage(doc, page as i32);
            if pg.is_null() {
                return Err(format!("pdfium: page {}", page + 1));
            }
            b.FPDFPage_SetRotation(pg, 0); // raw orientation – the rotation is in our matrix
            let (mut l, mut bt, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
            b.FPDFPage_GetMediaBox(pg, &mut l, &mut bt, &mut r, &mut t);
            let media = [l.min(r) as f64, bt.min(t) as f64, l.max(r) as f64, bt.max(t) as f64];
            b.FPDFPage_SetCropBox(pg, media[0] as f32, media[1] as f32, media[2] as f32, media[3] as f32);
            let w = ((media[2] - media[0]) * level).ceil().max(1.0) as u32;
            let h = ((media[3] - media[1]) * level).ceil().max(1.0) as u32;
            let pix = render_page(b.as_ref(), pg, w, h, &[level, 0.0, 0.0, level, 0.0, 0.0]);
            b.FPDF_ClosePage(pg);
            (pix, media)
        };
        let pix = Arc::new(pix.ok_or("pdfium: bitmap")?);
        self.size += pix.data().len();
        self.cache.push((key, Raster { img: pix.clone(), media }));
        while self.size > BUDGET && self.cache.len() > 1 {
            let (_, old) = self.cache.remove(0);
            self.size -= old.img.data().len();
        }
        Ok((pix, media))
    }

    /// The side composed into a w × h pixmap; s2w maps sheet points to device pixels.
    fn compose_side(&mut self, frame: &Frame, side: &Side, pix: &mut Pixmap, s2w: &Matrix) -> Result<(), String> {
        let bleed = imprimo_core::geom::mm(frame.settings.bleed.max(0.0));
        for src in &frame.sources {
            for it in &side.items {
                let Some(page) = it.page else { continue };
                let Some(pi) = src.page_for(page) else { continue };
                let Some(info) = src.infos.get(pi) else { continue };
                let c = translate((it.w - info.vis_w) / 2.0, (it.h - info.vis_h) / 2.0);
                let r2w = chain(&[info.r, c, it.matrix, *s2w]);
                let ppt = r2w[0].hypot(r2w[1]);
                let level = Self::level_for(ppt, &info.media);
                let (img, media) = self.raster(&src.path, info.pdf_page, level)?;
                let i2r: Matrix = [1.0 / level, 0.0, 0.0, -1.0 / level, media[0], media[3]];
                let ca = map_rect(s2w, &it.clip);
                let v2w = chain(&[c, it.matrix, *s2w]);
                let _ = bleed;
                for (m, strip) in bleed_patches(info, src.fill.1, &src.fill.0) {
                    let pw = compose(&chain(&[info.r, m]), &v2w);
                    draw(pix, &img, &i2r, &pw, src.opacity, &[ca, map_rect(&v2w, &strip), map_rect(&pw, &info.limit)]);
                }
                draw(pix, &img, &i2r, &r2w, src.opacity, &[ca, map_rect(&r2w, &info.limit)]);
            }
        }
        Ok(())
    }

    /// Marks, slug and guides of one side, rendered by pdfium over the pages.
    fn overlay(&mut self, frame: &Frame, side: usize, pix: &mut Pixmap, s2w: &Matrix) -> Result<(), String> {
        let opts = RenderOptions {
            side_indices: Some(vec![side]),
            guides: frame.guides,
            filename: frame.filename.clone(),
            ..Default::default()
        };
        let mut r = render_sources(&[], &frame.plan, &frame.settings, &opts)?;
        let mut bytes = vec![];
        r.doc.save_to(&mut bytes).map_err(|e| e.to_string())?;
        let b = &self.b;
        unsafe {
            let doc = b.FPDF_LoadMemDocument64(&bytes, None);
            if doc.is_null() {
                return Err("pdfium: overlay".into());
            }
            let pg = b.FPDF_LoadPage(doc, 0);
            if !pg.is_null() {
                // pdfium's page space is y-down from the top of the sheet: undo that flip
                let sh = frame.plan.sheet_h;
                let m = compose(&[1.0, 0.0, 0.0, -1.0, 0.0, sh], s2w);
                if let Some(ov) = render_page(b.as_ref(), pg, pix.width(), pix.height(), &m) {
                    pix.draw_pixmap(0, 0, ov.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
                }
                b.FPDF_ClosePage(pg);
            }
            b.FPDF_CloseDocument(doc);
        }
        Ok(())
    }

    fn sheet(&mut self, frame: &Frame, side: usize, w: u32, h: u32, s2w: &Matrix, bg: [u8; 3]) -> Result<Pixmap, String> {
        let mut pix = Pixmap::new(w.max(1), h.max(1)).ok_or("pixmap")?;
        pix.fill(tiny_skia::Color::from_rgba8(bg[0], bg[1], bg[2], 255));
        let plan = frame.plan.clone();
        let sd = plan.sides.get(side).ok_or("side")?;
        paper(&mut pix, s2w, plan.sheet_w, plan.sheet_h);
        self.compose_side(frame, sd, &mut pix, s2w)?;
        self.overlay(frame, side, &mut pix, s2w)?;
        Ok(pix)
    }

    fn thumb(&mut self, frame: &Frame, side: usize, size: u32) -> Result<Pixmap, String> {
        let plan = frame.plan.clone();
        let (sw, sh) = (plan.sheet_w, plan.sheet_h);
        let k = size as f64 / sw.max(sh);
        let (w, h) = ((sw * k).round().max(1.0) as u32, (sh * k).round().max(1.0) as u32);
        let s2w: Matrix = [k, 0.0, 0.0, -k, 0.0, sh * k];
        let mut pix = Pixmap::new(w, h).ok_or("pixmap")?;
        pix.fill(tiny_skia::Color::WHITE);
        let sd = plan.sides.get(side).ok_or("side")?;
        self.compose_side(frame, sd, &mut pix, &s2w)?;
        self.overlay(frame, side, &mut pix, &s2w)?;
        Ok(pix)
    }
}

/// White sheet with a soft shadow.
fn paper(pix: &mut Pixmap, s2w: &Matrix, sw: f64, sh: f64) {
    let r = map_rect(s2w, &[0.0, 0.0, sw, sh]);
    let mut paint = Paint::default();
    for (i, a) in [(3.0, 30u8), (2.0, 40), (1.0, 50)] {
        paint.set_color_rgba8(0, 0, 0, a);
        if let Some(rr) = tiny_skia::Rect::from_ltrb((r[0] + i) as f32, (r[1] + i) as f32, (r[2] + i) as f32, (r[3] + i) as f32) {
            pix.fill_rect(rr, &paint, Transform::identity(), None);
        }
    }
    paint.set_color_rgba8(255, 255, 255, 255);
    if let Some(rr) = tiny_skia::Rect::from_ltrb(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32) {
        pix.fill_rect(rr, &paint, Transform::identity(), None);
    }
}

/// Draws a page bitmap with the image → device transform, clipped to all `rects`.
fn draw(pix: &mut Pixmap, img: &Pixmap, i2r: &Matrix, r2w: &Matrix, opacity: f32, rects: &[Rect]) {
    let x0 = rects.iter().map(|r| r[0]).fold(f64::NEG_INFINITY, f64::max).max(0.0);
    let y0 = rects.iter().map(|r| r[1]).fold(f64::NEG_INFINITY, f64::max).max(0.0);
    let x1 = rects.iter().map(|r| r[2]).fold(f64::INFINITY, f64::min).min(pix.width() as f64);
    let y1 = rects.iter().map(|r| r[3]).fold(f64::INFINITY, f64::min).min(pix.height() as f64);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let m = compose(i2r, r2w);
    let ts = Transform::from_row(m[0] as f32, m[1] as f32, m[2] as f32, m[3] as f32, m[4] as f32, m[5] as f32);
    let paint = Paint {
        shader: Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, opacity, ts),
        anti_alias: false,
        ..Default::default()
    };
    if let Some(r) = tiny_skia::Rect::from_ltrb(x0 as f32, y0 as f32, x1 as f32, y1 as f32) {
        pix.fill_rect(r, &paint, Transform::identity(), None);
    }
}

/// Render a pdfium page into a premultiplied RGBA pixmap with a transparent background.
/// `m` maps pdfium page space (pt, y down from the top of the crop box) to pixels.
unsafe fn render_page(b: &dyn PdfiumLibraryBindings, pg: FPDF_PAGE, w: u32, h: u32, m: &Matrix) -> Option<Pixmap> {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let bm = unsafe { b.FPDFBitmap_CreateEx(w as i32, h as i32, 4 /* BGRA */, buf.as_mut_ptr() as *mut c_void, (w * 4) as i32) };
    if bm.is_null() {
        return None;
    }
    let fm = FS_MATRIX { a: m[0] as f32, b: m[1] as f32, c: m[2] as f32, d: m[3] as f32, e: m[4] as f32, f: m[5] as f32 };
    let clip = FS_RECTF { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
    // FPDF_ANNOT | FPDF_REVERSE_BYTE_ORDER (RGBA)
    unsafe {
        b.FPDF_RenderPageBitmapWithMatrix(bm, pg, &fm, &clip, 0x01 | 0x10);
        b.FPDFBitmap_Destroy(bm);
    }
    // pdfium writes straight (not premultiplied) alpha; tiny-skia wants premultiplied
    for px in buf.chunks_exact_mut(4) {
        let a = px[3] as u16;
        if a < 255 {
            px[0] = ((px[0] as u16 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u16 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u16 * a + 127) / 255) as u8;
        }
    }
    Pixmap::from_vec(buf, tiny_skia::IntSize::from_wh(w, h)?)
}
