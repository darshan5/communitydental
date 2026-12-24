//! The Images module on cdtest, as the reference program ImagesRef: steps open|pat (folder, entry, missing files,
//! list), tree|pat, import|pat|path|cat, paste|pat|path|cat (the file's bytes as a pasted JPEG), move|doc|mount|cat,
//! turn|doc|L/R/H/F, crop|doc|x|y|w|h, win|doc|min|max, info|doc|cat=i;date=;time=;prov=;type=;teeth=;desc=;head=Y/N,
//! delete|doc (after OK), mountdel|mount, export|doc|path.
use cd_core::images::{ImagesView, Turn};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut v: Option<ImagesView> = None;
    let mut last_pat = 0;
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let r: Result<(), cd_core::Error> = (|| {
            match f[0] {
                "open" => {
                    let p: i64 = f[1].parse().unwrap();
                    let x = s.images_open(p, p != last_pat)?;
                    last_pat = p;
                    println!("FOLDER {}", x.pat_folder);
                    v = Some(x);
                }
                "tree" => {
                    for r in s.images_tree(f[1].parse().unwrap())? {
                        println!("ROW {} {} {} {} {} {} {}", r.doc_num, r.mount_num, r.doc_category, r.date_created.format("%Y-%m-%d"), r.idx_category, r.description, r.img_type);
                    }
                }
                "import" | "paste" => {
                    let p: i64 = f[1].parse().unwrap();
                    if v.as_ref().is_none_or(|x| x.patient.pat_num != p) {
                        v = Some(s.images_open(p, false)?);
                    }
                    let vv = v.as_mut().unwrap();
                    let d = if f[0] == "import" {
                        s.image_import_file(vv, f[2], f[3].parse().unwrap())?
                    } else {
                        let bytes = std::fs::read(f[2]).unwrap();
                        s.image_import_bytes(vv, &bytes, ".jpg", cd_model::ImageType::Photo, f[3].parse().unwrap())?
                    };
                    println!("DOC {} {} {} {}", d.doc_num, d.file_name, d.img_type.0, d.degrees_rotated);
                }
                "move" => {
                    let vv = v.as_mut().unwrap();
                    s.image_move(vv, f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap())?;
                }
                "turn" => {
                    let t = match f[2] {
                        "L" => Turn::Left,
                        "R" => Turn::Right,
                        "H" => Turn::Half,
                        _ => Turn::Flip,
                    };
                    let vv = v.as_ref().unwrap().clone();
                    s.image_turn(&vv, f[1].parse().unwrap(), t, None)?;
                }
                "crop" => {
                    let n = |i: usize| f[i].parse::<i32>().unwrap();
                    let vv = v.as_ref().unwrap().clone();
                    s.image_crop(&vv, f[1].parse().unwrap(), n(2), n(3), n(4), n(5))?;
                }
                "win" => {
                    let vv = v.as_ref().unwrap().clone();
                    s.image_windowing(&vv, f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap())?;
                }
                "info" => {
                    let mut vv = v.take().unwrap();
                    let mut e = s.doc_info_open(&vv, f[1].parse().unwrap(), false, false)?;
                    println!("INFO date={} time={} cat={} teeth={} size={} file={}", e.date, e.time, e.category_index, e.teeth, e.size, e.file_name.rsplit('\\').next().unwrap_or(""));
                    for kv in f.get(2).copied().unwrap_or("").split(';').filter(|x| !x.is_empty()) {
                        let (k, val) = kv.split_once('=').unwrap();
                        match k {
                            "cat" => e.category_index = val.parse().unwrap(),
                            "date" => e.date = val.into(),
                            "time" => e.time = val.into(),
                            "prov" => e.prov_num = val.parse().unwrap(),
                            "type" => e.img_type = val.parse().unwrap(),
                            "teeth" => e.teeth = val.into(),
                            "desc" => e.description = val.into(),
                            "head" => e.print_heading = val == "Y",
                            x => panic!("{x}"),
                        }
                    }
                    let r = s.doc_info_save(&mut vv, &mut e);
                    v = Some(vv);
                    r?;
                }
                "delete" => {
                    let mut vv = v.take().unwrap();
                    let d = s.db.select_one::<cd_model::Document>(f[1].parse::<i64>().unwrap())?.unwrap();
                    let r = s.image_delete_check(&d, false).and_then(|_| s.image_delete(&mut vv, &d));
                    v = Some(vv);
                    r?;
                }
                "mountdel" => {
                    let mut vv = v.take().unwrap();
                    let r = s.mount_delete(&mut vv, f[1].parse().unwrap());
                    v = Some(vv);
                    r?;
                }
                "export" => {
                    let vv = v.as_ref().unwrap().clone();
                    let d = s.db.select_one::<cd_model::Document>(f[1].parse::<i64>().unwrap())?.unwrap();
                    s.image_export_check(&d)?;
                    let bytes = s.image_bytes(&vv, &d)?;
                    std::fs::write(f[2], bytes).unwrap();
                    s.image_export_log(&d, f[2])?;
                }
                x => panic!("{x}"),
            }
            Ok(())
        })();
        if let Err(e) = r {
            println!("MSG {}", e.0.replace("\r\n", "~"));
        }
    }
}
