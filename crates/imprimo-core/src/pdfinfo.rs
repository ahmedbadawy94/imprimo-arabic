//! Detecting the PDF profile (PDF/X, PDF/A, output intent) and reading ICC profiles.

use lopdf::{Document, Object};

use crate::pdf::{as_array, as_dict, as_name, deref, dict_get, text_string};

pub const BUNDLED_ICC: &[u8] = include_bytes!("../assets/FOGRA39L_coated.icc");

/// key: (label, Info/GTS_PDFXVersion, Info/GTS_PDFXConformance, PDF version, family)
pub const STANDARDS: [(&str, &str, &str, Option<&str>, &str, &str); 5] = [
    ("x1a2001", "PDF/X-1a:2001", "PDF/X-1:2001", Some("PDF/X-1a:2001"), "1.3", "x1a"),
    ("x1a2003", "PDF/X-1a:2003", "PDF/X-1a:2003", None, "1.4", "x1a"),
    ("x32002", "PDF/X-3:2002", "PDF/X-3:2002", None, "1.3", "x3"),
    ("x32003", "PDF/X-3:2003", "PDF/X-3:2003", None, "1.4", "x3"),
    ("x4", "PDF/X-4", "PDF/X-4", None, "1.6", "x4"),
];

pub fn standard(key: &str) -> Option<&'static (&'static str, &'static str, &'static str, Option<&'static str>, &'static str, &'static str)> {
    STANDARDS.iter().find(|s| s.0 == key)
}

#[derive(Debug, Clone, PartialEq)]
pub struct IccInfo {
    pub desc: String,
    pub colorspace: String,
    pub device_class: String,
    pub version: String,
    pub path: Option<String>,
}

impl IccInfo {
    pub fn channels(&self) -> i64 {
        match self.colorspace.as_str() {
            "RGB" => 3,
            "GRAY" => 1,
            _ => 4,
        }
    }

    /// Registered printing condition identifier (ICC registry).
    pub fn condition_id(&self) -> String {
        let d = self.desc.to_uppercase().replace(' ', "");
        for key in [
            "FOGRA59", "FOGRA58", "FOGRA57", "FOGRA54", "FOGRA53", "FOGRA52", "FOGRA51", "FOGRA47", "FOGRA45", "FOGRA40", "FOGRA39", "FOGRA29",
            "FOGRA28", "FOGRA27", "CGATS21", "GRACOL2006", "SWOP",
        ] {
            if d.contains(key) {
                return match key {
                    "GRACOL2006" => "CGATS TR 006".into(),
                    "SWOP" => "CGATS TR 001".into(),
                    k => k.into(),
                };
            }
        }
        if d.contains("ISOCOATEDV2") {
            return "FOGRA39".into();
        }
        if d.contains("PSOCOATEDV3") {
            return "FOGRA51".into();
        }
        if d.contains("PSOUNCOATEDV3") {
            return "FOGRA52".into();
        }
        if d.contains("ISOUNCOATED") || d.contains("PSOUNCOATED") {
            return "FOGRA29".into();
        }
        "Custom".into()
    }
}

fn be32(d: &[u8], o: usize) -> Option<usize> {
    d.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

pub fn icc_info(data: &[u8], path: Option<&str>) -> Option<IccInfo> {
    if data.len() < 132 || &data[36..40] != b"acsp" {
        return None;
    }
    let l1 = |b: &[u8]| b.iter().map(|&c| c as char).collect::<String>().trim().to_string();
    let space = l1(&data[16..20]);
    let dclass = l1(&data[12..16]);
    let ver = format!("{}.{}", data[8], data[9] >> 4);
    let mut desc = String::new();
    if let Some(n) = be32(data, 128) {
        for i in 0..n.min(200) {
            let base = 132 + 12 * i;
            let Some(sig) = data.get(base..base + 4) else { break };
            if sig != b"desc" {
                continue;
            }
            let off = be32(data, base + 4).unwrap_or(0);
            let typ = data.get(off..off + 4).unwrap_or(&[]);
            if typ == b"desc" {
                let ln = be32(data, off + 8).unwrap_or(0);
                if let Some(b) = data.get(off + 12..off + 12 + ln) {
                    let b = b.split(|&c| c == 0).next().unwrap_or(&[]);
                    desc = b.iter().map(|&c| c as char).collect();
                }
            } else if typ == b"mluc" {
                let cnt = be32(data, off + 8).unwrap_or(0);
                if cnt > 0 {
                    let ln = be32(data, off + 20).unwrap_or(0);
                    let o2 = be32(data, off + 24).unwrap_or(0);
                    if let Some(b) = data.get(off + o2..off + o2 + ln) {
                        let u: Vec<u16> = b.chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                        desc = String::from_utf16_lossy(&u);
                    }
                }
            }
            break;
        }
    }
    let mut desc = desc.trim().to_string();
    if desc.is_empty() {
        desc = path
            .and_then(|p| std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "ICC".into());
    }
    Some(IccInfo { desc, colorspace: space, device_class: dclass, version: ver, path: path.map(String::from) })
}

pub fn icc_from_file(path: &str) -> Option<IccInfo> {
    std::fs::read(path).ok().and_then(|d| icc_info(&d, Some(path)))
}

fn icc_dirs() -> Vec<(std::path::PathBuf, bool)> {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    let home = std::path::PathBuf::from(home);
    if cfg!(target_os = "macos") {
        vec![
            ("/Library/ColorSync/Profiles".into(), true),
            (home.join("Library/ColorSync/Profiles"), true),
            ("/Library/Application Support/Adobe/Color/Profiles".into(), true),
            ("/System/Library/ColorSync/Profiles".into(), false),
        ]
    } else if cfg!(windows) {
        let win = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let mut d = vec![(std::path::PathBuf::from(win).join(r"System32\spool\drivers\color"), true)];
        for var in ["CommonProgramFiles", "CommonProgramFiles(x86)"] {
            if let Ok(v) = std::env::var(var) {
                d.push((std::path::PathBuf::from(v).join(r"Adobe\Color\Profiles"), true));
            }
        }
        d
    } else {
        vec![
            ("/usr/share/color/icc".into(), true),
            ("/usr/local/share/color/icc".into(), true),
            (home.join(".local/share/color/icc"), true),
            (home.join(".color/icc"), true),
        ]
    }
}

fn walk_dir(dir: &std::path::Path, depth: usize, recursive: bool, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if recursive && depth < 4 {
                walk_dir(&p, depth + 1, recursive, out);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("icc") || x.eq_ignore_ascii_case("icm")) {
            out.push(p);
        }
    }
}

/// CMYK output profiles installed in the system (including Adobe profiles).
pub fn system_cmyk_profiles() -> Vec<IccInfo> {
    let mut found: Vec<IccInfo> = vec![];
    for (root, recursive) in icc_dirs() {
        let mut files = vec![];
        walk_dir(&root, 0, recursive, &mut files);
        for p in files {
            let Ok(data) = std::fs::read(&p) else { continue };
            if data.len() < 132 || &data[16..20] != b"CMYK" || &data[12..16] != b"prtr" {
                continue;
            }
            if let Some(info) = icc_info(&data, p.to_str()) {
                if !found.iter().any(|f| f.desc == info.desc) {
                    found.push(info);
                }
            }
        }
    }
    found.sort_by_key(|i| (i.condition_id() != "FOGRA39", i.desc.to_lowercase()));
    found
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputIntent {
    pub subtype: String,
    pub identifier: String,
    pub condition: String,
    pub info: String,
    pub registry: String,
    pub icc: Option<IccInfo>,
}

impl OutputIntent {
    pub fn label(&self) -> String {
        let name = match &self.icc {
            Some(i) => i.desc.clone(),
            None => {
                if !self.info.is_empty() { self.info.clone() } else { self.condition.clone() }
            }
        };
        let ident = &self.identifier;
        if !ident.is_empty() && !name.is_empty() && !name.to_lowercase().contains(&ident.to_lowercase()) {
            return format!("{ident} ({name})");
        }
        if !name.is_empty() {
            name
        } else if !ident.is_empty() {
            ident.clone()
        } else {
            "?".into()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SourceProfile {
    pub pdf_version: String,
    pub pdfx: Option<String>,
    pub pdfx_version_key: Option<String>,
    pub pdfx_conformance: Option<String>,
    pub pdfa: Option<String>,
    pub intents: Vec<OutputIntent>,
    pub creator: String,
    pub producer: String,
    pub encrypted: bool,
}

impl SourceProfile {
    pub fn standard_key(&self) -> Option<&'static str> {
        let x = self.pdfx.as_ref()?.to_uppercase();
        for s in STANDARDS.iter() {
            if x == s.1.to_uppercase() {
                return Some(s.0);
            }
        }
        if x.contains("X-4") { Some("x4") } else { None }
    }

    pub fn pdfx_intent(&self) -> Option<&OutputIntent> {
        self.intents.iter().find(|o| o.subtype == "GTS_PDFX").or(self.intents.first())
    }

    /// Short name of the application that created the PDF.
    pub fn app(&self) -> String {
        for s in [&self.creator, &self.producer] {
            let low = s.to_lowercase();
            for name in [
                "InDesign", "Illustrator", "Photoshop", "Affinity Publisher", "Affinity Designer", "Affinity Photo", "Affinity", "CorelDRAW", "Corel",
                "QuarkXPress", "Scribus", "Inkscape", "Canva", "Word", "PowerPoint", "LibreOffice", "Acrobat", "Quartz", "Imprimo",
            ] {
                if let Some(pos) = low.find(&name.to_lowercase()) {
                    // version: up to 12 chars that are not digits or '(' then digits and dots
                    let rest: Vec<char> = s[pos + name.len()..].chars().collect();
                    let mut i = 0;
                    while i < rest.len() && i < 12 && !rest[i].is_ascii_digit() && rest[i] != '(' {
                        i += 1;
                    }
                    let ver: String = rest[i..].iter().take_while(|c| c.is_ascii_digit() || **c == '.').collect();
                    return if ver.is_empty() { name.to_string() } else { format!("{name} {ver}") };
                }
            }
        }
        if self.creator.is_empty() { self.producer.clone() } else { self.creator.clone() }
    }
}

fn xmp_value(xmp: &str, tag: &str) -> Option<String> {
    // attribute form: tag="value" / tag='value'
    let mut from = 0;
    while let Some(p) = xmp[from..].find(tag) {
        let i = from + p + tag.len();
        let rest = xmp[i..].trim_start();
        if let Some(r) = rest.strip_prefix('=') {
            let r = r.trim_start();
            if let Some(q) = r.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let body = &r[1..];
                if let Some(end) = body.find(|c| c == '"' || c == '\'') {
                    let _ = q;
                    let v = body[..end].trim();
                    if !v.is_empty() {
                        return Some(v.to_string());
                    }
                }
            }
        }
        from = i;
    }
    // element form: <tag>value</tag>
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let a = xmp.find(&open)? + open.len();
    let b = xmp[a..].find(&close)? + a;
    let v = xmp[a..b].trim();
    if v.is_empty() || v.contains('<') { None } else { Some(v.to_string()) }
}

pub fn detect_profile(doc: &Document) -> SourceProfile {
    let mut prof = SourceProfile { pdf_version: doc.version.clone(), encrypted: doc.was_encrypted() || doc.is_encrypted(), ..Default::default() };
    let root = doc.catalog().ok();
    let xmp = root
        .and_then(|r| r.get(b"Metadata").ok())
        .and_then(|m| match deref(doc, m) {
            Object::Stream(s) => Some(String::from_utf8_lossy(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())).into_owned()),
            _ => None,
        })
        .unwrap_or_default();
    let fx = |tag: &str| if xmp.is_empty() { None } else { xmp_value(&xmp, tag) };

    let (mut ver, mut conf) = (None, None);
    if let Some(info) = doc.trailer.get(b"Info").ok().and_then(|o| as_dict(doc, o)) {
        ver = dict_get(doc, info, b"GTS_PDFXVersion").and_then(|o| text_string(doc, o)).map(|s| s.trim().to_string());
        conf = dict_get(doc, info, b"GTS_PDFXConformance").and_then(|o| text_string(doc, o)).map(|s| s.trim().to_string());
        prof.creator = dict_get(doc, info, b"Creator").and_then(|o| text_string(doc, o)).unwrap_or_default().trim().to_string();
        prof.producer = dict_get(doc, info, b"Producer").and_then(|o| text_string(doc, o)).unwrap_or_default().trim().to_string();
    }
    let ver = ver.filter(|v| !v.is_empty()).or_else(|| fx("pdfxid:GTS_PDFXVersion")).or_else(|| fx("pdfx:GTS_PDFXVersion"));
    let conf = conf.filter(|v| !v.is_empty()).or_else(|| fx("pdfx:GTS_PDFXConformance"));
    if prof.creator.is_empty() {
        prof.creator = fx("xmp:CreatorTool").unwrap_or_default();
    }
    if prof.producer.is_empty() {
        prof.producer = fx("pdf:Producer").unwrap_or_default();
    }
    if let Some(v) = ver {
        prof.pdfx_version_key = Some(v.clone());
        prof.pdfx_conformance = conf.clone();
        prof.pdfx = Some(match conf {
            Some(c) if v.starts_with("PDF/X-1:") => c,
            _ => v,
        });
    }
    if let Some(part) = fx("pdfaid:part") {
        prof.pdfa = Some(format!("PDF/A-{part}{}", fx("pdfaid:conformance").unwrap_or_default().to_lowercase()));
    }
    if let Some(ois) = root.and_then(|r| r.get(b"OutputIntents").ok()).and_then(|o| as_array(doc, o)) {
        for oi in ois {
            let Some(d) = as_dict(doc, oi) else { continue };
            let s = |k: &[u8]| dict_get(doc, d, k).and_then(|o| text_string(doc, o)).unwrap_or_default().trim().to_string();
            let icc = dict_get(doc, d, b"DestOutputProfile").and_then(|o| match o {
                Object::Stream(st) => icc_info(&st.decompressed_content().unwrap_or_else(|_| st.content.clone()), None),
                _ => None,
            });
            prof.intents.push(OutputIntent {
                subtype: dict_get(doc, d, b"S").and_then(|o| as_name(doc, o)).unwrap_or_default(),
                identifier: s(b"OutputConditionIdentifier"),
                condition: s(b"OutputCondition"),
                info: s(b"Info"),
                registry: s(b"RegistryName"),
                icc,
            });
        }
    }
    prof
}
