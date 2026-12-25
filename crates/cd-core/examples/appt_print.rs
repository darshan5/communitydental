//! The appointment book printout for a day, as a PDF (to compare with 24.3's PrintPage).
//! cargo run -p cd-core --example appt_print -- YYYYMMDD VIEWNUM START STOP FONT COLS Y|N COLOR OUT.pdf
use cd_core::appt_print::{layout, pages, PrintOpts};
use cd_db::Settings;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = cd_core::auth::log_on(cd_core::open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let date = chrono::NaiveDate::parse_from_str(&a[1], "%Y%m%d").unwrap();
    let view: i64 = a[2].parse().unwrap();
    let day = s.schedule(date, if view == 0 { None } else { Some(view) }).unwrap();
    let o = PrintOpts { start_hour: a[3].parse().unwrap(), stop_hour: a[4].parse().unwrap(), font_size: a[5].parse().unwrap(), cols: a[6].parse().unwrap(), landscape: a[7] == "Y", color: a[8].parse().unwrap() };
    let (m, parts) = pages(&day, &o);
    println!("ops {} provs {} appts {} header {} line {}", day.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(","), day.prov_bars.len(), day.blocks.len(), m.header_h, m.height_line);
    for p in &parts {
        println!("page {:?}", p);
    }
    let doc = layout(&day, &o);
    std::fs::write(&a[9], cd_core::sheets_print::pdf::write(&doc, "Appointments")).unwrap();
    println!("pages {}", doc.pages.len());
}
