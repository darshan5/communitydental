//! Kittest for mounts: Setup > Mounts (Add with Generate, Save, Close) and the Images module (Mount / Acquire,
//! Unmount, Remount, the mount's info window). Declared as a child module of crates/cd-app/src/app/mounts.rs. Runs on
//! cdtest with its own patient 9962 (a copy of patient 21 under another name) and a mount def named "Zz Kit FMX", and
//! removes everything it made, also when it fails part way: the def with its items, the patient's mounts with their
//! items and drawings, its documents, log entries with their hashes, the "Mounts" Setup entries and ToolButsAndMounts
//! signals it wrote, the patient note and the patient.
use super::super::{App, Screen};
use super::*;
use cd_db::Settings;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9962;

fn db() -> cd_db::Db {
    cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

struct Guard {
    max_log: i64,
    max_sig: i64,
}

impl Guard {
    fn new() -> Guard {
        let mut d = db();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let max_sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        let g = Guard { max_log, max_sig };
        g.clean(&mut d);
        d.execute("CREATE TEMPORARY TABLE t9962 AS SELECT * FROM patient WHERE PatNum=21", ()).unwrap();
        d.execute(&format!("UPDATE t9962 SET PatNum={PAT}, Guarantor={PAT}, LName='Zztestmount', FName='Mo', Preferred='', ImageFolder=''"), ()).unwrap();
        d.execute("INSERT INTO patient SELECT * FROM t9962", ()).unwrap();
        g
    }

    fn clean(&self, d: &mut cd_db::Db) {
        let mounts = format!("SELECT MountNum FROM mount WHERE PatNum={PAT}");
        d.execute(&format!("DELETE FROM imagedraw WHERE MountNum IN ({mounts})"), ()).unwrap();
        d.execute(&format!("DELETE FROM mountitem WHERE MountNum IN ({mounts})"), ()).unwrap();
        d.execute(&format!("DELETE FROM mount WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM document WHERE PatNum={PAT}"), ()).unwrap();
        d.execute("DELETE FROM mountitemdef WHERE MountDefNum IN (SELECT MountDefNum FROM mountdef WHERE Description LIKE 'Zz Kit%')", ()).unwrap();
        d.execute("DELETE FROM mountdef WHERE Description LIKE 'Zz Kit%'", ()).unwrap();
        d.execute(&format!("DELETE l,h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum={PAT} OR (l.SecurityLogNum>{} AND l.PermType=8 AND l.LogText='Mounts')", self.max_log), ()).unwrap();
        d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType=21", self.max_sig), ()).unwrap();
        d.execute(&format!("DELETE FROM patientnote WHERE PatNum={PAT}"), ()).unwrap();
        d.execute(&format!("DELETE FROM patient WHERE PatNum={PAT}"), ()).unwrap();
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.clean(&mut db());
    }
}

fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-mounts");
    app.connect(Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() });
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

#[test]
fn mount_defs_and_mounts_in_images() {
    let _g = Guard::new();
    let mut h = started();
    // Setup > Mounts: Add opens Generate (FMX with horizontal bitewings, 1700 x 1300), then the def window.
    let v = main(&mut h).session.mount_defs_open().unwrap();
    main(&mut h).mounts.defs = Some(DefsWin { v, sel: None });
    h.run_steps(3);
    press(&mut h, "Add");
    assert!(main(&mut h).mounts.gen.is_some(), "Generate opens for a new def");
    press(&mut h, "OK");
    assert!(main(&mut h).mounts.gen.is_none(), "{:?}", main(&mut h).mounts.notice);
    let e = &main(&mut h).mounts.edit.as_ref().expect("the def window").e;
    assert_eq!((e.description.as_str(), e.width.as_str(), e.height.as_str(), e.items.len()), ("FMX", "10700", "3900", 19));
    main(&mut h).mounts.edit.as_mut().unwrap().e.description = "Zz Kit FMX".into();
    press(&mut h, "Save");
    assert!(main(&mut h).mounts.edit.is_none(), "{:?}", main(&mut h).mounts.notice);
    let def = one(&mut h, "SELECT MountDefNum FROM mountdef WHERE Description='Zz Kit FMX'");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM mountitemdef WHERE MountDefNum={def}")), 19);
    assert_eq!(one(&mut h, &format!("SELECT DefaultCat FROM mountdef WHERE MountDefNum={def}")), one(&mut h, "SELECT DefNum FROM definition WHERE Category=18 AND ItemName='FMXs'"));
    press(&mut h, "Close");
    assert!(main(&mut h).mounts.defs.is_none());
    let (ml, ms) = (_g.max_log, _g.max_sig);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{ml} AND PermType=8 AND LogText='Mounts'")), 1);
    assert!(one(&mut h, &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{ms} AND IType=21")) >= 1, "ToolButsAndMounts signal");

    // The Images module: Mount / Acquire, choose the def, Mount.
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(2);
    press(&mut h, "Images");
    press(&mut h, "Mount / Acquire");
    let idx = main(&mut h).mounts.pick.as_ref().expect("the mount list").0.iter().position(|(d, _)| d.mount_def_num == def).unwrap();
    main(&mut h).mounts.pick.as_mut().unwrap().1 = idx;
    press(&mut h, "Mount");
    assert!(main(&mut h).mounts.pick.is_none(), "{:?}", main(&mut h).mounts.notice);
    let mount = one(&mut h, &format!("SELECT MountNum FROM mount WHERE PatNum={PAT}"));
    assert!(mount > 0);
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM mountitem WHERE MountNum={mount}")), 19);
    assert_eq!(main(&mut h).images.as_ref().unwrap().sel, Some(Sel::Mount(mount)));
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE PatNum={PAT} AND PermType=202 AND LogText='Mount Created: Zz Kit FMX with category FMXs'")), 1);

    // An image in the first item, then Unmount and Remount.
    let first = one(&mut h, &format!("SELECT MountItemNum FROM mountitem WHERE MountNum={mount} AND ItemOrder=1"));
    main(&mut h).session.db.execute(&format!("INSERT INTO document (Description,DateCreated,DocCategory,PatNum,FileName,ImgType,MountItemNum,ToothNumbers,RawBase64,Note) VALUES ('kit','2026-12-01',180,{PAT},'kit.jpg',2,{first},'2,3,30,31','','')"), ()).unwrap();
    let ctx = h.ctx.clone();
    main(&mut h).images_load(&ctx).unwrap();
    let pos = main(&mut h).images.as_ref().unwrap().mount.as_ref().unwrap().1.iter().position(|x| x.0.mount_item_num == first).unwrap();
    main(&mut h).images.as_mut().unwrap().mount_item = Some(pos);
    h.run_steps(2);
    press(&mut h, "Unmount");
    let doc_item = one(&mut h, &format!("SELECT MountItemNum FROM document WHERE PatNum={PAT}"));
    assert_ne!(doc_item, first);
    assert_eq!(one(&mut h, &format!("SELECT ItemOrder FROM mountitem WHERE MountItemNum={doc_item}")), -1, "moved to the unmounted area");
    press(&mut h, "Remount");
    assert_eq!(one(&mut h, &format!("SELECT MountItemNum FROM document WHERE PatNum={PAT}")), first, "back in the first empty item");
    assert_eq!(one(&mut h, &format!("SELECT COUNT(*) FROM mountitem WHERE MountItemNum={doc_item}")), 0, "the unmounted item is deleted");

    // The mount's info window.
    main(&mut h).images.as_mut().unwrap().mount_req = Some(MountReq::Edit(mount));
    h.run_steps(3);
    main(&mut h).mounts.mount_edit.as_mut().expect("the info window").description = "Zz Kit renamed".into();
    press(&mut h, "Save");
    assert!(main(&mut h).mounts.mount_edit.is_none(), "{:?}", main(&mut h).mounts.notice);
    assert_eq!(main(&mut h).session.db.rows(&format!("SELECT Description FROM mount WHERE MountNum={mount}"), ()).unwrap()[0][0].as_str(), "Zz Kit renamed");
}
