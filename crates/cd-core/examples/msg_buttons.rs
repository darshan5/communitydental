//! The message buttons and messaging setup on cdtest, as MsgRef.exe: COMPUTER STEP... (see MsgRef.cs for the steps).
use cd_core::msg_buttons as mb;
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::{SigButDef, SigElementDef, SignalElementType};

fn t(s: &str) -> SignalElementType {
    match s {
        "U" => SignalElementType::User,
        "E" => SignalElementType::Extra,
        _ => SignalElementType::Message,
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let comp = a[0].clone();
    let mut grid = s.light_grid_load(&comp, None).unwrap();
    for step in &a[1..] {
        let p: Vec<&str> = step.split(':').collect();
        let c = |x: &str| if x == "-" { String::new() } else { x.to_string() };
        match p[0] {
            "grid" => {
                for (i, b) in grid.buttons.iter().enumerate() {
                    println!("btn {i}|{}|{}|{}", b.text, b.color, if b.active.is_some() { "active" } else { "-" });
                }
            }
            "click" => {
                let i: usize = p[1].parse().unwrap();
                let was = grid.buttons.get(i).map(|b| (b.active.is_some(), b.def.clone()));
                let cut = if p.len() > 2 { chrono::NaiveDateTime::parse_from_str(p[2], "%Y%m%d%H%M").unwrap() } else { chrono::Local::now().naive_local() };
                s.light_click(&mut grid, i, cut).unwrap();
                match was {
                    Some((true, _)) => println!("acked {i}"),
                    Some((false, Some(d))) if d.sig_element_def_num_user != 0 || d.sig_element_def_num_extra != 0 || d.sig_element_def_num_msg != 0 => println!("sent {i}"),
                    _ => println!("nothing {i}"),
                }
            }
            "aptlists" => {
                // The choices without the "My Inbox: " entry FillGrid adds on top.
                let me = s.user.task_list_in_box;
                for (l, _) in s.task_send_choices(cd_model::TaskObjectType::Appointment, false).unwrap() {
                    if l.descript.starts_with("My Inbox: ") && l.task_list_num == me {
                        continue;
                    }
                    println!("list {}|{}", l.task_list_num, l.descript);
                }
            }
            "aptdesc" => {
                let e = s.appt_task_new(p[1].parse().unwrap(), 0).unwrap();
                println!("desc {}", e.object_desc);
                s.db.execute("DELETE FROM task WHERE TaskNum = ?", (e.task.task_num,)).unwrap();
            }
            "rows" => {
                let all = p[1] == "all";
                let defs = s.sig_but_defs_by_computer(if all { "" } else { p[1] }).unwrap();
                for (i, r) in s.messaging_button_rows(&defs, all).unwrap().iter().enumerate() {
                    println!("row {i}|{r}");
                }
            }
            "elnew" => {
                let d = SigElementDef { sig_element_type: t(p[1]), light_color: p[4].parse().unwrap(), ..Default::default() };
                s.sig_element_save(&d, true, p[3], p[2]).unwrap();
                println!("elnew");
            }
            "elup" | "eldown" => {
                let list = s.sig_element_sub_list(t(p[1])).unwrap();
                s.sig_element_move(&list, p[2].parse().unwrap(), p[0] == "elup").unwrap();
                println!("{}", p[0]);
            }
            "butnew" => {
                let el = |s: &mut cd_core::Session, x: &str| -> i64 {
                    if x == "-" {
                        return 0;
                    }
                    s.sig_element_defs().unwrap().into_iter().find(|d| d.sig_text == x).map_or(0, |d| d.sig_element_def_num)
                };
                let (u, x, m) = (el(&mut s, p[5]), el(&mut s, p[6]), el(&mut s, p[7]));
                let d = SigButDef { computer_name: c(p[1]), button_index: p[2].parse().unwrap(), ..Default::default() };
                s.sig_but_save(&d, true, p[3], p[4], u, x, m).unwrap();
                println!("butnew");
            }
            "butup" | "butdown" => {
                let arr = s.sig_but_defs_by_computer(&c(p[1])).unwrap();
                if let Some(sel) = mb::by_index(p[2].parse().unwrap(), &arr) {
                    let arr = if p[0] == "butup" { mb::sig_but_move_up(&sel, &arr) } else { mb::sig_but_move_down(&sel, &arr) };
                    if s.sig_but_update_indexes(&arr).unwrap() {
                        println!("changed");
                    }
                }
                println!("{}", p[0]);
            }
            _ => {}
        }
        if ["butnew", "butup", "butdown"].contains(&p[0]) {
            grid = s.light_grid_load(&comp, Some(&grid)).unwrap();
        }
    }
}
