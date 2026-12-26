//! The Images leftovers on cdtest, as the reference program ImagesRef2 prints them:
//!   layout|mount|steps   FrmMountLayoutEdit: steps split by ';': add, sel=i, up, down, nudge=dx,dy, drag=i,x,y,
//!                        rs (Reorder All after OK), rstop, rc=i (a click while reordering), size=w,h (typed),
//!                        isave=i/x/y/w/h/rot/teeth/text/font, idel=i, save=w,h
//!   dicom|path|min|max   the file read, the windowing worked out on import, and windowed by min..max
//!   adjust|mount|from|to|dx|dy   the Adjust drag released on item `to`
//!   heading|doc|mount    the printout's heading lines and the Printing entries' texts
use cd_core::{auth, open};
use cd_db::Settings;

fn fnv(bytes: impl Iterator<Item = u8>) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(1) {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "layout" => {
                let mut e = s.mount_layout_open(f[1].parse().unwrap()).unwrap();
                for step in f.get(2).map_or("", |x| x).split(';').filter(|x| !x.is_empty()) {
                    let (k, v) = step.split_once('=').unwrap_or((step, ""));
                    let n: Vec<i32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                    let r: cd_core::Result<()> = match k {
                        "add" => s.mount_layout_add(&mut e),
                        "sel" => {
                            e.selected = n[0];
                            Ok(())
                        }
                        "up" | "down" => s.mount_layout_move(&mut e, k == "up"),
                        "nudge" => s.mount_layout_nudge(&mut e, n[0], n[1]),
                        "drag" => {
                            // MouseDown on the item selects it.
                            e.selected = n[0];
                            s.mount_layout_dragged(&mut e, n[0] as usize, n[1], n[2])
                        }
                        "rs" => s.mount_layout_reorder_start(&mut e),
                        "rstop" => {
                            cd_core::Session::mount_layout_reorder_stop(&mut e);
                            Ok(())
                        }
                        "rc" => s.mount_layout_reorder_click(&mut e, n[0] as usize),
                        "size" => {
                            e.width = n[0].to_string();
                            e.height = n[1].to_string();
                            cd_core::Session::mount_layout_size_typed(&mut e);
                            Ok(())
                        }
                        "isave" => {
                            let b: Vec<&str> = v.split('/').collect();
                            let boxes = cd_core::mounts::ItemBoxes { xpos: b[1].into(), ypos: b[2].into(), width: b[3].into(), height: b[4].into(), rotate: b[5].into(), teeth: b[6].into(), text_showing: b[7].into(), font_size: b[8].into() };
                            s.mount_layout_item_save(&mut e, b[0].parse().unwrap(), &boxes)
                        }
                        "idel" => s.mount_layout_item_delete(&mut e, n[0] as usize),
                        "save" => {
                            e.width = v.split(',').next().unwrap_or("").into();
                            e.height = v.split(',').nth(1).unwrap_or("").into();
                            s.mount_layout_save(&mut e).map(|_| ())
                        }
                        _ => panic!("step {k}"),
                    };
                    if let Err(x) = r {
                        println!("ERR {k} {}", x.0);
                    }
                }
                for it in &e.items {
                    println!("ITEM {} {} {} {} {} {} {} [{}] {}", it.item_order, it.xpos, it.ypos, it.width, it.height, it.rotate_on_acquire, it.tooth_numbers, it.text_showing, it.font_size);
                }
                println!("STATE sel={} reorder={} idx={} warn={} w={} h={}", e.selected, e.reordering, e.reorder_index, e.warning, e.mount.width, e.mount.height);
            }
            "dicom" => {
                let bytes = std::fs::read(f[1]).unwrap();
                match cd_core::dicom::read(&bytes) {
                    None => println!("DCM null"),
                    Some(mut b) => {
                        let sum: u64 = b.data.iter().map(|&v| v as u64).sum();
                        let ph = match b.photometric {
                            cd_core::dicom::Photometric::Monochrome1 => "MONOCHROME1",
                            cd_core::dicom::Photometric::Monochrome2 => "MONOCHROME2",
                            cd_core::dicom::Photometric::Rgb => "RGB",
                            cd_core::dicom::Photometric::None => "None",
                        };
                        println!("DCM {} {} {} {} {} {}", b.width, b.height, b.bits_allocated, b.bits_stored, ph, sum);
                        cd_core::dicom::calculate_windowing_on_import(&mut b);
                        println!("IMPORT {} {}", b.windowing_min, b.windowing_max);
                        let img = cd_core::dicom::apply_windowing(&b, f[2].parse().unwrap(), f[3].parse().unwrap());
                        println!("WIN {}", fnv(img.pixels().map(|p| p[0])));
                    }
                }
            }
            "adjust" => {
                let mn: i64 = f[1].parse().unwrap();
                let m = s.db.select_one::<cd_model::Mount>(mn).unwrap().unwrap();
                let p = s.db.select_one::<cd_model::Patient>(m.pat_num).unwrap().unwrap();
                let v = s.images_view_for(&p).unwrap();
                let (from, to): (usize, usize) = (f[2].parse().unwrap(), f[3].parse().unwrap());
                let items = s.mount_documents(mn).unwrap();
                let (bw, bh) = match &items[from].1 {
                    Some(d) => s.document_picture(&v, d).unwrap().map_or((0, 0), |i| (i.width() as i32, i.height() as i32)),
                    None => (0, 0),
                };
                if let Err(x) = s.mount_adjust_drag(&m, from, to, f[4].parse().unwrap(), f[5].parse().unwrap(), bw, bh) {
                    println!("ERR {}", x.0);
                }
            }
            "heading" => {
                let dn: i64 = f[1].parse().unwrap();
                let mn: i64 = f[2].parse().unwrap();
                let d = s.db.select_one::<cd_model::Document>(dn).unwrap().unwrap();
                let p = s.db.select_one::<cd_model::Patient>(d.pat_num).unwrap().unwrap();
                let v = s.images_view_for(&p).unwrap();
                let (doc, log) = s.image_print_doc(&v, cd_core::mounts::PrintWhat::Doc(dn)).unwrap();
                print_texts(&doc);
                println!("LOG {log}");
                let (doc, log) = s.image_print_doc(&v, cd_core::mounts::PrintWhat::Mount(mn, None)).unwrap();
                print_texts(&doc);
                println!("LOG {log}");
            }
            _ => panic!("mode {}", f[0]),
        }
    }
}

fn print_texts(doc: &cd_core::sheets_print::Doc) {
    for pg in &doc.pages {
        for op in &pg.ops {
            // The heading's fonts (12 bold, 10); the mount's own texts are scaled.
            if let cd_core::sheets_print::Op::Text(t) = op {
                if (t.size == 12.0 && t.bold) || (t.size == 10.0 && !t.bold) {
                    println!("TEXT {}", t.text);
                }
            }
        }
    }
}
