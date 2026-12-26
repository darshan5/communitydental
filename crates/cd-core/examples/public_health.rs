//! Reports > Public Health (Raw Population Data, FQHC Dental Sealant Measure) as
//! D:\Code\test\opendental\scripts\oracle\PHRef.cs runs them in 24.3 (cdtest only), with the same output.
//!   setup | cleanup                      the fixtures: patients 9790-9791, site and county 9790, races 9790-9792,
//!                                        codes 9793-9795 (D0120, D0602, D1351), procedures and adjustments 997990-
//!   pop <from> <to> <type rows|->        TYPES, then MSG or SQL, TITLE, COLS, ROW lines
//!   sealant <year>                       NAME, TEXT, then Q|title, COLS, ROW lines per table
//!   setup834 <dir> | cleanup834          Import Ins Plans' fixtures: patients 9796-9799, carrier, plan, subscriber and
//!                                        patient plan 9796, and the two 834 files written to the folder
//!   files <dir> | preview <file> | import <file> <createPat> <createEmp> <drop>   as PHRef's modes
use cd_core::{auth, open, report_raw};
use cd_db::Settings;
use chrono::NaiveDate;

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n").replace('\t', "\\t")
}

const SETUP: &[&str] = &[
    "INSERT INTO county (CountyNum,CountyName,CountyCode) VALUES (9790,'Zzph County','ZC1')",
    "INSERT INTO site (SiteNum,Description,Note,Address,Address2,City,State,Zip,ProvNum,PlaceService) VALUES (9790,'Zzph School','S123','','','','','',0,0)",
    "INSERT INTO patient (PatNum,LName,FName,MiddleI,Preferred,Guarantor,PatStatus,PriProv,BillingType,Birthdate,Gender,GradeLevel,Urgency,SiteNum,County,PlannedIsDone) VALUES (9790,'Zzph','Alpha','','',9790,0,1,40,'2018-05-01',1,3,1,9790,'Zzph County',1),(9791,'Zzph','Beta','','',9791,0,1,41,'2019-03-02',0,2,2,0,'',0)",
    "INSERT INTO patientrace (PatientRaceNum,PatNum,Race,CdcrecCode) VALUES (9790,9790,1,''),(9791,9790,4,''),(9792,9790,1,'')",
    "INSERT INTO procedurecode (CodeNum,ProcCode,Descript,AbbrDesc,TreatArea,BaseUnits) VALUES (9793,'D0120','periodic oral evaluation','PerEx',3,0),(9794,'D0602','caries risk assessment, moderate','CRA',3,0),(9795,'D1351','sealant - per tooth','Seal',2,0)",
    "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateTP,BaseUnits,UnitQty) VALUES (997990,9790,'2026-11-10',50,2,1,9793,'','','2026-11-10',0,1),(997991,9790,'2026-11-10',20,2,1,9794,'','','2026-11-10',0,1),(997992,9790,'2026-11-12',45,2,1,9795,'3','O','2026-11-12',0,1),(997993,9791,'2026-11-15',50,2,3,9793,'','','2026-11-15',0,1),(997994,9791,'2026-11-15',20,2,3,9794,'','','2026-11-15',0,1),(997995,9791,'2025-10-15',45,2,3,9795,'14','O','2025-10-15',0,1)",
    "INSERT INTO adjustment (AdjNum,AdjDate,AdjAmt,PatNum,AdjType,ProvNum,ProcDate,DateEntry) VALUES (997990,'2026-11-20',25,9791,14,1,'2026-11-20','2026-11-20'),(997991,'2026-11-21',25,9791,14,1,'2026-11-21','2026-11-21'),(997992,'2026-11-22',25,9790,15,1,'2026-11-22','2026-11-22')",
];

const CLEANUP: &[&str] = &[
    "DELETE FROM adjustment WHERE AdjNum BETWEEN 997990 AND 997992",
    "DELETE FROM procedurelog WHERE ProcNum BETWEEN 997990 AND 997995",
    "DELETE FROM procedurecode WHERE CodeNum BETWEEN 9793 AND 9795",
    "DELETE FROM patientrace WHERE PatientRaceNum BETWEEN 9790 AND 9792",
    "DELETE FROM patient WHERE PatNum BETWEEN 9790 AND 9791",
    "DELETE FROM site WHERE SiteNum=9790",
    "DELETE FROM county WHERE CountyNum=9790",
];

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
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
        "pop" => {
            let d = |x: &str| NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap();
            let types = s.population_raw_types().unwrap();
            println!("TYPES {}", types.iter().map(|t| t.item_name.clone()).collect::<Vec<_>>().join("|"));
            let chosen: Vec<usize> = if a[3] == "-" { vec![] } else { a[3].split(',').map(|x| x.parse().unwrap()).collect() };
            match report_raw::population_raw_run_sql(d(&a[1]), d(&a[2]), &types, &chosen) {
                Err(e) => println!("MSG {e}"),
                Ok(sql) => {
                    println!("SQL {}", esc(&sql));
                    println!("TITLE {}", report_raw::population_raw_title(s.today()));
                    let r = s.old_query_run(&sql).unwrap();
                    let mut lk = s.user_query_lookups().unwrap();
                    let g = s.old_query_fill(&r, &mut lk, true, &sql, "").unwrap();
                    println!("COLS {}", g.columns.join("|"));
                    for row in &g.rows {
                        println!("ROW {}", row.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
                    }
                }
            }
        }
        "setup834" | "cleanup834" => {
            for q in CLEANUP834 {
                s.db.execute(q, ()).unwrap();
            }
            if a[0] == "setup834" {
                for q in SETUP834 {
                    s.db.execute(q, ()).unwrap();
                }
                let dir = std::path::Path::new(&a[1]);
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(dir.join("a834.txt"), FILE_A).unwrap();
                std::fs::write(dir.join("b834.x12"), FILE_B).unwrap();
                std::fs::write(dir.join("notes.txt"), "not an X12 file").unwrap();
            }
        }
        "files" => {
            let l = cd_core::ins_import834::list_files(&a[1]);
            for (i, r) in l.rows.iter().enumerate() {
                println!("F|{}|{}|{}|{}|{}", esc(&r.name), esc(&r.date), r.pat_count, r.plan_count, esc(&r.error));
                if l.selected == Some(i) {
                    println!("SEL|{i}");
                }
            }
        }
        "preview" | "import" => {
            let doc = match s.ins834_parse(std::path::Path::new(&a[1])) {
                Ok(d) => d,
                Err(e) => {
                    println!("ERR|{}", esc(&e.0));
                    return;
                }
            };
            let mut p = s.ins834_preview(doc).unwrap();
            for r in &p.rows {
                println!("R|{}", r.cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("|"));
            }
            if a[0] == "import" {
                p.create_patients = a[2] == "1";
                p.create_employers = a[3] == "1";
                p.drop_existing = a[4] == "1";
                let c = s.ins834_import(&mut p).unwrap();
                println!(
                    "C|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                    c.created_pats, c.updated_pats, c.skipped_pats, c.created_carriers, c.created_plans, c.updated_plans, c.created_subs, c.updated_subs, c.created_pat_plans, c.dropped_pat_plans, c.updated_pat_plans, c.created_employers
                );
                for m in &c.messages {
                    println!("M|{}", esc(m));
                }
            }
        }
        "sealant" => match s.sealant_measure_run(&a[1]) {
            Err(e) => println!("MSG {}", e.0),
            Ok(o) => {
                let l = o.layout.as_ref().unwrap();
                println!("NAME {}", l.name);
                println!("TEXT Title|{}", o.title);
                for t in &o.subtitles {
                    println!("TEXT Date|{t}");
                }
                for t in &o.tables {
                    println!("Q|{}", t.title);
                    println!("COLS {}", t.columns.iter().map(|c| c.heading.clone()).collect::<Vec<_>>().join("|"));
                    for r in &t.rows {
                        println!("ROW {}", r.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
                    }
                }
            }
        },
        _ => {}
    }
}

const SETUP834: &[&str] = &[
    "INSERT INTO patient (PatNum,LName,FName,MiddleI,Preferred,Guarantor,PatStatus,PriProv,BillingType,Birthdate,Gender,BillingCycleDay) VALUES (9796,'Zzphimp','Ann','','',9796,0,1,40,'2015-03-04',1,1),(9797,'Zzphimp','Cara','','',9797,0,1,40,'2014-01-01',1,1),(9798,'Zzphimp','Cara','','',9798,0,1,40,'2014-01-01',1,1),(9799,'Zzphimp','Dan','','',9799,0,1,40,'2013-02-02',0,1)",
    "INSERT INTO carrier (CarrierNum,CarrierName,TIN) VALUES (9796,'Zzph Dental Medicaid','99-1234567')",
    "INSERT INTO insplan (PlanNum,CarrierNum,GroupNum,GroupName,PlanNote,PlanType,ClaimFormNum,HasPpoSubstWriteoffs,IsBlueBookEnabled) VALUES (9796,9796,'GRP1','','','',8,1,1)",
    "INSERT INTO inssub (InsSubNum,PlanNum,Subscriber,SubscriberID,DateEffective,DateTerm,ReleaseInfo,AssignBen) VALUES (9796,9796,9799,'SUB400','2025-01-01','0001-01-01',1,1)",
    "INSERT INTO patplan (PatPlanNum,PatNum,Ordinal,IsPending,Relationship,InsSubNum,OrthoAutoFeeBilledOverride) VALUES (9796,9799,1,0,0,9796,-1)",
];

const CLEANUP834: &[&str] = &[
    "DELETE FROM insverify WHERE (VerifyType=1 AND FKey IN (SELECT PlanNum FROM insplan WHERE CarrierNum IN (SELECT CarrierNum FROM carrier WHERE CarrierName LIKE 'Zzph%'))) OR (VerifyType=2 AND FKey IN (SELECT PatPlanNum FROM patplan WHERE PatNum IN (SELECT PatNum FROM patient WHERE LName='Zzphimp')))",
    "DELETE FROM inseditlog WHERE (LogType=0 AND FKey IN (SELECT PlanNum FROM insplan WHERE CarrierNum IN (SELECT CarrierNum FROM carrier WHERE CarrierName LIKE 'Zzph%'))) OR (LogType=1 AND FKey IN (SELECT CarrierNum FROM carrier WHERE CarrierName LIKE 'Zzph%')) OR (LogType=3 AND Description LIKE 'ZZPH%')",
    "DELETE FROM inseditpatlog WHERE (LogType=0 AND FKey IN (SELECT PatPlanNum FROM patplan WHERE PatNum IN (SELECT PatNum FROM patient WHERE LName='Zzphimp'))) OR (LogType=1 AND FKey IN (SELECT InsSubNum FROM inssub WHERE Subscriber IN (SELECT PatNum FROM patient WHERE LName='Zzphimp')))",
    "DELETE FROM patplan WHERE PatNum IN (SELECT PatNum FROM patient WHERE LName='Zzphimp')",
    "DELETE FROM inssub WHERE Subscriber IN (SELECT PatNum FROM patient WHERE LName='Zzphimp')",
    "DELETE FROM insplan WHERE CarrierNum IN (SELECT CarrierNum FROM carrier WHERE CarrierName LIKE 'Zzph%')",
    "DELETE FROM carrier WHERE CarrierName LIKE 'Zzph%'",
    "DELETE FROM employer WHERE EmpName LIKE 'ZZPH%'",
    "DELETE FROM insfilingcode WHERE EclaimCode='MA'",
    "DELETE FROM patientrace WHERE PatNum IN (SELECT PatNum FROM patient WHERE LName='Zzphimp')",
    "DELETE FROM securityloghash WHERE SecurityLogNum IN (SELECT SecurityLogNum FROM securitylog WHERE LogText LIKE '%Import Ins Plans 834%' OR LogText LIKE '%from Import 834.%')",
    "DELETE FROM securitylog WHERE LogText LIKE '%Import Ins Plans 834%' OR LogText LIKE '%from Import 834.%'",
    "DELETE FROM patient WHERE LName='Zzphimp'",
];

const FILE_A: &str = concat!(
    "ISA*00*          *00*          *ZZ*SENDER         *ZZ*RECEIVER       *261201*1200*^*00501*000000001*0*P*:~\r\n",
    "GS*BE*SENDER*RECEIVER*20261201*1200*1*X*005010X220A1~ST*834*0001*005010X220A1~BGN*00*REF1*20261201*1200****2~",
    "N1*P5*ZZPH SPONSOR*FI*111111111~N1*IN*Zzph Dental Medicaid*FI*99-1234567~",
    "INS*Y*18*024*07*A*A~REF*0F*SUB400~REF*1L*GRP1~NM1*IL*1*Zzphimp*Dan~DMG*D8*20130202*M~HD*002**DEN~DTP*349*D8*20261130~",
    "INS*Y*18*030*XN*A*C**FT~REF*0F*SUB100~REF*1L*GRP1~DTP*356*D8*20260101~NM1*IL*1*ZZPHIMP*ANN*Q***34*123-45-6789~",
    "PER*IP**HP*5035551111*TE*5035552222~N3*12 OAK ST*APT 4~N4*SALEM*OR*97301~DMG*D8*20150304*F*I*H~LUI*LE*spa**7~",
    "HD*030**DEN*ZZPH PLAN*IND~DTP*348*D8*20260101~DTP*349*D8*20261231~",
    "INS*N*19*021*28*A*E**FT~REF*0F*SUB100~REF*1L*GRP1~NM1*IL*1*Zzphimp*Ben~DMG*D8*20160506*M~",
    "NM1*36*2*ZZPH EMPLOYER INC~PER*EP**TE*5035553333~N3*1 MAIN ST~N4*SALEM*OR*97302~HD*021**DEN**FAM~DTP*348*D8*20260201~",
    "INS*N*19*030*XN*A*E~REF*0F*SUB300~NM1*IL*1*Zzphimp*Cara~DMG*D8*20140101*F~HD*030**DEN~DTP*348*D8*20260101~",
    "SE*40*0001~GE*1*1~IEA*1*000000001~"
);
const FILE_B: &str = concat!(
    "ISA*00*          *00*          *ZZ*SENDER         *ZZ*RECEIVER       *261215*0930*^*00501*000000002*0*P*:~",
    "GS*BE*SENDER*RECEIVER*20261215*0930*2*X*005010X220A1~ST*834*0002*005010X220A1~BGN*00*REF2*20261215*0930****2~",
    "N1*P5*ZZPH SPONSOR*FI*111111111~N1*IN*Zzph Second Payer*FI*88-7654321~",
    "INS*Y*18*001*25*A*E~REF*0F*SUB900~REF*1L*GRP2~NM1*IL*1*Zzphimp*Ann~DMG*D8*20150304*F~HD*001**DEN~DTP*348*D8*20261215~",
    "SE*12*0002~GE*1*2~IEA*1*000000002~"
);
