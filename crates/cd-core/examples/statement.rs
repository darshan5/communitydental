//! Statements, to compare with 24.3's (scripts/oracle/StmtRef.cs). cdtest only.
//!   data <statementNum>               the statement's data set (as StmtRef prints it)
//!   heights <statementNum>            the sheet's fields after the PDF's heights (type|name|x|y|w|h|value)
//!   grid <statementNum> <fieldName>   the grid's rows: height|y|flags|cells, then the print height
//!   pdf <statementNum> <out.pdf>      the statement's PDF
//!   print <patNum> [from|- to|- [copy.pdf]]   the Account module's Statement button up to printing (writes rows)
use cd_core::sheets_print::{self, PField};
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let esc = |v: &str| v.replace('\r', "\\r").replace('\n', "\\n");
    let date = |v: Option<&String>| v.filter(|x| x.as_str() != "-").and_then(|x| chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").ok());
    match args[0].as_str() {
        "data" => {
            let st = s.db.select_one::<Statement>(args[1].parse().unwrap()).unwrap().unwrap();
            let d = s.statement_data(&st, true).unwrap();
            print!("{}", cd_core::statements::data::dump(&d));
        }
        "heights" | "grid" => {
            let st = s.db.select_one::<Statement>(args[1].parse().unwrap()).unwrap().unwrap();
            let (f, d) = s.statement_filled(&st).unwrap();
            let mut grids = vec![];
            for x in f.fields.iter().filter(|x| x.field_type == SheetFieldType::Grid) {
                if let Some(g) = s.statement_grid(x, &st, &d).unwrap() {
                    grids.push((x.field_name.clone(), g));
                }
            }
            let find = |x: &SheetField| grids.iter().find(|(n, _)| *n == x.field_name).map(|(_, g)| g.clone());
            let mut fields: Vec<PField> = f.fields.iter().map(|x| PField { f: x.clone(), strokes: vec![] }).collect();
            let loader = s.sheet_image_loader();
            let exists = |x: &SheetField| loader(x).is_some();
            sheets_print::calculate_heights_with(&f.sheet, &mut fields, false, &exists, &find);
            if args[0] == "heights" {
                for x in fields {
                    let x = x.f;
                    println!("{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, x.x_pos, x.y_pos, x.width, x.height, esc(&x.field_value));
                }
            } else {
                let x = fields.iter().find(|x| x.f.field_name == args[2]).unwrap().f.clone();
                let g = find(&x).unwrap();
                println!("field {} {} {} {} font {} {}", x.x_pos, x.y_pos, x.width, x.height, x.font_name, x.font_size);
                let h = g.row_heights();
                let (rows, ph) = g.sheet_rows(&h, x.y_pos, if f.sheet.is_landscape { f.sheet.width } else { f.sheet.height }, 40, 60);
                for (i, r) in rows.iter().enumerate() {
                    let flags = format!("{}{}{}{}", if r.title { "T" } else { "" }, if r.header { "H" } else { "" }, if r.bottom { "B" } else { "" }, if r.footer { "F" } else { "" });
                    println!("{}|{}|{}|{}", h[i], r.y, flags, g.rows[i].cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("|"));
                }
                println!("printHeight {ph}");
            }
        }
        "pdf" => {
            let st = s.db.select_one::<Statement>(args[1].parse().unwrap()).unwrap().unwrap();
            std::fs::write(&args[2], s.statement_pdf(&st).unwrap()).unwrap();
        }
        "print" => {
            let (st, _, _, pdf) = s.statement_from_account(args[1].parse().unwrap(), date(args.get(2)), date(args.get(3))).unwrap();
            println!("statement {} doc {}", st.statement_num, st.doc_num);
            if let Some(p) = args.get(4) {
                std::fs::write(p, pdf).unwrap();
            }
        }
        _ => eprintln!("unknown mode"),
    }
}
