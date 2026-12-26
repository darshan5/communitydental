//! HTML email, to compare with 24.3's (scripts/oracle/EmailRef.cs modes xhtml, contains, validate, replyimg, display).
//! Read only.
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn e(s: &str) -> String {
    s.replace('\r', "\\r").replace('\n', "\\n")
}

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let read = |p: &str| String::from_utf8(std::fs::read(p).unwrap()).unwrap().trim_start_matches('\u{feff}').to_string();
    match args[0].as_str() {
        "xhtml" => match s.markup_to_html(&read(&args[1]), args[2] == "1") {
            Ok(h) => println!("OK {}", e(&h)),
            Err(m) => println!("ERR {}", e(&m)),
        },
        "contains" => println!("{}", if cd_core::markup::contains_od_html_tags(&read(&args[1])) { "True" } else { "False" }),
        "validate" => {
            // The rich text box keeps "\n" line ends.
            let t = read(&args[1]).replace("\r\n", "\n").replace('\r', "\n");
            let folder = s.email_image_path();
            let mut path = || folder.clone();
            let ok = cd_core::markup::validate_markup_email(&t, true, &mut path, &mut |p: &str| std::path::Path::new(p).is_file(), &mut |_: &str| false);
            println!("{}", if ok.is_ok() { "True" } else { "False" });
            if let Err(m) = ok {
                eprintln!("{m}");
            }
        }
        "replyimg" => {
            let a = s.db.select_one::<EmailAddress>(args[2].parse::<i64>().unwrap()).unwrap().unwrap();
            let m = s.db.select_one::<EmailMessage>(args[1].parse::<i64>().unwrap()).unwrap().unwrap();
            let mut r = if args[3] == "reply" { cd_core::email::create_reply(&m, &a, false) } else { cd_core::email::create_forward(&m, &a) };
            let att = s.reply_images(&mut r, &m).unwrap();
            println!("body={}", e(&r.body_text));
            println!("raw={}", e(&r.raw_email_in));
            println!("html={} attach={}", r.html_type.0, att.iter().map(|x| x.actual_file_name.clone()).collect::<Vec<_>>().join(","));
        }
        "display" => {
            let m = s.db.select_one::<EmailMessage>(args[1].parse::<i64>().unwrap()).unwrap().unwrap();
            let d = s.email_display(&m);
            println!("images={}", if d.has_images { "True" } else { "False" });
            println!("body={}", e(&d.body));
            if let Some(h) = d.html {
                println!("html={}", e(&h));
            } else if d.error.is_some() {
                println!("html=ERR");
            }
        }
        _ => eprintln!("unknown mode"),
    }
}
