//! Billing and task filters with clinics on, step for step as the reference program ClinicsBillRef:
//!   filters <cur> <all|csv> | create <cur> <all|csv> <Y/N> <spec> | save <cur> <csv> <spec> | list <csv|none>
//!   | tasks <cur> <user> <clinics csv|-> <regions csv|->
use cd_core::billing::FilingChoice;
use cd_core::tasks::TaskTab;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let user = if a[0] == "tasks" { a[2].clone() } else { "admin".into() };
    let mut s = auth::log_on(open(&settings).unwrap(), &user, "").map_err(|e| e.1).unwrap();
    let cur: i64 = a.get(1).and_then(|x| x.parse().ok()).unwrap_or(0);
    cd_core::clinics::set_current_both(cur);
    let opened = |s: &mut cd_core::Session, clinics: &str| {
        let (mut o, mut lists) = s.billing_options_open().unwrap();
        if clinics == "all" {
            s.billing_clinics_set(&mut o, &mut lists, &[], true).unwrap();
        } else {
            let v: Vec<i64> = clinics.split(',').map(|x| x.parse().unwrap()).collect();
            s.billing_clinics_set(&mut o, &mut lists, &v, false).unwrap();
        }
        (o, lists)
    };
    let apply = |o: &mut cd_core::billing::BillingOptions, lists: &cd_core::billing::BillingLists, spec: &str| {
        if spec.is_empty() {
            return;
        }
        let yn = |v: &str| v == "Y";
        let idx = |v: &str| v.trim_start_matches("idx:").trim_start_matches("sel:").split(',').map(|x| x.parse::<usize>().unwrap()).collect::<Vec<_>>();
        for kv in spec.split(';') {
            let (k, v) = kv.split_once('=').unwrap();
            let v = v.replace('~', "\r\n");
            match k {
                "textLastStatement" => o.last_statement = v,
                "checkIncludeChanged" => o.include_changed = yn(&v),
                "listBillType" => {
                    let i = idx(&v);
                    o.bill_types = if i.contains(&0) { vec![] } else { i.iter().map(|x| lists.bill_types[x - 1].def_num).collect() };
                }
                "comboInsFilingCodes" => {
                    let i = idx(&v);
                    o.filing_codes = if i.contains(&0) { FilingChoice::None } else if i.contains(&1) { FilingChoice::All } else { FilingChoice::Some(i.iter().map(|x| lists.filing_codes[x - 2].0).collect()) };
                }
                "comboAge" => o.age = idx(&v)[0],
                "checkBadAddress" => o.bad_address = yn(&v),
                "checkExcludeInactive" => o.exclude_inactive = yn(&v),
                "checkShowNegative" => o.show_negative = yn(&v),
                "checkExcludeInsPending" => o.exclude_ins_pending = yn(&v),
                "textDaysInsPendingExclude" => o.days_ins_pending = v,
                "checkExcludeIfProcs" => o.exclude_if_procs = yn(&v),
                "textExcludeLessThan" => o.exclude_less_than = v,
                "checkIgnoreInPerson" => o.ignore_in_person = yn(&v),
                "checkBoxBillShowTransSinceZero" => o.show_since_zero = yn(&v),
                "textDateStart" => o.date_start = v,
                "textDateEnd" => o.date_end = v,
                "checkIntermingled" => o.intermingled = yn(&v),
                "checkSinglePatient" => o.single_patient = yn(&v),
                "checkSuperFam" => o.super_fam = yn(&v),
                "textNote" => o.note = v,
                x => panic!("unknown box {x}"),
            }
        }
    };
    let print = |o: &cd_core::billing::BillingOptions, lists: &cd_core::billing::BillingLists| {
        println!("clinics={} all={}", o.clinics.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","), if o.all_clinics { "True" } else { "False" });
        let c = |b: bool| if b { "Y" } else { "N" };
        println!("checkIncludeChanged={}", c(o.include_changed));
        println!("checkBadAddress={}", c(o.bad_address));
        println!("checkExcludeInactive={}", c(o.exclude_inactive));
        println!("checkShowNegative={}", c(o.show_negative));
        println!("checkExcludeInsPending={}", c(o.exclude_ins_pending));
        println!("checkExcludeIfProcs={}", c(o.exclude_if_procs));
        println!("checkIgnoreInPerson={}", c(o.ignore_in_person));
        println!("checkBoxBillShowTransSinceZero={}", c(o.show_since_zero));
        println!("checkIntermingled={}", c(o.intermingled));
        println!("checkSinglePatient={}", c(o.single_patient));
        println!("textExcludeLessThan={}", o.exclude_less_than);
        println!("textNote={}", o.note.replace("\r\n", "~"));
        println!("textDateStart={}", o.date_start);
        println!("textDateEnd={}", o.date_end);
        println!("days={}", o.days_ins_pending);
        println!("age={}", o.age);
        println!("billtypes={}", o.bill_types.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        println!(
            "codes={}",
            match &o.filing_codes {
                FilingChoice::None => "None".to_string(),
                FilingChoice::All => "All".into(),
                FilingChoice::Some(v) => v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","),
            }
        );
        for d in &lists.dunnings {
            println!("dunning {}|{}|{}", d.dunning_num, d.clinic_num, d.dun_message);
        }
    };
    match a[0].as_str() {
        "filters" => {
            let (o, lists) = opened(&mut s, &a[2]);
            print(&o, &lists);
        }
        "create" => {
            let (mut o, mut lists) = opened(&mut s, &a[2]);
            apply(&mut o, &lists, a.get(4).map_or("", |x| x.as_str()));
            o.use_clinic_defaults = a[3] == "Y";
            match s.billing_create_clinics(&mut o, &mut lists) {
                Ok(r) => {
                    if r.count > 0 {
                        println!("CREATED {}", r.count);
                    } else if r.message.is_none() {
                        println!("CREATED 0");
                    }
                    if let Some(m) = r.message {
                        println!("MSG {}", m.replace("\r\n", "~"));
                    }
                }
                Err(e) => println!("ERROR {e}"),
            }
            print(&o, &lists);
        }
        "save" => {
            let (mut o, lists) = opened(&mut s, &a[2]);
            apply(&mut o, &lists, a.get(3).map_or("", |x| x.as_str()));
            s.billing_save_defaults(&o).unwrap();
            println!("SAVED");
        }
        "list" => {
            let nums: Vec<i64> = if a[1] == "none" { vec![] } else { a[1].split(',').map(|x| x.parse().unwrap()).collect() };
            cd_core::clinics::set_current_both(0);
            for r in s.billing_list_clinics(false, false, "", "", &nums).unwrap() {
                println!("{}", r.cells.join("|"));
            }
        }
        "tasks" => {
            let parse = |x: &str| -> Vec<i64> { if x == "-" { vec![] } else { x.split(',').map(|v| v.parse().unwrap()).collect() } };
            let f = cd_core::clinics_billing::TaskFilter { clinics: parse(&a[3]), regions: parse(&a[4]), date_start: None, date_end: None, pat_num: 0 };
            let mut v = s.tasks_open().unwrap();
            s.tasks_tab(&mut v, TaskTab::Main).unwrap();
            v.filter = f.clone();
            s.tasks_refresh(&mut v, true).unwrap();
            let mains: Vec<cd_model::TaskList> = v.lists.iter().map(|l| l.list.clone()).collect();
            for l in &v.lists {
                println!("L|main|{}|{}", l.list.task_list_num, l.new_count);
            }
            s.tasks_tab(&mut v, TaskTab::ForUser).unwrap();
            for l in &v.lists {
                println!("L|user|{}|{}", l.list.task_list_num, l.new_count);
            }
            s.tasks_tab(&mut v, TaskTab::Main).unwrap();
            v.filter = f.clone();
            s.tasks_refresh(&mut v, true).unwrap();
            for t in &v.tasks {
                println!("T|main|{}", t.task.task_num);
            }
            s.tasks_tab(&mut v, TaskTab::UserNew).unwrap();
            v.filter = f.clone();
            s.tasks_refresh(&mut v, true).unwrap();
            for t in &v.tasks {
                println!("T|new|{}", t.task.task_num);
            }
            for m in mains {
                s.tasks_tab(&mut v, TaskTab::Main).unwrap();
                s.tasks_open_list(&mut v, m.clone()).unwrap();
                v.filter = f.clone();
                s.tasks_refresh(&mut v, true).unwrap();
                for l in &v.lists {
                    println!("L|child{}|{}|{}", m.task_list_num, l.list.task_list_num, l.new_count);
                }
                for t in &v.tasks {
                    println!("T|child{}|{}", m.task_list_num, t.task.task_num);
                }
            }
        }
        x => println!("unknown mode {x}"),
    }
}
