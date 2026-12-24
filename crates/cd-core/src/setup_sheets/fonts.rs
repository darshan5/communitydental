//! The installed font families (InstalledFontCollection) and System.Drawing's Font.Height, which 24.3 uses for a new
//! text field's height. Both read this computer's TrueType fonts the way GDI+ does: the legacy family name, and the
//! line spacing from the hhea table (ascender - descender + line gap).
use std::collections::BTreeMap;
use std::sync::OnceLock;

struct Family {
    name: String,
    /// Line spacing over the em size.
    ratio: f32,
}

fn families() -> &'static Vec<Family> {
    static F: OnceLock<Vec<Family>> = OnceLock::new();
    F.get_or_init(load)
}

fn font_dirs() -> Vec<std::path::PathBuf> {
    let mut v = vec![];
    if let Ok(w) = std::env::var("WINDIR") {
        v.push(std::path::Path::new(&w).join("Fonts"));
    }
    if let Ok(l) = std::env::var("LOCALAPPDATA") {
        v.push(std::path::Path::new(&l).join("Microsoft").join("Windows").join("Fonts"));
    }
    v
}

fn load() -> Vec<Family> {
    let mut by_key: BTreeMap<String, Family> = BTreeMap::new();
    for dir in font_dirs() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
            if !["ttf", "ttc", "otf"].contains(&ext.as_str()) {
                continue;
            }
            let Ok(data) = std::fs::read(&p) else { continue };
            let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
            for i in 0..count {
                let Ok(face) = ttf_parser::Face::parse(&data, i) else { continue };
                let em = face.units_per_em() as f32;
                let spacing = face.ascender() as f32 - face.descender() as f32 + face.line_gap() as f32;
                for name in family_names(&face) {
                    by_key.entry(name.to_lowercase()).or_insert(Family { name, ratio: spacing / em });
                }
            }
        }
    }
    by_key.into_values().collect()
}

/// The family names a face gives GDI+: its legacy family, or for a variable font one per named instance (the
/// typographic family and the instance's style words other than Regular, Bold and Italic, cut at 31 characters).
fn family_names(face: &ttf_parser::Face) -> Vec<String> {
    let Some(fvar) = face.raw_face().table(ttf_parser::Tag::from_bytes(b"fvar")) else {
        return name_of(face, ttf_parser::name_id::FAMILY).into_iter().collect();
    };
    let u16_at = |o: usize| fvar.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize);
    let (Some(axes_at), Some(axis_count), Some(axis_size), Some(count), Some(size)) = (u16_at(4), u16_at(8), u16_at(10), u16_at(12), u16_at(14)) else {
        return name_of(face, ttf_parser::name_id::FAMILY).into_iter().collect();
    };
    let base = name_of(face, ttf_parser::name_id::TYPOGRAPHIC_FAMILY).or_else(|| name_of(face, ttf_parser::name_id::FAMILY)).unwrap_or_default();
    let mut v = vec![];
    for i in 0..count {
        let at = axes_at + axis_count * axis_size + i * size;
        let Some(sub_id) = u16_at(at) else { break };
        let sub = name_of(face, sub_id as u16).unwrap_or_default();
        let mut words: Vec<&str> = sub.split_whitespace().filter(|w| !["Regular", "Bold", "Italic"].contains(w)).collect();
        // An optical size word leads (Segoe UI Variable's "Light Display" is listed as "Display Light").
        if let Some(p) = words.iter().position(|w| ["Display", "Small", "Text", "Banner", "Heading", "Subheading", "Caption"].contains(w)) {
            let w = words.remove(p);
            words.insert(0, w);
        }
        let mut name = if words.is_empty() { base.clone() } else { format!("{} {}", base, words.join(" ")) };
        if name.chars().count() > 31 {
            name = name.chars().take(31).collect();
        }
        if !v.contains(&name) {
            v.push(name);
        }
    }
    if v.is_empty() {
        v.push(base);
    }
    v
}

fn name_of(face: &ttf_parser::Face, id: u16) -> Option<String> {
    let names = face.names();
    let mut fallback = None;
    for n in names {
        if n.name_id != id {
            continue;
        }
        if n.platform_id == ttf_parser::PlatformId::Windows && n.language_id == 0x0409 {
            if let Some(s) = n.to_string() {
                return Some(s);
            }
        }
        if fallback.is_none() {
            fallback = n.to_string();
        }
    }
    fallback
}

/// The installed families, sorted as InstalledFontCollection lists them (by name, ignoring case).
pub fn installed() -> Vec<String> {
    let mut v: Vec<String> = families().iter().map(|f| f.name.clone()).collect();
    if v.is_empty() {
        v = ["Arial", "Calibri", "Courier New", "Microsoft Sans Serif", "Segoe UI", "Tahoma", "Times New Roman", "Verdana"].iter().map(|s| s.to_string()).collect();
    }
    v.sort_by_key(|a| a.to_lowercase());
    v
}

/// Font.Height for a font of this family and point size at 96 dpi; a family that isn't installed falls back to
/// Microsoft Sans Serif, as GDI+ does.
pub fn height(name: &str, size: f32) -> i32 {
    let fam = families();
    let ratio = fam
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case(name))
        .or_else(|| fam.iter().find(|f| f.name == "Microsoft Sans Serif"))
        .map_or(2318.0 / 2048.0, |f| f.ratio);
    let px = size * 96.0 / 72.0;
    (ratio * px - 1e-4).ceil() as i32
}
