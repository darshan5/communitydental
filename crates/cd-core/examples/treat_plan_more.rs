//! The Treatment Plan module's Discount, Update Fees, Plan Appt and saved plan edit as
//! D:\Code\test\opendental\scripts\oracle\TPEditRef.cs runs them in 24.3 (cdtest only), with the same output. The rows
//! they write are compared from the database after each run.
//!   setup | cleanup                     fixtures: patient 9726 (subscription and patient plan 9726 on plan 6),
//!                                       procedures 997726-997729 (997729 linked to ortho), saved plan 9727 with lines
//!   discount <percent> <overwrite Y/N> <procs>        ASK | SKIP n | MSG
//!   update <pat>                        (rows)
//!   planappt <pat> <procs>              APT n | MSG
//!   planok <apt> <pat>                  (rows)
//!   savededit <tp> <heading> <date> <note> <presenter|0> <clearsig Y/N>   MSG
//!   saveddel <tp>
use cd_core::open;
use cd_db::Settings;

pub const SETUP: &[&str] = &[
    "INSERT INTO patient (PatNum,LName,FName,MiddleI,Preferred,Guarantor,PatStatus,PriProv,SecProv,BillingType,Birthdate,Gender,PlannedIsDone,SiteNum) VALUES (9726,'Zztp','Ann','','',9726,0,1,2,40,'1980-05-01',1,1,0)",
    "INSERT INTO inssub (InsSubNum,PlanNum,Subscriber,DateEffective,DateTerm,ReleaseInfo,AssignBen,SubscriberID,BenefitNotes,SubscNote) VALUES (9726,6,9726,'2020-01-01','0001-01-01',1,1,'ZZTP1','','')",
    "INSERT INTO patplan (PatPlanNum,PatNum,Ordinal,IsPending,Relationship,PatID,InsSubNum,OrthoAutoFeeBilledOverride,OrthoAutoNextClaimDate) VALUES (9726,9726,1,0,0,'',9726,-1,'0001-01-01')",
    "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateTP,BaseUnits,UnitQty,Discount) VALUES (997726,9726,'2027-01-05',1,1,1,25,'','','2027-01-05',0,1,0),(997727,9726,'2027-01-05',2,1,2,30,'','','2027-01-05',0,1,0),(997728,9726,'2027-01-05',33.33,6,2,26,'','','2027-01-05',0,1,5),(997729,9726,'2027-01-05',80,1,1,25,'','','2027-01-05',0,1,0)",
    "INSERT INTO orthoproclink (OrthoProcLinkNum,OrthoCaseNum,ProcNum,SecDateTEntry,SecUserNumEntry,ProcLinkType) VALUES (9726,0,997729,NOW(),1,0)",
    "INSERT INTO treatplan (TreatPlanNum,PatNum,DateTP,Heading,Note,Signature,SigIsTopaz,ResponsParty,DocNum,TPStatus,SecUserNumEntry,SecDateEntry,UserNumPresenter,TPType,SignaturePractice,DateTSigned,DateTPracticeSigned,SignatureText,SignaturePracticeText,MobileAppDeviceNum) VALUES (9727,9726,'2027-01-06','Zztp Saved','old note','abc',0,0,0,0,1,'2027-01-06',0,0,'xyz','2027-01-06 10:00:00','2027-01-06 10:00:00','Ann','Doc',0)",
    "INSERT INTO proctp (ProcTPNum,TreatPlanNum,PatNum,ProcNumOrig,ItemOrder,Priority,ToothNumTP,Surf,ProcCode,Descript,FeeAmt,PriInsAmt,SecInsAmt,PatAmt,Discount,Prognosis,Dx,ProcAbbr,SecUserNumEntry,SecDateEntry,FeeAllowed,TaxAmt,ProvNum,DateTP,ClinicNum,CatPercUCR) VALUES (9727,9727,9726,997726,0,0,'','','D0120','exam',1,0,0,1,0,'','','',1,'2027-01-06',0,0,1,'2027-01-06',0,0)",
];

pub const CLEANUP: &[&str] = &[
    "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = 9726",
    "DELETE FROM claimproc WHERE PatNum = 9726",
    "DELETE FROM procedurelog WHERE PatNum = 9726",
    "DELETE FROM orthoproclink WHERE OrthoProcLinkNum = 9726",
    "DELETE FROM histappointment WHERE PatNum = 9726",
    "DELETE FROM appointment WHERE PatNum = 9726",
    "DELETE FROM proctp WHERE PatNum = 9726",
    "DELETE FROM treatplanattach WHERE TreatPlanNum IN (SELECT TreatPlanNum FROM treatplan WHERE PatNum = 9726)",
    "DELETE FROM treatplan WHERE PatNum = 9726",
    "DELETE FROM patplan WHERE PatPlanNum = 9726",
    "DELETE FROM inssub WHERE InsSubNum = 9726",
    "DELETE FROM patient WHERE PatNum = 9726",
];

fn nums(a: &str) -> Vec<i64> {
    if a == "-" { vec![] } else { a.split(',').map(|x| x.parse().unwrap()).collect() }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    // The Admin session without a log-on entry (the reference sets Security.CurUser the same way).
    let mut db = open(&settings).unwrap();
    let user = db.select::<cd_model::Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups: Vec<i64> = db.select::<cd_model::UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    let mut s = cd_core::Session { db, user, groups, today_override: None };
    let a: Vec<&str> = args.iter().map(|x| x.as_str()).collect();
    match a[0] {
        "setup" | "cleanup" => {
            for q in if a[0] == "setup" { SETUP } else { CLEANUP } {
                s.db.execute(q, ()).unwrap();
            }
        }
        "discount" => {
            let procs = match s.tp_discount_start(Some(cd_model::TreatPlanStatus::Active), &nums(a[3])) {
                Ok(p) => p,
                Err(e) => return println!("MSG {}", e.0.replace("\r\n", "\\r\\n")),
            };
            match s.tp_discount_save(&procs, a[1], a[2] == "Y") {
                Ok(cd_core::treat_plan_more::TpDiscountDone::AskOverwrite) => println!("ASK"),
                Ok(cd_core::treat_plan_more::TpDiscountDone::Saved { ortho_skipped }) => println!("SKIP {ortho_skipped}"),
                Err(e) => println!("MSG {}", e.0),
            }
        }
        "update" => s.tp_update_fees(a[1].parse().unwrap()).unwrap(),
        "planappt" => match s.tp_plan_appt_start(a[1].parse().unwrap(), Some(cd_model::TreatPlanStatus::Active), &nums(a[2])) {
            Ok(n) => println!("APT {n}"),
            Err(e) => println!("MSG {}", e.0.replace("\r\n", "\\r\\n")),
        },
        "planok" => s.tp_plan_appt_after_ok(a[1].parse().unwrap(), a[2].parse().unwrap()).unwrap(),
        "savededit" | "saveddel" => {
            let plan = s.db.select_one::<cd_model::TreatPlan>(a[1].parse::<i64>().unwrap()).unwrap().unwrap();
            let mut e = s.tp_saved_edit_open(plan).unwrap();
            if a[0] == "saveddel" {
                s.tp_saved_edit_delete(&e).unwrap();
                return;
            }
            if a[6] == "Y" {
                e.clear_signature();
            }
            let presenter: i64 = a[5].parse().unwrap();
            e.presenter = if presenter == 0 { None } else { s.db.select_one::<cd_model::Userod>(presenter).unwrap() };
            if !e.save_enabled() {
                return println!("MSG save disabled");
            }
            if let Err(x) = s.tp_saved_edit_save(&mut e, a[2], a[3], a[4]) {
                println!("MSG {}", x.0);
            }
        }
        _ => panic!("unknown"),
    }
}
