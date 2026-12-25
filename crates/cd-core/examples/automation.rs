//! The automation port, mode for mode with AutomationRef (D:\Code\test\opendental\scripts\oracle\AutomationRef.cs):
//!   automation list
//!   automation trigger <trigger int> <codes comma|-> <patNum> <aptNum> <Y|N> [rx:<rxNum>|cps:<claimNum>]
//!   automation edit <automationNum|new> "<desc>|<trigger>|<codes>|<action index>|<object index or ->|<message>" [cancel|delete]
//!   automation cond <automationNum> <conditionNum|new> "<field index>|<comparison index>|<text>" [delete]
//! Only cdtest.
use cd_core::automation::{AutoUi, TriggerObj};
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::{AutomationCondition, ClaimProc, EnumAutomationTrigger, RxPat};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let db = open(&settings).unwrap();
    let mut s: Session = auth::log_on(db, "admin", "").map_err(|e| e.1).unwrap();
    match args[0].as_str() {
        "list" => {
            for r in s.automation_rows().unwrap() {
                println!("{}|{}", r.automation_num, r.cells.join("|"));
            }
        }
        "trigger" => {
            let trig = EnumAutomationTrigger(args[1].parse().unwrap());
            let codes: Option<Vec<String>> = if args[2] == "-" { None } else { Some(args[2].split(',').map(String::from).collect()) };
            let pat: i64 = args[3].parse().unwrap();
            let apt: i64 = args[4].parse().unwrap();
            let yes = args[5] == "Y";
            let obj = match args.get(6) {
                Some(a) if a.starts_with("rx:") => TriggerObj::Rx(vec![s.db.select_one::<RxPat>(a[3..].parse().unwrap()).unwrap().unwrap()]),
                Some(a) if a.starts_with("cps:") => TriggerObj::ClaimProcs(s.db.select::<ClaimProc>("WHERE ClaimNum = ?", (a[4..].parse::<i64>().unwrap(),)).unwrap()),
                _ => TriggerObj::None,
            };
            let happened = s.automation_trigger(trig, codes.as_deref(), pat, apt, &obj);
            for item in cd_core::automation::take_pending() {
                match item {
                    AutoUi::Message(m) => println!("MSG|{}", m.replace("\r\n", "\\n")),
                    AutoUi::Commlog(c) => println!("COMMLOG|{}|{}|{}|{}|{}", c.pat_num, c.comm_type, c.note, c.mode.0, c.user_num),
                    AutoUi::Sheet(f) => {
                        let n = f.fields.iter().filter(|x| x.field_type != cd_model::SheetFieldType::Parameter).count();
                        let params: Vec<String> = std::iter::once(format!("PatNum={}", f.sheet.pat_num)).chain(f.params.iter().map(|(k, v)| format!("{k}={v}"))).collect();
                        println!("SHEET|{}|{}|{}|{}", f.sheet.description, f.sheet.sheet_def_num, n, params.join(","));
                    }
                    AutoUi::Deceased { pat_num, status, text, appts } => {
                        println!("ASK|{}", text.replace("\r\n", "\\n"));
                        if yes {
                            s.automation_deceased_yes(pat_num, status, &appts).unwrap();
                        }
                    }
                }
            }
            match happened {
                Ok(h) => println!("HAPPENED|{}", if h { "True" } else { "False" }),
                Err(e) => println!("ERROR|{}", e.0),
            }
        }
        "edit" => {
            let is_new = args[1] == "new";
            let mut e = if is_new { s.automation_add().unwrap() } else { s.automation_edit(args[1].parse().unwrap()).unwrap() };
            let p: Vec<&str> = args[2].split('|').collect();
            e.description = p[0].into();
            e.set_trigger(p[1].parse().unwrap());
            e.proc_codes = p[2].into();
            if p[3] != "-" {
                e.set_action(Some(p[3].parse().unwrap()));
            } else {
                let a = e.action;
                e.set_action(a);
            }
            if p[4] != "-" {
                e.object = Some(p[4].parse().unwrap());
            }
            e.message = p[5].into();
            println!("ACTION|{}|OBJECT|{}", e.action.map_or(-1, |x| x as i64), e.object.map_or(-1, |x| x as i64));
            let mode = args.get(3).map_or("save", |s| s.as_str());
            let result = match mode {
                "save" => match s.automation_save(&e) {
                    Ok(()) => "OK".to_string(),
                    Err(err) => format!("MSG {}", err.0),
                },
                _ => {
                    if mode == "delete" || is_new {
                        s.automation_delete(e.saved.automation_num).unwrap();
                    }
                    if mode == "delete" && !is_new { "OK".into() } else { "Cancel".into() }
                }
            };
            println!("RESULT|{}|{}", result, e.saved.automation_num);
        }
        "cond" => {
            let auto: i64 = args[1].parse().unwrap();
            let mut c = if args[2] == "new" {
                Session::automation_cond_new(auto)
            } else {
                Session::automation_cond_open(&s.db.select_one::<AutomationCondition>(args[2].parse().unwrap()).unwrap().unwrap())
            };
            let p: Vec<&str> = args[3].split('|').collect();
            c.field = p[0].parse().unwrap();
            c.comparison = p[1].parse().unwrap();
            c.text = p[2].into();
            if args.get(4).map(String::as_str) == Some("delete") {
                s.automation_cond_delete(c.cond.automation_condition_num).unwrap();
                println!("RESULT|OK");
                return;
            }
            match s.automation_cond_save(&c) {
                Ok(()) => println!("RESULT|OK|0"),
                Err(e) => println!("RESULT|MSG {}", e.0),
            }
        }
        _ => {}
    }
}
