//! Patient field windows, quick paste and Misc Tools, step for step as the reference program NoteToolsRef (same
//! arguments, same output):
//!   patfield <pat> <field name> <value|-> [hiddenok Y/N]   PatFieldL.OpenPatField, the box set to the value, Save
//!   qpsub <type> <text>      QuickPasteNotes.Substitute ("~" in the text is a line break)
//!   qpdefault <type>         QuickPasteCats.GetDefaultType
//!   autoclose <old Y/N> <ins Y/N> | dupcount | dupclear | proclock <date1> <date2>
use cd_core::pat_field_edit::{PatFieldKind, PatFieldSaved};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = match auth::log_on(open(&settings).unwrap(), "admin", "") {
        Ok(s) => s,
        Err((_, e)) => panic!("{e}"),
    };
    match a[0].as_str() {
        "patfield" => {
            let pat: i64 = a[1].parse().unwrap();
            let name = &a[2];
            let value = if a[3] == "-" { String::new() } else { a[3].clone() };
            let hidden_ok = a.get(4).is_some_and(|x| x == "Y");
            let def = s.db.select::<cd_model::PatFieldDef>("WHERE FieldName = ?", (name.clone(),)).unwrap().into_iter().next();
            let e = match def {
                Some(d) => s.pat_field_open_def(d.pat_field_def_num, pat, false).unwrap(),
                None => {
                    let f = s.db.select::<cd_model::PatField>("WHERE PatNum = ? AND FieldName = ?", (pat, name.clone())).unwrap().remove(0);
                    Some(s.pat_field_open_field(f.pat_field_num, false).unwrap())
                }
            };
            let Some(mut e) = e else {
                println!("NONE");
                return;
            };
            println!("OPEN {:?} new={} picks={}", e.kind, e.is_new, e.picks.iter().map(|p| p.0.clone()).collect::<Vec<_>>().join(","));
            println!("SEL {}", e.pick_sel.map(|i| e.picks[i].0.clone()).unwrap_or("-".into()));
            match e.kind {
                PatFieldKind::Check => e.checked = value == "1",
                PatFieldKind::Pick => e.pick_sel = if value.is_empty() { None } else { e.picks.iter().position(|p| p.0 == value) },
                _ => e.text = value,
            }
            match s.pat_field_save(&mut e, hidden_ok) {
                Ok(PatFieldSaved::AskHidden) => println!("ASKHIDDEN"),
                Ok(r) => println!("{}", if r == PatFieldSaved::Ok { "OK" } else { "CANCEL" }),
                Err(err) => println!("MSG {}", err.0),
            }
        }
        "qpsub" => {
            let t: i32 = a[1].parse().unwrap();
            println!("{}", s.quick_paste_substitute(&a[2].replace('~', "\r\n"), t).unwrap().replace("\r\n", "~"));
        }
        "qpdefault" => {
            let t: i32 = a[1].parse().unwrap();
            let v = s.quick_paste_open_select(t).unwrap();
            println!("{}", v.cat_index.map(|i| i as i64).unwrap_or(-1));
        }
        "autoclose" => println!("{}", s.pay_plans_auto_close(a[1] == "Y", a[2] == "Y", None).unwrap()),
        "dupcount" => println!("{}", s.duplicate_blockout_count().unwrap()),
        "dupclear" => {
            let n = s.duplicate_blockout_count().unwrap();
            match s.duplicate_blockouts_clear(n) {
                Ok(()) => println!("DONE"),
                Err(e) => println!("MSG {}", e.0),
            }
        }
        "proclock" => match s.proc_lock_tool(&a[1], &a[2]) {
            Ok(()) => println!("OK"),
            Err(e) => println!("MSG {}", e.0),
        },
        _ => panic!("unknown mode"),
    }
}
