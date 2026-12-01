//! Embedded Type 1 fonts (FontFile): eexec decryption, Subrs and CharStrings, and a
//! Type 1 charstring interpreter (flex, hint replacement and seac included).

use std::collections::HashMap;

use super::{Path, Seg};
use crate::outline::names::{encoding_name, Base};

pub struct Type1 {
    pub matrix: [f64; 6],
    /// The font's own encoding (code → glyph name); None = StandardEncoding
    pub encoding: Option<HashMap<u8, String>>,
    subrs: Vec<Vec<u8>>,
    glyphs: HashMap<String, Vec<u8>>,
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | 0)
}

fn is_delim(b: u8) -> bool {
    is_ws(b) || matches!(b, b'/' | b'[' | b']' | b'{' | b'}' | b'(' | b')' | b'<' | b'>')
}

/// A tiny PostScript tokenizer: enough for the parts of a Type 1 font we read.
struct Toks<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Toks<'a> {
    fn skip_ws(&mut self) {
        while self.p < self.d.len() {
            if is_ws(self.d[self.p]) {
                self.p += 1;
            } else if self.d[self.p] == b'%' {
                while self.p < self.d.len() && self.d[self.p] != b'\n' && self.d[self.p] != b'\r' {
                    self.p += 1;
                }
            } else {
                break;
            }
        }
    }

    fn next(&mut self) -> Option<&'a [u8]> {
        self.skip_ws();
        if self.p >= self.d.len() {
            return None;
        }
        let start = self.p;
        let c = self.d[self.p];
        if matches!(c, b'[' | b']' | b'{' | b'}') {
            self.p += 1;
            return Some(&self.d[start..self.p]);
        }
        if c == b'(' {
            let mut depth = 0;
            while self.p < self.d.len() {
                match self.d[self.p] {
                    b'\\' => self.p += 1,
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            self.p += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                self.p += 1;
            }
            return Some(&self.d[start..self.p.min(self.d.len())]);
        }
        self.p += 1;
        while self.p < self.d.len() && !is_delim(self.d[self.p]) {
            self.p += 1;
        }
        Some(&self.d[start..self.p])
    }

    fn int(&mut self) -> Option<i64> {
        std::str::from_utf8(self.next()?).ok()?.parse().ok()
    }

    /// `len RD <len bytes>` (RD is any token, e.g. `RD` or `-|`), one space before the data.
    fn binary(&mut self, len: usize) -> Option<&'a [u8]> {
        self.next()?;
        let start = self.p + 1;
        let end = start.checked_add(len)?;
        if end > self.d.len() {
            return None;
        }
        self.p = end;
        Some(&self.d[start..end])
    }
}

fn decrypt(data: &[u8], mut r: u16, skip: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &c in data {
        out.push(c ^ (r >> 8) as u8);
        r = (c as u16).wrapping_add(r).wrapping_mul(52845).wrapping_add(22719);
    }
    if out.len() >= skip { out.split_off(skip) } else { vec![] }
}

fn unhex(data: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = data
        .iter()
        .filter_map(|c| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        })
        .collect();
    digits.chunks(2).map(|p| (p[0] << 4) | p.get(1).copied().unwrap_or(0)).collect()
}

impl Type1 {
    pub fn parse(data: &[u8]) -> Option<Type1> {
        // PFB segments (rare in PDFs): drop the 6-byte headers
        let data: Vec<u8> = if data.first() == Some(&0x80) {
            let mut out = vec![];
            let mut p = 0;
            while p + 6 <= data.len() && data[p] == 0x80 && data[p + 1] != 3 {
                let len = u32::from_le_bytes([data[p + 2], data[p + 3], data[p + 4], data[p + 5]]) as usize;
                let end = (p + 6 + len).min(data.len());
                out.extend_from_slice(&data[p + 6..end]);
                p = end;
            }
            out
        } else {
            data.to_vec()
        };
        let ee = find(&data, b"eexec", 0)?;
        let clear = &data[..ee];
        let mut p = ee + 5;
        while p < data.len() && is_ws(data[p]) {
            p += 1;
        }
        let enc = &data[p..];
        let hex = enc.len() >= 4 && enc[..4].iter().all(|c| c.is_ascii_hexdigit());
        let private = if hex { decrypt(&unhex(enc), 55665, 4) } else { decrypt(enc, 55665, 4) };

        let mut t = Type1 { matrix: [0.001, 0.0, 0.0, 0.001, 0.0, 0.0], encoding: None, subrs: vec![], glyphs: HashMap::new() };
        if let Some(m) = find(clear, b"/FontMatrix", 0) {
            let mut tk = Toks { d: clear, p: m + 11 };
            if tk.next() == Some(b"[") || tk.next() == Some(b"{") {
                let mut v = vec![];
                while let Some(x) = tk.next() {
                    match std::str::from_utf8(x).ok().and_then(|s| s.parse::<f64>().ok()) {
                        Some(f) => v.push(f),
                        None => break,
                    }
                }
                if v.len() == 6 {
                    t.matrix = [v[0], v[1], v[2], v[3], v[4], v[5]];
                }
            }
        }
        if let Some(e) = find(clear, b"/Encoding", 0) {
            let mut tk = Toks { d: clear, p: e + 9 };
            if tk.next() != Some(b"StandardEncoding") {
                let mut map = HashMap::new();
                // … dup <code> /<name> put …
                while let Some(tok) = tk.next() {
                    if tok == b"def" || tok == b"readonly" {
                        break;
                    }
                    if tok == b"dup" {
                        let save = tk.p;
                        if let (Some(code), Some(nm)) = (tk.int(), tk.next()) {
                            if let Some(nm) = nm.strip_prefix(b"/") {
                                if (0..256).contains(&code) {
                                    map.insert(code as u8, String::from_utf8_lossy(nm).into_owned());
                                }
                                continue;
                            }
                        }
                        tk.p = save;
                    }
                }
                t.encoding = Some(map);
            }
        }

        let mut len_iv = 4usize;
        let mut no_crypt = false;
        if let Some(l) = find(&private, b"/lenIV", 0) {
            let mut tk = Toks { d: &private, p: l + 6 };
            match tk.int() {
                Some(-1) => no_crypt = true,
                Some(n) if n >= 0 => len_iv = n as usize,
                _ => {}
            }
        }
        let cs = |b: &[u8]| if no_crypt { b.to_vec() } else { decrypt(b, 4330, len_iv) };
        if let Some(s) = find(&private, b"/Subrs", 0) {
            let mut tk = Toks { d: &private, p: s + 6 };
            let n = tk.int().unwrap_or(0).clamp(0, 65535) as usize;
            t.subrs = vec![vec![]; n];
            // dup <index> <len> RD <bin> NP
            let limit = find(&private, b"/CharStrings", s).unwrap_or(private.len());
            while tk.p < limit {
                let Some(tok) = tk.next() else { break };
                if tok != b"dup" {
                    continue;
                }
                let (Some(i), Some(len)) = (tk.int(), tk.int()) else { continue };
                let Some(bin) = tk.binary(len.max(0) as usize) else { break };
                if (i as usize) < t.subrs.len() && i >= 0 {
                    t.subrs[i as usize] = cs(bin);
                }
            }
        }
        let c = find(&private, b"/CharStrings", 0)?;
        let mut tk = Toks { d: &private, p: c + 12 };
        tk.int();
        while let Some(tok) = tk.next() {
            if tok == b"end" && !t.glyphs.is_empty() {
                break;
            }
            let Some(nm) = tok.strip_prefix(b"/") else { continue };
            let save = tk.p;
            let Some(len) = tk.int() else {
                tk.p = save;
                continue;
            };
            let Some(bin) = tk.binary(len.max(0) as usize) else { break };
            t.glyphs.insert(String::from_utf8_lossy(nm).into_owned(), cs(bin));
        }
        if t.glyphs.is_empty() { None } else { Some(t) }
    }

    pub fn has(&self, name: &str) -> bool {
        self.glyphs.contains_key(name)
    }

    /// The glyph name of a code in the font's own encoding.
    pub fn builtin_name(&self, code: u8) -> Option<String> {
        match &self.encoding {
            Some(m) => m.get(&code).cloned(),
            None => encoding_name(Base::Standard, code).map(String::from),
        }
    }

    /// Outline in glyph space (character units; FontMatrix not applied).
    pub fn outline(&self, name: &str) -> Option<Path> {
        let data = self.glyphs.get(name)?;
        let mut st = Interp { font: self, path: vec![], x: 0.0, y: 0.0, open: false, sbx: 0.0, flex: None, ps: vec![], depth: 0 };
        st.run(data, &mut vec![], 0.0, 0.0);
        st.close();
        Some(st.path)
    }
}

struct Interp<'a> {
    font: &'a Type1,
    path: Path,
    x: f64,
    y: f64,
    open: bool,
    sbx: f64,
    flex: Option<Vec<(f64, f64)>>,
    ps: Vec<f64>,
    depth: u32,
}

impl Interp<'_> {
    fn close(&mut self) {
        if self.open {
            self.path.push(Seg::Z);
            self.open = false;
        }
    }

    fn move_to(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
        if let Some(f) = &mut self.flex {
            f.push((self.x, self.y));
            return;
        }
        self.close();
        self.path.push(Seg::M(self.x, self.y));
    }

    fn ensure_open(&mut self) {
        if !self.open {
            if !matches!(self.path.last(), Some(Seg::M(..))) {
                self.path.push(Seg::M(self.x, self.y));
            }
            self.open = true;
        }
    }

    fn line(&mut self, dx: f64, dy: f64) {
        self.ensure_open();
        self.x += dx;
        self.y += dy;
        self.path.push(Seg::L(self.x, self.y));
    }

    fn curve(&mut self, d: [f64; 6]) {
        self.ensure_open();
        let (x1, y1) = (self.x + d[0], self.y + d[1]);
        let (x2, y2) = (x1 + d[2], y1 + d[3]);
        let (x3, y3) = (x2 + d[4], y2 + d[5]);
        self.path.push(Seg::C(x1, y1, x2, y2, x3, y3));
        self.x = x3;
        self.y = y3;
    }

    /// Runs a charstring; returns false at endchar.
    fn run(&mut self, data: &[u8], stack: &mut Vec<f64>, dx: f64, dy: f64) -> bool {
        self.depth += 1;
        if self.depth > 16 {
            return false;
        }
        let mut i = 0;
        while i < data.len() {
            let v = data[i];
            i += 1;
            match v {
                32..=246 => stack.push(v as f64 - 139.0),
                247..=250 => {
                    let w = *data.get(i).unwrap_or(&0) as f64;
                    i += 1;
                    stack.push((v as f64 - 247.0) * 256.0 + w + 108.0);
                }
                251..=254 => {
                    let w = *data.get(i).unwrap_or(&0) as f64;
                    i += 1;
                    stack.push(-(v as f64 - 251.0) * 256.0 - w - 108.0);
                }
                255 => {
                    if i + 4 > data.len() {
                        return false;
                    }
                    stack.push(i32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as f64);
                    i += 4;
                }
                1 | 3 => stack.clear(), // hstem, vstem
                4 => {
                    let a = stack.last().copied().unwrap_or(0.0);
                    self.move_to(0.0, a);
                    stack.clear();
                }
                5 => {
                    if stack.len() >= 2 {
                        self.line(stack[0], stack[1]);
                    }
                    stack.clear();
                }
                6 => {
                    self.line(stack.first().copied().unwrap_or(0.0), 0.0);
                    stack.clear();
                }
                7 => {
                    self.line(0.0, stack.first().copied().unwrap_or(0.0));
                    stack.clear();
                }
                8 => {
                    if stack.len() >= 6 {
                        self.curve([stack[0], stack[1], stack[2], stack[3], stack[4], stack[5]]);
                    }
                    stack.clear();
                }
                9 => {
                    self.close();
                    stack.clear();
                }
                10 => {
                    let Some(n) = stack.pop() else { continue };
                    let Some(sub) = self.font.subrs.get(n as usize) else { continue };
                    let sub = sub.clone();
                    if !self.run(&sub, stack, dx, dy) {
                        self.depth -= 1;
                        return false;
                    }
                }
                11 => {
                    self.depth -= 1;
                    return true;
                }
                13 => {
                    // hsbw: sbx wx
                    if !stack.is_empty() {
                        self.sbx = stack[0];
                        self.x = stack[0] + dx;
                        self.y = dy;
                    }
                    stack.clear();
                }
                14 => {
                    self.close();
                    self.depth -= 1;
                    return false;
                }
                21 => {
                    if stack.len() >= 2 {
                        self.move_to(stack[0], stack[1]);
                    }
                    stack.clear();
                }
                22 => {
                    self.move_to(stack.first().copied().unwrap_or(0.0), 0.0);
                    stack.clear();
                }
                30 => {
                    if stack.len() >= 4 {
                        self.curve([0.0, stack[0], stack[1], stack[2], stack[3], 0.0]);
                    }
                    stack.clear();
                }
                31 => {
                    if stack.len() >= 4 {
                        self.curve([stack[0], 0.0, stack[1], stack[2], 0.0, stack[3]]);
                    }
                    stack.clear();
                }
                12 => {
                    let e = *data.get(i).unwrap_or(&255);
                    i += 1;
                    match e {
                        0 | 1 | 2 => stack.clear(), // dotsection, vstem3, hstem3
                        6 => {
                            // seac: asb adx ady bchar achar
                            if stack.len() >= 5 {
                                let (asb, adx, ady) = (stack[0], stack[1], stack[2]);
                                let base = encoding_name(Base::Standard, stack[3] as u8);
                                let accent = encoding_name(Base::Standard, stack[4] as u8);
                                stack.clear();
                                if let Some(g) = base.and_then(|n| self.font.glyphs.get(n)) {
                                    let g = g.clone();
                                    self.run(&g, &mut vec![], dx, dy);
                                    self.close();
                                }
                                let base_sbx = self.sbx;
                                if let Some(g) = accent.and_then(|n| self.font.glyphs.get(n)) {
                                    let g = g.clone();
                                    self.run(&g, &mut vec![], dx + base_sbx + adx - asb, dy + ady);
                                    self.close();
                                }
                            }
                            self.depth -= 1;
                            return false;
                        }
                        7 => {
                            // sbw: sbx sby wx wy
                            if stack.len() >= 2 {
                                self.sbx = stack[0];
                                self.x = stack[0] + dx;
                                self.y = stack[1] + dy;
                            }
                            stack.clear();
                        }
                        12 => {
                            if stack.len() >= 2 {
                                let b = stack.pop().unwrap();
                                let a = stack.pop().unwrap();
                                stack.push(if b != 0.0 { a / b } else { 0.0 });
                            }
                        }
                        16 => {
                            // callothersubr: args… n othersubr#
                            let Some(no) = stack.pop() else { continue };
                            let n = stack.pop().unwrap_or(0.0).max(0.0) as usize;
                            let n = n.min(stack.len());
                            let args: Vec<f64> = stack.split_off(stack.len() - n);
                            match no as i64 {
                                1 => self.flex = Some(vec![]),
                                2 => {}
                                0 => {
                                    let pts = self.flex.take().unwrap_or_default();
                                    if pts.len() >= 7 {
                                        let c = |k: usize| pts[k];
                                        self.ensure_open();
                                        let (a, b, e2) = (c(1), c(2), c(3));
                                        self.path.push(Seg::C(a.0, a.1, b.0, b.1, e2.0, e2.1));
                                        let (a, b, e2) = (c(4), c(5), c(6));
                                        self.path.push(Seg::C(a.0, a.1, b.0, b.1, e2.0, e2.1));
                                        self.x = e2.0;
                                        self.y = e2.1;
                                    }
                                    self.ps = vec![self.y - dy, self.x - dx];
                                }
                                3 => self.ps = vec![3.0],
                                _ => self.ps = args.iter().rev().copied().collect(),
                            }
                        }
                        17 => {
                            stack.push(self.ps.pop().unwrap_or(0.0));
                        }
                        33 => {
                            // setcurrentpoint
                            if stack.len() >= 2 {
                                self.x = stack[0] + dx;
                                self.y = stack[1] + dy;
                            }
                            stack.clear();
                        }
                        _ => stack.clear(),
                    }
                }
                _ => stack.clear(),
            }
        }
        self.depth -= 1;
        true
    }
}
