//! Graphics.MeasureString as 24.3 uses it at 96 dpi: the lines text breaks into in a width (DrawStringX draws a PDF's
//! text line by line from these) and the height of the lines (text fields grow to it, GrowthBehavior). Fitted to
//! GDI+'s own results: each glyph's advance is 3% wider than the font's design width (GDI+'s default tracking), a
//! third of an em is kept as padding, a style the font has no face for (bold) is made 1/48 em wider per glyph, lines
//! break after spaces and after ! % ) - ? ] } and before ( [ {, a word wider than the line breaks between
//! characters, and the height is the lines times the font's line spacing (hhea) plus an eighth of an em, cut to a
//! whole pixel. Advance widths come from this computer's TrueType fonts.
use std::collections::HashMap;
use std::sync::OnceLock;

struct Face {
    data: Vec<u8>,
    index: u32,
}

fn faces() -> &'static HashMap<(String, bool), Face> {
    static F: OnceLock<HashMap<(String, bool), Face>> = OnceLock::new();
    F.get_or_init(|| {
        let mut map = HashMap::new();
        let mut dirs = vec![];
        if let Ok(w) = std::env::var("WINDIR") {
            dirs.push(std::path::Path::new(&w).join("Fonts"));
        }
        for dir in dirs {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
                if !["ttf", "ttc"].contains(&ext.as_str()) {
                    continue;
                }
                let Ok(data) = std::fs::read(&p) else { continue };
                let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
                for i in 0..count {
                    let Ok(face) = ttf_parser::Face::parse(&data, i) else { continue };
                    if face.is_italic() {
                        continue;
                    }
                    let family = face
                        .names()
                        .into_iter()
                        .find(|n| n.name_id == ttf_parser::name_id::FAMILY && n.is_unicode())
                        .and_then(|n| n.to_string());
                    let Some(family) = family else { continue };
                    let key = (family.to_lowercase(), face.is_bold());
                    map.entry(key).or_insert(Face { data: data.clone(), index: i });
                }
            }
        }
        map
    })
}

/// The face 24.3 would get for this family and style (GDI's substitute when the family isn't installed), with its
/// file bytes and collection index, and whether the style is simulated (bold asked for, no bold face).
pub(crate) fn face_for(font_name: &str, bold: bool) -> Option<(&'static [u8], u32, bool)> {
    let map = faces();
    let name = font_name.to_lowercase();
    let pick = |n: &str| {
        if let Some(f) = map.get(&(n.to_string(), bold)) {
            return Some((f.data.as_slice(), f.index, false));
        }
        map.get(&(n.to_string(), false)).map(|f| (f.data.as_slice(), f.index, bold))
    };
    pick(&name).or_else(|| pick("microsoft sans serif"))
}

/// The face's file bytes and index (see face_for).
pub(crate) fn face_data(font_name: &str, bold: bool) -> Option<(&'static [u8], u32)> {
    face_for(font_name, bold).map(|(d, i, _)| (d, i))
}

/// The hhea table's line spacing over the em (GDI's Font.GetHeight), and its ascent over the em.
fn hhea(face: &ttf_parser::Face) -> (f32, f32) {
    let h = face.tables().hhea;
    let upem = face.units_per_em() as f32;
    ((h.ascender as f32 - h.descender as f32 + h.line_gap as f32) / upem, h.ascender as f32 / upem)
}

/// The font's ascent (hhea) over its em size: how far below a line's top its baseline sits.
pub fn ascent(font_name: &str, bold: bool) -> f32 {
    match face_data(font_name, bold).and_then(|(d, i)| ttf_parser::Face::parse(d, i).ok()) {
        Some(face) => hhea(&face).1,
        None => 0.9,
    }
}

/// Font.GetHeight() at 96 dpi: the line spacing in pixels.
pub fn line_height(font_name: &str, size: f32, bold: bool) -> f32 {
    let em = size * 96.0 / 72.0;
    match face_data(font_name, bold).and_then(|(d, i)| ttf_parser::Face::parse(d, i).ok()) {
        Some(face) => hhea(&face).0 * em,
        None => em * 1.15,
    }
}

/// The lines Graphics.MeasureString breaks `text` into at `width` pixels (96 dpi): each line's length in characters,
/// with the spaces it ends on and its line break (CR LF or LF) included, so the lengths add up to the text's.
pub fn line_lengths(text: &str, font_name: &str, size: f32, bold: bool, width: f32) -> Vec<usize> {
    let em = size * 96.0 / 72.0;
    match face_for(font_name, bold) {
        Some((d, i, sim)) => match ttf_parser::Face::parse(d, i) {
            Ok(face) => wrap(&face, em, width, text, sim),
            Err(_) => by_paragraph(text),
        },
        None => by_paragraph(text),
    }
}

fn by_paragraph(text: &str) -> Vec<usize> {
    let mut v = vec![];
    let mut n = 0;
    for c in text.chars() {
        n += 1;
        if c == '\n' {
            v.push(n);
            n = 0;
        }
    }
    if n > 0 || v.is_empty() {
        v.push(n);
    }
    v
}

/// A paragraph cut where a line may break: after spaces (with the spaces), after ! % ) - ? ] }, before ( [ {.
fn segments(para: &str) -> Vec<String> {
    let chars: Vec<char> = para.chars().collect();
    let mut out = vec![];
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if "([{".contains(c) && !cur.is_empty() && !cur.ends_with(' ') {
            out.push(std::mem::take(&mut cur));
        }
        cur.push(c);
        let next = chars.get(i + 1).copied();
        if c == ' ' && next != Some(' ') {
            out.push(std::mem::take(&mut cur));
        } else if "!%)-?]}".contains(c) && next.is_some() && next != Some(' ') {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

fn wrap(face: &ttf_parser::Face, em: f32, width: f32, text: &str, simulated_bold: bool) -> Vec<usize> {
    wrap_with(face, em, width, text, simulated_bold, false)
}

/// `typographic`: StringFormat.GenericTypographic's measuring, with the font's own advances and no padding.
fn wrap_with(face: &ttf_parser::Face, em: f32, width: f32, text: &str, simulated_bold: bool, typographic: bool) -> Vec<usize> {
    let upem = face.units_per_em() as f32;
    let extra = if simulated_bold { em / 48.0 } else { 0.0 };
    let track = if typographic { 1.0 } else { 1.03 };
    let adv = |c: char| {
        if c == '\r' {
            return 0.0;
        }
        face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).unwrap_or(0) as f32 * em / upem * track + extra
    };
    let avail = if typographic { width.max(1.0) } else { (width - em / 3.0).max(1.0) };
    let mut out = vec![];
    let paras: Vec<&str> = text.split('\n').collect();
    for (pi, para) in paras.iter().enumerate() {
        // A line feed ending the text starts no line of its own.
        if pi > 0 && pi + 1 == paras.len() && para.is_empty() {
            break;
        }
        // The line break: the LF, with the CR before it (left at the paragraph's end).
        let brk = if pi + 1 < paras.len() { 1 } else { 0 };
        let mut line = 0usize;
        let mut x = 0.0f32;
        for word in segments(para) {
            let w: f32 = word.trim_end_matches(' ').chars().map(adv).sum();
            let ws: f32 = word.chars().map(adv).sum();
            if x > 0.0 && x + w > avail {
                out.push(line);
                line = 0;
                x = 0.0;
            }
            if w > avail {
                // A word wider than the line breaks between characters.
                for c in word.chars() {
                    let a = adv(c);
                    if x > 0.0 && x + a > avail && c != ' ' {
                        out.push(line);
                        line = 0;
                        x = 0.0;
                    }
                    x += a;
                    line += 1;
                }
            } else {
                x += ws;
                line += word.chars().count();
            }
        }
        out.push(line + brk);
    }
    out
}

/// GDI+'s advance for each character of `text` in points at `size` (the 3% tracking, and the simulated bold's
/// extra), as DrawString spaces them.
pub fn gdi_advances(text: &str, font_name: &str, size: f32, bold: bool) -> Vec<f32> {
    let Some((d, i, sim)) = face_for(font_name, bold) else { return text.chars().map(|_| size * 0.5).collect() };
    let Ok(face) = ttf_parser::Face::parse(d, i) else { return text.chars().map(|_| size * 0.5).collect() };
    let upem = face.units_per_em() as f32;
    let extra = if sim { size / 48.0 } else { 0.0 };
    text.chars().map(|c| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).unwrap_or(0) as f32 * size / upem * 1.03 + extra).collect()
}

/// The characters of `text` (to its first line break) that fit on one line `width` pixels wide (96 dpi), with no
/// regard to words: GDI+'s character trimming of the last line that fits in a box.
pub fn fit_chars(text: &str, font_name: &str, size: f32, bold: bool, width: f32) -> usize {
    let em = size * 96.0 / 72.0;
    let avail = (width - em / 3.0).max(0.0);
    let line: String = text.chars().take_while(|c| *c != '\r' && *c != '\n').collect();
    let adv = gdi_advances(&line, font_name, size, bold);
    let mut x = 0.0;
    let mut n = 0;
    for a in adv {
        // Points to 96 dpi pixels.
        x += a * 96.0 / 72.0;
        if x > avail {
            break;
        }
        n += 1;
    }
    n
}

/// The height MeasureString gives for `text` in this font wrapped to `width` pixels (96 dpi), cut to a whole pixel.
pub fn height(text: &str, font_name: &str, size: f32, bold: bool, width: i32) -> i32 {
    // GDI+ measures no text as no height.
    if text.is_empty() {
        return 0;
    }
    let lines = line_lengths(text, font_name, size, bold, width as f32).len().max(1);
    lines_height(lines, font_name, size, bold) as i32
}

/// The lines MeasureString with StringFormat.GenericTypographic breaks `text` into at `width` pixels (96 dpi), as
/// the grids' text is drawn (GridOD.DrawStringX); lengths as for line_lengths.
pub fn typographic_line_lengths(text: &str, font_name: &str, size: f32, bold: bool, width: f32) -> Vec<usize> {
    let em = size * 96.0 / 72.0;
    match face_for(font_name, bold) {
        Some((d, i, sim)) => match ttf_parser::Face::parse(d, i) {
            Ok(face) => wrap_with(&face, em, width, text, sim, true),
            Err(_) => by_paragraph(text),
        },
        None => by_paragraph(text),
    }
}

/// MeasureString's height (not cut to a pixel) for `text` wrapped to `width` pixels: 0 for no text.
pub fn height_f(text: &str, font_name: &str, size: f32, bold: bool, width: i32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let lines = line_lengths(text, font_name, size, bold, width as f32).len().max(1);
    lines_height(lines, font_name, size, bold)
}

/// MeasureString's height for `lines` lines: GDI+ gives one line the font's cell ascent plus cell descent (no line
/// gap), more lines the line spacing each; then an eighth of an em. GDI+'s cell ascent and descent are the OS/2
/// table's Windows ascent and descent (for Arial these equal the hhea values; for Calibri they don't).
fn lines_height(lines: usize, font_name: &str, size: f32, bold: bool) -> f32 {
    let em = size * 96.0 / 72.0;
    if lines == 1 {
        if let Some(face) = face_data(font_name, bold).and_then(|(d, i)| ttf_parser::Face::parse(d, i).ok()) {
            let (asc, desc) = match face.tables().os2 {
                Some(o) => (o.windows_ascender() as f32, (o.windows_descender() as f32).abs()),
                None => (face.tables().hhea.ascender as f32, -(face.tables().hhea.descender as f32)),
            };
            return (asc + desc) / face.units_per_em() as f32 * em + em / 8.0;
        }
    }
    lines as f32 * line_height(font_name, size, bold) + em / 8.0
}

/// Font.Height at 96 dpi: the line spacing rounded up to a whole pixel.
pub fn font_height(font_name: &str, size: f32, bold: bool) -> i32 {
    line_height(font_name, size, bold).ceil() as i32
}
