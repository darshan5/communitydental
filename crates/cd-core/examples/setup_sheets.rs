//! Setup > Sheets on cdtest, as the reference program SetupSheetsRef: `internal`, `bytype`, `list`, `dump <num>`,
//! `copy <i>`, `dup <num>`, `del <num>`, `export <num> <file>`, `import <file>`, `save <num> step...` (add|type|x|y|w|h|
//! name|value, del|i, move|i|x|y, size|i|w|h, set|i|field|value, prop|field|value, pageadd, pageremove), `defaults`,
//! `defsave|key=num,...` and `fonts name,size;...`.
use cd_core::setup_sheets::edit::{self, Editor};
use cd_core::setup_sheets::{self as sh, xml, Sheet};
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::{SheetDef, SheetFieldDef, SheetFieldType, SheetTypeEnum};

fn tf(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

fn e(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n").replace('|', "\\p")
}

fn def_line(d: &SheetDef) -> String {
    format!(
        "DEF {}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        d.sheet_def_num,
        e(&d.description),
        d.sheet_type.name(),
        xml::float_text(d.font_size),
        e(&d.font_name),
        d.width,
        d.height,
        tf(d.is_landscape),
        d.page_count,
        tf(d.is_multi_page),
        d.bypass_global_lock.name(),
        tf(d.has_mobile_layout),
        d.date_t_created.format("%Y-%m-%d %H:%M:%S"),
        d.rev_id,
        tf(d.auto_check_save_image),
        d.auto_check_save_image_doc_category
    )
}

fn fld(f: &SheetFieldDef) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        f.sheet_field_def_num,
        f.field_type.name(),
        e(&f.field_name),
        e(&f.field_value),
        xml::float_text(f.font_size),
        e(&f.font_name),
        tf(f.font_is_bold),
        f.x_pos,
        f.y_pos,
        f.width,
        f.height,
        f.growth_behavior.name(),
        e(&f.radio_button_value),
        e(&f.radio_button_group),
        tf(f.is_required),
        f.tab_order,
        e(&f.reportable_name),
        xml::ALIGN.get(f.text_align as usize).copied().unwrap_or("Left"),
        tf(f.is_payment_option),
        tf(f.is_locked),
        f.item_color,
        f.tab_order_mobile,
        e(&f.ui_label_mobile),
        e(&f.ui_label_mobile_radio_button),
        f.layout_mode.name(),
        e(&f.language),
        tf(f.can_electronically_sign),
        tf(f.is_sig_prov_restricted)
    )
}

fn dump(s: &Sheet) {
    println!("{}", def_line(&s.def));
    for f in &s.fields {
        println!("  {}", fld(f));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "internal" {
        for s in sh::internal_list(false) {
            dump(&s);
        }
        return;
    }
    if args[0] == "bytype" {
        for t in [SheetTypeEnum::Statement, SheetTypeEnum::Rx, SheetTypeEnum::ChartModule, SheetTypeEnum::TreatmentPlan] {
            println!("TYPE {}", t.name());
            dump(&sh::internal_for_type(t, false).unwrap());
        }
        return;
    }
    if args[0] == "fonts" {
        for p in args[1].split(';') {
            let (n, z) = p.split_once(',').unwrap();
            println!("{}|{}|{}", n, z, sh::fonts::height(n, z.parse().unwrap()));
        }
        println!("INSTALLED|{}", sh::fonts::installed().join("|"));
        return;
    }
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    match args[0].as_str() {
        "list" => {
            let w = s.sheets_window().unwrap();
            println!("INTERNAL");
            for x in &w.internal {
                println!("  {}|{}", x.def.description, x.def.sheet_type.name());
            }
            println!("CUSTOM");
            for d in &w.custom {
                println!("  {}|{}|{}|{}", d.sheet_def_num, d.description, d.sheet_type.name(), if d.has_mobile_layout { "X" } else { "" });
            }
        }
        "dump" => dump(&s.sheet_load(args[1].parse().unwrap()).unwrap().unwrap()),
        "copy" => {
            let w = s.sheets_window().unwrap();
            let a = s.sheets_copy_internal(&w, args[1].parse().unwrap()).unwrap();
            if let Some(m) = a.message {
                println!("MSG {m}");
            }
            println!("NEW {}", a.sheet_def_num);
        }
        "dup" => println!("NEW {}", s.sheets_duplicate(args[1].parse().unwrap()).unwrap()),
        "del" => {
            let d = s.sheet_load(args[1].parse().unwrap()).unwrap().unwrap().def;
            match s.sheet_delete(&d) {
                Ok(()) => println!("DELETED"),
                Err(x) => println!("MSG {}", e(&x.0)),
            }
        }
        "export" => {
            let (text, images) = s.sheet_export(args[1].parse().unwrap()).unwrap();
            for i in images {
                println!("IMAGE {}", i.rsplit(['\\', '/']).next().unwrap_or(""));
            }
            std::fs::write(&args[2], text).unwrap();
            println!("MSG Exported");
        }
        "import" => {
            let Ok(text) = std::fs::read_to_string(&args[1]) else {
                println!("MSG File not found");
                return;
            };
            match s.sheet_import(&text) {
                Ok(a) => {
                    println!("MSG {}", a.message.unwrap_or_default());
                    println!("NEW {}", a.sheet_def_num);
                }
                Err(x) => println!("MSG {}", x.0),
            }
        }
        "save" => {
            let sheet = s.sheet_load(args[1].parse().unwrap()).unwrap().unwrap();
            let mut ed = Editor::new(sheet, false, false);
            ed.eclipboard_uses = s.sheet_eclipboard_in_use(ed.sheet.def.sheet_def_num).unwrap();
            let mut eclip = "ok".to_string();
            for a in &args[2..] {
                let p: Vec<&str> = a.split('|').collect();
                let i = |k: usize| p[k].parse::<i32>().unwrap();
                match p[0] {
                    "add" => {
                        let t = (0..17).map(SheetFieldType).find(|t| t.name() == p[1]).unwrap();
                        let d = ed.sheet.def.clone();
                        let mut f = edit::new_for_button(&d, t);
                        f.x_pos = i(2);
                        f.y_pos = i(3);
                        f.width = i(4);
                        f.height = i(5);
                        f.field_name = p.get(6).unwrap_or(&"").to_string();
                        if t == SheetFieldType::StaticText || t == SheetFieldType::ComboBox {
                            f.field_value = p.get(7).unwrap_or(&"").replace("\\n", "\r\n");
                        }
                        if t == SheetFieldType::StaticText || t == SheetFieldType::OutputText {
                            f.is_locked = true;
                        }
                        ed.add_field(f);
                    }
                    "del" => {
                        ed.sheet.fields.remove(i(1) as usize);
                    }
                    "move" => {
                        let f = &mut ed.sheet.fields[i(1) as usize];
                        f.x_pos = i(2);
                        f.y_pos = i(3);
                    }
                    "size" => {
                        let f = &mut ed.sheet.fields[i(1) as usize];
                        f.width = i(2);
                        f.height = i(3);
                    }
                    "set" => {
                        let f = &mut ed.sheet.fields[i(1) as usize];
                        let v = p[3];
                        match p[2] {
                            "FieldValue" => f.field_value = v.replace("\\n", "\r\n"),
                            "FieldName" => f.field_name = v.into(),
                            "FontSize" => f.font_size = v.parse().unwrap(),
                            "FontIsBold" => f.font_is_bold = v == "True" || v == "true",
                            "TabOrder" => f.tab_order = v.parse().unwrap(),
                            "IsRequired" => f.is_required = v == "True" || v == "true",
                            "RadioButtonValue" => f.radio_button_value = v.into(),
                            "RadioButtonGroup" => f.radio_button_group = v.into(),
                            "IsLocked" => f.is_locked = v == "True" || v == "true",
                            "TextAlign" => f.text_align = xml::ALIGN.iter().position(|a| *a == v).unwrap() as i32,
                            "TabOrderMobile" => f.tab_order_mobile = v.parse().unwrap(),
                            "UiLabelMobile" => f.ui_label_mobile = v.into(),
                            "UiLabelMobileRadioButton" => f.ui_label_mobile_radio_button = v.into(),
                            "Language" => f.language = v.into(),
                            "ReportableName" => f.reportable_name = v.into(),
                            "CanElectronicallySign" => f.can_electronically_sign = v == "True" || v == "true",
                            "IsSigProvRestricted" => f.is_sig_prov_restricted = v == "True" || v == "true",
                            x => panic!("set {x}"),
                        }
                    }
                    "prop" => {
                        let d = &mut ed.sheet.def;
                        let v = p[2];
                        match p[1] {
                            "Description" => d.description = v.into(),
                            "FontSize" => d.font_size = v.parse().unwrap(),
                            "Width" => d.width = v.parse().unwrap(),
                            "Height" => d.height = v.parse().unwrap(),
                            "IsLandscape" => d.is_landscape = v == "True" || v == "true",
                            "HasMobileLayout" => d.has_mobile_layout = v == "True" || v == "true",
                            x => panic!("prop {x}"),
                        }
                    }
                    "fill" => ed.fill(),
                    "show" => {
                        for (k, f) in ed.sheet.fields.iter().enumerate() {
                            println!(
                                "F {k}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                                f.field_type.name(),
                                e(&f.field_name),
                                e(&f.radio_button_value),
                                e(&f.radio_button_group),
                                f.tab_order,
                                f.tab_order_mobile,
                                e(&f.ui_label_mobile),
                                e(&f.ui_label_mobile_radio_button),
                                f.x_pos,
                                f.y_pos
                            );
                        }
                    }
                    "eclip" => eclip = p[1].to_string(),
                    "tabon" => ed.toggle_tab_mode(),
                    "tabclick" => ed.tab_click(i(1) as usize),
                    "mhead" => {
                        ed.add_field(edit::new_mobile_header(p[1]));
                    }
                    "pageadd" => ed.sheet.def.page_count += 1,
                    "pageremove" => ed.sheet.def.page_count -= 1,
                    x => panic!("step {x}"),
                }
                ed.sort();
            }
            match s.sheet_editor_save(&mut ed) {
                Ok(edit::SaveOutcome::AskEClipboard(_)) => {
                    println!("ECLIPBOARD prompt");
                    if eclip == "cancel" {
                        println!("CANCELLED rev={}", ed.sheet.def.rev_id);
                    } else {
                        s.sheet_editor_save_eclipboard(&mut ed, eclip == "force").unwrap();
                        println!("SAVED rev={}", ed.sheet.def.rev_id);
                    }
                }
                Ok(_) => println!("SAVED rev={}", ed.sheet.def.rev_id),
                Err(x) => println!("MSG {}", e(&x.0)),
            }
        }
        "defaults" | "defsave" => {
            let mut w = s.sheet_defaults().unwrap();
            if args[0] == "defsave" {
                let names = ["comboInvoice", "comboReceipt", "comboLimited", "comboStatements", "comboRx", "comboBoxChartLayout", "comboTreatmentPlan", "comboLabel"];
                for kv in args[1].split(',') {
                    let (k, v) = kv.split_once('=').unwrap();
                    let ix = names.iter().position(|n| *n == k).unwrap();
                    let num: i64 = v.parse().unwrap();
                    let c = if ix == 7 { &mut w.label } else { &mut w.combos[ix] };
                    if let Some(p) = c.items.iter().position(|x| x.0 == num) {
                        c.sel = Some(p);
                    }
                }
                s.sheet_defaults_save(&w).unwrap();
                println!("SAVED");
                w = s.sheet_defaults().unwrap();
            }
            let names = ["comboInvoice", "comboReceipt", "comboLimited", "comboStatements", "comboRx", "comboBoxChartLayout", "comboTreatmentPlan", "comboLabel"];
            for (k, c) in w.combos.iter().chain(std::iter::once(&w.label)).enumerate() {
                let items: Vec<String> = c.items.iter().map(|(n, t)| format!("{t}={n}")).collect();
                println!("{} sel={}|{}", names[k], c.sel.map_or(-1, |x| x as i64), items.join("|"));
            }
        }
        x => panic!("mode {x}"),
    }
}
