//! The Planned Tracker, Unscheduled List, Radiology list, Insurance Verification list and the lists' Setup windows as
//! D:\Code\test\opendental\scripts\oracle\ApptListsRef.cs runs them in 24.3 (cdtest only), with the same output.
//!   setup2 | cleanup2      fixtures: patients 9691-9694, appointments 99691-99699, procedures 997691-997693,
//!                          carriers/plans/subscribers/patient plans 9691-9692 with their insverify rows, code Zzrad
//!   track <order> <prov> <site> <clinic> <start|-> <end|-> <from|-> <to|->                rows
//!   unsched <order> <prov> <site> <broken Y/N> <clinic> <start|-> <end|-> <from|-> <to|->  rows
//!   undel <apts> <keep Y/N>                                                                (rows)
//!   rad <prov>  |  radok <procs>                                                           rows | (rows)
//!   ivgrid <tab> <sub> <user> <status> <carrier|-> <days a,b,c,d,e,f>                     rows
//!   ivverify <tab> <sub> <row> <pat|ins|both> <days>     (rows; these three list only carriers named Zzcarrier...)
//!   ivassign <tab> <rows> <user> <note|-> <days>                                           (rows)
//!   ivstatus <tab> <sub> <rows> <def> <note|-> <days>                                      (rows)
//!   ivcleanup <days standard> <days medicaid>                                              (rows)
//!   listsetup <unsched Y/N> <past|-> <future|->                                            MSG | OK
//!   ivsetup <8 days comma> <codes|-> <flags 5 chars Y/N>                                    MSG | OK
use cd_core::ins_verify::{IvView, PlanToVerify};
use cd_core::open;
use cd_db::Settings;

pub const SETUP: &[&str] = &[
    "INSERT INTO patient (PatNum,LName,FName,MiddleI,Preferred,Guarantor,PatStatus,PriProv,SecProv,BillingType,Birthdate,Gender,Address,City,State,Zip,SSN,ClinicNum,SiteNum) VALUES \
     (9691,'Zztrack','Ann','Q','',9691,0,1,0,40,'1970-03-02',1,'1 Elm St','Salem','OR','97301','123456789',0,0),\
     (9692,'Zztrack','Bob','','Bobby',9691,0,1,0,40,'2010-06-15',0,'1 Elm St','Salem','OR','97301','',0,0),\
     (9693,'Zzunsch','Cal','','',9693,1,2,0,40,'1990-12-31',0,'9 Oak Ave','Keizer','OR','97303','',0,0),\
     (9694,'Zzunsch','Dee','','',9694,2,2,0,40,'1985-01-01',1,'','','','','',0,0)",
    "INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,Confirmed,Note,ProvNum,ProvHyg,AptDateTime,IsHygiene,ProcDescript,Priority,UnschedStatus,ClinicNum,NextAptNum,DateTimeAskedToArrive,SecDateTEntry) VALUES \
     (99691,9691,6,'XXXX',0,'planned crown',1,0,'2026-11-01 00:00:00',0,'Crn',0,94,0,0,'0001-01-01','2026-10-01 09:00:00'),\
     (99692,9692,6,'XX',0,'',1,2,'0001-01-01 00:00:00',1,'Pro',0,0,0,0,'0001-01-01','2026-10-01 09:00:00'),\
     (99693,9691,6,'XX',0,'scheduled already',1,0,'2026-11-02 00:00:00',0,'Ex',0,92,0,0,'0001-01-01','2026-10-01 09:00:00'),\
     (99694,9691,1,'XXXX',19,'',1,0,'2026-12-20 10:00:00',0,'Ex',0,0,0,99693,'0001-01-01','2026-12-01 08:30:00'),\
     (99695,9692,3,'XXX',0,'call back in spring',1,0,'2026-10-05 09:00:00',0,'Pro',0,93,0,0,'0001-01-01','2026-09-01 09:00:00'),\
     (99696,9693,5,'XX',0,'',2,0,'2026-12-01 13:00:00',0,'',0,0,0,0,'0001-01-01','2026-11-01 09:00:00'),\
     (99697,9694,3,'XX',0,'archived pt',2,0,'2026-11-11 08:00:00',0,'',0,0,0,0,'0001-01-01','2026-11-01 09:00:00'),\
     (99698,9693,1,'XX',0,'',3,0,'2027-02-01 09:00:00',0,'Rad',0,0,0,0,'0001-01-01','2026-12-01 09:00:00'),\
     (99699,9692,1,'XX',0,'',1,0,CONCAT(CURDATE()+INTERVAL 2 DAY,' 14:30:00'),0,'Pro',0,0,0,0,'0001-01-01','2026-12-02 09:00:00')",
    "INSERT INTO procedurecode (ProcCode,Descript,AbbrDesc,ProcTime,ProcCat,IsRadiology) VALUES ('Zzrad','Zz radiograph series','ZzRad','/X/',73,1)",
    "INSERT INTO procedurelog (ProcNum,PatNum,AptNum,PlannedAptNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,DateTP,UnitQty,IsCpoe) VALUES \
     (997691,9691,0,99691,'2026-11-01',100,1,1,(SELECT CodeNum FROM procedurecode WHERE ProcCode='D0150'),'2026-11-01',1,0),\
     (997692,9692,99695,0,'2026-10-05',80,1,1,(SELECT CodeNum FROM procedurecode WHERE ProcCode='D1110'),'2026-10-05',1,0),\
     (997693,9693,99698,0,'2027-02-01',40,1,3,(SELECT CodeNum FROM procedurecode WHERE ProcCode='Zzrad'),'2027-02-01',1,0)",
    "INSERT INTO carrier (CarrierNum,CarrierName,Phone,Address,City,State,Zip,ElectID) VALUES (9691,'Zzcarrier Verify','5035550100','','','','',''),(9692,'Zzcarrier Two','','','','','','')",
    "INSERT INTO insplan (PlanNum,GroupName,GroupNum,PlanNote,CarrierNum,FilingCode,MonthRenew,HideFromVerifyList,EmployerNum) VALUES (9691,'Zz Group','G-9691','plan note',9691,0,0,0,0),(9692,'','',  '',9692,0,3,0,0)",
    "INSERT INTO inssub (InsSubNum,PlanNum,Subscriber,SubscriberID,DateEffective,DateTerm) VALUES (9691,9691,9691,'SUB9691','0001-01-01','0001-01-01'),(9692,9692,9692,'SUB9692','0001-01-01','0001-01-01')",
    "INSERT INTO patplan (PatPlanNum,PatNum,Ordinal,InsSubNum,Relationship) VALUES (9691,9691,1,9691,0),(9692,9692,1,9692,0)",
    "INSERT INTO insverify (DateLastVerified,UserNum,VerifyType,FKey,DefNum,DateLastAssigned,Note,DateTimeEntry,HoursAvailableForVerification) VALUES \
     ('0001-01-01',0,1,9691,0,'0001-01-01','','2026-12-01 08:00:00',0),('0001-01-01',0,2,9691,0,'0001-01-01','','2026-12-01 08:00:00',0),\
     ('2026-12-01',0,1,9692,283,'2026-10-01','old note','2026-09-01 08:00:00',0),('2026-01-05',0,2,9692,283,'2026-10-01','old note','2026-09-01 08:00:00',0)",
    "INSERT INTO histappointment (HistUserNum,HistDateTStamp,HistApptAction,ApptSource,AptNum,PatNum,AptStatus,AptDateTime,Pattern) VALUES (1,'2026-12-10 11:00:00',1,0,99694,9691,1,'2026-12-20 10:00:00','XXXX')",
];

pub const CLEANUP: &[&str] = &[
    "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum IN (9691,9692,9693,9694)",
    "DELETE FROM commlog WHERE PatNum IN (9691,9692,9693,9694)",
    "DELETE FROM histappointment WHERE AptNum BETWEEN 99691 AND 99699",
    "DELETE FROM insverifyhist WHERE InsVerifyNum IN (SELECT InsVerifyNum FROM insverify WHERE FKey IN (9691,9692) AND VerifyType IN (1,2))",
    "DELETE FROM insverify WHERE FKey IN (9691,9692) AND VerifyType IN (1,2)",
    "DELETE FROM patplan WHERE PatPlanNum IN (9691,9692)",
    "DELETE FROM inssub WHERE InsSubNum IN (9691,9692)",
    "DELETE FROM insplan WHERE PlanNum IN (9691,9692)",
    "DELETE FROM carrier WHERE CarrierNum IN (9691,9692)",
    "DELETE FROM procedurelog WHERE ProcNum IN (997691,997692,997693)",
    "DELETE FROM procedurecode WHERE ProcCode = 'Zzrad'",
    "DELETE FROM appointment WHERE AptNum BETWEEN 99691 AND 99699",
    "DELETE FROM patient WHERE PatNum IN (9691,9692,9693,9694)",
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

fn iv_view(s: &mut cd_core::Session, tab: &str, sub: &str, days: &str) -> IvView {
    let mut v = IvView::default();
    v.filter.tab = tab.parse().unwrap();
    v.filter.sub = sub.parse().unwrap();
    for (i, d) in days.split(',').enumerate() {
        v.filter.days[i] = d.to_string();
    }
    if v.filter.tab != 0 {
        v.filter.user_verify = 0;
    }
    // Only the fixtures' rows, so nothing else is written.
    v.filter.carrier = "Zzcarrier".into();
    s.ins_verify_fill(&mut v).unwrap();
    v
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<cd_model::Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups: Vec<i64> = db.select::<cd_model::UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    let mut s = cd_core::Session { db, user, groups, today_override: None };
    let a: Vec<&str> = args.iter().map(|x| x.as_str()).collect();
    let date = |t: &str| if t == "-" { chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap() } else { cd_core::format::parse_short_date(t).unwrap() };
    match a[0] {
        "setup2" | "cleanup2" => {
            for q in if a[0] == "setup2" { SETUP } else { CLEANUP } {
                s.db.execute(q, ()).unwrap();
            }
        }
        "track" => {
            let list = s.refresh_planned_tracker(a[1], a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap(), &dash(a[5]), &dash(a[6]), date(a[7]), date(a[8])).unwrap();
            // The cells as the window fills them.
            let mut v = cd_core::appt_lists2::ListView::default();
            let order = match a[1] { "status" => 0, "alph" => 1, _ => 2 };
            v.filter = cd_core::appt_lists2::ListFilter {
                order,
                prov_num: a[2].parse().unwrap(),
                site_num: a[3].parse().unwrap(),
                codes: if a[5] == "-" { String::new() } else { format!("{}-{}", a[5], a[6]) },
                date_from: if a[7] == "-" { String::new() } else { a[7].into() },
                date_to: if a[8] == "-" { String::new() } else { a[8].into() },
                ..Default::default()
            };
            v.sites = Some(vec![]);
            let clinic: i64 = a[4].parse().unwrap();
            if clinic >= 0 {
                v.clinics = Some(vec![]);
                v.filter.clinic = Some(clinic);
            }
            s.track_next_fill(&mut v).unwrap();
            assert_eq!(list.len(), v.rows.len());
            for r in v.rows {
                println!("{}\t{}", r.0.apt_num, r.1.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
            }
        }
        "unsched" => {
            let mut v = cd_core::appt_lists2::ListView::default();
            let order = match a[1] { "status" => 0, "alph" => 1, _ => 2 };
            v.filter = cd_core::appt_lists2::ListFilter {
                order,
                prov_num: a[2].parse().unwrap(),
                site_num: a[3].parse().unwrap(),
                show_broken: a[4] == "Y",
                codes: if a[6] == "-" { String::new() } else { format!("{}-{}", a[6], a[7]) },
                date_from: if a[8] == "-" { String::new() } else { a[8].into() },
                date_to: if a[9] == "-" { String::new() } else { a[9].into() },
                ..Default::default()
            };
            v.sites = Some(vec![]);
            let clinic: i64 = a[5].parse().unwrap();
            if clinic >= 0 {
                v.clinics = Some(vec![]);
                v.filter.clinic = Some(clinic);
            }
            s.unsched_fill(&mut v).unwrap();
            for r in v.rows {
                println!("{}\t{}", r.0.apt_num, r.1.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
            }
        }
        "undel" => {
            let appts: Vec<cd_model::Appointment> = nums(a[1]).into_iter().map(|n| s.db.select_one::<cd_model::Appointment>(n).unwrap().unwrap()).collect();
            s.unsched_delete(&appts, a[2] == "Y").unwrap();
        }
        "rad" => {
            for r in s.rad_orders_for(a[1].parse().unwrap()).unwrap().rows {
                println!("{}\t{}", r.0, r.2.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
            }
        }
        "radok" => s.rad_approve(&nums(a[1])).unwrap(),
        "ivgrid" => {
            let mut v = IvView::default();
            v.filter.tab = a[1].parse().unwrap();
            v.filter.sub = a[2].parse().unwrap();
            v.filter.user_verify = a[3].parse().unwrap();
            v.filter.status_filter = a[4].parse().unwrap();
            v.filter.carrier = dash(a[5]);
            for (i, d) in a[6].split(',').enumerate() {
                v.filter.days[i] = d.to_string();
            }
            s.ins_verify_fill(&mut v).unwrap();
            for r in &v.rows {
                let k = |x: &Option<cd_core::ins_verify::IvRec>| x.as_ref().map_or("-".to_string(), |r| r.iv.ins_verify_num.to_string());
                println!("{}\t{}\t{}\t{}", k(&r.obj.pat), k(&r.obj.plan), if r.obj.medicaid { "M" } else { "S" }, r.cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
            }
        }
        "ivverify" => {
            let mut v = iv_view(&mut s, a[1], a[2], a[5]);
            let o = v.rows[a[3].parse::<usize>().unwrap()].obj.clone();
            let what = match a[4] { "pat" => PlanToVerify::PatientEligibility, "ins" => PlanToVerify::InsuranceBenefits, _ => PlanToVerify::Both };
            match s.ins_verify_verify(&mut v, &o, what) {
                Ok(()) => println!("OK"),
                Err(e) => println!("MSG\t{}", e.0),
            }
        }
        "ivassign" => {
            let mut v = iv_view(&mut s, a[1], "0", a[5]);
            v.filter.user_assign = a[3].parse().unwrap();
            if v.filter.tab == 1 {
                v.filter.note_standard = dash(a[4]);
            } else {
                v.filter.note_medicaid = dash(a[4]);
            }
            let rows: Vec<usize> = nums(a[2]).into_iter().map(|x| x as usize).collect();
            s.ins_verify_assign(&mut v, &rows).unwrap();
        }
        "ivstatus" => {
            let mut v = iv_view(&mut s, a[1], a[2], a[6]);
            let rows: Vec<usize> = nums(a[3]).into_iter().map(|x| x as usize).collect();
            let note = if a[5] == "-" { None } else { Some(a[5].to_string()) };
            s.ins_verify_set_status(&mut v, &rows, a[4].parse().unwrap(), note).unwrap();
        }
        "ivcleanup" => {
            let today = s.today();
            s.ins_verify_cleanup(today, today + chrono::Duration::days(a[1].parse().unwrap()), today + chrono::Duration::days(a[2].parse().unwrap())).unwrap();
        }
        "listsetup" => match s.list_setup_save(a[1] == "Y", &dash(a[2]), &dash(a[3])) {
            Ok(()) => println!("OK"),
            Err(e) => println!("MSG\t{}", e.0),
        },
        "ivsetup" => {
            let mut v = s.ins_verify_setup_open().unwrap();
            for (i, d) in a[1].split(',').enumerate() {
                v.days[i] = if d == "_" { String::new() } else { d.to_string() };
            }
            let codes = nums(a[2]);
            for fc in v.filing_codes.iter_mut() {
                fc.2 = codes.contains(&fc.0);
            }
            let f: Vec<bool> = a[3].chars().map(|c| c == 'Y').collect();
            v.current_user = f[0];
            v.exclude_pat_verify = f[1];
            v.future_benefit_year = f[2];
            v.future_enrollment_year = f[3];
            if v.clones.is_some() {
                v.clones = Some(f[4]);
            }
            match s.ins_verify_setup_save(&v) {
                Ok(()) => println!("OK"),
                Err(e) => println!("MSG\t{}", e.0),
            }
        }
        x => panic!("unknown op {x}"),
    }
}
