//! Treatment plan sheets, to compare with 24.3's (scripts/oracle/TPPrintRef.cs). cdtest only. Flags: 7 letters Y/N
//! for Discount, Max/Ded, Subtotals, Totals, Completed, Fees, Ins.
//!   table <tpNum> <flags> <gridName>   the grid's table (name=value)
//!   fields <tpNum> <flags>             the sheet after the screen's heights (type|name|x|y|w|h|value)
//!   heights <tpNum> <flags>            the same after the PDF's heights
//!   pdf <tpNum> <flags> <out.pdf>      the PDF
//!   save <tpNum> <flags>               the copy kept in the images (writes document rows)
//!   image <tpNum> <flags> <out.png>    the tooth chart picture (Completed from the flags)
use cd_core::sheets_print::{self, PField};
use cd_core::treat_plan_print::{TpPrintOpts, TpSheetPlan};
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (s.user.user_num,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "diff" {
        // diff <a.png> <b.png> [<out.png>]: share of pixels exact, within 8 and within 32 per channel; the difference x4.
        let a = image::open(&args[1]).unwrap().to_rgb8();
        let b = image::open(&args[2]).unwrap().to_rgb8();
        assert_eq!(a.dimensions(), b.dimensions(), "sizes");
        let (mut ex, mut c8, mut c32, mut tot, mut mx) = (0u64, 0u64, 0u64, 0u64, 0u8);
        let mut out = image::RgbImage::new(a.width(), a.height());
        for (x, y, pa) in a.enumerate_pixels() {
            let pb = b.get_pixel(x, y);
            let d = (0..3).map(|k| pa[k].abs_diff(pb[k])).max().unwrap();
            ex += (d == 0) as u64;
            c8 += (d <= 8) as u64;
            c32 += (d <= 32) as u64;
            tot += d as u64;
            mx = mx.max(d);
            out.put_pixel(x, y, image::Rgb([0, 1, 2].map(|k| pa[k].abs_diff(pb[k]).saturating_mul(4))));
        }
        let n = (a.width() * a.height()) as f64;
        println!("exact {:.4}  <=8 {:.4}  <=32 {:.4}  mean {:.2}  max {}", ex as f64 / n, c8 as f64 / n, c32 as f64 / n, tot as f64 / n, mx);
        if let Some(o) = args.get(3) {
            out.save(o).unwrap();
        }
        return;
    }
    if args[0] == "zoom" {
        // zoom <a.png> <b.png> <x> <y> <w> <h> <out.png>: the two crops side by side, 8 times larger.
        let a = image::open(&args[1]).unwrap().to_rgb8();
        let b = image::open(&args[2]).unwrap().to_rgb8();
        let n: Vec<u32> = args[3..7].iter().map(|v| v.parse().unwrap()).collect();
        let (x0, y0, w, h, z) = (n[0], n[1], n[2], n[3], 8);
        let mut out = image::RgbImage::from_pixel((w * 2 + 1) * z, h * z, image::Rgb([255, 0, 255]));
        for (i, img) in [&a, &b].iter().enumerate() {
            for y in 0..h * z {
                for x in 0..w * z {
                    out.put_pixel(x + i as u32 * (w + 1) * z, y, *img.get_pixel(x0 + x / z, y0 + y / z));
                }
            }
        }
        out.save(&args[7]).unwrap();
        return;
    }
    let esc = |v: &str| v.replace('\r', "\\r").replace('\n', "\\n");
    let plan = s.db.select_one::<TreatPlan>(args[1].parse().unwrap()).unwrap().unwrap();
    let fl: Vec<bool> = args[2].chars().map(|c| c == 'Y').collect();
    let opts = TpPrintOpts { show_discount: fl[0], show_max_ded: fl[1], show_subtotals: fl[2], show_totals: fl[3], show_completed: fl[4], show_fees: fl[5], show_ins: fl[6] };
    let m = s.tp_module(plan.pat_num).unwrap();
    let lines = s.tp_print_lines(&m, &plan, &[]).unwrap();
    let tp = TpSheetPlan { plan: plan.clone(), lines };
    match args[0].as_str() {
        "table" => match args[3].as_str() {
            "TreatPlanMain" => {
                for r in s.tp_main_table(&m, &tp, opts).unwrap() {
                    println!("{}", r.iter().map(|(a, b)| format!("{a}={}", esc(b))).collect::<Vec<_>>().join("|"));
                }
            }
            g => {
                if !opts.show_ins {
                    return;
                }
                for r in s.tp_benefits_table(plan.pat_num, g == "TreatPlanBenefitsFamily").unwrap() {
                    println!("BenefitName={}|Primary={}|Secondary={}", r[0], r[1], r[2]);
                }
            }
        },
        "fields" | "heights" => {
            let f = s.tp_sheet(&tp).unwrap();
            let mut grids = vec![];
            for x in f.fields.iter().filter(|x| x.field_type == SheetFieldType::Grid) {
                if let Some(g) = s.tp_grid(&m, x, &tp, opts, true).unwrap() {
                    grids.push((x.field_name.clone(), g));
                }
            }
            let find = |x: &SheetField| grids.iter().find(|(n, _)| *n == x.field_name).map(|(_, g)| g.clone());
            let image = s.sheet_image_loader();
            let exists = |x: &SheetField| image(x).is_some();
            let mut fields: Vec<PField> = f.fields.iter().map(|x| PField { f: x.clone(), strokes: vec![] }).collect();
            sheets_print::calculate_heights_with(&f.sheet, &mut fields, false, &exists, &find);
            if args[0] == "heights" {
                sheets_print::calculate_heights_with(&f.sheet, &mut fields, false, &exists, &find);
            }
            let mut v: Vec<&SheetField> = fields.iter().map(|x| &x.f).collect();
            v.sort_by(|a, b| a.y_pos.cmp(&b.y_pos).then(a.x_pos.cmp(&b.x_pos)).then(a.field_name.cmp(&b.field_name)));
            for x in v {
                println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, esc(&x.field_value));
            }
        }
        "grid" => {
            let f = s.tp_sheet(&tp).unwrap();
            let x = f.fields.iter().find(|x| x.field_name == args[3]).unwrap().clone();
            let g = s.tp_grid(&m, &x, &tp, opts, args.get(4).is_none()).unwrap().unwrap();
            println!("font {} {} cols {:?}", g.font, g.size, g.cols.iter().map(|c| (c.heading.clone(), c.width)).collect::<Vec<_>>());
            for (r, h) in g.rows.iter().zip(g.row_heights()) {
                println!("{h}|{}", r.cells.join("|"));
            }
        }
        "image" => {
            let img = s.tp_tooth_chart_image(&tp, opts.show_completed).unwrap();
            img.save(&args[3]).unwrap();
            println!("{}x{}", img.width(), img.height());
        }
        "pdf" => {
            let f = s.tp_sheet(&tp).unwrap();
            let pdf = s.tp_pdf(&m, &tp, &f, opts).unwrap();
            std::fs::write(&args[3], pdf).unwrap();
        }
        "save" => {
            let f = s.tp_sheet(&tp).unwrap();
            let pdf = s.tp_pdf(&m, &tp, &f, opts).unwrap();
            for d in s.tp_save_document(plan.pat_num, &pdf).unwrap() {
                println!("doc {} {} cat {}", d.doc_num, d.file_name, d.doc_category);
            }
        }
        _ => eprintln!("unknown mode"),
    }
}
