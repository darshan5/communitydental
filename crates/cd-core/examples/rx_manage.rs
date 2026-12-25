//! Rx Manage on cdtest, as the reference program RxManageRef (same modes and output):
//!   rx_manage grid <patNum> | printed <rxNum,...> | multi <rxNum,...> | norms <text> <E|S> <Y|N>
use cd_core::rx_manage::RxPrint;
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::*;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rxs = |s: &mut cd_core::Session, a: &str| -> Vec<RxPat> { a.split(',').map(|x| s.db.select_one::<RxPat>(x.parse::<i64>().unwrap()).unwrap().unwrap()).collect() };
    match args[0].as_str() {
        "grid" => {
            let v = s.rx_manage_open(args[1].parse().unwrap()).unwrap();
            for r in &v.rows {
                println!("{}", r.join(" | "));
            }
        }
        "printed" => {
            let mut list = rxs(&mut s, &args[1]);
            let what = if list.len() == 1 { RxPrint::One(list.remove(0)) } else { RxPrint::Many(list) };
            s.rx_manage_printed(&what).unwrap();
        }
        "multi" => {
            let list = rxs(&mut s, &args[1]);
            match s.rx_multi_sheets(&list) {
                Ok(sheets) => {
                    for (b, f) in sheets.iter().enumerate() {
                        println!("SHEET {b}");
                        let mut fields: Vec<&SheetField> = f.fields.iter().filter(|x| x.field_type == SheetFieldType::OutputText || x.field_type == SheetFieldType::StaticText).collect();
                        fields.sort_by(|a, c| a.field_name.cmp(&c.field_name).then(a.y_pos.cmp(&c.y_pos)));
                        for x in fields {
                            println!("  {}={} size={} grow={}", x.field_name, x.field_value.replace("\r\n", "~"), x.font_size, x.growth_behavior.0);
                        }
                    }
                }
                Err(e) => println!("MSG {e}"),
            }
        }
        "norms" => {
            for (n, _, _) in s.rx_norms(&args[1], args[2] == "E", args[3] == "Y").unwrap() {
                println!("{} | {}", n.rx_cui, n.description);
            }
        }
        x => panic!("{x}"),
    }
}
