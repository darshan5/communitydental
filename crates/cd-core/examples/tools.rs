//! The Tools-menu charges and the audit trail, printed as ToolsRef prints 24.3's (scripts/oracle/ToolsRef.cs).
//!   dates <run yyyy-MM-ddTHH:mm:ss> <cycleDay> start|stop|freq ...
//!   isdate <cycleDay> start|freq|possible|existing ...
//!   log <perm> <old num|freq|start|stop|amt|note|enabled|pat> [new ...]
//!   run <yyyy-MM-ddTHH:mm:ss> Y|N
//!   finance key=val ...      late key=val ...
//!   audit from to perm pat user source rows      auditlists
//! The session is made directly (no log-on entry is written).
use cd_core::repeat_charges::RepeatResult;
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;
use chrono::{NaiveDate, NaiveDateTime};

fn d(s: &str) -> NaiveDate {
    if s == "-" {
        return table::MIN_DATE;
    }
    NaiveDate::parse_from_str(&s[..10.min(s.len())], "%Y-%m-%d").unwrap()
}

fn rc(spec: &str) -> RepeatCharge {
    let p: Vec<&str> = spec.split('|').collect();
    RepeatCharge { date_start: d(p[0]), date_stop: d(p[1]), frequency: EnumRepeatChargeFrequency(p[2].parse().unwrap()), ..Default::default() }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let use_day = s.db.pref("BillingUseBillingCycleDay").unwrap().as_deref() == Some("1");
    match a[0].as_str() {
        "dates" => {
            let run = NaiveDateTime::parse_from_str(&a[1], "%Y-%m-%dT%H:%M:%S").unwrap();
            let day: i32 = a[2].parse().unwrap();
            for x in &a[3..] {
                let v = Session::rc_billing_dates(&rc(x), run, day, use_day).unwrap();
                println!("{x}={}", v.iter().map(|d| d.format("%Y-%m-%d").to_string()).collect::<Vec<_>>().join(","));
            }
        }
        "isdate" => {
            let day: i32 = a[1].parse().unwrap();
            for x in &a[2..] {
                let p: Vec<&str> = x.split('|').collect();
                let c = rc(&format!("{}|-|{}", p[0], p[1]));
                let r = Session::rc_is_repeat_date(&c, d(p[2]), d(p[3]), use_day, day);
                println!("{x}={}", if r { "Y" } else { "N" });
            }
        }
        "log" => {
            let mk = |x: &str| {
                let p: Vec<&str> = x.split('|').collect();
                RepeatCharge {
                    repeat_charge_num: p[0].parse().unwrap(),
                    frequency: EnumRepeatChargeFrequency(p[1].parse().unwrap()),
                    date_start: d(p[2]),
                    date_stop: d(p[3]),
                    charge_amt: p[4].parse().unwrap(),
                    note: p[5].replace('_', " "),
                    is_enabled: p[6] == "Y",
                    pat_num: p[7].parse().unwrap(),
                    ..Default::default()
                }
            };
            let perm = match a[1].as_str() {
                "RepeatChargeCreate" => EnumPermType::RepeatChargeCreate,
                "RepeatChargeUpdate" => EnumPermType::RepeatChargeUpdate,
                _ => EnumPermType::RepeatChargeDelete,
            };
            let old = mk(&a[2]);
            let new = a.get(3).map(|x| mk(x));
            s.repeat_charge_log(&old, perm, new.as_ref()).unwrap();
        }
        "run" => {
            let run = NaiveDateTime::parse_from_str(&a[1], "%Y-%m-%dT%H:%M:%S").unwrap();
            let r: RepeatResult = match s.repeat_charges_run(run, a[2] == "Y") {
                Ok(r) => r,
                Err(e) => {
                    println!("refused={}", e.0);
                    return;
                }
            };
            println!("procs={} claims={}", r.procedures_added, r.claims_added);
            println!("error={}", r.error.replace('\r', "\\r").replace('\n', "\\n"));
        }
        "finance" => {
            let mut f = s.finance_open_no_aging().unwrap();
            f.bill_types_sel = vec![false; f.bill_types.len()];
            for x in &a[1..] {
                let (k, v) = x.split_once('=').unwrap();
                let v = v.replace('_', " ");
                match k {
                    "types" => {
                        for t in v.split(',') {
                            let i = f.bill_types.iter().position(|d| d.def_num == t.parse::<i64>().unwrap()).unwrap();
                            f.bill_types_sel[i] = true;
                        }
                    }
                    "billing" => f.finance = v != "Y",
                    "age" => f.age = v.parse().unwrap(),
                    "compound" => f.compound = v == "Y",
                    "prov" => {
                        f.specific_prov = true;
                        f.prov_sel = v.parse().unwrap();
                    }
                    "inactive" => f.exclude_inactive = v == "Y",
                    "badaddr" => f.bad_address = v == "Y",
                    "inspending" => f.exclude_ins_pending = v == "Y",
                    "textDate" => f.date = v,
                    "textAPR" => f.apr = v,
                    "textAtLeast" => f.at_least = v,
                    "textOver" => f.over = v,
                    "textBillingCharge" => f.billing_charge = v,
                    "textExcludeLessThan" => f.exclude_less_than = v,
                    "textExcludeNotBilledSince" => f.exclude_not_billed_since = v,
                    "textDaysInsPendingExclude" => f.days_ins_pending = v,
                    _ => panic!("{k}"),
                }
            }
            let (list, added) = s.finance_add(&f).unwrap();
            println!("list={}", list.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
            println!("added={added}");
        }
        "late" => {
            let mut f = s.late_open_no_aging().unwrap();
            f.bill_types_sel = vec![false; f.bill_types.len()];
            for x in &a[1..] {
                let (k, v) = x.split_once('=').unwrap();
                let v = v.to_string();
                match k {
                    "types" => {
                        for t in v.split(',') {
                            if let Some(i) = f.bill_types.iter().position(|d| d.def_num == t.parse::<i64>().unwrap()) {
                                f.bill_types_sel[i] = true;
                            }
                        }
                    }
                    "notil" => f.exclude_no_til = v == "Y",
                    "existing" => f.exclude_existing = v == "Y",
                    "prov" => {
                        f.specific_prov = true;
                        f.prov_sel = v.parse().unwrap();
                    }
                    "textDateNewCharges" => f.date_new = v,
                    "textExcludeLessThan" => f.exclude_less_than = v,
                    "textChargePercent" => f.percent = v,
                    "textMinCharge" => f.min_charge = v,
                    "textMaxCharge" => f.max_charge = v,
                    "textDateRangeEnd" => f.range_end = v,
                    "textDateRangeStart" => f.range_start = v,
                    _ => panic!("{k}"),
                }
            }
            if let Err(e) = s.late_check(&mut f) {
                eprintln!("{}", e.0);
                return;
            }
            let (n, made) = s.late_add(&f).unwrap();
            println!("statements={n}");
            println!("made={}", made.len());
        }
        "undofin" => {
            let (n, sk) = s.finance_undo_rows(d(&a[1]), a[2] != "Y").unwrap();
            println!("deleted={} skipped={}", n.len(), sk.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        "undolate" => {
            let (n, sk) = s.late_undo_rows(d(&a[1])).unwrap();
            println!("deleted={n} skipped={}", sk.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        "audit" => {
            let from = NaiveDate::parse_from_str(&a[1], "%Y-%m-%d").unwrap();
            let to = NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap();
            let f = cd_core::audit_trail::AuditFilter {
                date_from: cd_core::format::short_date(from),
                date_to: cd_core::format::short_date(to),
                edited_from: String::new(),
                edited_to: String::new(),
                perm: a[3].parse().unwrap(),
                pat_num: a[4].parse().unwrap(),
                user_num: a[5].parse().unwrap(),
                log_source: a[6].parse().unwrap(),
                rows: a[7].clone(),
            };
            for r in s.audit_rows(&f).unwrap() {
                let mut c = r.cells.clone();
                c[6] = c[6].replace('\r', "\\r").replace('\n', "\\n");
                c.push(if r.red { "RED".into() } else { String::new() });
                println!("{}", c.join("\t"));
            }
        }
        "auditlists" => {
            println!("P|None");
            for (t, _) in cd_core::audit_trail::audit_perms().into_iter().skip(1) {
                println!("P|{t}");
            }
            for (_, t) in cd_core::audit_trail::LOG_SOURCES {
                println!("S|{t}");
            }
        }
        _ => panic!("mode"),
    }
}
