//! Statements, to compare with 24.3's (scripts/oracle/StmtRef.cs). cdtest only.
//!   data <statementNum>               the statement's data set (as StmtRef prints it)
//!   heights <statementNum>            the sheet's fields after the PDF's heights (type|name|x|y|w|h|value)
//!   grid <statementNum> <fieldName>   the grid's rows: height|y|flags|cells, then the print height
//!   pdf <statementNum> <out.pdf>      the statement's PDF
//!   print <patNum> [from|- to|- [copy.pdf]]   the Account module's Statement button up to printing (writes rows)
//!   walkout <patNum> / receipt <patNum>        the Statement drop-down's Walkout / Receipt (writes rows)
//!   opts "pat|from|to|mode|hide|single|inter|receipt|note|bold|P/S"   More Options, then Print or Save (writes rows)
//!   del <statementNum>             the statement window's Delete
//!   invoice|limited "pat|keys|P/S/C"   the drop-down's Invoice / Limited with rows picked by key (p proc, a adj,
//!                                  c payplancharge, y payment, k claim payment; "type:num:patNum"), then Print, Save or Cancel
use cd_core::sheets_print::{self, PField};
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    // Security.CurUser's groups, for the permission checks (the reference sets Admin as the user).
    s.groups = s.db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (s.user.user_num,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let esc = |v: &str| v.replace('\r', "\\r").replace('\n', "\\n");
    let date = |v: Option<&String>| v.filter(|x| x.as_str() != "-").and_then(|x| chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").ok());
    match args[0].as_str() {
        "data" => {
            let st = s.db.select_one::<Statement>(args[1].parse().unwrap()).unwrap().unwrap();
            let d = s.statement_data(&st, true).unwrap();
            print!("{}", cd_core::statements::data::dump(&d));
        }
        "heights" | "grid" => {
            let st = s.db.select_one::<Statement>(args[1].parse().unwrap()).unwrap().unwrap();
            let (f, d) = s.statement_filled(&st).unwrap();
            let mut grids = vec![];
            for x in f.fields.iter().filter(|x| x.field_type == SheetFieldType::Grid) {
                if let Some(g) = s.statement_grid(x, &st, &d).unwrap() {
                    grids.push((x.field_name.clone(), g));
                }
            }
            let find = |x: &SheetField| grids.iter().find(|(n, _)| *n == x.field_name).map(|(_, g)| g.clone());
            let mut fields: Vec<PField> = f.fields.iter().map(|x| PField { f: x.clone(), strokes: vec![] }).collect();
            let loader = s.sheet_image_loader();
            let exists = |x: &SheetField| loader(x).is_some();
            sheets_print::calculate_heights_with(&f.sheet, &mut fields, false, &exists, &find);
            if args[0] == "heights" {
                for x in fields {
                    let x = x.f;
                    println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, esc(&x.field_value));
                }
            } else {
                let x = fields.iter().find(|x| x.f.field_name == args[2]).unwrap().f.clone();
                let g = find(&x).unwrap();
                println!("field {} {} {} {} font {} {}", x.x_pos, x.y_pos, x.width, x.height, x.font_name, x.font_size);
                let h = g.row_heights();
                let (rows, ph) = g.sheet_rows(&h, x.y_pos, if f.sheet.is_landscape { f.sheet.width } else { f.sheet.height }, 40, 60);
                for (i, r) in rows.iter().enumerate() {
                    let flags = format!("{}{}{}{}", if r.title { "T" } else { "" }, if r.header { "H" } else { "" }, if r.bottom { "B" } else { "" }, if r.footer { "F" } else { "" });
                    println!("{}|{}|{}|{}", h[i], r.y, flags, g.rows[i].cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("|"));
                }
                println!("printHeight {ph}");
            }
        }
        "pdf" => {
            let st = s.db.select_one::<Statement>(args[1].parse().unwrap()).unwrap().unwrap();
            std::fs::write(&args[2], s.statement_pdf(&st).unwrap()).unwrap();
        }
        "print" => {
            let (st, _, _, pdf) = s.statement_from_account(args[1].parse().unwrap(), date(args.get(2)), date(args.get(3))).unwrap();
            println!("statement {} doc {}", st.statement_num, st.doc_num);
            if let Some(p) = args.get(4) {
                std::fs::write(p, pdf).unwrap();
            }
        }
        "walkout" | "receipt" => {
            let pat = args[1].parse().unwrap();
            let st = if args[0] == "walkout" { s.statement_walkout_new(pat) } else { s.statement_receipt_new(pat) }.unwrap();
            let p = s.statement_print_now(st).unwrap();
            println!("statement {} doc {}", p.st.statement_num, p.st.doc_num);
        }
        "opts" => {
            let a: Vec<&str> = args[1].split('|').collect();
            let d = |x: &str| if x.is_empty() { None } else { chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").ok().or_else(|| cd_core::format::parse_short_date(x)) };
            let mut o = s.statement_more_new(a[0].parse().unwrap(), d(a[1]), d(a[2])).unwrap();
            o.mode = StatementMode(a[3].parse().unwrap());
            o.hide_payment = a[4] == "Y";
            o.single_patient = a[5] == "Y";
            o.intermingled = a[6] == "Y";
            o.is_receipt = a[7] == "Y";
            o.note = a[8].replace("\\n", "\r\n");
            o.note_bold = a[9].into();
            if a.get(11) == Some(&"SUP") {
                // "Send to super family" (the box shows only with ShowFeatureSuperfamilies, off in cdtest).
                let pat = s.db.select_one::<Patient>(o.st.pat_num).unwrap().unwrap();
                let g = s.db.select_one::<Patient>(pat.guarantor).unwrap().unwrap();
                o.super_head = g.super_family;
                o.is_super = true;
                cd_core::Session::stmt_options_super_checked(&mut o);
            }
            if a[10] == "P" {
                s.statement_options_print(&mut o).unwrap();
            } else {
                s.statement_options_save(&mut o).unwrap();
            }
            println!("statement {} doc {}", o.st.statement_num, o.st.doc_num);
        }
        "del" => {
            let o = s.statement_options_for(args[1].parse().unwrap()).unwrap();
            s.statement_options_delete(&o).unwrap();
        }
        "invpay" => {
            let st = s.db.select_one::<Statement>(args[1].parse().unwrap()).unwrap().unwrap();
            for r in s.invoice_payments(&st).unwrap() {
                println!("invpay|{}", r.iter().map(|c| esc(c)).collect::<Vec<_>>().join("|"));
            }
        }
        "csv" => {
            let st = s.db.select_one::<Statement>(args[1].parse().unwrap()).unwrap().unwrap();
            std::fs::write(std::path::Path::new(&args[2]).join("stmt.csv"), s.statement_csv_text(&st).unwrap()).unwrap();
        }
        "custom" => {
            // Limited (Custom), as StmtRef's custom mode: "pat|keys|actions|P/S/C".
            use cd_core::statements::limited_custom::EntryKind;
            let a: Vec<&str> = args[1].split('|').collect();
            let pat: i64 = a[0].parse().unwrap();
            let mut rows = vec![];
            for k in a[1].split(',').filter(|x| !x.is_empty()) {
                let f: Vec<&str> = k.split(':').collect();
                let n: i64 = f[1].parse().unwrap();
                let mut r = cd_core::account::AccountRow { pat_num: f[2].parse().unwrap(), ..Default::default() };
                match f[0] {
                    "p" => r.proc_num = n,
                    "a" => r.adj_num = n,
                    "y" => r.pay_num = n,
                    _ => {
                        r.claim_num = n;
                        r.claim_payment = true;
                    }
                }
                rows.push(r);
            }
            let mut sel: Vec<usize> = (0..rows.len()).collect();
            let mut pick = match s.statement_limited_custom_open(pat, &rows, &mut sel) {
                Ok(p) => p,
                Err(e) => {
                    println!("MSG {}", if e.0.contains("claim payments") { "claimpay" } else { &e.0 });
                    return;
                }
            };
            let today = s.today();
            let dump = |pick: &cd_core::statements::limited_custom::LimitedPick, vis: &[usize], sel: &[usize]| {
                println!("cols|{}", pick.columns.iter().map(|c| format!("{}:{}", c.1, c.2)).collect::<Vec<_>>().join("|"));
                let name = |e: cd_model::EnumLimitedCustomFamily| match e.0 { 1 => "Patient", 2 => "Family", 3 => "SuperFamily", _ => "None" };
                println!("show|{}|{}|{}|{}", pick.shows.iter().map(|e| name(*e)).collect::<Vec<_>>().join(","), name(pick.show), pick.from.format("%Y-%m-%d"), pick.to.format("%Y-%m-%d"));
                for (j, &i) in vis.iter().enumerate() {
                    let cells: Vec<String> = pick.cells(i).into_iter().map(|c| c.replace('\r', "\\r").replace('\n', "\\n")).collect();
                    println!("{}{}|{}", if sel.contains(&j) { "* " } else { "  " }, cells.join("|"), pick.rows[i].color);
                }
            };
            let mut vis = pick.visible();
            let mut cur = pick.fill_selection(&vis);
            println!("== load");
            dump(&pick, &vis, &cur);
            for act in a[2].split(';').filter(|x| !x.is_empty()) {
                if let Some(v) = act.strip_prefix("show=") {
                    pick.show = cd_model::EnumLimitedCustomFamily(match v { "P" => 1, "F" => 2, _ => 3 });
                    vis = pick.visible();
                    cur = pick.fill_selection(&vis);
                } else if let Some(v) = act.strip_prefix("types=") {
                    for (i, c) in v.chars().take(4).enumerate() {
                        pick.types[i] = c == '1';
                    }
                    vis = pick.visible();
                    cur = pick.fill_selection(&vis);
                } else if let Some(v) = act.strip_prefix("from=") {
                    pick.from = chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").unwrap();
                    vis = pick.visible();
                    cur = pick.fill_selection(&vis);
                } else if let Some(v) = act.strip_prefix("to=") {
                    pick.to = chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").unwrap();
                    vis = pick.visible();
                    cur = pick.fill_selection(&vis);
                } else if let Some(v) = act.strip_prefix("sel=") {
                    let chosen: Vec<usize> = v.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                    cur = pick.select_associated(&vis, chosen);
                } else if act == "all" {
                    cur = pick.select_all(&vis);
                } else if act == "none" {
                    cur = pick.select_none();
                } else if act == "today" {
                    let (c, m) = pick.select_today(&vis, today);
                    cur = c;
                    if m.is_some() {
                        println!("MSG today");
                    }
                }
                println!("== {act}");
                dump(&pick, &vis, &cur);
            }
            let _ = EntryKind::Claim;
            if cur.is_empty() {
                println!("MSG none");
                return;
            }
            let mut o = s.statement_limited_custom_ok(&pick, &vis, &cur).unwrap();
            let links = |s: &mut cd_core::Session, t: i64| -> String {
                s.db.rows(&format!("SELECT FKey FROM stmtlink WHERE StatementNum={} AND StmtLinkType={t} ORDER BY StmtLinkNum", o.st.statement_num), ()).unwrap().iter().map(|r| r[0].as_i64().to_string()).collect::<Vec<_>>().join(",")
            };
            let _ = links;
            let st0 = o.st.clone();
            match a[3] {
                "C" => {
                    s.statement_options_cancel(&o, true).unwrap();
                    s.statement_menu_closed(&st0, false).unwrap();
                    println!("statement cancelled");
                }
                act => {
                    if act == "P" {
                        s.statement_options_print(&mut o).unwrap();
                    } else {
                        s.statement_options_save(&mut o).unwrap();
                    }
                    s.statement_menu_closed(&o.st, true).unwrap();
                    println!("statement {} doc {}", o.st.statement_num, o.st.doc_num);
                }
            }
        }
        "invoice" | "limited" => {
            let a: Vec<&str> = args[1].split('|').collect();
            let pat: i64 = a[0].parse().unwrap();
            let mut rows = vec![];
            for k in a[1].split(',').filter(|x| !x.is_empty()) {
                let f: Vec<&str> = k.split(':').collect();
                let n: i64 = f[1].parse().unwrap();
                let mut r = cd_core::account::AccountRow { pat_num: f[2].parse().unwrap(), ..Default::default() };
                match f[0] {
                    "p" => r.proc_num = n,
                    "a" => r.adj_num = n,
                    "c" => r.pay_plan_charge_num = n,
                    "y" => r.pay_num = n,
                    _ => {
                        r.claim_num = n;
                        r.claim_payment = true;
                    }
                }
                rows.push(r);
            }
            let mut sel: Vec<usize> = (0..rows.len()).collect();
            let made = if args[0] == "invoice" { s.statement_invoice_new(pat, &rows, &mut sel) } else { s.statement_limited_new(pat, &rows, &mut sel) };
            let mut o = match made {
                Ok(o) => o,
                Err(e) => {
                    println!("MSG {}", e.0);
                    return;
                }
            };
            let st0 = o.st.clone();
            match a[2] {
                "C" => {
                    s.statement_options_cancel(&o, true).unwrap();
                    s.statement_menu_closed(&st0, false).unwrap();
                    println!("statement cancelled");
                }
                act => {
                    if act == "P" {
                        s.statement_options_print(&mut o).unwrap();
                    } else {
                        s.statement_options_save(&mut o).unwrap();
                    }
                    s.statement_menu_closed(&o.st, true).unwrap();
                    println!("statement {} doc {}", o.st.statement_num, o.st.doc_num);
                }
            }
        }
        _ => eprintln!("unknown mode"),
    }
}
