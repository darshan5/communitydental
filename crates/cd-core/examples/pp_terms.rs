//! The classic Payment Plan Terms printout on cdtest, to compare with the reference program PPTermsRef:
//! pp_terms pat|dyn <payPlanNum> <outdir>: the report's objects, sections, row heights and page count (then each page's
//! drawn text), and the pages as pictures at 200 dpi (<outdir>/rs_<n>.png).
use cd_core::{auth, open, raster};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().collect();
    let num: i64 = args[2].parse().unwrap();
    let out = std::path::PathBuf::from(&args[3]);
    let report = if args[1] == "pat" {
        let (v, mut f) = s.pay_plan_open(num).unwrap();
        let t = s.pay_plan_fill(&v, &mut f).unwrap();
        s.pay_plan_terms_pat(&v, &f, &t.rows).unwrap()
    } else {
        let (mut v, f) = s.dyn_plan_open(num).unwrap();
        let t = s.dyn_fill(&mut v, &f).unwrap();
        let terms = match s.dyn_terms_from_ui(&v, &f, true, true) {
            Ok(t) => t,
            Err(e) => {
                println!("MSG|{}", e.0);
                return;
            }
        };
        s.pay_plan_terms_dyn(&v, &f, &terms, &t.rows).unwrap()
    };
    let wrap = s.report_wrap_columns().unwrap();
    println!("{}", report.dump(wrap));
    for (i, page) in report.doc(wrap).pages.iter().enumerate() {
        raster::render(page, 200.0 / 72.0, 1700, 2200).save(out.join(format!("rs_{}.png", i + 1))).unwrap();
    }
}
