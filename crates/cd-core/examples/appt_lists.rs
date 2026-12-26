//! The Confirmation List, ASAP List and appointment fields as
//! D:\Code\test\opendental\scripts\oracle\ApptListsRef.cs runs them in 24.3 (cdtest only), with the same output.
//!   setup | cleanup        fixtures: patients 9711-9713, appointments 99711-99715, procedures 997711-997712, recall 9711,
//!                          an AppointmentCreate log row for 99711
//!   confirm <from> <to> <prov> <clinic> <show 0-3> <status> <group Y/N>     rows
//!   addr <apts> <group Y/N>                                                  rows (and each card's message)
//!   setstatus <apts> <def>                                                   (rows)
//!   asap <prov> <site> <clinic> <statuses|-> <start|-> <end|->               rows
//!   asaprecalls <from|-> <to|-> <group Y/N> <prov> <reminders> <start|-> <end|->  rows
//!   asapremove <apts>                                                        (rows)
//!   fdsave <oldname|-> <name> <type> <pick|->                              MSG | OK n
//!   fddel <name>                                                             MSG | OK
//!   fields <apt>                                                             rows
//!   fieldset <apt> <name> <value|->                                          (rows)
use cd_core::open;
use cd_db::Settings;

pub const SETUP: &[&str] = &[
    "INSERT INTO patient (PatNum,LName,FName,MiddleI,Preferred,Guarantor,PatStatus,PriProv,SecProv,BillingType,Birthdate,Gender,Address,Address2,City,State,Zip,HmPhone,WkPhone,WirelessPhone,Email,PreferConfirmMethod,AddrNote,MedUrgNote,Premed,ClinicNum,SiteNum) VALUES \
     (9711,'Zzconf','Ann','Q','Annie',9711,0,1,0,40,'1970-03-02',1,'1 Elm St','Apt 2','Salem','OR','97301','5035551111','5035552222','5035553333','',7,'gate code 9','',0,0,0),\
     (9712,'Zzconf','Bob','','',9711,0,1,0,40,'2010-06-15',0,'1 Elm St','','Salem','OR','97301','5035551111','','','bob@example.com',5,'','',0,0,0),\
     (9713,'Zzother','Cal','','',9713,0,2,0,40,'1990-12-31',0,'9 Oak Ave','','Keizer','OR','97303','5035554444','','5035555555','',8,'','Allergic to latex',1,0,0)",
    "INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,Confirmed,Note,ProvNum,ProvHyg,AptDateTime,IsHygiene,ProcDescript,Priority,UnschedStatus,ClinicNum,DateTimeAskedToArrive) VALUES \
     (99711,9711,1,'//XX//',19,'first visit',1,0,'2027-03-02 09:00:00',0,'Ex',1,0,0,'0001-01-01'),\
     (99712,9712,1,'/XXX/',19,'',1,2,'2027-03-02 10:00:00',1,'Pro',0,0,0,'2027-03-02 09:45:00'),\
     (99713,9713,1,'XX',21,'bring x-rays',2,0,'2027-03-03 08:00:00',0,'',0,0,0,'0001-01-01'),\
     (99714,9713,6,'XXXX',0,'planned',2,0,'0001-01-01 00:00:00',0,'Crn',1,0,0,'0001-01-01'),\
     (99715,9711,5,'XXXXXX',0,'broken one',1,2,'2027-01-04 13:00:00',1,'Pro',1,93,0,'0001-01-01')",
    "INSERT INTO procedurelog (ProcNum,PatNum,AptNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateTP,BaseUnits,UnitQty) VALUES \
     (997711,9712,99712,'2027-03-02',50,1,2,26,'','','2027-03-02',0,1),(997712,9712,0,'2026-01-05',50,2,2,26,'','','2026-01-05',0,1)",
    "INSERT INTO recall (RecallNum,PatNum,DateDue,DatePrevious,RecallInterval,RecallStatus,Note,IsDisabled,DateDueCalc,RecallTypeNum,DisableUntilBalance,DisableUntilDate,DateScheduled,Priority,TimePatternOverride) VALUES \
     (9711,9713,'2027-01-10','2026-07-10',393216,0,'asap recall',0,'2027-01-10',1,0,'0001-01-01','0001-01-01',1,'')",
    "INSERT INTO securitylog (PermType,UserNum,LogDateTime,LogText,PatNum,CompName,FKey,LogSource,DefNum,DefNumError,DateTPrevious) VALUES (25,1,'2026-12-20 14:05:06','zzconf created',9711,'',99711,0,0,0,'0001-01-01')",
];

pub const CLEANUP: &[&str] = &[
    "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN (9711,9712,9713)",
    "DELETE FROM histappointment WHERE AptNum IN (99711,99712,99713,99714,99715)",
    "DELETE FROM apptfield WHERE AptNum IN (99711,99712,99713,99714,99715)",
    "DELETE FROM procedurelog WHERE ProcNum IN (997711,997712,997713)",
    "DELETE FROM appointment WHERE AptNum IN (99711,99712,99713,99714,99715)",
    "DELETE FROM recall WHERE RecallNum = 9711",
    "DELETE FROM patient WHERE PatNum IN (9711,9712,9713)",
    "DELETE FROM apptfielddef WHERE FieldName LIKE 'Zzaf%'",
];

fn nums(a: &str) -> Vec<i64> {
    if a == "-" { vec![] } else { a.split(',').map(|x| x.parse().unwrap()).collect() }
}

fn esc(s: &str) -> String {
    s.replace('\r', "\\r").replace('\n', "\\n")
}

fn dash(a: &str) -> String {
    if a == "-" { String::new() } else { a.to_string() }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<cd_model::Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups: Vec<i64> = db.select::<cd_model::UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    let mut s = cd_core::Session { db, user, groups, today_override: None };
    let a: Vec<&str> = args.iter().map(|x| x.as_str()).collect();
    let date = |t: &str| cd_core::format::parse_short_date(t).unwrap_or(chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
    match a[0] {
        "setup" | "cleanup" => {
            for q in if a[0] == "setup" { SETUP } else { CLEANUP } {
                s.db.execute(q, ()).unwrap();
            }
        }
        "confirm" => {
            let show: usize = a[5].parse().unwrap();
            let rows = s
                .confirm_list_table(date(a[1]), date(a[2]), a[3].parse().unwrap(), a[4].parse().unwrap(), matches!(show, 0 | 1), matches!(show, 0 | 2), matches!(show, 0 | 3), a[6].parse().unwrap(), a[7] == "Y")
                .unwrap();
            for r in rows {
                println!("{}\t{}", r.apt_num, r.cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
            }
        }
        "addr" => {
            let group = a[2] == "Y";
            let rows = s.confirm_addr_table(&nums(a[1]), group).unwrap();
            for r in &rows {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    r.apt_num, esc(&r.address), r.address2, r.city, r.clinic_num, r.email, esc(&r.fam_list), r.guar_l_name, r.f_name, r.l_name, r.middle_i, r.pat_nums, r.pat_num, r.preferred, r.state, r.zip
                );
                let appt = s.db.select_one::<cd_model::Appointment>(r.apt_num).unwrap().unwrap();
                let t = s.db.pref("ConfirmPostcardMessage").unwrap().unwrap_or_default();
                println!("MSG\t{}", esc(&s.build_appointment_message(&r.f_name, &r.preferred, r.clinic_num, &appt, &t).unwrap()));
            }
        }
        "setstatus" => s.confirm_set_status(&nums(a[1]), a[2].parse().unwrap()).unwrap(),
        "asap" => {
            let statuses: Vec<cd_model::ApptStatus> = nums(a[4]).into_iter().map(cd_model::ApptStatus).collect();
            let mut v = cd_core::appt_lists::AsapView {
                filter: cd_core::appt_lists::AsapFilter { prov_num: a[1].parse().unwrap(), site_num: a[2].parse().unwrap(), statuses, code_start: dash(a[5]), code_end: dash(a[6]), ..Default::default() },
                sites: Some(vec![]),
                ..Default::default()
            };
            let clinic: i64 = a[3].parse().unwrap();
            if clinic >= 0 {
                v.clinics = Some(vec![]);
                v.filter.clinic = Some(clinic);
            }
            s.asap_fill(&mut v).unwrap();
            for r in v.rows {
                println!("{}\t{}", r.appt.apt_num, r.cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
            }
        }
        "asaprecalls" => {
            let fields = ["Due Date", "Patient", "Age", "Type", "Interval", "#Remind", "LastRemind", "Contact", "Status", "Note", "BillingType"];
            let mut v = cd_core::appt_lists::AsapView {
                filter: cd_core::appt_lists::AsapFilter {
                    date_start: dash(a[1]),
                    date_end: dash(a[2]),
                    group_families: a[3] == "Y",
                    prov_num: a[4].parse().unwrap(),
                    reminders: a[5].parse().unwrap(),
                    code_start: dash(a[6]),
                    code_end: dash(a[7]),
                    ..Default::default()
                },
                recall_fields: fields.iter().map(|f| (f.to_string(), f.to_string(), 50)).collect(),
                ..Default::default()
            };
            s.asap_fill_recalls(&mut v).unwrap();
            for (n, _, cells) in v.recalls {
                println!("{}\t{}", n, cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
            }
        }
        "asapremove" => s.asap_remove_appts(&nums(a[1])).unwrap(),
        "fdsave" => {
            // fdsave <oldname|-> <name> <type> <pick|->: '-' adds a new def.
            let is_new = a[1] == "-";
            let mut def = if is_new {
                cd_model::ApptFieldDef { item_order: s.db.select::<cd_model::ApptFieldDef>("", ()).unwrap().len() as i32, ..Default::default() }
            } else {
                s.db.select::<cd_model::ApptFieldDef>("WHERE FieldName = ?", (a[1],)).unwrap().remove(0)
            };
            let ty = cd_model::ApptFieldType(a[3].parse().unwrap());
            match s.appt_field_def_save(&mut def, is_new, &dash(a[1]), a[2], ty, &dash(a[4]).replace('|', "\r\n")) {
                Ok(()) => println!("OK {}", if is_new { "new" } else { "upd" }),
                Err(e) => println!("MSG {}", esc(&e.0)),
            }
        }
        "fddel" => {
            let def = s.db.select::<cd_model::ApptFieldDef>("WHERE FieldName = ?", (a[1],)).unwrap().remove(0);
            match s.appt_field_def_delete(&def) {
                Ok(()) => println!("OK"),
                Err(e) => println!("MSG {}", esc(&e.0)),
            }
        }
        "fields" => {
            for r in s.appt_fields(a[1].parse().unwrap()).unwrap() {
                println!("{}\t{}\t{}", if r.appt_field_num > 0 { "set" } else { "-" }, r.field_name, esc(&r.field_value));
            }
        }
        "fieldset" => {
            let apt: i64 = a[1].parse().unwrap();
            let rows = s.appt_fields(apt).unwrap();
            let row = rows.iter().find(|r| r.field_name == a[2]).unwrap();
            let field = match s.appt_field_editor(apt, row).unwrap() {
                cd_core::appt_fields::ApptFieldEditor::Text(f) => f,
                cd_core::appt_fields::ApptFieldEditor::Pick(f, _, _) => f,
            };
            s.appt_field_save(&field, &dash(a[3])).unwrap();
        }
        x => panic!("unknown {x}"),
    }
}
