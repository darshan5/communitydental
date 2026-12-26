//! The Account module's Communications Log and insurance boxes, and the Family module's Add Insurance with the
//! patient plan window, on cdtest, step for step with scripts/oracle/AcctInsRef.cs (same steps, same lines):
//!   comm:<pat>  insbox:<pat>  subs:<subscriber>:<pat>  add:<pat>:<subscriber>:<insSub|0>
//!   save:<patPlan>:<newPlan>:<newPatPlan>:<changeAll>:<subId>:<eff>:<term>:<relat>:<ordinal>:<patId>:<pending>:<release>:<assign>:<carrier>:<group>
//!   cancel:<patPlan>:<newPlan>:<newPatPlan>
use cd_core::acct_ins::account_comm_grid;
use cd_core::setup_ins::PlanSave;
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    for step in std::env::args().skip(1) {
        let a: Vec<String> = step.split(':').map(|x| x.to_string()).collect();
        let n = |i: usize| -> i64 { a[i].parse().unwrap() };
        match a[0].as_str() {
            "comm" => {
                let pat = n(1);
                let rows = s.account_comm_rows(pat).unwrap();
                let z = |v: i64| v.to_string();
                for r in &rows {
                    let f = [
                        r.date.clone(),
                        r.time.clone(),
                        z(r.commlog_num),
                        r.source.clone(),
                        r.name.clone(),
                        r.comm_type.clone(),
                        r.color.map_or(String::new(), |c| c.to_string()),
                        z(r.email_num),
                        z(r.form_pat_num),
                        r.mode.clone(),
                        r.note.replace("\r\n", "\\n"),
                        r.pat_name.clone(),
                        z(r.pat_num),
                        z(r.sheet_num),
                        z(r.email_hide_in),
                    ];
                    println!("row|{}", f.join("|"));
                }
                for fam in [false, true] {
                    for show_fam in [false, true] {
                        for show_auto in [false, true] {
                            let (g, _) = account_comm_grid(&rows, pat, fam, show_fam, show_auto);
                            for r in &g.rows {
                                let c: Vec<String> = r.cells.iter().map(|c| c.text.replace("\r\n", "\\n")).collect();
                                let color = r.text_color.map_or("-".to_string(), |c| format!("{c:06X}"));
                                println!("grid{}{}{}|{}|{}", fam as u8, show_fam as u8, show_auto as u8, c.join("|"), color);
                            }
                        }
                    }
                }
            }
            "insbox" => {
                let b = s.account_ins_box(n(1)).unwrap();
                let mut t = vec![String::new(); 16];
                for k in 0..2 {
                    let (o, f) = if k == 0 { (4, 0) } else { (10, 2) };
                    t[f] = b.family[0][k + 1].clone();
                    t[f + 1] = b.family[1][k + 1].clone();
                    for j in 0..6 {
                        // Rows: Annual Maximum, Deductible, Deductible Remaining, Insurance Used, Pending, Remaining.
                        t[o + j] = b.individual[j][k + 1].clone();
                    }
                }
                println!("ins|{}", t.join("|"));
                match b.discount {
                    None => println!("nodiscount"),
                    Some(d) => println!("discount|{}", d.join("|")),
                }
            }
            "subs" => {
                for c in s.fam_sub_choices(n(1)).unwrap() {
                    let check = match s.fam_sub_pick_check(c.ins_sub_num, n(2)) {
                        Ok(()) => "ok".to_string(),
                        Err(e) => e.0,
                    };
                    println!("sub|{}|{}", c.text, check);
                }
            }
            "add" => {
                let sub = if n(3) == 0 { None } else { Some(n(3)) };
                let e = s.fam_add_ins(n(1), n(2), sub).unwrap();
                println!("added|{}|{}|{}", e.pat_plan.pat_plan_num, e.plan.plan.plan_num, e.sub.ins_sub_num);
            }
            "save" => {
                let pp = s.pat_plan_open(n(1)).unwrap();
                let mut w = pp;
                w.is_new_plan = a[2] == "1";
                w.is_new_pat_plan = a[3] == "1";
                // The window as Add Insurance opens it (FormInsPlan_Load's new-plan and new-patient-plan settings).
                let mut w = if w.is_new_plan || w.is_new_pat_plan { reopen_as_new(&mut s, n(1), w.is_new_plan, w.is_new_pat_plan) } else { w };
                if a[4] == "1" {
                    w.change_all = true;
                } else if a[4] == "0" {
                    w.change_all = false;
                }
                let set = |v: &str, f: &mut String| {
                    if v != "-" {
                        *f = v.to_string();
                    }
                };
                set(&a[5], &mut w.subscriber_id);
                set(&a[6], &mut w.date_effective);
                set(&a[7], &mut w.date_term);
                if a[8] != "-" {
                    w.relationship = Some(a[8].parse().unwrap());
                }
                set(&a[9], &mut w.ordinal);
                set(&a[10], &mut w.pat_id);
                if a[11] != "-" {
                    w.pending = a[11] == "1";
                }
                if a[12] != "-" {
                    w.release = a[12] == "1";
                }
                if a[13] != "-" {
                    w.assign = a[13] == "1";
                }
                set(&a[14], &mut w.plan.car.name);
                set(&a[15], &mut w.plan.plan.group_num);
                match s.pat_plan_save(&mut w, &[]) {
                    Ok(PlanSave::Saved) => println!("save|OK"),
                    Ok(PlanSave::Ask(_, q)) => println!("save|ask {q}"),
                    Err(e) => println!("save|None {}", e.0),
                }
            }
            "cancel" => {
                let w = reopen_as_new(&mut s, n(1), a[2] == "1", a[3] == "1");
                s.pat_plan_cancel(&w).unwrap();
                println!("cancel|ok");
            }
            _ => {}
        }
    }
}

/// The window opened with Add Insurance's flags (fam_add_ins opens it so; here it is opened again on the rows the
/// add step made).
fn reopen_as_new(s: &mut Session, pat_plan_num: i64, new_plan: bool, new_pat_plan: bool) -> cd_core::acct_ins::PatPlanEdit {
    s.pat_plan_open_as(pat_plan_num, new_plan, new_pat_plan).unwrap()
}
