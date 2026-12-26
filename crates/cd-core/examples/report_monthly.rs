//! The Monthly reports on cdtest, printed as the reference program (RptMonthlyRef) prints 24.3's report window:
//! `report_monthly <report> <name=value;...>`.
use cd_core::report::ReportOutput;
use cd_core::report_monthly::*;
use cd_core::{auth, open};
use cd_db::Settings;
use std::collections::HashMap;

fn dump(o: &ReportOutput) {
    println!("TITLE {}", o.title);
    for s in &o.subtitles {
        println!("SUB {s}");
    }
    let one = |s: &str| s.replace("\r\n", " ").replace('\n', " ");
    for t in &o.tables {
        println!("TABLE {}", t.title);
        println!("COLS {}", t.columns.iter().map(|c| one(&c.heading)).collect::<Vec<_>>().join(" | "));
        for r in &t.rows {
            println!("ROW {}", r.iter().map(|c| one(c)).collect::<Vec<_>>().join(" | "));
        }
        if let Some(tot) = &t.totals {
            println!("TOT {}", tot.join(" | "));
        }
    }
    for f in &o.footer {
        println!("FOOT {f}");
    }
}

fn nums(v: &str) -> Option<Vec<i64>> {
    if v == "all" {
        None
    } else {
        Some(v.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect())
    }
}

fn d(v: &str) -> chrono::NaiveDate {
    cd_core::format::parse_short_date(v).unwrap()
}

/// clin=all, or clin=n,m: the clinic numbers picked in a ComboBoxClinicPicker.
fn combo(c: &mut cd_core::clinics_reports::ClinicCombo, v: Option<&String>) {
    let Some(v) = v else { return };
    if v == "all" {
        c.select_all();
    } else {
        let nums: Vec<i64> = v.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
        c.sel = c.clinics.iter().enumerate().filter(|(_, x)| nums.contains(&x.clinic_num)).map(|(i, _)| i).collect();
    }
}

/// clin=all, or the listClin rows picked (ClinicPick).
fn pick(c: &mut cd_core::clinics_reports::ClinicPick, v: Option<&String>) {
    let Some(v) = v else { return };
    if v == "all" {
        c.set_all(true);
    } else {
        c.all = false;
        c.sel = v.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let report = args[0].as_str();
    let kv: HashMap<String, String> = args
        .get(1)
        .map(|x| x.split(';').filter(|p| !p.is_empty()).map(|p| { let (k, v) = p.split_once('=').unwrap(); (k.to_string(), v.to_string()) }).collect())
        .unwrap_or_default();
    let b = |k: &str| kv.get(k).is_some_and(|v| v == "Y");
    let t = |k: &str, d: &str| kv.get(k).cloned().unwrap_or_else(|| d.to_string());
    let r = match report {
        "aging" => {
            let mut o = s.rpt_aging_defaults().unwrap();
            if let Some(d) = kv.get("date") {
                o.date = d.clone();
            }
            o.wo_aged = b("wo");
            o.has_date_last_pay = b("lastpay");
            o.group_by_fam = !b("bypat");
            o.only_neg = b("onlyneg");
            o.include_neg = b("neg") || o.only_neg;
            o.exclude_inactive = b("inactive");
            o.bad_address = b("badaddr");
            o.exclude_archive = b("archive");
            o.only_ins_no_bal = b("onlyinsnobal");
            o.include_ins_no_bal = b("insnobal") || o.only_ins_no_bal;
            o.exclude_income_transfers = b("noxfer");
            o.bill_types = nums(&t("bill", "all"));
            o.provs = nums(&t("prov", "all"));
            o.age = t("age", "0").parse().unwrap();
            // clin=all, or the list rows picked (as the window's listClin).
            if let Some(v) = kv.get("clin") {
                if v == "all" {
                    o.clinics.all = true;
                } else {
                    o.clinics.all = false;
                    o.clinics.sel = v.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                }
            }
            s.rpt_aging(&o)
        }
        "insaging" => {
            let mut o = s.rpt_ins_aging_defaults().unwrap();
            if let Some(d) = kv.get("date") {
                o.date = d.clone();
            }
            o.group_by_fam = !b("bypat");
            o.bill_types = nums(&t("bill", "all"));
            o.provs = nums(&t("prov", "all"));
            o.age = t("age", "0").parse().unwrap();
            o.detailed = b("detail");
            o.carrier = t("carrier", "");
            o.group_name = t("group", "");
            if let Some(v) = kv.get("clin") {
                if v == "all" {
                    o.clinics.all = true;
                } else {
                    o.clinics.all = false;
                    o.clinics.sel = v.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                }
            }
            s.rpt_ins_aging(&o)
        }
        "capitation" => {
            let mut o = s.rpt_capitation_defaults();
            if let Some(v) = kv.get("from") { o.date_start = v.clone(); }
            if let Some(v) = kv.get("to") { o.date_end = v.clone(); }
            o.carrier = t("carrier", "");
            s.rpt_capitation(&o)
        }
        "finance" => {
            let mut o = s.rpt_finance_charge_defaults().unwrap();
            if let Some(v) = kv.get("from") { o.date_from = v.clone(); }
            if let Some(v) = kv.get("to") { o.date_to = v.clone(); }
            o.provs = nums(&t("prov", "all"));
            o.bill_types = nums(&t("bill", "all"));
            s.rpt_finance_charge(&o)
        }
        "insoverpaid" => {
            let mut o = s.rpt_ins_overpaid_defaults();
            if let Some(v) = kv.get("from") { o.date_start = d(v); }
            if let Some(v) = kv.get("to") { o.date_end = d(v); }
            if let Some(v) = kv.get("byproc") { o.group_by_proc = v == "Y"; }
            pick(&mut o.clinics, kv.get("clin"));
            s.rpt_ins_overpaid(&o)
        }
        "ppo" => {
            let mut o = s.rpt_ppo_defaults().unwrap();
            if let Some(v) = kv.get("from") { o.date1 = d(v); }
            if let Some(v) = kv.get("to") { o.date2 = d(v); }
            o.individual = !b("group");
            o.carrier = t("carrier", "");
            if let Some(v) = kv.get("wo") { o.writeoff = v.parse().unwrap(); }
            s.rpt_ppo_writeoffs(&o)
        }
        "claimsnotsent" => {
            let mut o = s.rpt_claims_not_sent_defaults();
            if let Some(v) = kv.get("from") { o.date_from = d(v); }
            if let Some(v) = kv.get("to") { o.date_to = d(v); }
            if let Some(v) = kv.get("filter") { o.filter = v.parse().unwrap(); }
            combo(&mut o.clinics, kv.get("clin"));
            s.rpt_claims_not_sent(&o)
        }
        "procnotbilled" => {
            let mut o = s.rpt_proc_not_billed_defaults();
            if let Some(v) = kv.get("from") { o.date_from = d(v); }
            if let Some(v) = kv.get("to") { o.date_to = d(v); }
            if let Some(v) = kv.get("before") { o.before_ins = v.parse().unwrap(); }
            o.include_medical = b("med");
            o.show_in_process = b("inproc");
            o.proc_codes = t("codes", "");
            o.only_codes = b("only");
            o.exclude_codes = b("exclude");
            combo(&mut o.clinics, kv.get("clin"));
            s.rpt_proc_not_billed(&o)
        }
        "payplans" => {
            let mut o = s.rpt_pay_plans_defaults();
            if let Some(v) = kv.get("from") { o.date_start = d(v); }
            if let Some(v) = kv.get("to") { o.date_end = d(v); }
            if kv.contains_key("norange") { o.has_date_range = false; }
            o.provs = nums(&t("prov", "all"));
            if let Some(v) = kv.get("type") { o.display = v.parse().unwrap(); }
            if kv.contains_key("showclosed") { o.hide_complete = false; }
            o.show_family_balance = b("fam");
            if let Some(v) = kv.get("clin") {
                if v == "all" {
                    o.clinics.set_all(true);
                } else {
                    o.clinics.all = false;
                    o.clinics.sel = v.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                }
            }
            s.rpt_pay_plans(&o)
        }
        "presprod" | "presstats" => {
            let stats = report == "presstats";
            let mut o = s.rpt_presented_defaults(stats);
            if let Some(v) = kv.get("from") { o.date1 = d(v); }
            if let Some(v) = kv.get("to") { o.date2 = d(v); }
            o.users = nums(&t("users", "all"));
            o.first_presented = !b("last");
            o.presenter = !b("entry");
            o.detailed_or_gross = !b("alt");
            pick(&mut o.clinics, kv.get("clin"));
            if stats { s.rpt_presented_statistics(&o) } else { s.rpt_presented_production(&o) }
        }
        "procoverpaid" | "dpp" => {
            let mut o = if report == "dpp" { s.rpt_dpp_defaults() } else { s.rpt_proc_overpaid_defaults() };
            if let Some(v) = kv.get("from") { o.date_from = d(v); }
            if let Some(v) = kv.get("to") { o.date_to = d(v); }
            o.provs = nums(&t("prov", "all"));
            o.only_ins_or_wo = b("onlyins");
            if let Some(v) = kv.get("pat") { o.pat_num = v.parse().unwrap(); }
            combo(&mut o.clinics, kv.get("clin"));
            if report == "dpp" { s.rpt_dpp_overcharged(&o) } else { s.rpt_proc_overpaid(&o) }
        }
        "receivables" => {
            let mut o = s.rpt_receivables_defaults();
            if let Some(v) = kv.get("date") { o.date = d(v); }
            o.provs = nums(&t("prov", "all"));
            o.writeoff_pay = !b("procdate");
            s.rpt_receivables(&o)
        }
        "unearned" => {
            let kind = match t("tab", "alloc").as_str() {
                "alloc" => UnearnedKind::Allocation,
                "net" => UnearnedKind::Net,
                "line" => UnearnedKind::LineItem,
                _ => UnearnedKind::Accounts,
            };
            let mut o = s.rpt_unearned_defaults(kind).unwrap();
            if let Some(v) = kv.get("from") { o.date_from = d(v); }
            if let Some(v) = kv.get("to") { o.date_to = d(v); }
            o.provs = nums(&t("prov", "all"));
            o.types = nums(&t("types", "all"));
            if let Some(v) = kv.get("zero") { o.exclude_zero = v == "Y"; }
            if let Some(v) = kv.get("showprov") { o.show_prov = v == "Y"; }
            if let Some(v) = kv.get("clin") {
                if v == "all" {
                    o.clinics.all = true;
                    o.clinics.sel.clear();
                } else {
                    o.clinics.all = false;
                    o.clinics.sel = v.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                }
            }
            s.rpt_unearned(&o)
        }
        "inspayplans" => {
            let mut o = s.rpt_ins_pay_plans_defaults();
            o.days_past_due = t("days", "");
            o.provs = nums(&t("prov", "all"));
            combo(&mut o.clinics, kv.get("clin"));
            s.rpt_ins_pay_plans_past_due(&o)
        }
        "sql" => {
            for r in s.db.rows(&args[1], ()).unwrap() {
                println!("{r:?}");
            }
            return;
        }
        x => Err(cd_core::Error(format!("unknown report {x}"))),
    };
    match r {
        Ok(o) if std::env::var("RPT_LAYOUT").as_deref() == Ok("true") => {
            // The printed layout, as RptDailyRef prints 24.3's with RPT_LAYOUT.
            let wrap = s.db.pref("ReportsWrapColumns").unwrap().as_deref() == Some("1");
            match &o.layout {
                Some(l) => println!("{}", l.layout_dump(wrap)),
                None => println!("NOLAYOUT"),
            }
        }
        Ok(o) => dump(&o),
        Err(e) => println!("MSG {e}"),
    }
}

