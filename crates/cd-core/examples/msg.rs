//! Messaging on cdtest (to compare with the reference program); same steps as its msg mode.
use cd_core::messaging::{MessageCompose, MessageFilter};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let defs = s.message_defs().unwrap();
    let idx = |list: &[cd_model::SigElementDef], n: &str| if n == "-" { None } else { list.iter().position(|d| d.sig_text == n) };
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "send" => {
                let c = MessageCompose { text: f[1].into(), to: idx(&defs.users, f[2]), from: idx(&defs.users, f[3]), extra: idx(&defs.extras, f[4]) };
                s.message_send(&c, &defs, idx(&defs.messages, f[5])).unwrap();
            }
            "ack" => {
                let m = s.db.select::<cd_model::SigMessage>("WHERE SigText = ?", (f[1].to_string(),)).unwrap();
                s.message_ack(&m).unwrap();
            }
            _ => {
                let filt = MessageFilter { include_acked: f[1] == "Y", days: f[2].into(), view_user: idx(&defs.users, f[3]) };
                for r in s.message_rows(&filt, &defs).unwrap() {
                    println!("{}|{}|{}|{}", r.cells[0], r.cells[1], if r.cells[3].is_empty() { "" } else { "A" }, r.cells[4]);
                }
            }
        }
    }
}
