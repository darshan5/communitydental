//! Insurance setup windows on cdtest, as the reference program SetupInsRef: cats ; cat|num or new|desc|pct|hidden|eben ;
//! move|catnum|up/down ; span|spannum or new:catnum|from|to ; spandel|spannum ; codes ; fmove|idx|up/down ;
//! fcode|num or new|desc|eclaim|group|excl ; fdel|num ; fsub|codenum|desc.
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
            x => panic!("{x}"),
        }
    }
}
