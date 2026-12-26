//! The Lists reports on cdtest, printed as the reference program prints 24.3's: report_lists <report> <option=value;...>.
use cd_core::report::ReportOutput;
use cd_core::{auth, open};
use cd_db::Settings;

fn dump(o: &ReportOutput) {
    println!("H {}", o.title);
    for t in &o.subtitles {
        println!("H {t}");
    }
    for t in &o.tables {
        let mut lines: Vec<&str> = t.title.split('\n').collect();
        let q = lines.pop().unwrap_or("");
        for h in lines {
            println!("QI {h}");
        }
        println!("Q {q}");
        println!("C {}", t.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>().join("|"));
        for r in &t.rows {
            println!("R {}", r.iter().map(|c| c.replace("\r\n", "~")).collect::<Vec<_>>().join("|"));
        }
        if let Some(tot) = &t.totals {
            println!("T {}", tot.join("|"));
        }
    }
    for f in &o.footer {
        println!("F {f}");
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts: std::collections::HashMap<String, String> =
        args.get(1).map(|x| x.split(';').filter(|k| !k.is_empty()).map(|kv| { let (k, v) = kv.split_once('=').unwrap(); (k.to_string(), v.to_string()) }).collect()).unwrap_or_default();
    let o = |k: &str| opts.get(k).cloned().unwrap_or_default();
    let idx = |k: &str| -> Option<Vec<usize>> { let v = o(k); if v.is_empty() || v == "all" { None } else { Some(v.split(',').map(|x| x.parse().unwrap()).collect()) } };
    let date = |k: &str| chrono::NaiveDate::parse_from_str(&o(k), "%Y-%m-%d").unwrap();
    // Clinics: clin=all (All checked), clin=n,m (rows selected), absent = the window's Load.
    let user = s.user.clone();
    let mut pick = match args[0].as_str() {
        "appts" => cd_core::clinics_reports::ClinicPick::load_no_all(&mut s.db, &user).unwrap(),
        "hidden" => cd_core::clinics_reports::ClinicPick::load_all_checked(&mut s.db, &user).unwrap(),
        _ => cd_core::clinics_reports::ClinicPick::load(&mut s.db, &user).unwrap(),
    };
    if let Some(c) = opts.get("clin") {
        if c == "all" {
            pick.all = true;
            if !pick.all_clears {
                pick.sel = (0..pick.items.len()).collect();
            }
        } else {
            pick.all = false;
            pick.sel = if c.is_empty() { vec![] } else { c.split(',').map(|x| x.parse().unwrap()).collect() };
        }
    }
    let r = match args[0].as_str() {
        "inscos" => s.rpt_ins_co(&o("carrier")),
        "rx" => s.rpt_prescriptions(o("by") != "drug", &o("text")),
        "discount" => s.rpt_discount_plans(&o("text")),
        "birthday" => s.rpt_birthdays(&o("from"), &o("to")),
        "proccodes" => {
            let (scheds, provs) = s.rpt_proc_codes_lists().unwrap();
            let p: usize = o("prov").parse().unwrap_or(0);
            let sched = scheds[o("sched").parse::<usize>().unwrap_or(0)].clone();
            let prov = if p == 0 { None } else { Some(provs[p - 1].clone()) };
            s.rpt_proc_codes(&sched, prov.as_ref(), o("cat") == "Y", o("blank") == "Y")
        }
        "newpat" => s.rpt_new_patients(&o("from"), &o("to"), idx("provs").as_deref(), o("addr") == "Y", o("prod") == "Y"),
        "active" => {
            let st: Option<Vec<i64>> = idx("status").map(|v| v.iter().map(|i| cd_core::report_lists::PATIENT_STATUSES[*i].0).collect());
            s.rpt_active_patients(date("start"), date("end"), idx("provs").as_deref(), idx("bill").as_deref(), st.as_deref(), &pick)
        }
        "appts" => {
            let ws = [o("wsr") == "Y", o("wsn") == "Y", o("wsa") == "Y", o("wse") == "Y"];
            s.rpt_appointments(&o("from"), &o("to"), idx("provs").as_deref(), o("created") == "Y", o("notes") == "Y", ws, &pick)
        }
        "broken" => {
            let by = match o("by").as_str() {
                "adj" => cd_core::report_lists::BrokenBy::Adjustments,
                "status" => cd_core::report_lists::BrokenBy::AptStatus,
                x => cd_core::report_lists::BrokenBy::Procs(x.parse().unwrap_or(1)),
            };
            let (_, _, types, _) = s.rpt_broken_defaults().unwrap();
            let adj: Vec<i64> = idx("adj").unwrap_or_default().iter().map(|i| types[*i].def_num).collect();
            s.rpt_broken(date("start"), date("end"), idx("provs").as_deref(), by, &adj, &pick)
        }
        "refanalysis" => s.rpt_referral_analysis(&o("from"), &o("to"), idx("provs").as_deref(), o("addr") == "Y", o("land") == "Y", o("new") == "Y"),
        "hidden" => s.rpt_hidden_splits(date("from"), date("to"), idx("provs").as_deref(), idx("types").as_deref(), &pick),
        x => panic!("{x}"),
    };
    match r {
        Ok(out) if std::env::var("RPT_LAYOUT").as_deref() == Ok("true") => {
            // The printed layout, as RptDailyRef prints 24.3's with RPT_LAYOUT.
            let wrap = s.db.pref("ReportsWrapColumns").unwrap().as_deref() == Some("1");
            match &out.layout {
                Some(l) => println!("{}", l.layout_dump(wrap)),
                None => println!("NOLAYOUT"),
            }
        }
        Ok(out) => dump(&out),
        Err(e) => println!("MSG {e}"),
    }
}
