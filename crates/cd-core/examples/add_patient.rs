//! Add Pt and Add Many from Select Patient, to compare with 24.3 (scripts/oracle/AddPtRef.cs): each line of the file
//! (tab-separated key=value, as AddPtRef reads them) is one Add Pt (`addpt`) or one Add Family save (`addall`). Writes
//! rows to cdtest; the compare script records and removes them. Prints the new PatNum (the guarantor for addall).
use cd_core::patient_add::family::FamSave;
use cd_core::patient_add::{EditSave, PatientEdit};
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;
use std::collections::HashMap;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    let user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.select::<UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    s.user = user;
    let args: Vec<String> = std::env::args().collect();
    for line in std::fs::read_to_string(&args[2]).unwrap().lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let a: HashMap<String, String> = line.split('\t').filter_map(|kv| kv.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect();
        let n = match args[1].as_str() {
            "addpt" => add_pt(&mut s, &a),
            "edit" => edit(&mut s, &a),
            _ => add_all(&mut s, &a),
        };
        println!("{n}");
    }
}

fn g<'a>(a: &'a HashMap<String, String>, k: &str) -> &'a str {
    a.get(k).map(|s| s.as_str()).unwrap_or("")
}

fn num(a: &HashMap<String, String>, k: &str, def: i64) -> i64 {
    a.get(k).and_then(|v| v.parse().ok()).unwrap_or(def)
}

fn add_pt(s: &mut Session, a: &HashMap<String, String>) -> i64 {
    let mut e: PatientEdit = s.add_pt_start(g(a, "lname"), g(a, "fname"), g(a, "chart"), g(a, "birth"), None).unwrap();
    if g(a, "cancel") == "1" {
        s.patient_edit_cancel(&e).unwrap();
        return e.pat.pat_num;
    }
    let p = &mut e.pat;
    if a.contains_key("l") {
        p.l_name = g(a, "l").into();
    }
    if a.contains_key("f") {
        p.f_name = g(a, "f").into();
    }
    p.middle_i = g(a, "mi").into();
    p.preferred = g(a, "pref").into();
    p.title = g(a, "title").into();
    p.salutation = g(a, "sal").into();
    p.pat_status = PatientStatus(num(a, "status", 0));
    p.gender = PatientGender(num(a, "gender", 2));
    p.position = PatientPosition(num(a, "position", 0));
    p.medicaid_id = g(a, "medicaid").into();
    p.wk_phone = g(a, "wk").into();
    p.wireless_phone = g(a, "wl").into();
    p.email = g(a, "email").into();
    p.chart_number = g(a, "chartno").into();
    p.school_name = g(a, "school").into();
    p.hm_phone = g(a, "hm").into();
    p.address = g(a, "addr").into();
    p.address2 = g(a, "addr2").into();
    p.city = g(a, "city").into();
    p.state = g(a, "st").into();
    p.country = String::new();
    p.zip = g(a, "zip").into();
    p.credit_type = g(a, "credit").into();
    p.addr_note = g(a, "addrnote").into();
    if a.contains_key("pri") {
        p.pri_prov = num(a, "pri", 0);
    }
    p.sec_prov = num(a, "sec", 0);
    p.fee_sched = num(a, "fee", 0);
    if a.contains_key("bill") {
        p.billing_type = num(a, "bill", 0);
    }
    p.county = g(a, "county").into();
    p.grade_level = PatientGrade(num(a, "grade", 0));
    p.urgency = TreatmentUrgency(num(a, "urgency", 0));
    p.prefer_contact_method = ContactMethod(num(a, "contact", 0));
    p.prefer_confirm_method = ContactMethod(num(a, "confirm", 0));
    p.prefer_recall_method = ContactMethod(num(a, "recall", 0));
    p.ward = g(a, "ward").into();
    if a.contains_key("student") {
        p.student_status = g(a, "student").into();
    }
    if a.contains_key("birth2") {
        e.birthdate = g(a, "birth2").into();
    }
    e.ssn = g(a, "ssn").into();
    e.txt_yes = g(a, "txt") == "Y";
    e.txt_no = g(a, "txt") == "N";
    e.employer = g(a, "employer").into();
    e.language = num(a, "lang", 0) as usize;
    e.first_visit = g(a, "first").into();
    e.arrive_early = g(a, "early").into();
    e.admit_date = g(a, "admit").into();
    e.discharge_date = g(a, "discharge").into();
    e.opt_out_text = g(a, "optsms") == "1";
    e.opt_out_email = g(a, "optemail") == "1";
    e.note.ice_name = g(a, "ice").into();
    e.note.ice_phone = g(a, "icephone").into();
    e.specialty = num(a, "spec", 0);
    let b = |k: &str, d: bool| a.get(k).map_or(d, |v| v == "1");
    e.restrict_sched = b("restrict", e.restrict_sched);
    e.same_arrive_early = b("sameearly", e.same_arrive_early);
    e.same_address = b("sameaddr", e.same_address);
    e.same_bill_prov = b("samebill", e.same_bill_prov);
    e.same_notes = b("samenotes", e.same_notes);
    e.same_email_phone = b("sameemail", e.same_email_phone);
    let mut yes = vec![];
    loop {
        match s.patient_edit_save(&mut e, &yes) {
            Ok(EditSave::Ask(q, _)) => yes.push(q),
            Ok(EditSave::Saved) => break,
            Err(_) => return -1,
        }
    }
    s.patient_added(e.pat.pat_num).unwrap();
    e.pat.pat_num
}

fn add_all(s: &mut Session, a: &HashMap<String, String>) -> i64 {
    let mut f = s.add_family_open("Zz", "", "", "").unwrap();
    for i in 0..5 {
        let p = format!("m{}", i + 1);
        let m = &mut f.m[i];
        m.l_name = g(a, &format!("{p}l")).into();
        m.f_name = g(a, &format!("{p}f")).into();
        m.birthdate = g(a, &format!("{p}birth")).into();
        m.ssn = g(a, &format!("{p}ssn")).into();
        m.email = g(a, &format!("{p}email")).into();
        m.wireless = g(a, &format!("{p}wl")).into();
        m.txt_yes = g(a, &format!("{p}txt")) == "Y";
        m.txt_no = g(a, &format!("{p}txt")) == "N";
        let gender = num(a, &format!("{p}gender"), -1);
        m.gender = (gender >= 0).then_some(PatientGender(gender));
        m.position = PatientPosition(num(a, &format!("{p}pos"), 1));
        if let Some(v) = a.get(&format!("{p}pri")) {
            m.pri_prov = v.parse().unwrap();
        }
        m.sec_prov = num(a, &format!("{p}sec"), 0) as usize;
        m.status = num(a, &format!("{p}status"), 0) as usize;
        if let Some(v) = a.get(&format!("{p}bill")) {
            m.billing = Some(v.parse().unwrap());
        }
        m.ins1 = g(a, &format!("{p}ins1")) == "1";
        m.ins2 = g(a, &format!("{p}ins2")) == "1";
    }
    f.hm_phone = g(a, "hm").into();
    f.address = g(a, "addr").into();
    f.address2 = g(a, "addr2").into();
    f.city = g(a, "city").into();
    f.state = g(a, "st").into();
    f.zip = g(a, "zip").into();
    f.addr_note = g(a, "addrnote").into();
    if a.contains_key("ref") {
        let n = num(a, "ref", 0);
        f.referral = s.db.select_one::<Referral>(n).unwrap();
    }
    for k in 0..2 {
        let n = k + 1;
        if let Some(plan) = a.get(&format!("plan{n}")) {
            s.add_family_pick_plan(&mut f, k, plan.parse().unwrap()).unwrap();
        }
        let b = &mut f.ins[k];
        b.subscriber = num(a, &format!("sub{n}"), 0) as usize;
        b.subscriber_id = g(a, &format!("subid{n}")).into();
        b.employer = g(a, &format!("emp{n}")).into();
        b.carrier = g(a, &format!("car{n}")).into();
        b.phone = g(a, &format!("phone{n}")).into();
        b.group_name = g(a, &format!("gname{n}")).into();
        b.group_num = g(a, &format!("gnum{n}")).into();
    }
    let mut yes = vec![];
    loop {
        match s.add_family_save(&mut f, &yes) {
            Ok(FamSave::Duplicate(i, _)) => yes.push(i),
            Ok(FamSave::Saved(n)) => return n,
            Err(e) => {
                eprintln!("{}", e.0);
                return -1;
            }
        }
    }
}

/// An existing patient's edit window (AddPtRef's `edit`): the buttons asked for, then Save with only the keys given
/// changed, answering yes to every question (delfuture=0 answers No).
fn edit(s: &mut Session, a: &HashMap<String, String>) -> i64 {
    let mut e: PatientEdit = s.patient_edit_open_existing(num(a, "pat", 0), true).unwrap();
    if g(a, "viewssn") == "1" {
        s.patient_edit_view_ssn(&mut e).unwrap();
    }
    if let Some(v) = a.get("gadd") {
        let parts: Vec<&str> = v.split(':').collect();
        let mut w = s.guardian_edit_open(&e, None).unwrap();
        s.guardian_pick(&e, &mut w, parts[0].parse().unwrap()).unwrap();
        w.relationship = Some(parts[1].parse().unwrap());
        w.is_guardian = parts[2] == "1";
        s.guardian_save(&mut e, &mut w).unwrap();
    }
    if a.contains_key("position") {
        e.pat.position = PatientPosition(num(a, "position", 0));
    }
    if g(a, "gdefaults") == "1" {
        if let Some(m) = s.guardian_defaults(&mut e).unwrap() {
            eprintln!("{m}");
        }
    }
    if a.contains_key("refattach") {
        s.patient_edit_attach_referral(&mut e, num(a, "refattach", 0)).unwrap();
    }
    if g(a, "cancel") == "1" {
        s.patient_edit_cancel(&e).unwrap();
        return e.pat.pat_num;
    }
    // The public health tab: the race window (everything removed, then the codes added and saved), the SOGI
    // combos, the responsible party and the site picked from the list.
    if let Some(v) = a.get("races") {
        use cd_core::patient_add::health;
        let mut w = s.race_window_open(&e.races).unwrap();
        let (nr, ne) = (w.race_pat.len(), w.eth_pat.len());
        health::race_window_remove(&mut w, &(0..nr).collect::<Vec<_>>(), &(0..ne).collect::<Vec<_>>());
        for code in v.split(',').filter(|c| !c.is_empty()) {
            let ri = w.race_all.iter().position(|c| c.cdcrec_code == code);
            let ei = w.eth_all.iter().position(|c| c.cdcrec_code == code);
            health::race_window_add(&mut w, ri, ei);
        }
        match health::race_window_save(&w) {
            Ok(r) => s.patient_edit_set_races(&mut e, r),
            Err(x) => {
                eprintln!("{}", x.0);
                return -1;
            }
        }
    }
    if a.contains_key("sexor") {
        e.sex_orientation = Some(num(a, "sexor", 0) as usize);
    }
    if let Some(v) = a.get("sexnote") {
        e.sex_orientation_note = v.clone();
    }
    if a.contains_key("genderid") {
        e.gender_identity = Some(num(a, "genderid", 0) as usize);
    }
    if let Some(v) = a.get("gendernote") {
        e.gender_identity_note = v.clone();
    }
    if a.contains_key("resp") {
        let n = num(a, "resp", 0);
        if n == 0 {
            s.patient_edit_clear_resp_party(&mut e);
        } else {
            s.patient_edit_pick_resp_party(&mut e, n).unwrap();
        }
    }
    if a.contains_key("sitepick") {
        s.patient_edit_pick_site(&mut e, num(a, "sitepick", 0)).unwrap();
    }
    let p = &mut e.pat;
    let set = |k: &str, f: &mut String| {
        if let Some(v) = a.get(k) {
            *f = v.clone();
        }
    };
    set("l", &mut p.l_name);
    set("f", &mut p.f_name);
    set("mi", &mut p.middle_i);
    set("pref", &mut p.preferred);
    set("wk", &mut p.wk_phone);
    set("wl", &mut p.wireless_phone);
    set("email", &mut p.email);
    set("chartno", &mut p.chart_number);
    set("hm", &mut p.hm_phone);
    set("addr", &mut p.address);
    set("addr2", &mut p.address2);
    set("city", &mut p.city);
    set("st", &mut p.state);
    set("zip", &mut p.zip);
    set("credit", &mut p.credit_type);
    set("addrnote", &mut p.addr_note);
    set("county", &mut p.county);
    set("ward", &mut p.ward);
    set("student", &mut p.student_status);
    if a.contains_key("status") {
        p.pat_status = PatientStatus(num(a, "status", 0));
    }
    if a.contains_key("gender") {
        p.gender = PatientGender(num(a, "gender", 0));
    }
    if a.contains_key("pri") {
        p.pri_prov = num(a, "pri", 0);
    }
    if a.contains_key("sec") {
        p.sec_prov = num(a, "sec", 0);
    }
    if a.contains_key("fee") {
        p.fee_sched = num(a, "fee", 0);
    }
    if a.contains_key("bill") {
        p.billing_type = num(a, "bill", 0);
    }
    if a.contains_key("pronoun") {
        e.note.pronoun = PronounPreferred(num(a, "pronoun", 0));
    }
    set("ice", &mut e.note.ice_name);
    set("birth2", &mut e.birthdate);
    set("ssn", &mut e.ssn);
    set("employer", &mut e.employer);
    set("early", &mut e.arrive_early);
    set("site", &mut e.site);
    if let Some(t) = a.get("txt") {
        e.txt_yes = t == "Y";
        e.txt_no = t == "N";
    }
    if a.contains_key("optsms") {
        e.opt_out_text = g(a, "optsms") == "1";
    }
    if a.contains_key("optemail") {
        e.opt_out_email = g(a, "optemail") == "1";
    }
    if a.contains_key("spec") {
        e.specialty = num(a, "spec", 0);
    }
    let b = |k: &str, d: bool| a.get(k).map_or(d, |v| v == "1");
    e.restrict_sched = b("restrict", e.restrict_sched);
    e.same_arrive_early = b("sameearly", e.same_arrive_early);
    e.same_address = b("sameaddr", e.same_address);
    e.same_address_super = b("samesuper", e.same_address_super);
    e.same_bill_prov = b("samebill", e.same_bill_prov);
    e.same_notes = b("samenotes", e.same_notes);
    e.same_email_phone = b("sameemail", e.same_email_phone);
    let mut yes = vec![];
    loop {
        match s.patient_edit_save(&mut e, &yes) {
            Ok(EditSave::Ask(q, _)) => {
                if q == cd_core::patient_add::EditAsk::DeleteFuture && g(a, "delfuture") == "0" {
                    return -1;
                }
                yes.push(q)
            }
            Ok(EditSave::Saved) => break,
            Err(x) => {
                eprintln!("{}", x.0);
                return -1;
            }
        }
    }
    e.pat.pat_num
}
