//! The time card on cdtest (to compare with the reference program): time_card timecard emp yyyy-mm-dd Y/N
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().collect();
    let d = chrono::NaiveDate::parse_from_str(&a[3], "%Y-%m-%d").unwrap();
    s.today_override = Some(d);
    let v = s.time_card_open(a[2].parse().unwrap(), a[4] == "Y").unwrap();
    println!("TITLE {}", v.title);
    println!("COLS {}", v.columns.len());
    for r in &v.rows {
        let mut line = String::new();
        for (k, c) in r.cells.iter().enumerate() {
            line += c;
            if r.red.contains(&k) {
                line += "*";
            }
            line += "|";
        }
        println!("{line}");
    }
    let names = ["textTotal", "textTotal2", "textOvertime", "textOvertime2", "textRateTwo", "textRateTwo2", "textRateThree", "textRateThree2", "textPTO", "textPTO2", "textUnpaidProtectedLeave", "textUnpaidProtectedLeave2"];
    let mut vals: Vec<String> = vec![];
    for t in &v.totals {
        vals.push(t.0.clone());
        vals.push(t.1.clone());
    }
    let mut out = String::new();
    for (i, n) in names.iter().enumerate() {
        out += &format!("{n}={};", vals.get(i).cloned().unwrap_or_default());
    }
    out += &format!("textNote={};", v.note_text);
    println!("{out}");
}
