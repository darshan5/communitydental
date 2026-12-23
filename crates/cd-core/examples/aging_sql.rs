//! Prints the aging query for a guarantor as of a date (to compare with the reference program's agingsql).
fn main() {
    let settings = cd_db::Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = cd_core::auth::log_on(cd_core::open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().skip(1).collect();
    println!("{}", s.aging_query(chrono::NaiveDate::parse_from_str(&a[0], "%Y-%m-%d").unwrap(), a[1].parse().unwrap()).unwrap());
}
