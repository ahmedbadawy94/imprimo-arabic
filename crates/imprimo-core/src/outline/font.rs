//! Fonts of a PDF as the text-to-outlines conversion needs them: how a string splits into
//! character codes, the width of each code and the outline of its glyph.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object};
use ttf_parser::{GlyphId, OutlineBuilder, Tag};

use super::names::{encoding_name, unicode, Base};
use super::type1::Type1;
use super::{transform_path, Path, Seg};
use crate::pdf::{as_array, as_dict, as_name, dict_get, num};

pub enum Glyph {
    /// Outline in text space units (1 = font size), FontMatrix applied.
    Path(Path),
    /// A Type 3 glyph: its content and the FontMatrix to place it.
    Ops(Vec<Operation>, [f64; 6]),
}

enum Prog {
    Sfnt(Vec<u8>),
    Cff(Vec<u8>),
    Type1(Type1),
    Type3 { matrix: [f64; 6], procs: HashMap<String, Option<Vec<Operation>>> },
}

enum Codes {
    OneByte,
    Identity,
    CMap { ranges: Vec<(usize, Vec<u8>, Vec<u8>)>, cids: Vec<(u32, u32, u32)> },
}

pub struct Font {
    pub name: String,
    prog: Option<Prog>,
    codes: Codes,
    cid: bool,
    symbolic: bool,
    /// simple fonts: glyph name per code from /Encoding (None = the font's own encoding)
    names: Vec<Option<String>>,
    explicit_encoding: bool,
    first_char: u32,
    widths: Vec<f64>,
    missing_width: f64,
    cid_widths: HashMap<u32, f64>,
    dw: f64,
    cid_to_gid: Option<Vec<u16>>,
    width_scale: f64,
    cache: RefCell<HashMap<u32, Option<Rc<Glyph>>>>,
}

fn stream_data(doc: &Document, o: &Object) -> Option<Vec<u8>> {
    match crate::pdf::deref(doc, o) {
        Object::Stream(s) => {
            if s.dict.has(b"Filter") {
                s.decompressed_content().ok()
            } else {
                Some(s.content.clone())
            }
        }
        _ => None,
    }
}

fn matrix_of(doc: &Document, d: &Dictionary) -> Option<[f64; 6]> {
    let a = dict_get(doc, d, b"FontMatrix").and_then(|o| as_array(doc, o))?;
    let v: Vec<f64> = a.iter().filter_map(|o| num(crate::pdf::deref(doc, o))).collect();
    if v.len() == 6 { Some([v[0], v[1], v[2], v[3], v[4], v[5]]) } else { None }
}

struct Pen {
    path: Path,
    open: bool,
    x: f64,
    y: f64,
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.open {
            self.path.push(Seg::Z);
        }
        self.path.push(Seg::M(x as f64, y as f64));
        self.open = true;
        (self.x, self.y) = (x as f64, y as f64);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.push(Seg::L(x as f64, y as f64));
        (self.x, self.y) = (x as f64, y as f64);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1, x, y) = (x1 as f64, y1 as f64, x as f64, y as f64);
        let c1 = (self.x + 2.0 / 3.0 * (x1 - self.x), self.y + 2.0 / 3.0 * (y1 - self.y));
        let c2 = (x + 2.0 / 3.0 * (x1 - x), y + 2.0 / 3.0 * (y1 - y));
        self.path.push(Seg::C(c1.0, c1.1, c2.0, c2.1, x, y));
        (self.x, self.y) = (x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.push(Seg::C(x1 as f64, y1 as f64, x2 as f64, y2 as f64, x as f64, y as f64));
        (self.x, self.y) = (x as f64, y as f64);
    }
    fn close(&mut self) {
        if self.open {
            self.path.push(Seg::Z);
            self.open = false;
        }
    }
}

fn pen() -> Pen {
    Pen { path: vec![], open: false, x: 0.0, y: 0.0 }
}

fn cff_matrix(c: &ttf_parser::cff::Table) -> [f64; 6] {
    let m = c.matrix();
    [m.sx as f64, m.ky as f64, m.kx as f64, m.sy as f64, m.tx as f64, m.ty as f64]
}

fn cff_outline(c: &ttf_parser::cff::Table, gid: u16) -> Option<Path> {
    let mut p = pen();
    match c.outline(GlyphId(gid), &mut p) {
        Ok(_) | Err(ttf_parser::CFFError::ZeroBBox) => {}
        Err(_) => return None,
    }
    p.close();
    Some(transform_path(&p.path, &cff_matrix(c)))
}

/// CID → glyph index of a CID-keyed CFF (None when the CFF is not CID-keyed).
fn cff_cid_gid(c: &ttf_parser::cff::Table, cid: u32) -> Option<u16> {
    c.glyph_cid(GlyphId(0))?;
    (0..c.number_of_glyphs()).find(|&g| c.glyph_cid(GlyphId(g)) == Some(cid as u16))
}

struct Sfnt<'a> {
    raw: ttf_parser::RawFace<'a>,
}

impl<'a> Sfnt<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        ttf_parser::RawFace::parse(data, 0).ok().map(|raw| Sfnt { raw })
    }
    fn table(&self, t: &[u8; 4]) -> Option<&'a [u8]> {
        self.raw.table(Tag::from_bytes(t))
    }
    fn cff(&self) -> Option<ttf_parser::cff::Table<'a>> {
        ttf_parser::cff::Table::parse(self.table(b"CFF ")?)
    }
    fn num_glyphs(&self) -> Option<u16> {
        ttf_parser::maxp::Table::parse(self.table(b"maxp")?).map(|m| m.number_of_glyphs.get())
    }
    fn outline(&self, gid: u16) -> Option<Path> {
        if let Some(c) = self.cff() {
            return cff_outline(&c, gid);
        }
        let head = ttf_parser::head::Table::parse(self.table(b"head")?)?;
        let maxp = ttf_parser::maxp::Table::parse(self.table(b"maxp")?)?;
        let loca = ttf_parser::loca::Table::parse(maxp.number_of_glyphs, head.index_to_location_format, self.table(b"loca")?)?;
        let glyf = ttf_parser::glyf::Table::parse(loca, self.table(b"glyf")?)?;
        let mut p = pen();
        glyf.outline(GlyphId(gid), &mut p);
        p.close();
        let s = 1.0 / head.units_per_em.max(1) as f64;
        Some(transform_path(&p.path, &[s, 0.0, 0.0, s, 0.0, 0.0]))
    }
    fn cmap(&self, platform: u16, encoding: u16, cp: u32) -> Option<u16> {
        let cmap = ttf_parser::cmap::Table::parse(self.table(b"cmap")?)?;
        for st in cmap.subtables {
            let pid = match st.platform_id {
                ttf_parser::PlatformId::Unicode => 0,
                ttf_parser::PlatformId::Macintosh => 1,
                ttf_parser::PlatformId::Iso => 2,
                ttf_parser::PlatformId::Windows => 3,
                ttf_parser::PlatformId::Custom => 4,
            };
            let matches = pid == platform && st.encoding_id == encoding || (platform == 3 && encoding == 1 && pid == 0);
            if matches {
                if let Some(g) = st.glyph_index(cp).filter(|g| g.0 != 0) {
                    return Some(g.0);
                }
            }
        }
        None
    }
    fn has_cmap(&self, platform: u16, encoding: u16) -> bool {
        let Some(cmap) = self.table(b"cmap").and_then(ttf_parser::cmap::Table::parse) else { return false };
        cmap.subtables.into_iter().any(|st| {
            let pid = match st.platform_id {
                ttf_parser::PlatformId::Macintosh => 1,
                ttf_parser::PlatformId::Windows => 3,
                ttf_parser::PlatformId::Unicode => 0,
                _ => 9,
            };
            pid == platform && st.encoding_id == encoding
        })
    }
    fn by_name(&self, name: &str) -> Option<u16> {
        if let Some(c) = self.cff() {
            if let Some(g) = c.glyph_index_by_name(name) {
                return Some(g.0);
            }
        }
        ttf_parser::post::Table::parse(self.table(b"post")?)?.glyph_index_by_name(name).map(|g| g.0)
    }
}

/// Codespace ranges and CID mappings of an embedded CMap stream.
fn parse_cmap(data: &[u8]) -> Option<Codes> {
    let text = String::from_utf8_lossy(data);
    let hex = |s: &str| -> Option<Vec<u8>> {
        let s = s.trim().trim_start_matches('<').trim_end_matches('>');
        if s.len() % 2 != 0 {
            return None;
        }
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
    };
    let val = |b: &[u8]| b.iter().fold(0u32, |a, &x| (a << 8) | x as u32);
    let mut ranges = vec![];
    let mut cids = vec![];
    let mut identity = false;
    let mut rest = text.as_ref();
    while let Some(p) = rest.find("begin") {
        rest = &rest[p + 5..];
        let kind = rest.split_whitespace().next().unwrap_or("");
        let end = rest.find(&format!("end{kind}")).unwrap_or(rest.len());
        let body = &rest[kind.len().min(end)..end];
        let toks: Vec<&str> = body.split(|c: char| c.is_whitespace() || c == '>' || c == '<').filter(|t| !t.is_empty()).collect();
        match kind {
            "codespacerange" => {
                for ch in toks.chunks(2) {
                    if let [a, b] = ch {
                        let (lo, hi) = (hex(a)?, hex(b)?);
                        ranges.push((lo.len(), lo, hi));
                    }
                }
            }
            "cidrange" => {
                for ch in toks.chunks(3) {
                    if let [a, b, c] = ch {
                        cids.push((val(&hex(a)?), val(&hex(b)?), c.parse().ok()?));
                    }
                }
            }
            "cidchar" => {
                for ch in toks.chunks(2) {
                    if let [a, c] = ch {
                        let v = val(&hex(a)?);
                        cids.push((v, v, c.parse().ok()?));
                    }
                }
            }
            _ => {}
        }
        rest = &rest[end..];
    }
    if text.contains("/Identity-H") && text.contains("usecmap") {
        identity = true;
    }
    if ranges.is_empty() {
        return if identity { Some(Codes::Identity) } else { None };
    }
    if identity && cids.is_empty() {
        return Some(Codes::Identity);
    }
    Some(Codes::CMap { ranges, cids })
}

/// Type 3 glyph content: d0/d1 dropped (and colors for d1 glyphs); None when it uses
/// named resources (images, patterns …), which would not resolve on the page.
fn type3_ops(data: &[u8]) -> Option<Vec<Operation>> {
    let content = Content::decode(data).ok()?;
    if super::lost_inline_image(&content) {
        return None;
    }
    let mut uncolored = false;
    let mut out = vec![];
    for op in content.operations {
        match op.operator.as_str() {
            "d0" => {}
            "d1" => uncolored = true,
            "Do" | "gs" | "sh" | "Tf" | "BDC" | "DP" => return None,
            "cs" | "CS" | "scn" | "SCN" | "sc" | "SC" | "g" | "G" | "rg" | "RG" | "k" | "K" if uncolored => {}
            "cs" | "CS" => {
                let dev = matches!(op.operands.first(), Some(Object::Name(n)) if n.starts_with(b"Device"));
                if !dev {
                    return None;
                }
                out.push(op);
            }
            _ => out.push(op),
        }
    }
    Some(out)
}

impl Font {
    pub fn load(doc: &Document, fd: &Dictionary) -> Font {
        let sub = dict_get(doc, fd, b"Subtype").and_then(|o| as_name(doc, o)).unwrap_or_default();
        let base = dict_get(doc, fd, b"BaseFont")
            .or_else(|| dict_get(doc, fd, b"Name"))
            .and_then(|o| as_name(doc, o))
            .unwrap_or_else(|| if sub == "Type3" { "Type 3".into() } else { "?".into() });
        let name = base.split_once('+').filter(|(p, _)| p.len() == 6).map(|(_, n)| n.to_string()).unwrap_or(base);
        let mut f = Font {
            name,
            prog: None,
            codes: Codes::OneByte,
            cid: false,
            symbolic: false,
            names: vec![None; 256],
            explicit_encoding: false,
            first_char: 0,
            widths: vec![],
            missing_width: 0.0,
            cid_widths: HashMap::new(),
            dw: 1000.0,
            cid_to_gid: None,
            width_scale: 0.001,
            cache: RefCell::new(HashMap::new()),
        };
        if sub == "Type0" {
            f.cid = true;
            f.codes = match dict_get(doc, fd, b"Encoding") {
                Some(Object::Name(n)) if n == b"Identity-H" => Codes::Identity,
                Some(o @ Object::Stream(_)) => {
                    let vertical = as_dict(doc, o).and_then(|d| dict_get(doc, d, b"WMode")).and_then(num).unwrap_or(0.0) == 1.0;
                    match stream_data(doc, o).and_then(|d| parse_cmap(&d)) {
                        Some(c) if !vertical => c,
                        _ => return f,
                    }
                }
                _ => return f, // Identity-V and the predefined CJK CMaps stay text
            };
            let Some(desc) = dict_get(doc, fd, b"DescendantFonts").and_then(|o| as_array(doc, o)).and_then(|a| a.first()).and_then(|o| as_dict(doc, o))
            else {
                return f;
            };
            if let Some(dw) = dict_get(doc, desc, b"DW").and_then(num) {
                f.dw = dw;
            }
            if let Some(w) = dict_get(doc, desc, b"W").and_then(|o| as_array(doc, o)) {
                let w: Vec<&Object> = w.iter().map(|o| crate::pdf::deref(doc, o)).collect();
                let mut i = 0;
                while i < w.len() {
                    let Some(c0) = num(w[i]) else { break };
                    match w.get(i + 1) {
                        Some(Object::Array(list)) => {
                            for (k, o) in list.iter().enumerate() {
                                if let Some(v) = num(crate::pdf::deref(doc, o)) {
                                    f.cid_widths.insert(c0 as u32 + k as u32, v);
                                }
                            }
                            i += 2;
                        }
                        Some(o) => {
                            let (Some(c1), Some(v)) = (num(o), w.get(i + 2).and_then(|o| num(o))) else { break };
                            for c in c0 as u32..=(c1 as u32).min(c0 as u32 + 65535) {
                                f.cid_widths.insert(c, v);
                            }
                            i += 3;
                        }
                        None => break,
                    }
                }
            }
            match dict_get(doc, desc, b"CIDToGIDMap") {
                Some(o @ Object::Stream(_)) => {
                    f.cid_to_gid = stream_data(doc, o).map(|d| d.chunks(2).map(|c| ((c[0] as u16) << 8) | *c.get(1).unwrap_or(&0) as u16).collect());
                }
                _ => {}
            }
            if let Some(d) = dict_get(doc, desc, b"FontDescriptor").and_then(|o| as_dict(doc, o)) {
                f.prog = Self::program(doc, d);
            }
            return f;
        }

        // simple fonts
        f.first_char = dict_get(doc, fd, b"FirstChar").and_then(num).unwrap_or(0.0) as u32;
        f.widths = dict_get(doc, fd, b"Widths")
            .and_then(|o| as_array(doc, o))
            .map(|a| a.iter().map(|o| num(crate::pdf::deref(doc, o)).unwrap_or(0.0)).collect())
            .unwrap_or_default();
        let desc = dict_get(doc, fd, b"FontDescriptor").and_then(|o| as_dict(doc, o));
        if let Some(d) = desc {
            f.missing_width = dict_get(doc, d, b"MissingWidth").and_then(num).unwrap_or(0.0);
            let flags = dict_get(doc, d, b"Flags").and_then(num).unwrap_or(0.0) as i64;
            f.symbolic = flags & 4 != 0;
        }
        let truetype = sub == "TrueType";
        let mut base_enc = if truetype && !f.symbolic { Some(Base::Standard) } else { None };
        match dict_get(doc, fd, b"Encoding") {
            Some(Object::Name(n)) => {
                f.explicit_encoding = true;
                base_enc = match n.as_slice() {
                    b"WinAnsiEncoding" => Some(Base::WinAnsi),
                    b"MacRomanEncoding" => Some(Base::MacRoman),
                    b"StandardEncoding" => Some(Base::Standard),
                    _ => base_enc,
                };
            }
            Some(Object::Dictionary(e)) => {
                f.explicit_encoding = true;
                if let Some(n) = dict_get(doc, e, b"BaseEncoding").and_then(|o| as_name(doc, o)) {
                    base_enc = match n.as_str() {
                        "WinAnsiEncoding" => Some(Base::WinAnsi),
                        "MacRomanEncoding" => Some(Base::MacRoman),
                        "StandardEncoding" => Some(Base::Standard),
                        _ => base_enc,
                    };
                }
                if let Some(b) = base_enc {
                    for c in 0..=255u8 {
                        f.names[c as usize] = encoding_name(b, c).map(String::from);
                    }
                }
                if let Some(diffs) = dict_get(doc, e, b"Differences").and_then(|o| as_array(doc, o)) {
                    let mut code = 0usize;
                    for o in diffs {
                        match crate::pdf::deref(doc, o) {
                            Object::Integer(i) => code = (*i).clamp(0, 255) as usize,
                            Object::Name(n) => {
                                if code < 256 {
                                    f.names[code] = Some(String::from_utf8_lossy(n).into_owned());
                                }
                                code += 1;
                            }
                            _ => {}
                        }
                    }
                }
                base_enc = None; // names already filled in
            }
            _ => {}
        }
        if let Some(b) = base_enc {
            for c in 0..=255u8 {
                f.names[c as usize] = encoding_name(b, c).map(String::from);
            }
        }
        if sub == "Type3" {
            let matrix = matrix_of(doc, fd).unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
            f.width_scale = matrix[0];
            let mut procs = HashMap::new();
            if let Some(cp) = dict_get(doc, fd, b"CharProcs").and_then(|o| as_dict(doc, o)) {
                for (k, v) in cp.iter() {
                    let ops = stream_data(doc, v).and_then(|d| type3_ops(&d));
                    procs.insert(String::from_utf8_lossy(k).into_owned(), ops);
                }
            }
            f.prog = Some(Prog::Type3 { matrix, procs });
            return f;
        }
        if let Some(d) = desc {
            f.prog = Self::program(doc, d);
        }
        f
    }

    fn program(doc: &Document, d: &Dictionary) -> Option<Prog> {
        if let Some(o) = dict_get(doc, d, b"FontFile2") {
            return stream_data(doc, o).filter(|b| Sfnt::parse(b).is_some()).map(Prog::Sfnt);
        }
        if let Some(o) = dict_get(doc, d, b"FontFile3") {
            let sub = as_dict(doc, o).and_then(|s| dict_get(doc, s, b"Subtype")).and_then(|n| as_name(doc, n)).unwrap_or_default();
            let data = stream_data(doc, o)?;
            return if sub == "OpenType" {
                Sfnt::parse(&data).is_some().then_some(Prog::Sfnt(data))
            } else {
                ttf_parser::cff::Table::parse(&data).is_some().then_some(Prog::Cff(data))
            };
        }
        if let Some(o) = dict_get(doc, d, b"FontFile") {
            return stream_data(doc, o).and_then(|b| Type1::parse(&b)).map(Prog::Type1);
        }
        None
    }

    pub fn convertible(&self) -> bool {
        self.prog.is_some()
    }

    /// The string split into (code, byte length).
    pub fn codes(&self, s: &[u8]) -> Vec<(u32, usize)> {
        match &self.codes {
            Codes::OneByte => s.iter().map(|&b| (b as u32, 1)).collect(),
            Codes::Identity => s.chunks(2).map(|c| (((c[0] as u32) << 8) | *c.get(1).unwrap_or(&0) as u32, 2)).collect(),
            Codes::CMap { ranges, .. } => {
                let mut out = vec![];
                let mut i = 0;
                while i < s.len() {
                    let mut len = 0;
                    for (n, lo, hi) in ranges {
                        if i + n <= s.len() && (0..*n).all(|k| s[i + k] >= lo[k] && s[i + k] <= hi[k]) {
                            len = *n;
                            break;
                        }
                    }
                    let len = if len == 0 { ranges.iter().map(|r| r.0).min().unwrap_or(1).min(s.len() - i) } else { len };
                    out.push((s[i..i + len].iter().fold(0u32, |a, &x| (a << 8) | x as u32), len));
                    i += len;
                }
                out
            }
        }
    }

    fn cid_of(&self, code: u32) -> u32 {
        match &self.codes {
            Codes::CMap { cids, .. } => cids.iter().find(|(lo, hi, _)| code >= *lo && code <= *hi).map(|(lo, _, c)| c + code - lo).unwrap_or(0),
            _ => code,
        }
    }

    /// Advance width in text space units (1 = font size).
    pub fn width(&self, code: u32) -> f64 {
        if self.cid {
            let cid = self.cid_of(code);
            return self.cid_widths.get(&cid).copied().unwrap_or(self.dw) * 0.001;
        }
        let w = code.checked_sub(self.first_char).and_then(|i| self.widths.get(i as usize)).copied().unwrap_or(self.missing_width);
        w * self.width_scale
    }

    pub fn glyph(&self, code: u32) -> Option<Rc<Glyph>> {
        if let Some(g) = self.cache.borrow().get(&code) {
            return g.clone();
        }
        let g = self.make_glyph(code).map(Rc::new);
        self.cache.borrow_mut().insert(code, g.clone());
        g
    }

    fn make_glyph(&self, code: u32) -> Option<Glyph> {
        let prog = self.prog.as_ref()?;
        let name = if self.cid { None } else { self.names.get(code as usize).and_then(|n| n.as_deref()) };
        match prog {
            Prog::Type3 { matrix, procs } => {
                let ops = procs.get(name?)?.clone()?;
                Some(Glyph::Ops(ops, *matrix))
            }
            Prog::Type1(t) => {
                let builtin;
                let n = match name {
                    Some(n) if t.has(n) => n,
                    _ => {
                        builtin = t.builtin_name(code as u8)?;
                        builtin.as_str()
                    }
                };
                let p = t.outline(n)?;
                Some(Glyph::Path(transform_path(&p, &t.matrix)))
            }
            Prog::Cff(data) => {
                let c = ttf_parser::cff::Table::parse(data)?;
                let gid = if self.cid {
                    let cid = self.cid_of(code);
                    cff_cid_gid(&c, cid).unwrap_or(cid as u16)
                } else {
                    name.and_then(|n| c.glyph_index_by_name(n)).or_else(|| c.glyph_index(code as u8)).map(|g| g.0)?
                };
                cff_outline(&c, gid).map(Glyph::Path)
            }
            Prog::Sfnt(data) => {
                let s = Sfnt::parse(data)?;
                let gid = if self.cid {
                    let cid = self.cid_of(code);
                    match &self.cid_to_gid {
                        Some(m) => *m.get(cid as usize)?,
                        None => s.cff().and_then(|c| cff_cid_gid(&c, cid)).unwrap_or(cid as u16),
                    }
                } else {
                    self.sfnt_simple_gid(&s, code, name)?
                };
                if s.num_glyphs().is_some_and(|n| gid >= n) {
                    return None;
                }
                s.outline(gid).map(Glyph::Path)
            }
        }
    }

    /// PDF 32000 9.6.6.4 (TrueType encodings), with the usual fallbacks of viewers.
    fn sfnt_simple_gid(&self, s: &Sfnt, code: u32, name: Option<&str>) -> Option<u16> {
        let has31 = s.has_cmap(3, 1);
        if let Some(n) = name {
            if has31 && (self.explicit_encoding || !self.symbolic) {
                if let Some(g) = unicode(n).and_then(|u| s.cmap(3, 1, u)) {
                    return Some(g);
                }
            }
            if let Some(g) = s.by_name(n) {
                return Some(g);
            }
        }
        for off in [0, 0xF000, 0xF100, 0xF200] {
            if let Some(g) = s.cmap(3, 0, code + off) {
                return Some(g);
            }
        }
        if let Some(g) = s.cmap(1, 0, code) {
            return Some(g);
        }
        if has31 {
            if let Some(g) = s.cmap(3, 1, code) {
                return Some(g);
            }
        }
        // a subset without a usable cmap: codes are often glyph indexes
        if !s.has_cmap(3, 1) && !s.has_cmap(3, 0) && !s.has_cmap(1, 0) && code > 0 {
            return Some(code as u16);
        }
        None
    }
}
