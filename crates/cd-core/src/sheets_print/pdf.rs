//! The PDF file for laid-out sheet pages. PdfSharp's text is positioned the same way (see the parent module); unlike
//! PdfSharp, which names its TrueType fonts without including them, the fonts are embedded (only the characters
//! used), so the file shows the same on a computer without them.
use super::{Doc, Op, Rgb};
use crate::sheets_fill::measure;
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use std::collections::BTreeMap;

/// A font as used in the document: its face, and the glyphs used with a character for each.
struct FontUse {
    data: &'static [u8],
    index: u32,
    glyphs: BTreeMap<u16, char>,
}

fn face_key(font: &str, bold: bool) -> Option<(usize, u32)> {
    measure::face_data(font, bold).map(|(d, i)| (d.as_ptr() as usize, i))
}

fn deflate(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
}

fn rgb(c: Rgb) -> (f32, f32, f32) {
    (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0)
}

/// A subset font's name tag: six capitals from the glyphs used.
fn tag(glyphs: &BTreeMap<u16, char>, n: usize) -> String {
    let mut h: u64 = 1469598103934665603 ^ n as u64;
    for g in glyphs.keys() {
        h = (h ^ *g as u64).wrapping_mul(1099511628211);
    }
    (0..6).map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char).collect()
}

fn ps_name(face: &ttf_parser::Face) -> String {
    let name = face
        .names()
        .into_iter()
        .find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME && n.is_unicode())
        .and_then(|n| n.to_string())
        .unwrap_or_else(|| "Font".into());
    name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

/// Writes the document (one PDF page per page).
pub fn write(doc: &Doc, title: &str) -> Vec<u8> {
    // The fonts and glyphs used.
    let mut fonts: Vec<FontUse> = vec![];
    let mut font_of: BTreeMap<(usize, u32), usize> = BTreeMap::new();
    for op in doc.pages.iter().flat_map(|p| p.ops.iter()) {
        let Op::Text(t) = op else { continue };
        let Some(key) = face_key(&t.font, t.bold) else { continue };
        let (data, index) = measure::face_data(&t.font, t.bold).unwrap();
        let k = *font_of.entry(key).or_insert_with(|| {
            fonts.push(FontUse { data, index, glyphs: BTreeMap::new() });
            fonts.len() - 1
        });
        let Ok(face) = ttf_parser::Face::parse(data, index) else { continue };
        for c in t.text.chars() {
            let g = face.glyph_index(c).map(|g| g.0).unwrap_or(0);
            fonts[k].glyphs.entry(g).or_insert(c);
        }
    }
    let mut pdf = Pdf::new();
    let mut next = 1;
    let mut alloc = || {
        let r = Ref::new(next);
        next += 1;
        r
    };
    let catalog_id = alloc();
    let pages_id = alloc();
    let info_id = alloc();
    // Fonts: subset, then the Type0 font, its CID font, descriptor, file and ToUnicode map.
    let mut font_refs = vec![];
    let mut remaps: Vec<subsetter::GlyphRemapper> = vec![];
    for (n, fu) in fonts.iter().enumerate() {
        let face = ttf_parser::Face::parse(fu.data, fu.index).expect("parsed before");
        let mut remap = subsetter::GlyphRemapper::new();
        for g in fu.glyphs.keys() {
            remap.remap(*g);
        }
        let (type0, cid, desc, file, cmap) = (alloc(), alloc(), alloc(), alloc(), alloc());
        font_refs.push(type0);
        let base = format!("{}+{}", tag(&fu.glyphs, n), ps_name(&face));
        let upem = face.units_per_em() as f32;
        let scale = 1000.0 / upem;
        let subset = subsetter::subset(fu.data, fu.index, &remap).unwrap_or_default();
        let compressed = deflate(&subset);
        pdf.stream(file, &compressed).filter(Filter::FlateDecode).pair(Name(b"Length1"), subset.len() as i32);
        pdf.type0_font(type0).base_font(Name(base.as_bytes())).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(cmap);
        let mut widths = vec![0.0f32; remap.num_gids() as usize];
        for old in remap.remapped_gids() {
            let new = remap.get(old).unwrap_or(0) as usize;
            if new < widths.len() {
                widths[new] = face.glyph_hor_advance(ttf_parser::GlyphId(old)).unwrap_or(0) as f32 * scale;
            }
        }
        let system = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
        let mut c = pdf.cid_font(cid);
        c.subtype(CidFontType::Type2).base_font(Name(base.as_bytes())).system_info(system).font_descriptor(desc).default_width(0.0).cid_to_gid_map_predefined(Name(b"Identity"));
        c.widths().consecutive(0, widths);
        c.finish();
        let bb = face.global_bounding_box();
        let mut flags = FontFlags::SYMBOLIC;
        if face.is_monospaced() {
            flags |= FontFlags::FIXED_PITCH;
        }
        let cap = face.capital_height().unwrap_or(face.ascender()) as f32 * scale;
        pdf.font_descriptor(desc)
            .name(Name(base.as_bytes()))
            .flags(flags)
            .bbox(Rect::new(bb.x_min as f32 * scale, bb.y_min as f32 * scale, bb.x_max as f32 * scale, bb.y_max as f32 * scale))
            .italic_angle(0.0)
            .ascent(face.ascender() as f32 * scale)
            .descent(face.descender() as f32 * scale)
            .cap_height(cap)
            .stem_v(if face.is_bold() { 120.0 } else { 80.0 })
            .font_file2(file);
        let mut u = pdf_writer::types::UnicodeCmap::new(Name(b"Custom"), system);
        for (old, ch) in &fu.glyphs {
            if let Some(new) = remap.get(*old) {
                u.pair(new, *ch);
            }
        }
        let cm = u.finish();
        pdf.stream(cmap, cm.as_slice());
        remaps.push(remap);
    }
    // Pages.
    let mut page_ids = vec![];
    let mut images: Vec<(Ref, Option<Ref>)> = vec![];
    let mut page_contents = vec![];
    for page in &doc.pages {
        let (pid, cid) = (alloc(), alloc());
        page_ids.push(pid);
        let h = page.height;
        let mut c = Content::new();
        let mut page_images = vec![];
        for op in &page.ops {
            match op {
                Op::Text(t) => {
                    let Some(key) = face_key(&t.font, t.bold) else { continue };
                    let k = font_of[&key];
                    let fu = &fonts[k];
                    let Ok(face) = ttf_parser::Face::parse(fu.data, fu.index) else { continue };
                    let mut bytes = vec![];
                    for ch in t.text.chars() {
                        let g = face.glyph_index(ch).map(|g| g.0).unwrap_or(0);
                        let new = remaps[k].get(g).unwrap_or(0);
                        bytes.extend_from_slice(&new.to_be_bytes());
                    }
                    c.save_state();
                    if let Some([x, y, w, hh]) = t.clip {
                        c.rect(x, h - y - hh, w, hh).clip_nonzero().end_path();
                    }
                    let (r, g, b) = rgb(t.color);
                    c.set_fill_rgb(r, g, b);
                    let fname = format!("F{k}");
                    let simulated = measure::face_for(&t.font, t.bold).is_some_and(|x| x.2);
                    c.begin_text().set_font(Name(fname.as_bytes()), t.size).set_text_matrix([1.0, 0.0, 0.0, 1.0, t.x, h - t.y]);
                    if let Some(adv) = &t.advances {
                        // GDI+'s spacing: each glyph moved by the difference from the font's own advance.
                        let upem = face.units_per_em() as f32;
                        let mut pos = c.show_positioned();
                        let mut items = pos.items();
                        for ((ch, pair), a) in t.text.chars().zip(bytes.chunks(2)).zip(adv) {
                            items.show(Str(pair));
                            let own = face.glyph_index(ch).and_then(|g| face.glyph_hor_advance(g)).unwrap_or(0) as f32 * t.size / upem;
                            items.adjust(-(a - own) / t.size * 1000.0);
                        }
                        items.finish();
                        pos.finish();
                    } else if simulated {
                        // A bold the font has no face for: stroked as well as filled, each character but a space a
                        // fiftieth of an em further apart (as PdfSharp measures it).
                        c.set_stroke_rgb(r, g, b).set_line_width(t.size * 0.02).set_text_rendering_mode(pdf_writer::types::TextRenderingMode::FillStroke);
                        c.set_char_spacing(t.size * 0.02);
                        let mut pos = c.show_positioned();
                        let mut items = pos.items();
                        for (ch, pair) in t.text.chars().zip(bytes.chunks(2)) {
                            items.show(Str(pair));
                            if ch == ' ' {
                                items.adjust(20.0);
                            }
                        }
                        items.finish();
                        pos.finish();
                    } else {
                        c.show(Str(&bytes));
                    }
                    c.end_text();
                    c.restore_state();
                }
                Op::Line { x1, y1, x2, y2, width, color } => {
                    let (r, g, b) = rgb(*color);
                    c.set_stroke_rgb(r, g, b).set_line_width(*width).move_to(*x1, h - y1).line_to(*x2, h - y2).stroke();
                }
                Op::Rect { x, y, w, h: rh, width, color } => {
                    let (r, g, b) = rgb(*color);
                    c.set_stroke_rgb(r, g, b).set_line_width(*width).rect(*x, h - y - rh, *w, *rh).stroke();
                }
                Op::Fill { x, y, w, h: rh, color, outline } => {
                    let (r, g, b) = rgb(*color);
                    c.set_fill_rgb(r, g, b).rect(*x, h - y - rh, *w, *rh);
                    match outline {
                        Some(lw) => {
                            c.set_stroke_rgb(r, g, b).set_line_width(*lw).fill_nonzero_and_stroke();
                        }
                        None => {
                            c.fill_nonzero();
                        }
                    }
                }
                Op::Image { x, y, w, h: ih, image } => {
                    let n = images.len() + page_images.len();
                    page_images.push((n, image.clone()));
                    let name = format!("Im{n}");
                    c.save_state().transform([*w, 0.0, 0.0, *ih, *x, h - y - ih]).x_object(Name(name.as_bytes())).restore_state();
                }
                Op::Strokes { strokes, width, color, clip } => {
                    let (r, g, b) = rgb(*color);
                    c.save_state();
                    c.rect(clip[0], h - clip[1] - clip[3], clip[2], clip[3]).clip_nonzero().end_path();
                    c.set_stroke_rgb(r, g, b).set_line_width(*width);
                    for s in strokes {
                        if s.len() < 2 {
                            continue;
                        }
                        c.move_to(s[0].0, h - s[0].1);
                        for pt in &s[1..] {
                            c.line_to(pt.0, h - pt.1);
                        }
                        c.stroke();
                    }
                    c.restore_state();
                }
            }
        }
        // The page's images as XObjects (RGB, with a soft mask where they're not opaque).
        let mut refs = vec![];
        for (n, img) in &page_images {
            let id = alloc();
            let (w, hh) = (img.width() as i32, img.height() as i32);
            let rgb: Vec<u8> = img.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
            let opaque = img.pixels().all(|p| p[3] == 255);
            let mask = if opaque { None } else { Some(alloc()) };
            let data = deflate(&rgb);
            let mut x = pdf.image_xobject(id, &data);
            x.filter(Filter::FlateDecode);
            x.width(w).height(hh).color_space().device_rgb();
            x.bits_per_component(8);
            if let Some(m) = mask {
                x.s_mask(m);
            }
            x.finish();
            if let Some(m) = mask {
                let alpha: Vec<u8> = img.pixels().map(|p| p[3]).collect();
                let ad = deflate(&alpha);
                let mut mx = pdf.image_xobject(m, &ad);
                mx.filter(Filter::FlateDecode);
                mx.width(w).height(hh).color_space().device_gray();
                mx.bits_per_component(8);
                mx.finish();
            }
            refs.push((*n, id));
            images.push((id, mask));
        }
        page_contents.push((pid, cid, c.finish(), refs, page.width, page.height));
    }
    for (pid, cid, content, refs, w, h) in page_contents {
        let data = deflate(content.as_slice());
        pdf.stream(cid, &data).filter(Filter::FlateDecode);
        let mut pg = pdf.page(pid);
        pg.parent(pages_id).media_box(Rect::new(0.0, 0.0, w, h)).contents(cid);
        let mut res = pg.resources();
        {
            let mut f = res.fonts();
            for (k, r) in font_refs.iter().enumerate() {
                f.pair(Name(format!("F{k}").as_bytes()), *r);
            }
        }
        {
            let mut x = res.x_objects();
            for (n, id) in &refs {
                x.pair(Name(format!("Im{n}").as_bytes()), *id);
            }
        }
        res.finish();
        pg.finish();
    }
    pdf.pages(pages_id).kids(page_ids.iter().copied()).count(page_ids.len() as i32);
    pdf.catalog(catalog_id).pages(pages_id);
    pdf.document_info(info_id).title(TextStr(title)).producer(TextStr("Community Dental"));
    pdf.finish()
}
