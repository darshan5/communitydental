//! The graphical tooth chart drawn as 24.3's OpenGL chart (SparksToothChart.ToothChartOpenGL) draws it: its tooth
//! models (from its source) in an orthographic front view of both arches, facial and occlusal, lit with its light and
//! materials. The geometry here is shared with the app's live chart; `render` makes the picture sheets print
//! (SheetPrinting.GetToothChartHelper), rasterized the way OpenGL fills it.
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::tooth_chart::{from_ordinal, is_anterior, is_maxillary, is_primary, is_right, perm_to_pri, pri_to_perm, to_int, Group, ToothChartState, ToothState};
pub use crate::tooth_lines::rct_lines;

/// A tooth model: vertices and normals, and each group's polygons (vertex, normal) as the OBJ lists them.
pub struct Model {
    pub verts: Vec<[f32; 3]>,
    pub norms: Vec<[f32; 3]>,
    pub groups: Vec<(Group, Vec<Vec<(usize, usize)>>)>,
}

pub fn parse_obj(text: &str, flip: bool) -> Model {
    let mut m = Model { verts: vec![], norms: vec![], groups: vec![] };
    let mut cur: Option<(Group, Vec<Vec<(usize, usize)>>)> = None;
    let num = |s: &str| s.trim().parse::<f32>().unwrap_or(0.0);
    for line in text.lines() {
        let line = line.trim_end();
        if line.starts_with('#') || line.starts_with("mtllib") || line.starts_with("usemtl") || line.starts_with('o') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("v ") {
            let p: Vec<f32> = rest.split(' ').filter(|x| !x.is_empty()).map(num).collect();
            m.verts.push([if flip { -p[0] } else { p[0] }, p[1], p[2]]);
        } else if let Some(rest) = line.strip_prefix("vn") {
            let p: Vec<f32> = rest.split(' ').filter(|x| !x.is_empty()).map(num).collect();
            m.norms.push([if flip { -p[0] } else { p[0] }, p[1], p[2]]);
        } else if line.starts_with('g') {
            if let Some(g) = cur.take() {
                m.groups.push(g);
            }
            cur = Some((Group::from_obj(line), vec![]));
        } else if let Some(rest) = line.strip_prefix("f ") {
            let face: Vec<(usize, usize)> = rest
                .split(' ')
                .filter(|x| !x.is_empty())
                .filter_map(|t| {
                    let mut it = t.split('/');
                    let v: usize = it.next()?.parse().ok()?;
                    let n: usize = it.nth(1).and_then(|x| x.parse().ok()).unwrap_or(v);
                    Some((v - 1, n - 1))
                })
                .collect();
            if let Some(g) = cur.as_mut() {
                g.1.push(face);
            }
        }
    }
    if let Some(g) = cur.take() {
        m.groups.push(g);
    }
    m
}

pub fn model_text(id: &str) -> &'static str {
    macro_rules! obj {
        ($f:literal) => {
            include_str!(concat!("../assets/teeth/", $f, ".obj"))
        };
    }
    match id {
        "1" | "16" => obj!("tooth1"),
        "2" | "15" => obj!("tooth2"),
        "3" | "14" => obj!("tooth3"),
        "4" | "13" => obj!("tooth4"),
        "5" | "12" => obj!("tooth5"),
        "6" | "11" => obj!("tooth6"),
        "7" | "10" => obj!("tooth7"),
        "8" | "9" => obj!("tooth8"),
        "17" | "32" => obj!("tooth32"),
        "18" | "31" => obj!("tooth31"),
        "19" | "30" => obj!("tooth30"),
        "20" | "29" => obj!("tooth29"),
        "21" | "28" => obj!("tooth28"),
        "22" | "27" => obj!("tooth27"),
        "23" | "24" | "25" | "26" => obj!("tooth25"),
        "A" | "J" => obj!("toothA"),
        "B" | "I" => obj!("toothB"),
        "C" | "H" => obj!("toothC"),
        "D" | "G" => obj!("toothD"),
        "E" | "F" => obj!("toothE"),
        "P" | "O" | "Q" | "N" => obj!("toothP"),
        "R" | "M" => obj!("toothR"),
        "S" | "L" => obj!("toothS"),
        "T" | "K" => obj!("toothT"),
        _ => obj!("implant"),
    }
}

/// The models, loaded once: teeth 9-24 (and their primary teeth) are the right side's mirrored.
pub fn models() -> &'static HashMap<String, Model> {
    static MODELS: OnceLock<HashMap<String, Model>> = OnceLock::new();
    MODELS.get_or_init(|| {
        let mut out = HashMap::new();
        for i in 1..=52 {
            let id = from_ordinal(i);
            let n = to_int(&id);
            out.insert(id.clone(), parse_obj(model_text(&id), (9..=24).contains(&n)));
        }
        out.insert("implant".into(), parse_obj(model_text("implant"), false));
        out
    })
}

/// ToothGraphic.GetWidth and GetDefaultOrthographicXpos.
pub fn width(n: i32) -> f32 {
    match n {
        1 | 16 => 8.5,
        2 | 15 => 9.0,
        3 | 14 => 10.0,
        4 | 5 | 13 | 12 => 7.0,
        6 | 11 => 7.5,
        7 | 10 => 6.5,
        8 | 9 => 8.5,
        17 | 32 => 10.0,
        18 | 31 => 10.5,
        19 | 30 => 11.0,
        20 | 21 | 29 | 28 | 22 | 27 => 7.0,
        _ => 5.0,
    }
}

pub fn trans_x(id: &str) -> f32 {
    static XS: OnceLock<[f32; 33]> = OnceLock::new();
    let xs = XS.get_or_init(|| {
        let mut x = [0f32; 33];
        x[8] = -width(8) / 2.0;
        for t in (1..8).rev() {
            x[t] = x[t + 1] - width(t as i32 + 1) / 2.0 - width(t as i32) / 2.0;
        }
        for t in 9..=16 {
            x[t] = -x[17 - t];
        }
        x[24] = width(24) / 2.0;
        for t in (17..24).rev() {
            x[t] = x[t + 1] + width(t as i32 + 1) / 2.0 + width(t as i32) / 2.0;
        }
        for t in 25..=32 {
            x[t] = -x[49 - t];
        }
        x
    });
    let n = to_int(id);
    if (1..=32).contains(&n) { xs[n as usize] } else { 0.0 }
}

/// ToothChartData.GetTransYfacial and GetTransYocclusal.
pub fn trans_y_facial(id: &str) -> f32 {
    let basic = 29.0;
    match id {
        "6" | "11" | "7" | "10" => basic + 1.0,
        "8" | "9" => basic + 2.0,
        "22" | "27" | "23" | "24" | "25" | "26" => -basic - 2.0,
        _ if is_maxillary(id) => basic,
        _ => -basic,
    }
}

pub fn trans_y_occlusal(id: &str) -> f32 {
    if is_maxillary(id) { 13.0 } else { -13.0 }
}

pub type M3 = [[f32; 3]; 3];

pub fn rot(deg: f32, axis: usize) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    match axis {
        0 => [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]],
        1 => [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]],
        _ => [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]],
    }
}

pub fn mul(a: &M3, b: &M3) -> M3 {
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    r
}

pub fn apply(m: &M3, v: [f32; 3]) -> [f32; 3] {
    [m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2], m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2], m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2]]
}

pub const IDENT: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// A rigid placement: rotate, then translate.
#[derive(Clone, Copy)]
pub struct Place {
    pub m: M3,
    pub t: [f32; 3],
}

impl Place {
    pub fn point(&self, v: [f32; 3]) -> [f32; 3] {
        let p = apply(&self.m, v);
        [p[0] + self.t[0], p[1] + self.t[1], p[2] + self.t[2]]
    }
    pub fn normal(&self, n: [f32; 3]) -> [f32; 3] {
        apply(&self.m, n)
    }
    /// This placement followed by a translation and rotation inside it (OpenGL's glTranslate then glRotate).
    pub fn then(&self, t: [f32; 3], r: &M3) -> Place {
        Place { m: mul(&self.m, r), t: self.point(t) }
    }
}

/// RotateAndTranslateUser.
pub fn user(t: &ToothState) -> ([f32; 3], M3) {
    let (sm, so, sb) = (t.shift_m, t.shift_o, t.shift_b);
    let (tm, tb, rr) = (t.tip_m, t.tip_b, t.rotate);
    let (tr, a, b, c) = match (is_right(&t.id), is_maxillary(&t.id)) {
        (true, true) => ([sm, -so, sb], tm, -tb, rr),
        (true, false) => ([sm, so, sb], -tm, tb, -rr),
        (false, true) => ([-sm, -so, sb], -tm, -tb, rr),
        (false, false) => ([-sm, so, sb], tm, tb, -rr),
    };
    (tr, mul(&mul(&rot(a, 2), &rot(b, 0)), &rot(c, 1)))
}

pub fn place_facial(t: &ToothState) -> Place {
    let base = Place { m: IDENT, t: [trans_x(&t.id), trans_y_facial(&t.id), 0.0] };
    let (tr, r) = user(t);
    base.then(tr, &r)
}

pub fn occlusal_rot(id: &str) -> M3 {
    if is_maxillary(id) {
        rot(-110.0, 0)
    } else if is_anterior(id) {
        rot(110.0, 0)
    } else {
        rot(120.0, 0)
    }
}

pub fn place_occlusal(t: &ToothState) -> Place {
    let base = Place { m: occlusal_rot(&t.id), t: [trans_x(&t.id), trans_y_occlusal(&t.id), 0.0] };
    let (tr, r) = user(t);
    base.then(tr, &r)
}

pub fn rgba(argb: i32) -> [f32; 4] {
    let u = argb as u32;
    [((u >> 16) & 255) as f32 / 255.0, ((u >> 8) & 255) as f32 / 255.0, (u & 255) as f32 / 255.0, ((u >> 24) & 255) as f32 / 255.0]
}


/// OpenGL's fixed-function light for one vertex: global ambient .2, light ambient .2, diffuse .6, specular 1 with
/// shininess 90, the light from (-.5, .1, 1).
pub fn shade(n: [f32; 3], mat: [f32; 3], spec: f32) -> [f32; 3] {
    let l = {
        let v = [-0.5f32, 0.1, 1.0];
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / len, v[1] / len, v[2] / len]
    };
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
    let n = [n[0] / len, n[1] / len, n[2] / len];
    let nl = (n[0] * l[0] + n[1] * l[1] + n[2] * l[2]).max(0.0);
    let h = {
        let v = [l[0], l[1], l[2] + 1.0];
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / len, v[1] / len, v[2] / len]
    };
    let nh = (n[0] * h[0] + n[1] * h[1] + n[2] * h[2]).max(0.0);
    let s = if nl > 0.0 { spec * nh.powf(90.0) } else { 0.0 };
    [0, 1, 2].map(|i| (mat[i] * 0.4 + mat[i] * 0.6 * nl + s).min(1.0))
}


/// The raster font of the OpenGL chart's tooth numbers (ToothChartOpenGL.MakeRasterFont): rows top to bottom.
fn glyph(c: char) -> Option<&'static [&'static str]> {
    Some(match c {
        '+' => &["00000", "00000", "00100", "00100", "11111", "00100", "00100", "00000", "00000"],
        '-' => &["00000", "00000", "00000", "00000", "11111", "00000", "00000", "00000", "00000"],
        'A' => &["0001000", "0001000", "0010100", "0010100", "0100010", "0100010", "0111110", "1000001", "1000001"],
        'B' => &["11110", "10001", "10001", "10001", "11110", "10001", "10001", "10001", "11110"],
        'C' => &["011110", "100001", "100000", "100000", "100000", "100000", "100000", "100001", "011110"],
        'D' => &["111100", "100010", "100001", "100001", "100001", "100001", "100001", "100010", "111100"],
        'E' => &["11111", "10000", "10000", "10000", "11110", "10000", "10000", "10000", "11111"],
        'F' => &["11111", "10000", "10000", "10000", "11110", "10000", "10000", "10000", "10000"],
        'G' => &["011110", "100001", "100000", "100000", "100111", "100001", "100001", "100011", "011101"],
        'H' => &["100001", "100001", "100001", "100001", "111111", "100001", "100001", "100001", "100001"],
        'I' => &["111", "010", "010", "010", "010", "010", "010", "010", "111"],
        'J' => &["00001", "00001", "00001", "00001", "00001", "00001", "10001", "10001", "01110"],
        'K' => &["100001", "100010", "100100", "101000", "110000", "101000", "100100", "100010", "100001"],
        'L' => &["10000", "10000", "10000", "10000", "10000", "10000", "10000", "10000", "11111"],
        'M' => &["1000001", "1000001", "1100011", "1100011", "1010101", "1010101", "1001001", "1001001", "1000001"],
        'N' => &["100001", "110001", "110001", "101001", "101001", "100101", "100011", "100011", "100001"],
        'O' => &["011110", "100001", "100001", "100001", "100001", "100001", "100001", "100001", "011110"],
        'P' => &["111110", "100001", "100001", "100001", "111110", "100000", "100000", "100000", "100000"],
        'Q' => &["011110", "100001", "100001", "100001", "100001", "100001", "100101", "100010", "011101"],
        'R' => &["111110", "100001", "100001", "100001", "111110", "100100", "100010", "100010", "100001"],
        'S' => &["011110", "100001", "100000", "100000", "011110", "000001", "000001", "100001", "011110"],
        'T' => &["1111111", "0001000", "0001000", "0001000", "0001000", "0001000", "0001000", "0001000", "0001000"],
        '0' => &["01110", "10001", "10001", "10001", "10001", "10001", "10001", "10001", "01110"],
        '1' => &["0010", "1110", "0010", "0010", "0010", "0010", "0010", "0010", "0010"],
        '2' => &["01110", "10001", "00001", "00001", "00010", "00100", "01000", "10000", "11111"],
        '3' => &["01110", "10001", "00001", "00001", "00110", "00001", "00001", "10001", "01110"],
        '4' => &["00010", "00110", "00110", "01010", "01010", "10010", "11111", "00010", "00010"],
        '5' => &["11111", "10000", "10000", "11110", "10001", "00001", "00001", "10001", "01110"],
        '6' => &["01110", "10001", "10000", "10000", "11110", "10001", "10001", "10001", "01110"],
        '7' => &["11111", "00001", "00010", "00010", "00100", "00100", "01000", "01000", "01000"],
        '8' => &["01110", "10001", "10001", "10001", "01110", "10001", "10001", "10001", "01110"],
        '9' => &["01110", "10001", "10001", "10001", "01111", "00001", "00001", "10001", "01110"],
        _ => return None,
    })
}

/// A software stand-in for the OpenGL state the chart uses: a color buffer, a depth buffer, and the projection of the
/// chart's 130 by 97.34 mm scene kept whole in the picture (ToothChartData's IsWide rule).
struct Gl {
    w: usize,
    h: usize,
    color: Vec<[u8; 3]>,
    depth: Vec<f32>,
    wp: f32,
    hp: f32,
    /// ToothChartData.ScaleMmToPix and PixelScaleRatio.
    scale: f32,
    psr: f32,
}

fn to_u8(c: f32) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
}

impl Gl {
    fn new(w: usize, h: usize, background: [f32; 3]) -> Gl {
        let (mut wp, mut hp) = (130.0f32, 97.34f32);
        let (scale, target_w) = if wp / (w as f32) < hp / (h as f32) {
            wp = hp * w as f32 / h as f32;
            (h as f32 / 97.34, ((410.0f32 / 307.0) * h as f32) as i32)
        } else {
            hp = wp * h as f32 / w as f32;
            (w as f32 / 130.0, w as i32)
        };
        let bg = background.map(to_u8);
        Gl { w, h, color: vec![bg; w * h], depth: vec![f32::NEG_INFINITY; w * h], wp, hp, scale, psr: target_w as f32 / 410.0 }
    }
    /// Scene millimetres to window coordinates (x right, y up, as OpenGL's window).
    fn win(&self, p: [f32; 3]) -> (f32, f32) {
        ((p[0] + self.wp / 2.0) / self.wp * self.w as f32, (p[1] + self.hp / 2.0) / self.hp * self.h as f32)
    }
    fn idx(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return None;
        }
        // Window row y (from the bottom) is picture row h-1-y.
        Some((self.h - 1 - y as usize) * self.w + x as usize)
    }
    fn put(&mut self, x: i32, y: i32, c: [f32; 3], alpha: f32) {
        if let Some(i) = self.idx(x, y) {
            let d = self.color[i];
            self.color[i] = [0, 1, 2].map(|k| to_u8(c[k] * alpha + d[k] as f32 / 255.0 * (1.0 - alpha)));
        }
    }
    /// A filled triangle with colors per corner (smooth shading) and the depth test when `depth` is on.
    fn tri(&mut self, p: [([f32; 3], [f32; 3]); 3], depth: bool) {
        let v: Vec<(f32, f32, f32, [f32; 3])> = p
            .iter()
            .map(|(q, c)| {
                let (x, y) = self.win(*q);
                (x, y, q[2], *c)
            })
            .collect();
        let area = (v[1].0 - v[0].0) * (v[2].1 - v[0].1) - (v[2].0 - v[0].0) * (v[1].1 - v[0].1);
        if area.abs() < 1e-9 {
            return;
        }
        let minx = v.iter().map(|a| a.0).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
        let maxx = v.iter().map(|a| a.0).fold(f32::MIN, f32::max).ceil().min(self.w as f32) as i32;
        let miny = v.iter().map(|a| a.1).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
        let maxy = v.iter().map(|a| a.1).fold(f32::MIN, f32::max).ceil().min(self.h as f32) as i32;
        let edge = |a: (f32, f32), b: (f32, f32), x: f32, y: f32| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
        let s = area.signum();
        // The top-left rule for pixels exactly on an edge.
        let owns = |a: (f32, f32), b: (f32, f32)| {
            let (dx, dy) = ((b.0 - a.0) * s, (b.1 - a.1) * s);
            dy < 0.0 || (dy == 0.0 && dx > 0.0)
        };
        let pts = [(v[0].0, v[0].1), (v[1].0, v[1].1), (v[2].0, v[2].1)];
        let own = [owns(pts[1], pts[2]), owns(pts[2], pts[0]), owns(pts[0], pts[1])];
        for y in miny..maxy {
            for x in minx..maxx {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let e = [edge(pts[1], pts[2], px, py) * s, edge(pts[2], pts[0], px, py) * s, edge(pts[0], pts[1], px, py) * s];
                if (0..3).any(|k| e[k] < 0.0 || (e[k] == 0.0 && !own[k])) {
                    continue;
                }
                let a = area.abs();
                let (w0, w1, w2) = (e[0] / a, e[1] / a, e[2] / a);
                let z = w0 * v[0].2 + w1 * v[1].2 + w2 * v[2].2;
                let Some(i) = self.idx(x, y) else { continue };
                if depth {
                    if z <= self.depth[i] {
                        continue;
                    }
                    self.depth[i] = z;
                }
                let c = [0, 1, 2].map(|k| w0 * v[0].3[k] + w1 * v[1].3[k] + w2 * v[2].3[k]);
                self.color[i] = c.map(to_u8);
            }
        }
    }
    /// A line strip `width` pixels wide with OpenGL's line smoothing: blended by coverage, or (blending off) every
    /// touched pixel written whole.
    fn strip(&mut self, pts: &[[f32; 3]], width: f32, c: [f32; 3], blend: bool) {
        let w: Vec<(f32, f32)> = pts.iter().map(|p| self.win(*p)).collect();
        for s in w.windows(2) {
            let (a, b) = (s[0], s[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-6 {
                continue;
            }
            let (ux, uy) = (dx / len, dy / len);
            let r = width / 2.0 + 1.0;
            let minx = (a.0.min(b.0) - r).floor() as i32;
            let maxx = (a.0.max(b.0) + r).ceil() as i32;
            let miny = (a.1.min(b.1) - r).floor() as i32;
            let maxy = (a.1.max(b.1) + r).ceil() as i32;
            for y in miny..=maxy {
                for x in minx..=maxx {
                    let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                    let along = px * ux + py * uy;
                    let across = (px * -uy + py * ux).abs();
                    // Coverage of the pixel by the line's rectangle (a box filter, one pixel wide).
                    let cov_across = (width / 2.0 + 0.5 - across).clamp(0.0, 1.0).min(width);
                    let cov_along = (along + 0.5).clamp(0.0, 1.0).min((len - along + 0.5).clamp(0.0, 1.0));
                    let cov = cov_across * cov_along;
                    if cov <= 0.0 {
                        continue;
                    }
                    if blend {
                        self.put(x, y, c, cov);
                    } else {
                        self.put(x, y, c, 1.0);
                    }
                }
            }
        }
    }
    /// A square point of `size` pixels (no point smoothing).
    fn point(&mut self, p: [f32; 3], size: f32, c: [f32; 3]) {
        let (x, y) = self.win(p);
        let n = (size.round() as i32).max(1);
        let (x0, y0) = if n % 2 == 1 { (x.floor() as i32 - n / 2, y.floor() as i32 - n / 2) } else { ((x + 0.5).floor() as i32 - n / 2, (y + 0.5).floor() as i32 - n / 2) };
        for yy in y0..y0 + n {
            for xx in x0..x0 + n {
                self.put(xx, yy, c, 1.0);
            }
        }
    }
    /// glRasterPos then glCallLists of the raster font: each glyph's bits from its lower left corner, advancing its width
    /// plus one.
    fn text(&mut self, p: [f32; 3], text: &str, c: [f32; 3]) {
        let (x, y) = self.win(p);
        let (mut x0, y0) = (x.floor() as i32, y.floor() as i32);
        for ch in text.chars() {
            let Some(rows) = glyph(ch) else { continue };
            let gw = rows[0].len() as i32;
            for (r, row) in rows.iter().enumerate() {
                let yy = y0 + (rows.len() - 1 - r) as i32;
                for (k, bit) in row.chars().enumerate() {
                    if bit == '1' {
                        self.put(x0 + k as i32, yy, c, 1.0);
                    }
                }
            }
            x0 += gw + 1;
        }
    }
    fn image(&self) -> image::RgbaImage {
        let mut img = image::RgbaImage::new(self.w as u32, self.h as u32);
        for (i, c) in self.color.iter().enumerate() {
            img.put_pixel((i % self.w) as u32, (i / self.w) as u32, image::Rgba([c[0], c[1], c[2], 255]));
        }
        img
    }
}

fn rgb(argb: i32) -> [f32; 3] {
    let c = rgba(argb);
    [c[0], c[1], c[2]]
}

/// ToothChartOpenGL.DrawTooth for one placement: each shown group lit as OpenGL lights it.
fn draw_model(gl: &mut Gl, model: &Model, place: &Place, color_of: &dyn Fn(Group) -> Option<([f32; 3], f32)>) {
    for (g, faces) in &model.groups {
        let Some((mat, spec)) = color_of(*g) else { continue };
        for f in faces {
            if f.len() < 3 {
                continue;
            }
            let pts: Vec<([f32; 3], [f32; 3])> = f
                .iter()
                .map(|&(vi, ni)| {
                    let p = place.point(model.verts.get(vi).copied().unwrap_or_default());
                    let n = place.normal(model.norms.get(ni).copied().unwrap_or([0.0, 0.0, 1.0]));
                    (p, shade(n, mat, spec))
                })
                .collect();
            for k in 1..pts.len() - 1 {
                gl.tri([pts[0], pts[k], pts[k + 1]], true);
            }
        }
    }
}

/// The chart's picture at a size, as SheetPrinting.GetToothChartHelper gets it from the OpenGL chart (ToothChartOpenGL
/// DrawScene, then the bitmap read back).
pub fn render(st: &ToothChartState, w: u32, h: u32) -> image::RgbaImage {
    let mut gl = Gl::new(w as usize, h as usize, rgb(st.color_background));
    let models = models();
    let psr = gl.psr;
    // ToothChartWrapper.ResetTeeth's order: each permanent tooth, then its primary tooth.
    let mut order = vec![];
    for i in 1..=32 {
        let id = i.to_string();
        order.push(id.clone());
        let pri = perm_to_pri(&id);
        if !pri.is_empty() {
            order.push(pri);
        }
    }
    for id in &order {
        let Some(t) = st.teeth.get(id) else { continue };
        let Some(model) = models.get(id) else { continue };
        let unerupted = t.shift_o < -10.0;
        let color_of = |g: Group| -> Option<([f32; 3], f32)> {
            if matches!(g, Group::Buildup | Group::None) {
                return None;
            }
            let (c, vis) = t.group(g);
            if !vis {
                return None;
            }
            let mut m = rgba(c);
            if unerupted {
                m = m.map(|x| x / 2.0);
            }
            Some(([m[0], m[1], m[2]], if g == Group::Cementum { 0.1 } else { 1.0 }))
        };
        // DrawFacialView.
        let pf = place_facial(t);
        if t.visible || (t.is_crown && t.is_implant) || t.is_pontic {
            draw_model(&mut gl, model, &pf, &color_of);
        }
        if let Some(cx) = t.big_x {
            let (top, bottom) = if is_maxillary(id) { (12.0, -6.0) } else { (6.0, -12.0) };
            let p = |x: f32, y: f32| pf.point([x, y, 6.0]);
            gl.strip(&[p(-2.0, top), p(2.0, bottom)], 2.0 * psr, rgb(cx), true);
            gl.strip(&[p(2.0, top), p(-2.0, bottom)], 2.0 * psr, rgb(cx), true);
        }
        if t.visible && t.is_rct {
            let c = rgb(t.color_rct);
            let lines = rct_lines(id);
            for l in &lines {
                let pts: Vec<[f32; 3]> = l.iter().map(|v| pf.point(*v)).collect();
                gl.strip(&pts, 2.2 * psr, c, true);
            }
            for l in &lines {
                for v in l.iter().skip(1).take(l.len().saturating_sub(2)) {
                    gl.point(pf.point(*v), 1.8 * psr, c);
                }
            }
        }
        let (bu_color, bu_vis) = t.group(Group::Buildup);
        if t.visible && bu_vis {
            let c = rgb(bu_color);
            for (g, faces) in &model.groups {
                if *g != Group::Buildup {
                    continue;
                }
                for f in faces {
                    let pts: Vec<[f32; 3]> = f.iter().map(|&(vi, _)| pf.point(model.verts[vi])).collect();
                    for k in 1..pts.len().saturating_sub(1) {
                        gl.tri([(pts[0], c), (pts[k], c), (pts[k + 1], c)], false);
                    }
                }
            }
        }
        if t.is_implant {
            let place = if is_maxillary(id) { pf.then([0.0; 3], &rot(180.0, 2)) } else { pf };
            if let Some(imp) = models.get("implant") {
                let ci = rgb(t.color_implant);
                draw_model(&mut gl, imp, &place, &|_| Some((ci, 1.0)));
            }
        }
        // DrawOcclusalView.
        let po = place_occlusal(t);
        let pri = perm_to_pri(id);
        let covered = !is_primary(id) && !pri.is_empty() && st.teeth.get(&pri).is_some_and(|p| p.visible);
        if !covered && (t.visible || (t.is_crown && t.is_implant)) {
            draw_model(&mut gl, model, &po, &color_of);
        }
        if t.visible && t.is_sealant {
            let c = rgb(t.color_sealant);
            let line: Vec<[f32; 3]> = if is_maxillary(id) {
                vec![[1.5, -4.0, 1.5], [0.75, -4.0, 2.25], [-0.75, -4.0, 2.25], [-1.5, -4.0, 1.5], [-1.5, -4.0, 0.75], [1.5, -4.0, -0.75], [1.5, -4.0, -1.5], [0.75, -4.0, -2.25], [-0.75, -4.0, -2.25], [-1.5, -4.0, -1.5]]
            } else {
                vec![[-1.5, 4.0, 1.5], [-0.75, 4.0, 2.25], [0.75, 4.0, 2.25], [1.5, 4.0, 1.5], [1.5, 4.0, 0.75], [-1.5, 4.0, -0.75], [-1.5, 4.0, -1.5], [-0.75, 4.0, -2.25], [0.75, 4.0, -2.25], [1.5, 4.0, -1.5]]
            };
            let pts: Vec<[f32; 3]> = line.iter().map(|v| po.point(*v)).collect();
            gl.strip(&pts, 2.0 * psr, c, true);
            for p in pts.iter().skip(1).take(pts.len().saturating_sub(2)) {
                gl.point(*p, 1.7 * psr, c);
            }
        }
    }
    // DrawWatches.
    let mut watch: Vec<(String, &ToothState)> = vec![];
    for id in &order {
        let Some(t) = st.teeth.get(id) else { continue };
        if t.watch.is_some() && !is_primary(id) {
            watch.retain(|(k, _)| k != id);
            watch.push((id.clone(), t));
        }
    }
    for id in &order {
        let Some(t) = st.teeth.get(id) else { continue };
        if t.watch.is_some() && is_primary(id) && t.visible {
            let k = pri_to_perm(id);
            if let Some(e) = watch.iter_mut().find(|(x, _)| *x == k) {
                e.1 = t;
            } else {
                watch.push((k, t));
            }
        }
    }
    let to_mm = 1.0 / gl.scale;
    for (_, t) in &watch {
        let x = if is_right(&t.id) { trans_x(&t.id) + t.shift_m } else { trans_x(&t.id) - t.shift_m };
        let dy = if is_maxillary(&t.id) { psr * 150.0 * to_mm } else { psr * -140.0 * to_mm };
        let wl: Vec<[f32; 3]> = [[0.0, 0.0], [0.8, -2.65], [1.6, 0.0], [2.4, -2.65], [3.2, 0.0]].iter().map(|p| [x + p[0] + psr * -6.0 * to_mm, p[1] + dy, 0.0]).collect();
        let cw = rgb(t.watch.unwrap_or(0));
        gl.strip(&wl, 3.0 * psr, [1.0, 1.0, 1.0], false);
        gl.strip(&wl, 0.6 * psr, cw, false);
        for p in &wl {
            gl.point(*p, 2.0 * psr, [1.0, 1.0, 1.0]);
        }
        for p in &wl {
            gl.point(*p, 0.4 * psr, cw);
        }
    }
    // DrawNumbersAndLines.
    let ct = rgb(st.color_text);
    gl.strip(&[[-65.0, 0.0, 0.0], [65.0, 0.0, 0.0]], psr, ct, false);
    for i in 1..=52 {
        let id = from_ordinal(i);
        let Some(t) = st.teeth.get(&id) else { continue };
        if t.hide_number {
            continue;
        }
        if is_primary(&id) && !st.teeth.get(&pri_to_perm(&id)).is_some_and(|p| p.show_primary_letter) {
            continue;
        }
        let text = crate::tooth_chart::display_graphic(&id, st.nomenclature);
        // MeasureStringMm: each glyph's width plus one, plus two; 12 pixels high.
        let px: i32 = text.chars().filter_map(glyph).map(|g| g[0].len() as i32 + 1).sum::<i32>() + 2;
        let (wmm, hmm) = (px as f32 * to_mm, 12.0 * to_mm);
        // ToothChartData.GetNumberRecMm (origin at the lower left).
        let mut y = 0.0;
        if is_maxillary(&id) {
            y += if is_primary(&id) { 4.9 } else { 0.8 };
        } else {
            y -= hmm + if is_primary(&id) { 4.9 } else { 0.8 };
        }
        let mut x = trans_x(&id) - wmm / 2.0;
        x += if is_right(&id) { t.shift_m } else { -t.shift_m };
        let bg = rgb(st.color_background);
        gl.tri([([x, y, 14.0], bg), ([x, y + hmm, 14.0], bg), ([x + wmm, y + hmm, 14.0], bg)], false);
        gl.tri([([x, y, 14.0], bg), ([x + wmm, y + hmm, 14.0], bg), ([x + wmm, y, 14.0], bg)], false);
        gl.text([x + 2.0 * to_mm, y + 2.0 * to_mm, 15.0], &text, ct);
    }
    // DrawDrawingSegments (points in the 410 by 307 drawing's pixels; ToothChartData.PointDrawingPixToMm).
    for (c, pts) in &st.drawings {
        let p: Vec<[f32; 3]> = pts.iter().map(|(x, y)| [x * psr * to_mm - 65.0, 97.34 / 2.0 - y * psr * to_mm, 0.0]).collect();
        let col = rgb(*c);
        gl.strip(&p, 2.2 * psr, col, true);
        for q in p.iter().skip(1).take(p.len().saturating_sub(2)) {
            gl.point(*q, 1.8 * psr, col);
        }
    }
    gl.image()
}
