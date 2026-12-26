//! Sheets as PDF files, to compare with 24.3's (scripts/oracle/SheetPrintRef.cs). Reads cdtest only.
//!   pdf <sheetNum> <out.pdf>     the PDF button's file for a saved sheet
//!   print <sheetNum> <out.pdf>   the printer's pages (the GDI+ text path), written as a PDF to look at
//!   lines <file>                 line breaks and heights for SheetPrintRef's lines cases
//!   heights <sheetNum>           the fields after the printing heights, in drawing order (type|name|x|y|w|h|value)
//!   rx|rxi <rxNum> <out.pdf>     the Rx sheet FormRxEdit's Print makes (rxi: the patient instructions)
//!   routing <aptNum> <out.pdf>   the appointment's routing slip
//!   era <etransNum> <out.pdf>    the ERA window's Print/Preview
//!   docimg <in> <cropX> <cropY> <cropW> <cropH> <degrees> <flip Y/N> <wMin> <wMax> <out.png>  a patient image's settings applied
//!   rletter <def> <pat> <ref> <chart.png> <out.pdf>  a new referral letter's PDF with the given tooth chart picture
use cd_core::sheets_print::{self, Mode};
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    let user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.user = user;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "pdf" | "print" => {
            let f = s.sheet_open(args[1].parse().unwrap()).unwrap().unwrap();
            let mode = if args[0] == "pdf" { Mode::Pdf } else { Mode::Print };
            let doc = s.sheet_layout(&f, mode);
            std::fs::write(&args[2], sheets_print::pdf::write(&doc, &f.sheet.description)).unwrap();
        }
        "docimg" => {
            let n = |i: usize| args[i].parse::<i32>().unwrap();
            let d = Document { crop_x: n(2), crop_y: n(3), crop_w: n(4), crop_h: n(5), degrees_rotated: args[6].parse().unwrap(), is_flipped: args[7] == "Y", windowing_min: n(8), windowing_max: n(9), ..Default::default() };
            let raw = image::open(&args[1]).unwrap().to_rgba8();
            let out = cd_core::images::apply_document_settings(&d, &raw);
            out.save(&args[10]).unwrap();
            println!("{}x{}", out.width(), out.height());
        }
        "rletter" => {
            let pick = cd_core::sheets_fill::PickDef { sheet: s.sheet_load(args[1].parse().unwrap()).unwrap().unwrap() };
            let mut f = s.referral_letter_create(&pick, args[2].parse().unwrap(), args[3].parse().unwrap(), None, None).unwrap();
            if f.chart.is_some() {
                f.chart = Some(std::sync::Arc::new(image::open(&args[4]).unwrap().to_rgba8()));
            }
            let doc = s.sheet_layout(&f, Mode::Pdf);
            std::fs::write(&args[5], sheets_print::pdf::write(&doc, &f.sheet.description)).unwrap();
        }
        "heights" => {
            let f = s.sheet_open(args[1].parse().unwrap()).unwrap().unwrap();
            let mut fields = Session::sheet_print_fields(&f);
            let loader = s.sheet_image_loader();
            let exists = |x: &SheetField| loader(x).is_some();
            let grids = |x: &SheetField| f.grids.iter().find(|(n, _)| *n == x.field_name).map(|(_, g)| g.clone());
            sheets_print::calculate_heights_with(&f.sheet, &mut fields, false, &exists, &grids);
            for x in fields {
                let x = x.f;
                println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, x.field_value.replace('\r', "\\r").replace('\n', "\\n"));
            }
        }
        "rx" | "rxi" => {
            let f = s.rx_sheet(args[1].parse().unwrap(), args[0] == "rxi").unwrap();
            let rx = s.db.select_one::<RxPat>(args[1].parse().unwrap()).unwrap().unwrap();
            println!("missing:{}", s.rx_print_missing(&rx).unwrap());
            for x in &f.fields {
                println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, x.field_value.replace('\r', "\\r").replace('\n', "\\n"));
            }
            let doc = s.sheet_layout(&f, Mode::Pdf);
            std::fs::write(&args[2], sheets_print::pdf::write(&doc, &f.sheet.description)).unwrap();
        }
        "routing" => {
            let def = s.routing_slip_def(Some(0)).unwrap();
            let f = s.routing_slips(&def, &[args[1].parse().unwrap()]).unwrap().remove(0);
            for x in &f.fields {
                println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, x.field_value.replace('\r', "\\r").replace('\n', "\\n"));
            }
            let doc = s.sheet_layout(&f, Mode::Pdf);
            std::fs::write(&args[2], sheets_print::pdf::write(&doc, &f.sheet.description)).unwrap();
        }
        "era" => {
            let era = s.era_view_open(args[1].parse().unwrap()).unwrap().era;
            let ep = s.era_print(&era).unwrap();
            for x in &ep.sheet.fields {
                println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, x.field_value.replace('\r', "\\r").replace('\n', "\\n"));
            }
            std::fs::write(&args[2], s.era_pdf(&era).unwrap()).unwrap();
        }
        "lines" => {
            // The cases file SheetPrintRef's lines mode reads: our line lengths, height and line spacing.
            use cd_core::sheets_fill::measure;
            for line in std::fs::read_to_string(&args[1]).unwrap().lines() {
                let p: Vec<&str> = line.split('\t').collect();
                let text = p[4].replace("\\n", "\n").replace("\\r", "\r");
                let (size, bold, w) = (p[1].parse::<f32>().unwrap(), p[2] == "1", p[3].parse::<i32>().unwrap());
                let lens = measure::line_lengths(&text, p[0], size, bold, w as f32);
                let h = measure::height(&text, p[0], size, bold, w);
                println!("{}|{}|{}", lens.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","), h, measure::line_height(p[0], size, bold));
            }
        }
        _ => eprintln!("unknown mode"),
    }
}
