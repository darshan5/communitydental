//! Windows that grow every frame. A self-sizing window (egui::Modal, egui::Window) takes its size from the frame
//! before; a widget that fills the space it is given (a vertical separator in a row, a ScrollArea without a height
//! cap, a right-to-left layout that fills, a picture sized from the space left) makes it a little bigger every frame,
//! and its bottom buttons drift away from where a click lands. `watch` runs in every test frame (App::show) and fails
//! the test when a window has grown on WATCH_FRAMES frames in a row; `big_windows_hold_still` opens the big windows
//! read-only and lets them settle. With CD_WINDOW_DUMP set to a file path, every window seen is appended to it.
use std::cell::RefCell;
use std::collections::HashMap;

use eframe::egui;

/// Frames in a row a window may grow before the test fails: a window grows once or twice when its contents change,
/// never on every frame.
const WATCH_FRAMES: u32 = 12;

thread_local! {
    static SEEN: RefCell<HashMap<egui::LayerId, (egui::Vec2, u32)>> = RefCell::new(HashMap::new());
}

/// Called at the start of every frame in tests: compares each visible window's height with the frame before.
pub(super) fn watch(ctx: &egui::Context) {
    let rects: Vec<(egui::LayerId, egui::Rect)> = ctx.memory(|m| {
        m.areas().visible_layer_ids()
            .into_iter()
            .filter(|l| matches!(l.order, egui::Order::Foreground | egui::Order::Middle))
            .filter_map(|l| m.area_rect(l.id).map(|r| (l, r)))
            .collect()
    });
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        let mut next = HashMap::new();
        let dump = std::env::var_os("CD_WINDOW_DUMP");
        for (layer, rect) in rects {
            if let Some(path) = &dump {
                if !seen.contains_key(&layer) {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                        let _ = writeln!(f, "{:?}", layer.id);
                    }
                }
            }
            let count = match seen.get(&layer) {
                Some(&(size, n)) if rect.height() > size.y + 0.5 || rect.width() > size.x + 0.5 => n + 1,
                _ => 0,
            };
            if count >= WATCH_FRAMES {
                panic!("the window {:?} grows on every frame (now {:.0} x {:.0}): something in it fills the space it is given", layer.id, rect.width(), rect.height());
            }
            next.insert(layer, (rect.size(), count));
        }
        *seen = next;
    });
}

// ---- The big windows opened read-only, all at once, left to settle while `watch` looks on. ----

use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}

/// Removes this test's own log-on row (the only row the test writes), also when it fails part way.
struct LogOnRow(Option<i64>);
impl Drop for LogOnRow {
    fn drop(&mut self) {
        if let (Some(num), Ok(mut db)) = (self.0, Db::connect(&settings())) {
            let _ = db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum = l.SecurityLogNum WHERE l.SecurityLogNum = ?", (num,));
        }
    }
}

#[test]
fn big_windows_hold_still() {
    let mut db = Db::connect(&settings()).expect("cdtest");
    let before: i64 = db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let pat: i64 = db.rows("SELECT MIN(PatNum) FROM patient WHERE PatStatus = 0 AND LName NOT LIKE 'Zz%'", ()).unwrap()[0][0].as_i64();
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-window-growth");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 900.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    let _row = LogOnRow(
        db.rows("SELECT MAX(SecurityLogNum) FROM securitylog WHERE SecurityLogNum > ? AND LogText = 'User: Admin has logged on.'", (before,))
            .unwrap()
            .first()
            .map(|r| r[0].as_i64()),
    );
    main(&mut h).select_patient_num(pat).unwrap();
    h.run_steps(4);
    // Each opener only reads; the windows stack, and every one of them is drawn each frame.
    let openers: Vec<(&str, fn(&mut Main, i64) -> super::Outcome<()>)> = vec![
        ("accounting", |m, _| m.open_accounting()),
        ("asap", |m, _| m.open_asap_list()),
        ("backup", |m, _| m.open_backup()),
        ("claims send", |m, _| m.open_claims_send()),
        ("confirmations", |m, _| m.open_confirm_list()),
        ("deposits", |m, _| m.open_deposits()),
        ("dunning", |m, _| m.open_dunning_setup()),
        ("eras", |m, _| m.open_eras()),
        ("834 import", |m, _| m.open_ins834()),
        ("radiology", |m, _| m.open_rad_list()),
        ("reports", |m, _| m.open_reports()),
        ("rx setup", |m, _| m.open_rx_setup()),
        ("supplies", |m, _| m.open_supplies()),
        ("tasks", |m, _| m.open_tasks()),
        ("time cards", |m, _| m.open_time_manage()),
        ("planned tracker", |m, _| m.open_track_next()),
        ("unscheduled", |m, _| m.open_unsched_list()),
        ("letter merge", |m, p| m.open_letter_merges(p)),
        ("perio", |m, p| m.open_perio(p)),
        ("rx manage", |m, p| m.open_rx_manage(p)),
        ("rx select", |m, p| m.open_rx_select(p)),
    ];
    for (name, open) in openers {
        if let Err(e) = open(main(&mut h), pat) {
            panic!("opening {name}: {e:?}");
        }
        // 30 frames: `watch` fails the test if any open window grows on 12 of them in a row.
        h.run_steps(30);
    }
    {
        let m = main(&mut h);
        m.open_carriers();
        m.open_filing_codes();
        m.open_ins_cats();
        m.open_plans();
    }
    h.run_steps(30);
    // Setup > Appointments > Confirmations and ASAP, and Misc Tools > Patient Status Setter.
    {
        let m = main(&mut h);
        m.open_appt_list_setups_for_test();
        m.tools_more2_open("Patient Status Setter");
    }
    h.run_steps(30);
    let shown = h.ctx.memory(|m| m.areas().visible_layer_ids().len());
    assert!(shown >= 10, "the windows opened ({shown} layers)");
}
