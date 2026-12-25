//! Claim form printing, to compare with 24.3's (scripts/oracle/ClaimPrintRef.cs). cdtest only.
//!   fill <claimNum> [claimFormNum]   every item's text on every page (page|itemNum|field|text), then the text items'
//!                                     boxes (pos|page|itemNum|x|y|w|h, x after right alignment)
//!   blank                             the default claim form with blank text
//!   pdf <claimNum> <out.pdf>          the claim as a PDF
//!   printedit <claimNum> / printpreview <claimNum> / printqueue <claimNum>   what printing writes (writes rows)
use cd_core::claim_print::{self, Prepared};
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn dump(p: &Prepared) {
    let esc = |v: &str| v.replace('\r', "\\r").replace('\n', "\\n");
    let num = |v: f32| {
        let s = format!("{:.3}", v);
        let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
        if s == "-0" { "0".to_string() } else { s }
    };
    for page in 0..p.page_count() {
        let strings = p.page_strings(page);
        for (i, it) in p.form.items.iter().enumerate() {
            println!("{}|{}|{}|{}", page, it.claim_form_item_num, it.field_name, esc(&strings[i]));
        }
        for (i, it) in p.form.items.iter().enumerate() {
            if !it.image_file_name.is_empty() {
                continue;
            }
            let mut x = it.x_pos + p.form.form.offset_x as f32;
            if claim_print::right_aligned(&it.field_name) {
                x -= claim_print::measure_width(&strings[i], &p.form.form.font_name, p.form.form.font_size);
            }
            println!("pos|{}|{}|{}|{}|{}|{}", page, it.claim_form_item_num, num(x), num(it.y_pos + p.form.form.offset_y as f32), num(it.width), num(it.height));
        }
    }
}

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (s.user.user_num,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
    // The test server's clock is UTC; an office's server runs on local time (24.3's Debug build, the reference, uses the
    // local clock for the date sent).
    let offset = chrono::Local::now().format("%:z").to_string();
    s.db.execute(&format!("SET time_zone = '{offset}'"), ()).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "fill" => {
            let form = args.get(2).map(|n| s.claim_form_load(n.parse().unwrap()).unwrap().unwrap());
            match s.claim_print_prepare(args[1].parse().unwrap(), form) {
                Ok(p) => dump(&p),
                Err(e) => println!("failed: {}", e.0),
            }
        }
        "blank" => dump(&s.claim_print_blank().unwrap()),
        "pdf" => {
            let p = s.claim_print_prepare(args[1].parse().unwrap(), None).unwrap();
            std::fs::write(&args[2], s.claim_print_pdf(&p)).unwrap();
        }
        "printedit" => {
            let c = s.db.select_one::<Claim>(args[1].parse().unwrap()).unwrap().unwrap();
            s.claim_printed_from_edit(c.claim_num, true, c.sec_date_t_edit).unwrap();
        }
        "printpreview" => s.claim_printed_from_preview(args[1].parse().unwrap()).unwrap(),
        "printqueue" => {
            let c = s.db.select_one::<Claim>(args[1].parse().unwrap()).unwrap().unwrap();
            println!("received={}", if s.claim_printed_from_queue(c.claim_num, &c.claim_status, c.pat_num).unwrap() { "True" } else { "False" });
        }
        _ => eprintln!("unknown mode"),
    }
}
