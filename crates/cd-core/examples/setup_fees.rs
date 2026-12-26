//! Fee schedules and procedure codes on cdtest, as the reference program's modes: scheds (grid, types|i,..,
//! hidden|Y/N, up|row, down|row, setorder|row|row, sort, new|desc|type|hidden, edit|row|desc|hidden, close) and codes
//! (grid, cats|i,.., filter|abbr|desc|code, sort|i, hidden|Y/N, col|c|schedIdx|provIdx, fee|row|col|text, close).
use cd_core::setup_fees::FeeColumn;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(2).collect();
    if args[0] == "scheds" {
        let mut v = s.fee_scheds_open().unwrap();
        let mut moving: Option<i64> = None;
        let _ = &mut moving;
        for a in &args[1..] {
            let f: Vec<&str> = a.split('|').collect();
            match f[0] {
                "grid" => {
                    println!("GRID");
                    for (n, c) in v.rows() {
                        println!("{n} | {}", c.join(" | "));
                    }
                }
                "types" => {
                    let on: Vec<usize> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
                    v.types = std::array::from_fn(|i| on.contains(&i));
                }
                "hidden" => v.show_hidden = f[1] == "Y",
                "up" | "down" => {
                    s.fee_sched_move(&mut v, Some(f[1].parse().unwrap()), if f[0] == "up" { -1 } else { 1 }).unwrap();
                }
                "setorder" => {
                    let rows = v.rows();
                    let n = rows[f[1].parse::<usize>().unwrap()].0;
                    s.fee_sched_reposition(&mut v, n, f[2].parse().unwrap()).unwrap();
                }
                "sort" => s.fee_scheds_sort(&mut v).unwrap(),
                "new" | "edit" => {
                    let num = if f[0] == "edit" { Some(v.rows()[f[1].parse::<usize>().unwrap()].0) } else { None };
                    let mut e = s.fee_sched_edit_open(&v, num);
                    e.description = f[2].into();
                    if f[0] == "new" && !f[3].is_empty() {
                        e.type_index = f[3].parse().unwrap();
                    }
                    if !f[4].is_empty() {
                        e.hidden = f[4] == "Y";
                    }
                    match s.fee_sched_save(&mut v, &mut e) {
                        Ok(()) => println!("SAVED True"),
                        Err(_) => println!("SAVED False"),
                    }
                }
                "close" => s.fee_scheds_close(&v).unwrap(),
                x => panic!("{x}"),
            }
        }
        return;
    }
    let mut v = s.proc_codes_open().unwrap();
    for a in &args[1..] {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "grid" => {
                println!("GRID");
                for r in v.rows() {
                    let mut c = r.cells.clone();
                    for i in 0..3 {
                        if r.fee_prov[i] && !c[4 + i].is_empty() {
                            c[4 + i] += "*";
                        }
                    }
                    println!("{} | {}", r.code_num, c.join(" | "));
                }
            }
            "cats" => {
                let idx: Vec<usize> = f[1].split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                v.cats_chosen = idx.iter().map(|i| v.cats[*i].def_num).collect();
            }
            "filter" => {
                v.abbr = f[1].into();
                v.descript = f[2].into();
                v.code = f[3].into();
            }
            "sort" => v.sort = f[1].parse().unwrap(),
            "hidden" => {
                v.show_hidden = f[1] == "Y";
                s.proc_codes_fill_cats(&mut v, false).unwrap();
            }
            "col" => {
                let c: usize = f[1].parse::<usize>().unwrap() - 1;
                let si: usize = f[2].parse().unwrap();
                let pi: usize = f[3].parse().unwrap();
                let sched = if c == 0 { v.scheds[si].fee_sched_num } else if si == 0 { 0 } else { v.scheds[si - 1].fee_sched_num };
                let prov = if pi == 0 { 0 } else { v.provs[pi - 1].prov_num };
                s.proc_codes_set_column(&mut v, c, FeeColumn { fee_sched: sched, prov, clinic: 0, ..Default::default() }).unwrap();
            }
            "fee" => {
                let row: usize = f[1].parse().unwrap();
                let col: usize = f[2].parse::<usize>().unwrap() - 4;
                let r = v.rows()[row].clone();
                match s.proc_codes_edit_fee(&mut v, r.code_num, col, f[3]) {
                    Ok(t) => println!("CELL {t}"),
                    // The cell goes back to what it showed, after the message.
                    Err(_) => println!("CELL {}", r.cells[4 + col]),
                }
            }
            "close" => s.proc_codes_close(&mut v).unwrap(),
            x => panic!("{x}"),
        }
    }
}
