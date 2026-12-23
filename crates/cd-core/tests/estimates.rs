//! Insurance estimates against the compiled 24.3 program's own results for the same cases on cdtest.
//!
//! Each fixture starts with the day the reference ran, and the estimates are made as of that day; the made-up
//! families' dates are fixed for it.
//!
//! fixtures/estimates_no_history.txt holds one line per estimate: the case (patient, code, tooth, status, units, the fee
//! schedule and fee charting chose) and what 24.3's Procedures.ComputeEstimates made of it without claim history.
//! The reference program is scripts/oracle in the test folder outside this project; regenerate the file with it
//! whenever the demo's insurance changes.
use cd_core::ins_hist::{hist_for_proc, ClaimProcHist, History};
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;
use std::collections::HashMap;

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

fn num(s: &str) -> f64 {
    s.parse().unwrap()
}

/// Adds the made-up families once per run: the tests share them and run at the same time.
fn setup(s: &mut Session) {
    static DONE: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    let mut done = DONE.lock().unwrap();
    if *done {
        return;
    }
    for sql in [include_str!("fixtures/estimate_scenarios.sql"), include_str!("fixtures/estimate_history.sql")] {
        for statement in sql.lines().filter(|l| !l.starts_with("--") && !l.trim().is_empty()) {
            s.db.execute(statement.trim_end_matches(';'), ()).unwrap();
        }
    }
    *done = true;
}

#[test]
fn estimates_without_history_match_the_original() {
    let mut s = session();
    setup(&mut s);
    compare(&mut s, include_str!("fixtures/estimates_no_history.txt"), 4000);
}

/// The made-up Scenario family (fixtures/estimate_scenarios.sql) has the setups the demo lacks: exclusions, waiting
/// periods, capitation, fixed-benefit and copay schedules, substitutions, do-not-bill overrides, each kind of
/// coordination of benefits, and a patient-level percentage.
#[test]
fn estimates_for_scenarios_match_the_original() {
    let mut s = session();
    setup(&mut s);
    compare(&mut s, include_str!("fixtures/estimates_scenarios.txt"), 3000);
}

/// Treatment plans: each group of lines is one patient's plan, estimated in order with the claim history and the
/// procedures before it (the loop list), as the Treatment Plan module does.
#[test]
fn treatment_plan_estimates_with_history_match_the_original() {
    let mut s = session();
    setup(&mut s);
    compare_plans(&mut s, include_str!("fixtures/estimates_plans.txt"), 2500);
}

fn compare(s: &mut Session, text: &str, at_least: usize) {
    compare_cases(s, text, at_least, false)
}

fn compare_plans(s: &mut Session, text: &str, at_least: usize) {
    compare_cases(s, text, at_least, true)
}

fn compare_cases(s: &mut Session, text: &str, at_least: usize, plans: bool) {
    // The cases in order, each with the estimates 24.3 made.
    // The first line is the day the reference ran: "# today 2026-12-23". Estimates are made as of that day.
    let first = text.lines().next().unwrap_or_default();
    let day = first.strip_prefix("# today ").expect("the fixture starts with its date");
    s.today_override = Some(chrono::NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").unwrap());
    let mut cases: Vec<(String, Vec<Vec<String>>)> = vec![];
    for line in text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        let (input, out) = line.split_once('|').unwrap();
        if cases.last().map(|c| c.0.as_str()) != Some(input) {
            cases.push((input.to_string(), vec![]));
        }
        if out != "none" {
            cases.last_mut().unwrap().1.push(out.split('|').map(str::to_string).collect());
        }
    }
    let mut datas = HashMap::new();
    let mut mismatches = vec![];
    let mut compared = 0;
    let today = s.today();
    // The plan being estimated: its group, claim procedures so far, history and loop list.
    let mut group = String::new();
    let mut plan_cps: Vec<ClaimProc> = vec![];
    let mut hist: Vec<ClaimProcHist> = vec![];
    let mut looped: Vec<ClaimProcHist> = vec![];
    for (k, (input, expected)) in cases.iter().enumerate() {
        let mut f: Vec<&str> = input.split(' ').collect();
        // In a plan the first word is the group and the procedure's number: g12#345.
        let (g, n) = if plans {
            let (g, n) = f.remove(0).split_once('#').unwrap();
            (g.to_string(), n.parse::<i64>().unwrap())
        } else {
            (String::new(), k as i64)
        };
        let (pat_num, code_num): (i64, i64) = (f[0].parse().unwrap(), f[1].parse().unwrap());
        let tooth = if f[2] == "-" { "" } else { f[2] };
        let (status, units): (i64, i32) = (f[3].parse().unwrap(), f[4].parse().unwrap());
        let (sched_expected, fee_expected): (i64, f64) = (f[5].parse().unwrap(), num(f[6]));
        if !datas.contains_key(&pat_num) {
            let d = s.ins_data(pat_num).unwrap();
            let cps = s.db.select::<ClaimProc>("WHERE PatNum = ? ORDER BY LineNumber", (pat_num,)).unwrap();
            datas.insert(pat_num, (d, cps));
        }
        let (data, cps) = datas.get(&pat_num).unwrap();
        let code = data.code(code_num);
        let mut p = Procedure {
            proc_num: 900_000_000 + n,
            pat_num,
            code_num,
            tooth_num: tooth.into(),
            proc_status: ProcStat(status),
            proc_date: today,
            prov_num: data.patient.pri_prov,
            unit_qty: units,
            base_units: code.base_units,
            ..Default::default()
        };
        let sched = s.fee_sched_for(data, p.prov_num);
        p.proc_fee = s.fee_amount0(data, code_num, sched, 0, p.prov_num).unwrap();
        if (sched, p.proc_fee) != (sched_expected, fee_expected) {
            mismatches.push(format!("{input}: fee schedule and fee {sched} {} (24.3: {sched_expected} {fee_expected})", p.proc_fee));
            if plans {
                break;
            }
            continue;
        }
        if plans && g != group {
            group = g;
            plan_cps = cps.clone();
            hist = s.hist_list(data, pat_num, today, -1).unwrap();
            looped.clear();
        }
        let mut list = if plans { std::mem::take(&mut plan_cps) } else { cps.clone() };
        if plans {
            s.compute_estimates(&p, &mut list, false, data, Some(History { hist: &hist, looped: &looped }), false).unwrap();
            looped.extend(hist_for_proc(&list, &p, p.code_num, data, today));
        } else {
            s.compute_estimates(&p, &mut list, true, data, None, false).unwrap();
        }
        let mine: Vec<ClaimProc> = list.iter().filter(|c| c.proc_num == p.proc_num).cloned().collect();
        if plans {
            plan_cps = list;
        }
        if mine.len() != expected.len() {
            mismatches.push(format!("{input}: {} estimates (24.3: {})", mine.len(), expected.len()));
            continue;
        }
        for e in expected {
            let (plan, sub): (i64, i64) = (e[0].parse().unwrap(), e[1].parse().unwrap());
            let Some(c) = mine.iter().find(|c| c.plan_num == plan && c.ins_sub_num == sub) else {
                mismatches.push(format!("{input}: no estimate for plan {plan}"));
                continue;
            };
            compared += 1;
            let got = [
                c.status.0.to_string(),
                fmt(c.copay_amt),
                c.percentage.to_string(),
                fmt(c.base_est),
                fmt(c.ins_est_total),
                fmt(c.ded_est),
                fmt(c.write_off_est),
                fmt(c.paid_other_ins),
                fmt(c.ins_pay_est),
                if c.no_bill_ins { "1".into() } else { "0".into() },
                c.estimate_note.clone(),
            ];
            let names = ["status", "copay", "percent", "base", "ins est", "ded est", "write-off est", "paid other", "ins pay est", "no bill", "note"];
            for (i, name) in names.iter().enumerate() {
                if got[i] != e[2 + i] {
                    mismatches.push(format!("{input} plan {plan}: {name} {} (24.3: {})", got[i], e[2 + i]));
                }
            }
        }
    }
    assert!(compared > at_least, "compared {compared}");
    assert!(mismatches.is_empty(), "{} differences, the first:\n{}", mismatches.len(), mismatches.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}

/// As the reference prints numbers: up to four decimals, no trailing zeros.
fn fmt(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}
