//! Standard reports laid out for printing (cdtest): `report_print <report> <infile> [outdir]` runs a report with its
//! window's defaults (dates widened to 2020-2027), writes the report's tables to <infile> for the reference program
//! (RptLayoutRef, which builds 24.3's ReportComplex from them), prints the layout dump as the reference prints it,
//! and with <outdir> draws the pages to ours_<n>.png.
//! Reports: pay, prodinc, monthly, aging, notbilled, payplans, unearned.
use cd_core::report::ReportOutput;
use cd_core::report_daily::prod_inc::ProdIncMode;
use cd_core::report_monthly::UnearnedKind;
use cd_core::report_print::report_from_output;
use cd_core::{auth, open};
use cd_db::Settings;

fn infile(o: &ReportOutput, r: &cd_core::report_complex::Report) -> String {
    let one = |s: &str| s.replace("\r\n", "\\n").replace('\n', "\\n").replace('|', "/");
    let mut s = format!("L|{}\nN|{}\nT|{}\n", r.landscape as i32, one(&r.name), one(&o.title));
    for t in &o.subtitles {
        s += &format!("S|{}\n", one(t));
    }
    for (t, q) in o.tables.iter().zip(&r.queries) {
        s += &format!("Q|{}\n", one(&t.title));
        for (c, qc) in t.columns.iter().zip(&q.columns) {
            let k = if qc.kind == cd_core::report_complex::ColKind::Num { "N" } else { "S" };
            s += &format!("C|{}|{}|{}|{}\n", one(&c.heading), c.width.round() as i32, k, c.right as i32);
        }
        for row in &t.rows {
            s += &format!("R|{}\n", row.iter().map(|c| one(c).replace('\t', " ")).collect::<Vec<_>>().join("\t"));
        }
    }
    for f in &o.footer {
        s += &format!("F|{}\n", one(&f.replace('\t', " ")));
    }
    s
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let (from, to) = ("1/1/2020".to_string(), "12/31/2027".to_string());
    let (out, name) = match a[1].as_str() {
        "pay" => {
            let mut o = s.pay_sheet_open().unwrap();
            o.daily.from = from;
            o.daily.to = to;
            (s.pay_sheet_run(&o).unwrap(), "Daily Payments")
        }
        "prodinc" | "monthly" => {
            let mode = if a[1] == "prodinc" { ProdIncMode::Daily } else { ProdIncMode::Monthly };
            let mut o = s.prod_inc_open(mode).unwrap();
            o.from = from;
            o.to = to;
            (s.prod_inc_run(&o).unwrap(), "Production and Income")
        }
        "aging" => {
            let o = s.rpt_aging_defaults().unwrap();
            (s.rpt_aging(&o).unwrap(), "Aging of Accounts Receivable Report")
        }
        "notbilled" => {
            let mut o = s.rpt_proc_not_billed_defaults();
            o.date_from = cd_core::format::parse_short_date(&from).unwrap();
            o.date_to = cd_core::format::parse_short_date(&to).unwrap();
            (s.rpt_proc_not_billed(&o).unwrap(), "Procedures Not Billed")
        }
        "payplans" => {
            let o = s.rpt_pay_plans_defaults();
            (s.rpt_pay_plans(&o).unwrap(), "Payment Plans")
        }
        "unearned" => {
            let mut o = s.rpt_unearned_defaults(UnearnedKind::LineItem).unwrap();
            o.date_from = cd_core::format::parse_short_date(&from).unwrap();
            o.date_to = cd_core::format::parse_short_date(&to).unwrap();
            (s.rpt_unearned(&o).unwrap(), "Unearned Income")
        }
        x => panic!("unknown report {x}"),
    };
    let r = report_from_output(&out, name);
    std::fs::write(&a[2], infile(&out, &r)).unwrap();
    let wrap = s.report_wrap_columns().unwrap();
    println!("{}", r.dump(wrap));
    if let Some(dir) = a.get(3) {
        let doc = r.doc(wrap);
        for (i, p) in doc.pages.iter().enumerate() {
            let scale = 200.0 / 72.0;
            let img = cd_core::raster::render(p, scale, (p.width * scale).ceil() as u32, (p.height * scale).ceil() as u32);
            img.save(format!("{dir}/ours_{}.png", i + 1)).unwrap();
        }
    }
}
