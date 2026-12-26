//! Edit Appointment's procedure tools as D:\Code\test\opendental\scripts\oracle\ApptEditRef.cs runs them in 24.3
//! (cdtest only), with the same output.
//!   setup | cleanup                     fixtures: patient 9761 (with subscription and patient plan 9761 on plan 6),
//!                                       appointment 99761, procedures 997761-997763, appointment types 9761-9762,
//!                                       lab case 9761, procedure code note 9761, quick-add definition 99761
//!   qa <apt> <def> <prov> <hyg>         ADDED n | MSG
//!   add <apt> <code> <prov>             ADDED | MSG
//!   type <apt> <type> <chosen|->        WARN, CHOSEN codes, PATTERN, LOCKED, COLOR
//!   pattern <apt> <prov> <hyg> <locked> <procs|->   PATTERN x | NULL
//!   delask <apt> <procs> | del <apt> <procs>        ASK / MSG lines
//!   lab <apt> <labcase> | labtext <apt>  TEXT
//!   plans <pat> <all Y/N> | labsel <apt> <unattached Y/N> | labedit <labcase>   ROW / field lines
use cd_core::open;
use cd_db::Settings;

fn esc(s: &str) -> String {
    s.replace('\r', "\\r").replace('\n', "\\n").replace('\t', "\\t")
}

pub const SETUP: &[&str] = &[
    "INSERT INTO patient (PatNum,LName,FName,MiddleI,Preferred,Guarantor,PatStatus,PriProv,SecProv,BillingType,Birthdate,Gender,PlannedIsDone,SiteNum) VALUES (9761,'Zzae','Amy','','',9761,0,1,2,40,'1980-05-01',1,0,0)",
    "INSERT INTO inssub (InsSubNum,PlanNum,Subscriber,DateEffective,DateTerm,ReleaseInfo,AssignBen,SubscriberID,BenefitNotes,SubscNote) VALUES (9761,6,9761,'2020-01-01','0001-01-01',1,1,'ZZAE1','','')",
    "INSERT INTO patplan (PatPlanNum,PatNum,Ordinal,IsPending,Relationship,PatID,InsSubNum,OrthoAutoFeeBilledOverride,OrthoAutoNextClaimDate) VALUES (9761,9761,1,0,0,'',9761,-1,'0001-01-01')",
    "INSERT INTO appointment (AptNum,PatNum,AptStatus,Pattern,Confirmed,Op,ProvNum,ProvHyg,AptDateTime,ClinicNum,IsHygiene,Note,ProcDescript,ProcsColored,PatternSecondary) VALUES (99761,9761,1,'//XX//',19,1,1,2,'2027-03-10 09:00:00',0,0,'','','','')",
    "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateTP,BaseUnits,UnitQty,DateEntryC,AptNum) VALUES (997761,9761,'2027-01-05',40,1,1,25,'','','2027-01-05',0,1,'2027-01-05',99761),(997762,9761,'2027-01-05',60,1,2,30,'','','2027-01-05',0,1,'2027-01-05',0),(997763,9761,'2027-01-05',30,1,2,26,'','','2027-01-05',0,1,'2027-01-05',0)",
    "INSERT INTO appointmenttype (AppointmentTypeNum,AppointmentTypeName,AppointmentTypeColor,ItemOrder,IsHidden,Pattern,CodeStr,CodeStrRequired,RequiredProcCodesNeeded,BlockoutTypes) VALUES (9761,'Zzae Recall',-16744448,90,0,'','T1356,T3541,T1254','',0,''),(9762,'Zzae Fixed',-65536,91,0,'//XXXX//','T1546','',0,'')",
    "INSERT INTO labcase (LabCaseNum,PatNum,LaboratoryNum,AptNum,PlannedAptNum,DateTimeDue,DateTimeCreated,DateTimeSent,ProvNum,Instructions,LabFee,InvoiceNum) VALUES (9761,9761,1,0,0,'2027-03-09 17:00:00','2027-02-01 10:15:00','2027-02-02 08:00:00',1,'Zzae crown',125.5,'INV-1')",
    "INSERT INTO proccodenote (ProcCodeNoteNum,CodeNum,ProvNum,Note,ProcTime,ProcStatus) VALUES (9761,30,2,'Zzae hyg note','/XXXX/',1)",
    "INSERT INTO definition (DefNum,Category,ItemOrder,ItemName,ItemValue,ItemColor,IsHidden) VALUES (99761,3,90,'Zzae tooth','T7956#8,T1546',0,0)",
];

pub const CLEANUP: &[&str] = &[
    "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.PatNum = 9761",
    "DELETE FROM claimproc WHERE PatNum = 9761",
    "DELETE FROM procnote WHERE PatNum = 9761",
    "DELETE FROM procedurelog WHERE PatNum = 9761",
    "DELETE FROM labcase WHERE PatNum = 9761",
    "DELETE FROM histappointment WHERE PatNum = 9761",
    "DELETE FROM appointment WHERE PatNum = 9761",
    "DELETE FROM patplan WHERE PatPlanNum = 9761",
    "DELETE FROM inssub WHERE InsSubNum = 9761",
    "DELETE FROM patient WHERE PatNum = 9761",
    "DELETE FROM appointmenttype WHERE AppointmentTypeNum IN (9761, 9762)",
    "DELETE FROM proccodenote WHERE ProcCodeNoteNum = 9761",
    "DELETE FROM definition WHERE DefNum = 99761",
];

fn nums(a: &str) -> Vec<i64> {
    if a == "-" {
        vec![]
    } else {
        a.split(',').map(|x| x.parse().unwrap()).collect()
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    // The Admin session without a log-on entry (the reference sets Security.CurUser the same way).
    let mut db = open(&settings).unwrap();
    let user = db.select::<cd_model::Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups: Vec<i64> = db.select::<cd_model::UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    let mut s = cd_core::Session { db, user, groups, today_override: None };
    let n = |i: usize| -> i64 { a[i].parse().unwrap() };
    match a[0].as_str() {
        "setup" | "cleanup" => {
            for q in CLEANUP {
                s.db.execute(q, ()).unwrap();
            }
            if a[0] == "setup" {
                for q in SETUP {
                    s.db.execute(q, ()).unwrap();
                }
            }
        }
        "qa" => {
            let e = s.appt_edit(n(1)).unwrap();
            let mut c = e.changes();
            c.prov_num = n(3);
            c.prov_hyg = n(4);
            let i = e.quick_add.iter().position(|d| d.def_num == n(2)).unwrap();
            match s.appt_quick_add(&e, &c, i) {
                Ok(v) => println!("ADDED {}", v.len()),
                Err(x) => println!("MSG {}", esc(&x.0)),
            }
        }
        "add" => {
            let e = s.appt_edit(n(1)).unwrap();
            let mut c = e.changes();
            c.prov_num = n(3);
            match s.appt_add_proc(&e, &c, n(2)) {
                Ok(_) => println!("ADDED"),
                Err(x) => println!("MSG {}", esc(&x.0)),
            }
        }
        "type" => {
            let mut e = s.appt_edit(n(1)).unwrap();
            let mut c = e.changes();
            c.attached = nums(&a[3]);
            let warn = s.appt_type_warning(&e, &c, n(2)).unwrap();
            println!("WARN {}", if warn.is_some() { "Y" } else { "N" });
            s.appt_type_apply(&mut e, &mut c, n(2)).unwrap();
            let mut codes: Vec<String> = e.procs.iter().filter(|p| c.attached.contains(&p.proc_num)).map(|p| {
                let code = s.db.select_one::<cd_model::ProcedureCode>(p.code_num).unwrap().unwrap_or_default().proc_code;
                format!("{code}:{}", if [997761, 997762, 997763].contains(&p.proc_num) { p.proc_num.to_string() } else { "new".into() })
            }).collect();
            codes.sort();
            println!("CHOSEN {}", codes.join(","));
            println!("PATTERN {}", c.pattern);
            println!("LOCKED {}", if c.time_locked { "Y" } else { "N" });
            println!("COLOR {}", c.color_override);
        }
        "pattern" => {
            let e = s.appt_edit(n(1)).unwrap();
            let mut c = e.changes();
            c.prov_num = n(2);
            c.prov_hyg = n(3);
            c.time_locked = a[4] == "Y";
            c.attached = nums(&a[5]);
            match s.appt_edit_pattern(&e, &c, false).unwrap() {
                Some(p) => println!("PATTERN {p}"),
                None => println!("PATTERN NULL"),
            }
        }
        "delask" | "del" => {
            let e = s.appt_edit(n(1)).unwrap();
            let mut c = e.changes();
            c.attached = nums(&a[2]);
            match s.appt_delete_procs_ask(&e, &c) {
                Err(x) => println!("MSG {}", esc(&x.0)),
                Ok(ask) => {
                    println!("ASK {}", esc(&ask.question));
                    if a[0] == "del" {
                        match s.appt_delete_procs(&e, &c, &ask) {
                            Ok(msgs) => {
                                for m in msgs {
                                    println!("MSG {}", esc(&m));
                                }
                            }
                            Err(x) => println!("MSG {}", esc(&x.0)),
                        }
                    }
                }
            }
        }
        "lab" | "labtext" => {
            let appt = s.db.select_one::<cd_model::Appointment>(n(1)).unwrap().unwrap();
            if a[0] == "lab" {
                s.lab_cases_attach(&[n(2)], &appt).unwrap();
            }
            println!("TEXT {}", esc(&s.appt_lab_text(&appt).unwrap()));
        }
        "plans" => {
            for r in s.appt_plan_pick_rows(n(1), a[2] == "Y").unwrap() {
                println!("ROW {}", r.cells.join("|"));
            }
        }
        "labsel" => {
            let appt = s.db.select_one::<cd_model::Appointment>(n(1)).unwrap().unwrap();
            for (_, r) in s.lab_case_select_rows(&appt, a[2] == "Y").unwrap() {
                println!("ROW {}", esc(&r.join("|")));
            }
        }
        "labedit" => {
            let e = s.lab_case_edit(n(1)).unwrap();
            println!("PATIENT {}", e.patient);
            println!("LABS {}", e.labs.iter().map(|l| format!("{} {}", l.description, l.phone)).collect::<Vec<_>>().join("|"));
            println!("LAB {}", e.lab.map_or(-1, |i| i as i64));
            println!("TURN {}", e.turnarounds.iter().map(|t| format!("{}, {}", t.description, t.days_actual)).collect::<Vec<_>>().join("|"));
            println!("PROV {}", e.prov.and_then(|i| e.provs.get(i)).map(|p| p.abbr.clone()).unwrap_or_default());
            println!("APPT {}", e.appointment);
            println!("PLANNED {}", e.planned);
            println!("CREATED {}", e.created);
            println!("SENT {}", e.sent);
            println!("RECD {}", e.recd);
            println!("CHECKED {}", e.checked);
            println!("DUE {}", e.due);
            println!("FEE {}", e.fee);
            println!("INVOICE {}", e.invoice);
            println!("INSTR {}", esc(&e.instructions));
            println!("SLIP {}", if e.has_slip { "Edit Slip" } else { "New Slip" });
        }
        _ => eprintln!("unknown"),
    }
}
