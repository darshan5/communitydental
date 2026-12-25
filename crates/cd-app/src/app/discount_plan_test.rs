//! Kittest for discount plans: Lists > Discount Plans (Add a plan), the Family module's Discount Plan button
//! (subscribe and save), the treatment plan rows with the discount, and Drop. Runs on cdtest with its own patient
//! (9890), fee schedule (9686) and the plan it adds (Zztestdpapp), and removes everything it made, also when it fails
//! part way: the subscription, procedures, plans, log entries with their hashes.
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use cd_model::{TreatPlanStatus, TreatPlanType};
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9890;
const SCHED: i64 = 9686;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard;

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        Guard::clean(&mut d);
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,PatStatus,Guarantor,PriProv,Address,City,State,Zip,HmPhone,BillingType) VALUES ({PAT},'Zztestdpapp','Dot',0,{PAT},1,'5 Elm','Salem','OR','97301','5035551000',0)"), ()).unwrap();
        d.execute(&format!("INSERT INTO feesched (FeeSchedNum,Description,FeeSchedType,ItemOrder,IsHidden,IsGlobal,SecUserNumEntry,SecDateEntry) VALUES ({SCHED},'Zztestdpapp Fees',0,99,0,1,0,'2026-01-01')"), ()).unwrap();
        d.execute(&format!("INSERT INTO fee (Amount,OldCode,FeeSched,UseDefaultFee,UseDefaultCov,CodeNum,ClinicNum,ProvNum,SecUserNumEntry,SecDateEntry) VALUES (50,'',{SCHED},0,0,1,0,0,0,'2026-01-01')"), ()).unwrap();
        Guard
    }

    fn clean(d: &mut cd_db::Db) {
        d.execute(&format!("DELETE FROM treatplanattach WHERE TreatPlanNum IN (SELECT TreatPlanNum FROM treatplan WHERE PatNum={PAT})"), ()).unwrap();
        d.execute(&format!("DELETE FROM treatplan WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM claimproc WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM adjustment WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM procedurelog WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM commlog WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM discountplansub WHERE PatNum={PAT}"), ()).unwrap();
        d.execute("DELETE FROM discountplan WHERE Description LIKE 'Zztestdpapp%'", ()).unwrap();
        d.execute(&format!("DELETE FROM fee WHERE FeeSched={SCHED}"), ()).unwrap();
        d.execute(&format!("DELETE FROM feesched WHERE FeeSchedNum={SCHED}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT} OR (l.PermType=209 AND l.LogText LIKE '%Zztestdpapp%')"), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        Guard::clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-discount");
    app.connect(Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() });
    let mut h = Harness::builder().with_size([1360.0, 900.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    h
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}
fn st(h: &mut Ui) -> &mut State {
    &mut main(h).discount_plans
}
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows_text(sql).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

#[test]
fn discount_plan_add_subscribe_tp_and_drop() {
    let _g = Guard::new();
    let mut h = started();
    // Lists > Discount Plans: Add, with the fee schedule and adjustment type chosen.
    main(&mut h).discount_plans_open();
    h.run_steps(3);
    press(&mut h, "Add");
    {
        let p = st(&mut h).plan.as_mut().expect("the plan window");
        p.description = String::new();
    }
    press(&mut h, "Save");
    assert_eq!(st(&mut h).notice.as_deref(), Some("Please enter a description."));
    st(&mut h).notice = None;
    h.run_steps(2);
    {
        let p = st(&mut h).plan.as_mut().unwrap();
        p.description = "Zztestdpapp Plan".into();
        p.annual_max = "100".into();
        p.freq[0] = "2".into();
        p.adj_index = p.adj_types.iter().position(|d| d.def_num == 328);
        assert!(p.adj_index.is_some(), "the Discount Plan adjustment type (328) is offered");
    }
    let sched = main(&mut h).session.db.select_one::<cd_model::FeeSched>(SCHED).unwrap();
    st(&mut h).plan.as_mut().unwrap().fee_sched = sched;
    press(&mut h, "Save");
    assert!(st(&mut h).plan.is_none(), "saved: {:?}", st(&mut h).notice);
    let plan_num: i64 = one(&mut h, "SELECT DiscountPlanNum FROM discountplan WHERE Description='Zztestdpapp Plan'").parse().unwrap();
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(FeeSchedNum,'|',DefNum,'|',AnnualMax,'|',ExamFreqLimit,'|',XrayFreqLimit) FROM discountplan WHERE DiscountPlanNum={plan_num}")), format!("{SCHED}|328|100|2|-1"));
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM securitylog WHERE PermType=209 AND LogText LIKE 'New discount plan added:%Zztestdpapp Plan%'"), "1");
    assert!(st(&mut h).list.as_ref().unwrap().rows.iter().any(|r| r.plan.discount_plan_num == plan_num));
    press(&mut h, "Close");
    assert!(st(&mut h).list.is_none());

    // A treatment-planned procedure before the plan: no discount yet.
    main(&mut h).session.db.execute(&format!("INSERT INTO procedurelog (PatNum,CodeNum,ProcStatus,ProcFee,ProvNum,ProcDate,DateTP,ToothNum,Surf,UnitQty,DiscountPlanAmt) VALUES ({PAT},1,1,70,1,CURDATE(),CURDATE(),'3','O',1,0)"), ()).unwrap();
    // Family: the Discount Plan button, the picker, then the subscription window's Save.
    main(&mut h).select_patient_num(PAT).unwrap();
    main(&mut h).discount_plan_family_button(PAT);
    h.run_steps(3);
    {
        let w = st(&mut h).list.as_mut().expect("the picker");
        w.sel = w.rows.iter().position(|r| r.plan.discount_plan_num == plan_num);
    }
    press(&mut h, "OK");
    assert!(st(&mut h).sub.as_ref().is_some_and(|e| e.is_new && e.plan.discount_plan_num == plan_num));
    st(&mut h).sub.as_mut().unwrap().date_effective = "1/1/2026".into();
    press(&mut h, "Save");
    assert!(st(&mut h).sub.is_none(), "saved: {:?}", st(&mut h).notice);
    assert_eq!(one(&mut h, &format!("SELECT CONCAT(DiscountPlanNum,'|',DateEffective) FROM discountplansub WHERE PatNum={PAT}")), format!("{plan_num}|2026-01-01"));
    assert_eq!(one(&mut h, &format!("SELECT DiscountPlanAmt FROM procedurelog WHERE PatNum={PAT}")), "20", "the procedure's discount");
    assert_eq!(one(&mut h, &format!("SELECT LogText FROM securitylog WHERE PatNum={PAT} AND PermType=161")), "The discount plan Zztestdpapp Plan was added.");
    // Adding insurance-less discount again is the same subscription; insurance would be refused.
    // The treatment plan: a discount plan, the discount in the insurance column.
    let m = main(&mut h);
    let module = m.session.tp_module(PAT).unwrap();
    let tp = module.plans.iter().find(|p| p.tp_status == TreatPlanStatus::Active).cloned().expect("the active plan");
    assert_eq!(tp.tp_type, TreatPlanType::Discount);
    let today = m.session.today();
    let rows = m.session.current_plan_rows(&module, &tp, today, Default::default()).unwrap();
    assert_eq!((rows[0].pri_ins, rows[0].pat), (20.0, 50.0));

    // The insurance grid's double click opens the subscription; Drop after "Drop Discount Plan?".
    main(&mut h).family = None;
    main(&mut h).discount_plan_family_grid(PAT, plan_num);
    h.run_steps(3);
    assert!(st(&mut h).sub.as_ref().is_some_and(|e| !e.is_new));
    press(&mut h, "Drop");
    assert!(st(&mut h).ask.as_ref().is_some_and(|(a, _)| *a == Ask::Drop));
    press(&mut h, "OK");
    assert!(st(&mut h).sub.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM discountplansub WHERE PatNum={PAT}")), "0");
    assert_eq!(one(&mut h, &format!("SELECT DiscountPlanAmt FROM procedurelog WHERE PatNum={PAT}")), "0", "dropped: no discount");
    assert_eq!(one(&mut h, &format!("SELECT TPType FROM treatplan WHERE PatNum={PAT} AND TPStatus=1")), "0", "the plans are insurance plans again");
    // A changed plan is noticed (another user's change).
    main(&mut h).discount_plan_family_grid(PAT, plan_num);
    assert_eq!(st(&mut h).notice.as_deref(), Some("Discount plan removed by another user."));
}
