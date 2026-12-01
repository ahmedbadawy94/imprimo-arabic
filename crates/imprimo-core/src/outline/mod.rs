//! Text to outlines (optional, on export): every glyph shown with an embedded font is
//! replaced by its outline as a vector path, painted the way the text was (fill, stroke,
//! clip, current colors, overprint and transparency untouched). Nothing else in the page
//! changes. Fonts that can't be converted (not embedded, vertical or CJK CMaps) stay text.

mod font;
pub mod names;
mod type1;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::geom::{apply, compose, translate, Matrix};
use crate::pdf::{as_dict, dict_get, num, page_content, page_ids};
use font::{Font, Glyph};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    M(f64, f64),
    L(f64, f64),
    C(f64, f64, f64, f64, f64, f64),
    Z,
}

pub type Path = Vec<Seg>;

pub fn transform_path(p: &Path, m: &Matrix) -> Path {
    p.iter()
        .map(|s| match *s {
            Seg::M(x, y) => {
                let (x, y) = apply(m, x, y);
                Seg::M(x, y)
            }
            Seg::L(x, y) => {
                let (x, y) = apply(m, x, y);
                Seg::L(x, y)
            }
            Seg::C(a, b, c, d, e, f) => {
                let (a, b) = apply(m, a, b);
                let (c, d) = apply(m, c, d);
                let (e, f) = apply(m, e, f);
                Seg::C(a, b, c, d, e, f)
            }
            Seg::Z => Seg::Z,
        })
        .collect()
}

/// lopdf can't read some inline images (it keeps a bare BI without the image): such
/// content must not be written back.
pub(crate) fn lost_inline_image(c: &Content) -> bool {
    c.operations.iter().any(|o| o.operator == "BI" && !matches!(o.operands.as_slice(), [Object::Stream(_)]))
}

/// What the conversion did: glyphs turned into outlines, fonts left as text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CurveStats {
    pub glyphs: usize,
    pub kept: BTreeSet<String>,
}

/// Where a resource dictionary lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ResLoc {
    /// an indirect dictionary object
    Obj(ObjectId),
    /// inline in this page or stream dictionary
    In(ObjectId),
}

/// Where a /Font subdictionary lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum FontLoc {
    Obj(ObjectId),
    In(ResLoc),
}

#[derive(Clone)]
struct TextState {
    tc: f64,
    tw: f64,
    th: f64,
    tl: f64,
    font: Option<Vec<u8>>,
    size: f64,
    tr: i64,
    rise: f64,
}

impl Default for TextState {
    fn default() -> Self {
        TextState { tc: 0.0, tw: 0.0, th: 1.0, tl: 0.0, font: None, size: 0.0, tr: 0, rise: 0.0 }
    }
}

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn r(v: f64) -> Object {
    let v = (v * 1000.0).round() / 1000.0;
    if v == v.trunc() && v.abs() < 1e9 { Object::Integer(v as i64) } else { Object::Real(v as f32) }
}

/// More precision for matrices (a 1/1000 scale of small text).
fn r6(v: f64) -> Object {
    let v = (v * 1e6).round() / 1e6;
    if v == v.trunc() && v.abs() < 1e9 { Object::Integer(v as i64) } else { Object::Real(v as f32) }
}

fn op(name: &str, args: Vec<Object>) -> Operation {
    Operation::new(name, args)
}

fn nums(a: &[Object]) -> Vec<f64> {
    a.iter().map(|o| num(o).unwrap_or(0.0)).collect()
}

fn path_ops(p: &Path, out: &mut Vec<Operation>) {
    path_ops_with(p, out, r)
}

/// Glyph units (1/1000 em): two decimals are far below a printer dot.
fn path_ops_glyph(p: &Path, out: &mut Vec<Operation>) {
    path_ops_with(p, out, |v| {
        let v = (v * 100.0).round() / 100.0;
        if v == v.trunc() { Object::Integer(v as i64) } else { Object::Real(v as f32) }
    })
}

fn path_ops_with(p: &Path, out: &mut Vec<Operation>, r: impl Fn(f64) -> Object) {
    for s in p {
        match *s {
            Seg::M(x, y) => out.push(op("m", vec![r(x), r(y)])),
            Seg::L(x, y) => out.push(op("l", vec![r(x), r(y)])),
            Seg::C(a, b, c, d, e, f) => out.push(op("c", vec![r(a), r(b), r(c), r(d), r(e), r(f)])),
            Seg::Z => out.push(op("h", vec![])),
        }
    }
}

struct Conv<'a> {
    doc: &'a Document,
    fonts: HashMap<ObjectId, Rc<Font>>,
    stats: CurveStats,
    done: HashSet<ObjectId>,
    streams: Vec<(ObjectId, Vec<u8>)>,
    pages: Vec<(ObjectId, Vec<u8>)>,
    /// per /Font dictionary: names whose text became outlines / names still used by text
    font_use: HashMap<FontLoc, (BTreeSet<Vec<u8>>, BTreeSet<Vec<u8>>)>,
}

/// The block of text being converted (BT … ET).
struct Block {
    orig: Vec<Operation>,
    conv: Vec<Operation>,
    converted: bool,
    clip: Path,
    clipping: bool,
}

impl<'a> Conv<'a> {
    fn font(&mut self, fonts: Option<&'a Dictionary>, name: &[u8], local: &mut HashMap<Vec<u8>, Rc<Font>>) -> Option<Rc<Font>> {
        let o = fonts?.get(name).ok()?;
        if let Object::Reference(id) = o {
            if let Some(f) = self.fonts.get(id) {
                return Some(f.clone());
            }
            let d = as_dict(self.doc, o)?;
            let f = Rc::new(Font::load(self.doc, d));
            self.fonts.insert(*id, f.clone());
            return Some(f);
        }
        if let Some(f) = local.get(name) {
            return Some(f.clone());
        }
        let f = Rc::new(Font::load(self.doc, as_dict(self.doc, o)?));
        local.insert(name.to_vec(), f.clone());
        Some(f)
    }

    /// The content rewritten, or None when it has no text in a convertible font.
    fn content(&mut self, data: &[u8], res: Option<&'a Dictionary>, loc: Option<ResLoc>) -> Option<Vec<u8>> {
        let doc = self.doc;
        let content = Content::decode(data).ok()?;
        if !content.operations.iter().any(|o| matches!(o.operator.as_str(), "Tj" | "TJ" | "'" | "\"")) {
            return None;
        }
        let fonts = res.and_then(|r| dict_get(doc, r, b"Font")).and_then(|o| as_dict(doc, o));
        if lost_inline_image(&content) {
            // re-encoding would drop that image: leave this content as it is
            for o in content.operations.iter().filter(|o| o.operator == "Tf") {
                if let Some(Object::Name(n)) = o.operands.first() {
                    if let Some(f) = self.font(fonts, n, &mut HashMap::new()) {
                        self.stats.kept.insert(f.name.clone());
                    }
                }
            }
            return None;
        }
        let fonts_obj = res.and_then(|r| r.get(b"Font").ok());
        let font_loc = match (fonts_obj, loc) {
            (Some(Object::Reference(id)), _) => Some(FontLoc::Obj(*id)),
            (Some(_), Some(l)) => Some(FontLoc::In(l)),
            _ => None,
        };
        let mut local = HashMap::new();
        let mut ts = TextState::default();
        let mut stack: Vec<TextState> = vec![];
        let (mut tm, mut tlm) = (IDENTITY, IDENTITY);
        let mut out: Vec<Operation> = vec![];
        let mut block: Option<Block> = None;
        let mut converted_names: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut any = false;

        for o in content.operations {
            let a = nums(&o.operands);
            let name = o.operator.clone();
            match name.as_str() {
                "q" => stack.push(ts.clone()),
                "Q" => {
                    if let Some(s) = stack.pop() {
                        ts = s;
                    }
                }
                "BT" => {
                    tm = IDENTITY;
                    tlm = IDENTITY;
                    let mut b = Block { orig: vec![o], conv: vec![], converted: false, clip: vec![], clipping: false };
                    if let Some(f) = &ts.font {
                        b.orig.push(op("Tf", vec![Object::Name(f.clone()), r(ts.size)]));
                    }
                    block = Some(b);
                    continue;
                }
                "ET" => {
                    if let Some(mut b) = block.take() {
                        if b.converted {
                            out.append(&mut b.conv);
                            if b.clipping && !b.clip.is_empty() {
                                path_ops(&b.clip, &mut out);
                                out.push(op("W", vec![]));
                                out.push(op("n", vec![]));
                            }
                        } else {
                            out.append(&mut b.orig);
                            out.push(o);
                        }
                    }
                    continue;
                }
                _ => {}
            }
            let Some(b) = block.as_mut() else {
                // outside a text object: text state is kept, Tf is set again where needed
                match name.as_str() {
                    "Tf" => {
                        if let Some(Object::Name(n)) = o.operands.first() {
                            ts.font = Some(n.clone());
                        }
                        ts.size = a.get(1).copied().unwrap_or(0.0);
                        continue;
                    }
                    "Tc" => ts.tc = a.first().copied().unwrap_or(0.0),
                    "Tw" => ts.tw = a.first().copied().unwrap_or(0.0),
                    "Tz" => ts.th = a.first().copied().unwrap_or(100.0) / 100.0,
                    "TL" => ts.tl = a.first().copied().unwrap_or(0.0),
                    "Tr" => ts.tr = a.first().copied().unwrap_or(0.0) as i64,
                    "Ts" => ts.rise = a.first().copied().unwrap_or(0.0),
                    _ => {}
                }
                out.push(o);
                continue;
            };
            b.orig.push(o.clone());
            let mut shows: Vec<(Vec<Object>, &str)> = vec![];
            match name.as_str() {
                "Tf" => {
                    if let Some(Object::Name(n)) = o.operands.first() {
                        ts.font = Some(n.clone());
                    }
                    ts.size = a.get(1).copied().unwrap_or(0.0);
                }
                "Tc" | "Tw" | "Tz" | "TL" | "Tr" | "Ts" => {
                    let v = a.first().copied().unwrap_or(0.0);
                    match name.as_str() {
                        "Tc" => ts.tc = v,
                        "Tw" => ts.tw = v,
                        "Tz" => ts.th = v / 100.0,
                        "TL" => ts.tl = v,
                        "Tr" => ts.tr = v as i64,
                        _ => ts.rise = v,
                    }
                    b.conv.push(o);
                }
                "Td" | "TD" if a.len() >= 2 => {
                    if name == "TD" {
                        ts.tl = -a[1];
                    }
                    tlm = compose(&translate(a[0], a[1]), &tlm);
                    tm = tlm;
                }
                "Tm" if a.len() >= 6 => {
                    tlm = [a[0], a[1], a[2], a[3], a[4], a[5]];
                    tm = tlm;
                }
                "T*" => {
                    tlm = compose(&translate(0.0, -ts.tl), &tlm);
                    tm = tlm;
                }
                "Tj" => shows.push((o.operands.clone(), "Tj")),
                "TJ" => {
                    if let Some(Object::Array(arr)) = o.operands.first() {
                        shows.push((arr.clone(), "TJ"));
                    }
                }
                "'" | "\"" => {
                    if name == "\"" && a.len() >= 2 {
                        ts.tw = a[0];
                        ts.tc = a[1];
                        b.conv.push(op("Tw", vec![r(a[0])]));
                        b.conv.push(op("Tc", vec![r(a[1])]));
                    }
                    tlm = compose(&translate(0.0, -ts.tl), &tlm);
                    tm = tlm;
                    if let Some(s) = o.operands.last() {
                        shows.push((vec![s.clone()], "Tj"));
                    }
                }
                _ => b.conv.push(o),
            }
            for (items, kind) in shows {
                let fname = ts.font.clone().unwrap_or_default();
                let font = self.font(fonts, &fname, &mut local);
                let th = ts.th;
                let advance = |font: &Option<Rc<Font>>, s: &[u8], tm: &mut Matrix| {
                    let Some(f) = font else { return };
                    for (code, len) in f.codes(s) {
                        let ws = if len == 1 && code == 32 { ts.tw } else { 0.0 };
                        let tx = (f.width(code) * ts.size + ts.tc + ws) * th;
                        *tm = compose(&translate(tx, 0.0), tm);
                    }
                };
                // every glyph must have an outline, otherwise the whole string stays text
                let complete = font.as_ref().is_some_and(|f| {
                    f.convertible()
                        && items.iter().all(|it| match it {
                            Object::String(s, _) => f.codes(s).iter().all(|(c, _)| f.glyph(*c).is_some()),
                            _ => true,
                        })
                });
                if !complete {
                    // stays text: its own small text object at the current position
                    if let Some(f) = &font {
                        self.stats.kept.insert(f.name.clone());
                    }
                    b.conv.push(op("BT", vec![]));
                    b.conv.push(op("Tf", vec![Object::Name(fname.clone()), r(ts.size)]));
                    b.conv.push(op("Tm", tm.iter().map(|v| r(*v)).collect()));
                    b.conv.push(op(kind, if kind == "TJ" { vec![Object::Array(items.clone())] } else { items.clone() }));
                    b.conv.push(op("ET", vec![]));
                    for it in &items {
                        match it {
                            Object::String(s, _) => advance(&font, s, &mut tm),
                            o => {
                                if let Some(n) = num(o) {
                                    tm = compose(&translate(-n / 1000.0 * ts.size * th, 0.0), &tm);
                                }
                            }
                        }
                    }
                    continue;
                }
                let f = font.unwrap();
                b.converted = true;
                any = true;
                converted_names.insert(fname.clone());
                for it in &items {
                    let s = match it {
                        Object::String(s, _) => s,
                        o => {
                            if let Some(n) = num(o) {
                                tm = compose(&translate(-n / 1000.0 * ts.size * th, 0.0), &tm);
                            }
                            continue;
                        }
                    };
                    for (code, len) in f.codes(s) {
                        let trm = compose(&[ts.size * th, 0.0, 0.0, ts.size, 0.0, ts.rise], &tm);
                        match f.glyph(code).as_deref() {
                            Some(Glyph::Path(p)) if !p.is_empty() && ts.tr == 0 => {
                                // the usual case: the glyph in its own units (1/1000 em) under
                                // a cm, so repeated letters compress well
                                b.conv.push(op("q", vec![]));
                                let m = compose(&[0.001, 0.0, 0.0, 0.001, 0.0, 0.0], &trm);
                                b.conv.push(op("cm", m.iter().map(|v| r6(*v)).collect()));
                                path_ops_glyph(&transform_path(p, &[1000.0, 0.0, 0.0, 1000.0, 0.0, 0.0]), &mut b.conv);
                                b.conv.push(op("f", vec![]));
                                b.conv.push(op("Q", vec![]));
                                self.stats.glyphs += 1;
                            }
                            Some(Glyph::Path(p)) if !p.is_empty() => {
                                // stroke and clip: user space, so the line width stays as it was
                                let p = transform_path(p, &trm);
                                let paint = match ts.tr {
                                    0 | 4 => Some("f"),
                                    1 | 5 => Some("S"),
                                    2 | 6 => Some("B"),
                                    _ => None,
                                };
                                if let Some(paint) = paint {
                                    path_ops(&p, &mut b.conv);
                                    b.conv.push(op(paint, vec![]));
                                }
                                if ts.tr >= 4 {
                                    b.clipping = true;
                                    b.clip.extend_from_slice(&p);
                                }
                                if ts.tr != 3 {
                                    self.stats.glyphs += 1;
                                }
                            }
                            Some(Glyph::Ops(ops, fm)) if ts.tr != 3 && ts.tr != 7 => {
                                let m = compose(fm, &trm);
                                b.conv.push(op("q", vec![]));
                                b.conv.push(op("cm", m.iter().map(|v| r6(*v)).collect()));
                                b.conv.extend(ops.iter().cloned());
                                b.conv.push(op("Q", vec![]));
                                self.stats.glyphs += 1;
                            }
                            _ => {}
                        }
                        let ws = if len == 1 && code == 32 { ts.tw } else { 0.0 };
                        let tx = (f.width(code) * ts.size + ts.tc + ws) * th;
                        tm = compose(&translate(tx, 0.0), &tm);
                    }
                }
            }
        }
        if let Some(mut b) = block.take() {
            // no ET at the end of the stream
            if b.converted {
                out.append(&mut b.conv);
            } else {
                out.append(&mut b.orig);
            }
        }
        if !any {
            return None;
        }
        let used: BTreeSet<Vec<u8>> = out
            .iter()
            .filter(|o| o.operator == "Tf")
            .filter_map(|o| match o.operands.first() {
                Some(Object::Name(n)) => Some(n.clone()),
                _ => None,
            })
            .collect();
        if let Some(l) = font_loc {
            let e = self.font_use.entry(l).or_default();
            e.0.extend(converted_names);
            e.1.extend(used);
        }
        Content { operations: out }.encode().ok()
    }

    /// Forms, soft masks and tiling patterns reachable from a resource dictionary.
    fn resources(&mut self, res: Option<&'a Dictionary>, loc: Option<ResLoc>, depth: u32) {
        let doc = self.doc;
        let Some(res) = res else { return };
        if depth > 16 {
            return;
        }
        let mut forms: Vec<ObjectId> = vec![];
        if let Some(x) = dict_get(doc, res, b"XObject").and_then(|o| as_dict(doc, o)) {
            for (_, v) in x.iter() {
                if let Object::Reference(id) = v {
                    forms.push(*id);
                }
            }
        }
        if let Some(gs) = dict_get(doc, res, b"ExtGState").and_then(|o| as_dict(doc, o)) {
            for (_, v) in gs.iter() {
                if let Some(Object::Reference(g)) = as_dict(doc, v).and_then(|d| dict_get(doc, d, b"SMask")).and_then(|m| as_dict(doc, m)).and_then(|m| m.get(b"G").ok()) {
                    forms.push(*g);
                }
            }
        }
        if let Some(p) = dict_get(doc, res, b"Pattern").and_then(|o| as_dict(doc, o)) {
            for (_, v) in p.iter() {
                if let Object::Reference(id) = v {
                    forms.push(*id);
                }
            }
        }
        for id in forms {
            self.form(id, Some(res), loc, depth + 1);
        }
    }

    fn form(&mut self, id: ObjectId, parent: Option<&'a Dictionary>, parent_loc: Option<ResLoc>, depth: u32) {
        let doc = self.doc;
        if !self.done.insert(id) {
            return;
        }
        let Ok(Object::Stream(s)) = doc.get_object(id) else { return };
        let sub = s.dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok());
        let tiling = dict_get(doc, &s.dict, b"PatternType").and_then(num) == Some(1.0);
        if sub != Some(b"Form".as_slice()) && !tiling {
            return;
        }
        let (res, loc) = match s.dict.get(b"Resources") {
            Ok(Object::Reference(r)) => (as_dict(doc, s.dict.get(b"Resources").unwrap()), Some(ResLoc::Obj(*r))),
            Ok(Object::Dictionary(d)) => (Some(d), Some(ResLoc::In(id))),
            _ => (parent, parent_loc),
        };
        let data = if s.dict.has(b"Filter") { s.decompressed_content().ok() } else { Some(s.content.clone()) };
        if let Some(data) = data {
            if let Some(new) = self.content(&data, res, loc) {
                self.streams.push((id, new));
            }
        }
        self.resources(res, loc, depth);
    }

    fn page(&mut self, page: ObjectId) {
        let doc = self.doc;
        // the page or the nearest ancestor with /Resources
        let mut node = page;
        let mut found: Option<(Option<&'a Dictionary>, ResLoc)> = None;
        for _ in 0..32 {
            let Ok(d) = doc.get_dictionary(node) else { break };
            match d.get(b"Resources") {
                Ok(Object::Reference(r)) => {
                    found = Some((as_dict(doc, d.get(b"Resources").unwrap()), ResLoc::Obj(*r)));
                    break;
                }
                Ok(Object::Dictionary(rd)) => {
                    found = Some((Some(rd), ResLoc::In(node)));
                    break;
                }
                _ => {}
            }
            match d.get(b"Parent") {
                Ok(Object::Reference(p)) => node = *p,
                _ => break,
            }
        }
        let (res, loc) = match found {
            Some((r, l)) => (r, Some(l)),
            None => (None, None),
        };
        if let Ok(data) = page_content(doc, page) {
            if let Some(new) = self.content(&data, res, loc) {
                self.pages.push((page, new));
            }
        }
        self.resources(res, loc, 0);
    }
}

fn font_dict_mut<'d>(doc: &'d mut Document, loc: FontLoc) -> Option<&'d mut Dictionary> {
    fn res_dict(d: &mut Dictionary) -> Option<&mut Dictionary> {
        match d.get_mut(b"Resources").ok()? {
            Object::Dictionary(r) => Some(r),
            _ => None,
        }
    }
    fn font_in(r: &mut Dictionary) -> Option<&mut Dictionary> {
        match r.get_mut(b"Font").ok()? {
            Object::Dictionary(f) => Some(f),
            _ => None,
        }
    }
    match loc {
        FontLoc::Obj(id) => doc.get_dictionary_mut(id).ok(),
        FontLoc::In(ResLoc::Obj(id)) => font_in(doc.get_dictionary_mut(id).ok()?),
        FontLoc::In(ResLoc::In(id)) => {
            let d = match doc.get_object_mut(id).ok()? {
                Object::Stream(s) => &mut s.dict,
                Object::Dictionary(d) => d,
                _ => return None,
            };
            font_in(res_dict(d)?)
        }
    }
}

/// Converts the text of all pages of `doc` (as written by Imprimo) to outlines.
pub fn text_to_curves(doc: &mut Document) -> CurveStats {
    let (stats, streams, pages, font_use) = {
        let mut c = Conv {
            doc,
            fonts: HashMap::new(),
            stats: CurveStats::default(),
            done: HashSet::new(),
            streams: vec![],
            pages: vec![],
            font_use: HashMap::new(),
        };
        for p in page_ids(doc) {
            c.page(p);
        }
        (c.stats, c.streams, c.pages, c.font_use)
    };
    if streams.is_empty() && pages.is_empty() {
        return stats;
    }
    for (id, data) in streams {
        if let Ok(Object::Stream(s)) = doc.get_object_mut(id) {
            s.set_plain_content(data);
            s.allows_compression = true;
        }
    }
    for (page, data) in pages {
        let sid = doc.add_object(lopdf::Stream::new(Dictionary::new(), data));
        if let Ok(d) = doc.get_dictionary_mut(page) {
            d.set("Contents", Object::Reference(sid));
        }
    }
    for (loc, (converted, used)) in font_use {
        if let Some(fd) = font_dict_mut(doc, loc) {
            for n in converted.difference(&used) {
                fd.remove(n);
            }
        }
    }
    doc.prune_objects();
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Stream};

    /// One page with the embedded slug font (/F1) and a non-embedded Helvetica (/F2).
    fn doc_with(content: &str) -> (Document, ObjectId) {
        let mut doc = Document::with_version("1.6");
        let f1 = crate::fonts::make_font(&mut doc);
        let f2 = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let res = dictionary! { "Font" => dictionary! { "F1" => f1, "F2" => f2 } };
        let c = doc.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()],
            "Resources" => res, "Contents" => c,
        });
        doc.objects.insert(pages, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
        let cat = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", cat);
        (doc, page)
    }

    fn ops(doc: &Document, page: ObjectId) -> Vec<String> {
        let c = Content::decode(&doc.get_page_content(page)).unwrap();
        c.operations.iter().map(|o| o.operator.clone()).collect()
    }

    fn fonts(doc: &Document, page: ObjectId) -> Vec<String> {
        let d = doc.get_dictionary(page).unwrap();
        let r = d.get(b"Resources").unwrap().as_dict().unwrap();
        r.get(b"Font").unwrap().as_dict().unwrap().iter().map(|(k, _)| String::from_utf8_lossy(k).into_owned()).collect()
    }

    #[test]
    fn fill_becomes_paths_and_font_goes() {
        let (mut doc, page) = doc_with("0 0 0 1 k BT /F1 12 Tf 10 20 Td (H\\341rok) Tj ET");
        let st = text_to_curves(&mut doc);
        assert_eq!(st.glyphs, 5);
        assert!(st.kept.is_empty());
        let o = ops(&doc, page);
        assert!(!o.iter().any(|x| x == "BT" || x == "Tj" || x == "Tf"), "{o:?}");
        assert_eq!(o.iter().filter(|x| *x == "f").count(), 5);
        assert_eq!(o[0], "k"); // the color stays
        assert!(fonts(&doc, page) == vec!["F2".to_string()]);
    }

    #[test]
    fn glyph_lands_where_the_text_was() {
        // "l" at x = 100: its outline must start right of 100 and stay within one advance
        let (mut doc, page) = doc_with("BT /F1 100 Tf 100 10 Td (l) Tj ET");
        text_to_curves(&mut doc);
        let c = Content::decode(&doc.get_page_content(page)).unwrap();
        let cm = c.operations.iter().find(|o| o.operator == "cm").unwrap();
        let m: Vec<f64> = cm.operands.iter().map(|o| num(o).unwrap()).collect();
        assert!((m[0] - 0.1).abs() < 1e-6 && (m[3] - 0.1).abs() < 1e-6, "{m:?}");
        assert_eq!((m[4], m[5]), (100.0, 10.0));
    }

    #[test]
    fn kerning_and_spacing_move_the_next_glyph() {
        let (mut doc, page) = doc_with("BT /F1 10 Tf 2 Tc [(a) -1000 (a)] TJ ET");
        text_to_curves(&mut doc);
        let c = Content::decode(&doc.get_page_content(page)).unwrap();
        let xs: Vec<f64> = c.operations.iter().filter(|o| o.operator == "cm").map(|o| num(&o.operands[4]).unwrap()).collect();
        let w = crate::fonts::text_width("a", 10.0);
        assert!((xs[1] - (w + 2.0 + 10.0)).abs() < 1e-3, "{xs:?} {w}");
    }

    #[test]
    fn stroke_and_clip() {
        let (mut doc, page) = doc_with("BT /F1 12 Tf 1 Tr (A) Tj ET BT /F1 12 Tf 7 Tr (B) Tj ET 0 g 0 0 200 100 re f");
        text_to_curves(&mut doc);
        let o = ops(&doc, page);
        assert!(o.contains(&"S".to_string()));
        let w = o.iter().position(|x| x == "W").expect("clip");
        assert_eq!(o[w + 1], "n");
        assert!(w < o.iter().position(|x| x == "re").unwrap());
    }

    #[test]
    fn missing_font_stays_text() {
        let (mut doc, page) = doc_with("BT /F2 12 Tf 10 10 Td (Hi) Tj /F1 12 Tf (yo) Tj ET");
        let st = text_to_curves(&mut doc);
        assert_eq!(st.glyphs, 2);
        assert!(st.kept.contains("Helvetica"));
        let o = ops(&doc, page);
        assert_eq!(o.iter().filter(|x| *x == "BT").count(), 1);
        assert!(o.contains(&"Tf".to_string()) && o.contains(&"Tm".to_string()));
        assert_eq!(fonts(&doc, page), vec!["F2".to_string()]);
    }

    #[test]
    fn content_without_convertible_text_is_untouched() {
        let src = "BT /F2 12 Tf 10 10 Td (Hi) Tj ET";
        let (mut doc, page) = doc_with(src);
        let st = text_to_curves(&mut doc);
        assert_eq!(st.glyphs, 0);
        assert_eq!(doc.get_page_content(page).trim_ascii_end(), src.as_bytes());
    }
}
