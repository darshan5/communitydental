//! Certifications, Evaluations, Setup Wizard statuses and patient Database Maintenance on cdtest, mode for mode with
//! scripts/oracle/SchoolRef.cs (see there for the modes).
use cd_core::dbm::DbmMode;
use cd_core::school_tools::*;
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;
use chrono::NaiveDate;

fn cats(s: &str) -> (bool, Vec<i64>) {
    if s == "all" {
        (true, vec![])
    } else {
        (false, s.split(',').map(|x| x.parse().unwrap()).collect())
    }
}

fn print_grid(g: &cd_core::grid::Grid) {
    for r in &g.rows {
        println!("{}", r.cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("|"));
    }
}

fn dump_certs(s: &mut Session) {
    for r in s.db.rows_text("SELECT Description,WikiPageLink,ItemOrder,IsHidden,CertCategoryNum FROM cert ORDER BY CertCategoryNum,ItemOrder,Description").unwrap() {
        println!("CERT {}|{}|{}|{}|{}", r[0].as_str(), r[1].as_str(), r[2].as_str(), r[3].as_str(), r[4].as_str());
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() {
        "wizard" => {
            for i in s.setup_wizard().unwrap().items {
                println!("{}|{}|{}", i.name, i.category, i.status.text());
            }
        }
        "certgrid" => {
            let d = s.cert_load().unwrap();
            let emp: i64 = a[1].parse().unwrap();
            let emp = (emp != 0 && d.employees_shown().iter().any(|e| e.employee_num == emp)).then_some(emp);
            let (all, sel) = cats(&a[3]);
            let (all2, sel2) = cats(&a[6]);
            let certs = d.certs_for_categories(all2, &sel2);
            let ci: i64 = a[7].parse().unwrap();
            let cert = (ci >= 0).then(|| certs.get(ci as usize)).flatten().cloned();
            let g = if a[2] == "cert" {
                let ces = cert.as_ref().map(|c| s.cert_emps_for_cert(c.cert_num).unwrap()).unwrap_or_default();
                d.grid_by_cert(cert.as_ref(), &ces, a[8] == "1")
            } else {
                let ces = emp.map(|e| s.cert_emps_for_employee(e).unwrap()).unwrap_or_default();
                d.grid_by_category(&ces, all, &sel, a[4] == "1", a[5] == "1")
            };
            print_grid(&g);
        }
        "certsetup" => {
            let (_, g) = s.cert_setup_fill(a[1].parse().unwrap()).unwrap();
            print_grid(&g);
            dump_certs(&mut s);
        }
        "certedit" => {
            let num: i64 = a[1].parse().unwrap();
            let mut w = s.cert_edit_open((num != 0).then_some(num), a[2].parse().unwrap(), a[3].parse().unwrap()).unwrap();
            w.description = a[4].clone();
            w.wiki = a[5].clone();
            w.hidden = a[6] == "1";
            let sel: i64 = a[7].parse().unwrap();
            w.sel = w.defs.iter().position(|d| d.def_num == sel).map_or(-1, |i| i as i32);
            s.cert_edit_save(&w).unwrap();
            dump_certs(&mut s);
        }
        "certemp" => {
            let mut w = s.cert_emp_open(a[1].parse().unwrap(), Some(a[2].parse().unwrap())).unwrap();
            println!("LOAD {}|{}|{}|{}|{}", w.employee, w.cert, w.category, w.date, w.note);
            w.date = a[3].clone();
            w.note = a[4].clone();
            if let Err(e) = s.cert_emp_save(&w) {
                println!("MSG {}", e.0);
            }
            for r in s.db.rows_text("SELECT CertNum,EmployeeNum,DateCompleted,Note,UserNum FROM certemployee ORDER BY CertNum,EmployeeNum").unwrap() {
                println!("{}|{}|{}|{}|{}", r[0].as_str(), r[1].as_str(), r[2].as_str(), r[3].as_str(), r[4].as_str());
            }
        }
        "evallist" => {
            let d = |t: &str| NaiveDate::parse_from_str(t, "%m/%d/%Y").unwrap();
            let f = EvalFilter {
                start: d(&a[1]),
                end: d(&a[2]),
                last: if a[3] == "-" { String::new() } else { a[3].clone() },
                first: if a[4] == "-" { String::new() } else { a[4].clone() },
                prov_num: a[5].parse().unwrap_or(0),
                course: a[6].parse().unwrap(),
                instructor: a[7].parse().unwrap(),
            };
            print_grid(&evals_grid(&s.evals_list(&f).unwrap()));
        }
        "evaldefs" => {
            for r in s.eval_defs_list(a[1].parse().unwrap()).unwrap() {
                println!("{}|{}", r.course_id, r.title);
            }
        }
        "evaledit" => {
            let num: i64 = a[1].parse().unwrap();
            let mut w = s.eval_edit_open(num, false).unwrap();
            println!(
                "LOAD {}|{}|{}|{}|{}|{}|{}|{}|{}",
                w.date, w.instructor, w.student_text, w.course, w.scale.description, w.grade_number, w.grade_showing, w.number_override, w.showing_override
            );
            print_grid(&w.criteria_grid());
            for x in &a[6..] {
                let p: Vec<&str> = x.split(':').collect();
                let i: usize = p[0].parse().unwrap();
                w.criteria[i].grade_number = p[1].parse().unwrap();
                w.criteria[i].grade_showing = p[2].to_string();
            }
            w.recalc();
            println!("RECALC {}|{}", w.grade_number, w.grade_showing);
            let stu: i64 = a[2].parse().unwrap();
            if stu != 0 {
                s.eval_set_student(&mut w, stu).unwrap();
            }
            w.date = a[3].clone();
            w.number_override = if a[4] == "-" { String::new() } else { a[4].clone() };
            w.showing_override = if a[5] == "-" { String::new() } else { a[5].clone() };
            if let Err(e) = s.eval_edit_save(&w) {
                println!("MSG {}", e.0);
            }
            let e = s.db.rows_text(&format!("SELECT DateEval,StudentNum,OverallGradeShowing,OverallGradeNumber FROM evaluation WHERE EvaluationNum={num}")).unwrap();
            let e = &e[0];
            println!("EVAL {}|{}|{}|{}", e[0].as_str(), e[1].as_str(), e[2].as_str(), e[3].as_str());
            for r in s.db.rows_text(&format!("SELECT CriterionDescript,GradeShowing,GradeNumber,Notes FROM evaluationcriterion WHERE EvaluationNum={num} ORDER BY EvaluationCriterionNum")).unwrap() {
                println!("CRIT {}|{}|{}|{}", r[0].as_str(), r[1].as_str(), r[2].as_str(), r[3].as_str());
            }
        }
        "patdbm" => {
            let mode = if a[3] == "check" { DbmMode::Check } else { DbmMode::Breakdown };
            let r = s.dbm_run_pat(&a[1], a[4] == "1", mode, a[2].parse().unwrap()).unwrap();
            println!("{}", r.replace("\r\n", "~"));
        }
        _ => eprintln!("unknown mode"),
    }
}
