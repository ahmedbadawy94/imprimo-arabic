//! Page edits before imposing: a new page list made of pages of the open PDF (and of
//! appended PDFs), blank pages and turned pages. The source PDFs are never changed – the
//! result is a new document that is imposed instead (page content is copied as it is).

use std::collections::HashMap;

use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::pdf::{inherited, name, page_ids, rect_of, rect_obj, Copier};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PageSrc {
    /// Page `page` (0-based) of document `doc` (0 = the open PDF), turned by `rot` degrees
    /// clockwise on top of its own /Rotate.
    Page { doc: usize, page: usize, rot: i32 },
    /// An empty page with the boxes of page `like` of document `doc`.
    Blank { doc: usize, like: usize },
}

impl PageSrc {
    pub fn rotated(&self, by: i32) -> PageSrc {
        match self {
            PageSrc::Page { doc, page, rot } => PageSrc::Page { doc: *doc, page: *page, rot: (rot + by).rem_euclid(360) },
            b => b.clone(),
        }
    }
}

/// All pages of document 0 in order (the starting point of editing).
pub fn identity(doc: &Document) -> Vec<PageSrc> {
    (0..page_ids(doc).len()).map(|i| PageSrc::Page { doc: 0, page: i, rot: 0 }).collect()
}

const BOXES: [&[u8]; 5] = [b"MediaBox", b"CropBox", b"BleedBox", b"TrimBox", b"ArtBox"];

/// The edited document. Catalog entries of document 0 that matter for printing (output
/// intents, optional content) and its Info (PDF/X keys) come along.
pub fn assemble(docs: &[&Document], list: &[PageSrc]) -> Result<Document, String> {
    let main = docs.first().ok_or("no document")?;
    let mut out = Document::with_version(main.version.clone());
    let pages_id = out.new_object_id();
    let mut copiers: HashMap<usize, Copier> = HashMap::new();
    let ids: Vec<Vec<ObjectId>> = docs.iter().map(|d| page_ids(d)).collect();
    let mut kids = vec![];
    for item in list {
        let (doc_i, page_i, blank, rot) = match item {
            PageSrc::Page { doc, page, rot } => (*doc, *page, false, *rot),
            PageSrc::Blank { doc, like } => (*doc, *like, true, 0),
        };
        let src = docs.get(doc_i).ok_or("document")?;
        let pid = *ids[doc_i].get(page_i).ok_or("page")?;
        let cp = copiers.entry(doc_i).or_insert_with(|| Copier::new(src));
        let nd = if blank {
            let mut d = Dictionary::new();
            d.set("Type", name("Page"));
            for k in BOXES {
                if let Some(r) = inherited(src, pid, k).and_then(|o| rect_of(src, o)) {
                    d.set(k.to_vec(), rect_obj(&r));
                }
            }
            if let Some(Object::Integer(r)) = inherited(src, pid, b"Rotate") {
                d.set("Rotate", Object::Integer(*r));
            }
            d.set("Resources", Object::Dictionary(Dictionary::new()));
            d
        } else {
            let pd = src.get_dictionary(pid).map_err(|e| e.to_string())?;
            let mut d = cp.copy_dict(&mut out, pd);
            for k in [&b"MediaBox"[..], b"CropBox", b"Rotate", b"Resources"] {
                if !d.has(k) {
                    if let Some(v) = inherited(src, pid, k) {
                        let v = cp.copy(&mut out, &v.clone());
                        d.set(k.to_vec(), v);
                    }
                }
            }
            d.remove(b"Annots");
            if rot != 0 {
                let cur = match d.get(b"Rotate") {
                    Ok(Object::Integer(r)) => *r as i32,
                    _ => 0,
                };
                d.set("Rotate", Object::Integer(((cur + rot).rem_euclid(360)) as i64));
            }
            d
        };
        let mut nd = nd;
        nd.set("Parent", Object::Reference(pages_id));
        kids.push(Object::Reference(out.add_object(nd)));
    }
    let mut pd = Dictionary::new();
    pd.set("Type", name("Pages"));
    pd.set("Count", Object::Integer(kids.len() as i64));
    pd.set("Kids", Object::Array(kids));
    out.objects.insert(pages_id, Object::Dictionary(pd));

    let mut cat = Dictionary::new();
    cat.set("Type", name("Catalog"));
    cat.set("Pages", Object::Reference(pages_id));
    if let Ok(root) = main.catalog() {
        let cp = copiers.entry(0).or_insert_with(|| Copier::new(main));
        for k in [&b"OutputIntents"[..], b"OCProperties"] {
            if let Ok(v) = root.get(k) {
                let v = cp.copy(&mut out, v);
                cat.set(k.to_vec(), v);
            }
        }
    }
    let cat_id = out.add_object(cat);
    out.trailer.set("Root", Object::Reference(cat_id));
    if let Ok(info) = main.trailer.get(b"Info") {
        let cp = copiers.entry(0).or_insert_with(|| Copier::new(main));
        let v = cp.copy(&mut out, info);
        out.trailer.set("Info", v);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyze::analyze;

    fn sample(name: &str) -> Option<Document> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../imprimo/tests/samples").join(name);
        Document::load(p).ok()
    }

    #[test]
    fn edits_keep_geometry() {
        let Some(doc) = sample("booklet_A5_10p.pdf") else { return };
        let base = analyze(&doc, 0.0, true).unwrap();
        let same = assemble(&[&doc], &identity(&doc)).unwrap();
        let a = analyze(&same, 0.0, true).unwrap();
        assert_eq!(a.len(), base.len());
        assert!((a[0].vis_w - base[0].vis_w).abs() < 0.01 && (a[0].vis_h - base[0].vis_h).abs() < 0.01);
        // reversed, one blank, one turned
        let mut list: Vec<PageSrc> = identity(&doc).into_iter().rev().collect();
        list.insert(1, PageSrc::Blank { doc: 0, like: 0 });
        list[0] = list[0].rotated(90);
        let ed = assemble(&[&doc, &doc], &list).unwrap();
        let b = analyze(&ed, 0.0, true).unwrap();
        assert_eq!(b.len(), base.len() + 1);
        assert!((b[0].vis_w - base[0].vis_h).abs() < 0.01, "turned page is landscape");
        assert!((b[1].vis_w - base[0].vis_w).abs() < 0.01, "blank like page 1");
    }
}
