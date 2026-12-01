//! Glyph names and the standard single-byte encodings (PDF 32000 Annex D), enough for
//! Latin text: ASCII, Latin-1, Latin Extended-A (Slovak, Czech, Polish, Hungarian …) and
//! the usual typographic punctuation. Other names resolve through `uniXXXX` / `uXXXX`.

/// U+0020..U+007E
const ASCII: [&str; 95] = [
    "space", "exclam", "quotedbl", "numbersign", "dollar", "percent", "ampersand", "quotesingle", "parenleft", "parenright", "asterisk",
    "plus", "comma", "hyphen", "period", "slash", "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "colon",
    "semicolon", "less", "equal", "greater", "question", "at", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O",
    "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "bracketleft", "backslash", "bracketright", "asciicircum", "underscore",
    "grave", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y",
    "z", "braceleft", "bar", "braceright", "asciitilde",
];

/// U+00A0..U+00FF
const LATIN1: [&str; 96] = [
    "space", "exclamdown", "cent", "sterling", "currency", "yen", "brokenbar", "section", "dieresis", "copyright", "ordfeminine",
    "guillemotleft", "logicalnot", "hyphen", "registered", "macron", "degree", "plusminus", "twosuperior", "threesuperior", "acute", "mu",
    "paragraph", "periodcentered", "cedilla", "onesuperior", "ordmasculine", "guillemotright", "onequarter", "onehalf", "threequarters",
    "questiondown", "Agrave", "Aacute", "Acircumflex", "Atilde", "Adieresis", "Aring", "AE", "Ccedilla", "Egrave", "Eacute",
    "Ecircumflex", "Edieresis", "Igrave", "Iacute", "Icircumflex", "Idieresis", "Eth", "Ntilde", "Ograve", "Oacute", "Ocircumflex",
    "Otilde", "Odieresis", "multiply", "Oslash", "Ugrave", "Uacute", "Ucircumflex", "Udieresis", "Yacute", "Thorn", "germandbls",
    "agrave", "aacute", "acircumflex", "atilde", "adieresis", "aring", "ae", "ccedilla", "egrave", "eacute", "ecircumflex", "edieresis",
    "igrave", "iacute", "icircumflex", "idieresis", "eth", "ntilde", "ograve", "oacute", "ocircumflex", "otilde", "odieresis", "divide",
    "oslash", "ugrave", "uacute", "ucircumflex", "udieresis", "yacute", "thorn", "ydieresis",
];

/// U+0100..U+017F
const LATIN_EXT_A: [&str; 128] = [
    "Amacron", "amacron", "Abreve", "abreve", "Aogonek", "aogonek", "Cacute", "cacute", "Ccircumflex", "ccircumflex", "Cdotaccent",
    "cdotaccent", "Ccaron", "ccaron", "Dcaron", "dcaron", "Dcroat", "dcroat", "Emacron", "emacron", "Ebreve", "ebreve", "Edotaccent",
    "edotaccent", "Eogonek", "eogonek", "Ecaron", "ecaron", "Gcircumflex", "gcircumflex", "Gbreve", "gbreve", "Gdotaccent", "gdotaccent",
    "Gcommaaccent", "gcommaaccent", "Hcircumflex", "hcircumflex", "Hbar", "hbar", "Itilde", "itilde", "Imacron", "imacron", "Ibreve",
    "ibreve", "Iogonek", "iogonek", "Idotaccent", "dotlessi", "IJ", "ij", "Jcircumflex", "jcircumflex", "Kcommaaccent", "kcommaaccent",
    "kgreenlandic", "Lacute", "lacute", "Lcommaaccent", "lcommaaccent", "Lcaron", "lcaron", "Ldot", "ldot", "Lslash", "lslash", "Nacute",
    "nacute", "Ncommaaccent", "ncommaaccent", "Ncaron", "ncaron", "napostrophe", "Eng", "eng", "Omacron", "omacron", "Obreve", "obreve",
    "Ohungarumlaut", "ohungarumlaut", "OE", "oe", "Racute", "racute", "Rcommaaccent", "rcommaaccent", "Rcaron", "rcaron", "Sacute",
    "sacute", "Scircumflex", "scircumflex", "Scedilla", "scedilla", "Scaron", "scaron", "Tcommaaccent", "tcommaaccent", "Tcaron",
    "tcaron", "Tbar", "tbar", "Utilde", "utilde", "Umacron", "umacron", "Ubreve", "ubreve", "Uring", "uring", "Uhungarumlaut",
    "uhungarumlaut", "Uogonek", "uogonek", "Wcircumflex", "wcircumflex", "Ycircumflex", "ycircumflex", "Ydieresis", "Zacute", "zacute",
    "Zdotaccent", "zdotaccent", "Zcaron", "zcaron", "longs",
];

/// Names outside the ranges above (and older aliases).
const OTHER: &[(&str, u32)] = &[
    ("florin", 0x0192),
    ("circumflex", 0x02C6),
    ("caron", 0x02C7),
    ("breve", 0x02D8),
    ("dotaccent", 0x02D9),
    ("ring", 0x02DA),
    ("ogonek", 0x02DB),
    ("tilde", 0x02DC),
    ("hungarumlaut", 0x02DD),
    ("Omega", 0x03A9),
    ("pi", 0x03C0),
    ("endash", 0x2013),
    ("emdash", 0x2014),
    ("quoteleft", 0x2018),
    ("quoteright", 0x2019),
    ("quotesinglbase", 0x201A),
    ("quotedblleft", 0x201C),
    ("quotedblright", 0x201D),
    ("quotedblbase", 0x201E),
    ("dagger", 0x2020),
    ("daggerdbl", 0x2021),
    ("bullet", 0x2022),
    ("ellipsis", 0x2026),
    ("perthousand", 0x2030),
    ("minute", 0x2032),
    ("second", 0x2033),
    ("guilsinglleft", 0x2039),
    ("guilsinglright", 0x203A),
    ("fraction", 0x2044),
    ("Euro", 0x20AC),
    ("trademark", 0x2122),
    ("partialdiff", 0x2202),
    ("Delta", 0x2206),
    ("product", 0x220F),
    ("summation", 0x2211),
    ("minus", 0x2212),
    ("radical", 0x221A),
    ("infinity", 0x221E),
    ("integral", 0x222B),
    ("approxequal", 0x2248),
    ("notequal", 0x2260),
    ("lessequal", 0x2264),
    ("greaterequal", 0x2265),
    ("lozenge", 0x25CA),
    ("apple", 0xF8FF),
    ("fi", 0xFB01),
    ("fl", 0xFB02),
    ("nbspace", 0x00A0),
    ("nonbreakingspace", 0x00A0),
    ("sfthyphen", 0x00AD),
    ("softhyphen", 0x00AD),
    ("middot", 0x00B7),
    ("Dslash", 0x0110),
    ("dslash", 0x0111),
    ("Gcedilla", 0x0122),
    ("gcedilla", 0x0123),
    ("Kcedilla", 0x0136),
    ("kcedilla", 0x0137),
    ("Lcedilla", 0x013B),
    ("lcedilla", 0x013C),
    ("Ncedilla", 0x0145),
    ("ncedilla", 0x0146),
];

/// Unicode of a glyph name (`a`, `Scaron`, `uni010C`, `u1F600`, `a.sc` → `a`).
pub fn unicode(name: &str) -> Option<u32> {
    let base = name.split('.').next().unwrap_or(name);
    if let Some(i) = ASCII.iter().position(|n| *n == base) {
        return Some(0x20 + i as u32);
    }
    if let Some(i) = LATIN1.iter().skip(1).position(|n| *n == base) {
        return Some(0xA1 + i as u32);
    }
    if let Some(i) = LATIN_EXT_A.iter().position(|n| *n == base) {
        return Some(0x100 + i as u32);
    }
    if let Some((_, u)) = OTHER.iter().find(|(n, _)| *n == base) {
        return Some(*u);
    }
    if base == "quoteright" {
        return Some(0x2019);
    }
    let hex = |s: &str| if s.chars().all(|c| c.is_ascii_hexdigit()) { u32::from_str_radix(s, 16).ok() } else { None };
    if let Some(h) = base.strip_prefix("uni").filter(|h| h.len() >= 4) {
        return hex(&h[..4]);
    }
    if let Some(h) = base.strip_prefix('u').filter(|h| (4..=6).contains(&h.len())) {
        return hex(h);
    }
    None
}

/// Glyph name of a Unicode code point (only the names in the tables above).
pub fn name_of(u: u32) -> Option<&'static str> {
    match u {
        0x20..=0x7E => Some(ASCII[(u - 0x20) as usize]),
        0xA0..=0xFF => Some(LATIN1[(u - 0xA0) as usize]),
        0x100..=0x17F => Some(LATIN_EXT_A[(u - 0x100) as usize]),
        _ => OTHER.iter().find(|(_, c)| *c == u).map(|(n, _)| *n),
    }
}

/// cp1252 0x80..0x9F
const WIN_HIGH: [u32; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C,
    0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

/// Mac OS Roman 0x80..0xFF (as in PDF MacRomanEncoding: 0xDB = currency)
const MAC_HIGH: [u32; 128] = [
    0xC4, 0xC5, 0xC7, 0xC9, 0xD1, 0xD6, 0xDC, 0xE1, 0xE0, 0xE2, 0xE4, 0xE3, 0xE5, 0xE7, 0xE9, 0xE8, 0xEA, 0xEB, 0xED, 0xEC, 0xEE, 0xEF, 0xF1,
    0xF3, 0xF2, 0xF4, 0xF6, 0xF5, 0xFA, 0xF9, 0xFB, 0xFC, 0x2020, 0xB0, 0xA2, 0xA3, 0xA7, 0x2022, 0xB6, 0xDF, 0xAE, 0xA9, 0x2122, 0xB4, 0xA8,
    0x2260, 0xC6, 0xD8, 0x221E, 0xB1, 0x2264, 0x2265, 0xA5, 0xB5, 0x2202, 0x2211, 0x220F, 0x03C0, 0x222B, 0xAA, 0xBA, 0x03A9, 0xE6, 0xF8,
    0xBF, 0xA1, 0xAC, 0x221A, 0x0192, 0x2248, 0x2206, 0xAB, 0xBB, 0x2026, 0xA0, 0xC0, 0xC3, 0xD5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201C,
    0x201D, 0x2018, 0x2019, 0xF7, 0x25CA, 0xFF, 0x0178, 0x2044, 0xA4, 0x2039, 0x203A, 0xFB01, 0xFB02, 0x2021, 0xB7, 0x201A, 0x201E,
    0x2030, 0xC2, 0xCA, 0xC1, 0xCB, 0xC8, 0xCD, 0xCE, 0xCF, 0xCC, 0xD3, 0xD4, 0xF8FF, 0xD2, 0xDA, 0xDB, 0xD9, 0x0131, 0x02C6, 0x02DC,
    0xAF, 0x02D8, 0x02D9, 0x02DA, 0xB8, 0x02DD, 0x02DB, 0x02C7,
];

/// StandardEncoding above ASCII (code, name)
const STD_HIGH: &[(u8, &str)] = &[
    (0xA1, "exclamdown"),
    (0xA2, "cent"),
    (0xA3, "sterling"),
    (0xA4, "fraction"),
    (0xA5, "yen"),
    (0xA6, "florin"),
    (0xA7, "section"),
    (0xA8, "currency"),
    (0xA9, "quotesingle"),
    (0xAA, "quotedblleft"),
    (0xAB, "guillemotleft"),
    (0xAC, "guilsinglleft"),
    (0xAD, "guilsinglright"),
    (0xAE, "fi"),
    (0xAF, "fl"),
    (0xB1, "endash"),
    (0xB2, "dagger"),
    (0xB3, "daggerdbl"),
    (0xB4, "periodcentered"),
    (0xB6, "paragraph"),
    (0xB7, "bullet"),
    (0xB8, "quotesinglbase"),
    (0xB9, "quotedblbase"),
    (0xBA, "quotedblright"),
    (0xBB, "guillemotright"),
    (0xBC, "ellipsis"),
    (0xBD, "perthousand"),
    (0xBF, "questiondown"),
    (0xC1, "grave"),
    (0xC2, "acute"),
    (0xC3, "circumflex"),
    (0xC4, "tilde"),
    (0xC5, "macron"),
    (0xC6, "breve"),
    (0xC7, "dotaccent"),
    (0xC8, "dieresis"),
    (0xCA, "ring"),
    (0xCB, "cedilla"),
    (0xCD, "hungarumlaut"),
    (0xCE, "ogonek"),
    (0xCF, "caron"),
    (0xD0, "emdash"),
    (0xE1, "AE"),
    (0xE3, "ordfeminine"),
    (0xE8, "Lslash"),
    (0xE9, "Oslash"),
    (0xEA, "OE"),
    (0xEB, "ordmasculine"),
    (0xF1, "ae"),
    (0xF5, "dotlessi"),
    (0xF8, "lslash"),
    (0xF9, "oslash"),
    (0xFA, "oe"),
    (0xFB, "germandbls"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Base {
    Standard,
    WinAnsi,
    MacRoman,
}

/// Glyph name of a code in one of the standard encodings.
pub fn encoding_name(base: Base, code: u8) -> Option<&'static str> {
    match base {
        Base::Standard => match code {
            0x27 => Some("quoteright"),
            0x60 => Some("quoteleft"),
            0x20..=0x7E => Some(ASCII[(code - 0x20) as usize]),
            _ => STD_HIGH.iter().find(|(c, _)| *c == code).map(|(_, n)| *n),
        },
        Base::WinAnsi => match code {
            0x20..=0x7E => Some(ASCII[(code - 0x20) as usize]),
            0x7F => Some("bullet"),
            0x80..=0x9F => match WIN_HIGH[(code - 0x80) as usize] {
                0 => Some("bullet"),
                u => name_of(u),
            },
            0xA0..=0xFF => Some(LATIN1[(code - 0xA0) as usize]),
            _ => None,
        },
        Base::MacRoman => match code {
            0x20..=0x7E => Some(ASCII[(code - 0x20) as usize]),
            0x80..=0xFF => name_of(MAC_HIGH[(code - 0x80) as usize]),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(unicode("Scaron"), Some(0x160));
        assert_eq!(unicode("lcaron"), Some(0x13E));
        assert_eq!(unicode("zcaron"), Some(0x17E));
        assert_eq!(unicode("longs"), Some(0x17F));
        assert_eq!(unicode("uni010D"), Some(0x10D));
        assert_eq!(unicode("a.sc"), Some(0x61));
        assert_eq!(unicode("ydieresis"), Some(0xFF));
        assert_eq!(name_of(0x165), Some("tcaron"));
        assert_eq!(encoding_name(Base::WinAnsi, 0x9A), Some("scaron"));
        assert_eq!(encoding_name(Base::WinAnsi, 0xE1), Some("aacute"));
        assert_eq!(encoding_name(Base::MacRoman, 0x8E), Some("eacute"));
        assert_eq!(encoding_name(Base::MacRoman, 0xFF), Some("caron"));
        assert_eq!(encoding_name(Base::Standard, 0x27), Some("quoteright"));
        assert_eq!(encoding_name(Base::Standard, 0xFB), Some("germandbls"));
        assert_eq!(encoding_name(Base::Standard, 0xB0), None);
    }
}
