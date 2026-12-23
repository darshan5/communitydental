//! The payment window's charges and auto split (PaymentEdit.Init), compared with the compiled 24.3 program's output
//! for demo families. Needs `cdtest` on 127.0.0.1:3306. Saving, editing, deleting, cancelling and Pay were compared
//! table by table with the reference program's paynew, payedit, paydel and paycancel modes.
use cd_core::payment::{PayFirst, PayKind};
use cd_core::{auth, open, Session};
use cd_db::Settings;

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

#[test]
fn charges_and_auto_split_match_the_original() {
    let mut s = session();
    let mut got = vec![];
    for arg in ["11:0", "11:50", "11:1000", "13:75.5", "15:40", "15:5000", "15:30:0:21+23", "20:20"] {
        let f: Vec<&str> = arg.split(':').collect();
        let pat: i64 = f[0].parse().unwrap();
        let first: Vec<PayFirst> = f.get(3).map_or(vec![], |x| x.split('+').map(|n| PayFirst::Proc(n.parse().unwrap())).collect());
        let payment = cd_model::Payment { pay_date: s.today(), pat_num: pat, pay_amt: f[1].parse().unwrap(), ..Default::default() };
        let init = s.payment_init(pat, &payment, true, &first).unwrap();
        let key = format!("{pat}:{}:0{}", f[1], f.get(3).map_or(String::new(), |x| format!(":{x}")));
        for e in &init.entries {
            let t = if matches!(e.kind, PayKind::Proc(_)) { "Procedure" } else { "Adjustment" };
            got.push(format!("{key}|E|{t}|{}|{}|{}|{}|{}|{:.4}|{:.4}|{:.4}", e.pri_key, e.pat_num, e.prov_num, e.clinic_num, e.date.format("%Y-%m-%d"), e.amount_original, e.amount_available, e.amount_end));
        }
        for sp in &init.splits {
            got.push(format!("{key}|S|{}|{}|{}|{}|{}|{}|{}|{:.4}", sp.split_num, sp.pat_num, sp.prov_num, sp.clinic_num, sp.proc_num, sp.adj_num, sp.unearned_type, sp.split_amt));
        }
    }
    let expected: Vec<&str> = include_str!("fixtures/payment_init.txt").lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(got, expected);
}
