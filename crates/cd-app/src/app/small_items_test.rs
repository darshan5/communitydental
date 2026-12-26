//! Small items built from the NOT_BUILT audit, on cdtest with fixtures of our own (patients 9750 and 9751,
//! appointment 99750, rows named Zzsmall...): Lists > Zip Codes, State Abbreviations, Counties (with a patient's
//! county renamed and the in-use refusal), Contacts and Referrals; the fee schedule window's Use Global Fees questions;
//! the Edit Appointment window's colour (none, a picked colour, the appointment type's colour). Everything the test adds
//! is removed afterwards, also when it fails part way.
use super::super::shell::Main;
use super::super::{App, Screen};
use super::{ContactEdit, StateEdit};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9750;
const PAT_COUNTY: i64 = 9751;
const APT: i64 = 99750;
const TYPE_NAME: &str = "Zzsmalltype";

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-small-items");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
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
fn press(h: &mut Ui, label: &str) {
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
/// Clicks the control labelled `target` in the same row as, and to the right of, the label `row` (the Edit Appointment
/// window has several "none" controls).
fn click_in_row(h: &mut Ui, row: &str, target: &str) {
    h.run_steps(3);
    let r = h.get_all_by_label(row).map(|n| n.rect()).min_by(|a, b| a.min.x.total_cmp(&b.min.x)).unwrap_or_else(|| panic!("no {row}"));
    let node = h
        .query_all_by(|n| n.label().as_deref() == Some(target) || n.value().as_deref() == Some(target))
        .filter(|n| (n.rect().center().y - r.center().y).abs() < 9.0 && n.rect().min.x > r.min.x)
        .min_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x))
        .unwrap_or_else(|| panic!("no {target} beside {row}"));
    node.click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> String {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r.iter().map(|v| v.as_str().to_string()).collect::<Vec<_>>().join("|")).unwrap_or_default()
}
fn has(h: &Ui, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}
fn notice(h: &mut Ui) -> String {
    main(h).lists_more.notice.clone().unwrap_or_default()
}

struct Guard {
    start: String,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let start = d.rows("SELECT NOW()", ()).unwrap()[0][0].as_str().to_string();
        let g = Guard { start };
        g.clean();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17".to_string(),
            format!("UPDATE kp SET PatNum={PAT},Guarantor={PAT},LName='Zzsmallkit',FName='Ann',SuperFamily=0,County=''"),
            "INSERT INTO patient SELECT * FROM kp".into(),
            format!("UPDATE kp SET PatNum={PAT_COUNTY},Guarantor={PAT_COUNTY},FName='Cal',County='Zzsmallcounty'"),
            "INSERT INTO patient SELECT * FROM kp".into(),
            "CREATE TEMPORARY TABLE ka AS SELECT * FROM appointment WHERE AptNum=11".into(),
            format!("UPDATE ka SET AptNum={APT},PatNum={PAT},AptStatus=1,AptDateTime='2027-03-03 07:00:00',ColorOverride=-16776961,NextAptNum=0,AppointmentTypeNum=0"),
            "INSERT INTO appointment SELECT * FROM ka".into(),
            // ApptsRequireProc: a procedure on the appointment.
            format!("INSERT INTO procedurelog (ProcNum,PatNum,AptNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,DateTP,UnitQty) VALUES (997750,{PAT},{APT},'2027-03-03',70,1,1,28,'2026-12-26',1)"),
            format!("INSERT INTO appointmenttype (AppointmentTypeName,AppointmentTypeColor,ItemOrder,IsHidden,Pattern,CodeStr) VALUES ('{TYPE_NAME}',-65536,99,0,'','')"),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM zipcode WHERE City LIKE 'Zzsmall%'".to_string(),
            "DELETE FROM stateabbr WHERE Description LIKE 'Zzsmall%'".into(),
            "DELETE FROM county WHERE CountyName LIKE 'Zzsmall%'".into(),
            "DELETE FROM contact WHERE LName LIKE 'Zzsmall%'".into(),
            format!("DELETE FROM appointmenttype WHERE AppointmentTypeName='{TYPE_NAME}'"),
            format!("DELETE FROM appointment WHERE AptNum={APT}"),
            format!("DELETE FROM claimproc WHERE PatNum={PAT}"),
            format!("DELETE FROM procedurelog WHERE PatNum={PAT}"),
            format!("DELETE FROM histappointment WHERE AptNum={APT}"),
            format!("DELETE FROM patientnote WHERE PatNum IN ({PAT},{PAT_COUNTY})"),
            format!("DELETE FROM patient WHERE PatNum IN ({PAT},{PAT_COUNTY})"),
            format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN ({PAT},{PAT_COUNTY})"),
        ] {
            let _ = d.execute(&sql, ());
        }
        // The Setup log entries the Counties menu item and State Abbreviations' Add write, from this run only.
        let _ = d.execute(
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PermType=? AND l.LogText IN ('Counties','StateAbbrs') AND l.LogDateTime >= ?",
            (cd_model::EnumPermType::Setup.0, self.start.as_str()),
        );
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn small_items_lists_fees_and_appointment_colour() {
    let _g = Guard::new();
    let mut h = started();

    // ---- Zip Codes: blank refused, Add, the ZipCodes signal on closing, Delete after the question. ----
    let sig_before = one(&mut h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
    main(&mut h).lists_zips_open();
    h.run_steps(3);
    assert!(has(&h, "Zip Codes"), "the Zip Codes window");
    press(&mut h, "Add");
    assert!(has(&h, "Add Zip Code"), "the Add Zip Code window");
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "City,State, or Zip Cannot be left blank");
    press(&mut h, "OK");
    {
        let e = main(&mut h).lists_more.zip_edit.as_mut().unwrap();
        e.digits = "00071".into();
        e.city = "Zzsmallcity".into();
        e.state = "ZQ".into();
        e.frequent = true;
    }
    press(&mut h, "Save");
    assert!(main(&mut h).lists_more.zip_edit.is_none(), "saved: {}", notice(&mut h));
    assert_eq!(one(&mut h, "SELECT ZipCodeDigits,State,IsFrequent FROM zipcode WHERE City='Zzsmallcity'"), "00071|ZQ|1");
    let i = main(&mut h).lists_more.zips.as_ref().unwrap().list.iter().position(|z| z.city == "Zzsmallcity").unwrap();
    main(&mut h).lists_more.zips.as_mut().unwrap().sel = Some(i);
    press(&mut h, "Delete");
    assert!(has(&h, "Delete Zipcode?"));
    press(&mut h, "OK");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM zipcode WHERE City='Zzsmallcity'"), "0");
    press(&mut h, "Close");
    assert!(main(&mut h).lists_more.zips.is_none());
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum > {sig_before} AND IType=24")), "1", "the ZipCodes signal");

    // ---- State Abbreviations: Add writes the StateAbbrs log entry, blank refused, Save, Delete. ----
    main(&mut h).lists_states_open();
    h.run_steps(3);
    press(&mut h, "Add");
    assert!(has(&h, "State Abbreviation Edit"));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE LogText='StateAbbrs' AND LogDateTime >= '{}'", _g.start)), "1");
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "Description cannot be blank.");
    press(&mut h, "OK");
    {
        let e = main(&mut h).lists_more.state_edit.as_mut().unwrap();
        e.description = "Zzsmallstate".into();
        e.text_abbr = "ZQ".into();
    }
    press(&mut h, "Save");
    let num: i64 = one(&mut h, "SELECT StateAbbrNum FROM stateabbr WHERE Description='Zzsmallstate' AND Abbr='ZQ'").parse().unwrap();
    let a = main(&mut h).lists_more.states.as_ref().unwrap().list.iter().find(|a| a.state_abbr_num == num).cloned().unwrap();
    main(&mut h).lists_more.state_edit = Some(StateEdit { description: a.description.clone(), text_abbr: a.abbr.clone(), med_len: String::new(), abbr: a });
    press(&mut h, "Delete");
    assert!(has(&h, "Delete State Abbr?"));
    press(&mut h, "OK");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM stateabbr WHERE StateAbbrNum={num}")), "0");
    press(&mut h, "OK");
    assert!(main(&mut h).lists_more.states.is_none());

    // ---- Counties: the Setup log entry, the in-use refusal, a duplicate refused, a rename carried to the patient. ----
    main(&mut h).lists_counties_open();
    h.run_steps(3);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE LogText='Counties' AND LogDateTime >= '{}'", _g.start)), "1");
    press(&mut h, "Add");
    {
        let e = main(&mut h).lists_more.county_edit.as_mut().unwrap();
        e.name = "Zzsmallcounty".into();
        e.code = "77".into();
    }
    press(&mut h, "Save");
    assert_eq!(one(&mut h, "SELECT CountyCode FROM county WHERE CountyName='Zzsmallcounty'"), "77");
    assert!(has(&h, "Zzsmallcounty, 77"), "the list line: name, code");
    press(&mut h, "Add");
    main(&mut h).lists_more.county_edit.as_mut().unwrap().name = "Zzsmallcounty".into();
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "County name already exists. Duplicate not allowed.");
    press(&mut h, "OK");
    press(&mut h, "Cancel");
    let i = main(&mut h).lists_more.counties.as_ref().unwrap().list.iter().position(|c| c.county_name == "Zzsmallcounty").unwrap();
    main(&mut h).lists_more.counties.as_mut().unwrap().sel = Some(i);
    press(&mut h, "Remove");
    assert_eq!(notice(&mut h), "Cannot delete County because it is already in use by the following patients: \rZzsmallkit, Cal");
    press(&mut h, "OK");
    let c = main(&mut h).lists_more.counties.as_ref().unwrap().list[i].clone();
    main(&mut h).lists_more.county_edit = Some(super::CountyEdit { name: "Zzsmallcounty2".into(), code: c.county_code.clone(), county: c });
    press(&mut h, "Save");
    assert_eq!(one(&mut h, &format!("SELECT County FROM patient WHERE PatNum={PAT_COUNTY}")), "Zzsmallcounty2", "the rename reaches the patient");
    main(&mut h).session.db.execute(&format!("UPDATE patient SET County='' WHERE PatNum={PAT_COUNTY}"), ()).unwrap();
    let i = main(&mut h).lists_more.counties.as_ref().unwrap().list.iter().position(|c| c.county_name == "Zzsmallcounty2").unwrap();
    main(&mut h).lists_more.counties.as_mut().unwrap().sel = Some(i);
    press(&mut h, "Remove");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM county WHERE CountyName LIKE 'Zzsmall%'"), "0");
    press(&mut h, "Close");

    // ---- Contacts: the visible categories, Add in the chosen category, last name required, Delete. ----
    main(&mut h).lists_contacts_open();
    h.run_steps(3);
    let cats: Vec<String> = main(&mut h).lists_more.contacts.as_ref().unwrap().cats.iter().map(|d| d.item_name.clone()).collect();
    assert!(!cats.iter().any(|c| c == "Pharmacies"), "hidden categories are left out: {cats:?}");
    press(&mut h, "Add");
    press(&mut h, "Save");
    assert_eq!(notice(&mut h), "Last Name cannot be blank.");
    press(&mut h, "OK");
    {
        let e = main(&mut h).lists_more.contact_edit.as_mut().unwrap();
        e.l_name = "Zzsmallcontact".into();
        e.f_name = "Dee".into();
        e.wk_phone = "(555)555-0100".into();
    }
    press(&mut h, "Save");
    let cat = main(&mut h).lists_more.contacts.as_ref().unwrap().cats[0].def_num;
    assert_eq!(one(&mut h, "SELECT Category,FName,WkPhone FROM contact WHERE LName='Zzsmallcontact'"), format!("{cat}|Dee|(555)555-0100"));
    assert!(has(&h, "Zzsmallcontact"), "in the grid");
    let ct = main(&mut h).lists_more.contacts.as_ref().unwrap().list.iter().find(|c| c.l_name == "Zzsmallcontact").cloned().unwrap();
    main(&mut h).lists_more.contact_edit = Some(ContactEdit {
        cat: Some(0),
        l_name: ct.l_name.clone(),
        f_name: ct.f_name.clone(),
        wk_phone: ct.wk_phone.clone(),
        fax: ct.fax.clone(),
        notes: ct.notes.clone(),
        contact: ct,
    });
    press(&mut h, "Delete");
    assert!(has(&h, "Delete contact"));
    press(&mut h, "OK");
    assert_eq!(one(&mut h, "SELECT COUNT(*) FROM contact WHERE LName='Zzsmallcontact'"), "0");
    press(&mut h, "Close");

    // ---- Referrals: the list not in selection mode; OK only closes. ----
    main(&mut h).referrals_list_open();
    h.run_steps(3);
    assert!(has(&h, "Select Referral"), "the referral list");
    press(&mut h, "OK");
    assert!(main(&mut h).referrals.select.is_none(), "OK closes without a pick");

    // ---- Fee schedule: Use Global Fees asks Yes/No; No puts the box back. ----
    let list = main(&mut h).session.fee_scheds_open().unwrap();
    let e = main(&mut h).session.fee_sched_edit_open(&list, None);
    main(&mut h).setup_fees.scheds = Some(list);
    main(&mut h).setup_fees.sched_edit = Some(e);
    h.run_steps(3);
    h.get_by_label("Use Global Fees").click();
    h.run_steps(3);
    assert!(h.query_all_by_label_contains("Unchecking this option will allow:").next().is_some(), "the unchecking question");
    press(&mut h, "No");
    assert!(main(&mut h).setup_fees.sched_edit.as_ref().unwrap().global, "No keeps it global");
    h.get_by_label("Use Global Fees").click();
    h.run_steps(3);
    press(&mut h, "Yes");
    assert!(!main(&mut h).setup_fees.sched_edit.as_ref().unwrap().global, "Yes unchecks it");
    main(&mut h).setup_fees.sched_edit = None;
    main(&mut h).setup_fees.scheds = None;
    h.run_steps(2);

    // ---- Edit Appointment: none clears the colour; the appointment type's colour; Save writes it. ----
    let form = super::super::appt_edit::ApptEditForm::open(&mut main(&mut h).session, APT).unwrap();
    main(&mut h).appt_edit = Some(Box::new(form));
    h.run_steps(3);
    assert_eq!(main(&mut h).appt_edit.as_ref().unwrap().changes.color_override, -16776961);
    click_in_row(&mut h, "Color", "none");
    assert_eq!(main(&mut h).appt_edit.as_ref().unwrap().changes.color_override, 0, "none clears the colour");
    press(&mut h, "Save");
    if main(&mut h).appt_edit.is_some() {
        let labels: Vec<String> = h.query_all_by_role(Role::Label).filter_map(|n| egui_kittest::kittest::NodeT::accesskit_node(&n).value().map(|v| v.to_string())).collect();
        eprintln!("DEBUG labels: {labels:?}");
    }
    assert!(main(&mut h).appt_edit.is_none(), "saved and closed: {:?}", h.state().message);
    assert_eq!(one(&mut h, &format!("SELECT ColorOverride FROM appointment WHERE AptNum={APT}")), "0");
    let form = super::super::appt_edit::ApptEditForm::open(&mut main(&mut h).session, APT).unwrap();
    main(&mut h).appt_edit = Some(Box::new(form));
    h.run_steps(3);
    let tnum: i64 = one(&mut h, &format!("SELECT AppointmentTypeNum FROM appointmenttype WHERE AppointmentTypeName='{TYPE_NAME}'")).parse().unwrap();
    // Choosing the type in its box (the same path the combo box takes).
    let types = main_types(&mut h, tnum);
    main(&mut h).appt_edit.as_mut().unwrap().edit.appt_types = types;
    click_in_row(&mut h, "Appointment Type", "none"); // the type box shows "none"
    h.get_by_label(TYPE_NAME).click();
    h.run_steps(3);
    assert_eq!(main(&mut h).appt_edit.as_ref().unwrap().changes.color_override, -65536, "the type's colour");
    press(&mut h, "Save");
    assert!(main(&mut h).appt_edit.is_none(), "saved and closed: {:?}", h.state().message);
    assert_eq!(one(&mut h, &format!("SELECT ColorOverride,AppointmentTypeNum FROM appointment WHERE AptNum={APT}")), format!("-65536|{tnum}"));
}

/// The appointment types the window offers, with the test's type among them.
fn main_types(h: &mut Ui, tnum: i64) -> Vec<cd_model::AppointmentType> {
    let mut v = main(h).appt_edit.as_ref().unwrap().edit.appt_types.clone();
    if !v.iter().any(|t| t.appointment_type_num == tnum) {
        v.push(main(h).session.db.select_one::<cd_model::AppointmentType>(tnum).unwrap().unwrap());
    }
    v
}
