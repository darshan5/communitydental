//! Graphics.MeasureString's height for wrapped text, which 24.3 uses to grow text fields (GrowthBehavior): the text is
//! wrapped at spaces into the field's width less GDI+'s padding, and the height is the number of lines times the
//! font's line spacing plus a little. Advance widths come from this computer's TrueType fonts. This approximates
//! GDI+'s layout, so a long text near a line break can wrap a line differently or come out a pixel off.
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

/// The height MeasureString gives for `text` in this font wrapped to `width` pixels (96 dpi), truncated to a whole pixel.
pub fn height(text: &str, font_name: &str, size: f32, bold: bool, width: i32) -> i32 {
    let map = faces();
    let face = map
        .get(&(font_name.to_lowercase(), bold))
        .or_else(|| map.get(&(font_name.to_lowercase(), false)))
        .or_else(|| map.get(&("microsoft sans serif".to_string(), false)));
    let em = size * 96.0 / 72.0;
    let Some(face) = face.and_then(|f| ttf_parser::Face::parse(&f.data, f.index).ok()) else {
        let lines = text.split('\n').count().max(1);
        return (lines as f32 * em * 1.15) as i32;
    };
    let upem = face.units_per_em() as f32;
    let line = (face.ascender() as f32 - face.descender() as f32 + face.line_gap() as f32) * em / upem;
    let adv = |c: char| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).unwrap_or(0) as f32 * em / upem;
    // Fitted to GDI+'s results for 160 random strings in 8 fonts (126 exact; the rest a line apart or a pixel off).
    let avail = (width as f32 - em * 0.7).max(1.0);
    let mut lines = 0usize;
    for para in text.replace("\r\n", "\n").split('\n') {
        lines += 1;
        let mut x = 0.0f32;
        for word in para.split_inclusive(' ') {
            let w: f32 = word.trim_end_matches(' ').chars().map(adv).sum();
            let ws: f32 = word.chars().map(adv).sum();
            if x > 0.0 && x + w > avail {
                lines += 1;
                x = 0.0;
            }
            if w > avail {
                // A word wider than the line breaks between characters.
                for c in word.chars() {
                    let a = adv(c);
                    if x > 0.0 && x + a > avail && c != ' ' {
                        lines += 1;
                        x = 0.0;
                    }
                    x += a;
                }
            } else {
                x += ws;
            }
        }
    }
    (lines as f32 * line + 1.5) as i32
}
