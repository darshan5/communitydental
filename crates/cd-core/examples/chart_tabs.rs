//! The Chart module's Missing Teeth, Movements, Primary, Planned Appts and chart view tabs on cdtest, to compare with
//! the reference program (same arguments and output as ChartTabsRef).
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::*;

fn num(v: f32) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

fn dump_ti(s: &mut cd_core::Session, pat: i64) {
    for r in s.db.rows_text(&format!("SELECT ToothNum,InitialType,Movement FROM toothinitial WHERE PatNum={pat} ORDER BY ToothInitialNum")).unwrap() {
        let m: f32 = r[2].as_str().parse().unwrap_or(0.0);
        println!("ti|{}|{}|{}", r[0].as_str(), r[1].as_i64(), num(m));
    }
}

fn dump_planned(s: &mut cd_core::Session, pat: i64) {
    for r in s.db.rows_text(&format!("SELECT AptNum,ItemOrderPlanned,AptStatus FROM appointment WHERE PatNum={pat} ORDER BY AptNum")).unwrap() {
        println!("apt|{}|{}|{}", r[0].as_i64(), r[1].as_i64(), r[2].as_i64());
    }
    let p = s.db.rows_text(&format!("SELECT PlannedIsDone FROM patient WHERE PatNum={pat}")).unwrap();
    println!("done|{}", p[0][0].as_i64());
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mode = a[0].as_str();
    if mode == "ti" {
        let pat: i64 = a[1].parse().unwrap();
        let op = a[2].as_str();
        let teeth: Vec<String> = if a.len() > 3 && a[3] != "-" { a[3].split(',').map(String::from).collect() } else { vec![] };
        let r = match op {
            "missing" => s.chart_teeth_button(pat, &teeth, "Missing"),
            "notmissing" => s.chart_teeth_button(pat, &teeth, "Not Missing"),
            "hidden" => s.chart_teeth_button(pat, &teeth, "Hidden"),
            "primary" => s.chart_teeth_button(pat, &teeth, "Primary"),
            "perm" => s.chart_teeth_button(pat, &teeth, "Perm"),
            "unhide" => {
                println!("hidden|{}", s.chart_hidden_teeth(pat).unwrap().join(","));
                s.chart_unhide(pat, teeth.first().map(String::as_str))
            }
            "edentulous" => s.chart_all_teeth_button(pat, "Edentulous"),
            "allperm" => s.chart_all_teeth_button(pat, "All Perm"),
            "allprimary" => s.chart_all_teeth_button(pat, "All Primary"),
            "mixed" => s.chart_all_teeth_button(pat, "Mixed Dent"),
            "apply" => {
                let b: Vec<String> = a[4].split(';').map(String::from).collect();
                let boxes: [String; 6] = std::array::from_fn(|i| b.get(i).cloned().unwrap_or_default());
                s.chart_apply_movements(pat, &teeth, &boxes)
            }
            "clearall" => s.chart_clear_movements(pat, None),
            "clearsel" => s.chart_clear_movements(pat, Some(&teeth)),
            "nudge" => s.chart_nudge_movement(pat, &teeth, ToothInitialType(a[4].parse().unwrap()), a[5].parse().unwrap()),
            _ => Ok(()),
        };
        if let Err(e) = r {
            println!("error|{}", e.0);
        }
        dump_ti(&mut s, pat);
        return;
    }
    if mode.starts_with("planned") {
        let pat: i64 = a[1].parse().unwrap();
        let show_completed = a.last().map(String::as_str) == Some("1");
        if mode == "planneddone" {
            s.chart_planned_done(pat, a[2] == "1").unwrap();
            dump_planned(&mut s, pat);
            return;
        }
        let rows = s.chart_planned(pat).unwrap();
        for r in &rows {
            println!("row|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}", r.apt_num, r.minutes, r.note, r.proc_descript, r.item_order, r.apt_status, if r.sched_apt_num == 0 && r.apt_status.is_empty() { String::new() } else { r.sched_apt_num.to_string() }, r.date_sched, r.color_text, r.color_back);
        }
        let grid = s.chart_planned_grid(pat, &rows, show_completed).unwrap();
        for g in &grid {
            println!("grid|{}|{}|{}|{}|{}|{}|{}", g.cells[0], g.cells[1], g.cells[2], g.cells[3], g.cells[4], g.color_text, g.color_back);
        }
        match mode {
            "plannedmove" => {
                let idx: usize = a[2].parse().unwrap();
                if let Err(e) = s.chart_planned_move(pat, &rows, &grid, &[idx], a[3] == "up") {
                    println!("error|{}", e.0);
                }
            }
            "plannedclear" => {
                let nums: Vec<i64> = a[2].split(',').map(|x| grid[x.parse::<usize>().unwrap()].apt_num).collect();
                s.chart_planned_delete(&nums).unwrap();
            }
            "plannedpin" => {
                let sel: Vec<usize> = a[2].split(',').map(|x| x.parse().unwrap()).collect();
                let p = s.db.select_one::<Patient>(pat).unwrap().unwrap();
                match s.chart_planned_pin(&p, &rows, &grid, &sel) {
                    Ok(pin) => {
                        for q in &pin.questions {
                            println!("q|{q}");
                        }
                        println!("pin|{}", pin.apt_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
                    }
                    Err(e) => println!("error|{}", e.0),
                }
            }
            _ => {}
        }
        dump_planned(&mut s, pat);
        return;
    }
    if mode == "views" {
        for v in s.chart_views().unwrap() {
            let b = |x: bool| if x { "True" } else { "False" };
            println!("view|{}|{}|{}|{}|{}|{}|{}|{}|{}", v.description, v.item_order, v.proc_statuses.0, v.object_types.0, b(v.show_proc_notes), b(v.is_audit), b(v.selected_teeth_only), v.dates_showing.0, b(v.is_tp_charting));
        }
        return;
    }
    if mode == "viewnew" {
        let mut v = ChartView {
            item_order: i32::MAX,
            description: a[1].clone(),
            object_types: ChartViewObjs(a[2].parse().unwrap()),
            proc_statuses: ChartViewProcStat(a[3].parse().unwrap()),
            dates_showing: ChartViewDates(a[4].parse().unwrap()),
            is_tp_charting: true,
            show_proc_notes: true,
            ..Default::default()
        };
        let fields = s.chart_view_fields(0).unwrap();
        s.chart_view_save(&mut v, true, &fields).unwrap();
        println!("num|{}", v.chart_view_num);
        for r in s.db.rows_text(&format!("SELECT Description,ItemOrder,ProcStatuses,ObjectTypes,ShowProcNotes,IsAudit,SelectedTeethOnly,DatesShowing,IsTpCharting FROM chartview WHERE ChartViewNum={}", v.chart_view_num)).unwrap() {
            println!("cv|{}", r.iter().map(|x| x.as_str().to_string()).collect::<Vec<_>>().join("|"));
        }
        for r in s.db.rows_text(&format!("SELECT InternalName,ItemOrder,Description,ColumnWidth,Category,PickList,DescriptionOverride FROM displayfield WHERE ChartViewNum={} ORDER BY ItemOrder", v.chart_view_num)).unwrap() {
            println!("df|{}", r.iter().map(|x| x.as_str().to_string()).collect::<Vec<_>>().join("|"));
        }
    }
}
