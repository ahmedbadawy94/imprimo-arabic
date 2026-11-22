//! Small helpers over lopdf: reading values, inherited page attributes, copying objects
//! between documents and turning a page into a Form XObject (content is never changed).

use std::collections::HashMap;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use crate::geom::Rect;

pub fn num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    }
}

pub fn deref<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    let mut cur = o;
    for _ in 0..32 {
        match cur {
            Object::Reference(id) => match doc.get_object(*id) {
                Ok(next) => cur = next,
                Err(_) => return &Object::Null,
            },
            _ => return cur,
        }
    }
    &Object::Null
}

pub fn dict_get<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    d.get(key).ok().map(|o| deref(doc, o)).filter(|o| !matches!(o, Object::Null))
}

pub fn as_dict<'a>(doc: &'a Document, o: &'a Object) -> Option<&'a Dictionary> {
    match deref(doc, o) {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}

pub fn as_array<'a>(doc: &'a Document, o: &'a Object) -> Option<&'a Vec<Object>> {
    match deref(doc, o) {
        Object::Array(a) => Some(a),
        _ => None,
    }
}

pub fn as_name(doc: &Document, o: &Object) -> Option<String> {
    match deref(doc, o) {
        Object::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
        _ => None,
    }
}

/// A PDF text string (PDFDocEncoding / UTF-16BE with BOM) → String.
pub fn text_string(doc: &Document, o: &Object) -> Option<String> {
    match deref(doc, o) {
        Object::String(b, _) => Some(decode_text(b)),
        Object::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
        _ => None,
    }
}

pub fn decode_text(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xFE && b[1] == 0xFF {
        let u: Vec<u16> = b[2..].chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u);
    }
    if b.len() >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF {
        return String::from_utf8_lossy(&b[3..]).into_owned();
    }
    // PDFDocEncoding ≈ Latin-1 for the characters that matter here
    b.iter().map(|&c| c as char).collect()
}

/// A text string object: plain ASCII as is, anything else as UTF-16BE with BOM.
pub fn text_obj(s: &str) -> Object {
    if s.is_ascii() {
        Object::String(s.as_bytes().to_vec(), lopdf::StringFormat::Literal)
    } else {
        let mut b = vec![0xFE, 0xFF];
        for u in s.encode_utf16() {
            b.extend_from_slice(&u.to_be_bytes());
        }
        Object::String(b, lopdf::StringFormat::Hexadecimal)
    }
}

pub fn rect_of(doc: &Document, o: &Object) -> Option<Rect> {
    let a = as_array(doc, o)?;
    if a.len() < 4 {
        return None;
    }
    let v: Vec<f64> = a.iter().take(4).map(|x| num(deref(doc, x))).collect::<Option<_>>()?;
    Some([v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
}

/// A page attribute, looked up the page tree (/Parent) when missing on the page.
pub fn inherited<'a>(doc: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut id = Some(page);
    for _ in 0..64 {
        let d = doc.get_dictionary(id?).ok()?;
        if let Some(v) = dict_get(doc, d, key) {
            return Some(v);
        }
        id = match d.get(b"Parent") {
            Ok(Object::Reference(r)) => Some(*r),
            _ => None,
        };
    }
    None
}

pub fn page_ids(doc: &Document) -> Vec<ObjectId> {
    doc.get_pages().into_values().collect()
}

pub fn real(v: f64) -> Object {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e9 {
        Object::Integer(v.round() as i64)
    } else {
        Object::Real(v as f32)
    }
}

pub fn rect_obj(r: &Rect) -> Object {
    Object::Array(r.iter().map(|v| real(*v)).collect())
}

pub fn name(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}

/// Copies objects from `src` into `dst` keeping one copy of every source object
/// (like qpdf's copyForeignObject). Page objects reached through resources are not copied.
pub struct Copier<'a> {
    pub src: &'a Document,
    map: HashMap<ObjectId, ObjectId>,
}

impl<'a> Copier<'a> {
    pub fn new(src: &'a Document) -> Self {
        Copier { src, map: HashMap::new() }
    }

    /// Continue copying into a document that already holds objects copied from `src`.
    pub fn with_map(src: &'a Document, map: HashMap<ObjectId, ObjectId>) -> Self {
        Copier { src, map }
    }

    pub fn into_map(self) -> HashMap<ObjectId, ObjectId> {
        self.map
    }

    pub fn copy(&mut self, dst: &mut Document, o: &Object) -> Object {
        match o {
            Object::Reference(id) => Object::Reference(self.copy_ref(dst, *id)),
            Object::Array(a) => Object::Array(a.iter().map(|x| self.copy(dst, x)).collect()),
            Object::Dictionary(d) => Object::Dictionary(self.copy_dict(dst, d)),
            Object::Stream(s) => {
                let mut ns = Stream::new(self.copy_dict(dst, &s.dict), s.content.clone());
                ns.allows_compression = s.allows_compression;
                Object::Stream(ns)
            }
            other => other.clone(),
        }
    }

    pub fn copy_dict(&mut self, dst: &mut Document, d: &Dictionary) -> Dictionary {
        let mut out = Dictionary::new();
        for (k, v) in d.iter() {
            // a /Parent or /P link back into the page tree would drag pages along
            if k == b"Parent" || k == b"P" {
                if let Object::Reference(id) = v {
                    if is_page_like(self.src, *id) {
                        continue;
                    }
                }
            }
            out.set(k.clone(), self.copy(dst, v));
        }
        out
    }

    pub fn copy_ref(&mut self, dst: &mut Document, id: ObjectId) -> ObjectId {
        if let Some(n) = self.map.get(&id) {
            return *n;
        }
        let new_id = dst.new_object_id();
        self.map.insert(id, new_id);
        let obj = match self.src.get_object(id) {
            Ok(o) if is_page_like(self.src, id) => {
                let _ = o;
                Object::Null
            }
            Ok(o) => self.copy(dst, &o.clone()),
            Err(_) => Object::Null,
        };
        dst.objects.insert(new_id, obj);
        new_id
    }
}

fn is_page_like(doc: &Document, id: ObjectId) -> bool {
    match doc.get_object(id) {
        Ok(Object::Dictionary(d)) => matches!(d.get(b"Type"), Ok(Object::Name(n)) if n == b"Page" || n == b"Pages"),
        _ => false,
    }
}

/// The content of a page as one byte string (several content streams are joined).
pub fn page_content(doc: &Document, page: ObjectId) -> Result<Vec<u8>, String> {
    let d = doc.get_dictionary(page).map_err(|e| e.to_string())?;
    let streams: Vec<&Stream> = match d.get(b"Contents").map(|o| deref(doc, o)) {
        Ok(Object::Stream(s)) => vec![s],
        Ok(Object::Array(a)) => a
            .iter()
            .filter_map(|o| match deref(doc, o) {
                Object::Stream(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => vec![],
    };
    let mut out = Vec::new();
    for (i, s) in streams.into_iter().enumerate() {
        let data = if s.dict.has(b"Filter") {
            s.decompressed_content().map_err(|e| format!("content stream: {e}"))?
        } else {
            s.content.clone()
        };
        if i > 0 {
            out.push(b'\n'); // like qpdf: streams joined by a newline
        }
        out.extend_from_slice(&data);
    }
    Ok(out)
}

/// The page as a Form XObject in `dst` (content and resources unchanged, /Group kept).
/// A single content stream is copied with its filters as is (no recompression).
pub fn page_to_form(dst: &mut Document, cp: &mut Copier, page: ObjectId, bbox: &Rect) -> Result<ObjectId, String> {
    let src = cp.src;
    let pd = src.get_dictionary(page).map_err(|e| e.to_string())?;
    let mut dict = Dictionary::new();
    dict.set("Type", name("XObject"));
    dict.set("Subtype", name("Form"));
    dict.set("FormType", Object::Integer(1));
    dict.set("BBox", rect_obj(bbox));
    dict.set("Matrix", Object::Array(vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), 0.into()]));
    if let Some(res) = inherited(src, page, b"Resources") {
        let r = match pd.get(b"Resources") {
            Ok(o @ Object::Reference(_)) => cp.copy(dst, o),
            _ => cp.copy(dst, res),
        };
        dict.set("Resources", r);
    } else {
        dict.set("Resources", Object::Dictionary(Dictionary::new()));
    }
    if let Ok(g) = pd.get(b"Group") {
        let g = cp.copy(dst, g);
        dict.set("Group", g);
    }
    let single = match pd.get(b"Contents").map(|o| deref(src, o)) {
        Ok(Object::Stream(s)) => Some(s),
        _ => None,
    };
    let stream = match single {
        Some(s) => {
            for k in [&b"Filter"[..], b"DecodeParms"] {
                if let Ok(v) = s.dict.get(k) {
                    let v = cp.copy(dst, v);
                    dict.set(k.to_vec(), v);
                }
            }
            let mut st = Stream::new(dict, s.content.clone());
            st.allows_compression = false;
            st
        }
        None => {
            let content = page_content(src, page)?;
            Stream::new(dict, content)
        }
    };
    Ok(dst.add_object(Object::Stream(stream)))
}
