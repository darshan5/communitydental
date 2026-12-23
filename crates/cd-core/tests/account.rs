//! The Account module's rows, balances and aging against the compiled 24.3 program's own results, for the made-up
//! Ledger family of fixtures/account_scenarios.sql (procedures, claims with payments and write-offs, payments with
//! splits, a transfer, a hidden prepayment, adjustments, statements and a payment plan). Regenerate the fixtures with
//! the reference program's `account` and `aging` modes after changing the family.
use cd_core::{auth, open, Session};
use cd_db::Settings;
use chrono::NaiveDate;

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

fn setup(s: &mut Session) {
    static DONE: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    let mut done = DONE.lock().unwrap();
    if *done {
        return;
    }
    for statement in include_str!("fixtures/account_scenarios.sql").lines().filter(|l| !l.starts_with("--") && !l.trim().is_empty()) {
        s.db.execute(statement.trim_end_matches(';'), ()).unwrap();
    }
    *done = true;
}

#[test]
fn account_rows_match_the_original() {
    let mut s = session();
    setup(&mut s);
    let expected: Vec<&str> = include_str!("fixtures/account_rows.txt").lines().filter(|l| !l.starts_with('#')).collect();
    let mut args: Vec<&str> = vec![];
    for l in &expected {
        let a = l.split('|').next().unwrap();
        if !args.contains(&a) {
            args.push(a);
        }
    }
    let mut got = vec![];
    for a in &args {
        let f: Vec<&str> = a.split(':').collect();
        let date = |i: usize| f.get(i).filter(|x| !x.is_empty()).map(|x| NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap());
        let data = s.account(f[0].parse().unwrap(), f[1] == "1", f[2] == "1", date(3), date(4)).unwrap();
        for r in &data.rows {
            let z = |n: i64| n.to_string();
            let cells = [
                r.date.clone(),
                r.patient.clone(),
                r.proc_code.clone(),
                r.tth.clone(),
                r.prov.clone(),
                r.description.replace("\r\n", "\\n"),
                r.charges.clone(),
                r.credits.clone(),
                r.balance.clone(),
                r.color.to_string(),
                z(r.pat_num),
                z(r.proc_num),
                z(r.adj_num),
                z(r.pay_num),
                z(r.claim_num),
                if r.claim_payment { "1".into() } else { "0".into() },
                z(r.statement_num),
                z(r.pay_plan_num),
                z(r.pay_plan_charge_num),
                r.procs_on_obj.clone(),
                r.adjusts_on_obj.clone(),
                r.payments_on_obj.clone(),
                r.clinic.clone(),
                r.signed.clone(),
                r.abbr_desc.clone(),
                r.invoice_num.clone(),
            ];
            got.push(format!("{a}|{}", cells.join("|")));
        }
        for p in &data.patients {
            got.push(format!("{a}|P|{}|{}|{}", p.name, cd_core::account::f2(p.balance), p.pat_num));
        }
    }
    // A claim's procedure list follows the order MariaDB returns rows of a query without ORDER BY, in 24.3 as here, so
    // it is compared as a set.
    let norm = |line: &str| -> String {
        let mut f: Vec<String> = line.split('|').map(str::to_string).collect();
        if f.len() > 20 && f[3] == "Claim" {
            let mut nums: Vec<&str> = f[20].split(',').collect();
            nums.sort();
            f[20] = nums.join(",");
        }
        f.join("|")
    };
    for (i, (g, e)) in got.iter().zip(&expected).enumerate() {
        assert_eq!(norm(g), norm(e), "line {i}");
    }
    assert_eq!(got.len(), expected.len());
}

#[test]
fn aging_matches_the_original() {
    let mut s = session();
    setup(&mut s);
    for line in include_str!("fixtures/account_aging.txt").lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('|').collect();
        let date = NaiveDate::parse_from_str(f[0], "%Y-%m-%d").unwrap();
        let sql = s.aging_query(date, f[1].parse().unwrap()).unwrap();
        let row = s.db.rows(&sql, ()).unwrap().remove(0);
        for i in 1..8 {
            let want: f64 = f[i + 1].parse().unwrap();
            assert!((row[i].as_f64() - want).abs() < 0.0005, "{line}: column {i} is {}", row[i].as_f64());
        }
    }
}
