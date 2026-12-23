//! The Treatment Plan module's rows against the compiled 24.3 program's (scripts/oracle `tp`) for every patient on
//! cdtest, as of the day in the fixture's first line. Current plans are computed without saving.
use cd_core::treat_plan::{TpRowType, TpShow};
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;
use std::collections::BTreeMap;

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

fn fmt(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

#[test]
fn treatment_plan_rows_match_the_original() {
    let text = include_str!("fixtures/treat_plan_rows.txt");
    let mut s = session();
    let day = text.lines().next().unwrap().strip_prefix("# today ").unwrap();
    s.today_override = Some(chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap());
    let today = s.today();
    // Rows by patient and plan, in order.
    let mut expected: BTreeMap<(i64, i64), Vec<Vec<String>>> = BTreeMap::new();
    for line in text.lines().skip(1).filter(|l| !l.is_empty()) {
        let f: Vec<String> = line.split('|').map(str::to_string).collect();
        expected.entry((f[0].parse().unwrap(), f[1].parse().unwrap())).or_default().push(f);
    }
    let pats: Vec<i64> = expected.keys().map(|k| k.0).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let mut differences = vec![];
    let mut compared = 0;
    for pat in pats {
        let m = s.tp_module(pat).unwrap();
        for plan in m.plans.clone() {
            let rows = if plan.tp_status == TreatPlanStatus::Saved {
                s.saved_plan_rows(&m, &plan, TpShow::default())
            } else {
                let mut copy = plan.clone();
                copy.tp_status = TreatPlanStatus::Inactive;
                s.current_plan_rows(&m, &copy, today, TpShow::default()).unwrap()
            };
            let want = expected.get(&(pat, plan.treat_plan_num)).cloned().unwrap_or_default();
            if rows.len() != want.len() {
                differences.push(format!("patient {pat} plan {}: {} rows (24.3: {})", plan.treat_plan_num, rows.len(), want.len()));
                continue;
            }
            for (r, w) in rows.iter().zip(want.iter()) {
                compared += 1;
                let kind = match r.row_type {
                    TpRowType::Proc => "TpRow",
                    TpRowType::SubTotal => "SubTotal",
                    TpRowType::Total => "Total",
                };
                let got = [
                    kind.to_string(),
                    r.done.clone(),
                    r.priority.clone(),
                    r.tth.clone(),
                    r.surf.clone(),
                    r.code.clone(),
                    r.description.replace("\r\n", "\\n"),
                    fmt(r.fee),
                    fmt(r.pri_ins),
                    fmt(r.sec_ins),
                    fmt(r.discount),
                    fmt(r.pat),
                    fmt(r.fee_allowed),
                    fmt(r.tax_est),
                    r.appt.clone(),
                    r.prognosis.clone(),
                    r.dx.clone(),
                    format!("{:06X}", r.color),
                    if r.bold { "1".into() } else { "0".into() },
                ];
                let names = ["type", "done", "priority", "tooth", "surf", "code", "description", "fee", "pri ins", "sec ins", "discount", "pat", "allowed", "tax", "appt", "prognosis", "dx", "color", "bold"];
                for (i, n) in names.iter().enumerate() {
                    if got[i] != w[3 + i] {
                        differences.push(format!("patient {pat} plan {} {}: {n} {:?} (24.3: {:?})", plan.treat_plan_num, w[8], got[i], w[3 + i]));
                    }
                }
            }
        }
    }
    assert!(compared > 50, "compared {compared}");
    assert!(differences.is_empty(), "{} differences:\n{}", differences.len(), differences.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}
