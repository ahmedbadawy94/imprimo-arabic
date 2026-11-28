//! Affine matrices in PDF order `(a b c d e f)` and rectangles `(x0 y0 x1 y1)`, in points.
//! `compose(m1, m2)` applies m1 first, then m2; `chain(&[..])` composes left to right.

pub const MM: f64 = 72.0 / 25.4;
pub const EPS: f64 = 0.01;

pub type Matrix = [f64; 6];
pub type Rect = [f64; 4];
pub type Point = (f64, f64);

pub const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

pub fn mm(v: f64) -> f64 {
    v * MM
}

pub fn to_mm(pt: f64) -> f64 {
    pt / MM
}

pub fn compose(m1: &Matrix, m2: &Matrix) -> Matrix {
    let [a1, b1, c1, d1, e1, f1] = *m1;
    let [a2, b2, c2, d2, e2, f2] = *m2;
    [
        a1 * a2 + b1 * c2,
        a1 * b2 + b1 * d2,
        c1 * a2 + d1 * c2,
        c1 * b2 + d1 * d2,
        e1 * a2 + f1 * c2 + e2,
        e1 * b2 + f1 * d2 + f2,
    ]
}

pub fn chain(ms: &[Matrix]) -> Matrix {
    ms.iter().fold(IDENTITY, |acc, m| compose(&acc, m))
}

pub fn translate(tx: f64, ty: f64) -> Matrix {
    [1.0, 0.0, 0.0, 1.0, tx, ty]
}

pub fn apply(m: &Matrix, x: f64, y: f64) -> Point {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

pub fn map_rect(m: &Matrix, r: &Rect) -> Rect {
    let pts = [
        apply(m, r[0], r[1]),
        apply(m, r[0], r[3]),
        apply(m, r[2], r[1]),
        apply(m, r[2], r[3]),
    ];
    let mut out = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (x, y) in pts {
        out[0] = out[0].min(x);
        out[1] = out[1].min(y);
        out[2] = out[2].max(x);
        out[3] = out[3].max(y);
    }
    out
}

/// Page with /Rotate (clockwise) → upright, trim at (0,0).
pub fn raw_to_visual(trim: &Rect, rot: i32) -> Matrix {
    let [x0, y0, x1, y1] = *trim;
    let (w, h) = (x1 - x0, y1 - y0);
    let r = match rot {
        90 => [0.0, -1.0, 1.0, 0.0, 0.0, w],
        180 => [-1.0, 0.0, 0.0, -1.0, w, h],
        270 => [0.0, 1.0, -1.0, 0.0, h, 0.0],
        _ => IDENTITY,
    };
    compose(&translate(-x0, -y0), &r)
}

/// Counter-clockwise rotation of a W × H cell; the result has its lower-left corner at (0,0).
pub fn card_rotation(rot: i32, w: f64, h: f64) -> Matrix {
    match rot {
        90 => [0.0, 1.0, -1.0, 0.0, h, 0.0],
        180 => [-1.0, 0.0, 0.0, -1.0, w, h],
        270 => [0.0, -1.0, 1.0, 0.0, 0.0, w],
        _ => IDENTITY,
    }
}

pub fn intersect(a: &Rect, b: &Rect) -> Rect {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

/// Sorted values with near-duplicates (and values close to `exclude`) removed.
pub fn uniq(vals: impl IntoIterator<Item = f64>, exclude: &[f64]) -> Vec<f64> {
    let mut v: Vec<f64> = vals.into_iter().collect();
    v.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<f64> = Vec::new();
    for x in v {
        if exclude.iter().any(|e| (x - e).abs() < EPS) {
            continue;
        }
        if out.last().is_none_or(|l| (x - l).abs() > EPS) {
            out.push(x);
        }
    }
    out
}

/// A number for a content stream: at most 4 decimals, no trailing zeros.
pub fn n(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.to_string() }
}

pub fn re(r: &Rect) -> String {
    format!("{} {} {} {} re", n(r[0]), n(r[1]), n(r[2] - r[0]), n(r[3] - r[1]))
}

pub fn mat(m: &Matrix) -> String {
    m.iter().map(|v| n(*v)).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(n(1.0), "1");
        assert_eq!(n(-0.00001), "0");
        assert_eq!(n(2.83465), "2.8346");
        assert_eq!(n(10.5), "10.5");
    }

    #[test]
    fn compose_order() {
        let m = chain(&[translate(1.0, 0.0), card_rotation(90, 10.0, 20.0)]);
        assert_eq!(apply(&m, 0.0, 0.0), (20.0, 1.0));
    }
}
