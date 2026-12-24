//! Accounting on cdtest (to compare with the reference program); same steps as its acct mode.
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let d = |x: &str| chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap();
    let sd = |x: &str| d(x).format("%-m/%-d/%Y").to_string();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let acct = |s: &mut cd_core::Session, n: &str| s.db.select_one::<cd_model::Account>(n.parse::<i64>().unwrap()).unwrap().unwrap();
        match f[0] {
            "chart" => {
                for r in s.accounting_chart(d(f[1]), f[2] == "Y").unwrap() {
                    println!("{}", r.cells.join("|"));
                }
            }
            "reg" => {
                let ac = acct(&mut s, f[1]);
                for r in s.register_rows(&ac, &sd(f[2]), &sd(f[3]), "", "", "").unwrap() {
                    println!("{}|{}|{}|{}|{}|{}|{}", r.cells[0], r.cells[1], r.cells[2], r.cells[3].replace("\r\n", "~"), r.cells[4], r.cells[5], r.cells[6]);
                }
            }
            "rec" => {
                let mut v = s.reconcile_new(f[1].parse().unwrap()).unwrap();
                let checks: Vec<&str> = f[5].split(',').collect();
                for i in 0..v.entries.len() {
                    if checks.contains(&v.entries[i].check_number.as_str()) {
                        cd_core::Session::reconcile_toggle(&mut v, i);
                    }
                }
                v.date = sd(f[2]);
                v.start = f[3].into();
                v.end = f[4].into();
                v.locked = f[6] == "Y";
                s.reconcile_save(&mut v).unwrap();
                println!("rec {}", v.reconcile.reconcile_num);
            }
            "del" => {
                let origin = acct(&mut s, "1");
                let v = s.transaction_open(f[1].parse().unwrap(), &origin).unwrap();
                s.transaction_delete(&v).unwrap();
                println!("deleted");
            }
            "simple" => {
                let origin = acct(&mut s, f[1]);
                let mut v = s.transaction_new(&origin).unwrap();
                v.picked = Some(acct(&mut s, f[2]));
                v.amount = f[3].into();
                v.memo = f[4].into();
                v.check_number = f[5].into();
                v.date = sd(f[6]);
                s.transaction_save(&mut v).unwrap();
                println!("trans {}", v.transaction.transaction_num);
            }
            _ => {
                let origin = acct(&mut s, f[1]);
                let mut v = s.transaction_new(&origin).unwrap();
                s.transaction_set_simple(&mut v, false, true).unwrap();
                v.entries.clear();
                v.memo_same = false;
                v.date = sd(f[2]);
                for sp in f[3].split(';') {
                    let p: Vec<&str> = sp.split(':').collect();
                    let ac = acct(&mut s, p[0]);
                    let (dr, cr) = (if p[1] == "0" { "" } else { p[1] }, if p[2] == "0" { "" } else { p[2] });
                    s.journal_entry_set(&mut v, None, Some(&ac), dr, cr, p[3], "").unwrap();
                }
                s.transaction_save(&mut v).unwrap();
                println!("trans {}", v.transaction.transaction_num);
            }
        }
    }
}
