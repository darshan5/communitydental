//! Email compose, to compare with 24.3's (scripts/oracle/EmailRef.cs). Same modes; only save writes.
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn e(s: &str) -> String {
    s.replace('\r', "\\r").replace('\n', "\\n")
}

fn print(c: &cd_core::email::Compose) {
    let m = &c.msg;
    println!("pat={}", m.pat_num);
    println!("to={}", e(&m.to_address));
    println!("from={}", e(&m.from_address));
    println!("cc={}", e(&m.cc_address));
    println!("subject={}", e(&m.subject));
    println!("body={}", e(&m.body_text));
    println!("type={} html={}", m.msg_type, m.html_type.0);
}

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.select::<UserGroupAttach>("WHERE UserNum = ?", (s.user.user_num,)).unwrap().into_iter().map(|g| g.user_group_num).collect();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let addr = |s: &mut Session, n: &str| s.db.select_one::<EmailAddress>(n.parse::<i64>().unwrap()).unwrap().unwrap();
    match args[0].as_str() {
        // Reply and forward: the message CreateReply/CreateForward build (before the window adds the autograph).
        "reply" | "forward" => {
            let a = addr(&mut s, &args[2]);
            let m = s.db.select_one::<EmailMessage>(args[1].parse::<i64>().unwrap()).unwrap().unwrap();
            let secure = cd_core::email::is_secure_webmail(m.sent_or_received.0) || matches!(m.sent_or_received.0, 14..=16);
            let msg = if args[0] == "reply" { cd_core::email::create_reply(&m, &a, args[3] == "1" || secure) } else { cd_core::email::create_forward(&m, &a) };
            let c = cd_core::email::Compose { msg, ..Default::default() };
            print(&c);
        }
        "template" => {
            let pat = s.db.select_one::<Patient>(args[2].parse::<i64>().unwrap()).unwrap();
            let c = cd_core::email::Compose { patient: pat, ..Default::default() };
            let t = s.db.select_one::<EmailTemplate>(args[1].parse::<i64>().unwrap()).unwrap().unwrap();
            println!("subject={}", e(&s.template_fields(&t.subject, &c).unwrap()));
            println!("body={}", e(&s.template_fields(&t.body_text, &c).unwrap()));
        }
        "autograph" => {
            let g = s.db.select_one::<EmailAutograph>(args[1].parse::<i64>().unwrap()).unwrap().unwrap();
            let body = std::fs::read_to_string(&args[2]).unwrap();
            println!("html={}", if cd_core::email::autograph_is_html(&g.autograph_text) { "True" } else { "False" });
            println!("body={}", e(&cd_core::email::insert_autograph(&body, &g)));
        }
        "decode" => println!("{}", e(&cd_core::email::inline_decoded(&args[1]))),
        "save" => {
            let a = addr(&mut s, &args[2]);
            let mut c = s.compose_new(&a, args[1].parse().unwrap()).unwrap();
            c.msg.to_address = "peggy@example.com".into();
            c.msg.subject = "Saved subject".into();
            c.msg.body_text = "Saved body\r\nline 2".into();
            if args[3] != "-" {
                s.compose_add_file(&mut c, &args[3]).unwrap();
            }
            s.compose_save(&mut c).unwrap();
            s.compose_close(&c).unwrap();
            println!("num={}", c.msg.email_message_num);
            for x in &c.attachments {
                let p = s.attach_file_path(x).unwrap();
                println!("attach={}|{}|{}|{}", x.email_attach_num, x.displayed_file_name, x.actual_file_name, if std::path::Path::new(&p).exists() { "True" } else { "False" });
            }
        }
        _ => eprintln!("unknown mode"),
    }
}
