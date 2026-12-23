//! Drives the real screens without a window. Needs `cdtest`, a throwaway copy of the demo database.
use super::*;
use super::chart::Visit;
use super::shell::{Main, Module};
use cd_core::chart::Source;
use chrono::NaiveDate;
use std::time::Duration;
use std::path::PathBuf;
use cd_core::wave::Audio;
use egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;

fn started(folder: &str) -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join(folder);
    app.connect(Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() });
    let mut h = Harness::builder().with_size([1360.0, 880.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    log_on(&mut h);
    h
}
fn log_on(h: &mut Ui) {
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
}
fn open_zarren(h: &mut Ui) {
    assert_eq!(main(h).module, Module::Appointments, "log-on opens the appointments");
    click(h, "Select Patient");
    h.get_by_role(Role::TextInput).type_text("Zarren, Bob");
    h.run_steps(4);
    click(h, "OK"); // the first found is selected
    assert_eq!(main(h).patient.as_ref().unwrap().pat_num, 21);
    click(h, "Chart");
    assert_eq!(chart(h).patient.pat_num, 21);
}
fn click(h: &mut Ui, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}
fn type_note(h: &mut Ui, text: &str) {
    h.get_by_role(Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.get_by_role(Role::MultilineTextInput).type_text(text);
    h.run_steps(4);
    assert_eq!(chart(h).draft, text);
}
fn main(h: &mut Ui) -> &mut Main {
    let app = h.state_mut();
    let Screen::Main(m) = &mut app.screen else { panic!("not logged on: {:?}", app.message) };
    m
}
fn chart(h: &mut Ui) -> &mut Chart {
    main(h).chart.as_mut().expect("no chart")
}

#[test]
fn save_commlog() {
    let mut h = started("cd-test-1");
    open_zarren(&mut h);
    type_note(&mut h, "Typed in the test");
    h.get_by_label("Select Patient").click(); // disabled: the note is not saved yet
    h.run_steps(4);
    assert!(main(&mut h).find.is_none());
    click(&mut h, "Save note");
    assert_eq!(h.state().message, None);
    let c = chart(&mut h);
    assert!(!c.is_busy());
    assert!(c.lines.iter().any(|l| l.source == Source::Commlog && l.note == "Typed in the test"));
    click(&mut h, "Select Patient");
    assert!(main(&mut h).find.is_some());
}

#[test]
fn save_procedure_note() {
    let mut h = started("cd-test-2");
    open_zarren(&mut h);
    type_note(&mut h, "Procedure text");
    click(&mut h, "Procedure note");
    click(&mut h, "Save note"); // disabled: no procedure chosen
    assert!(chart(&mut h).is_busy());
    let i = chart(&mut h).lines.iter().position(|l| matches!(l.source, Source::Procedure { proc_num: 104, .. })).unwrap();
    chart(&mut h).selected = Some(i);
    h.run_steps(2);
    click(&mut h, "Save note");
    assert_eq!(h.state().message, None);
    let c = chart(&mut h);
    let line = c.lines.iter().find(|l| matches!(l.source, Source::Procedure { proc_num: 104, .. })).unwrap();
    assert!(line.note.ends_with(":  Procedure text"), "{}", line.note);
}

#[test]
fn inactivity_logs_off_and_keeps_the_note() {
    let mut h = started("cd-test-3");
    open_zarren(&mut h);
    type_note(&mut h, "Half a note");
    main(&mut h).log_off_after = Some(Duration::ZERO);
    h.run_steps(3);
    assert!(matches!(h.state().screen, Screen::LogOn(_)), "chart is hidden");
    log_on(&mut h);
    assert_eq!(chart(&mut h).draft, "Half a note");
    click(&mut h, "Discard");
    assert!(!chart(&mut h).is_busy());
}

#[test]
#[ignore = "uses the microphone"]
fn microphone() {
    let mut h = started("cd-test-4");
    open_zarren(&mut h);
    click(&mut h, "Record visit");
    assert_eq!(h.state().message, None);
    std::thread::sleep(Duration::from_secs(3));
    main(&mut h).log_off_after = Some(Duration::ZERO); // logged off in the middle of the visit
    h.run_steps(3);
    log_on(&mut h);
    let Visit::Ready { audio, owned: true } = &chart(&mut h).visit else { panic!("recording lost") };
    let path = audio.path.clone();
    let r = hound::WavReader::open(&path).unwrap();
    let seconds = r.duration() as f32 / r.spec().sample_rate as f32;
    println!("{seconds:.1} s at {} Hz", r.spec().sample_rate);
    assert!((2.0..4.5).contains(&seconds));
    drop(r);
    click(&mut h, "Discard");
    assert!(!path.exists(), "a discarded recording is deleted");
}

#[test]
#[ignore = "sends a made-up visit to Wave and uses a minute of the plan"]
fn wave_writes_a_note() {
    let mut h = started("cd-test-5");
    open_zarren(&mut h);
    let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-visit.wav"));
    chart(&mut h).visit = Visit::Ready { audio: Audio::new(path.clone()), owned: false };
    h.run_steps(2);
    click(&mut h, "Write note");
    let start = Instant::now();
    while matches!(chart(&mut h).visit, Visit::Writing { .. }) && start.elapsed() < Duration::from_secs(90) {
        std::thread::sleep(Duration::from_millis(200));
        h.run_steps(1);
    }
    assert_eq!(h.state().message, None);
    println!("{:?}\n{}", start.elapsed(), chart(&mut h).draft);
    assert!(chart(&mut h).draft.contains("Assessment"));
    click(&mut h, "Save note");
    assert!(chart(&mut h).lines.iter().any(|l| l.note.contains("Assessment")));
    assert!(path.exists(), "the user's own file is never deleted");
}

fn show_demo_day(h: &mut Ui) {
    click(h, "Appts");
    main(h).schedule.date = NaiveDate::from_ymd_opt(2026, 1, 13).unwrap();
    h.run_steps(4);
    assert_eq!(h.state().message, None);
    // The demo's own appointments; other tests running at the same time may add theirs.
    assert_eq!(main(h).schedule.day.as_ref().unwrap().blocks.iter().filter(|b| b.apt_num <= 69).count(), 11);
}
/// A real mouse click on where an appointment was drawn.
fn click_appointment(h: &mut Ui, pat_num: i64) {
    let (rect, _) = *main(h).schedule.drawn.iter().find(|d| d.1 == pat_num).expect("drawn");
    h.hover_at(rect.center());
    h.run_steps(2);
    h.event(egui::Event::PointerButton { pos: rect.center(), button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: rect.center(), button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(4);
}

#[test]
fn schedule_click_and_double_click() {
    let mut h = started("cd-test-7");
    show_demo_day(&mut h);
    click(&mut h, "Next day");
    assert_eq!(main(&mut h).schedule.day.as_ref().unwrap().date, NaiveDate::from_ymd_opt(2026, 1, 14).unwrap());
    click(&mut h, "Previous day");
    let pat_num = main(&mut h).schedule.drawn[0].1;
    click_appointment(&mut h, pat_num);
    assert_eq!(h.state().message, None);
    assert_eq!(main(&mut h).module, Module::Appointments, "one click selects the patient");
    assert_eq!(main(&mut h).patient.as_ref().unwrap().pat_num, pat_num);
    double_click_appointment(&mut h, pat_num);
    assert_eq!(h.state().message, None);
    // As in the original, a double click opens the Edit Appointment window.
    let title = main(&mut h).appt_edit.as_ref().expect("Edit Appointment open").edit.title.clone();
    assert!(title.starts_with("Edit Appointment - "), "{title}");
    let apt_num = main(&mut h).appt_edit.as_ref().unwrap().edit.appt.apt_num;
    let audit = |h: &mut Ui| main(h).session.db.select::<cd_model::SecurityLog>("WHERE FKey = ? AND PermType = ?", (apt_num, cd_model::EnumPermType::AppointmentEdit.0)).unwrap().len();
    let before = audit(&mut h);
    click(&mut h, "Save");
    assert_eq!(h.state().message, None);
    assert!(main(&mut h).appt_edit.is_none(), "closed by Save");
    assert_eq!(audit(&mut h), before + 1, "really saved");
}

fn double_click_appointment(h: &mut Ui, pat_num: i64) {
    h.run_steps(20); // a click just before would make this a triple click
    let (rect, _) = *main(h).schedule.drawn.iter().find(|d| d.1 == pat_num).expect("drawn");
    h.hover_at(rect.center());
    h.run_steps(2);
    for _ in 0..2 {
        h.event(egui::Event::PointerButton { pos: rect.center(), button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.run_steps(1);
        h.event(egui::Event::PointerButton { pos: rect.center(), button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(1);
    }
    h.run_steps(4);
}

#[test]
fn family_module_and_member_click() {
    let mut h = started("cd-test-9");
    open_zarren(&mut h);
    click(&mut h, "Family");
    assert_eq!(h.state().message, None);
    let f = main(&mut h).family.as_ref().expect("family loaded");
    assert_eq!(f.patient_grid.value("Last"), Some("Zarren"));
    assert_eq!(f.family_grid.rows.len(), 2);
    // Clicking the other family member makes her the current patient.
    let amy = f.family_grid.rows.iter().find(|r| r.key != 21).unwrap().cells[0].text.clone();
    h.get_by_label(&amy).click();
    h.run_steps(5);
    assert_eq!(main(&mut h).patient.as_ref().unwrap().pat_num, 20);
    assert_eq!(main(&mut h).family.as_ref().unwrap().patient.pat_num, 20);
    // Modules not built yet say so.
    click(&mut h, "Account");
    h.get_by_label("Not built yet. It comes in a later version.");
}

#[test]
fn commlog_window_saves() {
    let mut h = started("cd-test-10");
    open_zarren(&mut h);
    click(&mut h, "Appts"); // so that the only note box is the window's
    click(&mut h, "Commlog");
    h.get_by_role(Role::MultilineTextInput).focus();
    h.run_steps(2);
    h.get_by_role(Role::MultilineTextInput).type_text("Called about the appointment");
    h.run_steps(3);
    main(&mut h).commlog.as_mut().unwrap().mode = cd_model::CommItemMode::Phone;
    click(&mut h, "Save");
    assert_eq!(h.state().message, None);
    assert!(main(&mut h).commlog.is_none());
    let mut db = cd_db::Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    // Tests run at the same time on one database, so the row is found by its text.
    let saved = db.select::<cd_model::Commlog>("WHERE PatNum = 21 AND Note = 'Called about the appointment' ORDER BY CommlogNum DESC LIMIT 1", ()).unwrap().pop().unwrap();
    assert_eq!((saved.note.as_str(), saved.mode), ("Called about the appointment", cd_model::CommItemMode::Phone));
}

#[test]
fn schedule_keeps_an_unsaved_note() {
    let mut h = started("cd-test-8");
    open_zarren(&mut h);
    type_note(&mut h, "Not saved yet");
    show_demo_day(&mut h);
    let other = main(&mut h).schedule.drawn.iter().map(|d| d.1).find(|&p| p != 21).unwrap();
    click_appointment(&mut h, other);
    assert_eq!(h.state().message.as_ref().map(|m| m.0.as_str()), Some(FINISH_FIRST));
    click(&mut h, "Chart");
    assert_eq!((chart(&mut h).patient.pat_num, chart(&mut h).draft.as_str()), (21, "Not saved yet"));
}

/// Pictures of the screens in a real window, to look at: set CD_PICTURES to a folder.
#[test]
#[ignore = "only makes pictures, and opens a window for a few seconds"]
fn pictures() {
    struct Show {
        steps: Vec<(&'static str, App)>,
        frame: u32,
        folder: PathBuf,
    }
    impl eframe::App for Show {
        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            let Some((name, app)) = self.steps.last_mut() else { return ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close) };
            app.show(ui);
            ui.ctx().request_repaint();
            self.frame += 1;
            if self.frame == 10 {
                let path = self.folder.join(format!("{name}.png"));
                ui.ctx().request_screenshot(move |shot| {
                    let bytes = shot.pixels().iter().flat_map(|p| p.to_array()).collect();
                    image::RgbaImage::from_raw(shot.resolution()[0] as u32, shot.resolution()[1] as u32, bytes).unwrap().save(path).unwrap();
                });
            }
            if self.frame == 20 {
                self.steps.pop();
                self.frame = 0;
            }
        }
    }
    let folder = PathBuf::from(std::env::var_os("CD_PICTURES").expect("CD_PICTURES"));
    let mut finding = started("cd-test-6");
    click(&mut finding, "Select Patient");
    let find = finding.into_state();
    let mut h = started("cd-test-6");
    open_zarren(&mut h);
    type_note(&mut h, "Half a note");
    click(&mut h, "Procedure note");
    chart(&mut h).selected = chart(&mut h).lines.iter().position(|l| matches!(l.source, Source::Procedure { proc_num: 104, .. }));
    let filled = h.into_state();
    let mut out = started("cd-test-6");
    main(&mut out).log_off_after = Some(Duration::ZERO);
    out.run_steps(3);
    let mut fam = started("cd-test-6");
    open_zarren(&mut fam);
    click(&mut fam, "Family");
    let fam = fam.into_state();
    let mut two = started("cd-test-6");
    main(&mut two).select_patient_num(17).unwrap();
    click(&mut two, "Family");
    let two = two.into_state();
    let mut editing = started("cd-test-6");
    let form = super::appt_edit::ApptEditForm::open(&mut main(&mut editing).session, 22).unwrap();
    main(&mut editing).appt_edit = Some(Box::new(form));
    let editing = editing.into_state();
    let mut book = started("cd-test-6");
    show_demo_day(&mut book);
    main(&mut book).schedule.scrolled = None; // scroll to the view's start time in the new window
    let steps = vec![("logon", out.into_state()), ("chart", filled), ("find", find), ("schedule", book.into_state()), ("family", fam), ("family-insurance", two), ("appt-edit", editing)];
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1320.0, 860.0]),
        event_loop_builder: Some(Box::new(|b| {
            winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(b, true);
        })),
        ..Default::default()
    };
    eframe::run_native("Pictures", options, Box::new(|cc| {
        cc.egui_ctx.set_theme(egui::Theme::Light);
        Ok(Box::new(Show { steps, frame: 0, folder }))
    })).unwrap();
}

#[test]
fn double_click_empty_slot_makes_an_appointment() {
    let mut h = started("cd-test-11");
    show_demo_day(&mut h);
    // Doctor Overflow at 12:00: below Smith, Junior's 8:30 appointment in the same column.
    let junior = main(&mut h).schedule.day.as_ref().unwrap().blocks.iter().find(|b| b.apt_num == 18).map(|b| b.pat_num).unwrap();
    let (rect, _) = *main(&mut h).schedule.drawn.iter().find(|d| d.1 == junior).unwrap();
    let slot = egui::pos2(rect.center().x, rect.top() + 210.0 / 10.0 * 16.0 + 4.0);
    h.run_steps(20);
    h.hover_at(slot);
    h.run_steps(2);
    for _ in 0..2 {
        h.event(egui::Event::PointerButton { pos: slot, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.run_steps(1);
        h.event(egui::Event::PointerButton { pos: slot, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(1);
    }
    h.run_steps(3);
    assert_eq!(h.state().message, None);
    let at = NaiveDate::from_ymd_opt(2026, 1, 13).unwrap().and_hms_opt(12, 0, 0).unwrap();
    assert_eq!(main(&mut h).pending_slot, Some((3, at)), "Select Patient, waiting for the patient");
    h.get_by_role(Role::TextInput).type_text("Zarren, Bob");
    h.run_steps(4);
    click(&mut h, "OK");
    // Bob has outstanding appointments, so the Other Appointments window comes first, as in 24.3.
    if main(&mut h).others.is_some() {
        click(&mut h, "Create New Appt");
    }
    if main(&mut h).ask.is_some() {
        click(&mut h, "No");
    }
    main(&mut h).info = None;
    h.run_steps(2);
    let form = main(&mut h).appt_edit.as_ref().expect("Edit Appointment for the new appointment");
    assert!(form.edit.is_new && form.edit.title.contains("12:00:00 PM | OP-3"), "{}", form.edit.title);
    click(&mut h, "Save");
    assert_eq!(h.state().message, None);
    // The demo requires a procedure: as in 24.3 it is saved, the window says so and stays open.
    assert!(h.query_by_label("At least one procedure must be attached to the appointment.").is_some());
    click(&mut h, "OK");
    let num = main(&mut h).appt_edit.as_ref().and_then(|f| f.saved_new).expect("saved and still open");
    let a = main(&mut h).session.db.select_one::<cd_model::Appointment>(num).unwrap().expect("saved");
    assert_eq!((a.pat_num, a.op, a.apt_date_time), (21, 3, at));
    // Close takes the new appointment away again.
    click(&mut h, "Close");
    assert!(main(&mut h).appt_edit.is_none());
    assert!(main(&mut h).session.db.select_one::<cd_model::Appointment>(num).unwrap().is_none(), "taken away");
}

#[test]
fn delete_appointment_keeps_the_note() {
    let mut h = started("cd-test-12");
    show_demo_day(&mut h);
    let at = NaiveDate::from_ymd_opt(2026, 1, 13).unwrap().and_hms_opt(16, 0, 0).unwrap();
    let num = {
        let s = &mut main(&mut h).session;
        // Left by an earlier run that stopped partway.
        s.db.execute("DELETE FROM appointment WHERE PatNum = 17 AND Op = 5 AND AptDateTime = '2026-01-13 16:00:00'", ()).unwrap();
        let e = s.appt_edit_new(17, 5, at).unwrap();
        let num = s.save_appt(&e, &e.changes()).unwrap();
        s.db.execute("UPDATE appointment SET Note = 'Patient asked to be called first, before any work begins.' WHERE AptNum = ?", (num,)).unwrap();
        num
    };
    let form = super::appt_edit::ApptEditForm::open(&mut main(&mut h).session, num).unwrap();
    main(&mut h).appt_edit = Some(Box::new(form));
    h.run_steps(3);
    // The procedures' Delete comes first; the appointment's is at the bottom right.
    h.query_all_by_label("Delete").last().unwrap().click();
    h.run_steps(3);
    assert!(h.query_by_label("Delete appointment?").is_some());
    click(&mut h, "OK");
    // The question shows the first 30 characters of the note.
    assert!(h.query_by_label("Save appointment note in CommLog?\n\nPatient asked to be called fir...").is_some());
    click(&mut h, "Yes");
    assert_eq!(h.state().message, None);
    assert!(main(&mut h).appt_edit.is_none(), "closed");
    let s = &mut main(&mut h).session;
    assert!(s.db.select_one::<cd_model::Appointment>(num).unwrap().is_none());
    let kept = s.db.select::<cd_model::Commlog>("WHERE PatNum = 17 AND Note = 'Deleted Appt. & saved note: Patient asked to be called first, before any work begins.'", ()).unwrap();
    assert_eq!(kept.len(), 1);
    s.db.execute("DELETE FROM commlog WHERE CommlogNum = ?", (kept[0].commlog_num,)).unwrap();
}
