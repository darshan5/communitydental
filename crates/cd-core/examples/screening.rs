//! Public health screening through the port, with the reference program's commands and output (ScreenRef.exe,
//! cdtest only): groups, fill, from, chart, grid; and setup/cleanup of the fixtures both use (screen groups
//! 9786-9788, patients 9786-9787, codes D1351/D1206/D0191 as 9786-9788 with fees in schedule 53).
use cd_core::screening::{ChartOrig, ChartTypes};
use cd_core::sheets_fill::Filled;
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n").replace('|', "\\p")
}

fn d(v: chrono::NaiveDate) -> String {
    v.format("%Y-%m-%d").to_string()
}

const CLEAN: &[&str] = &[
    "DELETE FROM screen WHERE ScreenGroupNum BETWEEN 9786 AND 9788",
    "DELETE FROM screenpat WHERE ScreenGroupNum BETWEEN 9786 AND 9788",
    "DELETE FROM screengroup WHERE ScreenGroupNum BETWEEN 9786 AND 9788",
    "DELETE FROM claimproc WHERE PatNum IN (9786,9787)",
    "DELETE FROM adjustment WHERE PatNum IN (9786,9787)",
    "DELETE FROM procedurelog WHERE PatNum IN (9786,9787)",
    "DELETE FROM recall WHERE PatNum IN (9786,9787)",
    "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum IN (9786,9787)",
    "DELETE FROM patient WHERE PatNum IN (9786,9787)",
    "DELETE FROM fee WHERE FeeNum BETWEEN 9786 AND 9788",
    "DELETE FROM procedurecode WHERE CodeNum BETWEEN 9786 AND 9788",
];

fn setup(s: &mut Session) {
    for q in CLEAN {
        s.db.execute(q, ()).unwrap();
    }
    for q in [
        "INSERT INTO procedurecode (CodeNum,ProcCode,Descript,AbbrDesc,TreatArea,BaseUnits) VALUES (9786,'D1351','sealant - per tooth','Seal',2,0),(9787,'D1206','topical fluoride varnish','FlVarn',3,0),(9788,'D0191','assessment of a patient','Assess',3,1)",
        "INSERT INTO fee (FeeNum,Amount,FeeSched,CodeNum,ClinicNum,ProvNum) VALUES (9786,45,53,9786,0,0),(9787,30,53,9787,0,0),(9788,25,53,9788,0,0)",
        "INSERT INTO patient (PatNum,LName,FName,MiddleI,Preferred,Guarantor,PatStatus,PriProv,BillingType,Birthdate,Gender,GradeLevel,Urgency,SiteNum) VALUES (9786,'Zzscreen','Amy','J','',9786,0,1,39,'2015-04-10',1,3,2,0),(9787,'Zzscreen','Robert','','Bo',9787,0,1,39,'0001-01-01',0,0,0,0)",
        "INSERT INTO screengroup (ScreenGroupNum,Description,SGDate,ProvName,ProvNum,PlaceService,County,GradeSchool,SheetDefNum) VALUES (9786,'ZZ Screen Test','2026-12-20','Smith, Pat',0,8,'','Lincoln',0),(9787,'ZZ Second','2026-12-20','',3,0,'Kent','',0),(9788,'ZZ Third','2026-12-21','',0,1,'','',0)",
        "INSERT INTO screenpat (ScreenPatNum,PatNum,ScreenGroupNum,SheetNum,PatScreenPerm) VALUES (9786,9786,9788,0,1),(9787,9787,9788,0,3)",
        "INSERT INTO screen (ScreenNum,Gender,RaceOld,GradeLevel,Age,Urgency,HasCaries,NeedsSealants,CariesExperience,EarlyChildCaries,ExistingSealants,MissingAllTeeth,Birthdate,ScreenGroupNum,ScreenGroupOrder,Comments,ScreenPatNum,SheetNum) VALUES \
         (9786,1,4,3,11,2,1,0,2,1,1,0,'2015-04-10',9788,1,'first',9786,0),(9787,2,0,0,0,0,0,0,0,0,0,0,'0001-01-01',9788,2,'anon',0,0)",
    ] {
        s.db.execute(q, ()).unwrap();
    }
}

fn filled(s: &mut Session, group: i64, pat: i64, prov: &str) -> Filled {
    let def = s.screening_sheet_internal().unwrap();
    let prov = if pat == 0 { None } else { Some(if prov == "-" { 0 } else { prov.parse().unwrap() }) };
    s.screening_sheet_create(&def, group, pat, prov).unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let n = |i: usize| -> i64 { args[i].parse().unwrap() };
    match args[0].as_str() {
        "setup" => setup(&mut s),
        "cleanup" => {
            for q in CLEAN {
                s.db.execute(q, ()).unwrap();
            }
        }
        "groups" => {
            let p = |t: &str| cd_core::format::parse_short_date(t).unwrap();
            for g in s.screen_groups(p(&args[1]), p(&args[2])).unwrap() {
                println!("G|{}|{}|{}", g.screen_group_num, cd_core::format::short_date_raw(g.sg_date), esc(&g.description));
            }
        }
        "fill" => {
            let f = filled(&mut s, n(1), n(2), &args[3]);
            for (i, x) in f.fields.iter().enumerate() {
                println!("F|{i}|{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), esc(&x.field_name), esc(&x.field_value), x.x_pos, x.y_pos, x.width, x.height);
            }
            for (k, v) in &f.params {
                println!("PARAM|{k}|{v}");
            }
        }
        "from" => {
            let group = n(1);
            let mut f = filled(&mut s, group, n(2), "-");
            let screen = if args[3] == "-" { None } else { Some(Screen { screen_group_num: group, screen_group_order: args[3].parse().unwrap(), ..Default::default() }) };
            for kv in &args[4..] {
                let (k, v) = kv.split_once('=').unwrap();
                let x = f.fields.iter_mut().find(|x| x.field_name == k).unwrap();
                x.field_value = v.to_string();
            }
            let sc = s.screen_from_sheet(&f, screen).unwrap().unwrap();
            println!(
                "S|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                sc.gender.name(),
                sc.race_old.name(),
                sc.grade_level.name(),
                sc.age,
                sc.urgency.name(),
                sc.has_caries.name(),
                sc.needs_sealants.name(),
                sc.caries_experience.name(),
                sc.early_child_caries.name(),
                sc.existing_sealants.name(),
                sc.missing_all_teeth.name(),
                d(sc.birthdate),
                sc.screen_group_num,
                sc.screen_group_order,
                esc(&sc.comments),
                sc.screen_pat_num,
                sc.sheet_num
            );
            let db = s.db.select_one::<Screen>(sc.screen_num).unwrap().unwrap();
            println!("DB|{}|{}|{}|{}|{}|{}|{}", db.gender.0, db.race_old.0, db.grade_level.0, db.age, db.urgency.0, d(db.birthdate), db.screen_group_order);
            s.screen_delete(sc.screen_num).unwrap();
        }
        "chart" => chart(&mut s, &args),
        "grid" => {
            let group = n(1);
            let pats = s.screen_pats(group).unwrap();
            let g = s.screens_grid(group, &pats).unwrap();
            for r in &g.rows {
                println!("ROW|{}", r.iter().map(|c| esc(c)).collect::<Vec<_>>().join("|"));
            }
            for r in s.screen_pats_rows(&pats, &g.screens).unwrap() {
                println!("PAT|{}", r.iter().map(|c| esc(c)).collect::<Vec<_>>().join("|"));
            }
        }
        other => panic!("unknown command {other}"),
    }
}

fn chart(s: &mut Session, args: &[String]) {
    let pat: i64 = args[1].parse().unwrap();
    let prov: i64 = args[2].parse().unwrap();
    let scalar = |s: &mut Session, q: &str| s.db.rows(q, ()).unwrap()[0][0].as_i64();
    let mut max_proc = scalar(s, "SELECT IFNULL(MAX(ProcNum),0) FROM procedurelog");
    let max_log = scalar(s, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    let mut pre = 0;
    let mut procs = vec![];
    for a in &args[7..] {
        if let Some(ts) = a.strip_prefix("pre=") {
            let (t, sf) = ts.split_once(':').unwrap();
            s.db.execute(
                &format!("INSERT INTO procedurelog (PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,ToothNum,Surf,DateTP,BaseUnits,UnitQty) VALUES ({pat},'2026-12-01',45,1,2,9786,'{t}','{sf}','2026-12-01',0,1)"),
                (),
            )
            .unwrap();
            pre = scalar(s, "SELECT MAX(ProcNum) FROM procedurelog");
            max_proc = pre;
        } else {
            procs.push(a.clone());
        }
    }
    let sheet = Sheet { pat_num: pat, sheet_type: SheetTypeEnum::Screening, ..Default::default() };
    let mut fields = vec![];
    let mut orig = ChartOrig::default();
    for (k, name) in ["ChartSealantTreatment", "ChartSealantComplete"].iter().enumerate() {
        let (v, o) = (&args[3 + 2 * k], &args[4 + 2 * k]);
        if v == "-" {
            continue;
        }
        let f = SheetField { field_type: SheetFieldType::ScreenChart, field_name: name.to_string(), field_value: v.clone(), ..Default::default() };
        fields.push(f.clone());
        orig.charts[k] = Some(SheetField { field_value: o.clone(), ..f });
    }
    for p in &procs {
        let name = match p.as_str() {
            "Fluoride" => "FluorideProc".to_string(),
            "Assessment" => "AssessmentProc".to_string(),
            x => x.to_string(),
        };
        let f = SheetField { field_type: SheetFieldType::CheckBox, field_name: name, field_value: "X".into(), ..Default::default() };
        fields.push(f.clone());
        orig.procs.push(SheetField { field_value: String::new(), ..f });
    }
    s.screen_chart_process(&sheet, &fields, ChartTypes { tp: true, c: true }, prov, &orig).unwrap();
    let rows = s
        .db
        .rows(
            &format!(
                "SELECT p.ProcNum,c.ProcCode,p.ToothNum,p.Surf,p.ProcStatus,p.ProcFee,p.ProvNum,p.ClinicNum,p.PlaceService,p.ProcDate,p.DateTP,p.DateComplete,p.BaseUnits,p.SiteNum,p.DateEntryC,p.UnitQty,p.IcdVersion \
                 FROM procedurelog p LEFT JOIN procedurecode c ON c.CodeNum=p.CodeNum WHERE p.PatNum={pat} AND (p.ProcNum>{max_proc} OR p.ProcNum={pre}) ORDER BY p.ProcNum"
            ),
            (),
        )
        .unwrap();
    for r in rows {
        let kind = if r[0].as_i64() == pre { "pre" } else { "new" };
        let dt = |v: &cd_model::table::Val| d(v.as_date());
        println!(
            "P|{kind}|{}|{}|{}|{}|{:.2}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            r[1].as_str(),
            r[2].as_str(),
            r[3].as_str(),
            r[4].as_i64(),
            r[5].as_f64(),
            r[6].as_i64(),
            r[7].as_i64(),
            r[8].as_i64(),
            dt(&r[9]),
            dt(&r[10]),
            dt(&r[11]),
            r[12].as_i64(),
            r[13].as_i64(),
            dt(&r[14]),
            r[15].as_i64(),
            r[16].as_i64()
        );
    }
    for r in s.db.rows(&format!("SELECT PermType,LogText FROM securitylog WHERE SecurityLogNum>{max_log} AND PatNum={pat} ORDER BY SecurityLogNum"), ()).unwrap() {
        println!("L|{}|{}", r[0].as_i64(), esc(&r[1].as_str()));
    }
    println!("R|{}", scalar(s, &format!("SELECT COUNT(*) FROM recall WHERE PatNum={pat}")));
    println!("CP|{}", scalar(s, &format!("SELECT COUNT(*) FROM claimproc WHERE PatNum={pat}")));
    for q in [
        format!("DELETE FROM claimproc WHERE PatNum={pat}"),
        format!("DELETE FROM adjustment WHERE PatNum={pat}"),
        format!("DELETE FROM procedurelog WHERE PatNum={pat}"),
        format!("DELETE FROM recall WHERE PatNum={pat}"),
        format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{max_log} AND l.PatNum={pat}"),
    ] {
        s.db.execute(&q, ()).unwrap();
    }
}
