//! Insurance setup windows on cdtest, as the reference program SetupInsRef: cats ; cat|num or new|desc|pct|hidden|eben ;
//! move|catnum|up/down ; span|spannum or new:catnum|from|to ; spandel|spannum ; codes ; fmove|idx|up/down ;
//! fcode|num or new|desc|eclaim|group|excl ; fdel|num ; fsub|codenum|desc ; planshow|num ; plan|num|key=value;... (see apply_plan).
use cd_core::setup_ins::{PlanEdit, PlanSave};
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "cats" => {
                let v = s.ins_cats_open().unwrap();
                println!("CATS");
                for r in &v.rows {
                    println!("{}", r.cells().join(" | "));
                }
            }
            "cat" => {
                let mut v = s.ins_cats_open().unwrap();
                let mut e = s.ins_cat_edit(&v, if f[1] == "new" { None } else { Some(f[1].parse().unwrap()) }).unwrap();
                e.description = f[2].into();
                e.percent = f[3].into();
                e.hidden = f[4] == "Y";
                e.ebenefit = f[5].parse().unwrap();
                match s.ins_cat_save(&mut v, &mut e) {
                    Ok(()) => println!("SAVED OK"),
                    Err(err) => println!("MSG {err}"),
                }
            }
            "move" => {
                let mut v = s.ins_cats_open().unwrap();
                s.ins_cat_move(&mut v, f[1].parse().unwrap(), f[2] == "up").unwrap();
            }
            "span" | "spandel" => {
                let mut v = s.ins_cats_open().unwrap();
                let span = if let Some(c) = f[1].strip_prefix("new:") {
                    CovSpan { cov_cat_num: c.parse().unwrap(), ..Default::default() }
                } else {
                    s.db.select_one::<CovSpan>(f[1].parse::<i64>().unwrap()).unwrap().unwrap()
                };
                if f[0] == "spandel" {
                    s.ins_span_delete(&mut v, &span).unwrap();
                    continue;
                }
                assert!(!Session::ins_span_needs_question(f[2], f[3]), "test steps use standard codes");
                match s.ins_span_save(&mut v, &span, f[2], f[3]) {
                    Ok(()) => println!("SAVED OK"),
                    Err(err) => println!("MSG {err}"),
                }
            }
            "codes" => {
                let v = s.filing_codes_open().unwrap();
                println!("CODES");
                for r in v.rows() {
                    println!("{}", r.join(" | "));
                }
            }
            "fmove" => {
                let mut v = s.filing_codes_open().unwrap();
                s.filing_move(&mut v, Some(f[1].parse().unwrap()), f[2] == "up").unwrap();
            }
            "fcode" | "fdel" | "fsub" => {
                let mut v = s.filing_codes_open().unwrap();
                let mut e = s.filing_edit_open(&v, if f[1] == "new" { None } else { Some(f[1].parse().unwrap()) }).unwrap();
                match f[0] {
                    "fdel" => {
                        if let Err(err) = s.filing_edit_delete(&mut v, &e) {
                            println!("MSG {err}");
                        }
                    }
                    "fsub" => {
                        let sub = InsFilingCodeSubtype::default();
                        s.filing_subtype_save(&mut e, &sub, f[2]).unwrap();
                    }
                    _ => {
                        e.descript = f[2].into();
                        e.eclaim = f[3].into();
                        e.group = f[4].parse().unwrap();
                        e.exclude_other = f[5] == "Y";
                        match s.filing_edit_save(&mut v, &mut e) {
                            Ok(()) => println!("SAVED OK"),
                            Err(err) => println!("MSG {err}"),
                        }
                    }
                }
            }
            "carriers" => {
                let f2 = cd_core::setup_ins::CarrierFilter { phone: f[1].into(), show_hidden: f[2] == "Y", ..Default::default() };
                println!("CARRIERS");
                for r in s.carriers_list(&f2).unwrap() {
                    println!("{}", r.cells.join(" | "));
                }
            }
            "car" => {
                let mut e = if let Some(n) = f[1].strip_prefix("new:") {
                    let (name, phone) = n.split_once(':').unwrap();
                    s.carrier_new(&cd_core::setup_ins::CarrierFilter { name: name.into(), phone: phone.into(), ..Default::default() }).unwrap()
                } else {
                    s.carrier_open(f[1].parse().unwrap()).unwrap()
                };
                // The phone box formats what is put in it (on load and on each change).
                e.carrier.phone = cd_core::setup_ins::phone_auto_format(&e.carrier.phone);
                let c = &mut e.carrier;
                use cd_core::setup_ins::carrier_typed as ty;
                c.carrier_name = ty("name", f[2]);
                c.phone = cd_core::setup_ins::phone_auto_format(f[3]);
                c.address = ty("address", f[4]);
                c.address2 = ty("address2", f[5]);
                c.city = ty("city", f[6]);
                c.state = ty("state", f[7]);
                c.zip = f[8].into();
                c.elect_id = f[9].into();
                c.no_send_elect = NoSendElectType(f[10].parse().unwrap());
                c.cob_ins_paid_behavior_override = EclaimCobInsPaidBehavior(f[11].parse().unwrap());
                c.era_automation_override = EraAutomationMode(f[12].parse().unwrap());
                c.ortho_ins_pay_consolidate = EnumOrthoInsPayConsolidate(f[13].parse().unwrap());
                if !e.group_names.is_empty() {
                    c.carrier_group_name = f[14].parse().unwrap();
                }
                c.is_hidden = f[15] == "Y";
                c.trusted_etrans_flags = TrustedEtransTypes(if f[16] == "Y" { 1 } else { 0 });
                c.is_coinsurance_inverted = f[17] == "Y";
                println!("PHONE {} PLANS {}", e.carrier.phone, e.dependent_plans.len());
                match s.carrier_save(&mut e) {
                    Ok(()) => println!("SAVED OK"),
                    Err(err) => println!("MSG {err}"),
                }
            }
            "cardel" => {
                let e = s.carrier_open(f[1].parse().unwrap()).unwrap();
                match s.carrier_delete(&e) {
                    Ok(()) => println!("DELETED"),
                    Err(err) => println!("MSG {err}"),
                }
            }
            "carcomb" => {
                let nums: Vec<i64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
                s.carrier_combine(&nums, f[2].parse().unwrap()).unwrap();
            }
            "plans" => {
                let pf = cd_core::setup_ins::PlanFilter {
                    by_employer: f[1] == "Y",
                    carrier: f[2].into(),
                    employer: f[3].into(),
                    group_name: f[4].into(),
                    group_num: f[5].into(),
                    plan_num: f[6].into(),
                    show_hidden: f[7] == "Y",
                    all: f[8] == "Y",
                    ..Default::default()
                };
                println!("PLANS");
                for r in s.ins_plans_list(&pf).unwrap() {
                    println!("{}", r.cells.join(" | "));
                }
            }
            "hideunused" => {
                println!("UNUSED {}", s.ins_plans_unused_count().unwrap());
                s.ins_plans_hide_unused().unwrap();
            }
            "planshow" => {
                let e = s.ins_plan_open(f[1].parse().unwrap()).unwrap();
                show_plan(&e);
            }
            "plan" => {
                let mut e = match s.ins_plan_open(f[1].parse().unwrap()) {
                    Ok(e) => e,
                    Err(err) => {
                        println!("MSG {err}");
                        continue;
                    }
                };
                apply_plan(&mut s, &mut e, f.get(2).copied().unwrap_or(""));
                let mut yes = vec![];
                loop {
                    match s.ins_plan_save(&mut e, &yes) {
                        Ok(PlanSave::Saved) => {
                            println!("SAVED OK");
                            break;
                        }
                        Ok(PlanSave::Ask(k, text)) => {
                            println!("ASK {text}");
                            yes.push(k);
                        }
                        Err(err) => {
                            println!("MSG {err}");
                            break;
                        }
                    }
                }
            }
            x => panic!("{x}"),
        }
    }
}

fn show_plan(e: &PlanEdit) {
    let p = &e.plan;
    println!(
        "PLAN {} | car {} | {} | emp {} | grp {} | {} | type {} | fee {} | copay {} | out {} | form {} | filing {} | cob {} | linked {} | pv {} {}",
        p.plan_num, e.car.name, e.car.phone, e.employer, p.group_name, p.group_num, e.plan_type, p.fee_sched, p.copay_fee_sched, p.allowed_fee_sched, p.claim_form_num, p.filing_code, p.cob_rule.0, e.linked, e.per_visit_pat, e.per_visit_ins
    );
    println!("BENEFITS");
    for r in e.benefit_rows() {
        println!("{}", r.join(" | "));
    }
}

/// Plan window edits: grpname grpnum note emp carname carphone caraddr fee copay outnet claimform filing cob hidden ucr
/// alt type pvpat pvins billtype zwomax dontverify pickcar month bdel(i) bpct(i:v) bamt(i:v)
/// badd(type:cat:pct:amt:period:qty:qual:level).
fn apply_plan(s: &mut Session, e: &mut PlanEdit, spec: &str) {
    for kv in spec.split(';').filter(|x| !x.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap();
        let n = || v.parse::<i64>().unwrap();
        match k {
            "grpname" => e.plan.group_name = v.into(),
            "grpnum" => e.plan.group_num = v.into(),
            "note" => e.plan.plan_note = v.into(),
            "emp" => e.employer = v.into(),
            "carname" => e.car.name = v.into(),
            "carphone" => e.car.phone = v.into(),
            "caraddr" => e.car.address = v.into(),
            "fee" => e.fee_sched_picked(n()),
            "copay" => e.plan.copay_fee_sched = n(),
            "outnet" => e.plan.allowed_fee_sched = n(),
            "claimform" => e.plan.claim_form_num = n(),
            "filing" => {
                e.plan.filing_code = n();
                e.plan.filing_code_subtype = 0;
            }
            "cob" => e.plan.cob_rule = EnumCobRule(n()),
            "hidden" => e.plan.is_hidden = v == "Y",
            "ucr" => e.plan.claims_use_ucr = v == "Y",
            "alt" => e.plan.use_alt_code = v == "Y",
            "dontverify" => e.plan.hide_from_verify_list = v == "Y",
            "type" => e.set_plan_type(n() as usize),
            "pvpat" => e.per_visit_pat = v.into(),
            "pvins" => e.per_visit_ins = v.into(),
            "billtype" => e.plan.billing_type = n(),
            "zwomax" => e.plan.ins_plans_zero_write_offs_on_annual_max_override = YN(n()),
            "pickcar" => s.ins_plan_pick_carrier(e, n()).unwrap(),
            "month" => e.plan.month_renew = n() as u8,
            "bdel" => {
                e.benefits.remove(n() as usize);
            }
            "bpct" | "bamt" => {
                let (i, x) = v.split_once(':').unwrap();
                let b = &mut e.benefits[i.parse::<usize>().unwrap()];
                if k == "bpct" {
                    b.percent = x.parse().unwrap();
                } else {
                    b.monetary_amt = x.parse().unwrap();
                }
            }
            "badd" => {
                let a: Vec<i64> = v.split(':').map(|x| x.parse().unwrap()).collect();
                e.benefits.push(Benefit {
                    plan_num: e.plan.plan_num,
                    benefit_type: InsBenefitType(a[0]),
                    cov_cat_num: a[1],
                    percent: a[2] as i32,
                    monetary_amt: a[3] as f64,
                    time_period: BenefitTimePeriod(a[4]),
                    quantity: a[5] as u8,
                    quantity_qualifier: BenefitQuantity(a[6]),
                    coverage_level: BenefitCoverageLevel(a[7]),
                    ..Default::default()
                });
            }
            _ => panic!("{k}"),
        }
    }
}
