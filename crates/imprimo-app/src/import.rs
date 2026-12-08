//! A design that arrives as a picture: JPEG or PNG → a print-ready PDF, so a client's
//! artwork can be imposed like any other file.
//!
//! Two shapes are handled: one picture = one page, and a spread (a wide picture with the back
//! and the front side by side) = two pages. The pages get the trim size of the closest common
//! preset, so a cover arrives at 21 × 29.7 cm instead of the picture's 300 dpi size.

use std::path::Path;

use lopdf::{Dictionary, Document, Object, Stream};

use imprimo_core::settings::DESIGN_PRESETS;

/// How wide a picture must be (width ÷ height) to be read as a spread of two pages.
const SPREAD_ASPECT: f64 = 1.6;

pub struct Converted {
    pub pdf: String,
    pub pages: usize,
    pub w_mm: f64,
    pub h_mm: f64,
    pub spread: bool,
    /// The spread has the front on the left (Latin books); the Arabic default is the right.
    pub front_left: bool,
}

pub fn is_image(path: &str) -> bool {
    let p = path.to_lowercase();
    p.ends_with(".jpg") || p.ends_with(".jpeg") || p.ends_with(".png")
}

struct Rgb {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

fn decode(path: &str) -> Result<Rgb, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if path.to_lowercase().ends_with(".png") {
        let pix = tiny_skia::Pixmap::decode_png(&bytes).map_err(|e| format!("{e}"))?;
        let (w, h) = (pix.width() as usize, pix.height() as usize);
        let mut px = Vec::with_capacity(w * h * 3);
        for p in pix.pixels() {
            let a = p.alpha() as u32;
            if a == 0 || a == 255 {
                px.push(p.red());
                px.push(p.green());
                px.push(p.blue());
            } else {
                // tiny-skia stores premultiplied alpha; artwork is normally opaque
                px.push(((p.red() as u32 * 255 / a).min(255)) as u8);
                px.push(((p.green() as u32 * 255 / a).min(255)) as u8);
                px.push(((p.blue() as u32 * 255 / a).min(255)) as u8);
            }
        }
        Ok(Rgb { w, h, px })
    } else {
        let mut d = jpeg_decoder::Decoder::new(std::io::Cursor::new(&bytes));
        let data = d.decode().map_err(|e| format!("{e}"))?;
        let info = d.info().ok_or_else(|| "the JPEG has no header".to_string())?;
        let (w, h) = (info.width as usize, info.height as usize);
        let px = match info.pixel_format {
            jpeg_decoder::PixelFormat::RGB24 => data,
            jpeg_decoder::PixelFormat::L8 => data.iter().flat_map(|v| [*v, *v, *v]).collect(),
            _ => return Err("unsupported JPEG colour format".to_string()),
        };
        Ok(Rgb { w, h, px })
    }
}

impl Rgb {
    /// The left (`right == false`) or right half of the picture.
    fn half(&self, right: bool) -> Rgb {
        let w = self.w / 2;
        let x0 = if right { self.w - w } else { 0 };
        let mut px = Vec::with_capacity(w * self.h * 3);
        for y in 0..self.h {
            let start = (y * self.w + x0) * 3;
            px.extend_from_slice(&self.px[start..start + w * 3]);
        }
        Rgb { w, h: self.h, px }
    }
}

/// The trim size of the closest common preset (by shape), the biggest of the close ones.
fn trim_for(w: usize, h: usize) -> (f64, f64) {
    let aspect = w as f64 / h.max(1) as f64;
    let mut best = DESIGN_PRESETS[0];
    let mut best_err = f64::MAX;
    for p in DESIGN_PRESETS.iter() {
        let a = p.1 / p.2;
        let err = (a - aspect).abs() / aspect;
        // within a percent the bigger preset wins: cover artwork is usually the big one
        if err < best_err - 0.01 || (err < best_err + 0.01 && p.1 * p.2 > best.1 * best.2) {
            best_err = err.min(best_err);
            best = *p;
        }
    }
    (best.1, best.2)
}

const MM: f64 = 72.0 / 25.4;

fn name(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}

/// One page: the picture fills the page (kept inside it, never stretched past its shape).
fn add_page(doc: &mut Document, pages_id: lopdf::ObjectId, img: &Rgb, w_mm: f64, h_mm: f64) {
    let (pw, ph) = (w_mm * MM, h_mm * MM);
    let mut dict = Dictionary::new();
    dict.set("Type", name("XObject"));
    dict.set("Subtype", name("Image"));
    dict.set("Width", Object::Integer(img.w as i64));
    dict.set("Height", Object::Integer(img.h as i64));
    dict.set("ColorSpace", name("DeviceRGB"));
    dict.set("BitsPerComponent", Object::Integer(8));
    let mut st = Stream::new(dict, img.px.clone());
    st.compress();
    let img_id = doc.add_object(st);

    let scale = (pw / img.w as f64).min(ph / img.h as f64);
    let (dw, dh) = (img.w as f64 * scale, img.h as f64 * scale);
    let (dx, dy) = ((pw - dw) / 2.0, (ph - dh) / 2.0);
    let ops = format!("q {dw:.4} 0 0 {dh:.4} {dx:.4} {dy:.4} cm /Im0 Do Q");
    let content_id = doc.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));

    let mut res = Dictionary::new();
    let mut xo = Dictionary::new();
    xo.set("Im0", Object::Reference(img_id));
    res.set("XObject", Object::Dictionary(xo));

    let mut page = Dictionary::new();
    page.set("Type", name("Page"));
    page.set("Parent", Object::Reference(pages_id));
    page.set("MediaBox", Object::Array(vec![0.0.into(), 0.0.into(), pw.into(), ph.into()]));
    page.set("TrimBox", Object::Array(vec![0.0.into(), 0.0.into(), pw.into(), ph.into()]));
    page.set("Resources", Object::Dictionary(res));
    page.set("Contents", Object::Reference(content_id));
    doc.objects.insert(pages_id, Object::Dictionary(Dictionary::new()));
    let page_id = doc.add_object(page);
    // the page list is filled in by `write`
    let _ = page_id;
    PAGES.with(|p| p.borrow_mut().push(page_id));
}

thread_local! {
    static PAGES: std::cell::RefCell<Vec<lopdf::ObjectId>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Picture → PDF in `out_dir`. `front_left` says which half of a spread is the front.
pub fn convert(path: &str, out_dir: &Path, front_left: bool) -> Result<Converted, String> {
    let img = decode(path)?;
    let aspect = img.w as f64 / img.h.max(1) as f64;
    let spread = aspect >= SPREAD_ASPECT;
    let (w_mm, h_mm) = trim_for(if spread { img.w / 2 } else { img.w }, img.h);

    let mut doc = Document::with_version("1.6");
    let pages_id = doc.new_object_id();
    PAGES.with(|p| p.borrow_mut().clear());
    if spread {
        let left = img.half(false);
        let right = img.half(true);
        if front_left {
            add_page(&mut doc, pages_id, &left, w_mm, h_mm);
            add_page(&mut doc, pages_id, &right, w_mm, h_mm);
        } else {
            add_page(&mut doc, pages_id, &right, w_mm, h_mm);
            add_page(&mut doc, pages_id, &left, w_mm, h_mm);
        }
    } else {
        add_page(&mut doc, pages_id, &img, w_mm, h_mm);
    }
    let kids = PAGES.with(|p| p.borrow().clone());
    let page_count = kids.len();
    let mut pages = Dictionary::new();
    pages.set("Type", name("Pages"));
    pages.set("Count", Object::Integer(page_count as i64));
    pages.set("Kids", Object::Array(kids.into_iter().map(Object::Reference).collect()));
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let mut cat = Dictionary::new();
    cat.set("Type", name("Catalog"));
    cat.set("Pages", Object::Reference(pages_id));
    let cat_id = doc.add_object(cat);
    doc.trailer.set("Root", Object::Reference(cat_id));

    let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "design".into());
    let out = out_dir.join(format!("{stem} (Imprimo import).pdf"));
    doc.save(&out).map_err(|e| e.to_string())?;
    Ok(Converted {
        pdf: out.to_string_lossy().into_owned(),
        pages: page_count,
        w_mm,
        h_mm,
        spread,
        front_left,
    })
}
