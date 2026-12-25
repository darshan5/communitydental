//! Group notes that used to be refused: Lock, then Append and Invalidate on the locked note, on test patient 9974 of
//! our own (a completed procedure with a group note). Everything is removed afterwards, also when the test fails.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-small-refusals");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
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
    h.run_steps(6);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(6);
}
fn one(sql: &str) -> String {
    let mut d = Db::connect(&settings()).unwrap();
    d.rows(sql, ()).unwrap().first().map(|r| r[0].as_str()).unwrap_or_default()
}

struct Guard {
    locking: String,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let g = Guard { locking: d.pref("ProcLockingIsAllowed").unwrap().unwrap_or_default() };
        g.clean();
        let grp = d.rows("SELECT CodeNum FROM procedurecode WHERE ProcCode='~GRP~'", ()).unwrap()[0][0].as_i64();
        for sql in [
            "CREATE TEMPORARY TABLE kp AS SELECT * FROM patient WHERE PatNum=17".to_string(),
            "UPDATE kp SET PatNum=9974,Guarantor=9974,LName='Zzsrkit',FName='Ann',SuperFamily=0".into(),
            "INSERT INTO patient SELECT * FROM kp".into(),
            "INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,DateTP,DateEntryC,DateComplete,UnitQty) VALUES (997975,9974,'2026-12-10',70,2,1,28,'2026-12-10','2026-12-10','2026-12-10',1)".into(),
            format!("INSERT INTO procedurelog (ProcNum,PatNum,ProcDate,ProcFee,ProcStatus,ProvNum,CodeNum,DateTP,DateEntryC,UnitQty) VALUES (997974,9974,'2026-12-10',0,3,1,{grp},'2026-12-10','2026-12-10',1)"),
            "INSERT INTO procgroupitem (ProcNum,GroupNum) VALUES (997975,997974)".into(),
            "INSERT INTO procnote (PatNum,ProcNum,EntryDateTime,UserNum,Note,SigIsTopaz,Signature) VALUES (9974,997974,'2026-12-10 10:00:00',1,'Group visit note',0,'')".into(),
            "UPDATE preference SET ValueString='1' WHERE PrefName='ProcLockingIsAllowed'".into(),
        ] {
            d.execute(&sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM procgroupitem WHERE GroupNum=997974",
            "DELETE FROM procnote WHERE PatNum=9974",
            "DELETE FROM claimproc WHERE PatNum=9974",
            "DELETE FROM procedurelog WHERE PatNum=9974",
            "DELETE FROM patientnote WHERE PatNum=9974",
            "DELETE FROM patient WHERE PatNum=9974",
            "DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PatNum=9974",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='ProcLockingIsAllowed'", (self.locking.clone(),));
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn group_note_lock_append_invalidate() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _g = Guard::new();
    let mut h = started();
    // Lock: shown for the EC group note with locking allowed; saves it locked.
    let v = main(&mut h).session.group_note_open(997974).unwrap();
    assert!(v.can_lock && v.lock_enabled && !v.locked);
    main(&mut h).open_group_note(v);
    press(&mut h, "Lock");
    assert!(main(&mut h).group_note.is_none(), "Lock closes the window");
    assert_eq!(one("SELECT IsLocked FROM procedurelog WHERE ProcNum=997974"), "1");
    // Reopened locked: Append adds a dated line under the user, unsigned.
    let v = main(&mut h).session.group_note_open(997974).unwrap();
    assert!(v.locked && !v.can_edit && !v.can_lock);
    main(&mut h).open_group_note(v);
    press(&mut h, "Append");
    h.get_all_by_role(Role::MultilineTextInput).last().expect("the append box").click();
    h.run_steps(3);
    h.get_all_by_role(Role::MultilineTextInput).last().expect("the append box").type_text("Added later");
    h.run_steps(3);
    press(&mut h, "OK");
    assert!(main(&mut h).group_note.is_none(), "Append closes the window");
    let note = one("SELECT Note FROM procnote WHERE ProcNum=997974 ORDER BY ProcNoteNum DESC LIMIT 1");
    assert!(note.starts_with("Group visit note\r\n") && note.ends_with("Admin:  Added later"), "{note:?}");
    // Invalidate: the group note is deleted with 24.3's entry.
    let v = main(&mut h).session.group_note_open(997974).unwrap();
    main(&mut h).open_group_note(v);
    press(&mut h, "Invalidate");
    assert!(main(&mut h).group_note.is_none(), "Invalidate closes the window");
    assert_eq!(one("SELECT ProcStatus FROM procedurelog WHERE ProcNum=997974"), "6");
    assert_eq!(one("SELECT COUNT(*) FROM securitylog WHERE PatNum=9974 AND LogText='Invalidated: ~GRP~, 12/10/2026'"), "1");
}
