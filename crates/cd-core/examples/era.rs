//! ERA 835s on cdtest, with the same modes and output as the reference program X835Ref.exe:
//! parse <file> <tranSetId|->, ids <file>, import <clearinghouseNum> <file>, missing,
//! list <from|-> <to|-> <statuses|-> <carrier|-> <check|-> <min|-> <max|->, view <etransNum>,
//! detach <etransNum> <rows>, findmatch <etransNum> <rows>, close <etransNum> <note|->, delete <etransNum>.
use cd_core::x835::{f2, Era, X12, MIN_DATE};
use cd_core::{auth, open};
use cd_db::Settings;
use chrono::NaiveDate;

fn d(x: NaiveDate) -> String {
    x.format("%Y-%m-%d").to_string()
}

fn short(x: NaiveDate) -> String {
    x.format("%-m/%-d/%Y").to_string()
}

fn tf(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

fn status_name(e: &Era, i: usize) -> &'static str {
    match e.claims[i].claim_status() {
        cd_core::x835::EraClaimStatus::NotMatched => "NotMatched",
        cd_core::x835::EraClaimStatus::ManuallyDetached => "ManuallyDetached",
        cd_core::x835::EraClaimStatus::Attached => "Attached",
    }
}

fn fmt_name(f: cd_core::x835::MatchingFormat) -> &'static str {
    match f {
        cd_core::x835::MatchingFormat::LineNumber => "LineNumber",
        cd_core::x835::MatchingFormat::P => "P",
        cd_core::x835::MatchingFormat::X => "X",
        cd_core::x835::MatchingFormat::Y => "Y",
    }
}

fn dump(x: &Era) {
    println!(
        "ERA control={} handling={} paid={} credit={} method={} / {}",
        x.control_id,
        x.transaction_handling_descript,
        x.ins_paid,
        tf(x.is_credit),
        x.payment_method_code,
        x.pay_method_descript
    );
    println!(" acct={} eff={} trn={}", x.account_num_receiving, d(x.date_effective), x.trans_ref_num);
    println!(" payer={} | {} | {} | {} | {} | {} | contact={}", x.payer_name, x.payer_id, x.payer_address, x.payer_city, x.payer_state, x.payer_zip, x.payer_contact_info());
    println!(" payee={} | {} | {}", x.payee_name, x.payee_id_type, x.payee_id);
    for (i, c) in x.claims.iter().enumerate() {
        println!(
            "CLAIM {i} seg={} count={} npi={} id={} pcn={} clp02={} {}",
            c.clp_segment_index, c.segment_count, c.npi, c.claim_tracking_number, c.payer_control_number, c.code_clp02, c.status_code_descript
        );
        println!(
            " fee={} paid={} preauth={} resp={} port={} ded={} wo={} allowed={} adjtot={}",
            c.claim_fee, c.ins_paid, c.pre_auth_ins_est, c.patient_resp_amt, c.patient_portion_amt, c.patient_deduct_amt, c.writeoff_amt, c.allowed_amt, c.claim_adjustment_total
        );
        println!(" pat={} | {} sub={}", c.patient_name, c.patient_name.to_string_id(false), c.subscriber_name);
        println!(
            " dos={}..{} recv={} split={} preauth={} rev={} claimnum={} attached={} status={}",
            d(c.date_service_start),
            d(c.date_service_end),
            d(c.date_payer_received),
            tf(c.is_split_claim),
            tf(c.is_preauth),
            tf(c.is_reversal),
            c.claim_num,
            tf(c.is_attached_to_claim),
            status_name(x, i)
        );
        println!(" others={}", c.other_split_claims.iter().map(|j| j.to_string()).collect::<Vec<_>>().join(","));
        println!(" remarks={}", c.get_remarks().replace("\r\n", "~"));
        for a in &c.claim_adjustments {
            println!(" ADJ {} {} {} ded={} {} / {}", a.adj_code, a.reason_code, a.adj_amt, tf(a.is_deductible), a.adjust_remarks, a.reason_descript);
        }
        for f in &c.adjudication_info {
            println!(" ADJUD {} = {} raw={} remark={}", f.field_name, f.field_value, f.field_value_raw, tf(f.is_remark_code));
        }
        for f in &c.supplemental_info {
            println!(" SUPP {} = {}", f.field_name, f.field_value);
        }
        for p in &c.procs {
            println!(
                " PROC count={} adj={} billed={} fee={} paid={} preauth={} dos={}..{} procnum={} ord={} plan={} partial={} fmt={}",
                p.segment_count,
                p.proc_code_adjudicated,
                p.proc_code_billed,
                p.proc_fee,
                p.ins_paid,
                p.pre_auth_ins_est,
                d(p.date_service_start),
                d(p.date_service_end),
                p.proc_num,
                p.plan_ordinal,
                p.plan_num,
                p.partial_plan_num,
                fmt_name(p.matching_version())
            );
            println!(
                "  resp={} port={} ded={} wo={} allowed={} remarks={}",
                p.pat_resp_total,
                p.patient_portion_amt,
                p.deductible_amt,
                p.writeoff_amt,
                p.allowed_amt,
                p.get_remarks().replace("\r\n", "~")
            );
            for a in &p.adjustments {
                println!("  ADJ {} {} {} ded={} {} / {}", a.adj_code, a.reason_code, a.adj_amt, tf(a.is_deductible), a.adjust_remarks, a.reason_descript);
            }
            for f in &p.supplemental_info {
                println!("  SUPP {} = {}", f.field_name, f.field_value);
            }
            for r in &p.remarks {
                println!("  LQ {} {}", r.0, r.1);
            }
        }
    }
    for a in &x.prov_adjs {
        println!("PLB {} {} {} {} ref={} {}", a.npi, d(a.date_fiscal_period), a.reason_code, a.reason_code_descript, a.ref_identification, a.adj_amt);
    }
}

fn view(s: &mut cd_core::Session, etrans_num: i64) {
    let v = s.era_view_open(etrans_num).unwrap();
    println!("VIEW status={}", s.era_status(&v.era).unwrap().name());
    for (i, c) in v.era.claims.iter().enumerate() {
        let mut dos = short(c.date_service_start);
        if c.date_service_end > c.date_service_start {
            dos += &format!(" to {}", short(c.date_service_end));
        }
        let _ = MIN_DATE;
        println!(
            "{}",
            [
                v.recd(i),
                c.patient_name.to_string(),
                dos,
                c.claim_tracking_number.clone(),
                c.payer_control_number.clone(),
                c.status_code_descript.clone(),
                f2(c.claim_fee),
                f2(c.ins_paid),
                f2(c.patient_portion_amt),
                f2(c.patient_deduct_amt),
                f2(c.writeoff_amt),
                format!("claim={}", c.claim_num)
            ]
            .join(" | ")
        );
    }
    for r in v.prov_adj_rows() {
        println!("PLB | {}", r.join(" | "));
    }
    let (a, b, c) = v.footer();
    println!("FOOT {a} {b} {c}");
    let h = v.header();
    println!("HEAD {} eff={}", h.payment_amount, h.date_effective);
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let r = (|| -> Result<(), String> {
        match a[0].as_str() {
            "ids" => {
                let text = std::fs::read_to_string(&a[1]).unwrap();
                match X12::to_x12(&text) {
                    None => println!("NOTX12"),
                    Some(x) if !x.is_835() => println!("NOT835"),
                    Some(x) => println!("{}", x.tran_set_ids().join(",")),
                }
            }
            "parse" => {
                let text = std::fs::read_to_string(&a[1]).unwrap();
                let x = X12::parse(&text)?;
                let etrans = cd_model::Etrans { date_time_trans: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap().and_hms_opt(10, 0, 0).unwrap(), ..Default::default() };
                let era = s.era_load(&x, if a[2] == "-" { "" } else { &a[2] }, &etrans, None).map_err(|e| e.0)?;
                dump(&era);
            }
            "import" => {
                let text = std::fs::read_to_string(&a[2]).unwrap();
                let when = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap().and_hms_opt(10, 0, 0).unwrap();
                s.era_process_incoming_report(when, a[1].parse().unwrap(), &text).map_err(|e| e.0)?;
                println!("IMPORTED");
            }
            "missing" => {
                s.era_add_missing_etrans835s(None, None).map_err(|e| e.0)?;
                println!("DONE");
            }
            "list" => {
                let opt = |x: &str| if x == "-" { String::new() } else { x.to_string() };
                let mut f = cd_core::x835::EraFilter {
                    from: opt(&a[1]),
                    to: opt(&a[2]),
                    carrier: opt(&a[4]),
                    check_trace: opt(&a[5]),
                    amount_min: opt(&a[6]),
                    amount_max: opt(&a[7]),
                    ..Default::default()
                };
                f.statuses = if a[3] == "-" { vec![] } else { a[3].split(',').map(|x| cd_model::X835Status(x.parse().unwrap())).collect() };
                for r in s.era_list(&f).map_err(|e| e.0)? {
                    println!(
                        "{}",
                        [r.e835.patient_name.clone(), r.e835.payer_name.clone(), r.e835.status.name().to_string(), r.etrans.date_time_trans.format("'%Y-%m-%d'").to_string(), cd_core::x835::f2_double(r.e835.ins_paid), r.e835.payment_method_code.clone(), r.etrans.note.clone(), format!("etrans={}", r.etrans.etrans_num)]
                            .join(" | ")
                    );
                }
            }
            "view" => view(&mut s, a[1].parse().unwrap()),
            "detach" => {
                let mut v = s.era_view_open(a[1].parse().unwrap()).map_err(|e| e.0)?;
                let rows: Vec<usize> = a[2].split(',').map(|x| x.parse().unwrap()).collect();
                s.era_detach_rows(&mut v, &rows).map_err(|e| e.0)?;
                view(&mut s, a[1].parse().unwrap());
            }
            "findmatch" => {
                let mut v = s.era_view_open(a[1].parse().unwrap()).map_err(|e| e.0)?;
                let rows: Vec<usize> = a[2].split(',').map(|x| x.parse().unwrap()).collect();
                if let Err(e) = s.era_find_claim_match(&mut v, &rows) {
                    println!("MSG {}", e.0);
                    return Ok(());
                }
                view(&mut s, a[1].parse().unwrap());
            }
            "close" => {
                let mut v = s.era_view_open(a[1].parse().unwrap()).map_err(|e| e.0)?;
                if a[2] != "-" {
                    v.note = a[2].clone();
                }
                s.era_view_close(&mut v).map_err(|e| e.0)?;
                println!("CLOSED");
            }
            "delete" => {
                let v = s.era_view_open(a[1].parse().unwrap()).map_err(|e| e.0)?;
                match s.era_delete_check(&v) {
                    Err(e) => println!("MSG {}", e.0),
                    Ok(()) => {
                        s.era_delete(&v).map_err(|e| e.0)?;
                        println!("DELETED");
                    }
                }
            }
            x => return Err(format!("unknown mode {x}")),
        }
        Ok(())
    })();
    if let Err(e) = r {
        println!("ERROR {e}");
        std::process::exit(1);
    }
}
