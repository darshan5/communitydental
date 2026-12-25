//! Manage module output in the same form as the reference programs (cdtest only).
//!   deposit <depositNum> [out.pdf]   the deposit slip's fields after the heights (type|name|x|y|w|h|value), and its PDF
//!   balance <M/d/yyyy>               Accounting > Reports > Balance Sheet, in the report reference's form
//!   pl <from> <to>                   Accounting > Reports > Profit and Loss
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
        "balance" => dump(&s.report_balance_sheet(cd_core::format::parse_short_date(&args[1]).unwrap()).unwrap()),
        "pl" => dump(&s.report_profit_loss(cd_core::format::parse_short_date(&args[1]).unwrap(), cd_core::format::parse_short_date(&args[2]).unwrap()).unwrap()),
        m => panic!("unknown mode {m}"),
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
