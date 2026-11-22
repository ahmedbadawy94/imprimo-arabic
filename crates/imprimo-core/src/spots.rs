//! Spot color library: technical spot colors for finishing (crease, die-cut, …) and the
//! Adobe Swatch Exchange (.ase) writer.

use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy)]
pub struct Spot {
    pub name: &'static str,
    pub kind: &'static str,
    pub cmyk: [f32; 4],
    pub aliases: &'static [&'static str],
    pub technical: bool,
}

pub const SPOTS: [Spot; 7] = [
    Spot {
        name: "Crease",
        kind: "crease",
        cmyk: [100.0, 0.0, 100.0, 0.0],
        aliases: &["creasing", "creaseline", "score", "scoring", "big", "bigy", "bigovanie", "biga", "ryha", "ryhovanie", "rilovanie"],
        technical: true,
    },
    Spot {
        name: "CutContour",
        kind: "cut",
        cmyk: [0.0, 100.0, 0.0, 0.0],
        aliases: &["cut", "cutline", "cutting", "dieline", "diecut", "die", "thrucut", "kisscut", "vysek", "kontura", "konturovyrez"],
        technical: true,
    },
    Spot {
        name: "Perforation",
        kind: "perf",
        cmyk: [100.0, 0.0, 0.0, 0.0],
        aliases: &["perf", "perfcutcontour", "perfcut", "perforacia", "perforovanie"],
        technical: true,
    },
    Spot {
        name: "Fold",
        kind: "fold",
        cmyk: [100.0, 100.0, 0.0, 0.0],
        aliases: &["folding", "foldline", "sklad", "skladanie", "falc", "falz"],
        technical: true,
    },
    Spot {
        name: "White",
        kind: "white",
        cmyk: [0.0, 0.0, 0.0, 25.0],
        aliases: &["whiteink", "biela", "bielapodtlac", "podtlac"],
        technical: false,
    },
    Spot {
        name: "Varnish",
        kind: "varnish",
        cmyk: [0.0, 0.0, 100.0, 0.0],
        aliases: &["spotvarnish", "uv", "uvlak", "lak", "parcialnylak", "selektivnylak"],
        technical: false,
    },
    Spot {
        name: "Foil",
        kind: "foil",
        cmyk: [0.0, 30.0, 80.0, 20.0],
        aliases: &["hotfoil", "foiling", "folia", "razba", "zlato", "striebro"],
        technical: false,
    },
];

/// Lowercase, without accents, spaces, `_ - . / #`.
pub fn norm(name: &str) -> String {
    name.nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .flat_map(|c| c.to_lowercase())
        .filter(|c| !(c.is_whitespace() || "_-./#".contains(*c)))
        .collect()
}

/// The library spot a color name stands for, or None.
pub fn spot_for(name: &str) -> Option<&'static Spot> {
    let name = name.trim_start_matches('/');
    if name.is_empty() {
        return None;
    }
    let n = norm(name);
    SPOTS.iter().find(|s| norm(s.name) == n || s.aliases.iter().any(|a| norm(a) == n))
}

pub fn kind_of(name: &str) -> Option<&'static str> {
    spot_for(name).map(|s| s.kind)
}

pub fn is_crease(name: &str) -> bool {
    kind_of(name) == Some("crease")
}

fn ase_name(name: &str) -> Vec<u8> {
    let s: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut out = (s.len() as u16).to_be_bytes().to_vec();
    for u in s {
        out.extend_from_slice(&u.to_be_bytes());
    }
    out
}

fn block(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut out = kind.to_be_bytes().to_vec();
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
    out
}

pub fn ase_bytes(spots: &[Spot], group: Option<&str>) -> Vec<u8> {
    let mut blocks = vec![];
    if let Some(g) = group {
        blocks.push(block(0xC001, &ase_name(g)));
    }
    for sp in spots {
        let mut body = ase_name(sp.name);
        body.extend_from_slice(b"CMYK");
        for v in sp.cmyk {
            body.extend_from_slice(&(v / 100.0).to_be_bytes());
        }
        body.extend_from_slice(&1u16.to_be_bytes());
        blocks.push(block(0x0001, &body));
    }
    if group.is_some() {
        blocks.push(block(0xC002, &[]));
    }
    let mut out = b"ASEF".to_vec();
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&(blocks.len() as u32).to_be_bytes());
    for b in blocks {
        out.extend(b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases() {
        assert!(is_crease("/Bigovanie"));
        assert!(is_crease("Crease line"));
        assert_eq!(kind_of("Výsek"), Some("cut"));
        assert_eq!(kind_of("Cyan"), None);
    }
}
