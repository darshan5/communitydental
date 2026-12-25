//! Patients - Raw, Referrals - Raw and Patient Notes, mode for mode as D:\Code\test\opendental\scripts\oracle\RptRawRef.cs
//! (cdtest only), with the same output.
//!   pat <scriptfile> | ref <scriptfile> | notes <phrasefile>
//! Script lines: sel i,j | refsel i,j | types v,w | add field|cond|text | addl field|cond|i,j | del i,j | run
use cd_core::report_raw::{self, FilterValue, PatientsRaw, ReferralsRaw};
use cd_core::user_query::FillOptions;
use cd_core::{auth, open, Session};
use cd_db::Settings;

fn ints(s: &str) -> Vec<usize> {
    s.split(',').filter(|x| !x.trim().is_empty()).map(|x| x.trim().parse().unwrap()).collect()
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let today = s.today();
    match a[0].as_str() {
        "pat" => {
            let mut p = s.patients_raw_new().unwrap();
            for line in std::fs::read_to_string(&a[1]).unwrap().lines() {
                let line = line.trim_end_matches('\r');
                if line.trim().is_empty() {
                    continue;
                }
                let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
                match cmd {
                    "sel" => p.set_selected(ints(arg), p.ref_selected.clone(), p.ref_types.clone()),
                    "refsel" => p.set_selected(p.pat_selected.clone(), ints(arg), p.ref_types.clone()),
                    "types" => p.set_selected(p.pat_selected.clone(), p.ref_selected.clone(), ints(arg).into_iter().map(|x| x as i64).collect()),
                    "add" | "addl" => {
                        let parts: Vec<&str> = arg.split('|').collect();
                        let v = if cmd == "add" { FilterValue::Text(parts[2].into()) } else { FilterValue::Items(ints(parts[2])) };
                        if let Err(e) = p.add_filter(parts[0], parts[1].parse().unwrap(), &v, today) {
                            println!("{cmd} MSG {e}");
                        }
                    }
                    "del" => p.delete_filters(&ints(arg)),
                    "run" => {
                        run_new(&mut s, &p);
                        continue;
                    }
                    _ => {}
                }
                println!("{cmd} SQL {}", p.sql);
                println!("{cmd} PRE {}", p.prereq.join(" || "));
            }
        }
        "ref" => {
            let mut r: ReferralsRaw = s.referrals_raw_new().unwrap();
            for line in std::fs::read_to_string(&a[1]).unwrap().lines() {
                let line = line.trim_end_matches('\r');
                if line.trim().is_empty() {
                    continue;
                }
                let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
                match cmd {
                    "sel" => r.set_selected(ints(arg)),
                    "add" | "addl" => {
                        let parts: Vec<&str> = arg.split('|').collect();
                        let v = if cmd == "add" { FilterValue::Text(parts[2].into()) } else { FilterValue::Items(ints(parts[2])) };
                        r.add_filter(parts[0], parts[1].parse().unwrap(), &v);
                    }
                    "del" => r.delete_filters(&ints(arg)),
                    "run" => {
                        run_old(&mut s, &r.sql);
                        continue;
                    }
                    _ => {}
                }
                println!("{cmd} SQL {}", r.sql);
                println!("{cmd} PRE {}", r.prereq.join(" || "));
            }
        }
        "notes" => {
            let sql = report_raw::patient_notes_sql(&std::fs::read_to_string(&a[1]).unwrap());
            println!("notes SQL {sql}");
            run_old(&mut s, &sql);
        }
        _ => {}
    }
}

/// Patients - Raw's OK: the User Query window with the SQL, human-readable.
fn run_new(s: &mut Session, p: &PatientsRaw) {
    println!("RUN");
    match s.user_query_run(&p.sql, true) {
        Err(e) => println!("ERR {}", e.0),
        Ok(r) => {
            let mut lk = s.user_query_lookups().unwrap();
            let o = FillOptions { raw: false, numbered: false, align: Default::default(), display_field_category: p.sql.to_lowercase().contains("displayfield") };
            let g = s.user_query_fill(&r, &mut lk, &o, &p.sql).unwrap();
            println!("COLS {}", g.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>().join("|"));
            for r in &g.rows {
                println!("ROW {}", r.cells.join("\t"));
            }
        }
    }
}

/// The older query window: SubmitQuery fills it (logged with the blank text box).
fn run_old(s: &mut Session, sql: &str) {
    println!("RUN");
    match s.old_query_run(sql) {
        Err(e) => println!("ERR {}", e.0),
        Ok(r) => {
            let mut lk = s.user_query_lookups().unwrap();
            let g = s.old_query_fill(&r, &mut lk, true, sql, "").unwrap();
            println!("COLS {}", g.columns.join("|"));
            for row in &g.rows {
                println!("ROW {}", row.join("\t"));
            }
        }
    }
}
