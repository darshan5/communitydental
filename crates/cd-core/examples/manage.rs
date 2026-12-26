//! Manage module output in the same form as the reference programs (cdtest only).
//!   deposit <depositNum> [out.pdf]   the deposit slip's fields after the heights (type|name|x|y|w|h|value), and its PDF
//!   balance <M/d/yyyy>               Accounting > Reports > Balance Sheet, in the report reference's form
//!   pl <from> <to>                   Accounting > Reports > Profit and Loss
//!   gl <from> <to>                   Accounting > Reports > General Ledger Detail
//!   tcgrid|tcadp <payPeriodNum>      time card Manage's Export Grid / Export ADP text (then the ADP errors and warnings)
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (s.user.user_num,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "deposit" => {
            let f = s.deposit_slip(args[1].parse().unwrap()).unwrap();
            for x in &f.fields {
                println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, x.field_value.replace('\r', "\\r").replace('\n', "\\n"));
            }
            if let Some(out) = args.get(2) {
                std::fs::write(out, s.sheet_pdf(&f)).unwrap();
            }
        }
        "balance" => {
            let o = s.report_balance_sheet(cd_core::format::parse_short_date(&args[1]).unwrap()).unwrap();
            show(&mut s, o)
        }
        "pl" => {
            let o = s.report_profit_loss(cd_core::format::parse_short_date(&args[1]).unwrap(), cd_core::format::parse_short_date(&args[2]).unwrap()).unwrap();
            show(&mut s, o)
        }
        "gl" => {
            let o = s.report_general_ledger(cd_core::format::parse_short_date(&args[1]).unwrap(), cd_core::format::parse_short_date(&args[2]).unwrap()).unwrap();
            show(&mut s, o)
        }
        "tcgrid" | "tcadp" => {
            let p = s.db.select_one::<PayPeriod>(args[1].parse().unwrap()).unwrap().unwrap();
            let rows = s.time_manage_rows(&p).unwrap();
            let pref = |s: &mut Session, n: &str| s.db.pref(n).unwrap().unwrap_or_default();
            if args[0] == "tcgrid" {
                let (d, sec) = (pref(&mut s, "TimeCardsUseDecimalInsteadOfColon") == "1", pref(&mut s, "TimeCardShowSeconds") == "1");
                print!("{}", cd_core::time_card::time_manage_export_grid(&rows, d, sec));
            } else {
                let pto = s.db.rows("SELECT COUNT(*) FROM definition WHERE Category = 50 AND IsHidden = 0", ()).unwrap()[0][0].as_i64() > 0;
                let co = pref(&mut s, "ADPCompanyCode");
                let name = pref(&mut s, "TimeCardADPExportIncludesName") == "1";
                let emps: std::collections::HashMap<i64, Employee> = s.db.select::<Employee>("", ()).unwrap().into_iter().map(|e| (e.employee_num, e)).collect();
                let names = |n: i64| emps.get(&n).map(|e| format!("{} {} {}", e.f_name, e.middle_i, e.l_name)).unwrap_or_else(|| "  ".into());
                let (t, e, w) = cd_core::time_card::time_manage_export_adp(&rows, &co, p.date_stop, name, pto, &names);
                print!("{t}==ERRORS==\r\n{e}==WARNINGS==\r\n{w}");
            }
        }
        m => panic!("unknown mode {m}"),
    }
}

/// The report, or with RPT_LAYOUT=true its printed layout as RptDailyRef prints 24.3's.
fn show(s: &mut Session, o: cd_core::report::ReportOutput) {
    if std::env::var("RPT_LAYOUT").as_deref() == Ok("true") {
        let wrap = s.db.pref("ReportsWrapColumns").unwrap().as_deref() == Some("1");
        println!("{}", o.layout.as_ref().map(|l| l.layout_dump(wrap)).unwrap_or_else(|| "NOLAYOUT".into()));
    } else {
        dump(&o);
    }
}

fn dump(out: &cd_core::report::ReportOutput) {
    println!("T|{}", out.title);
    for s in &out.subtitles {
        println!("S|{s}");
    }
    for t in &out.tables {
        println!("Q|{}", t.title);
        println!("C|{}", t.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>().join("|"));
        for r in &t.rows {
            println!("R|{}", r.join("|"));
        }
        if let Some(f) = &t.totals {
            println!("F|{}", f.join("|"));
        }
    }
    for f in &out.footer {
        println!("G|{}", f.replace('\t', "|"));
    }
}
