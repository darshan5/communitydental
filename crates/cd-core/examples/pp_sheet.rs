//! A payment plan's Sign & Print sheet, to compare with 24.3's (scripts/oracle/SheetPrintRef.cs payplan). Reads
//! cdtest only.
//!   pp_sheet <payPlanNum> <out.pdf> [points]   the sheet's key, fields after the heights, grid rows and PDF; with
//!                                              points, the stored signature as SaveSignaturePayPlan makes it (kept in
//!                                              memory) and drawn in the PDF
use cd_core::pay_plans::sheet::pay_plan_print_copy;
use cd_core::{signatures, Session};
use cd_db::{Db, Settings};
use cd_model::*;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let num: i64 = args[0].parse().unwrap();
    let plan = s.db.select_one::<PayPlan>(num).unwrap().unwrap();
    let mut f = if plan.is_dynamic {
        let (mut v, fl) = s.dyn_plan_open(num).unwrap();
        let _ = s.dyn_fill(&mut v, &fl);
        s.pay_plan_sheet_dyn(&v, false).unwrap()
    } else {
        let (v, _) = s.pay_plan_open(num).unwrap();
        s.pay_plan_sheet_pat(&v, false).unwrap()
    };
    let pp = f.pay_plan.clone().unwrap();
    println!("key|{}", pp.key.bytes().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join("-"));
    if let Some(points) = args.get(2) {
        let sig = signatures::sign_default(&pp.key, points);
        println!("sig|{sig}");
        let mut p = pp.clone();
        p.plan.signature = sig;
        f.pay_plan = Some(p);
    }
    for x in &f.fields {
        println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, x.field_value.replace('\r', "\\r").replace('\n', "\\n"));
        if x.field_type == SheetFieldType::Grid {
            if let Some((_, g)) = f.grids.iter().find(|(n, _)| *n == x.field_name) {
                println!("cols|{}", g.cols.iter().map(|c| c.heading.clone()).collect::<Vec<_>>().join("|"));
                for r in &g.rows {
                    println!("row|{}|{}", r.cells.join("|"), if r.bold { "True" } else { "False" });
                }
            }
        }
    }
    let bytes = s.sheet_pdf(&pay_plan_print_copy(&f));
    std::fs::write(&args[1], bytes).unwrap();
}
