//! Task writes on cdtest, step by step as the reference program's taskact mode:
//! new|Tab|tree|descript|Y/N|prio|reminderIdx[|cancel], edit|task|descript|Y/N/D|prio, note|task|text|save/cancel,
//! send|task|lists, done|read|cut|copy|tome|Tab|tree|task, cutl|Tab|tree|list, paste|Tab|tree, prio|Tab|tree|task|def,
//! delt|task, dellist|list, sub|list, unsub|list, arch|list, newlist|Tab|tree|descript.
use cd_core::tasks::{TaskTab, TaskView};
use cd_core::tasks_edit::{TaskClip, TaskEdit};
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;

fn tab(s: &str) -> TaskTab {
    match s {
        "ForUser" => TaskTab::ForUser,
        "UserNew" => TaskTab::UserNew,
        "Reminders" => TaskTab::Reminders,
        "RepeatingSetup" => TaskTab::Repeating,
        _ => TaskTab::Main,
    }
}

fn nav(s: &mut Session, v: &mut TaskView, t: &str, tree: &str) {
    s.tasks_tab(v, tab(t)).unwrap();
    if tree != "-" {
        for n in tree.split(',') {
            let l = s.db.select_one::<TaskList>(n.parse::<i64>().unwrap()).unwrap().unwrap();
            s.tasks_open_list(v, l).unwrap();
        }
    }
}

fn fill(e: &mut TaskEdit, descript: &str, chk: &str, prio: i64) {
    if !descript.is_empty() {
        e.descript = descript.into();
    }
    match chk {
        "Y" => e.check_new = true,
        "N" => e.check_new = false,
        "D" => e.check_done = true,
        _ => {}
    }
    if prio != 0 {
        e.priority = prio;
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut v = s.tasks_open().unwrap();
    let mut clip = TaskClip::default();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let num = |i: usize| f[i].parse::<i64>().unwrap();
        let r: Result<String, cd_core::Error> = (|| -> Result<String, cd_core::Error> {
            match f[0] {
                "new" => {
                    nav(&mut s, &mut v, f[1], f[2]);
                    let mut e = s.task_new(&v, f[6] == "1")?;
                    fill(&mut e, f[3], f[4], num(5));
                    if f.len() > 7 && f[7] == "cancel" {
                        s.task_edit_cancel(&mut e)?;
                        return Ok(format!("CANCELED {}", e.task.task_num));
                    }
                    let ok = s.task_edit_save(&mut e);
                    Ok(format!("NEW {} {}", e.task.task_num, ok.map_or_else(|x| x.to_string(), |_| "True".into())))
                }
                "edit" | "note" | "send" => {
                    let mut e = s.task_edit_open(num(1))?;
                    match f[0] {
                        "edit" => {
                            fill(&mut e, f[2], f[3], num(4));
                            s.task_edit_save(&mut e)?;
                            Ok("SAVE".into())
                        }
                        "send" => {
                            let lists: Vec<i64> = f[2].split(',').map(|x| x.parse().unwrap()).collect();
                            s.task_edit_send(&mut e, &lists)?;
                            Ok("SENT".into())
                        }
                        _ => {
                            s.task_note_add(&mut e, f[2])?;
                            if f[3] == "save" {
                                s.task_edit_save(&mut e)?;
                            } else {
                                s.task_edit_cancel(&mut e)?;
                            }
                            Ok("NOTE".into())
                        }
                    }
                }
                "done" | "read" | "cut" | "copy" | "tome" => {
                    nav(&mut s, &mut v, f[1], f[2]);
                    let t = num(3);
                    let task = s.db.select_one::<Task>(t)?;
                    match f[0] {
                        "done" => s.tasks_done(&mut v, t)?,
                        "read" => s.tasks_mark_read(&mut v, t)?,
                        "cut" => s.tasks_cut(&mut clip, None, task),
                        "copy" => s.tasks_copy(&mut clip, None, task)?,
                        _ => {
                            s.tasks_send_to_me(&mut v, t)?;
                        }
                    }
                    Ok(f[0].to_uppercase())
                }
                "cutl" => {
                    nav(&mut s, &mut v, f[1], f[2]);
                    let l = s.db.select_one::<TaskList>(num(3))?;
                    s.tasks_cut(&mut clip, l, None);
                    Ok("CUTL".into())
                }
                "paste" => {
                    nav(&mut s, &mut v, f[1], f[2]);
                    s.tasks_paste(&mut v, &mut clip)?;
                    Ok("PASTE".into())
                }
                "prio" => {
                    nav(&mut s, &mut v, f[1], f[2]);
                    s.tasks_set_priority(&mut v, num(3), num(4))?;
                    Ok("PRIO".into())
                }
                "delt" => s.tasks_delete_task(&mut v, num(1)).map(|_| "DELT".into()),
                "dellist" => s.tasks_delete_list(&mut v, num(1)).map(|_| "DELLIST".into()),
                "sub" => s.tasks_subscribe(&mut v, num(1)).map(|_| "SUB".into()),
                "unsub" => s.tasks_unsubscribe(&mut v, num(1)).map(|_| "UNSUB".into()),
                "arch" => s.tasks_archive(&mut v, num(1)).map(|_| "ARCH".into()),
                "newlist" => {
                    nav(&mut s, &mut v, f[1], f[2]);
                    let mut e = s.task_list_new(&v)?;
                    e.descript = f[3].into();
                    s.task_list_save(&mut v, &mut e)?;
                    Ok(format!("NEWLIST {}", e.list.task_list_num))
                }
                x => Ok(format!("unknown step {x}")),
            }
        })();
        println!("{}", r.unwrap_or_else(|e| format!("ERROR {e}")));
    }
}
