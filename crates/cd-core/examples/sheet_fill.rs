//! The patient sheets as 24.3's SheetFillRef prints them (scripts/oracle/SheetFillRef.cs), to compare: the same modes
//! and steps, the same dump lines. Writes to cdtest only for the steps that save or delete.
use cd_core::sheets_fill::{self, Filled};
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n").replace('|', "\\p")
}

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

fn dump(f: &Filled, label: &str) {
    let s = &f.sheet;
    println!(
        "== {label} sheet|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        s.sheet_type.name(),
        s.pat_num,
        esc(&s.description),
        s.font_name,
        s.font_size,
        s.width,
        s.height,
        tf(s.is_landscape),
        tf(s.is_multi_page),
        s.sheet_def_num,
        tf(s.has_mobile_layout),
        s.rev_id,
        s.show_in_terminal,
        esc(&s.internal_note)
    );
    for (i, x) in f.fields.iter().enumerate() {
        println!(
            "{i}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            x.field_type.name(),
            esc(&x.field_name),
            esc(&x.field_value),
            x.x_pos,
            x.y_pos,
            x.width,
            x.height,
            x.font_name,
            x.font_size,
            tf(x.font_is_bold),
            x.growth_behavior.name(),
            esc(&x.radio_button_value),
            esc(&x.radio_button_group),
            tf(x.is_required),
            x.tab_order,
            esc(&x.reportable_name),
            x.text_align,
            tf(x.is_locked),
            x.item_color,
            x.tab_order_mobile,
            esc(&x.ui_label_mobile),
            esc(&x.ui_label_mobile_radio_button),
            x.sheet_field_def_num,
            tf(x.can_electronically_sign),
            tf(x.is_sig_prov_restricted)
        );
    }
}

fn window(s: &mut Session, f: Filled, steps: &[String], copy_of: Option<Sheet>) {
    window_f(s, f, steps, copy_of);
}

fn window_f(s: &mut Session, mut f: Filled, steps: &[String], copy_of: Option<Sheet>) -> Filled {
    dump(&f, "loaded");
    for step in steps {
        let p: Vec<&str> = step.split('|').collect();
        let idx = || p[1].parse::<usize>().unwrap();
        match p[0] {
            "check" => f.check(idx()),
            "text" => {
                let t = p[2].replace("\\n", "\n").replace("\\r", "\r");
                f.set_text(idx(), &t);
            }
            "sig" => {
                let i = idx();
                f.sign(i, sheets_fill::sig::strokes(p[2]));
            }
            "clear" => {
                let i = idx();
                f.sign(i, vec![]);
            }
            "draw" => {
                let pts: Vec<(i32, i32)> = p[1].split(';').map(|xy| {
                    let mut it = xy.split(',');
                    (it.next().unwrap().parse().unwrap(), it.next().unwrap().parse().unwrap())
                }).collect();
                f.add_drawing(&pts);
            }
            "erase" => println!("ERASED|{}", f.erase_at(p[1].parse().unwrap(), p[2].parse().unwrap())),
            "date" => f.date_text = p[1].into(),
            "desc" => f.description = p[1].into(),
            "note" => f.note = p[1].into(),
            "kiosk" => f.kiosk_text = p[1].into(),
            "save" => {
                if let Some(m) = Session::sheet_fill_check(&f) {
                    println!("MSG|{m}");
                    continue;
                }
                match s.sheet_fill_save(&mut f, true) {
                    Ok(()) => {
                        if let Some(o) = &copy_of {
                            s.sheet_copy_log(o).unwrap();
                        }
                        println!("SAVED|{}", f.sheet.sheet_num);
                    }
                    Err(e) => println!("MSG|{}", e.0),
                }
            }
            _ => panic!("unknown step {step}"),
        }
    }
    dump(&f, "final");
    f
}

fn def_for(s: &mut Session, spec: &str) -> sheets_fill::PickDef {
    if let Some(name) = spec.strip_prefix("int:") {
        sheets_fill::PickDef { sheet: cd_core::setup_sheets::internal_sheet(name, false).unwrap() }
    } else {
        sheets_fill::PickDef { sheet: s.sheet_load(spec.parse().unwrap()).unwrap().unwrap() }
    }
}

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    let user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.select::<UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    s.user = user;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "forms" => {
            let mut rows = s.patient_forms(args[1].parse().unwrap()).unwrap();
            sheets_fill::sort_forms(&mut rows, false);
            for r in rows {
                let c = r.cells();
                println!("{}|{}|{}|{}|{}|{}", c[0], c[1], c[2], esc(&c[3]), c[4], c[5]);
            }
        }
        "static" => {
            let pat = s.db.select_one::<Patient>(args[1].parse::<i64>().unwrap()).unwrap().unwrap();
            let apt: i64 = args[2].parse().unwrap();
            let tags: Vec<String> = if args.len() > 3 {
                args[3..].to_vec()
            } else {
                sheets_fill::all_static_tags().into_iter().filter(|t| !sheets_fill::static_text::STATIC_NOT_BUILT.contains(t)).map(String::from).collect()
            };
            for (t, v) in s.static_values(&tags, &pat, apt).unwrap() {
                println!("{}={}", t.trim_start_matches('[').trim_end_matches(']'), v.replace('\r', "\\r").replace('\n', "\\n"));
            }
        }
        "picker" => {
            for p in s.sheet_picker().unwrap() {
                println!("{}|{}", p.sheet.def.sheet_def_num, esc(&p.sheet.def.description));
            }
        }
        "create" => {
            let list = s.sheet_picker().unwrap();
            let pick = if let Some(name) = args[1].strip_prefix("int:") {
                sheets_fill::PickDef { sheet: cd_core::setup_sheets::internal_sheet(name, false).unwrap() }
            } else {
                let n: i64 = args[1].parse().unwrap();
                list.into_iter().find(|p| p.sheet.def.sheet_def_num == n).unwrap_or_else(|| sheets_fill::PickDef { sheet: s.sheet_load(n).unwrap().unwrap() })
            };
            match s.sheet_create(&pick, args[2].parse().unwrap()) {
                Ok(f) => window(&mut s, f, &args[3..], None),
                Err(e) => println!("MSG|{}", e.0),
            }
        }
        "kiosk" => {
            let pat: i64 = args[1].parse().unwrap();
            for spec in args[2].split(',') {
                let pick = def_for(&mut s, spec);
                let mut f = s.sheet_create(&pick, pat).unwrap();
                s.kiosk_save_new(&mut f).unwrap();
                println!("saved|{}|{}", f.sheet.show_in_terminal, esc(&f.sheet.description));
            }
            s.kiosk_signal(None).unwrap();
        }
        "prefill" => {
            let n: i64 = args[1].parse().unwrap();
            let (prev, def) = if args[2] == "-" {
                match s.prefill_def(n).unwrap() {
                    Ok(x) => x,
                    Err(_) => {
                        println!("nodef");
                        return;
                    }
                }
            } else {
                let mut prev = s.db.select_one::<Sheet>(n).unwrap().unwrap();
                let def = s.sheet_load(args[2].parse().unwrap()).unwrap().unwrap();
                prev.sheet_def_num = def.def.sheet_def_num;
                (prev, def)
            };
            match s.prefill(&prev, &def) {
                Ok(f) => {
                    let f = window_f(&mut s, f, &args[3..], None);
                    if !f.is_new && args[3..].iter().any(|x| x == "save") {
                        s.prefill_log(&prev).unwrap();
                    }
                }
                Err(e) => println!("MSG|{}", e.0),
            }
        }
        "term" => {
            let id = cd_core::sheets_fill::kiosk::KioskId { computer: args[1].clone(), session: args[2].parse().unwrap(), process: args[3].parse().unwrap() };
            match s.kiosk_start(&id, &args[4]).unwrap() {
                Err(()) => println!("inuse"),
                Ok(t) => {
                    s.kiosk_set_pat(t.terminal_active_num, args[5].parse().unwrap(), id.process).unwrap();
                    let t = s.db.select_one::<cd_model::TerminalActive>(t.terminal_active_num).unwrap().unwrap();
                    println!("row|{}|{}|{}|{}|{}", t.computer_name, t.session_id, t.process_id, t.session_name, t.pat_num);
                    if args.len() < 7 {
                        s.kiosk_close(&id, 0).unwrap();
                    }
                }
            }
        }
        "forterm" => {
            let pat: i64 = args[1].parse().unwrap();
            for x in s.kiosk_sheets(pat).unwrap() {
                println!("term|{}|{}|{}", x.sheet_num, x.show_in_terminal, esc(&x.description));
            }
            let max = s.kiosk_next_number(pat).unwrap() - 1;
            println!("biggest|{}|max|{}", s.kiosk_biggest(pat).unwrap(), max);
        }
        "createp" => {
            let list = s.sheet_picker().unwrap();
            let pick = if let Some(name) = args[1].strip_prefix("int:") {
                sheets_fill::PickDef { sheet: cd_core::setup_sheets::internal_sheet(name, false).unwrap() }
            } else {
                let n: i64 = args[1].parse().unwrap();
                list.into_iter().find(|p| p.sheet.def.sheet_def_num == n).unwrap_or_else(|| sheets_fill::PickDef { sheet: s.sheet_load(n).unwrap().unwrap() })
            };
            let procs: Option<Vec<i64>> = if args[3] == "-" { None } else { Some(args[3].split(',').map(|x| x.parse().unwrap()).collect()) };
            match s.sheet_create_with_procs(&pick, args[2].parse().unwrap(), procs.as_deref()) {
                Ok(f) => {
                    // Grid fields in the sheet's order, as the reference loops them.
                    for x in f.fields.iter().filter(|x| x.field_type == cd_model::SheetFieldType::Grid) {
                        if let Some((_, g)) = f.grids.iter().find(|(n, _)| *n == x.field_name) {
                            for r in &g.rows {
                                println!("grid|{}|{}", x.field_name, r.cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("|"));
                            }
                        }
                    }
                    window(&mut s, f, &args[4..], None)
                }
                Err(e) => println!("MSG|{}", e.0),
            }
        }
        "letter" => {
            let n: i64 = args[1].parse().unwrap();
            let pick = sheets_fill::PickDef { sheet: s.sheet_load(n).unwrap().unwrap() };
            let apt = if args[3] == "-" { None } else { Some(args[3].parse().unwrap()) };
            match s.letter_create(&pick, args[2].parse().unwrap(), apt) {
                Ok(f) => window(&mut s, f, &args[4..], None),
                Err(e) => println!("MSG|{}", e.0),
            }
        }
        "rimage" => {
            let nums: Vec<i64> = if args[2] == "-" { vec![] } else { args[2].split(',').map(|x| x.parse().unwrap()).collect() };
            let img = s.letter_chart_image(args[1].parse().unwrap(), &nums).unwrap();
            img.save(&args[3]).unwrap();
            println!("{}x{}", img.width(), img.height());
        }
        "lrefs" => {
            for r in s.letter_referrals(args[1].parse().unwrap()).unwrap() {
                println!("{}|{}", r.referral_num, esc(&r.text));
            }
        }
        "rletter" => {
            let n: i64 = args[1].parse().unwrap();
            let pick = sheets_fill::PickDef { sheet: s.sheet_load(n).unwrap().unwrap() };
            let procs: Option<Vec<i64>> = if args[4] == "-" { None } else { Some(args[4].split(',').map(|x| x.parse().unwrap()).collect()) };
            let apt = if args[5] == "-" { None } else { Some(args[5].parse().unwrap()) };
            match s.referral_letter_create(&pick, args[2].parse().unwrap(), args[3].parse().unwrap(), procs.as_deref(), apt) {
                Ok(f) => {
                    if let Some((_, v)) = f.params.iter().find(|(n, _)| n == "CompletedProcs") {
                        println!("completed|{v}");
                    }
                    for x in f.fields.iter().filter(|x| x.field_type == cd_model::SheetFieldType::Grid) {
                        if let Some((_, g)) = f.grids.iter().find(|(n, _)| *n == x.field_name) {
                            for r in &g.rows {
                                println!("grid|{}|{}", x.field_name, r.cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("|"));
                            }
                        }
                    }
                    window(&mut s, f, &args[6..], None)
                }
                Err(e) => println!("MSG|{}", e.0),
            }
        }
        "pickfor" => {
            let t = (0..60).map(SheetTypeEnum).find(|t| t.name() == args[1]).unwrap();
            for p in s.sheet_picker_for(t).unwrap() {
                println!("{}|{}", p.sheet.def.sheet_def_num, esc(&p.sheet.def.description));
            }
        }
        "exams" => {
            for r in s.exam_sheets(args[1].parse().unwrap(), args[2].parse().unwrap()).unwrap() {
                println!("{}|{}|{}|{}", r.sheet_num, r.date, r.time, esc(&r.description));
            }
        }
        "open" => {
            let f = s.sheet_open(args[1].parse().unwrap()).unwrap().unwrap();
            window(&mut s, f, &args[2..], None);
        }
        "copy" => {
            let n: i64 = args[1].parse().unwrap();
            let orig = s.db.select_one::<Sheet>(n).unwrap().unwrap();
            let f = s.sheet_copy(n).unwrap();
            window(&mut s, f, &args[2..], Some(orig));
        }
        "del" => {
            let f = s.sheet_open(args[1].parse().unwrap()).unwrap().unwrap();
            s.sheet_fill_delete(&f).unwrap();
        }
        "measure" => {
            for line in std::fs::read_to_string(&args[1]).unwrap().lines() {
                let p: Vec<&str> = line.split('\t').collect();
                let t = p[4].replace("\\n", "\n");
                println!("{}", sheets_fill::measure::height(&t, p[0], p[1].parse().unwrap(), p[2] == "1", p[3].parse().unwrap()));
            }
        }
        "sig" => println!("{}", sheets_fill::sig::encrypt(&args[1], &args[2])),
        m => panic!("unknown mode {m}"),
    }
}
