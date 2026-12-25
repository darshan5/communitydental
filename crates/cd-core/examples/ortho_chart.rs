//! The ortho chart's rules, printed as OrthoRef.exe (D:\Code\test\opendental\scripts\oracle) prints 24.3's, for
//! comparison on cdtest. Arguments use '~' between parts and '_' for a space. Modes:
//!   open <pat> [tab]                         the window after Load: lock, tabs, the grid and the patient fields
//!   edit <pat> <tab> <op>... save|cancel     ops: set~row~col~text  pick~row~col~text  add~date~prov  del~row
//!                                            range~from~to (dates or -); prints each message, the grid, then saves
//!   audit <pat>                              the audit trail window's two grids (every date chosen)
//!   df <op>... save|none                     the display fields window: combo~i left~name avail~i,j right~rows
//!                                            up~rows down~rows edit~row~desc~override~width~kind~pick(; per line)
//!                                            tabs (after a tab window save) ; prints the grid and list, then saves
//!   tabs <op>... save                        the tab window: add~name~0|1 edit~i~name~0|1 up~i down~i
//!   button                                   the chart toolbar's ortho chart button
use cd_core::grid::Grid;
use cd_core::ortho_chart::OrthoChartWin;
use cd_core::{auth, open, Session};
use cd_db::Settings;

fn esc(s: &str) -> String {
    s.replace('\r', "\\r").replace('\n', "\\n")
}

fn sp(s: &str) -> String {
    s.replace('_', " ")
}

fn grid(name: &str, g: &Grid) {
    println!("G|{name}|{}", g.columns.iter().map(|c| format!("{}:{}", c.heading, c.width)).collect::<Vec<_>>().join("\t"));
    for r in &g.rows {
        println!("R|-|{}", r.cells.iter().map(|c| esc(&c.text)).collect::<Vec<_>>().join("\t"));
    }
}

fn show(s: &mut Session, w: &mut OrthoChartWin) -> cd_core::ortho_chart::OView {
    let v = s.ortho_view(w).unwrap();
    println!("F|title={}|tab={}|ro={}|mine={}|label={}|changed={}", w.tabs[0].tab_name, w.tab, w.read_only, w.locked_by_me, w.locked_label, w.has_changed);
    grid("main", &v.grid);
    v
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s: Session = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let num = |x: &str| x.parse::<i64>().unwrap_or(0);
    match args[0].as_str() {
        "open" => {
            let tab = args.get(2).map_or(0, |x| num(x) as usize);
            let mut w = match s.ortho_chart_open(num(&args[1]), tab) {
                Ok(w) => w,
                Err(e) => return println!("ERR|{}", esc(&e.0)),
            };
            println!("T|{}", w.tabs.iter().map(|t| t.tab_name.clone()).collect::<Vec<_>>().join("\t"));
            show(&mut s, &mut w);
            grid("pat", &w.pat_fields);
        }
        "edit" => {
            let mut w = s.ortho_chart_open(num(&args[1]), num(&args[2]) as usize).unwrap();
            let mut v = s.ortho_view(&mut w).unwrap();
            for op in &args[3..] {
                let p: Vec<&str> = op.split('~').collect();
                match p[0] {
                    "set" | "pick" => {
                        let (r, c) = (num(p[1]) as usize, num(p[2]) as usize);
                        let res = if p[0] == "set" { s.ortho_set_cell(&mut w, &v, r, c, &sp(p[3])) } else { s.ortho_pick_cell(&mut w, &v, r, c, &sp(p[3])) };
                        if let Some(m) = res.unwrap() {
                            println!("MSG|{}", esc(&m));
                        }
                        v = s.ortho_view(&mut w).unwrap();
                    }
                    "add" => {
                        if let Err(e) = s.ortho_add_date(&mut w, &sp(p[1]), num(p[2])) {
                            println!("MSG|{}", esc(&e.0));
                        }
                        v = s.ortho_view(&mut w).unwrap();
                    }
                    "del" => {
                        let r = num(p[1]) as usize;
                        match s.ortho_delete_check(&w, &v, Some(r)) {
                            Ok(()) => s.ortho_delete_row(&mut w, &v, r).unwrap(),
                            Err(e) => println!("MSG|{}", esc(&e.0)),
                        }
                        v = s.ortho_view(&mut w).unwrap();
                    }
                    "range" => {
                        let d = |x: &str| if x == "-" { cd_model::table::MIN_DATE } else { cd_core::format::parse_short_date(x).unwrap() };
                        w.date_from = d(p[1]);
                        w.date_to = d(p[2]);
                        v = s.ortho_view(&mut w).unwrap();
                    }
                    "save" => {
                        show(&mut s, &mut w);
                        s.ortho_save(&mut w).unwrap();
                    }
                    "cancel" => {
                        show(&mut s, &mut w);
                        s.ortho_cancel(&mut w).unwrap();
                    }
                    _ => panic!("op {op}"),
                }
            }
        }
        "audit" => {
            let mut w = s.ortho_chart_open(num(&args[1]), 0).unwrap();
            let v = s.ortho_view(&mut w).unwrap();
            let a = s.ortho_audit(&w, &v).unwrap();
            grid("dates", &a.date_grid());
            let all: Vec<usize> = (0..a.dates.len()).collect();
            grid("entries", &a.entries(&all));
            s.ortho_cancel(&mut w).unwrap();
        }
        "df" => {
            let mut st = match s.ortho_setup_open() {
                Ok(x) => x,
                Err(e) => return println!("ERR|{}", esc(&e.0)),
            };
            let print = |st: &mut cd_core::ortho_chart::setup::OrthoSetup| {
                let g = st.grid();
                println!("L|{}|{}", st.tabs[st.combo].tab_name, g.title);
                grid("df", &g);
                println!("A|{}", st.avail_names().join("\t"));
            };
            print(&mut st);
            for op in &args[1..] {
                let p: Vec<&str> = op.split('~').collect();
                let rows = |x: &str| x.split(',').filter(|y| !y.is_empty()).map(|y| y.parse::<usize>().unwrap()).collect::<Vec<_>>();
                let r = match p[0] {
                    "combo" => {
                        st.combo = num(p[1]) as usize;
                        Ok(())
                    }
                    "left" => st.add(&sp(p[1]), &[]),
                    "avail" => {
                        st.grid();
                        st.add("", &rows(p[1]))
                    }
                    "right" => {
                        let rs = rows(p[1]);
                        match st.remove_question(&mut s, &rs) {
                            Ok(Some(q)) => {
                                println!("ASK|{}", esc(&q));
                                st.remove(&rs);
                                Ok(())
                            }
                            Ok(None) => {
                                st.remove(&rs);
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    "up" => st.up(&rows(p[1])).map(|_| ()),
                    "down" => st.down(&rows(p[1])).map(|_| ()),
                    "edit" => {
                        let mut e = st.edit_open(num(p[1]) as usize);
                        println!("E|{}|{}|{}|{}|{}", esc(&e.description), esc(&e.description_override), e.width, e.kind, esc(&e.pick_list));
                        e.description = sp(p[2]);
                        e.description_override = sp(p[3]);
                        e.width = p[4].into();
                        e.kind = num(p[5]) as u8;
                        e.pick_list = sp(p[6]).replace(';', "\r\n");
                        st.edit_save(&e)
                    }
                    "tabs" => st.tabs_changed(&mut s),
                    "save" => {
                        print(&mut st);
                        s.ortho_setup_save(&mut st)
                    }
                    "none" => {
                        print(&mut st);
                        Ok(())
                    }
                    _ => panic!("op {op}"),
                };
                if let Err(e) = r {
                    println!("MSG|{}", esc(&e.0));
                }
            }
        }
        "tabs" => {
            let mut t = s.ortho_tabs_open().unwrap();
            grid("tabs", &t.grid());
            for op in &args[1..] {
                let p: Vec<&str> = op.split('~').collect();
                let r = match p[0] {
                    "add" => t.edit(None, &sp(p[1]), p[2] == "1"),
                    "edit" => t.edit(Some(num(p[1]) as usize), &sp(p[2]), p[3] == "1"),
                    "up" => {
                        t.up(num(p[1]) as usize);
                        Ok(())
                    }
                    "down" => {
                        t.down(num(p[1]) as usize);
                        Ok(())
                    }
                    "save" => {
                        grid("tabs", &t.grid());
                        s.ortho_tabs_save(&mut t)
                    }
                    _ => panic!("op {op}"),
                };
                if let Err(e) = r {
                    println!("MSG|{}", esc(&e.0));
                }
            }
        }
        "button" => match s.ortho_chart_button().unwrap() {
            Some((b, more)) => println!("B|{b}|{}", more.join("\t")),
            None => println!("B|-"),
        },
        _ => panic!("mode"),
    }
}
