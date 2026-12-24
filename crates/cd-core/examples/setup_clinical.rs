//! Clinical setup on cdtest, as the reference program SetupClinRef: `qp step...` with the steps grid, selcat|i,
//! selnote|i, upcat, downcat, upnote, downnote, delcat, addcat|desc|types, editcat|desc|types, addnote|abbr|note,
//! editnote|abbr|note, delnote, alpha|A/N, save, cancel.
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::{QuickPasteCat, QuickPasteNote};

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] != "qp" {
        return;
    }
    let mut v = s.quick_paste_open().unwrap();
    for a in &args[1..] {
        let f: Vec<&str> = a.split('|').collect();
        let types = |t: &str| t.split(',').filter(|x| !x.is_empty()).map(|x| x.parse::<i32>().unwrap()).collect::<Vec<_>>();
        match f[0] {
            "grid" => {
                println!("CATS sel={}", v.cat_index.map_or(-1, |i| i as i64));
                for c in &v.cats {
                    println!("  {} [{}]", c.description, c.default_for_types);
                }
                println!("NOTES sel={}", v.note_sel.map_or(-1, |i| i as i64));
                for r in v.rows() {
                    println!("  {}", r.join(" | "));
                }
            }
            "selcat" => v.select_cat(f[1].parse().unwrap()),
            "selnote" => v.note_sel = Some(f[1].parse().unwrap()),
            "upcat" => v.move_cat(false).unwrap(),
            "downcat" => v.move_cat(true).unwrap(),
            "upnote" => v.move_note(false).unwrap(),
            "downnote" => v.move_note(true).unwrap(),
            "delcat" => v.delete_cat(),
            "addcat" => s.quick_paste_cat_save(&mut v, QuickPasteCat::default(), f[1], &types(f[2])).unwrap(),
            "editcat" => {
                let c = v.cats[v.cat_index.unwrap()].clone();
                s.quick_paste_cat_save(&mut v, c, f[1], &types(f[2])).unwrap();
            }
            "addnote" => {
                let n = QuickPasteNote { quick_paste_cat_num: v.cats[v.cat_index.unwrap()].quick_paste_cat_num, abbreviation: f[1].into(), note: f[2].replace('~', "\r\n"), ..Default::default() };
                v.add_note(n);
            }
            "editnote" | "delnote" => {
                let row = v.note_sel.unwrap();
                let i = v.row_notes()[row];
                if f[0] == "delnote" {
                    v.set_note(row, None);
                } else {
                    let mut n = v.notes[i].clone();
                    n.abbreviation = f[1].into();
                    n.note = f[2].replace('~', "\r\n");
                    v.set_note(row, Some(n));
                }
            }
            "alpha" => v.alphabetize(f[1] == "A"),
            "save" => {
                s.quick_paste_save(&mut v).unwrap();
                s.quick_paste_close(&mut v).unwrap();
            }
            "cancel" => s.quick_paste_close(&mut v).unwrap(),
            x => panic!("{x}"),
        }
    }
}
