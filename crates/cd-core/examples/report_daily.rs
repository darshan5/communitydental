//! The Production and Income and Daily reports on cdtest, printed as the reference program RptDailyRef prints 24.3's:
//!   report_daily <FormName> "<field=value;...>"   (the 24.3 control names: date1, date2, checkAllProv, listProv=sel:i,...)
use cd_core::report::ReportOutput;
use cd_core::{auth, open};
use cd_db::Settings;

fn sel(v: &str) -> Vec<usize> {
    v.trim_start_matches("sel:").split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect()
}

pub fn dump(out: &ReportOutput) {
    println!("T|{}", out.title);
    for s in &out.subtitles {
        println!("S|{s}");
    }
    for t in &out.tables {
        let mut lines: Vec<&str> = t.title.split('\n').collect();
        let q = lines.pop().unwrap_or("");
        for h in lines {
            println!("H|{h}");
        }
        println!("Q|{q}");
        println!("C|{}", t.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>().join("|"));
        for r in &t.rows {
            println!("R|{}", r.iter().map(|c| c.replace("\r\n", "~").replace('\n', "~")).collect::<Vec<_>>().join("|"));
        }
        if let Some(f) = &t.totals {
            println!("F|{}", f.join("|"));
        }
    }
    for f in &out.footer {
        println!("G|{}", f.replace('\t', "|"));
    }
}

/// A clinic picker spec as RptDailyRef sets it: "all:Y" (IsAllSelected) or "clinic:n" (ClinicNumSelected).
fn combo_set(c: &mut cd_core::clinics_reports::ClinicCombo, v: &str) {
    if v == "all:Y" {
        c.select_all();
    } else if let Some(n) = v.strip_prefix("clinic:") {
        c.select_num(n.parse().unwrap());
    }
}

/// RPT_GRIDPRINT set: print the grid's page breaks as RptDailyRef prints 24.3's.
fn gridprint() -> bool {
    std::env::var("RPT_GRIDPRINT").is_ok_and(|v| !v.is_empty())
}

fn print_breaks(g: &cd_core::grid_print::GridPrint) {
    let b = g.page_breaks();
    for n in &b {
        println!("PG|{n}");
    }
    println!("PAGES|{}|{}", b.len() + 1, g.rows.len());
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let user = std::env::var("RPT_USER").unwrap_or("Admin".into());
    let mut s = auth::log_on(open(&settings).unwrap(), &user, "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Zero Claims (after OK) on the given claims, as RptZeroRef runs 24.3's.
    if args[0] == "zero" {
        let claims: Vec<i64> = args[1].split(',').map(|x| x.parse().unwrap()).collect();
        s.out_ins_zero(&claims).unwrap();
        println!("done");
        return;
    }
    let spec: Vec<(String, String)> = args.get(1).map_or(vec![], |x| {
        x.split(';').filter(|k| !k.is_empty()).map(|kv| {
            let (k, v) = kv.split_once('=').unwrap();
            (k.to_string(), v.to_string())
        }).collect()
    });
    let yes = |v: &str| v == "Y";
    let mut grid = false;
    let r = match args[0].as_str() {
        "FormRpAdjSheet" => {
            let mut o = s.adj_sheet_open().unwrap();
            for (k, v) in &spec {
                match k.as_str() {
                    "date1" => o.daily.from = v.clone(),
                    "date2" => o.daily.to = v.clone(),
                    "checkAllProv" => o.daily.all_provs = yes(v),
                    "listProv" => o.daily.prov_sel = sel(v),
                    "listClin" => o.daily.clinics.sel = sel(v),
                    "checkAllClin" => o.daily.clinics.all = yes(v),
                    "checkAllAdjs" => o.all_types = yes(v),
                    "listType" => o.type_sel = sel(v),
                    _ => panic!("{k}"),
                }
            }
            s.adj_sheet_run(&o)
        }
        "FormRpWriteoffSheet" => {
            let mut o = s.writeoff_sheet_open().unwrap();
            for (k, v) in &spec {
                match k.as_str() {
                    "date1" => o.daily.from = v.clone(),
                    "date2" => o.daily.to = v.clone(),
                    "checkAllProv" => o.daily.all_provs = yes(v),
                    "listProv" => o.daily.prov_sel = sel(v),
                    "listClin" => o.daily.clinics.sel = sel(v),
                    "checkAllClin" => o.daily.clinics.all = yes(v),
                    "radioWriteoffPay" if yes(v) => o.by = 0,
                    "radioWriteoffProc" if yes(v) => o.by = 1,
                    "radioWriteoffClaim" if yes(v) => o.by = 2,
                    _ => {}
                }
            }
            s.writeoff_sheet_run(&o)
        }
        "FormRpProcSheet" => {
            let mut o = s.proc_sheet_open().unwrap();
            for (k, v) in &spec {
                match k.as_str() {
                    "date1" => o.daily.from = v.clone(),
                    "date2" => o.daily.to = v.clone(),
                    "checkAllProv" => o.daily.all_provs = yes(v),
                    "listProv" => o.daily.prov_sel = sel(v),
                    "listClin" => o.daily.clinics.sel = sel(v),
                    "checkAllClin" => o.daily.clinics.all = yes(v),
                    "textCode" => o.code = v.clone(),
                    "radioIndividual" if yes(v) => o.individual = true,
                    "radioGrouped" if yes(v) => o.individual = false,
                    _ => {}
                }
            }
            s.proc_sheet_run(&o)
        }
        "FormRpPaySheet" => {
            let mut o = s.pay_sheet_open().unwrap();
            for (k, v) in &spec {
                match k.as_str() {
                    "date1" => o.daily.from = v.clone(),
                    "date2" => o.daily.to = v.clone(),
                    "checkAllProv" => o.daily.all_provs = yes(v),
                    "listProv" => o.daily.prov_sel = sel(v),
                    "listClin" => o.daily.clinics.sel = sel(v),
                    "checkAllClin" => o.daily.clinics.all = yes(v),
                    "checkPatientTypes" => o.all_pat_types = yes(v),
                    "listPatientTypes" => o.pat_type_sel = sel(v),
                    "checkInsuranceTypes" => o.all_ins_types = yes(v),
                    "listInsuranceTypes" => o.ins_type_sel = sel(v),
                    "checkAllClaimPayGroups" => o.all_pay_groups = yes(v),
                    "listClaimPayGroups" => o.pay_group_sel = sel(v),
                    "radioPatient" => o.by_patient = yes(v),
                    "radioCheck" => o.by_patient = !yes(v),
                    "checkShowProvSeparate" => o.prov_separate = yes(v),
                    "checkUnearned" => o.unearned = yes(v),
                    "checkReportDisplayUnearnedTP" => o.unearned_tp = yes(v),
                    "checkShowOnlinePatientPaymentsSeparately" => o.online_separate = yes(v),
                    "checkShowCareCreditFees" => o.carecredit_fees = yes(v),
                    "checkShowPayConnectFees" => o.payconnect_fees = yes(v),
                    _ => panic!("{k}"),
                }
            }
            s.pay_sheet_run(&o)
        }
        "FormRpNetProdDetail" => {
            let today_only = std::env::var("RPT_CTOR").ok().as_deref() == Some("true");
            let mut o = s.net_prod_open(today_only).unwrap();
            for (k, v) in &spec {
                match k.as_str() {
                    "dtPickerFrom" => o.from = cd_core::format::parse_short_date(v).unwrap(),
                    "dtPickerTo" => o.to = cd_core::format::parse_short_date(v).unwrap(),
                    "checkAllProv" => o.all_provs = yes(v),
                    "listProv" => o.prov_sel = sel(v),
                    "radioTransactionalHistorical" if yes(v) => o.today_only = false,
                    "radioTransactionalToday" if yes(v) => o.today_only = true,
                    "listClin" => o.clinics.sel = sel(v),
                    "checkAllClin" => o.clinics.all = yes(v),
                    _ => panic!("{k}"),
                }
            }
            s.net_prod_run(&o)
        }
        "FormRpProdGoal" => {
            let mut o = s.prod_goal_open().unwrap();
            for (k, v) in &spec {
                match k.as_str() {
                    "textDateFrom" => o.from = v.clone(),
                    "textDateTo" => o.to = v.clone(),
                    "checkAllProv" => o.all_provs = yes(v),
                    "listProv" => o.prov_sel = sel(v),
                    "radioWriteoffPay" if yes(v) => o.writeoff = 0,
                    "radioWriteoffProc" if yes(v) => o.writeoff = 1,
                    "radioWriteoffClaim" if yes(v) => o.writeoff = 2,
                    "checkAllClin" => o.clinics.all = yes(v),
                    "listClin" => o.clinics.sel = sel(v),
                    "checkClinicBreakdown" => o.clinic_breakdown = yes(v),
                    _ => panic!("{k}"),
                }
            }
            s.prod_goal_run(&o)
        }
        "FormReferralProcTrack" => {
            let mut o = s.referred_open();
            for (k, v) in &spec {
                match k.as_str() {
                    "textDateFrom" => o.from = v.clone(),
                    "textDateTo" => o.to = v.clone(),
                    "checkComplete" => o.incomplete = yes(v),
                    _ => panic!("{k}"),
                }
            }
            let g = s.referred_fill(&o).unwrap();
            if gridprint() {
                print_breaks(&cd_core::Session::referred_print(&o, &g));
                return;
            }
            println!("C|{}", g.columns.iter().map(|c| c.0.clone()).collect::<Vec<_>>().join("|"));
            for r in &g.rows {
                println!("R|{}", r.iter().map(|c| c.replace("\r\n", "~").replace('\n', "~")).collect::<Vec<_>>().join("|"));
            }
            return;
        }
        "FormRpProviderPayroll" => {
            let detailed = std::env::var("RPT_CTOR").ok().as_deref() == Some("true");
            let mut o = s.payroll_open(detailed).unwrap();
            for (k, v) in &spec {
                match k.as_str() {
                    "dtPickerFrom" => {
                        o.from = cd_core::format::parse_short_date(v).unwrap();
                        s.payroll_set_dates(&mut o);
                    }
                    "dtPickerTo" => {
                        o.to = cd_core::format::parse_short_date(v).unwrap();
                        s.payroll_set_dates(&mut o);
                    }
                    "checkAllProv" => o.all_provs = yes(v),
                    "listProv" => o.prov_sel = sel(v),
                    "checkAllClin" => o.clinics.set_all(yes(v)),
                    "listClin" => {
                        o.clinics.sel = sel(v);
                    }
                    _ => panic!("{k}"),
                }
            }
            s.payroll_run(&o)
        }
        "FormRpProdInc" => {
            use cd_core::report_daily::prod_inc::ProdIncMode;
            let preset = std::env::var("RPT_PRESET").ok();
            let mut o = match &preset {
                Some(p) => s.prod_inc_preset(p).unwrap(),
                None => s.prod_inc_open(ProdIncMode::Daily).unwrap(),
            };
            for (k, v) in &spec {
                match k.as_str() {
                    "textDateFrom" => o.from = v.clone(),
                    "textDateTo" => o.to = v.clone(),
                    "checkAllProv" => o.all_provs = yes(v),
                    "listProv" => o.prov_sel = sel(v),
                    "radioWriteoffPay" if yes(v) => o.writeoff = 0,
                    "radioWriteoffProc" if yes(v) => o.writeoff = 1,
                    "radioWriteoffBoth" if yes(v) => o.writeoff = 2,
                    "checkUnearned" => o.unearned = yes(v),
                    "radioDaily" if yes(v) => o.mode = ProdIncMode::Daily,
                    "radioMonthly" if yes(v) => o.mode = ProdIncMode::Monthly,
                    "radioAnnual" if yes(v) => o.mode = ProdIncMode::Annual,
                    "radioProvider" if yes(v) => o.mode = ProdIncMode::Provider,
                    "listClin" => o.clinics.sel = sel(v),
                    "checkAllClin" => o.clinics.all = yes(v),
                    "checkClinicInfo" => o.clinic_info = yes(v),
                    "checkClinicBreakdown" => o.clinic_breakdown = yes(v),
                    _ => {}
                }
            }
            s.prod_inc_run(&o)
        }
        "FormRpProcNote" => {
            let mut o = s.proc_note_open().unwrap();
            for (k, v) in &spec {
                match k.as_str() {
                    "dateRangePicker" => {
                        let (a, b) = v.trim_start_matches("range:").split_once(',').unwrap();
                        o.from = a.into();
                        o.to = b.into();
                    }
                    "checkNoNotes" => o.no_notes = yes(v),
                    "checkUnsignedNote" => o.unsigned = yes(v),
                    "checkShowExcludedCodes" => o.show_excluded = yes(v),
                    "radioPatient" if yes(v) => o.group_by = 1,
                    "radioProcDate" if yes(v) => o.group_by = 2,
                    "radioProc" if yes(v) => o.group_by = 0,
                    "comboClinics" => combo_set(&mut o.clinics, v),
                    _ => {}
                }
            }
            grid = true;
            s.proc_note_run(&o)
        }
        "FormRpPatPortionUncollected" => {
            let mut o = s.pat_portion_open().unwrap();
            for (k, v) in &spec {
                if k == "odDateRangePicker" {
                    let (a, b) = v.trim_start_matches("range:").split_once(',').unwrap();
                    o.from = a.into();
                    o.to = b.into();
                }
                if k == "comboBoxClinicPicker" {
                    combo_set(&mut o.clinics, v);
                }
            }
            grid = true;
            s.pat_portion_run(&o)
        }
        "FormRpUnfinalizedInsPay" => {
            let mut o = s.unfinalized_open().unwrap();
            for (k, v) in &spec {
                if k == "textCarrier" {
                    o.carrier = v.clone();
                }
                if k == "comboClinics" {
                    combo_set(&mut o.clinics, v);
                }
            }
            grid = true;
            s.unfinalized_run(&o)
        }
        "FormRpCustomAging" => {
            let mut o = s.custom_aging_open().unwrap();
            for (k, v) in &spec {
                let y = yes(v);
                match k.as_str() {
                    "textDate" => o.date = v.clone(),
                    "checkAgeProcedures" => o.procs = y,
                    "checkAgeAdjustments" => o.adjustments = y,
                    "checkAgePayPlanCharges" => o.pp_charges = y,
                    "checkAgePayPlanProduction" => o.pp_production = y,
                    "checkAgePatPayments" => o.pat_payments = y,
                    "checkAgeInsPayments" => o.ins_payments = y,
                    "checkAgeInsEsts" => o.ins_ests = y,
                    "checkAgeWriteoffs" => o.writeoffs = y,
                    "checkAgeWriteoffEsts" => o.writeoff_ests = y,
                    "radioWriteoffInsPayDate" if y => o.writeoff = 0,
                    "radioWriteoffProcDate" if y => o.writeoff = 1,
                    "radioWriteoffClaimDate" if y => o.writeoff = 2,
                    "radioGroupByPat" if y => o.by_family = false,
                    "radio30" if y => o.age = 30,
                    "radio60" if y => o.age = 60,
                    "radio90" if y => o.age = 90,
                    "radioIncludeNeg" if y => o.negative = 1,
                    "radioShowOnlyNeg" if y => o.negative = 2,
                    "checkExcludeInactive" => o.exclude_inactive = y,
                    "checkExcludeArchive" => o.exclude_archive = y,
                    "checkExcludeBadAddresses" => o.exclude_bad_address = y,
                    "checkAgeCredits" => o.age_credits = y,
                    "checkAllProv" => o.all_provs = y,
                    "listBoxProvs" => o.prov_sel = sel(v),
                    "checkAllBillType" => o.all_bill = y,
                    "listBoxBillTypes" => o.bill_sel = sel(v),
                    "checkAllClin" => o.all_clin = y,
                    "listBoxClins" => o.clin_sel = sel(v),
                    _ => {}
                }
            }
            if std::env::var("RPT_LAYOUT").as_deref() == Ok("true") {
                // Print: the report of the rows shown, laid out as 24.3's butPrint_Click.
                let rows = s.custom_aging_run(&o).unwrap();
                let out = s.custom_aging_report(&o, &rows).unwrap();
                let wrap = s.db.pref("ReportsWrapColumns").unwrap().as_deref() == Some("1");
                println!("{}", out.layout.unwrap().layout_dump(wrap));
                return;
            }
            println!("C|Patient|0-30 Days|31-60 Days|61-90 Days|> 90 Days|Total");
            match s.custom_aging_run(&o) {
                Ok(rows) => {
                    for r in &rows {
                        println!("R|{}", r.cells().join("|"));
                    }
                }
                Err(e) => println!("ERR|{e}"),
            }
            return;
        }
        "FormRpTreatmentFinder" => {
            let mut o = s.treat_finder_open().unwrap();
            for (k, v) in &spec {
                let y = yes(v);
                match k.as_str() {
                    "checkIncludeNoIns" => o.include_no_ins = y,
                    "checkIncludePatsWithApts" => o.include_with_appts = y,
                    "checkBenefitAssumeGeneral" => o.assume_general = y,
                    "checkUseTreatingProvider" => o.treating_prov = y,
                    "textOverAmount" => o.over_amount = v.clone(),
                    "comboMonthStart" => o.month_start = v.trim_start_matches("idx:").parse().unwrap(),
                    "comboClinics" => combo_set(&mut o.clinics, v),
                    _ => panic!("{k}"),
                }
            }
            if gridprint() {
                let rows = s.treat_finder_run(&o).unwrap();
                print_breaks(&cd_core::Session::treat_finder_print(&o, &rows));
                return;
            }
            println!("C|LName|FName|Contact|Annual Max|Amt Used|Amt Pend|Amt Rem|Treat Plan|Insurance Carrier{}", if o.clinics.enabled { "|Clinic" } else { "" });
            for r in s.treat_finder_run(&o).unwrap() {
                println!("R|{}", r.cells.iter().map(|c| c.replace("\r\n", "~")).collect::<Vec<_>>().join("|"));
            }
            return;
        }
        "FormRpOutstandingIns" => {
            let mut o = s.out_ins_open().unwrap();
            let mut g = s.out_ins_fill(&mut o, true).unwrap();
            if !spec.is_empty() {
                for (k, v) in &spec {
                    let idx = || v.trim_start_matches("idx:").parse::<usize>().unwrap();
                    match k.as_str() {
                        "textDaysOldMin" => o.days_min = v.clone(),
                        "textDaysOldMax" => o.days_max = v.clone(),
                        "textCarrier" => o.carrier = v.clone(),
                        "checkIgnoreCustom" => o.ignore_custom = yes(v),
                        "comboPreauthOptions" => o.preauth = idx() as u8,
                        "comboDateFilterBy" => o.filter_by = idx() as u8,
                        "comboClinics" if v.starts_with("all:") => o.clinics.select_all(),
                        "comboClinics" => o.clinics.select_num(v.trim_start_matches("clinic:").parse().unwrap()),
                        _ => panic!("{k}"),
                    }
                }
                g = s.out_ins_fill(&mut o, false).unwrap();
            }
            if gridprint() {
                print_breaks(&s.out_ins_print(&o, &g).unwrap());
                return;
            }
            println!("C|{}", g.columns.iter().map(|c| c.0.clone()).collect::<Vec<_>>().join("|"));
            for r in &g.rows {
                println!("R|{}", r.join("|"));
            }
            return;
        }
        x => panic!("{x}"),
    };
    match r {
        Ok(out) if grid && !(std::env::var("RPT_LAYOUT").as_deref() == Ok("true") && out.layout.is_some()) => {
            let t = &out.tables[0];
            println!("C|{}", t.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>().join("|"));
            for r in &t.rows {
                println!("R|{}", r.iter().map(|c| c.replace("\r\n", "~").replace('\n', "~")).collect::<Vec<_>>().join("|"));
            }
        }
        Ok(out) if std::env::var("RPT_LAYOUT").as_deref() == Ok("true") => {
            // The printed layout, as RptDailyRef prints 24.3's with RPT_LAYOUT.
            let wrap = s.db.pref("ReportsWrapColumns").unwrap().as_deref() == Some("1");
            match &out.layout {
                Some(l) => println!("{}", l.layout_dump(wrap)),
                None => println!("NOLAYOUT"),
            }
        }
        Ok(out) => dump(&out),
        Err(e) => println!("ERR|{e}"),
    }
}
