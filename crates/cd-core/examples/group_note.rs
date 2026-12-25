//! Group notes on cdtest (to compare with the reference program): group_note groupnote pat:procs:save|delete|cancel[:note],
//! or group_note groupopen grp:save|lock|invalidate|append[:text] for an existing group note.
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    if std::env::args().nth(1).as_deref() == Some("groupopen") {
        for a in std::env::args().skip(2) {
            let f: Vec<&str> = a.splitn(3, ':').collect();
            let v = match s.group_note_open(f[0].parse().unwrap()) {
                Ok(v) => v,
                Err(e) => {
                    println!("refused {a}: {}", e.0);
                    continue;
                }
            };
            let text = f.get(2).map(|x| x.to_string());
            let r = match f[1] {
                "save" => s.group_note_save(&v, &text.unwrap_or(v.old_note.clone())),
                "lock" => s.group_note_lock(&v, &text.unwrap_or(v.old_note.clone())),
                "invalidate" => s.group_note_invalidate(&v),
                _ => s.group_note_append(&v, &text.unwrap_or_default()),
            };
            println!("{} {:?}", f[1], r.map_err(|e| e.0));
        }
        return;
    }
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.splitn(4, ':').collect();
        let procs: Vec<i64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
        let v = match s.group_note_create(f[0].parse().unwrap(), &procs) {
            Ok(v) => v,
            Err(e) => {
                println!("refused {a}: {}", e.0);
                continue;
            }
        };
        let r = match f[2] {
            "save" => {
                let note = f.get(3).map(|x| x.to_string()).unwrap_or(v.old_note.clone());
                s.group_note_save(&v, &note)
            }
            "delete" => s.group_note_delete(&v),
            _ => s.group_note_cancel(&v),
        };
        println!("{} {:?}", f[2], r.map_err(|e| e.0));
    }
}
