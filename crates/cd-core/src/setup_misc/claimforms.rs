//! Claim forms in Setup (24.3's FormClaimForms, FormClaimFormEdit and FormClaimFormItemEdit): the internal forms,
//! Copy, Add, Import and Export as XML (XmlSerializer's format), and the claim form editor.
use super::claimform_fields::FIELD_NAMES;
use super::ClaimFormsWindow;
use crate::setup_prefs::imaging_manage::g7;
use crate::setup_prefs::{parse_double, valid_num};
use crate::{fail, Result, Session};
use cd_model::{ClaimForm, ClaimFormItem};

/// A claim form with its items (ClaimForm.Items), and whether it is one of 24.3's internal forms.
#[derive(Clone, Debug, Default)]
pub struct FormDef {
    pub form: ClaimForm,
    pub items: Vec<ClaimFormItem>,
    pub is_internal: bool,
}

/// 24.3's internal claim forms (its embedded resources), in the order its resource set lists them.
const INTERNAL: [&str; 14] = [
    include_str!("../../assets/claimforms/ClaimFormHCFA-1500.xml"),
    include_str!("../../assets/claimforms/ClaimForm1500_02_12.xml"),
    include_str!("../../assets/claimforms/ClaimForm1500.xml"),
    include_str!("../../assets/claimforms/ClaimFormUB04.xml"),
    include_str!("../../assets/claimforms/ClaimFormADA 2012.xml"),
    include_str!("../../assets/claimforms/ClaimFormADA 2019.xml"),
    include_str!("../../assets/claimforms/ClaimFormADA 2018.xml"),
    include_str!("../../assets/claimforms/ClaimFormADA 2000.xml"),
    include_str!("../../assets/claimforms/ClaimFormADA 2002.xml"),
    include_str!("../../assets/claimforms/ClaimFormADA 2006.xml"),
    include_str!("../../assets/claimforms/ClaimFormADA 2024.xml"),
    include_str!("../../assets/claimforms/ClaimFormHCFA-1500 preprinted.xml"),
    include_str!("../../assets/claimforms/ClaimFormADA 2012_J430D.xml"),
    include_str!("../../assets/claimforms/ClaimFormDenti-Cal.xml"),
];

/// ClaimForms.GetInternalClaims.
pub fn internal_claim_forms() -> Vec<FormDef> {
    INTERNAL
        .iter()
        .filter_map(|x| deserialize(x).ok())
        .map(|mut d| {
            d.is_internal = true;
            d
        })
        .collect()
}

// ---------- XML (XmlSerializer of ClaimForm) ----------

const WS: &[char] = &[' ', '\t', '\r', '\n'];

fn text_of(e: &roxmltree::Node) -> String {
    e.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect()
}

/// XmlConvert.ToBoolean.
fn xml_bool(s: &str) -> std::result::Result<bool, ()> {
    match s.trim_matches(WS) {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(()),
    }
}

fn xml_int<T: std::str::FromStr>(s: &str) -> std::result::Result<T, ()> {
    let t = s.trim_matches(WS);
    if t.is_empty() || !t.chars().enumerate().all(|(i, c)| c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+'))) {
        return Err(());
    }
    t.parse().map_err(|_| ())
}

/// XmlConvert.ToSingle: INF, -INF and the invariant culture's float text.
fn xml_float(s: &str) -> std::result::Result<f32, ()> {
    let t = s.trim_matches(WS);
    match t {
        "INF" | "Infinity" => return Ok(f32::INFINITY),
        "-INF" | "-Infinity" => return Ok(f32::NEG_INFINITY),
        "NaN" => return Ok(f32::NAN),
        _ => {}
    }
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E')) {
        return Err(());
    }
    t.parse::<f32>().map_err(|_| ())
}

fn parse_item(e: &roxmltree::Node) -> std::result::Result<ClaimFormItem, ()> {
    let mut it = ClaimFormItem::default();
    let mut done: Vec<&str> = vec![];
    for c in e.children().filter(|n| n.is_element()) {
        let name = c.tag_name().name();
        if c.tag_name().namespace().is_some() || done.contains(&name) {
            continue;
        }
        done.push(name);
        let t = text_of(&c);
        match name {
            "IsNew" => {
                xml_bool(&t)?;
            }
            "ClaimFormItemNum" => it.claim_form_item_num = xml_int(&t)?,
            "ClaimFormNum" => it.claim_form_num = xml_int(&t)?,
            "ImageFileName" => it.image_file_name = t,
            "FieldName" => it.field_name = t,
            "FormatString" => it.format_string = t,
            "XPos" => it.x_pos = xml_float(&t)?,
            "YPos" => it.y_pos = xml_float(&t)?,
            "Width" => it.width = xml_float(&t)?,
            "Height" => it.height = xml_float(&t)?,
            _ => {}
        }
    }
    Ok(it)
}

/// XmlSerializer.Deserialize of a ClaimForm. Elements the class doesn't have are skipped (and a repeated one after
/// the first); one it has but can't read fails the whole file.
pub fn deserialize(text: &str) -> std::result::Result<FormDef, ()> {
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text, opts).map_err(|_| ())?;
    let root = doc.root_element();
    if root.tag_name().name() != "ClaimForm" || root.tag_name().namespace().is_some() {
        return Err(());
    }
    // new ClaimForm(): 850 by 1100, empty font name and unique ID.
    let mut d = FormDef { form: ClaimForm { width: 850, height: 1100, ..Default::default() }, ..Default::default() };
    let mut done: Vec<&str> = vec![];
    for e in root.children().filter(|n| n.is_element()) {
        let name = e.tag_name().name();
        if e.tag_name().namespace().is_some() || done.contains(&name) {
            continue;
        }
        done.push(name);
        let t = text_of(&e);
        let f = &mut d.form;
        match name {
            "IsNew" => {
                xml_bool(&t)?;
            }
            "ClaimFormNum" => f.claim_form_num = xml_int(&t)?,
            "Description" => f.description = t,
            "IsHidden" => f.is_hidden = xml_bool(&t)?,
            "FontName" => f.font_name = t,
            "FontSize" => f.font_size = xml_float(&t)?,
            "UniqueID" => f.unique_id = t,
            "PrintImages" => f.print_images = xml_bool(&t)?,
            "OffsetX" => f.offset_x = xml_int(&t)?,
            "OffsetY" => f.offset_y = xml_int(&t)?,
            "Width" => f.width = xml_int(&t)?,
            "Height" => f.height = xml_int(&t)?,
            "IsInternal" => d.is_internal = xml_bool(&t)?,
            "Items" => {
                for c in e.children().filter(|n| n.is_element() && n.tag_name().name() == "ClaimFormItem" && n.tag_name().namespace().is_none()) {
                    d.items.push(parse_item(&c)?);
                }
            }
            _ => {}
        }
    }
    Ok(d)
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '\t' | '\r' | '\n' => o.push(ch),
            c if (c as u32) < 0x20 => o.push_str(&format!("&#x{:X};", c as u32)),
            c => o.push(c),
        }
    }
    o
}

/// XmlConvert.ToString(float): the shortest text that reads back as the same float.
fn float_text(f: f32) -> String {
    if f.is_nan() {
        "NaN".into()
    } else if f.is_infinite() {
        if f > 0.0 { "INF".into() } else { "-INF".into() }
    } else {
        format!("{f}")
    }
}

/// XmlSerializer.Serialize(TextWriter, claimForm), as Export writes it: an XML declaration, two-space indents, CRLF
/// line ends and none after the root; empty strings as self-closing elements.
pub fn serialize(d: &FormDef) -> String {
    let f = &d.form;
    let nl = "\r\n";
    let mut o = String::new();
    o.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n");
    o.push_str("<ClaimForm xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">");
    let el = |o: &mut String, ind: &str, name: &str, v: &str| {
        o.push_str(nl);
        o.push_str(ind);
        if v.is_empty() {
            o.push_str(&format!("<{name} />"));
        } else {
            o.push_str(&format!("<{name}>{}</{name}>", esc(v)));
        }
    };
    let b = |x: bool| if x { "true" } else { "false" };
    let i1 = "  ";
    el(&mut o, i1, "IsNew", "false");
    el(&mut o, i1, "ClaimFormNum", &f.claim_form_num.to_string());
    el(&mut o, i1, "Description", &f.description);
    el(&mut o, i1, "IsHidden", b(f.is_hidden));
    el(&mut o, i1, "FontName", &f.font_name);
    el(&mut o, i1, "FontSize", &float_text(f.font_size));
    el(&mut o, i1, "UniqueID", &f.unique_id);
    el(&mut o, i1, "PrintImages", b(f.print_images));
    el(&mut o, i1, "OffsetX", &f.offset_x.to_string());
    el(&mut o, i1, "OffsetY", &f.offset_y.to_string());
    el(&mut o, i1, "Width", &f.width.to_string());
    el(&mut o, i1, "Height", &f.height.to_string());
    el(&mut o, i1, "IsInternal", b(d.is_internal));
    if d.items.is_empty() {
        o.push_str(nl);
        o.push_str("  <Items />");
    } else {
        o.push_str(nl);
        o.push_str("  <Items>");
        let i3 = "      ";
        for it in &d.items {
            o.push_str(nl);
            o.push_str("    <ClaimFormItem>");
            el(&mut o, i3, "IsNew", "false");
            el(&mut o, i3, "ClaimFormItemNum", &it.claim_form_item_num.to_string());
            el(&mut o, i3, "ClaimFormNum", &it.claim_form_num.to_string());
            el(&mut o, i3, "ImageFileName", &it.image_file_name);
            el(&mut o, i3, "FieldName", &it.field_name);
            el(&mut o, i3, "FormatString", &it.format_string);
            el(&mut o, i3, "XPos", &float_text(it.x_pos));
            el(&mut o, i3, "YPos", &float_text(it.y_pos));
            el(&mut o, i3, "Width", &float_text(it.width));
            el(&mut o, i3, "Height", &float_text(it.height));
            o.push_str(nl);
            o.push_str("    </ClaimFormItem>");
        }
        o.push_str(nl);
        o.push_str("  </Items>");
    }
    o.push_str(nl);
    o.push_str("</ClaimForm>");
    o
}

// ---------- The list window's internal grid, Copy, Add, Import and Export ----------

impl Session {
    /// The claim form items of one form, in the order 24.3's cache holds them (all items ORDER BY ImageFileName DESC,
    /// sent as plain text, then filtered).
    pub fn claim_form_items_cached(&mut self, claim_form_num: i64) -> Result<Vec<ClaimFormItem>> {
        let rows = self.db.rows_text(
            "SELECT ClaimFormItemNum,ClaimFormNum,ImageFileName,FieldName,FormatString,XPos,YPos,Width,Height FROM claimformitem ORDER BY ImageFileName DESC",
        )?;
        Ok(rows
            .iter()
            .filter(|r| r[1].as_i64() == claim_form_num)
            .map(|r| ClaimFormItem {
                claim_form_item_num: r[0].as_i64(),
                claim_form_num: r[1].as_i64(),
                image_file_name: r[2].as_str(),
                field_name: r[3].as_str(),
                format_string: r[4].as_str(),
                x_pos: r[5].as_f32(),
                y_pos: r[6].as_f32(),
                width: r[7].as_f32(),
                height: r[8].as_f32(),
            })
            .collect())
    }

    /// A custom form with its items, as the custom grid's row holds it.
    pub fn claim_form_def(&mut self, w: &ClaimFormsWindow, sel: usize) -> Result<Option<FormDef>> {
        let Some(f) = w.forms.get(sel).cloned() else { return Ok(None) };
        let items = self.claim_form_items_cached(f.claim_form_num)?;
        Ok(Some(FormDef { form: f, items, is_internal: false }))
    }

    /// ClaimForms.Insert(form, includeClaimFormItems: true): the form and, in order, its items under the new number.
    fn claim_form_insert(&mut self, d: &FormDef) -> Result<i64> {
        let mut f = d.form.clone();
        let num = self.db.insert(&mut f)?;
        for it in &d.items {
            let mut it = it.clone();
            it.claim_form_num = num;
            self.db.insert(&mut it)?;
        }
        Ok(num)
    }

    /// Copy: the selected internal form as a new custom form (24.3 doesn't mark the window changed for it).
    pub fn claim_forms_copy_internal(&mut self, w: &mut ClaimFormsWindow, internal: &[FormDef], sel: Option<usize>) -> Result<()> {
        let Some(d) = sel.and_then(|i| internal.get(i)) else {
            return fail("Please select an item from the internal grid to copy over to the custom grid.");
        };
        self.claim_form_insert(d)?;
        self.claim_forms_fill(w)
    }

    /// Add: a new blank form (850 by 1100) inserted at once, opened as new in the editor.
    pub fn claim_forms_add(&mut self) -> Result<ClaimFormEdit> {
        let mut f = ClaimForm { width: 850, height: 1100, ..Default::default() };
        self.db.insert(&mut f)?;
        Ok(ClaimFormEdit::open(&FormDef { form: f, items: vec![], is_internal: false }, true))
    }

    /// Import: a file read as XmlSerializer reads it, inserted with its items; gives "Imported".
    pub fn claim_forms_import(&mut self, w: &mut ClaimFormsWindow, path: &std::path::Path) -> Result<String> {
        if !path.exists() {
            return fail("File does not exist.");
        }
        let bytes = std::fs::read(path).map_err(|_| crate::Error("Invalid file format".into()))?;
        let text = decode(&bytes).ok_or_else(|| crate::Error("Invalid file format".into()))?;
        let d = deserialize(&text).map_err(|_| crate::Error("Invalid file format".into()))?;
        self.claim_form_insert(&d)?;
        w.changed = true;
        self.claim_forms_fill(w)?;
        Ok("Imported".into())
    }

    /// Export's selection check and the file name it offers: "ClaimForm" + description + ".xml" in the export folder.
    pub fn claim_forms_export_name(&mut self, w: &ClaimFormsWindow, sel: Option<usize>) -> Result<(String, String)> {
        let Some(f) = sel.and_then(|i| w.forms.get(i)) else { return fail("Please select a Custom Claim Form first.") };
        let folder = self.db.pref("ExportPath")?.unwrap_or_default();
        Ok((folder, format!("ClaimForm{}.xml", f.description)))
    }

    /// Export to the chosen file (UTF-8 without a byte order mark); gives "Exported".
    pub fn claim_forms_export(&mut self, w: &ClaimFormsWindow, sel: Option<usize>, path: &std::path::Path) -> Result<String> {
        let Some(d) = sel.map(|i| self.claim_form_def(w, i)).transpose()?.flatten() else {
            return fail("Please select a Custom Claim Form first.");
        };
        std::fs::write(path, serialize(&d)).map_err(|e| crate::Error(e.to_string()))?;
        Ok("Exported".into())
    }
}

/// StreamReader's reading: a byte order mark picks UTF-8 or UTF-16, else UTF-8.
fn decode(b: &[u8]) -> Option<String> {
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return Some(String::from_utf8_lossy(r).into_owned());
    }
    let utf16 = |r: &[u8], le: bool| {
        let u: Vec<u16> = r.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        String::from_utf16(&u).ok()
    };
    if let Some(r) = b.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(r, true);
    }
    if let Some(r) = b.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(r, false);
    }
    Some(String::from_utf8_lossy(b).into_owned())
}

// ---------- The editor (FormClaimFormEdit) ----------

/// Fields 24.3 draws right-aligned at their position: amounts ("1234.00") and the ICD indicator ("AB").
pub fn is_right_aligned(display: &str) -> bool {
    display == "1234.00" || display == "AB"
}

/// The editor: a working copy of the form and its items, the boxes, and the item list's selection.
#[derive(Clone, Debug, Default)]
pub struct ClaimFormEdit {
    pub def: FormDef,
    /// The form was added just now (Cancel deletes it).
    pub is_new: bool,
    pub description: String,
    pub is_hidden: bool,
    pub print_images: bool,
    pub offset_x: String,
    pub offset_y: String,
    pub form_width: String,
    pub form_height: String,
    /// The item list's selected rows, in list order.
    pub selected: Vec<usize>,
    pub x_text: String,
    pub y_text: String,
    pub w_text: String,
    pub h_text: String,
    /// The item positions when the mouse went down (for dragging).
    drag_from: Vec<(f32, f32)>,
}

impl ClaimFormEdit {
    /// FormClaimFormEdit_Load (a deep copy of the form); a form without a font gets Arial 8.
    pub fn open(d: &FormDef, is_new: bool) -> ClaimFormEdit {
        let mut def = d.clone();
        if def.form.font_name.is_empty() || def.form.font_size == 0.0 {
            def.form.font_name = "Arial".into();
            def.form.font_size = 8.0;
        }
        let f = &def.form;
        ClaimFormEdit {
            description: f.description.clone(),
            is_hidden: f.is_hidden,
            print_images: f.print_images,
            offset_x: f.offset_x.to_string(),
            offset_y: f.offset_y.to_string(),
            form_width: f.width.to_string(),
            form_height: f.height.to_string(),
            is_new,
            def,
            ..Default::default()
        }
    }

    pub fn is_internal(&self) -> bool {
        self.def.is_internal
    }

    /// FillListItems: each item's field name, or its picture's file name.
    pub fn list_texts(&self) -> Vec<String> {
        self.def.items.iter().map(|i| if i.image_file_name.is_empty() { i.field_name.clone() } else { i.image_file_name.clone() }).collect()
    }

    /// FillDisplayStrings: the sample text each field shows in the editor.
    pub fn display_strings(&self, today: chrono::NaiveDate) -> Vec<String> {
        self.def.items.iter().map(|i| display_string(i, today)).collect()
    }

    /// FillSelectedXYWH.
    pub fn fill_xywh(&mut self) {
        let it = &self.def.items;
        let sel: Vec<&ClaimFormItem> = self.selected.iter().filter_map(|i| it.get(*i)).collect();
        let pick = |f: fn(&ClaimFormItem) -> f32| -> String {
            match sel.first() {
                None => String::new(),
                Some(first) => {
                    if sel.windows(2).all(|w| f(w[0]) == f(w[1])) {
                        g7(f(first))
                    } else {
                        String::new()
                    }
                }
            }
        };
        self.x_text = pick(|i| i.x_pos);
        self.y_text = pick(|i| i.y_pos);
        self.w_text = pick(|i| i.width);
        self.h_text = pick(|i| i.height);
    }

    /// Picking rows in the item list (listItems_MouseUp).
    pub fn select(&mut self, rows: Vec<usize>) {
        let mut rows: Vec<usize> = rows.into_iter().filter(|i| *i < self.def.items.len()).collect();
        rows.sort();
        rows.dedup();
        self.selected = rows;
        self.fill_xywh();
    }

    /// textXPos_Validated and its three siblings: the typed value (0 if it doesn't read as a number) for every selected
    /// item; with several selected, a blank box is left alone. `which`: 0 X, 1 Y, 2 width, 3 height.
    pub fn set_box(&mut self, which: usize, text: &str) {
        if self.selected.is_empty() || (self.selected.len() > 1 && text.is_empty()) {
            return;
        }
        let v = parse_double(text).map(|v| v as f32).unwrap_or(0.0);
        for i in self.selected.clone() {
            let it = &mut self.def.items[i];
            match which {
                0 => it.x_pos = v,
                1 => it.y_pos = v,
                2 => it.width = v,
                _ => it.height = v,
            }
        }
        self.fill_xywh();
    }

    /// textFormWidth_Validated / textFormHeight_Validated: a valid size (100 to 4000) is taken at once.
    pub fn form_size_validated(&mut self) {
        if valid_num(&self.form_width, 100, 4000, true) {
            self.def.form.width = self.form_width.trim().parse().unwrap_or(self.def.form.width);
        }
        if valid_num(&self.form_height, 100, 4000, true) {
            self.def.form.height = self.form_height.trim().parse().unwrap_or(self.def.form.height);
        }
    }

    fn clamp(&mut self, i: usize) {
        let (w, h) = (self.def.form.width as f32, self.def.form.height as f32);
        let it = &mut self.def.items[i];
        it.x_pos = it.x_pos.max(0.0).min(w);
        it.y_pos = it.y_pos.max(0.0).min(h);
    }

    /// The arrow keys (FormClaimFormEdit_KeyDown): the selected items move 1 (10 with Shift), kept on the form.
    /// `dx`/`dy` are -1, 0 or 1.
    pub fn arrow(&mut self, dx: i32, dy: i32, shift: bool) {
        let step = if shift { 10.0 } else { 1.0 };
        for i in self.selected.clone() {
            let it = &mut self.def.items[i];
            it.x_pos += dx as f32 * step;
            it.y_pos += dy as f32 * step;
            self.clamp(i);
        }
        self.fill_xywh();
    }

    /// pictureBoxClaimForm_MouseDown at form position (x, y): the topmost item under the point is selected (toggled
    /// with Ctrl; a click on one of several selected items keeps them for dragging). `measure` gives a field's text size
    /// for items without a width or height.
    pub fn mouse_down(&mut self, x: f32, y: f32, ctrl: bool, today: chrono::NaiveDate, measure: &dyn Fn(&str) -> (f32, f32)) {
        let shown = self.display_strings(today);
        for i in (0..self.def.items.len()).rev() {
            let it = &self.def.items[i];
            let (mut w, mut h) = (it.width, it.height);
            if it.width == 0.0 || it.height == 0.0 {
                (w, h) = measure(&shown[i]);
            }
            if y < it.y_pos || y > it.y_pos + h {
                continue;
            }
            if is_right_aligned(&shown[i]) {
                if x > it.x_pos || x < it.x_pos - w {
                    continue;
                }
            } else if x < it.x_pos || x > it.x_pos + w {
                continue;
            }
            if ctrl {
                if let Some(p) = self.selected.iter().position(|s| *s == i) {
                    self.selected.remove(p);
                } else {
                    self.selected.push(i);
                    self.selected.sort();
                }
            } else if !(self.selected.len() > 1 && self.selected.contains(&i)) {
                self.selected = vec![i];
            }
            break;
        }
        self.fill_xywh();
        self.drag_from = self.selected.iter().map(|i| (self.def.items[*i].x_pos, self.def.items[*i].y_pos)).collect();
    }

    /// panelClaimForm_MouseMove with the button down: the selected items follow the mouse by (dx, dy) form units
    /// from where it went down, kept on the form.
    pub fn drag(&mut self, dx: f32, dy: f32) {
        if self.selected.is_empty() || self.drag_from.len() != self.selected.len() {
            return;
        }
        for (k, i) in self.selected.clone().into_iter().enumerate() {
            let (x0, y0) = self.drag_from[k];
            let it = &mut self.def.items[i];
            it.x_pos = x0 + dx;
            it.y_pos = y0 + dy;
            self.clamp(i);
        }
        self.fill_xywh();
    }

    /// ValidateFields: the offsets (-9999 to 255) and a description, then the boxes into the form.
    pub fn validate(&mut self) -> Result<()> {
        if !valid_num(&self.offset_x, -9999, 255, true) || !valid_num(&self.offset_y, -9999, 255, true) {
            return fail("Please fix data entry errors first.");
        }
        if self.description.is_empty() {
            return fail("You must enter a description first.");
        }
        let f = &mut self.def.form;
        f.description = self.description.clone();
        f.is_hidden = self.is_hidden;
        f.print_images = self.print_images;
        f.offset_x = crate::setup_prefs::conv_int(&self.offset_x).unwrap_or(0);
        f.offset_y = crate::setup_prefs::conv_int(&self.offset_y).unwrap_or(0);
        Ok(())
    }

    /// The font chosen in the font window (24.3 allows only the regular style).
    pub fn set_font(&mut self, name: &str, size: f32) {
        self.def.form.font_name = name.into();
        self.def.form.font_size = size;
    }
}

/// The item window (FormClaimFormItemEdit).
#[derive(Clone, Debug, Default)]
pub struct ItemEdit {
    pub item: ClaimFormItem,
    pub is_new: bool,
    /// The list row of the item being edited (None for a new one).
    pub row: Option<usize>,
    pub image_file_name: String,
    pub format_string: String,
    /// The picked field name's position in FIELD_NAMES.
    pub field: Option<usize>,
}

impl ItemEdit {
    fn new(item: ClaimFormItem, is_new: bool, row: Option<usize>) -> ItemEdit {
        ItemEdit {
            image_file_name: item.image_file_name.clone(),
            format_string: item.format_string.clone(),
            field: FIELD_NAMES.iter().position(|n| *n == item.field_name),
            item,
            is_new,
            row,
        }
    }
}

impl ClaimFormEdit {
    /// Add: a new item for this form at Y 540.
    pub fn item_add(&self) -> ItemEdit {
        ItemEdit::new(ClaimFormItem { claim_form_num: self.def.form.claim_form_num, y_pos: 540.0, ..Default::default() }, true, None)
    }

    /// Double-clicking the item list: the first selected item (internal forms don't open it).
    pub fn item_open(&self) -> Option<ItemEdit> {
        if self.is_internal() {
            return None;
        }
        let i = *self.selected.first()?;
        Some(ItemEdit::new(self.def.items[i].clone(), false, Some(i)))
    }
}

impl Session {
    /// The item window's Save (SaveAndClose), which writes the item at once (a new one inserted, an existing one
    /// updated), then the editor's work after OK.
    pub fn claim_form_item_save(&mut self, e: &mut ClaimFormEdit, ie: &ItemEdit) -> Result<()> {
        let mut it = ie.item.clone();
        it.image_file_name = ie.image_file_name.clone();
        it.format_string = ie.format_string.clone();
        it.field_name = ie.field.and_then(|i| FIELD_NAMES.get(i)).map(|s| s.to_string()).unwrap_or_default();
        if ie.is_new {
            self.db.insert(&mut it)?;
            e.def.items.push(it);
            e.selected = vec![e.def.items.len() - 1];
            e.fill_xywh();
            return Ok(());
        }
        let Some(row) = ie.row else { return Ok(()) };
        // The list's item, with what was moved in the editor since, is the one written.
        let mut cur = e.def.items[row].clone();
        cur.image_file_name = it.image_file_name;
        cur.format_string = it.format_string;
        cur.field_name = it.field_name;
        if let Some(old) = self.db.select_one::<ClaimFormItem>(cur.claim_form_item_num)? {
            let full = ClaimFormItem { claim_form_item_num: old.claim_form_item_num, ..cur.clone() };
            self.db.update(&full, &old)?;
        }
        e.def.items[row] = cur;
        item_closed(e, row);
        Ok(())
    }

    /// The item window's Delete: the item leaves the list (every item with its number); the table keeps it until Save.
    pub fn claim_form_item_delete(&mut self, e: &mut ClaimFormEdit, ie: &ItemEdit) {
        let Some(row) = ie.row else { return };
        let num = e.def.items[row].claim_form_item_num;
        e.def.items.retain(|x| x.claim_form_item_num != num);
        item_closed(e, row);
    }

    /// Save: the form's items replaced (all deleted, the list inserted in order) and the form updated.
    pub fn claim_form_edit_save(&mut self, e: &mut ClaimFormEdit) -> Result<()> {
        e.validate()?;
        let num = e.def.form.claim_form_num;
        self.db.execute("DELETE FROM claimformitem WHERE ClaimFormNum = ?", (num,))?;
        for it in e.def.items.iter_mut() {
            self.db.insert(it)?;
        }
        if let Some(old) = self.db.select_one::<ClaimForm>(num)? {
            self.db.update(&e.def.form, &old)?;
        }
        Ok(())
    }

    /// Closing without Save: a form added just now is deleted again (with its items), unless a plan uses it.
    pub fn claim_form_edit_cancel(&mut self, e: &ClaimFormEdit) -> Result<()> {
        if !e.is_new {
            return Ok(());
        }
        let num = e.def.form.claim_form_num;
        if !self.db.rows("SELECT PlanNum FROM insplan WHERE ClaimFormNum = ? LIMIT 1", (num,))?.is_empty() {
            return Ok(());
        }
        self.db.execute("DELETE FROM claimform WHERE ClaimFormNum = ?", (num,))?;
        self.db.execute("DELETE FROM claimformitem WHERE ClaimFormNum = ?", (num,))?;
        Ok(())
    }

    /// What the list window does after the editor closed with Save: marks the window changed and refills.
    pub fn claim_forms_edit_done(&mut self, w: &mut ClaimFormsWindow) -> Result<()> {
        w.changed = true;
        self.claim_forms_fill(w)
    }
}

/// After the item window: the list is refilled (clearing its selection) and the edited row selected again if the list
/// still has it.
fn item_closed(e: &mut ClaimFormEdit, row: usize) {
    e.selected = if e.def.items.len() > row { vec![row] } else { vec![] };
    e.fill_xywh();
}

/// One item's sample text (FillDisplayStrings).
pub fn display_string(i: &ClaimFormItem, today: chrono::NaiveDate) -> String {
    let n = i.field_name.as_str();
    let p = |suffix: &str| -> bool { n.strip_prefix('P').and_then(|r| r.strip_suffix(suffix)).and_then(|k| k.parse::<u32>().ok()).is_some_and(|k| (1..=15).contains(&k)) };
    let p10 = |suffix: &str| -> bool { n.strip_prefix('P').and_then(|r| r.strip_suffix(suffix)).and_then(|k| k.parse::<u32>().ok()).is_some_and(|k| (1..=10).contains(&k)) };
    let miss = n.strip_prefix("Miss").and_then(|k| k.parse::<u32>().ok()).is_some_and(|k| (1..=32).contains(&k) && n == format!("Miss{k}"));
    const X: &[&str] = &[
        "IsPreAuth", "IsStandardClaim", "IsMedicaidClaim", "IsGroupHealthPlan", "OtherInsExists", "OtherInsNotExists", "OtherInsExistsDent", "OtherInsExistsMed",
        "OtherInsSubscrIsMale", "OtherInsSubscrIsFemale", "OtherInsSubscrIsGenderUnknown", "OtherInsRelatIsSelf", "OtherInsRelatIsSpouse", "OtherInsRelatIsChild",
        "OtherInsRelatIsOther", "SubscrIsMale", "SubscrIsFemale", "SubscrIsGenderUnknown", "SubscrIsMarried", "SubscrIsSingle", "SubscrIsFTStudent", "SubscrIsPTStudent",
        "RelatIsSelf", "RelatIsSpouse", "RelatIsChild", "RelatIsOther", "IsFTStudent", "IsPTStudent", "IsStudent", "PatientIsMale", "PatientIsFemale",
        "PatientIsGenderUnknown", "PatientIsMarried", "PatientIsSingle", "PlaceIsOffice", "PlaceIsHospADA2002", "PlaceIsExtCareFacilityADA2002", "PlaceIsOtherADA2002",
        "PlaceIsInpatHosp", "PlaceIsOutpatHosp", "PlaceIsAdultLivCareFac", "PlaceIsSkilledNursFac", "PlaceIsPatientsHome", "PlaceIsOtherLocation", "IsRadiographsAttached",
        "RadiographsNotAttached", "IsEnclosuresAttached", "IsNotOrtho", "IsOrtho", "IsNotProsth", "IsInitialProsth", "IsNotReplacementProsth", "IsReplacementProsth",
        "IsOccupational", "IsNotOccupational", "IsAutoAccident", "IsNotAutoAccident", "IsOtherAccident", "IsNotOtherAccident", "IsNotAccident", "IsAccident",
        "BillingDentistNumIsSSN", "BillingDentistNumIsTIN", "AcceptAssignmentY", "AcceptAssignmentN", "IsOutsideLab", "IsNotOutsideLab",
    ];
    const DATES: &[&str] = &[
        "PatientDOB", "SubscrDOB", "OtherInsSubscrDOB", "PatientReleaseDate", "PatientAssignmentDate", "DateOrthoPlaced", "DatePriorProsthPlaced", "AccidentDate",
        "TreatingDentistSigDate", "DateIllnessInjuryPreg", "DateOther",
    ];
    const AMOUNTS: &[&str] = &[
        "MedInsAAmtDue", "MedInsBAmtDue", "MedInsCAmtDue", "MedInsAPriorPmt", "MedInsBPriorPmt", "MedInsCPriorPmt", "TotalFee", "MedValAmount39a", "MedValAmount39b",
        "MedValAmount39c", "MedValAmount39d", "MedValAmount40a", "MedValAmount40b", "MedValAmount40c", "MedValAmount40d", "MedValAmount41a", "MedValAmount41b",
        "MedValAmount41c", "MedValAmount41d", "OutsideLabFee",
    ];
    const CODE01: &[&str] = &[
        "MedPatientStatusCode", "MedConditionCode18", "MedConditionCode19", "MedConditionCode20", "MedConditionCode21", "MedConditionCode22", "MedConditionCode23",
        "MedConditionCode24", "MedConditionCode25", "MedConditionCode26", "MedConditionCode27", "MedConditionCode28",
    ];
    if X.contains(&n) || miss {
        return "X".into();
    }
    if p("IsEmergency") {
        return "Y".into();
    }
    if DATES.contains(&n) || p("Date") {
        return if i.format_string.is_empty() { String::new() } else { crate::claim_print::netfmt::date(today, &i.format_string) };
    }
    if AMOUNTS.contains(&n) || p("Fee") || p10("Lab") || p10("FeeMinusLab") {
        return "1234.00".into();
    }
    match n {
        "PriInsST" | "OtherInsST" => "ST".into(),
        "MedUniformBillType" => "831".into(),
        "MedAdmissionTypeCode" | "MedAdmissionSourceCode" => "1".into(),
        _ if CODE01.contains(&n) => "01".into(),
        "ICDindicatorAB" => "AB".into(),
        "Remarks" => "This is a test of the remarks section of the claim form.".into(),
        "FixedText" => i.format_string.clone(),
        "DateIllnessInjuryPregQualifier" | "DateOtherQualifier" => "000".into(),
        "CorrectionType" => "0".into(),
        _ => n.to_string(),
    }
}
