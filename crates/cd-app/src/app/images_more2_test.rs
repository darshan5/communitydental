//! Kittest for the Images leftovers: a mount's own layout (Layout in the mount's info window: Add, Save with a new
//! width), Print for a picture and for the mount (the printing hook records the jobs; 24.3's two Printing entries),
//! a DICOM file imported and shown, and the mount drawn into one picture for sheets. Declared as a child module of
//! crates/cd-app/src/app/mount_layout.rs. Runs on cdtest with its own patient 9612 and removes everything it made, also
//! when it fails part way: the patient's mounts with their items, its documents, log entries with their hashes, and
//! the patient.
use super::super::images::Sel;
use super::super::mounts::MountReq;
use super::super::printing;
use super::super::{App, Screen};
use super::Main;
use cd_db::Settings;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9612;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}

fn db() -> cd_db::Db {
    cd_db::Db::connect(&settings()).unwrap()
}

/// A small PNG for the fixture document.
fn png() -> Vec<u8> {
    let img = image::RgbImage::from_fn(120, 80, |x, y| image::Rgb([(x * 2) as u8, (y * 3) as u8, 90]));
    let mut out = vec![];
    image::DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// A 16-bit DICOM file (explicit little endian, 12 bits stored) of `w` by `h`.
fn dicom(w: u16, h: u16) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b.extend_from_slice(b"DICM");
    let el = |b: &mut Vec<u8>, g: u16, e: u16, vr: &[u8; 2], val: &[u8]| {
        b.extend_from_slice(&g.to_le_bytes());
        b.extend_from_slice(&e.to_le_bytes());
        b.extend_from_slice(vr);
        if vr == b"OW" {
            b.extend_from_slice(&[0, 0]);
            b.extend_from_slice(&(val.len() as u32).to_le_bytes());
        } else {
            b.extend_from_slice(&(val.len() as u16).to_le_bytes());
        }
        b.extend_from_slice(val);
    };
    el(&mut b, 2, 0x10, b"UI", b"1.2.840.10008.1.2.1\0");
    el(&mut b, 0x28, 2, b"US", &1u16.to_le_bytes());
    el(&mut b, 0x28, 4, b"CS", b"MONOCHROME2 ");
    el(&mut b, 0x28, 0x10, b"US", &h.to_le_bytes());
    el(&mut b, 0x28, 0x11, b"US", &w.to_le_bytes());
    el(&mut b, 0x28, 0x100, b"US", &16u16.to_le_bytes());
    el(&mut b, 0x28, 0x101, b"US", &12u16.to_le_bytes());
    let px: Vec<u8> = (0..w as u32 * h as u32).flat_map(|i| (((i * 37) % 4096) as u16).to_le_bytes()).collect();
    el(&mut b, 0x7FE0, 0x10, b"OW", &px);
    b
}

struct Guard {
    max_log: i64,
    file: std::path::PathBuf,
    _turn: std::sync::MutexGuard<'static, ()>,
}

impl Guard {
    fn new() -> Guard {
        let turn = printing::TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut d = db();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let file = std::env::temp_dir().join("zzim2_kit.dcm");
        let g = Guard { max_log, file, _turn: turn };
        g.clean(&mut d);
        d.execute(&format!("INSERT INTO patient (PatNum,LName,FName,Guarantor,PatStatus,PriProv,BillingType,Birthdate) VALUES ({PAT},'Zzimkit','Ida',{PAT},0,1,39,'1979-05-06')"), ()).unwrap();
        std::fs::write(&g.file, dicom(64, 32)).unwrap();
        *printing::HOOK.lock().unwrap() = Some(vec![]);
        g
    }

    fn clean(&self, d: &mut cd_db::Db) {
        let mounts = format!("SELECT MountNum FROM mount WHERE PatNum={PAT}");
        d.execute(&format!("DELETE FROM mountitem WHERE MountNum IN ({mounts})"), ()).unwrap();
        d.execute(&format!("DELETE FROM mount WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM document WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND (l.PatNum={PAT} OR (l.PatNum=0 AND l.PermType=69 AND l.LogText='Image printed.'))", self.max_log), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
        let _ = std::fs::remove_file(&self.file);
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        *printing::HOOK.lock().unwrap() = None;
        self.clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-images2");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 900.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    h
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(4);
}
fn one(h: &mut Ui, sql: &str) -> i64 {
    main(h).session.db.rows(sql, ()).unwrap().first().map(|r| r[0].as_i64()).unwrap_or_default()
}
fn jobs() -> usize {
    printing::HOOK.lock().unwrap().as_ref().map_or(0, |v| v.len())
}

#[test]
fn mount_layout_print_and_dicom() {
    let g = Guard::new();
    let mut h = started();
    let cat = one(&mut h, "SELECT DefNum FROM definition WHERE Category=18 AND IsHidden=0 ORDER BY ItemOrder LIMIT 1");
    // A mount of two items, a picture in the first.
    let mut d = db();
    d.execute(&format!("INSERT INTO mount (PatNum,DocCategory,DateCreated,Description,Note,Width,Height,ColorBack,ProvNum,ColorFore,ColorTextBack,FlipOnAcquire,AdjModeAfterSeries) VALUES ({PAT},{cat},'2026-12-20 10:30:00','Zz kit mount','',800,400,-16777216,0,-1,16777215,0,0)"), ()).unwrap();
    let mount = one(&mut h, &format!("SELECT MountNum FROM mount WHERE PatNum={PAT}"));
    d.execute(&format!("INSERT INTO mountitem (MountNum,Xpos,Ypos,ItemOrder,Width,Height,RotateOnAcquire,ToothNumbers,TextShowing,FontSize) VALUES ({mount},0,0,1,400,400,0,'','',0),({mount},400,0,2,400,400,0,'','',0)"), ()).unwrap();
    let first = one(&mut h, &format!("SELECT MountItemNum FROM mountitem WHERE MountNum={mount} AND ItemOrder=1"));
    d.execute(&format!("INSERT INTO document (Description,DateCreated,DocCategory,PatNum,FileName,ImgType,MountItemNum,ToothNumbers,RawBase64,Note,PrintHeading) VALUES ('Zz pic','2026-12-20 10:31:00',{cat},{PAT},'zzim2kit.png',2,{first},'3',TO_BASE64(?),'',1)"), (png(),)).unwrap();
    let doc = one(&mut h, &format!("SELECT DocNum FROM document WHERE PatNum={PAT}"));

    // The mount as one picture (sheets' "MountNum:" fields): its own size, the picture drawn in the first item.
    let bmp = main(&mut h).session.mount_bitmap(mount).unwrap().expect("the mount picture");
    assert_eq!((bmp.width(), bmp.height()), (800, 400));
    assert_ne!(bmp.get_pixel(200, 200)[2], 0, "the first item shows its picture");

    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(2);
    press(&mut h, "Images");
    // Print the mount: one job, "Image printed." and "Patient mount ... printed".
    main(&mut h).images.as_mut().unwrap().sel = Some(Sel::Mount(mount));
    let ctx = h.ctx.clone();
    main(&mut h).images_load(&ctx).unwrap();
    h.run_steps(3);
    press(&mut h, "Print");
    assert_eq!(jobs(), 1, "{:?}", main(&mut h).images.as_ref().unwrap().notice);
    let ml = g.max_log;
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{ml} AND PatNum={PAT} AND PermType=69 AND LogText='Patient mount Zz kit mount printed'")), 1);
    // Print the picture alone.
    main(&mut h).images.as_mut().unwrap().sel = Some(Sel::Doc(doc));
    main(&mut h).images_load(&ctx).unwrap();
    h.run_steps(3);
    press(&mut h, "Print");
    assert_eq!(jobs(), 2);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{ml} AND PatNum={PAT} AND PermType=69 AND LogText='Patient image zzim2kit.png Zz pic printed'")), 1);

    // Layout from the mount's info window: Add an item, then Save with a new width.
    main(&mut h).images.as_mut().unwrap().sel = Some(Sel::Mount(mount));
    main(&mut h).images_load(&ctx).unwrap();
    main(&mut h).images.as_mut().unwrap().mount_req = Some(MountReq::Edit(mount));
    h.run_steps(3);
    press(&mut h, "Layout");
    assert!(main(&mut h).mounts.layout.is_some(), "{:?}", main(&mut h).mounts.notice);
    press(&mut h, "Add");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM mountitem WHERE MountNum={mount}")), 3);
    assert_eq!(one(&mut h, &format!("SELECT ItemOrder FROM mountitem WHERE MountNum={mount} ORDER BY MountItemNum DESC LIMIT 1")), 3);
    main(&mut h).mounts.layout.as_mut().unwrap().e.width = "900".into();
    press(&mut h, "Save");
    assert!(main(&mut h).mounts.layout.is_none());
    assert_eq!(one(&mut h, &format!("SELECT Width FROM mount WHERE MountNum={mount}")), 900);
    // The info window is still open; its Save keeps the new width.
    press(&mut h, "Save");
    assert!(main(&mut h).mounts.mount_edit.is_none(), "{:?}", main(&mut h).mounts.notice);
    assert_eq!(one(&mut h, &format!("SELECT Width FROM mount WHERE MountNum={mount}")), 900);

    // A DICOM file: imported as a radiograph with its windowing and the heading on, and shown.
    let path = g.file.to_string_lossy().into_owned();
    let st = main(&mut h).images.as_mut().unwrap();
    let mut v = st.v.clone();
    let dcm = main(&mut h).session.image_import_file(&mut v, &path, cat).unwrap();
    assert_eq!((dcm.img_type.0, dcm.print_heading), (1, true));
    let mut b = cd_core::dicom::read(&dicom(64, 32)).unwrap();
    cd_core::dicom::calculate_windowing_on_import(&mut b);
    assert_eq!((dcm.windowing_min, dcm.windowing_max), (b.windowing_min, b.windowing_max));
    main(&mut h).images.as_mut().unwrap().sel = Some(Sel::Doc(dcm.doc_num));
    main(&mut h).images_load(&ctx).unwrap();
    h.run_steps(3);
    assert!(main(&mut h).images.as_ref().unwrap().notice.is_none());
    press(&mut h, "Print");
    assert_eq!(jobs(), 3, "{:?}", main(&mut h).images.as_ref().unwrap().notice);
}
