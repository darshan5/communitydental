//! Sheet definitions as XML, read and written the way 24.3's XmlSerializer reads and writes SheetDef: the internal
//! sheets, Import and Export.
use super::Sheet;
use cd_model::table::MIN_DATETIME;
use cd_model::{BypassLockStatus, GrowthBehaviorEnum, SheetDef, SheetFieldDef, SheetFieldLayoutMode, SheetFieldType, SheetTypeEnum};
use chrono::NaiveDateTime;

/// HorizontalAlignment names, by value.
pub const ALIGN: [&str; 3] = ["Left", "Right", "Center"];

fn enum_value(name: &str, count: i64, f: impl Fn(i64) -> &'static str) -> Option<i64> {
    let name = name.trim();
    (0..count).find(|v| f(*v) == name)
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

fn parse_date(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    let head = s.get(..19).unwrap_or(s);
    NaiveDateTime::parse_from_str(head, "%Y-%m-%dT%H:%M:%S").ok()
}

fn bad<T>() -> Result<T, ()> {
    Err(())
}

/// XmlSerializer.Deserialize of a SheetDef. Elements the class doesn't have are skipped; one it has but can't read
/// fails the whole file. `item_color_seen` tells, per field, whether ItemColor was in the file (24.3's Import turns an
/// explicit 0 into black but leaves a missing one empty).
pub fn parse(text: &str) -> Result<(Sheet, Vec<bool>), ()> {
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text, opts).map_err(|_| ())?;
    let root = doc.root_element();
    if root.tag_name().name() != "SheetDef" {
        return bad();
    }
    let mut d = SheetDef { page_count: 1, date_t_created: MIN_DATETIME, ..Default::default() };
    let mut fields = vec![];
    let mut seen = vec![];
    let mut done: Vec<&str> = vec![];
    for e in root.children().filter(|n| n.is_element()) {
        let name = e.tag_name().name();
        if done.contains(&name) {
            continue;
        }
        done.push(name);
        let t = text_of(&e);
        match name {
            "SheetDefNum" => d.sheet_def_num = t.trim().parse().map_err(|_| ())?,
            "Description" => d.description = t,
            "SheetType" => d.sheet_type = SheetTypeEnum(enum_value(&t, 28, |v| SheetTypeEnum(v).name()).ok_or(())?),
            "FontSize" => d.font_size = t.trim().parse().map_err(|_| ())?,
            "FontName" => d.font_name = t,
            "Width" => d.width = t.trim().parse().map_err(|_| ())?,
            "Height" => d.height = t.trim().parse().map_err(|_| ())?,
            "IsLandscape" => d.is_landscape = parse_bool(&t).ok_or(())?,
            "PageCount" => d.page_count = t.trim().parse().map_err(|_| ())?,
            "IsMultiPage" => d.is_multi_page = parse_bool(&t).ok_or(())?,
            "BypassGlobalLock" => d.bypass_global_lock = BypassLockStatus(enum_value(&t, 3, |v| BypassLockStatus(v).name()).ok_or(())?),
            "HasMobileLayout" => d.has_mobile_layout = parse_bool(&t).ok_or(())?,
            "DateTCreated" => d.date_t_created = parse_date(&t).ok_or(())?,
            "RevID" => d.rev_id = t.trim().parse().map_err(|_| ())?,
            "AutoCheckSaveImage" => d.auto_check_save_image = parse_bool(&t).ok_or(())?,
            "AutoCheckSaveImageDocCategory" => d.auto_check_save_image_doc_category = t.trim().parse().map_err(|_| ())?,
            "IsNew" => {
                parse_bool(&t).ok_or(())?;
            }
            "SheetFieldDefs" => {
                for fe in e.children().filter(|n| n.is_element() && n.tag_name().name() == "SheetFieldDef") {
                    let (f, color) = parse_field(&fe)?;
                    fields.push(f);
                    seen.push(color);
                }
            }
            _ => {}
        }
    }
    Ok((Sheet { def: d, fields }, seen))
}

fn text_of(e: &roxmltree::Node) -> String {
    let mut s = String::new();
    for c in e.children() {
        if let Some(t) = c.text() {
            if c.is_text() {
                s.push_str(t);
            }
        }
    }
    s
}

fn parse_field(e: &roxmltree::Node) -> Result<(SheetFieldDef, bool), ()> {
    let mut f = SheetFieldDef::default();
    let mut color = false;
    let mut done: Vec<&str> = vec![];
    for c in e.children().filter(|n| n.is_element()) {
        let name = c.tag_name().name();
        if done.contains(&name) {
            continue;
        }
        done.push(name);
        let t = text_of(&c);
        let int = |t: &str| t.trim().parse::<i32>().map_err(|_| ());
        match name {
            "SheetFieldDefNum" => f.sheet_field_def_num = t.trim().parse().map_err(|_| ())?,
            "SheetDefNum" => f.sheet_def_num = t.trim().parse().map_err(|_| ())?,
            "FieldType" => f.field_type = SheetFieldType(enum_value(&t, 17, |v| SheetFieldType(v).name()).ok_or(())?),
            "FieldName" => f.field_name = t,
            "FieldValue" => f.field_value = t,
            "FontSize" => f.font_size = t.trim().parse().map_err(|_| ())?,
            "FontName" => f.font_name = t,
            "FontIsBold" => f.font_is_bold = parse_bool(&t).ok_or(())?,
            "XPos" => f.x_pos = int(&t)?,
            "YPos" => f.y_pos = int(&t)?,
            "Width" => f.width = int(&t)?,
            "Height" => f.height = int(&t)?,
            "GrowthBehavior" => f.growth_behavior = GrowthBehaviorEnum(enum_value(&t, 7, |v| GrowthBehaviorEnum(v).name()).ok_or(())?),
            "RadioButtonValue" => f.radio_button_value = t,
            "RadioButtonGroup" => f.radio_button_group = t,
            "IsRequired" => f.is_required = parse_bool(&t).ok_or(())?,
            "TabOrder" => f.tab_order = int(&t)?,
            "ReportableName" => f.reportable_name = t,
            "TextAlign" => f.text_align = ALIGN.iter().position(|a| *a == t.trim()).ok_or(())? as i32,
            "IsPaymentOption" => f.is_payment_option = parse_bool(&t).ok_or(())?,
            "IsLocked" => f.is_locked = parse_bool(&t).ok_or(())?,
            "TabOrderMobile" => f.tab_order_mobile = int(&t)?,
            "UiLabelMobile" => f.ui_label_mobile = t,
            "UiLabelMobileRadioButton" => f.ui_label_mobile_radio_button = t,
            "LayoutMode" => f.layout_mode = SheetFieldLayoutMode(enum_value(&t, 9, |v| SheetFieldLayoutMode(v).name()).ok_or(())?),
            "Language" => f.language = t,
            "CanElectronicallySign" => f.can_electronically_sign = parse_bool(&t).ok_or(())?,
            "IsSigProvRestricted" => f.is_sig_prov_restricted = parse_bool(&t).ok_or(())?,
            "ItemColor" => {
                f.item_color = int(&t)?;
                color = true;
            }
            "IsNew" => {
                parse_bool(&t).ok_or(())?;
            }
            _ => {}
        }
    }
    Ok((f, color))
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
pub fn float_text(f: f32) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "INF".into() } else { "-INF".into() };
    }
    format!("{f}")
}

/// XmlSerializer.Serialize(TextWriter, sheetDef): an XML declaration, two-space indents, CRLF line ends, no line end
/// after the root element; empty strings as self-closing elements; ImageData always empty.
pub fn write(s: &Sheet) -> String {
    let d = &s.def;
    let mut o = String::new();
    let nl = "\r\n";
    o.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n");
    o.push_str("<SheetDef xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">");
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
    el(&mut o, i1, "SheetDefNum", &d.sheet_def_num.to_string());
    el(&mut o, i1, "Description", &d.description);
    el(&mut o, i1, "SheetType", &enum_text(d.sheet_type.name(), d.sheet_type.0));
    el(&mut o, i1, "FontSize", &float_text(d.font_size));
    el(&mut o, i1, "FontName", &d.font_name);
    el(&mut o, i1, "Width", &d.width.to_string());
    el(&mut o, i1, "Height", &d.height.to_string());
    el(&mut o, i1, "IsLandscape", b(d.is_landscape));
    el(&mut o, i1, "PageCount", &d.page_count.to_string());
    el(&mut o, i1, "IsMultiPage", b(d.is_multi_page));
    el(&mut o, i1, "BypassGlobalLock", &enum_text(d.bypass_global_lock.name(), d.bypass_global_lock.0));
    el(&mut o, i1, "HasMobileLayout", b(d.has_mobile_layout));
    el(&mut o, i1, "DateTCreated", &d.date_t_created.format("%Y-%m-%dT%H:%M:%S").to_string());
    el(&mut o, i1, "RevID", &d.rev_id.to_string());
    el(&mut o, i1, "AutoCheckSaveImage", b(d.auto_check_save_image));
    el(&mut o, i1, "AutoCheckSaveImageDocCategory", &d.auto_check_save_image_doc_category.to_string());
    o.push_str(nl);
    if s.fields.is_empty() {
        o.push_str("  <SheetFieldDefs />");
    } else {
        o.push_str("  <SheetFieldDefs>");
        let i3 = "      ";
        for f in &s.fields {
            o.push_str(nl);
            o.push_str("    <SheetFieldDef>");
            el(&mut o, i3, "IsNew", "false");
            el(&mut o, i3, "SheetFieldDefNum", &f.sheet_field_def_num.to_string());
            el(&mut o, i3, "SheetDefNum", &f.sheet_def_num.to_string());
            el(&mut o, i3, "FieldType", &enum_text(f.field_type.name(), f.field_type.0));
            el(&mut o, i3, "FieldName", &f.field_name);
            el(&mut o, i3, "FieldValue", &f.field_value);
            el(&mut o, i3, "FontSize", &float_text(f.font_size));
            el(&mut o, i3, "FontName", &f.font_name);
            el(&mut o, i3, "FontIsBold", b(f.font_is_bold));
            el(&mut o, i3, "XPos", &f.x_pos.to_string());
            el(&mut o, i3, "YPos", &f.y_pos.to_string());
            el(&mut o, i3, "Width", &f.width.to_string());
            el(&mut o, i3, "Height", &f.height.to_string());
            el(&mut o, i3, "GrowthBehavior", &enum_text(f.growth_behavior.name(), f.growth_behavior.0));
            el(&mut o, i3, "RadioButtonValue", &f.radio_button_value);
            el(&mut o, i3, "RadioButtonGroup", &f.radio_button_group);
            el(&mut o, i3, "IsRequired", b(f.is_required));
            el(&mut o, i3, "ImageData", "");
            el(&mut o, i3, "TabOrder", &f.tab_order.to_string());
            el(&mut o, i3, "ReportableName", &f.reportable_name);
            el(&mut o, i3, "TextAlign", ALIGN.get(f.text_align as usize).copied().unwrap_or("Left"));
            el(&mut o, i3, "IsPaymentOption", b(f.is_payment_option));
            el(&mut o, i3, "IsLocked", b(f.is_locked));
            el(&mut o, i3, "TabOrderMobile", &f.tab_order_mobile.to_string());
            el(&mut o, i3, "UiLabelMobile", &f.ui_label_mobile);
            el(&mut o, i3, "UiLabelMobileRadioButton", &f.ui_label_mobile_radio_button);
            el(&mut o, i3, "LayoutMode", &enum_text(f.layout_mode.name(), f.layout_mode.0));
            el(&mut o, i3, "Language", &f.language);
            el(&mut o, i3, "CanElectronicallySign", b(f.can_electronically_sign));
            el(&mut o, i3, "IsSigProvRestricted", b(f.is_sig_prov_restricted));
            el(&mut o, i3, "ItemColor", &f.item_color.to_string());
            o.push_str(nl);
            o.push_str("    </SheetFieldDef>");
        }
        o.push_str(nl);
        o.push_str("  </SheetFieldDefs>");
    }
    o.push_str(nl);
    o.push_str("</SheetDef>");
    o
}

fn enum_text(name: &str, value: i64) -> String {
    if name.is_empty() {
        value.to_string()
    } else {
        name.to_string()
    }
}
