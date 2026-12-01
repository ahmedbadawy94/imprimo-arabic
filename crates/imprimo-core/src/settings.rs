//! Job settings (mm unless noted). Field names match the Python `Settings`, so presets
//! (.json) and `--set field=value` work the same.

use serde::{Deserialize, Serialize};

pub const MODES: [&str; 7] = ["repeat", "sequential", "cutstack", "booklet", "signatures", "tile", "gang"];

/// Sheets in portrait orientation (width × height in mm)
pub const SHEET_PRESETS: [(&str, f64, f64); 8] = [
    ("SRA3 (320 × 450)", 320.0, 450.0),
    ("A3+ (330 × 487)", 330.0, 487.0),
    ("A3 (297 × 420)", 297.0, 420.0),
    ("SRA4 (225 × 320)", 225.0, 320.0),
    ("A4 (210 × 297)", 210.0, 297.0),
    ("B3 (353 × 500)", 353.0, 500.0),
    ("SRA2 (450 × 640)", 450.0, 640.0),
    ("B2 (500 × 707)", 500.0, 707.0),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub mode: String,
    pub fit_sheet: bool,
    pub sheet_w: f64,
    pub sheet_h: f64,
    pub orientation: String, // auto | portrait | landscape
    pub margin: f64,
    pub cols: i64, // 0 = automatic
    pub rows: i64,
    pub gutter_x: f64,
    pub gutter_y: f64,
    pub rotation: String, // auto | 0 | 90
    pub bleed: f64,
    pub bleed_fill: String, // off | mirror | stretch
    pub assume_bleed: f64,
    pub duplex: bool,
    pub duplex_flip: String,      // long | short
    pub back_orientation: String, // book | calendar
    pub back_dx: f64,  // back correction: move the back side right (mm)
    pub back_dy: f64,  // … up (mm)
    pub back_rot: f64, // … turn it counter-clockwise (degrees)
    pub crop_marks: bool,
    pub mark_offset: f64,
    pub mark_length: f64,
    pub mark_weight: f64, // pt
    pub reg_marks: bool,
    pub color_bar: bool, // CMYK control strip above the imposition
    pub numbering: bool,    // numbered tickets (cut & stack, repeat)
    pub num_count: i64,     // how many pieces
    pub num_start: i64,     // first number
    pub num_format: String, // "Nº {00000}": zeros = digits with leading zeros
    pub num_x: f64,         // mm from the left edge of the piece
    pub num_y: f64,         // mm from the top edge of the piece
    pub num_size: f64,      // pt
    pub num_rot: i64,       // 0 | 90
    pub num_color: String,  // black | spot (separation "Numbering")
    pub num2: bool,         // a second number (stub)
    pub num2_x: f64,
    pub num2_y: f64,
    /// The numbers on a piece, each with its own look (replaces num_x … num2_y when set)
    pub num_fields: Vec<NumberField>,
    pub slug: bool,
    pub creep: f64,
    pub blanks: String, // end | before_back
    pub page_range: String,
    pub split_spreads: bool,
    pub export_print: bool,
    pub export_layers: bool,
    pub export_combined: bool,
    pub pdf_standard: String, // keep | none | x1a2001 | x1a2003 | x32002 | x32003 | x4
    pub icc_profile: String,  // keep | bundled | path to .icc
    pub crease: String,       // off | half | z3 | c3 | custom | pdf
    pub crease_dir: String,   // v | h
    pub crease_pos: String,
    pub crease_marks: bool,
    pub tile_scale: f64,
    pub tile_overlap: f64,
    pub sig_pages: i64,
    pub binding: String, // perfect | sewn
    pub milling: f64,
    pub collation_marks: bool,
    pub export_dummy: bool,
    pub text_to_curves: bool, // export: text → outlines (fonts that can't be converted stay text)
}

/// One number on the piece: position (mm from the top-left corner), size, turn, color.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NumberField {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub rot: i64,      // 0 | 90
    pub color: String, // black | white | cmyk | spot
    pub cmyk: [f64; 4], // 0–100 for "cmyk"
    pub halign: i64,   // the point is the number's 0 start | 1 middle | 2 end
    pub valign: i64,   // … 0 top | 1 middle | 2 bottom
}

impl NumberField {
    /// Text → card: the number's text space (baseline at y = 0, `width` long, cap height
    /// `cap`) placed so the alignment point sits at (x, y) of a piece `piece_h` tall.
    pub fn text_matrix(&self, width: f64, piece_h: f64) -> [f64; 6] {
        let size = self.size.max(4.0);
        let cap = size * 0.72;
        let (ax, ay) = (self.x * 72.0 / 25.4, piece_h - self.y * 72.0 / 25.4);
        let (u, v) = (width * self.halign.clamp(0, 2) as f64 / 2.0, cap * (1.0 - self.valign.clamp(0, 2) as f64 / 2.0));
        if self.rot == 90 {
            // reads bottom to top: text u → card +y, text v → card −x
            [0.0, 1.0, -1.0, 0.0, ax + v, ay - u]
        } else {
            [1.0, 0.0, 0.0, 1.0, ax - u, ay - v]
        }
    }
}

impl Default for NumberField {
    fn default() -> Self {
        NumberField { x: 5.0, y: 5.0, size: 10.0, rot: 0, color: "black".into(), cmyk: [0.0, 100.0, 100.0, 10.0], halign: 0, valign: 0 }
    }
}

impl Settings {
    /// The numbers to print: the list, or the older single settings (main number + stub).
    pub fn number_fields(&self) -> Vec<NumberField> {
        if !self.num_fields.is_empty() {
            return self.num_fields.clone();
        }
        let one = |x: f64, y: f64| NumberField { x, y, size: self.num_size, rot: self.num_rot, color: self.num_color.clone(), ..Default::default() };
        let mut v = vec![one(self.num_x, self.num_y)];
        if self.num2 {
            v.push(one(self.num2_x, self.num2_y));
        }
        v
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: "repeat".into(),
            fit_sheet: false,
            sheet_w: 320.0,
            sheet_h: 450.0,
            orientation: "auto".into(),
            margin: 10.0,
            cols: 0,
            rows: 0,
            gutter_x: 0.0,
            gutter_y: 0.0,
            rotation: "auto".into(),
            bleed: 3.0,
            bleed_fill: "off".into(),
            assume_bleed: 0.0,
            duplex: false,
            duplex_flip: "long".into(),
            back_orientation: "book".into(),
            back_dx: 0.0,
            back_dy: 0.0,
            back_rot: 0.0,
            crop_marks: true,
            mark_offset: 3.0,
            mark_length: 5.0,
            mark_weight: 0.25,
            reg_marks: false,
            color_bar: false,
            numbering: false,
            num_count: 100,
            num_start: 1,
            num_format: "Nº {00000}".into(),
            num_x: 5.0,
            num_y: 5.0,
            num_size: 10.0,
            num_rot: 0,
            num_color: "black".into(),
            num2: false,
            num2_x: 5.0,
            num2_y: 20.0,
            num_fields: vec![],
            slug: true,
            creep: 0.0,
            blanks: "end".into(),
            page_range: String::new(),
            split_spreads: true,
            export_print: true,
            export_layers: true,
            export_combined: false,
            pdf_standard: "keep".into(),
            icc_profile: "keep".into(),
            crease: "off".into(),
            crease_dir: "v".into(),
            crease_pos: String::new(),
            crease_marks: true,
            tile_scale: 100.0,
            tile_overlap: 10.0,
            sig_pages: 0,
            binding: "perfect".into(),
            milling: 3.0,
            collation_marks: true,
            export_dummy: false,
            text_to_curves: false,
        }
    }
}

impl Settings {
    /// Set one field from text (`--set field=value`), typed like the field.
    pub fn set_field(&mut self, field: &str, value: &str) -> Result<(), String> {
        let mut v = serde_json::to_value(&*self).map_err(|e| e.to_string())?;
        let obj = v.as_object_mut().unwrap();
        let cur = obj.get(field).ok_or_else(|| format!("unknown field: {field}"))?;
        let new = match cur {
            serde_json::Value::Bool(_) => match value.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" | "ano" => serde_json::Value::Bool(true),
                "0" | "false" | "no" | "off" | "nie" => serde_json::Value::Bool(false),
                _ => return Err(format!("{field}: expected true/false, got {value}")),
            },
            serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => {
                let i: i64 = value.parse().map_err(|_| format!("{field}: expected an integer, got {value}"))?;
                serde_json::Value::from(i)
            }
            serde_json::Value::Number(_) => {
                let f: f64 = value
                    .replace(',', ".")
                    .parse()
                    .map_err(|_| format!("{field}: expected a number, got {value}"))?;
                serde_json::Value::from(f)
            }
            _ => serde_json::Value::String(value.to_string()),
        };
        obj.insert(field.to_string(), new);
        *self = serde_json::from_value(v).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn field_names() -> Vec<String> {
        match serde_json::to_value(Settings::default()) {
            Ok(serde_json::Value::Object(m)) => m.keys().cloned().collect(),
            _ => vec![],
        }
    }
}
