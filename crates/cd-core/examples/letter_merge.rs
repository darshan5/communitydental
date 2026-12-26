//! Letter merges, to compare with 24.3's (scripts/oracle/LetterMergeRef.cs). Same modes and output.
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.select::<UserGroupAttach>("WHERE UserNum = ?", (s.user.user_num,)).unwrap().into_iter().map(|g| g.user_group_num).collect();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let num = |x: &str| x.parse::<i64>().unwrap();
    let letter = |s: &mut Session, n: i64| s.db.select_one::<LetterMerge>(n).unwrap().unwrap();
    match a[0].as_str() {
        "fields" => println!("{}", s.letter_merge_fields(num(&a[1])).unwrap().join("|")),
        "data" => match s.letter_merge_data(num(&a[2]), num(&a[1])) {
            Ok(b) => {
                std::fs::write(&a[3], b).unwrap();
                println!("OK");
            }
            Err(e) => println!("ERROR {}", e.0),
        },
        "save" => {
            let fields: Vec<&str> = a[6].split(',').filter(|x| !x.is_empty()).collect();
            let mut e = s.letter_merge_edit_open(LetterMerge { category: num(&a[1]), ..Default::default() }, true).unwrap();
            e.letter.description = a[2].clone();
            e.letter.template_name = a[3].clone();
            e.letter.data_file_name = a[4].clone();
            e.letter.image_folder = num(&a[5]);
            for (i, f) in cd_core::letter_merge::pat_fields().iter().enumerate() {
                e.pat_sel[i] = fields.contains(f);
            }
            for (i, f) in cd_core::letter_merge::REF_FIELDS.iter().enumerate() {
                e.ref_sel[i] = fields.contains(&format!("referral.{f}").as_str());
            }
            for (i, f) in cd_core::letter_merge::OTHER_FIELDS.iter().enumerate() {
                e.other_sel[i] = fields.contains(f);
            }
            match s.letter_merge_edit_save(&mut e) {
                Ok(()) => println!("num={}", e.letter.letter_merge_num),
                Err(x) => println!("ERROR {}", x.0),
            }
        }
        "sent" => {
            let l = letter(&mut s, num(&a[1]));
            let v = cd_core::letter_merge::LetterMergesView { pat_num: num(&a[2]), letters: vec![l], letter: Some(0), ..Default::default() };
            println!("num={}", s.letter_merge_sent(&v).unwrap());
        }
        "delete" => {
            s.letter_merge_delete(num(&a[1])).unwrap();
            println!("OK");
        }
        _ => eprintln!("unknown mode"),
    }
}
