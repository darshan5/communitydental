//! The smaller Setup windows on cdtest, running the same fixed scenarios as the reference program SetupMiscRef:
//! `pf` (Patient Field Defs), `qd` (Questionnaire), `comp` (Computers, fixture ZZTESTPC), `cf` (Claim Forms) and
//! `ppt` (Pay Plan Templates), `ch` (Clearinghouses, fixture 9801), `let` (Letters) and `pl` (Program Links, fixture
//! 9801), and `cfx copy|import|edit <folder>` (claim forms: the internal grid, Copy, Import/Export, the editor). Prints
//! the grids along the way.
use cd_core::setup_misc::patfields::{type_description, DefEdit};
use cd_core::setup_misc::clearinghouses::{ChEdit, ClearinghousesWindow};
use cd_core::setup_misc::links::{LinkEdit, LinksWindow};
use cd_core::setup_misc::claimform_fields::FIELD_NAMES;
use cd_core::setup_misc::claimforms::{internal_claim_forms, ClaimFormEdit};
use cd_core::setup_misc::{template_rows, ClaimFormsWindow, TemplateEdit};
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::{DynamicPayPlanTPOptions, PatFieldType, PayPlanFrequency, QuestionType};

fn grid(label: &str, rows: Vec<Vec<String>>) {
    println!("[{label}]");
    for r in rows {
        println!("  {}", r.join("|"));
    }
}

fn defs_grid(s: &mut Session, w: &cd_core::setup_misc::patfields::DefsWindow, label: &str) {
    let _ = s;
    grid(label, w.defs.iter().map(|d| vec![d.field_name.clone(), type_description(d.field_type), if d.is_hidden { "X" } else { "" }.into()]).collect());
}

fn picks_grid(e: &DefEdit) {
    grid("picks", e.picks.iter().map(|p| vec![if p.is_hidden { "X" } else { "" }.into(), p.name.clone(), p.abbreviation.clone()]).collect());
}

fn pick_add(s: &mut Session, e: &mut DefEdit, name: &str, abbr: &str) {
    let mut p = s.pat_field_pick_open(e, None);
    p.name = name.into();
    p.abbreviation = abbr.into();
    s.pat_field_pick_save(&mut p).unwrap();
    s.pat_field_pick_done(e).unwrap();
}

fn pf(s: &mut Session) {
    let mut w = s.pat_field_defs_open().unwrap();
    defs_grid(s, &w, "start");
    let mut e = s.pat_field_def_add(&w).unwrap();
    e.name = "Zz Note".into();
    s.pat_field_def_save(&mut e).unwrap();
    s.pat_field_def_edit_done(&mut w, &e).unwrap();
    let mut e = s.pat_field_def_add(&w).unwrap();
    e.name = "Zz Color".into();
    e.field_type = PatFieldType::PickList;
    pick_add(s, &mut e, "Red", "R");
    pick_add(s, &mut e, "Blue", "B");
    pick_add(s, &mut e, "Green", "");
    picks_grid(&e);
    s.pat_field_def_save(&mut e).unwrap();
    s.pat_field_def_edit_done(&mut w, &e).unwrap();
    defs_grid(s, &w, "added");
    s.db.execute("INSERT INTO patfield (PatNum,FieldName,FieldValue) VALUES (21,'Zz Color','Blue')", ()).unwrap();
    let d = w.defs.iter().find(|d| d.field_name == "Zz Color").unwrap().clone();
    let mut e = s.pat_field_def_edit_open(d, false);
    let mut p = s.pat_field_pick_open(&e, Some(1));
    p.name = "Navy".into();
    p.abbreviation = "N".into();
    assert!(s.pat_field_pick_save(&mut p).unwrap());
    s.pat_field_pick_done(&mut e).unwrap();
    e.name = "Zz Colour".into();
    s.pat_field_def_save(&mut e).unwrap();
    s.pat_field_def_edit_done(&mut w, &e).unwrap();
    let d = w.defs.iter().find(|d| d.field_name == "Zz Colour").unwrap().clone();
    let mut e = s.pat_field_def_edit_open(d, false);
    s.pat_field_picks_move(&mut e, &[2], true).unwrap();
    picks_grid(&e);
    s.pat_field_picks_merge_check(&[0, 1]).unwrap();
    s.pat_field_picks_merge(&mut e, &[0, 1]).unwrap();
    picks_grid(&e);
    s.pat_field_def_save(&mut e).unwrap();
    s.pat_field_def_edit_done(&mut w, &e).unwrap();
    let last = w.defs.len() - 1;
    s.pat_field_defs_move(&mut w, Some(last), true).unwrap();
    defs_grid(s, &w, "moved");
    let d = w.defs.iter().find(|d| d.field_name == "Zz Note").unwrap().clone();
    let mut e = s.pat_field_def_edit_open(d, false);
    assert!(s.pat_field_def_delete_check(&e).unwrap());
    s.pat_field_def_delete(&mut e).unwrap();
    s.pat_field_def_edit_done(&mut w, &e).unwrap();
    defs_grid(s, &w, "deleted");
    w.display_renamed = true;
    s.pat_field_defs_close(&mut w).unwrap();
}

fn qd(s: &mut Session) {
    let mut list = s.question_defs_open().unwrap();
    let show = |l: &[cd_model::QuestionDef], label: &str| grid(label, l.iter().map(|q| vec![q.quest_type.name().into(), q.description.clone()]).collect());
    for (t, text) in [(1, "Zz Do you smoke?"), (0, "Zz List your medications"), (1, "Zz Any allergies?")] {
        let mut e = s.question_def_edit(&list, None);
        e.quest_type = QuestionType(t);
        e.text = text.into();
        s.question_def_save(&mut e).unwrap();
        list = s.question_defs().unwrap();
    }
    show(&list, "added");
    let mut e = s.question_def_edit(&list, Some(1));
    e.quest_type = QuestionType(1);
    e.text = "Zz Medications?".into();
    s.question_def_save(&mut e).unwrap();
    list = s.question_defs().unwrap();
    s.question_defs_move(&list, Some(2), true).unwrap();
    list = s.question_defs().unwrap();
    show(&list, "up");
    s.question_defs_move(&list, Some(0), false).unwrap();
    list = s.question_defs().unwrap();
    s.question_defs_move(&list, Some(0), true).unwrap();
    list = s.question_defs().unwrap();
    show(&list, "down");
    let e = s.question_def_edit(&list, Some(1));
    s.question_def_delete(&e).unwrap();
    list = s.question_defs().unwrap();
    show(&list, "deleted");
    s.question_defs_close().unwrap();
}

fn comp(s: &mut Session) {
    let mut w = s.computers_open().unwrap();
    for c in &w.computers {
        println!("  {}", c.comp_name);
    }
    let i = w.computers.iter().position(|c| c.comp_name == "ZZTESTPC");
    s.computers_simple_graphics(&w, i).unwrap();
    s.computers_reset_zoom(&w, i).unwrap();
    s.computers_delete(&mut w, i).unwrap();
    for c in &w.computers {
        println!("  after {}", c.comp_name);
    }
    s.computers_close(&w).unwrap();
}

fn cf(s: &mut Session) {
    // The menu refuses when files are kept in the database (as on cdtest); the reference starts from the window too.
    assert!(s.claim_forms_open().is_err());
    s.require(cd_model::EnumPermType::Setup).unwrap();
    let mut w = cd_core::setup_misc::ClaimFormsWindow::default();
    s.claim_forms_fill(&mut w).unwrap();
    let show = |w: &cd_core::setup_misc::ClaimFormsWindow, label: &str| grid(label, w.rows().into_iter().map(|r| r.to_vec()).collect());
    show(&w, "start");
    let ada = w.forms.iter().position(|f| f.description == "ADA 2024");
    s.claim_forms_duplicate(&mut w, ada).unwrap();
    show(&w, "dup");
    let last = Some(w.forms.len() - 1);
    s.claim_forms_set_default(&mut w, last).unwrap();
    show(&w, "default");
    println!("{}", s.claim_forms_reassign(&w, last, ada).unwrap());
    s.claim_forms_set_default(&mut w, ada).unwrap();
    s.claim_forms_delete_check(&w, last).unwrap();
    s.claim_forms_delete(&mut w, last).unwrap();
    println!("deleted True");
    show(&w, "end");
    s.claim_forms_close(&w).unwrap();
}

fn ppt(s: &mut Session) {
    s.pay_plan_templates_open().unwrap();
    let mut e = TemplateEdit::new(None);
    e.name = "Zz Plan".into();
    e.set_apr("5.5".into());
    e.interest_delay = "2".into();
    e.set_payment_count("12".into());
    e.down_payment = "100".into();
    e.frequency = PayPlanFrequency::Weekly;
    s.pay_plan_template_save(&mut e).unwrap();
    let mut e = TemplateEdit::new(None);
    e.name = "Zz Amount".into();
    e.period_payment = "250".into();
    e.tp_option = DynamicPayPlanTPOptions::TreatAsComplete;
    e.hidden = true;
    s.pay_plan_template_save(&mut e).unwrap();
    let first = s.pay_plan_templates().unwrap().into_iter().find(|t| t.pay_plan_template_name == "Zz Plan").unwrap();
    let mut e = TemplateEdit::new(Some(first));
    e.set_apr("0".into());
    e.set_payment_count(String::new());
    e.period_payment = "75.5".into();
    s.pay_plan_template_save(&mut e).unwrap();
    let list = s.pay_plan_templates().unwrap();
    grid("list", template_rows(&list, false).into_iter().map(|(_, r)| r.to_vec()).collect());
    grid("hidden", template_rows(&list, true).into_iter().map(|(_, r)| r.to_vec()).collect());
    s.pay_plan_templates_close().unwrap();
}

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

fn ch_list(s: &mut Session, label: &str) -> ClearinghousesWindow {
    let w = s.clearinghouses_open().unwrap();
    grid(label, w.rows().into_iter().map(|r| r.to_vec()).collect());
    w
}

fn ch_row(w: &ClearinghousesWindow, desc: &str) -> Option<usize> {
    w.hq.iter().position(|c| c.description == desc)
}

fn ch_print(e: &ChEdit) {
    let items: Vec<String> = e.era_items.iter().map(|x| x.1.clone()).collect();
    println!("  era {} sel {} en {}", items.join(";"), e.era_sel.map(|x| x as i64).unwrap_or(-1), tf(e.era_enabled));
    println!(
        "  export {}/{} attach {}/{} saveatt {} soap {} label {}",
        tf(e.claim_export),
        tf(e.claim_export_enabled),
        tf(e.attach_send),
        tf(e.attach_send_enabled),
        tf(e.save_attachments),
        tf(e.save_dxc_soap),
        e.client_program_label()
    );
}

fn ch(s: &mut Session) {
    let today = chrono::Local::now().date_naive();
    let w = ch_list(s, "start");
    let mut w2 = w.clone();
    let row = w.hq.iter().position(|c| c.clearinghouse_num == 9801);
    let mut e = s.clearinghouse_edit(&w, row).unwrap();
    ch_print(&e);
    e.description = "Zz House 2".into();
    e.payors = "123,456".into();
    e.isa08 = "ZZNEW".into();
    e.set_sender_below(true);
    e.sender_tin = "123456789".into();
    e.sender_name = "Zz Sender".into();
    e.sender_telephone = "5035551234".into();
    e.era_sel = Some(0);
    e.set_attach_send(true);
    e.save_attachments = false;
    e.save_dxc_soap = true;
    if let Some(n) = s.clearinghouse_save(&mut w2, &mut e).unwrap() {
        println!("{n}");
    }
    println!("saved OK");
    let w = ch_list(s, "edited");
    let mut n = s.clearinghouse_edit(&w, None).unwrap();
    ch_print(&n);
    n.description = "Zz New".into();
    n.format = 6;
    n.isa05 = "30".into();
    n.isa07 = "ZZ".into();
    n.isa08 = "AB".into();
    n.isa15 = "T".into();
    n.gs03 = "AB".into();
    n.set_bridge(14);
    println!("  below {}", tf(n.sender_below));
    n.set_sender_below(false);
    ch_print(&n);
    let mut w2 = w.clone();
    s.clearinghouse_save(&mut w2, &mut n).unwrap();
    println!("saved OK");
    let mut w = ch_list(s, "added");
    let zn = ch_row(&w, "Zz New");
    if let Err(e) = s.clearinghouses_default_dental(&mut w, zn) {
        println!("{}", e.0);
    }
    s.clearinghouses_default_medical(&mut w, zn).unwrap();
    println!("  sel after -1");
    s.clearinghouses_default_eligibility(&mut w, zn).unwrap();
    let zh = ch_row(&w, "Zz House 2");
    s.clearinghouses_default_dental(&mut w, zh).unwrap();
    let mut w = ch_list(s, "defaults");
    let e = s.clearinghouse_edit(&w, ch_row(&w, "Zz New")).unwrap();
    s.clearinghouse_delete(&mut w, &e).unwrap();
    let mut w = ch_list(s, "deleted");
    w.set_radio_time(true);
    w.time.text = "2:30 PM".into();
    if let Some(m) = s.clearinghouses_save(&mut w, today).unwrap() {
        println!("{m}");
    }
    let mut w = ch_list(s, "time");
    w.set_radio_time(false);
    w.interval = "15".into();
    if let Some(m) = s.clearinghouses_save(&mut w, today).unwrap() {
        println!("{m}");
    }
    let mut w = ch_list(s, "interval");
    w.changed = true;
    let mut step = 0;
    while let Some(a) = s.clearinghouses_closing(&mut w, step).unwrap() {
        println!("{}", a.text);
        step = a.next;
    }
    s.clearinghouses_closed().unwrap();
}

fn let_list(s: &mut Session, label: &str) -> Vec<cd_model::Letter> {
    let l = s.letters().unwrap();
    println!("[{label}]");
    for x in &l {
        println!("  {}", x.description);
    }
    l
}

fn letters(s: &mut Session) {
    let_list(s, "start");
    s.letter_save(&mut cd_model::Letter::default(), "Zz Thanks", "Thank you.\r\nSee you.").unwrap();
    s.letter_save(&mut cd_model::Letter::default(), "Aa First", "First.").unwrap();
    let l = let_list(s, "added");
    let zt = l.iter().find(|x| x.description == "Zz Thanks").unwrap().clone();
    println!("preview {}", s.letter_preview(&zt, chrono::Local::now().date_naive()).unwrap().replace("\r\n", "|"));
    let mut z = zt.clone();
    let body = format!("{} Bye.", zt.body_text);
    s.letter_save(&mut z, "Zz Thanks 2", &body).unwrap();
    let a = l.iter().find(|x| x.description == "Aa First").unwrap().clone();
    s.letter_delete(&a).unwrap();
    let_list(s, "end");
}

fn pl_list(s: &mut Session, label: &str, full: bool) -> LinksWindow {
    let w = s.links_open().unwrap();
    println!("[{label}] {}", w.programs.len());
    for r in w.rows() {
        if full || r[1].starts_with("Zz") {
            println!("  {}", r.join("|"));
        }
    }
    w
}

fn pl_print(e: &LinkEdit) {
    grid("props", e.prop_rows().into_iter().map(|r| r.to_vec()).collect());
    let bars: Vec<String> = e.toolbars.iter().enumerate().filter(|(_, b)| **b).map(|(i, _)| i.to_string()).collect();
    println!("  bars {} text {} hide {} del {} over {}", bars.join(","), e.button_text, tf(e.hide_buttons), tf(e.delete_enabled), e.path_override);
}

fn pl(s: &mut Session) {
    let mut w = pl_list(s, "start", true);
    let mut e = s.link_edit(&w, None).unwrap();
    pl_print(&e);
    e.prog_desc = "Zz Link".into();
    e.enabled = true;
    e.path = "notepad.exe".into();
    e.command_line = "[PatNum]".into();
    e.note = "n".into();
    e.button_text = "Zz".into();
    e.path_override = r"C:\zz".into();
    e.toolbars[2] = true;
    e.toolbars[0] = true;
    s.link_save_check(&e).unwrap();
    s.link_save(&mut w, &mut e).unwrap();
    let mut w = pl_list(s, "added", false);
    let row = w.programs.iter().position(|p| p.program_num == 9801);
    let mut e = s.link_edit(&w, row).unwrap();
    pl_print(&e);
    let i = e.props.iter().position(|p| p.property_desc == "Zz Prop").unwrap();
    let mut pe = s.link_prop_edit(&e, i).unwrap();
    pe.value = "b".into();
    s.link_prop_save(&mut e, &pe).unwrap();
    s.link_set_hide_buttons(&mut e, true).unwrap();
    e.prog_desc = "Zz Fixture 2".into();
    e.toolbars[8] = false;
    e.toolbars[7] = true;
    pl_print(&e);
    s.link_save_check(&e).unwrap();
    s.link_save(&mut w, &mut e).unwrap();
    let mut w = pl_list(s, "edited", false);
    let e = s.link_edit(&w, None).unwrap();
    s.link_cancel(&mut w, &e).unwrap();
    let row = w.programs.iter().position(|p| p.prog_desc == "Zz Link");
    let e = s.link_edit(&w, row).unwrap();
    s.link_delete_check(&e).unwrap();
    s.link_delete(&mut w, &e).unwrap();
    let mut w = pl_list(s, "deleted", false);
    w.changed = true;
    s.links_close(&w).unwrap();
}

fn g(f: f32) -> String {
    cd_core::setup_prefs::imaging_manage::g7(f)
}

fn cf_items(label: &str, e: &ClaimFormEdit) {
    let f = &e.def.form;
    println!("[{label}] {} {} {}x{} sel={}", f.font_name, g(f.font_size), f.width, f.height, e.selected.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","));
    let texts = e.list_texts();
    for (i, it) in e.def.items.iter().enumerate() {
        println!("  {i}|{}|{}|{}|{}|{}|{}", texts[i], g(it.x_pos), g(it.y_pos), g(it.width), g(it.height), it.format_string);
    }
    println!("  boxes {}|{}|{}|{}", e.x_text, e.y_text, e.w_text, e.h_text);
}

fn cf_add_item(s: &mut Session, e: &mut ClaimFormEdit, field: Option<&str>, format: &str, image: &str) {
    let mut ie = e.item_add();
    ie.field = field.and_then(|f| FIELD_NAMES.iter().position(|n| *n == f));
    ie.format_string = format.into();
    ie.image_file_name = image.into();
    s.claim_form_item_save(e, &ie).unwrap();
}

fn cf_edit_item(s: &mut Session, e: &mut ClaimFormEdit, row: usize, field: Option<&str>, format: &str, delete: bool) {
    e.select(vec![row]);
    let mut ie = e.item_open().unwrap();
    if delete {
        s.claim_form_item_delete(e, &ie);
        return;
    }
    ie.field = field.and_then(|f| FIELD_NAMES.iter().position(|n| *n == f));
    ie.format_string = format.into();
    s.claim_form_item_save(e, &ie).unwrap();
}

fn cf_save(s: &mut Session, e: &mut ClaimFormEdit) -> bool {
    match s.claim_form_edit_save(e) {
        Ok(()) => true,
        Err(m) => {
            println!("msg {}", m.0);
            false
        }
    }
}

fn newest(w: &ClaimFormsWindow, d: &str) -> Option<usize> {
    w.forms.iter().enumerate().filter(|(_, f)| f.description == d).max_by_key(|(_, f)| f.claim_form_num).map(|(i, _)| i)
}

fn cfx(s: &mut Session, mode: &str, dir: &str) {
    let dir = std::path::Path::new(dir);
    s.require(cd_model::EnumPermType::Setup).unwrap();
    let mut w = ClaimFormsWindow::default();
    s.claim_forms_fill(&mut w).unwrap();
    let internal = internal_claim_forms();
    let show = |w: &ClaimFormsWindow, label: &str| grid(label, w.rows().into_iter().map(|r| r.to_vec()).collect());
    show(&w, "start");
    let today = chrono::Local::now().date_naive();
    match mode {
        "copy" => {
            grid("internal", internal.iter().map(|d| vec![d.form.description.clone()]).collect());
            for d in ["ADA 2024", "UB04"] {
                let k = internal.iter().position(|x| x.form.description == d);
                s.claim_forms_copy_internal(&mut w, &internal, k).unwrap();
            }
            show(&w, "copied");
            s.claim_forms_export(&w, newest(&w, "ADA 2024"), &dir.join("e1.xml")).unwrap();
            s.claim_forms_export(&w, newest(&w, "UB04"), &dir.join("e2.xml")).unwrap();
        }
        "import" => {
            for name in ["imp_ok.xml", "imp_odd.xml", "imp_badfloat.xml", "imp_root.xml", "imp_missing.xml", "imp_empty.xml"] {
                match s.claim_forms_import(&mut w, &dir.join(name)) {
                    Ok(m) => println!("{name}: {m}"),
                    Err(m) => println!("{name}: {}", m.0),
                }
            }
            show(&w, "imported");
            s.claim_forms_export(&w, newest(&w, "Zztest Odd & Co <x> caf\u{e9}"), &dir.join("e3.xml")).unwrap();
            s.claim_forms_export(&w, newest(&w, ""), &dir.join("e4.xml")).unwrap();
        }
        "edit" => {
            let mut e = s.claim_forms_add().unwrap();
            cf_items("new", &e);
            e.description = "Zztest & <Add>".into();
            e.is_hidden = true;
            e.print_images = true;
            e.offset_x = "300".into();
            e.offset_y = "-3".into();
            cf_add_item(s, &mut e, Some("PatientLastFirst"), "", "");
            cf_add_item(s, &mut e, Some("P1Fee"), "", "");
            cf_add_item(s, &mut e, Some("FixedText"), "Hi & <there>", "");
            cf_add_item(s, &mut e, None, "", "1500_02_12.gif");
            cf_add_item(s, &mut e, Some("PatientDOB"), "MM/dd/yyyy", "");
            cf_items("added", &e);
            e.set_box(0, "100.5");
            e.select(vec![0, 1]);
            cf_items("two", &e);
            e.set_box(1, "");
            e.set_box(2, "abc");
            e.arrow(1, 0, true);
            e.arrow(0, 1, false);
            e.arrow(-1, 0, false);
            cf_items("moved", &e);
            e.select(vec![1]);
            e.set_box(0, "5");
            e.arrow(-1, 0, true);
            e.select(vec![2]);
            e.set_box(3, "1,234.5");
            e.form_width = "900".into();
            e.form_size_validated();
            e.form_height = "50".into();
            e.form_size_validated();
            cf_edit_item(s, &mut e, 0, Some("SubscrID"), "x", false);
            cf_edit_item(s, &mut e, 2, None, "", true);
            cf_items("edited", &e);
            println!("[display] {}", e.display_strings(today).join("|"));
            cf_save(s, &mut e);
            e.offset_x = "12".into();
            e.description = String::new();
            cf_save(s, &mut e);
            e.description = "Zztest & <Add>".into();
            println!("saved {}", if cf_save(s, &mut e) { "True" } else { "False" });
            s.claim_forms_edit_done(&mut w).unwrap();
            show(&w, "after save");
            let mut e2 = s.claim_forms_add().unwrap();
            cf_add_item(s, &mut e2, Some("GroupNum"), "", "");
            s.claim_form_edit_cancel(&e2).unwrap();
            s.claim_forms_fill(&mut w).unwrap();
            let k = newest(&w, "Zztest & <Add>").unwrap();
            let d = s.claim_form_def(&w, k).unwrap().unwrap();
            let mut e3 = ClaimFormEdit::open(&d, false);
            cf_items("reopened", &e3);
            cf_add_item(s, &mut e3, Some("GroupName"), "", "");
            e3.select(vec![0]);
            e3.arrow(0, -1, true);
            cf_edit_item(s, &mut e3, 1, Some("PatientChartNum"), "", false);
            s.claim_form_edit_cancel(&e3).unwrap();
            s.claim_forms_fill(&mut w).unwrap();
            s.claim_forms_export(&w, newest(&w, "Zztest & <Add>"), &dir.join("e5.xml")).unwrap();
            let ub = internal.iter().position(|x| x.form.description == "UB04").unwrap();
            let mut e4 = ClaimFormEdit::open(&internal[ub], false);
            e4.select(vec![3, 4]);
            println!("[internal] {} {}|{}|{}|{}", e4.def.items.len(), e4.x_text, e4.y_text, e4.w_text, e4.h_text);
        }
        _ => panic!("copy | import | edit"),
    }
    show(&w, "end");
    s.claim_forms_close(&w).unwrap();
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    match std::env::args().nth(1).unwrap().as_str() {
        "pf" => pf(&mut s),
        "qd" => qd(&mut s),
        "comp" => comp(&mut s),
        "cf" => cf(&mut s),
        "ppt" => ppt(&mut s),
        "ch" => ch(&mut s),
        "let" => letters(&mut s),
        "pl" => pl(&mut s),
        "cfx" => cfx(&mut s, &std::env::args().nth(2).unwrap(), &std::env::args().nth(3).unwrap_or(".".into())),
        _ => panic!("pf | qd | comp | cf | ppt | ch | let | pl"),
    }
}
