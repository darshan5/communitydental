//! Treatment plan sheets, to compare with 24.3's (scripts/oracle/TPPrintRef.cs). cdtest only. Flags: 7 letters Y/N
//! for Discount, Max/Ded, Subtotals, Totals, Completed, Fees, Ins.
//!   table <tpNum> <flags> <gridName>   the grid's table (name=value)
//!   fields <tpNum> <flags>             the sheet after the screen's heights (type|name|x|y|w|h|value)
//!   heights <tpNum> <flags>            the same after the PDF's heights
//!   pdf <tpNum> <flags> <out.pdf>      the PDF
//!   save <tpNum> <flags>               the copy kept in the images (writes document rows)
use cd_core::sheets_print::{self, PField};
use cd_core::treat_plan_print::{TpPrintOpts, TpSheetPlan};
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (s.user.user_num,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let esc = |v: &str| v.replace('\r', "\\r").replace('\n', "\\n");
    let plan = s.db.select_one::<TreatPlan>(args[1].parse().unwrap()).unwrap().unwrap();
    let fl: Vec<bool> = args[2].chars().map(|c| c == 'Y').collect();
    let opts = TpPrintOpts { show_discount: fl[0], show_max_ded: fl[1], show_subtotals: fl[2], show_totals: fl[3], show_completed: fl[4], show_fees: fl[5], show_ins: fl[6] };
    let m = s.tp_module(plan.pat_num).unwrap();
    let lines = s.tp_print_lines(&m, &plan, &[]).unwrap();
    let tp = TpSheetPlan { plan: plan.clone(), lines };
    match args[0].as_str() {
        "table" => match args[3].as_str() {
            "TreatPlanMain" => {
                for r in s.tp_main_table(&m, &tp, opts).unwrap() {
                    println!("{}", r.iter().map(|(a, b)| format!("{a}={}", esc(b))).collect::<Vec<_>>().join("|"));
                }
            }
            g => {
                if !opts.show_ins {
                    return;
                }
                for r in s.tp_benefits_table(plan.pat_num, g == "TreatPlanBenefitsFamily").unwrap() {
                    println!("BenefitName={}|Primary={}|Secondary={}", r[0], r[1], r[2]);
                }
            }
        },
        "fields" | "heights" => {
            let f = s.tp_sheet(&tp).unwrap();
            let mut grids = vec![];
            for x in f.fields.iter().filter(|x| x.field_type == SheetFieldType::Grid) {
                if let Some(g) = s.tp_grid(&m, x, &tp, opts, true).unwrap() {
                    grids.push((x.field_name.clone(), g));
                }
            }
            let find = |x: &SheetField| grids.iter().find(|(n, _)| *n == x.field_name).map(|(_, g)| g.clone());
            let image = s.sheet_image_loader();
            let exists = |x: &SheetField| image(x).is_some();
            let mut fields: Vec<PField> = f.fields.iter().map(|x| PField { f: x.clone(), strokes: vec![] }).collect();
            sheets_print::calculate_heights_with(&f.sheet, &mut fields, false, &exists, &find);
            if args[0] == "heights" {
                sheets_print::calculate_heights_with(&f.sheet, &mut fields, false, &exists, &find);
            }
            let mut v: Vec<&SheetField> = fields.iter().map(|x| &x.f).collect();
            v.sort_by(|a, b| a.y_pos.cmp(&b.y_pos).then(a.x_pos.cmp(&b.x_pos)).then(a.field_name.cmp(&b.field_name)));
            for x in v {
                println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, esc(&x.field_value));
            }
        }
        "grid" => {
            let f = s.tp_sheet(&tp).unwrap();
            let x = f.fields.iter().find(|x| x.field_name == args[3]).unwrap().clone();
            let g = s.tp_grid(&m, &x, &tp, opts, args.get(4).is_none()).unwrap().unwrap();
            println!("font {} {} cols {:?}", g.font, g.size, g.cols.iter().map(|c| (c.heading.clone(), c.width)).collect::<Vec<_>>());
            for (r, h) in g.rows.iter().zip(g.row_heights()) {
                println!("{h}|{}", r.cells.join("|"));
            }
        }
        "pdf" => {
            let f = s.tp_sheet(&tp).unwrap();
            let pdf = s.tp_pdf(&m, &tp, &f, opts).unwrap();
            std::fs::write(&args[3], pdf).unwrap();
        }
        "save" => {
            let f = s.tp_sheet(&tp).unwrap();
            let pdf = s.tp_pdf(&m, &tp, &f, opts).unwrap();
            for d in s.tp_save_document(plan.pat_num, &pdf).unwrap() {
                println!("doc {} {} cat {}", d.doc_num, d.file_name, d.doc_category);
            }
        }
        _ => eprintln!("unknown mode"),
    }
}
