//! The Images module on cdtest, as the reference program ImagesRef: steps open|pat (folder, entry, missing files,
//! list), tree|pat, import|pat|path|cat, paste|pat|path|cat (the file's bytes as a pasted JPEG), move|doc|mount|cat,
//! turn|doc|L/R/H/F, crop|doc|x|y|w|h, win|doc|min|max, info|doc|cat=i;date=;time=;prov=;type=;teeth=;desc=;head=Y/N,
//! delete|doc (after OK), mountdel|mount, export|doc|path.
use cd_core::images::{ImagesView, Turn};
use cd_core::mounts::{Asked, Generate, ItemBoxes, MountDefsView};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut v: Option<ImagesView> = None;
    let mut last_pat = 0;
    let mut dv = MountDefsView::default();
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
                "defs" | "defmove" | "defadd" | "defedit" | "defgen" | "defdel" | "defsclose" | "itemadd" | "itemmove" | "itemnudge" | "itemdrag" | "itemsave" | "itemdel" | "reorder" => {
                    mount_setup(&mut s, &mut dv, &f)?;
                }
                "create" => {
                    let p: i64 = f[1].parse().unwrap();
                    if v.as_ref().is_none_or(|x| x.patient.pat_num != p) {
                        v = Some(s.images_open(p, false)?);
                    }
                    let def = s.db.select_one::<cd_model::MountDef>(f[2].parse::<i64>().unwrap())?.unwrap();
                    let vv = v.as_mut().unwrap();
                    let m = s.mount_create(vv, &def, f[3].parse().unwrap(), chrono::Local::now().naive_local())?;
                    println!("MOUNT {}", m.mount_num);
                }
                "mountedit" => {
                    let mut e = s.mount_edit_open(f[1].parse().unwrap())?;
                    for kv in f[2].split(';').filter(|x| !x.is_empty()) {
                        let (k, val) = kv.split_once('=').unwrap();
                        match k {
                            "cat" => e.category = val.parse().unwrap(),
                            "date" => e.date = val.into(),
                            "time" => e.time = val.into(),
                            "prov" => e.prov_num = val.parse().unwrap(),
                            "desc" => e.description = val.into(),
                            "note" => e.note = val.into(),
                            "transp" => e.transparent = val == "Y",
                            x => panic!("{x}"),
                        }
                    }
                    s.mount_edit_save(&e)?;
                }
                "mitemsave" => {
                    let items = s.mount_documents(f[1].parse().unwrap())?;
                    let it = items[f[2].parse::<usize>().unwrap()].0.clone();
                    s.mount_item_save(&it, &boxes(f[3]))?;
                }
                "mpaste" => {
                    let mut vv = v.take().unwrap();
                    let r = s.mount_paste_document(&mut vv, f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap(), f[4].parse().unwrap());
                    v = Some(vv);
                    println!("DOC {}", r?.doc_num);
                }
                "unmount" => s.mount_unmount(f[1].parse().unwrap(), f[2].parse().unwrap())?,
                "remount" => {
                    let m: i64 = f[1].parse().unwrap();
                    let items = s.mount_documents(m)?;
                    let from = items[f[2].parse::<usize>().unwrap()].0.mount_item_num;
                    s.mount_remount(m, from, f[3].parse().unwrap())?;
                }
                "drag" => s.mount_drag_image(f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap())?,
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

fn boxes(t: &str) -> ItemBoxes {
    let b: Vec<&str> = t.split(';').collect();
    ItemBoxes { xpos: b[0].into(), ypos: b[1].into(), width: b[2].into(), height: b[3].into(), rotate: b[4].into(), teeth: b[5].into(), text_showing: b[6].into(), font_size: b[7].into() }
}

fn gen(g: &[&str]) -> (Generate, Option<bool>) {
    let hok = match g[5] {
        "Y" => Some(true),
        "N" => Some(false),
        _ => None,
    };
    (Generate { kind: g[0].parse().unwrap(), width: g[1].into(), height: g[2].into(), columns: g[3].into(), rows: g[4].into() }, hok)
}

/// FormMountDefEdit's boxes changed as key=val;... (as ImagesRef's SaveDef).
fn apply(e: &mut cd_core::mounts::MountDefEdit, changes: &str) {
    for kv in changes.split(';').filter(|x| !x.is_empty()) {
        let (k, val) = kv.split_once('=').unwrap();
        match k {
            "desc" => e.description = val.into(),
            "cat" => e.default_cat = val.parse().unwrap(),
            "w" => e.width = val.into(),
            "h" => e.height = val.into(),
            "back" => e.color_back = val.parse().unwrap(),
            "fore" => e.color_fore = val.parse().unwrap(),
            "tb" => {
                e.color_text_back = val.parse().unwrap();
                e.transparent = false;
            }
            "transp" => e.transparent = val == "Y",
            "flip" => e.flip_on_acquire = val == "Y",
            "adj" => e.adj_mode_after_series = val == "Y",
            "units" => e.units = val.into(),
            "scale" => e.scale = val.into(),
            "dec" => e.decimals = val.into(),
            x => panic!("{x}"),
        }
    }
}

fn save(s: &mut cd_core::Session, e: &mut cd_core::mounts::MountDefEdit, changes: &str) -> Result<(), cd_core::Error> {
    apply(e, changes);
    if let Some(w) = s.mount_def_save(e)? {
        println!("MSG {w}");
    }
    Ok(())
}

fn open_def(s: &mut cd_core::Session, dv: &mut MountDefsView, num: &str) -> Result<cd_core::mounts::MountDefEdit, cd_core::Error> {
    s.mount_defs_fill(dv)?;
    let num: i64 = num.parse().unwrap();
    let idx = dv.defs.iter().position(|d| d.mount_def_num == num).unwrap();
    s.mount_def_open(dv, idx)
}

fn mount_setup(s: &mut cd_core::Session, dv: &mut MountDefsView, f: &[&str]) -> Result<(), cd_core::Error> {
    match f[0] {
        "defs" => {
            s.mount_defs_fill(dv)?;
            for d in &dv.defs {
                println!("DEF {} {}", d.description, d.item_order);
            }
        }
        "defmove" => {
            s.mount_defs_fill(dv)?;
            s.mount_def_move(dv, f[1].parse().unwrap(), f[2] == "U")?;
        }
        "defadd" => {
            s.mount_defs_fill(dv)?;
            let mut e = s.mount_def_add(dv)?;
            if f[1] == "C" {
                s.mount_def_generate_cancelled(&e)?;
                println!("CLOSED");
                return Ok(());
            }
            let (g, hok) = gen(&f[1..7]);
            match s.mount_def_generate(&mut e, &g, hok) {
                Ok(Asked::Done) => {}
                Ok(Asked::Ask(q)) => {
                    println!("MSG {q}");
                    s.mount_def_generate_cancelled(&e)?;
                    return Ok(());
                }
                Err(err) => {
                    println!("MSG {}", err.0);
                    s.mount_def_generate_cancelled(&e)?;
                    return Ok(());
                }
            }
            if f[7] == "cancel" {
                return s.mount_def_delete(&e);
            }
            if let Err(err) = save(s, &mut e, f[7]) {
                println!("MSG {}", err.0);
            }
            println!("DEFNUM {}", e.def.mount_def_num);
        }
        "defedit" => {
            let mut e = open_def(s, dv, f[1])?;
            save(s, &mut e, f[2])?;
        }
        "defgen" => {
            let mut e = open_def(s, dv, f[1])?;
            let (g, hok) = gen(&f[2..8]);
            match s.mount_def_generate(&mut e, &g, hok)? {
                Asked::Done => save(s, &mut e, "")?,
                Asked::Ask(q) => println!("MSG {q}"),
            }
        }
        "defdel" => {
            let e = open_def(s, dv, f[1])?;
            s.mount_def_delete(&e)?;
        }
        "defsclose" => s.mount_defs_close(dv)?,
        "itemadd" => {
            let mut e = open_def(s, dv, f[1])?;
            s.mount_item_def_add(&mut e)?;
        }
        "itemmove" => {
            let mut e = open_def(s, dv, f[1])?;
            e.selected = f[2].parse().unwrap();
            s.mount_item_def_move(&mut e, f[3] == "U")?;
        }
        "itemnudge" => {
            let mut e = open_def(s, dv, f[1])?;
            e.selected = f[2].parse().unwrap();
            s.mount_item_def_nudge(&mut e, f[3].parse().unwrap(), f[4].parse().unwrap())?;
        }
        "itemdrag" => {
            let mut e = open_def(s, dv, f[1])?;
            s.mount_item_def_dragged(&mut e, f[2].parse().unwrap(), f[3].parse().unwrap(), f[4].parse().unwrap())?;
        }
        "itemsave" => {
            let mut e = open_def(s, dv, f[1])?;
            s.mount_item_def_save(&mut e, f[2].parse().unwrap(), &boxes(f[3]))?;
        }
        "itemdel" => {
            let mut e = open_def(s, dv, f[1])?;
            s.mount_item_def_delete(&mut e, f[2].parse().unwrap())?;
        }
        "reorder" => {
            let mut e = open_def(s, dv, f[1])?;
            s.mount_item_defs_reorder_start(&mut e)?;
            for c in f[2].split(',').filter(|x| !x.is_empty()) {
                if !e.reordering {
                    break;
                }
                s.mount_item_defs_reorder_click(&mut e, c.parse().unwrap())?;
            }
            if e.reordering {
                s.mount_item_defs_reorder_stop(&mut e)?;
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}
