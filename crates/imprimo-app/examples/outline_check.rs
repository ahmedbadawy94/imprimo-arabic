//! Text-to-outlines check (development): converts the text of PDFs to outlines, renders the
//! original and the result with pdfium and compares the pixels.
//!
//! cargo run -p imprimo-app --example outline_check -- out_dir file.pdf…

use std::path::Path;

use pdfium_render::prelude::*;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out_dir = Path::new(&args[0]);
    std::fs::create_dir_all(out_dir).unwrap();
    let lib = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/mac-univ/lib").join(Pdfium::pdfium_platform_library_name());
    let pdfium = Pdfium::new(Pdfium::bind_to_library(&lib).expect("pdfium"));
    // PAIR=1: compare already written pairs (a.pdf b.pdf …) instead of converting
    let pair = std::env::var("PAIR").is_ok();
    let inputs: Vec<(String, Option<String>)> = if pair {
        args[1..].chunks(2).map(|c| (c[0].clone(), Some(c[1].clone()))).collect()
    } else {
        args[1..].iter().map(|a| (a.clone(), None)).collect()
    };
    for (input, other) in &inputs {
        let input = input;
        let stem = Path::new(input).file_stem().unwrap().to_string_lossy().into_owned();
        let out = out_dir.join(format!("{stem}_curves.pdf"));
        let mut doc = match lopdf::Document::load(input) {
            Ok(d) => d,
            Err(e) => {
                println!("{stem}: can't open ({e})");
                continue;
            }
        };
        let mut kinds = std::collections::BTreeSet::new();
        for (_, o) in &doc.objects {
            let Ok(d) = o.as_dict() else { continue };
            if d.get(b"Type").ok().and_then(|t| t.as_name().ok()) != Some(b"Font".as_slice()) {
                continue;
            }
            let n = |k: &[u8]| d.get(k).ok().and_then(|t| t.as_name().ok()).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
            let mut desc = d.get(b"FontDescriptor").ok().and_then(|r| r.as_reference().ok()).and_then(|r| doc.get_dictionary(r).ok());
            if desc.is_none() {
                if let Ok(Ok(arr)) = d.get(b"DescendantFonts").map(|a| a.as_array()) {
                    if let Some(cd) = arr.first().and_then(|r| r.as_reference().ok()).and_then(|r| doc.get_dictionary(r).ok()) {
                        desc = cd.get(b"FontDescriptor").ok().and_then(|r| r.as_reference().ok()).and_then(|r| doc.get_dictionary(r).ok());
                    }
                }
            }
            let file = desc.map(|fd| {
                if fd.has(b"FontFile") { "FontFile".to_string() } else if fd.has(b"FontFile2") { "FontFile2".into() } else if let Ok(r) = fd.get(b"FontFile3").and_then(|r| r.as_reference()) {
                    format!("FontFile3/{}", doc.get_object(r).ok().and_then(|o| o.as_stream().ok()).and_then(|s| s.dict.get(b"Subtype").ok()).and_then(|t| t.as_name().ok()).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default())
                } else { "-".into() }
            }).unwrap_or_else(|| "-".into());
            let enc = match d.get(b"Encoding") { Ok(lopdf::Object::Name(b)) => String::from_utf8_lossy(b).into_owned(), Ok(_) => "dict/stream".into(), _ => "none".into() };
            kinds.insert(format!("{}/{}/{}", n(b"Subtype"), file, enc));
        }
        if std::env::var("SCAN").is_ok() {
            println!("{input}\t{}", kinds.into_iter().collect::<Vec<_>>().join(" "));
            continue;
        }
        println!("{stem}: fonts {kinds:?}");
        let t = std::time::Instant::now();
        let out = match other {
            Some(o) => std::path::PathBuf::from(o),
            None => out,
        };
        let stats = if other.is_some() {
            Default::default()
        } else if std::env::var("IDENTITY").is_ok() {
            for (_, pid) in doc.get_pages() {
                let data = doc.get_page_content(pid);
                let c = lopdf::content::Content::decode(&data).unwrap();
                let enc = c.encode().unwrap();
                let sid = doc.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), enc));
                doc.get_dictionary_mut(pid).unwrap().set("Contents", lopdf::Object::Reference(sid));
            }
            Default::default()
        } else {
            imprimo_core::outline::text_to_curves(&mut doc)
        };
        let ms = t.elapsed().as_millis();
        if other.is_none() {
            doc.compress();
            doc.save(&out).unwrap();
        }
        let a = pdfium.load_pdf_from_file(input, None).unwrap();
        let b = pdfium.load_pdf_from_file(&out, None).unwrap();
        let (sa, sb) = (std::fs::metadata(input).unwrap().len(), std::fs::metadata(&out).unwrap().len());
        println!("{stem}: {} glyphs, kept {:?}, {ms} ms, {} kB → {} kB", stats.glyphs, stats.kept, sa / 1024, sb / 1024);
        let cfg = PdfRenderConfig::new().set_target_width(1200).render_form_data(false);
        for (i, (pa, pb)) in a.pages().iter().zip(b.pages().iter()).enumerate().take(12) {
            let text_a = pa.text().map(|t| t.chars().len()).unwrap_or(0);
            let text_b = pb.text().map(|t| t.chars().len()).unwrap_or(0);
            let ia = pa.render_with_config(&cfg).unwrap().as_image().unwrap().into_rgb8();
            let ib = pb.render_with_config(&cfg).unwrap().as_image().unwrap().into_rgb8();
            let (mut sum, mut big, mut max) = (0u64, 0u64, 0u8);
            let mut diff = image::RgbImage::new(ia.width(), ia.height());
            for (x, y, p) in ia.enumerate_pixels() {
                let q = ib.get_pixel(x.min(ib.width() - 1), y.min(ib.height() - 1));
                let d = (0..3).map(|k| p[k].abs_diff(q[k])).max().unwrap();
                sum += d as u64;
                max = max.max(d);
                if d > 64 {
                    big += 1;
                }
                let v = 255 - d.saturating_mul(4);
                diff.put_pixel(x, y, image::Rgb([255, v, v]));
            }
            let n = (ia.width() * ia.height()) as f64;
            println!(
                "  page {}: text chars {text_a} → {text_b}, mean diff {:.3}, pixels >64: {:.4} %, max {max}",
                i + 1,
                sum as f64 / n,
                big as f64 / n * 100.0
            );
            if i < 2 {
                ia.save(out_dir.join(format!("{stem}_p{}_a.png", i + 1))).unwrap();
                ib.save(out_dir.join(format!("{stem}_p{}_b.png", i + 1))).unwrap();
                diff.save(out_dir.join(format!("{stem}_p{}_diff.png", i + 1))).unwrap();
            }
        }
    }
}
