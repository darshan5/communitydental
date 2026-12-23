//! The adjustment window's procedure picker (FormProcSelect) and procedure breakdown (FillProcedure), compared with
//! the compiled 24.3 program's output for the Ledger family of fixtures/account_scenarios.sql. Needs `cdtest` on
//! 127.0.0.1:3306. Saving, editing and deleting were compared table by table with the reference program's adjnew,
//! adjedit and adjdel modes.
use cd_core::account_entries::CreditCalc;
use cd_core::{auth, open, Session};
use cd_db::Settings;

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

fn setup(s: &mut Session) {
    for statement in include_str!("fixtures/account_scenarios.sql").lines().filter(|l| !l.starts_with("--") && !l.trim().is_empty()) {
        s.db.execute(statement.trim_end_matches(';'), ()).unwrap();
    }
}

#[test]
fn picker_and_breakdown_match_the_original() {
    let mut s = session();
    setup(&mut s);
    let mut got = vec![];
    for p in [9021, 9022, 9023] {
        for (n, calc) in [CreditCalc::IncludeAll, CreditCalc::AllocatedOnly, CreditCalc::ExcludeAll].into_iter().enumerate() {
            for r in s.proc_picker(p, Some(calc)).unwrap().rows {
                got.push(format!("{p}:{n}|{}|{}", r.proc.proc_num, r.cells.join("|")));
            }
        }
    }
    let expected: Vec<&str> = include_str!("fixtures/adjust_picker.txt").lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(got, expected);
    let mut got = vec![];
    for (proc, adj, cur) in [(991001, 0, 25.0), (991002, 9901, 0.0), (991003, 0, -12.5), (991004, 0, 25.0), (991005, 0, 0.0), (991006, 0, -12.5), (991007, 0, 25.0)] {
        let i = s.adjust_proc_info(proc, adj, cur).unwrap();
        got.push(format!("{proc}:{adj}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}", i.proc_date, i.prov, i.tooth, i.descript, i.fee, i.writeoff, i.ins_paid, i.ins_est, i.adj, i.pat_paid, i.adj_cur, i.remaining));
    }
    let expected: Vec<&str> = include_str!("fixtures/adjust_info.txt").lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(got, expected);
}
