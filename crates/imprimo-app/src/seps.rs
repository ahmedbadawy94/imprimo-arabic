//! Separations preview with MuPDF: a sheet side rendered into CMYK + spot plates (with
//! overprint), shown as a composite or a single plate, with the total ink coverage.
//! PDFium stays the renderer of the normal preview; MuPDF runs only in this mode.

use std::ffi::{c_char, CStr};
use std::ptr;

use mupdf_sys::*;

/// The plates of one render: interleaved samples, `n` per pixel (C, M, Y, K, spots…).
pub struct Plates {
    pub w: u32,
    pub h: u32,
    pub n: usize,
    pub names: Vec<String>,
    pub rgb: Vec<[f32; 3]>, // how each plate looks on screen (0..1)
    pub data: Vec<u8>,
}

impl Plates {
    /// Values (0..100 %) of all plates at a device pixel.
    pub fn at(&self, x: u32, y: u32) -> Option<Vec<f32>> {
        if x >= self.w || y >= self.h {
            return None;
        }
        let i = (y as usize * self.w as usize + x as usize) * self.n;
        Some(self.data[i..i + self.n].iter().map(|v| *v as f32 / 2.55).collect())
    }
}

pub struct Mupdf {
    ctx: *mut fz_context,
}

unsafe impl Send for Mupdf {}

const PROCESS: [(&str, [f32; 3]); 4] =
    [("Cyan", [0.0, 0.68, 0.94]), ("Magenta", [0.93, 0.0, 0.55]), ("Yellow", [1.0, 0.95, 0.0]), ("Black", [0.14, 0.12, 0.13])];

fn take_err(err: *mut mupdf_error_t) -> Option<String> {
    if err.is_null() {
        return None;
    }
    // SAFETY: an error from the wrapper, freed here
    unsafe {
        let msg = if (*err).message.is_null() { "MuPDF".to_string() } else { CStr::from_ptr((*err).message).to_string_lossy().into_owned() };
        mupdf_drop_error(err);
        Some(msg)
    }
}

impl Mupdf {
    pub fn new() -> Option<Mupdf> {
        // SAFETY: a new context with locks and the document handlers (used on one thread)
        let ctx = unsafe { mupdf_new_base_context() };
        (!ctx.is_null()).then_some(Mupdf { ctx })
    }

    /// Renders page 1 of `pdf` with `ctm` (page space, y down → device pixels) into a
    /// `w` × `h` pixmap of all plates.
    pub fn render(&self, pdf: &[u8], ctm: [f64; 6], w: u32, h: u32) -> Result<Plates, String> {
        let ctx = self.ctx;
        let mut err: *mut mupdf_error_t = ptr::null_mut();
        // SAFETY: every MuPDF object made here is dropped before returning; calls that can
        // throw on bad input go through the wrapper (fz_try), the rest only throw on
        // out-of-memory
        unsafe {
            let buf = fz_new_buffer_from_copied_data(ctx, pdf.as_ptr(), pdf.len());
            let doc = mupdf_open_document_from_bytes(ctx, buf, c"application/pdf".as_ptr() as *const c_char, &mut err);
            fz_drop_buffer(ctx, buf);
            if let Some(e) = take_err(err) {
                return Err(e);
            }
            let page = mupdf_load_page(ctx, doc, 0, &mut err);
            if let Some(e) = take_err(err) {
                fz_drop_document(ctx, doc);
                return Err(e);
            }
            let seps = mupdf_page_separations(ctx, page, &mut err);
            let _ = take_err(err);
            err = ptr::null_mut();
            let mut names: Vec<String> = PROCESS.iter().map(|p| p.0.to_string()).collect();
            let mut rgb: Vec<[f32; 3]> = PROCESS.iter().map(|p| p.1).collect();
            if !seps.is_null() {
                for i in 0..fz_count_separations(ctx, seps) {
                    fz_set_separation_behavior(ctx, seps, i, FZ_SEPARATION_SPOT);
                    let nm = fz_separation_name(ctx, seps, i);
                    names.push(if nm.is_null() { format!("Spot {}", i + 1) } else { CStr::from_ptr(nm).to_string_lossy().into_owned() });
                    let mut c = [0f32; 3];
                    fz_separation_equivalent(ctx, seps, i, fz_device_rgb(ctx), c.as_mut_ptr(), ptr::null_mut(), fz_default_color_params);
                    rgb.push(c);
                }
            }
            let bbox = fz_irect { x0: 0, y0: 0, x1: w as i32, y1: h as i32 };
            let pix = fz_new_pixmap_with_bbox(ctx, fz_device_cmyk(ctx), bbox, seps, 0);
            fz_clear_pixmap(ctx, pix);
            let dev = mupdf_new_draw_device(ctx, pix, bbox, &mut err);
            let mut res = Err("MuPDF".to_string());
            if let Some(e) = take_err(err) {
                res = Err(e);
            } else {
                err = ptr::null_mut();
                let m = fz_matrix { a: ctm[0] as f32, b: ctm[1] as f32, c: ctm[2] as f32, d: ctm[3] as f32, e: ctm[4] as f32, f: ctm[5] as f32 };
                mupdf_run_page(ctx, page, dev, m, ptr::null_mut(), &mut err);
                fz_close_device(ctx, dev);
                fz_drop_device(ctx, dev);
                if let Some(e) = take_err(err) {
                    res = Err(e);
                } else {
                    let n = fz_pixmap_components(ctx, pix) as usize;
                    let stride = fz_pixmap_stride(ctx, pix) as usize;
                    let samples = fz_pixmap_samples(ctx, pix);
                    let mut data = Vec::with_capacity(w as usize * h as usize * n);
                    for y in 0..h as usize {
                        let row = std::slice::from_raw_parts(samples.add(y * stride), w as usize * n);
                        data.extend_from_slice(row);
                    }
                    names.truncate(n);
                    rgb.truncate(n);
                    res = Ok(Plates { w, h, n, names, rgb, data });
                }
            }
            fz_drop_pixmap(ctx, pix);
            if !seps.is_null() {
                fz_drop_separations(ctx, seps);
            }
            fz_drop_page(ctx, page);
            fz_drop_document(ctx, doc);
            res
        }
    }
}

impl Drop for Mupdf {
    fn drop(&mut self) {
        // SAFETY: the context made in new()
        unsafe { mupdf_drop_base_context(self.ctx) }
    }
}

/// What the separations view shows.
#[derive(Clone, Debug, Default)]
pub struct SepView {
    pub hidden: Vec<String>,  // plates switched off (by name)
    pub single: Option<String>, // one plate in gray
    pub tac: f32,             // hatch above this total (%), 0 = off
}

/// The screen picture: plates multiplied like inks on white paper.
pub fn compose(p: &Plates, v: &SepView) -> tiny_skia::Pixmap {
    let mut out = tiny_skia::Pixmap::new(p.w.max(1), p.h.max(1)).expect("pixmap");
    let shown: Vec<bool> = p.names.iter().map(|n| !v.hidden.contains(n)).collect();
    let single = v.single.as_ref().and_then(|s| p.names.iter().position(|n| n == s));
    let px = out.data_mut();
    for y in 0..p.h as usize {
        for x in 0..p.w as usize {
            let i = (y * p.w as usize + x) * p.n;
            let s = &p.data[i..i + p.n];
            let (mut r, mut g, mut b) = (1f32, 1f32, 1f32);
            if let Some(k) = single {
                let t = 1.0 - s[k] as f32 / 255.0;
                (r, g, b) = (t, t, t);
            } else {
                for (k, v) in s.iter().enumerate() {
                    if *v == 0 || !shown[k] {
                        continue;
                    }
                    let t = *v as f32 / 255.0;
                    let c = p.rgb[k];
                    r *= 1.0 - t * (1.0 - c[0]);
                    g *= 1.0 - t * (1.0 - c[1]);
                    b *= 1.0 - t * (1.0 - c[2]);
                }
            }
            if v.tac > 0.0 {
                let total: f32 = s.iter().take(4).map(|v| *v as f32 / 2.55).sum();
                if total > v.tac && (x + y) % 8 < 3 {
                    (r, g, b) = (0.89, 0.29, 0.29);
                }
            }
            let o = (y * p.w as usize + x) * 4;
            px[o] = (r * 255.0) as u8;
            px[o + 1] = (g * 255.0) as u8;
            px[o + 2] = (b * 255.0) as u8;
            px[o + 3] = 255;
        }
    }
    out
}

/// Coverage of every plate (0..100 % of the area) and the highest total ink (CMYK) with
/// where it is (pixel).
/// The highest total is looked for only inside `areas` (pixel rectangles: the pieces), so
/// the registration-colored marks don't count.
pub fn stats(p: &Plates, areas: &[[u32; 4]]) -> (Vec<f32>, f32, (u32, u32)) {
    let mut sum = vec![0u64; p.n];
    let (mut max, mut at) = (0u32, (0u32, 0u32));
    for y in 0..p.h {
        for x in 0..p.w {
            let i = (y as usize * p.w as usize + x as usize) * p.n;
            let s = &p.data[i..i + p.n];
            for (k, v) in s.iter().enumerate() {
                sum[k] += *v as u64;
            }
            let inside = areas.iter().any(|r| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]);
            let t: u32 = if inside { s.iter().take(4).map(|v| *v as u32).sum() } else { 0 };
            if t > max {
                max = t;
                at = (x, y);
            }
        }
    }
    let area = (p.w as u64 * p.h as u64).max(1) as f32 * 255.0;
    (sum.iter().map(|v| *v as f32 / area * 100.0).collect(), max as f32 / 2.55, at)
}
