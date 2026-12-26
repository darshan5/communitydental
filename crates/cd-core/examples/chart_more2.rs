//! The ortho chart's ortho case information grid on cdtest, to compare with the reference program:
//! chart_more2 orthocase pat...
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("orthocase") {
        for a in &args[1..] {
            let pat: i64 = a.parse().unwrap();
            println!("pat {pat}");
            for (k, v) in s.ortho_case_info(pat).unwrap() {
                println!("{k}|{v}");
            }
        }
    }
}
