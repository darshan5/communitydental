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
    // The test server's clock is UTC; an office's server runs on local time, as this computer does.
    if let Screen::Main(m) = &mut h.state_mut().screen {
        let offset = chrono::Local::now().format("%:z").to_string();
        m.session.db.execute(&format!("SET time_zone = '{offset}'"), ()).unwrap();
    }
    h
}
fn log_on(h: &mut Ui) {
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
}
/// Types a last and first name into Select Patient's boxes (cleared first: the appointment book's double click fills
/// the last name with the current patient's).
fn search_patient(h: &mut Ui, last: &str, first: &str) {
    if let Some(f) = main(h).find.as_mut() {
        f.l_name.clear();
        f.f_name.clear();
    }
    h.get_by_role_and_label(Role::TextInput, "Last Name").focus();
    h.run_steps(1);
    h.get_by_role_and_label(Role::TextInput, "Last Name").type_text(last);
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "First Name").focus();
    h.run_steps(1);
    h.get_by_role_and_label(Role::TextInput, "First Name").type_text(first);
}
fn open_zarren(h: &mut Ui) {
    assert_eq!(main(h).module, Module::Appointments, "log-on opens the appointments");
    click(h, "Select Patient");
    search_patient(h, "Zarren", "Bob");
    h.run_steps(4);
    click(h, "OK"); // the first found is selected
    assert_eq!(main(h).patient.as_ref().unwrap().pat_num, 21);
    click(h, "Chart");
    assert_eq!(chart(h).patient.pat_num, 21);
}
fn click(h: &mut Ui, label: &str) {
    // A button first: the Chart's Show checkboxes share some labels with buttons (Family).
    if h.query_all_by_label(label).count() > 1 {
        // Several buttons (the Manage screen's canned messages include "OK"): the dialog on top is drawn last.
        h.query_all_by_role_and_label(Role::Button, label).last().expect("a button").click();
    } else {
        h.get_by_label(label).click();
    }
    h.run_steps(4);
}
/// Clicks the last button with this label after scrolling it into view (windows taller than the test screen).
fn press(h: &mut Ui, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().expect("a button").scroll_to_me();
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, label).last().expect("a button").click();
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
    let i = chart(&mut h).rows.iter().position(|r| r.proc_num == 104).unwrap();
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
    // The Images module opens for her.
    click(&mut h, "Images");
    h.run_steps(3);
    assert_eq!(main(&mut h).images.as_ref().map(|s| s.v.patient.pat_num), Some(20));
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
    chart(&mut h).selected = chart(&mut h).rows.iter().position(|r| r.proc_num == 104);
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
    search_patient(&mut h, "Zarren", "Bob");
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

#[test]
fn treatment_plan_module_and_set_priority() {
    let mut h = started("cd-test-tp");
    click(&mut h, "Select Patient");
    search_patient(&mut h, "Zarren", "Bob");
    h.run_steps(4);
    click(&mut h, "OK");
    click(&mut h, "Tx Plan");
    h.run_steps(4);
    let (plan, first) = {
        let v = main(&mut h).treat_plan.as_ref().expect("the module opened");
        assert_eq!(v.pat_num, 21);
        assert!(!v.module.plans.is_empty(), "the patient has an active plan");
        let first = v.rows.iter().position(|r| r.proc_num != 0).expect("procedure rows");
        assert!(v.rows.iter().any(|r| r.description == "Total"), "totals shown");
        (v.module.plans[v.selected_plan].treat_plan_num, v.rows[first].proc_num)
    };
    let priority_now = |h: &mut Ui| -> i64 {
        main(h).session.db.select::<cd_model::TreatPlanAttach>("WHERE TreatPlanNum = ? AND ProcNum = ?", (plan, first)).unwrap()[0].priority
    };
    let before = priority_now(&mut h);
    // Select the procedure, then a priority.
    let row_text = main(&mut h).treat_plan.as_ref().unwrap().rows.iter().find(|r| r.proc_num == first).unwrap().description.replace("\r\n", "\n");
    h.get_all_by_label(&row_text).next().unwrap().click();
    h.run_steps(3);
    assert!(!main(&mut h).treat_plan.as_ref().unwrap().selected_rows.is_empty(), "the row is selected");
    // "2" and "3" are near the top of the list, in view.
    let target = if before == 147 { "3" } else { "2" };
    h.get_by_role_and_label(Role::Button, target).click();
    h.run_steps(4);
    let after = priority_now(&mut h);
    assert_eq!(after, if before == 147 { 153 } else { 147 });
    // Put it back.
    main(&mut h).session.db.execute("UPDATE treatplanattach SET Priority = ? WHERE TreatPlanNum = ? AND ProcNum = ?", (before, plan, first)).unwrap();
}

#[test]
fn save_treatment_plan() {
    let mut h = started("cd-test-tp-save");
    click(&mut h, "Select Patient");
    search_patient(&mut h, "Zarren", "Bob");
    h.run_steps(4);
    click(&mut h, "OK");
    click(&mut h, "Tx Plan");
    h.run_steps(4);
    let (procs, heading) = {
        let v = main(&mut h).treat_plan.as_ref().unwrap();
        let plan = &v.module.plans[v.selected_plan];
        assert_eq!(plan.tp_status, cd_model::TreatPlanStatus::Active);
        (v.rows.iter().filter(|r| r.proc_num != 0).count(), plan.heading.clone())
    };
    // The toolbar button and the one beside the plans both save; the prompt asks for the heading.
    h.get_all_by_label("Save TP").next().unwrap().click();
    h.run_steps(4);
    let suggested = main(&mut h).treat_plan.as_ref().unwrap().save_as.clone().expect("asks for the heading");
    assert!(suggested.starts_with(&heading));
    h.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(4);
    let (num, lines, shown) = {
        let v = main(&mut h).treat_plan.as_ref().unwrap();
        let plan = v.module.plans[v.selected_plan].clone();
        (plan.treat_plan_num, plan.tp_status, v.rows.iter().filter(|r| r.proc_num != 0).count())
    };
    assert_eq!(lines, cd_model::TreatPlanStatus::Saved, "the saved copy is shown");
    assert_eq!(shown, procs, "with every procedure, none being selected");
    let db = &mut main(&mut h).session.db;
    let saved = db.select::<cd_model::ProcTP>("WHERE TreatPlanNum = ?", (num,)).unwrap();
    assert_eq!(saved.len(), procs);
    assert_eq!(db.select_one::<cd_model::TreatPlan>(num).unwrap().unwrap().heading, suggested);
    db.execute("DELETE FROM proctp WHERE TreatPlanNum = ?", (num,)).unwrap();
    db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (num,)).unwrap();
}

#[test]
fn new_treatment_plan_with_a_procedure() {
    let mut h = started("cd-test-tp-new");
    click(&mut h, "Select Patient");
    search_patient(&mut h, "Zarren", "Bob");
    h.run_steps(4);
    click(&mut h, "OK");
    click(&mut h, "Tx Plan");
    h.run_steps(4);
    let plans_before: Vec<i64> = main(&mut h).treat_plan.as_ref().unwrap().module.plans.iter().map(|p| p.treat_plan_num).collect();
    click(&mut h, "New TP");
    h.run_steps(3);
    let first_available = {
        let v = main(&mut h).treat_plan.as_mut().unwrap();
        let w = v.edit.as_mut().expect("the edit window opened");
        assert_eq!(w.heading, "Inactive Treatment Plan");
        assert!(w.data.on_plan.is_empty(), "a new plan starts empty");
        let g = w.data.grid(false, &v.module.ins.codes);
        assert!(!g.rows.is_empty(), "the patient's planned procedures are available");
        // Select the first available procedure, as a click would.
        w.avail_selected.insert(0);
        g.rows[0].key
    };
    h.get_by_label("< Add").click();
    h.run_steps(3);
    assert_eq!(main(&mut h).treat_plan.as_ref().unwrap().edit.as_ref().unwrap().data.on_plan, vec![first_available]);
    h.get_by_role_and_label(Role::Button, "Save").click();
    h.run_steps(4);
    let (num, status) = {
        let v = main(&mut h).treat_plan.as_ref().unwrap();
        assert!(v.edit.is_none(), "the window closed");
        // Other tests may add plans for the family meanwhile; the one selected is the new one.
        let p = &v.module.plans[v.selected_plan];
        assert!(!plans_before.contains(&p.treat_plan_num), "the new plan is selected");
        (p.treat_plan_num, p.tp_status)
    };
    assert_eq!(status, cd_model::TreatPlanStatus::Inactive);
    let db = &mut main(&mut h).session.db;
    let attached = db.select::<cd_model::TreatPlanAttach>("WHERE TreatPlanNum = ?", (num,)).unwrap();
    assert_eq!(attached.iter().map(|a| a.proc_num).collect::<Vec<_>>(), vec![first_available]);
    db.execute("DELETE FROM treatplanattach WHERE TreatPlanNum = ?", (num,)).unwrap();
    db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (num,)).unwrap();
}

#[test]
fn break_appointment_with_a_missed_procedure() {
    let mut h = started("cd-test-break");
    show_demo_day(&mut h);
    // Appointment 41 (patient 14, Amalgam-1) on the demo day; cdtest charts a broken procedure (BrokenApptProcedure Both).
    let before = main(&mut h).session.db.select_one::<cd_model::Appointment>(41).unwrap().unwrap();
    assert_eq!(before.apt_status, cd_model::ApptStatus::Scheduled, "left broken by an earlier run that stopped partway?");
    let form = super::appt_edit::ApptEditForm::open(&mut main(&mut h).session, 41).unwrap();
    main(&mut h).appt_edit = Some(Box::new(form));
    h.run_steps(3);
    main(&mut h).appt_edit.as_mut().unwrap().changes.status = cd_model::ApptStatus::Broken;
    h.run_steps(3);
    assert!(h.query_by_label("Broken Appt Options").is_some(), "FormApptBreak opens");
    // A place without a type is refused.
    click(&mut h, "Leave in Appt Module");
    assert!(h.query_by_label("Please select a broken procedure type.").is_some());
    click(&mut h, "OK");
    click(&mut h, "Missed");
    click(&mut h, "Leave in Appt Module");
    assert!(h.query_by_label("Broken Appt Options").is_none());
    h.get_by_label("Save").click();
    h.run_steps(4);
    assert!(h.query_by_label("Broken Appointment Procedure").is_some(), "FormProcBroken opens");
    let proc_num = main(&mut h).break_flow.as_ref().and_then(|f| f.proc.as_ref()).map(|p| p.view.proc.proc_num).expect("the broken procedure");
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).break_flow.is_none(), "finished");
    let s = &mut main(&mut h).session;
    let after = s.db.select_one::<cd_model::Appointment>(41).unwrap().unwrap();
    assert_eq!(after.apt_status, cd_model::ApptStatus::Broken);
    let p = s.db.select_one::<cd_model::Procedure>(proc_num).unwrap().unwrap();
    assert_eq!((p.pat_num, p.proc_status, p.proc_fee), (14, cd_model::ProcStat::C, 50.0));
    let hist = s.db.select::<cd_model::HistAppointment>("WHERE AptNum = 41 ORDER BY HistApptNum DESC LIMIT 1", ()).unwrap();
    assert_eq!(hist[0].hist_appt_action, cd_model::HistAppointmentAction::Missed);
    // Put cdtest back.
    for t in ["claimproc", "procnote", "procedurelog"] {
        s.db.execute(&format!("DELETE FROM {t} WHERE ProcNum = ?"), (proc_num,)).unwrap();
    }
    s.db.update(&before, &after).unwrap();
}

#[test]
fn account_module() {
    let mut h = started("cd-test-account");
    {
        let s = &mut main(&mut h).session;
        // The made-up Ledger family the core tests compare with 24.3.
        for statement in include_str!("../../../cd-core/tests/fixtures/account_scenarios.sql").lines().filter(|l| !l.starts_with("--") && !l.trim().is_empty()) {
            s.db.execute(statement.trim_end_matches(';'), ()).unwrap();
        }
    }
    main(&mut h).select_patient_num(9021).unwrap();
    click(&mut h, "Account");
    h.run_steps(4);
    {
        let v = main(&mut h).account.as_ref().expect("the module opened");
        assert_eq!(v.pat_num, 9021);
        assert_eq!(v.data.rows.len(), 15, "Lana's own rows");
        assert_eq!(v.panel.total, 420.0);
        assert_eq!(v.panel.b31_60 + v.panel.b0_30 + v.panel.b61_90 + v.panel.over90, 420.0);
        assert_eq!(v.panel.unearned, 30.0, "the prepayment less the transfer; the hidden kind is left out");
        assert_eq!(v.fam_grid.rows.last().unwrap().cells[1].text, "420.00");
    }
    assert!(h.query_by_label("Fam Urgent Fin Note").is_some());
    // Entire Family shows everyone's rows in one ledger.
    h.get_by_label("Entire Family").click();
    h.run_steps(4);
    {
        let v = main(&mut h).account.as_ref().unwrap();
        assert!(v.intermingled);
        assert_eq!(v.data.rows.len(), 24, "as 24.3 shows the family (account_rows.txt)");
        assert_eq!(v.data.rows.iter().rev().find(|r| r.statement_num == 0).unwrap().balance, "420.00", "statements show no balance");
    }
    // The financial note is kept for the guarantor.
    {
        let m = main(&mut h);
        let v = m.account.as_mut().unwrap();
        v.fin = "Pays on the 1st.".into();
        v.save_notes(&mut m.session).unwrap();
        assert_eq!(m.session.fin_notes(9021).unwrap().1, "Pays on the 1st.");
        m.session.save_fin_note(9021, "").unwrap();
    }
}

#[test]
fn appointment_toolbar_break_and_unsched() {
    let mut h = started("cd-test-toolbar");
    show_demo_day(&mut h);
    // An appointment of the test's own on the demo day (a copy of 39 without procedures), so the demo's stay as they are.
    let apt = {
        let s = &mut main(&mut h).session;
        s.db.execute("DELETE FROM appointment WHERE ProcDescript = 'Toolbar test'", ()).unwrap();
        let mut a = s.db.select_one::<cd_model::Appointment>(39).unwrap().unwrap();
        a.apt_date_time = a.apt_date_time.date().and_hms_opt(16, 0, 0).unwrap();
        a.proc_descript = "Toolbar test".into();
        a.note = "Toolbar test note".into();
        s.db.insert(&mut a).unwrap();
        a
    };
    let n = apt.apt_num;
    main(&mut h).after_change().unwrap();
    h.run_steps(3);
    // Nothing selected: the four buttons are greyed out, as in 24.3.
    main(&mut h).schedule.selected_apt = 0;
    h.run_steps(2);
    click(&mut h, "Break");
    assert!(h.query_by_label("Broken Appt Options").is_none() && main(&mut h).book_question.is_none(), "disabled");
    main(&mut h).schedule.selected_apt = n;
    h.run_steps(2);
    click(&mut h, "Break");
    assert!(h.query_by_label("Broken Appt Options").is_some(), "FormApptBreak opens from the toolbar");
    click(&mut h, "Leave in Appt Module");
    assert!(h.query_by_label("Please select a broken procedure type.").is_some());
    click(&mut h, "Cancelled");
    click(&mut h, "Leave in Appt Module");
    h.run_steps(4);
    assert!(h.query_by_label("Broken Appointment Procedure").is_some(), "FormProcBroken opens");
    let proc_num = main(&mut h).break_flow.as_ref().and_then(|f| f.proc.as_ref()).map(|p| p.view.proc.proc_num).expect("the broken procedure");
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).break_flow.is_none(), "finished");
    {
        let s = &mut main(&mut h).session;
        let after = s.db.select_one::<cd_model::Appointment>(n).unwrap().unwrap();
        assert_eq!(after.apt_status, cd_model::ApptStatus::Broken);
        let p = s.db.select_one::<cd_model::Procedure>(proc_num).unwrap().unwrap();
        assert_eq!((p.pat_num, p.proc_status, p.code_num), (10, cd_model::ProcStat::C, 82), "D9987 charted");
        let log = s.db.select::<cd_model::SecurityLog>("WHERE FKey = ? ORDER BY SecurityLogNum DESC LIMIT 1", (n,)).unwrap();
        assert_eq!(log[0].log_text, "Toolbar test, 1/13/2026 4:00:00 PM, Broken from the Appts module.");
        for t in ["claimproc", "procnote", "procedurelog"] {
            s.db.execute(&format!("DELETE FROM {t} WHERE ProcNum = ?"), (proc_num,)).unwrap();
        }
        s.db.execute("UPDATE appointment SET AptStatus = 1 WHERE AptNum = ?", (n,)).unwrap();
    }
    // Unsched asks first; Cancel leaves it, OK sends it.
    main(&mut h).after_change().unwrap();
    h.run_steps(3);
    click(&mut h, "Unsched");
    assert!(h.query_by_label("Send Appointment to Unscheduled List?").is_some());
    click(&mut h, "Cancel");
    assert_eq!(main(&mut h).session.db.select_one::<cd_model::Appointment>(n).unwrap().unwrap().apt_status, cd_model::ApptStatus::Scheduled);
    click(&mut h, "Unsched");
    click(&mut h, "OK");
    let after = main(&mut h).session.db.select_one::<cd_model::Appointment>(n).unwrap().unwrap();
    assert_eq!((after.apt_status, after.op), (cd_model::ApptStatus::UnschedList, 0));
    // Back on the book, then Delete: "Delete Appointment?", then whether to keep the note.
    main(&mut h).session.db.update(&apt, &after).unwrap();
    main(&mut h).after_change().unwrap();
    h.run_steps(3);
    click(&mut h, "Delete");
    assert!(h.query_by_label("Delete Appointment?").is_some());
    click(&mut h, "OK");
    assert!(h.query_by_label_contains("Save appointment note in CommLog?").is_some());
    click(&mut h, "No");
    let s = &mut main(&mut h).session;
    assert!(s.db.select_one::<cd_model::Appointment>(n).unwrap().is_none(), "deleted");
    assert_eq!(main(&mut h).schedule.selected_apt, 0);
}

#[test]
fn account_adjustment_window() {
    let mut h = started("cd-test-adjust");
    main(&mut h).select_patient_num(15).unwrap();
    click(&mut h, "Account");
    h.run_steps(4);
    let (i, proc_num) = {
        let v = main(&mut h).account.as_ref().expect("the module opened");
        let i = v.data.rows.iter().position(|r| r.proc_num != 0).expect("a procedure in John's ledger");
        (i, v.data.rows[i].proc_num)
    };
    main(&mut h).account.as_mut().unwrap().selected = vec![i];
    click(&mut h, "Adjustment");
    assert!(h.query_by_label("Edit Adjustment").is_some(), "FormAdjust opens");
    assert_eq!(main(&mut h).adjust.as_ref().unwrap().input.proc_num, proc_num, "the selected procedure is attached");
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert!(h.query_by_label("Please enter an amount.").is_some(), "the amount is checked before the type, as in 24.3");
    main(&mut h).adjust.as_mut().unwrap().input.amount = "15".into();
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert!(h.query_by_label("Please select a type first.").is_some());
    click(&mut h, "Misc Pos Adjustment");
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).adjust.is_none(), "saved and closed");
    let adj = main(&mut h).session.db.select::<cd_model::Adjustment>("WHERE PatNum = 15 AND ProcNum = ? AND AdjAmt = 15 ORDER BY AdjNum DESC LIMIT 1", (proc_num,)).unwrap().pop().expect("saved");
    assert_eq!(adj.adj_type, 2);
    let log = main(&mut h).session.db.select::<cd_model::SecurityLog>("WHERE PatNum = 15 AND PermType = ? ORDER BY SecurityLogNum DESC LIMIT 1", (cd_model::EnumPermType::AdjustmentCreate.0,)).unwrap();
    assert_eq!(log[0].log_text, "Smith, John, $15.00");
    // A double click on it in the ledger opens it again; Delete takes it away.
    h.run_steps(4);
    let row = main(&mut h).account.as_ref().unwrap().data.rows.iter().position(|r| r.adj_num == adj.adj_num).expect("in the ledger");
    let _ = row;
    main(&mut h).edit_adjustment(adj.adj_num, 15).unwrap();
    h.run_steps(3);
    assert_eq!(main(&mut h).adjust.as_ref().unwrap().input.amount, "15.00");
    click(&mut h, "Delete");
    assert!(main(&mut h).adjust.is_none());
    assert!(main(&mut h).session.db.select_one::<cd_model::Adjustment>(adj.adj_num).unwrap().is_none(), "deleted");
}

#[test]
fn account_payment_window() {
    let mut h = started("cd-test-payment");
    main(&mut h).select_patient_num(20).unwrap();
    click(&mut h, "Account");
    h.run_steps(4);
    assert!(main(&mut h).account.is_some());
    main(&mut h).account.as_mut().unwrap().selected.clear();
    click(&mut h, "Payment");
    assert!(h.query_by_label("Please enter an amount: ").is_some(), "the amount box opens");
    main(&mut h).pay_amount.as_mut().unwrap().amount = "25".into();
    click(&mut h, "OK");
    h.run_steps(4);
    let pay_num = {
        let w = main(&mut h).payment.as_ref().expect("the Payment window opens");
        assert_eq!(w.form.splits.iter().map(|s| s.split_amt).sum::<f64>(), 25.0, "auto split for the whole amount");
        w.form.payment.pay_num
    };
    assert!(h.query_by_label("Outstanding Charges").is_some());
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).payment.is_none(), "saved and closed");
    let s = &mut main(&mut h).session;
    let p = s.db.select_one::<cd_model::Payment>(pay_num).unwrap().expect("saved");
    assert_eq!(p.pay_amt, 25.0);
    let splits = s.db.select::<cd_model::PaySplit>("WHERE PayNum = ?", (pay_num,)).unwrap();
    assert_eq!(splits.iter().map(|x| x.split_amt).sum::<f64>(), 25.0);
    let log = s.db.select::<cd_model::SecurityLog>("WHERE PermType = ? AND PatNum = 20 ORDER BY SecurityLogNum DESC LIMIT 1", (cd_model::EnumPermType::PaymentCreate.0,)).unwrap();
    assert!(log[0].log_text.starts_with("Payment created for Zarren, Amy with payment type '"), "{}", log[0].log_text);
    // Open it again and delete it.
    main(&mut h).edit_payment(pay_num, 20).unwrap();
    h.run_steps(3);
    h.query_all_by_label("Delete").next().unwrap().click();
    h.run_steps(4);
    assert!(h.query_by_label("This will delete the entire payment and all splits.").is_some());
    click(&mut h, "OK");
    assert!(main(&mut h).payment.is_none());
    assert!(main(&mut h).session.db.select_one::<cd_model::Payment>(pay_num).unwrap().is_none(), "deleted");
    assert!(main(&mut h).session.db.select::<cd_model::PaySplit>("WHERE PayNum = ?", (pay_num,)).unwrap().is_empty());
}

#[test]
fn drag_an_appointment_an_hour_later() {
    let mut h = started("cd-test-drag");
    show_demo_day(&mut h);
    let apt = {
        let s = &mut main(&mut h).session;
        s.db.execute("DELETE FROM appointment WHERE ProcDescript = 'Drag test'", ()).unwrap();
        let mut a = s.db.select_one::<cd_model::Appointment>(39).unwrap().unwrap();
        a.apt_date_time = a.apt_date_time.date().and_hms_opt(14, 0, 0).unwrap();
        a.op = 3;
        a.proc_descript = "Drag test".into();
        s.db.insert(&mut a).unwrap();
        a
    };
    main(&mut h).after_change().unwrap();
    h.run_steps(4);
    let (rect, step) = {
        let m = main(&mut h);
        let day = m.schedule.day.as_ref().unwrap();
        let i = day.blocks.iter().position(|b| b.apt_num == apt.apt_num).expect("on the book");
        (m.schedule.drawn[i].0, 16.0 * (60 / day.increment) as f32 * day.rows_per_incr as f32)
    };
    let from = rect.center();
    let to = from + egui::vec2(0.0, step);
    h.hover_at(from);
    h.run_steps(2);
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.run_steps(2);
    for k in 1..=6 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 6.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(4);
    assert!(h.query_by_label("Move Appointment?").is_some(), "24.3 asks first");
    click(&mut h, "Yes");
    while h.query_by_label("Change provider?").is_some() || h.query_by_label("Reset Confirmation Status?").is_some() {
        click(&mut h, "Yes");
    }
    let s = &mut main(&mut h).session;
    let after = s.db.select_one::<cd_model::Appointment>(apt.apt_num).unwrap().unwrap();
    assert_eq!(after.apt_date_time, apt.apt_date_time + chrono::TimeDelta::hours(1), "an hour later");
    let log = s.db.select::<cd_model::SecurityLog>("WHERE FKey = ? AND PermType = ? ORDER BY SecurityLogNum DESC LIMIT 1", (apt.apt_num, cd_model::EnumPermType::AppointmentMove.0)).unwrap();
    assert_eq!(log[0].log_text, "Drag test from 1/13/2026 2:00:00 PM, to 1/13/2026 3:00:00 PM");
    s.db.execute("DELETE FROM appointment WHERE AptNum = ?", (apt.apt_num,)).unwrap();
}

#[test]
fn pinboard_copy_and_drop() {
    let mut h = started("cd-test-pinboard");
    show_demo_day(&mut h);
    let apt = {
        let s = &mut main(&mut h).session;
        s.db.execute("DELETE FROM appointment WHERE ProcDescript = 'Pin test'", ()).unwrap();
        let mut a = s.db.select_one::<cd_model::Appointment>(39).unwrap().unwrap();
        a.apt_date_time = a.apt_date_time.date().and_hms_opt(10, 0, 0).unwrap();
        a.op = 3;
        a.proc_descript = "Pin test".into();
        s.db.insert(&mut a).unwrap();
        a
    };
    main(&mut h).after_change().unwrap();
    h.run_steps(4);
    let rect = {
        let m = main(&mut h);
        let i = m.schedule.day.as_ref().unwrap().blocks.iter().position(|b| b.apt_num == apt.apt_num).expect("on the book");
        m.schedule.drawn[i].0
    };
    // Right-click it, Copy to Pinboard.
    let at = egui::pos2(rect.center().x, rect.top() + 4.0);
    h.hover_at(at);
    h.run_steps(2);
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
    h.run_steps(4);
    assert_eq!(main(&mut h).schedule.selected_apt, apt.apt_num, "the right-click selects it");
    assert!(h.query_by_label("Patient Appointments").is_some(), "the menu is open");
    click(&mut h, "Copy to Pinboard");
    assert_eq!(main(&mut h).schedule.pinboard.iter().map(|p| p.apt_num).collect::<Vec<_>>(), vec![apt.apt_num], "on the pinboard");
    // Drag it from the pinboard to an hour later in the same column.
    let from = h.get_by_label("Pin test").rect().center();
    let to = egui::pos2(rect.left() + 4.0, rect.top() + 16.0 * 6.0 + 2.0);
    h.hover_at(from);
    h.run_steps(2);
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.run_steps(2);
    for k in 1..=10 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 10.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(4);
    while h.query_by_label("Change provider?").is_some() || h.query_by_label("Change length for new provider?").is_some() {
        click(&mut h, "No");
    }
    assert!(main(&mut h).schedule.pinboard.is_empty(), "off the pinboard once placed");
    let s = &mut main(&mut h).session;
    let after = s.db.select_one::<cd_model::Appointment>(apt.apt_num).unwrap().unwrap();
    assert_eq!((after.op, after.apt_date_time), (3, apt.apt_date_time + chrono::TimeDelta::hours(1)));
    let log = s.db.select::<cd_model::SecurityLog>("WHERE FKey = ? AND PermType = ? ORDER BY SecurityLogNum DESC LIMIT 1", (apt.apt_num, cd_model::EnumPermType::AppointmentMove.0)).unwrap();
    assert_eq!(log[0].log_text, "Pin test, from 1/13/2026 10:00:00 AM, to 1/13/2026 11:00:00 AM");
    s.db.execute("DELETE FROM appointment WHERE AptNum = ?", (apt.apt_num,)).unwrap();
}

#[test]
fn make_appt_goes_to_the_pinboard() {
    let mut h = started("cd-test-makeappt");
    show_demo_day(&mut h);
    // Anna Allowed (12) has nothing outstanding, so Make Appt goes straight to a new appointment.
    main(&mut h).select_patient_num(12).unwrap();
    click(&mut h, "Appts");
    h.run_steps(3);
    click(&mut h, "Make Appt");
    let form = main(&mut h).appt_edit.as_ref().expect("Edit Appointment opens");
    assert_eq!(form.edit.appt.apt_status, cd_model::ApptStatus::UnschedList, "no time yet");
    assert!(main(&mut h).pin_next_saved);
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(5);
    assert!(main(&mut h).appt_edit.is_none(), "saved");
    let item = main(&mut h).schedule.pinboard.last().cloned().expect("on the pinboard");
    assert_eq!(item.pat_num, 12);
    let a = main(&mut h).session.db.select_one::<cd_model::Appointment>(item.apt_num).unwrap().expect("saved");
    assert_eq!((a.apt_status, a.op), (cd_model::ApptStatus::UnschedList, 0));
    // Clear takes a brand new appointment that never got a time away again.
    let n = main(&mut h).schedule.pinboard.len();
    main(&mut h).schedule.pin_selected = Some(n - 1);
    click(&mut h, "Clear");
    assert!(main(&mut h).session.db.select_one::<cd_model::Appointment>(item.apt_num).unwrap().is_none(), "deleted");
}

#[test]
fn payment_manual_split() {
    let mut h = started("cd-test-paysplit");
    main(&mut h).select_patient_num(20).unwrap();
    click(&mut h, "Account");
    h.run_steps(4);
    main(&mut h).account.as_mut().unwrap().selected.clear();
    click(&mut h, "Payment");
    main(&mut h).pay_amount.as_mut().unwrap().amount = "25".into();
    click(&mut h, "OK");
    h.run_steps(3);
    click(&mut h, "Delete All");
    assert!(main(&mut h).payment.as_ref().unwrap().form.splits.is_empty());
    click(&mut h, "Add Manual");
    assert!(h.query_by_label("Edit Payment Split").is_some(), "the Pay Split window opens");
    main(&mut h).payment.as_mut().unwrap().split.as_mut().unwrap().0.amount = "25".into();
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    let pay_num = {
        let w = main(&mut h).payment.as_ref().unwrap();
        assert!(w.split.is_none(), "split saved");
        assert_eq!(w.form.splits.iter().map(|s| s.split_amt).collect::<Vec<_>>(), vec![25.0]);
        w.form.payment.pay_num
    };
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).payment.is_none(), "payment saved");
    let s = &mut main(&mut h).session;
    let splits = s.db.select::<cd_model::PaySplit>("WHERE PayNum = ?", (pay_num,)).unwrap();
    assert_eq!(splits.len(), 1);
    assert_eq!((splits[0].split_amt, splits[0].proc_num, splits[0].pat_num), (25.0, 0, 20));
    let log = s.db.select::<cd_model::SecurityLog>("WHERE PatNum = 20 AND LogText LIKE 'Paysplit created%' ORDER BY SecurityLogNum DESC LIMIT 1", ()).unwrap();
    assert!(log[0].log_text.ends_with(", amount 25.00"), "{}", log[0].log_text);
    s.db.execute("DELETE FROM paysplit WHERE PayNum = ?", (pay_num,)).unwrap();
    s.db.execute("DELETE FROM payment WHERE PayNum = ?", (pay_num,)).unwrap();
}

#[test]
fn chart_enter_a_typed_code() {
    let mut h = started("cd-test-chartentry");
    {
        let s = &mut main(&mut h).session;
        let old = s.db.select::<cd_model::Procedure>("WHERE PatNum = 9005 AND CodeNum = (SELECT CodeNum FROM procedurecode WHERE ProcCode = 'T6531') AND ToothNum = '3' AND ProcStatus = 1", ()).unwrap();
        for p in old {
            s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (p.proc_num,)).unwrap();
            s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (p.proc_num,)).unwrap();
            s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (p.proc_num,)).unwrap();
        }
    }
    let plans_before: Vec<i64> = main(&mut h).session.db.select::<cd_model::TreatPlan>("WHERE PatNum = 9005", ()).unwrap().iter().map(|t| t.treat_plan_num).collect();
    main(&mut h).select_patient_num(9005).unwrap();
    click(&mut h, "Chart");
    h.run_steps(4);
    assert!(h.query_by_label("Enter Treatment").is_some());
    let before = main(&mut h).chart.as_ref().unwrap().lines.len();
    {
        let c = main(&mut h).chart.as_mut().unwrap();
        c.entry.teeth = vec!["3".into()];
        c.entry.code = "T6531".into();
    }
    h.query_all_by_label("OK").last().unwrap().click();
    h.run_steps(4);
    let c = main(&mut h).chart.as_ref().unwrap();
    assert_eq!(c.entry.error, None);
    assert!(c.entry.teeth.is_empty() && c.entry.code.is_empty(), "the panel clears");
    assert_eq!(c.lines.len(), before + 1, "the new procedure shows");
    let s = &mut main(&mut h).session;
    let p = s.db.select::<cd_model::Procedure>("WHERE PatNum = 9005 AND CodeNum = (SELECT CodeNum FROM procedurecode WHERE ProcCode = 'T6531') AND ToothNum = '3' AND ProcStatus = 1", ()).unwrap();
    assert_eq!(p.len(), 1);
    assert!(!s.db.select::<cd_model::ClaimProc>("WHERE ProcNum = ?", (p[0].proc_num,)).unwrap().is_empty(), "estimates made");
    s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (p[0].proc_num,)).unwrap();
    s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (p[0].proc_num,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (p[0].proc_num,)).unwrap();
    for t in s.db.select::<cd_model::TreatPlan>("WHERE PatNum = 9005", ()).unwrap() {
        if !plans_before.contains(&t.treat_plan_num) {
            s.db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (t.treat_plan_num,)).unwrap();
        }
    }
}

#[test]
fn edit_procedure_window_saves_and_deletes() {
    let mut h = started("cd-test-procedit");
    let plans_before: Vec<i64> = main(&mut h).session.db.select::<cd_model::TreatPlan>("WHERE PatNum = 9004", ()).unwrap().iter().map(|t| t.treat_plan_num).collect();
    main(&mut h).select_patient_num(9004).unwrap();
    let tx = cd_core::chart_entry::EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: cd_model::ProcStat::TP, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: vec!["14".into()], surf: String::new() };
    let n = main(&mut h).session.enter_typed_code(9004, "T6531", &tx).unwrap().added[0];
    main(&mut h).edit_procedure(n).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Edit Procedure").is_some(), "the window opens");
    {
        let w = main(&mut h).proc_edit.as_mut().unwrap();
        w.fields.fee = "777.00".into();
        w.fields.prosth = 1;
    }
    h.run_steps(6);
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).proc_edit.is_none(), "saved and closed");
    let fee = main(&mut h).session.db.select_one::<cd_model::Procedure>(n).unwrap().unwrap().proc_fee;
    assert_eq!(fee, 777.0);
    main(&mut h).edit_procedure(n).unwrap();
    h.run_steps(8);
    h.query_all_by_label("Delete").last().unwrap().click();
    h.run_steps(3);
    assert!(h.query_by_label("Delete Procedure?").is_some());
    h.query_all_by_label("OK").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).proc_edit.is_none(), "deleted and closed");
    let s = &mut main(&mut h).session;
    assert_eq!(s.db.select_one::<cd_model::Procedure>(n).unwrap().unwrap().proc_status, cd_model::ProcStat::D);
    assert!(s.db.select::<cd_model::ClaimProc>("WHERE ProcNum = ?", (n,)).unwrap().is_empty());
    s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procnote WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (n,)).unwrap();
    for t in s.db.select::<cd_model::TreatPlan>("WHERE PatNum = 9004", ()).unwrap() {
        if !plans_before.contains(&t.treat_plan_num) {
            s.db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (t.treat_plan_num,)).unwrap();
        }
    }
}

#[test]
fn chart_code_without_tooth_opens_edit_procedure() {
    let mut h = started("cd-test-chartwindow");
    let live = |h: &mut Ui| main(h).session.db.select::<cd_model::Procedure>("WHERE PatNum = 9003 AND ProcStatus != 6 AND CodeNum = (SELECT CodeNum FROM procedurecode WHERE ProcCode = 'T6531')", ()).unwrap();
    let plans_before: Vec<i64> = main(&mut h).session.db.select::<cd_model::TreatPlan>("WHERE PatNum = 9003", ()).unwrap().iter().map(|t| t.treat_plan_num).collect();
    let before = live(&mut h).len();
    main(&mut h).select_patient_num(9003).unwrap();
    click(&mut h, "Chart");
    h.run_steps(4);
    // Typed with no tooth: the window opens for the new procedure.
    main(&mut h).chart.as_mut().unwrap().entry.code = "T6531".into();
    h.query_all_by_label("OK").last().unwrap().click();
    h.run_steps(8);
    assert!(main(&mut h).proc_edit.as_ref().is_some_and(|w| w.view.is_new), "Edit Procedure opens for the new one");
    {
        let w = main(&mut h).proc_edit.as_mut().unwrap();
        w.fields.tooth = "3".into();
        w.fields.prosth = 1;
    }
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).proc_edit.is_none());
    let now = live(&mut h);
    assert_eq!(now.len(), before + 1);
    let n = now.iter().map(|p| p.proc_num).max().unwrap();
    let p = now.iter().find(|p| p.proc_num == n).unwrap().clone();
    assert_eq!((p.tooth_num.as_str(), p.proc_status), ("3", cd_model::ProcStat::TP));
    assert_eq!(main(&mut h).session.db.select::<cd_model::TreatPlanAttach>("WHERE ProcNum = ?", (n,)).unwrap().len(), 1, "on the active plan");
    // Again, cancelled: nothing stays.
    main(&mut h).chart.as_mut().unwrap().entry.code = "T6531".into();
    h.query_all_by_label("OK").last().unwrap().click();
    h.run_steps(8);
    assert!(main(&mut h).proc_edit.is_some());
    h.query_all_by_label("Cancel").last().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).proc_edit.is_none());
    assert_eq!(live(&mut h).len(), before + 1, "the cancelled one is deleted");
    let s = &mut main(&mut h).session;
    for p in s.db.select::<cd_model::Procedure>("WHERE PatNum = 9003 AND ProcNum >= ?", (n,)).unwrap() {
        s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (p.proc_num,)).unwrap();
        s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (p.proc_num,)).unwrap();
        s.db.execute("DELETE FROM procnote WHERE ProcNum = ?", (p.proc_num,)).unwrap();
        s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (p.proc_num,)).unwrap();
    }
    for t in s.db.select::<cd_model::TreatPlan>("WHERE PatNum = 9003", ()).unwrap() {
        if !plans_before.contains(&t.treat_plan_num) {
            s.db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (t.treat_plan_num,)).unwrap();
        }
    }
}

#[test]
fn chart_procedure_button() {
    let mut h = started("cd-test-procbutton");
    let ext = |h: &mut Ui| main(h).session.db.select::<cd_model::Procedure>("WHERE PatNum = 9002 AND ProcStatus = 1 AND ToothNum = '30' AND CodeNum = (SELECT CodeNum FROM procedurecode WHERE ProcCode = 'T6357')", ()).unwrap();
    for p in ext(&mut h) {
        let s = &mut main(&mut h).session;
        s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (p.proc_num,)).unwrap();
        s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (p.proc_num,)).unwrap();
        s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (p.proc_num,)).unwrap();
    }
    main(&mut h).select_patient_num(9002).unwrap();
    click(&mut h, "Chart");
    h.run_steps(4);
    assert!(h.query_by_label("Extraction").is_some(), "the General buttons show");
    main(&mut h).chart.as_mut().unwrap().entry.teeth = vec!["30".into()];
    h.get_by_label("Extraction").click();
    h.run_steps(6);
    let c = main(&mut h).chart.as_ref().unwrap();
    assert_eq!(c.entry.error, None);
    assert!(c.button_run.is_none() && c.entry.teeth.is_empty(), "the click finished and the panel cleared");
    let made = ext(&mut h);
    assert_eq!(made.len(), 1, "an extraction on tooth 30 is planned");
    let s = &mut main(&mut h).session;
    s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (made[0].proc_num,)).unwrap();
    s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (made[0].proc_num,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (made[0].proc_num,)).unwrap();
}

#[test]
fn chart_right_click_delete() {
    let mut h = started("cd-test-chartdelete");
    main(&mut h).select_patient_num(8).unwrap();
    let tx = cd_core::chart_entry::EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: cd_model::ProcStat::TP, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: vec![], surf: String::new() };
    let n = main(&mut h).session.enter_typed_code(8, "T1665", &tx).unwrap().added[0];
    click(&mut h, "Chart");
    h.run_steps(6);
    let i = chart(&mut h).rows.iter().position(|r| r.proc_num == n).expect("the new procedure shows");
    chart(&mut h).selected = Some(i);
    chart(&mut h).confirm_delete = true; // as the right-click menu's Delete does
    h.run_steps(3);
    assert!(h.query_by_label("Delete Selected Item(s)?").is_some());
    h.query_all_by_label("OK").last().unwrap().click();
    h.run_steps(4);
    assert!(!chart(&mut h).rows.iter().any(|r| r.proc_num == n), "gone from the grid");
    let s = &mut main(&mut h).session;
    assert_eq!(s.db.select_one::<cd_model::Procedure>(n).unwrap().unwrap().proc_status, cd_model::ProcStat::D);
    s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (n,)).unwrap();
}

#[test]
fn chart_right_click_set_ec() {
    let mut h = started("cd-test-chartstatus");
    main(&mut h).select_patient_num(8).unwrap();
    let tx = cd_core::chart_entry::EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: cd_model::ProcStat::TP, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: vec![], surf: String::new() };
    let n = main(&mut h).session.enter_typed_code(8, "T1698", &tx).unwrap().added[0];
    click(&mut h, "Chart");
    h.run_steps(6);
    let i = chart(&mut h).rows.iter().position(|r| r.proc_num == n).expect("the new procedure shows");
    chart(&mut h).selected = Some(i);
    chart(&mut h).status_run = Some((cd_model::ProcStat::EC, vec![], vec![], None)); // as the right-click menu's Set EC does
    h.run_steps(4);
    let r = chart(&mut h).rows.iter().find(|r| r.proc_num == n).cloned().unwrap();
    assert_eq!(r.proc_status, Some(cd_model::ProcStat::EC));
    let s = &mut main(&mut h).session;
    s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procnote WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (n,)).unwrap();
}

#[test]
fn chart_group_note() {
    let mut h = started("cd-test-groupnote");
    main(&mut h).select_patient_num(9).unwrap();
    click(&mut h, "Chart");
    h.run_steps(4);
    chart(&mut h).group_request = Some(vec![52, 51]); // as the right-click menu's Group Note does
    h.run_steps(4);
    assert!(main(&mut h).group_note.as_ref().is_some_and(|w| w.view.is_new), "the group note window opens");
    let g = main(&mut h).group_note.as_ref().unwrap().view.group.proc_num;
    main(&mut h).group_note.as_mut().unwrap().note = "Both done today.".into();
    h.run_steps(6);
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).group_note.is_none(), "saved and closed");
    assert!(chart(&mut h).rows.iter().any(|r| r.proc_num == g && r.note == "Both done today."), "the group note shows with its note");
    let s = &mut main(&mut h).session;
    // Put the procedures' own notes back as they were (aggregating group notes clears them) and remove the group.
    s.db.execute("DELETE FROM procnote WHERE ProcNum IN (51, 52) AND Note = '' AND EntryDateTime >= CURDATE()", ()).unwrap();
    s.db.execute("DELETE FROM procnote WHERE ProcNum = ?", (g,)).unwrap();
    s.db.execute("DELETE FROM procgroupitem WHERE GroupNum = ?", (g,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (g,)).unwrap();
}

#[test]
fn edit_procedure_add_adjustment_opens_the_adjustment_window() {
    let mut h = started("cd-test-procadj");
    main(&mut h).select_patient_num(22).unwrap();
    main(&mut h).edit_procedure(115).unwrap();
    h.run_steps(8);
    assert!(main(&mut h).proc_edit.is_some(), "Edit Procedure opens for the completed exam");
    h.get_by_label("Add Adjustment").click();
    h.run_steps(4);
    let adj = main(&mut h).adjust.as_ref().map(|f| f.view.adj.proc_num);
    assert_eq!(adj, Some(115), "the adjustment window opens attached to the procedure");
    main(&mut h).adjust = None; // as Cancel does
    h.run_steps(4);
    assert!(main(&mut h).proc_edit.as_ref().is_some_and(|w| !w.reload_adjustments), "back in Edit Procedure, adjustments filled again");
}

#[test]
fn edit_procedure_change_code() {
    let mut h = started("cd-test-changecode");
    let plans_before: Vec<i64> = main(&mut h).session.db.select::<cd_model::TreatPlan>("WHERE PatNum = 9004", ()).unwrap().iter().map(|t| t.treat_plan_num).collect();
    main(&mut h).select_patient_num(9004).unwrap();
    let tx = cd_core::chart_entry::EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: cd_model::ProcStat::TP, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: vec![], surf: String::new() };
    let n = main(&mut h).session.enter_typed_code(9004, "T1356", &tx).unwrap().added[0];
    main(&mut h).edit_procedure(n).unwrap();
    h.run_steps(8);
    h.get_by_label("Change").click();
    h.run_steps(6);
    let i = main(&mut h).proc_edit.as_ref().unwrap().picker.as_ref().expect("the code picker opens").1.iter().position(|r| r.proc_code == "T1665").unwrap();
    main(&mut h).proc_edit.as_mut().unwrap().picker.as_mut().unwrap().2 = Some(i);
    h.run_steps(2);
    h.query_all_by_label("OK").last().unwrap().click();
    h.run_steps(6);
    assert_eq!(main(&mut h).proc_edit.as_ref().unwrap().view.code.proc_code, "T1665");
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).proc_edit.is_none(), "saved");
    let s = &mut main(&mut h).session;
    let code = s.db.select_one::<cd_model::Procedure>(n).unwrap().unwrap().code_num;
    assert_eq!(s.db.select_one::<cd_model::ProcedureCode>(code).unwrap().unwrap().proc_code, "T1665");
    s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procnote WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (n,)).unwrap();
    for t in s.db.select::<cd_model::TreatPlan>("WHERE PatNum = 9004", ()).unwrap() {
        if !plans_before.contains(&t.treat_plan_num) {
            s.db.execute("DELETE FROM treatplan WHERE TreatPlanNum = ?", (t.treat_plan_num,)).unwrap();
        }
    }
}

#[test]
fn account_new_claim_and_save() {
    let mut h = started("cd-test-newclaim");
    let tx = cd_core::chart_entry::EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: cd_model::ProcStat::TP, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: vec![], surf: String::new() };
    let n = main(&mut h).session.enter_typed_code(9003, "T1665", &tx).unwrap().added[0];
    {
        let s = &mut main(&mut h).session;
        s.db.execute("UPDATE procedurelog SET ProcStatus = 2, DateComplete = CURDATE() WHERE ProcNum = ?", (n,)).unwrap();
    }
    main(&mut h).select_patient_num(9003).unwrap();
    click(&mut h, "Account");
    h.run_steps(4);
    let i = main(&mut h).account.as_ref().unwrap().data.rows.iter().position(|r| r.proc_num == n).expect("the procedure is in the ledger");
    main(&mut h).account.as_mut().unwrap().selected = vec![i];
    click(&mut h, "New Claim");
    h.run_steps(6);
    let claim_num = main(&mut h).claim.as_ref().expect("Edit Claim opens").view.claim.claim_num;
    assert!(main(&mut h).claim.as_ref().unwrap().view.is_new);
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).claim.is_none(), "saved");
    let s = &mut main(&mut h).session;
    let c = s.db.select_one::<cd_model::Claim>(claim_num).unwrap().unwrap();
    // This patient's primary plan is capitation, so the claim is a capitation claim.
    assert_eq!((c.claim_status.as_str(), c.claim_type.as_str()), ("W", "Cap"));
    let log = s.db.select::<cd_model::SecurityLog>("WHERE FKey = ? AND LogText LIKE 'New claim created%'", (claim_num,)).unwrap();
    assert_eq!(log.len(), 1, "one entry, from Save");
    // Remove the claims made (and the procedure).
    let claims: Vec<i64> = s.db.select::<cd_model::ClaimProc>("WHERE ProcNum = ? AND ClaimNum != 0", (n,)).unwrap().iter().map(|c| c.claim_num).collect();
    for k in claims {
        s.db.execute("DELETE FROM claim WHERE ClaimNum = ?", (k,)).unwrap();
        s.db.execute("DELETE FROM claimsnapshot WHERE ClaimProcNum IN (SELECT ClaimProcNum FROM claimproc WHERE ClaimNum = ?)", (k,)).unwrap();
    }
    s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (n,)).unwrap();
}

#[test]
fn claim_receive_by_procedure() {
    let mut h = started("cd-test-claimpay");
    let tx = cd_core::chart_entry::EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: cd_model::ProcStat::TP, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: vec![], surf: String::new() };
    let n = main(&mut h).session.enter_typed_code(9004, "T1698", &tx).unwrap().added[0];
    main(&mut h).session.db.execute("UPDATE procedurelog SET ProcStatus = 2, DateComplete = CURDATE() WHERE ProcNum = ?", (n,)).unwrap();
    let (made, _) = main(&mut h).session.claims_create(9004, &[n], false).unwrap();
    main(&mut h).select_patient_num(9004).unwrap();
    main(&mut h).edit_claim(made[0]).unwrap();
    h.run_steps(8);
    h.get_by_label("By Procedure").click();
    h.run_steps(6);
    assert!(main(&mut h).claim.as_ref().unwrap().pay.is_some(), "the payment window opens");
    main(&mut h).claim.as_mut().unwrap().pay.as_mut().unwrap().0[0].ins_pay = "12.50".into();
    h.run_steps(2);
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    {
        let w = main(&mut h).claim.as_ref().unwrap();
        assert!(w.pay.is_none() && w.payment_entered && w.fields.status == "R", "{:?}", w.error);
    }
    // Finalize Payment, This Claim Only: the check window, then the batch window.
    h.get_by_label("Finalize Payment - This Claim Only").click();
    h.run_steps(6);
    assert!(main(&mut h).claim.as_ref().unwrap().check.is_some(), "{:?}", main(&mut h).claim.as_ref().unwrap().error);
    main(&mut h).claim.as_mut().unwrap().check.as_mut().unwrap().1.check_num = "T123".into();
    h.run_steps(4);
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).claim.as_ref().unwrap().check.as_ref().is_some_and(|c| c.2), "the batch window shows: {:?}", main(&mut h).claim.as_ref().unwrap().error);
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    if main(&mut h).claim.as_ref().is_some_and(|w| w.secondary_prompt) {
        h.get_by_label("Do nothing").click();
        h.run_steps(4);
    }
    assert!(main(&mut h).claim.is_none(), "finalized and closed");
    let s = &mut main(&mut h).session;
    let c = s.db.select_one::<cd_model::Claim>(made[0]).unwrap().unwrap();
    assert_eq!(c.claim_status, "R");
    let cp = s.db.select::<cd_model::ClaimProc>("WHERE ClaimNum = ? AND ProcNum = ?", (made[0], n)).unwrap();
    assert_eq!((cp[0].status, cp[0].ins_pay_amt), (cd_model::ClaimProcStatus::Received, 12.5));
    assert!(cp[0].claim_payment_num != 0, "attached to the check");
    let check = s.db.select_one::<cd_model::ClaimPayment>(cp[0].claim_payment_num).unwrap().unwrap();
    assert_eq!((check.check_num.as_str(), check.check_amt, check.is_partial), ("T123", 12.5, false));
    s.db.execute("DELETE FROM claimpayment WHERE ClaimPaymentNum = ?", (check.claim_payment_num,)).unwrap();
    for k in &made {
        s.db.execute("DELETE FROM claim WHERE ClaimNum = ?", (*k,)).unwrap();
        s.db.execute("DELETE FROM claimtracking WHERE ClaimNum = ?", (*k,)).unwrap();
    }
    s.db.execute("DELETE FROM claimsnapshot WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (n,)).unwrap();
}

#[test]
fn claim_receive_by_total() {
    // claim_pay_more_test turns ClaimPayByTotalSplitsAuto off while it runs; take turns.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = started("cd-test-claimtotal");
    let tx = cd_core::chart_entry::EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: cd_model::ProcStat::TP, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: vec![], surf: String::new() };
    let n = main(&mut h).session.enter_typed_code(9001, "T1698", &tx).unwrap().added[0];
    main(&mut h).session.db.execute("UPDATE procedurelog SET ProcStatus = 2, DateComplete = CURDATE() WHERE ProcNum = ?", (n,)).unwrap();
    let (made, _) = main(&mut h).session.claims_create(9001, &[n], false).unwrap();
    main(&mut h).select_patient_num(9001).unwrap();
    main(&mut h).edit_claim(made[0]).unwrap();
    h.run_steps(8);
    h.get_by_label("By Total").click();
    h.run_steps(4);
    h.get_by_role(Role::TextInput).type_text("33.25");
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(6);
    {
        let w = main(&mut h).claim.as_ref().unwrap();
        assert!(w.pay_total && w.pay.as_ref().is_some_and(|p| p.0[0].ins_pay == "33.25"), "the payment window opens with the amount: {:?}", w.error);
    }
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    if main(&mut h).claim.as_ref().unwrap().pay_question.is_some() {
        h.get_by_label("OK").click();
        h.run_steps(6);
    }
    {
        let w = main(&mut h).claim.as_ref().unwrap();
        assert!(w.pay.is_none() && w.payment_entered && w.fields.status == "R" && !w.mark_all_question, "{:?}", w.error);
    }
    // Supplemental on the received line: cancelled once (its line goes away), then saved.
    main(&mut h).claim.as_mut().unwrap().picked = vec![0];
    h.get_by_label("Supplemental").click();
    h.run_steps(6);
    assert!(main(&mut h).claim.as_ref().unwrap().pay_supp, "{:?}", main(&mut h).claim.as_ref().unwrap().error);
    h.query_all_by_label("Cancel").next().unwrap().click();
    h.run_steps(6);
    assert_eq!(main(&mut h).session.db.select::<cd_model::ClaimProc>("WHERE ClaimNum = ?", (made[0],)).unwrap().len(), 1, "cancel removes the new line");
    main(&mut h).claim.as_mut().unwrap().picked = vec![0];
    h.get_by_label("Supplemental").click();
    h.run_steps(6);
    main(&mut h).claim.as_mut().unwrap().pay.as_mut().unwrap().0[0].ins_pay = "4.75".into();
    h.run_steps(2);
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    if main(&mut h).claim.as_ref().unwrap().pay_question.is_some() {
        h.get_by_label("OK").click();
        h.run_steps(6);
    }
    assert!(main(&mut h).claim.as_ref().unwrap().pay.is_none(), "{:?}", main(&mut h).claim.as_ref().unwrap().error);
    let s = &mut main(&mut h).session;
    let supp = s.db.select::<cd_model::ClaimProc>("WHERE ClaimNum = ? AND Status = ?", (made[0], cd_model::ClaimProcStatus::Supplemental.0)).unwrap();
    assert_eq!((supp.len(), supp[0].ins_pay_amt, supp[0].fee_billed), (1, 4.75, 0.0));
    let cp = s.db.select::<cd_model::ClaimProc>("WHERE ClaimNum = ? AND ProcNum = ? AND Status = ?", (made[0], n, cd_model::ClaimProcStatus::Received.0)).unwrap();
    assert_eq!((cp[0].status, cp[0].ins_pay_amt), (cd_model::ClaimProcStatus::Received, 33.25));
    for k in &made {
        s.db.execute("DELETE FROM claim WHERE ClaimNum = ?", (*k,)).unwrap();
        s.db.execute("DELETE FROM claimtracking WHERE ClaimNum = ?", (*k,)).unwrap();
    }
    s.db.execute("DELETE FROM claimsnapshot WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (n,)).unwrap();
}

#[test]
fn claim_split() {
    let mut h = started("cd-test-claimsplit");
    let tx = cd_core::chart_entry::EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: cd_model::ProcStat::TP, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth: vec![], surf: String::new() };
    let a = main(&mut h).session.enter_typed_code(9001, "T1698", &tx).unwrap().added[0];
    let b = main(&mut h).session.enter_typed_code(9001, "T1356", &tx).unwrap().added[0];
    main(&mut h).session.db.execute("UPDATE procedurelog SET ProcStatus = 2, DateComplete = CURDATE() WHERE ProcNum IN (?, ?)", (a, b)).unwrap();
    let (made, _) = main(&mut h).session.claims_create(9001, &[a, b], false).unwrap();
    main(&mut h).select_patient_num(9001).unwrap();
    main(&mut h).edit_claim(made[0]).unwrap();
    h.run_steps(8);
    assert_eq!(main(&mut h).claim.as_ref().unwrap().view.claim_procs.len(), 2);
    main(&mut h).claim.as_mut().unwrap().picked = vec![1];
    h.get_by_label("Split Claim").click();
    h.run_steps(6);
    let w = main(&mut h).claim.as_ref().unwrap();
    assert!(w.error.is_none(), "{:?}", w.error);
    assert_eq!(w.view.claim_procs.len(), 1, "one line stays");
    let moved = w.view.claim_procs[0].proc_num;
    let other = if moved == a { b } else { a };
    let s = &mut main(&mut h).session;
    let new_claim = s.db.select::<cd_model::ClaimProc>("WHERE ProcNum = ? AND ClaimNum NOT IN (?, ?) AND ClaimNum != 0", (other, made[0], made.get(1).copied().unwrap_or(0))).unwrap();
    assert_eq!(new_claim.len(), 1, "the other line is on a new claim");
    let n = new_claim[0].claim_num;
    let c = s.db.select_one::<cd_model::Claim>(n).unwrap().unwrap();
    assert_eq!(c.claim_fee, new_claim[0].fee_billed);
    for k in made.iter().chain([n].iter()) {
        s.db.execute("DELETE FROM claim WHERE ClaimNum = ?", (*k,)).unwrap();
        s.db.execute("DELETE FROM claimtracking WHERE ClaimNum = ?", (*k,)).unwrap();
    }
    for p in [a, b] {
        s.db.execute("DELETE FROM claimsnapshot WHERE ProcNum = ?", (p,)).unwrap();
        s.db.execute("DELETE FROM claimproc WHERE ProcNum = ?", (p,)).unwrap();
        s.db.execute("DELETE FROM treatplanattach WHERE ProcNum = ?", (p,)).unwrap();
        s.db.execute("DELETE FROM procedurelog WHERE ProcNum = ?", (p,)).unwrap();
    }
}

#[test]
fn preauthorization_from_treatment_plan() {
    let mut h = started("cd-test-preauth");
    main(&mut h).select_patient_num(9005).unwrap();
    click(&mut h, "Tx Plan");
    h.run_steps(4);
    let picked: Vec<i64> = {
        let v = main(&mut h).treat_plan.as_mut().unwrap();
        let rows: Vec<usize> = v.rows.iter().enumerate().filter(|(_, r)| r.proc_num != 0).map(|(i, _)| i).take(2).collect();
        v.selected_rows = rows.iter().copied().collect();
        rows.iter().map(|i| v.rows[*i].proc_num).collect()
    };
    h.get_by_label("PreAuth").click();
    h.run_steps(6);
    let n = {
        let w = main(&mut h).claim.as_ref().expect("the preauthorization opens");
        assert!(w.view.is_new && w.view.claim.claim_type == "PreAuth");
        assert_eq!(w.view.claim_procs.iter().map(|c| c.proc_num).collect::<Vec<_>>(), picked);
        w.view.claim.claim_num
    };
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).claim.is_none(), "saved");
    click(&mut h, "Tx Plan");
    h.run_steps(4);
    assert!(main(&mut h).treat_plan.as_ref().unwrap().preauths.iter().any(|p| p.0 == n), "listed in the module");
    // Open it again: By Procedure enters the insurance estimate.
    main(&mut h).open_claim_window(n, false).unwrap();
    h.run_steps(6);
    h.get_by_label("By Procedure").click();
    h.run_steps(6);
    main(&mut h).claim.as_mut().unwrap().pay.as_mut().unwrap().0[0].ins_pay = "41.00".into();
    h.run_steps(2);
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    {
        let w = main(&mut h).claim.as_ref().unwrap();
        assert!(w.pay.is_none() && w.fields.status == "R", "{:?}", w.error);
    }
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).claim.is_none(), "{:?}", main(&mut h).claim.as_ref().map(|w| w.error.clone()));
    let s = &mut main(&mut h).session;
    let c = s.db.select_one::<cd_model::Claim>(n).unwrap().unwrap();
    assert_eq!(c.claim_status, "R");
    let line = s.db.select::<cd_model::ClaimProc>("WHERE ClaimNum = ? AND ProcNum = ?", (n, picked[0])).unwrap();
    assert_eq!((line[0].status, line[0].ins_pay_est), (cd_model::ClaimProcStatus::Preauth, 41.0));
    let est = s.db.select::<cd_model::ClaimProc>("WHERE ProcNum = ? AND Status = ?", (picked[0], cd_model::ClaimProcStatus::Estimate.0)).unwrap();
    assert!(est.iter().all(|e| e.ins_est_total_override == 41.0), "the estimate takes the preauth amount");
    for e in est {
        let mut o = e.clone();
        o.ins_est_total_override = -1.0;
        s.db.update(&o, &e).unwrap();
    }
    s.db.execute("DELETE FROM claimproc WHERE ClaimNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM claim WHERE ClaimNum = ?", (n,)).unwrap();
    s.db.execute("DELETE FROM claimtracking WHERE ClaimNum = ?", (n,)).unwrap();
}

#[test]
fn insurance_payment_plan() {
    // Patient 13 is outside the families the claim tests receive payments for (a plan there would make them refuse).
    let mut h = started("cd-test-insplan");
    main(&mut h).select_patient_num(13).unwrap();
    main(&mut h).new_ins_pay_plan(13).unwrap();
    h.run_steps(6);
    assert!(main(&mut h).pay_plan.as_ref().unwrap().view.is_new);
    h.get_by_label("Change").click();
    h.run_steps(4);
    main(&mut h).pay_plan.as_mut().unwrap().picker.as_mut().unwrap().1 = Some(0);
    h.get_by_label("OK").click();
    h.run_steps(4);
    {
        let w = main(&mut h).pay_plan.as_mut().unwrap();
        assert!(w.view.plan.plan_num != 0, "{:?}", w.error);
        w.fields.amount = "600".into();
        w.fields.pay_count = "6".into();
        w.fields.period_payment.clear();
        w.fields.completed_amt = "600".into();
    }
    h.run_steps(2);
    h.get_by_label("Create Schedule").click();
    h.run_steps(6);
    {
        let w = main(&mut h).pay_plan.as_ref().unwrap();
        assert_eq!(w.totals.rows.len(), 6, "{:?}", w.error);
        assert_eq!(w.totals.total_cost, "600.00");
    }
    h.query_all_by_label("Save").next().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).pay_plan.is_none(), "saved");
    let num = {
        let db = &mut main(&mut h).session.db;
        let p = db.select::<cd_model::PayPlan>("WHERE PatNum = 13 AND PlanNum != 0 ORDER BY PayPlanNum DESC", ()).unwrap();
        let p = p.first().expect("the plan is saved").clone();
        let charges = db.select::<cd_model::PayPlanCharge>("WHERE PayPlanNum = ?", (p.pay_plan_num,)).unwrap();
        assert_eq!(charges.len(), 7, "six debits and the expected-payments credit");
        assert!(charges.iter().any(|c| c.charge_type == cd_model::PayPlanChargeType::Credit && c.principal == 600.0));
        p.pay_plan_num
    };
    // Opened again from the Account, then deleted.
    main(&mut h).edit_pay_plan(num).unwrap();
    h.run_steps(6);
    assert_eq!(main(&mut h).pay_plan.as_ref().unwrap().totals.rows.len(), 6);
    // The Appointments module behind has its own Delete; the window's is drawn last.
    h.query_all_by_label("Delete").last().unwrap().click();
    h.run_steps(4);
    assert!(main(&mut h).pay_plan.as_ref().unwrap().confirm.is_some(), "asks first");
    click(&mut h, "OK");
    h.run_steps(6);
    assert!(main(&mut h).pay_plan.is_none(), "{:?}", main(&mut h).pay_plan.as_ref().map(|w| w.error.clone()));
    let db = &mut main(&mut h).session.db;
    assert!(db.select_one::<cd_model::PayPlan>(num).unwrap().is_none());
    assert!(db.select::<cd_model::PayPlanCharge>("WHERE PayPlanNum = ?", (num,)).unwrap().is_empty());
}

#[test]
fn dynamic_payment_plan() {
    // Patient 13 is outside the families the claim tests receive payments for.
    let mut h = started("cd-test-dynplan");
    main(&mut h).select_patient_num(13).unwrap();
    main(&mut h).new_dyn_plan(13).unwrap();
    h.run_steps(6);
    assert!(main(&mut h).dyn_plan.as_ref().unwrap().view.is_new);
    // Attached Production > Add: pick the treatment-planned procedure 45.
    h.query_all_by_label("Add").last().unwrap().click();
    h.run_steps(4);
    {
        let w = main(&mut h).dyn_plan.as_mut().unwrap();
        let (choices, picked) = w.picker.as_mut().expect("the production picker");
        let i = choices.iter().position(|c| c.proc.as_ref().is_some_and(|p| p.proc_num == 45)).expect("procedure 45 offered");
        *picked = vec![i];
    }
    h.get_by_label("OK").click();
    h.run_steps(4);
    {
        let w = main(&mut h).dyn_plan.as_mut().unwrap();
        assert_eq!(w.view.prod.len(), 1, "{:?}", w.error);
        w.fields.period_payment = "50".into();
        w.fields.tp_option = 2;
    }
    h.run_steps(2);
    h.get_by_label("Create Schedule").click();
    h.run_steps(6);
    {
        let w = main(&mut h).dyn_plan.as_ref().unwrap();
        assert!(w.error.is_none(), "{:?}", w.error);
        assert!(!w.totals.rows.is_empty(), "the schedule shows");
    }
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(6);
    assert!(main(&mut h).dyn_plan.is_none(), "saved: {:?}", main(&mut h).dyn_plan.as_ref().map(|w| w.error.clone()));
    let num = {
        let db = &mut main(&mut h).session.db;
        let p = db.select::<cd_model::PayPlan>("WHERE PatNum = 13 AND IsDynamic = 1 ORDER BY PayPlanNum DESC", ()).unwrap();
        let p = p.first().expect("the plan is saved").clone();
        assert_eq!(p.pay_amt, 50.0);
        let links = db.select::<cd_model::PayPlanLink>("WHERE PayPlanNum = ?", (p.pay_plan_num,)).unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].f_key, 45);
        p.pay_plan_num
    };
    // Opened again, then deleted.
    main(&mut h).edit_pay_plan(num).unwrap();
    h.run_steps(6);
    assert!(main(&mut h).dyn_plan.as_ref().is_some_and(|w| !w.view.is_new));
    h.query_all_by_label("Delete").last().unwrap().click();
    h.run_steps(4);
    click(&mut h, "OK");
    h.run_steps(6);
    assert!(main(&mut h).dyn_plan.is_none());
    let db = &mut main(&mut h).session.db;
    assert!(db.select_one::<cd_model::PayPlan>(num).unwrap().is_none());
    assert!(db.select::<cd_model::PayPlanLink>("WHERE PayPlanNum = ?", (num,)).unwrap().is_empty());
}

#[test]
fn tooth_chart_picture() {
    // Renders patient 21's chart to a PNG (in the temp folder) and checks the teeth were drawn.
    let ctx = egui::Context::default();
    let mut h = started("cd-test-toothpic");
    let s = &mut main(&mut h).session;
    let pat: i64 = std::env::var("CD_TOOTH_PAT").ok().and_then(|v| v.parse().ok()).unwrap_or(21);
    let rows = s.prog_notes(pat, &cd_core::prog_notes::ProgShow::default().filters()).unwrap();
    let shown: Vec<_> = rows.iter().filter(|r| cd_core::prog_notes::ProgShow::default().keeps(r, pat)).cloned().collect();
    let st = s.tooth_chart_state(pat, &shown).unwrap();
    let mut pic = None;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        pic = Some(super::tooth_draw::picture(&st, &["3".to_string()], egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 614.0)), ui.ctx()));
    });
    out.textures_delta.clear();
    let img = super::tooth_draw::rasterize(pic.as_ref().unwrap());
    let path = std::env::temp_dir().join("cd_tooth_chart.png");
    img.save(&path).unwrap();
    let bg = img.get_pixel(5, 5);
    let drawn = img.pixels().filter(|p| *p != bg).count();
    assert!(drawn > 50_000, "teeth drawn: {drawn} pixels differ from the background");
}

#[test]
fn batch_insurance() {
    // Manage > Batch Ins > Add: a new check, a sent claim tried (nothing received to attach), closed, then reopened
    // from the list and deleted. Touches no claim lines, so the claim tests running alongside are unaffected.
    let mut h = started("cd-test-batchins");
    main(&mut h).module = super::shell::Module::Manage;
    h.run_steps(4);
    h.get_by_label("Batch Ins").click();
    h.run_steps(4);
    assert!(main(&mut h).batch_ins.is_some());
    h.get_by_label("Add").click();
    h.run_steps(4);
    {
        let b = main(&mut h).batch_ins.as_mut().unwrap();
        let (_, f) = b.check.as_mut().expect("the check window");
        f.amount = "12.34".into();
        f.carrier = "Batch test carrier".into();
        f.check_num = "BT1".into();
    }
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(6);
    let num = {
        let b = main(&mut h).batch_ins.as_ref().unwrap();
        assert!(b.check.is_none(), "saved: {:?}", b.error);
        let w = b.batch.as_ref().expect("the batch window");
        assert!(w.attached.is_empty());
        assert!(w.check.is_partial);
        w.check.claim_payment_num
    };
    // Every claim in the outstanding grid is sent or received; pick a sent one, which has nothing to attach.
    {
        let b = main(&mut h).batch_ins.as_mut().unwrap();
        let w = b.batch.as_mut().unwrap();
        w.carrier.clear();
        let s = &mut main(&mut h).session;
        let out = s.batch_outstanding("").unwrap();
        assert!(out.iter().all(|c| c.status == "S" || c.status == "R"));
        let b = main(&mut h).batch_ins.as_mut().unwrap();
        let w = b.batch.as_mut().unwrap();
        w.outstanding = out;
        w.sel_out = w.outstanding.iter().position(|c| c.status == "S" && c.ins_pay_amt == 0.0).into_iter().collect();
    }
    if !main(&mut h).batch_ins.as_ref().unwrap().batch.as_ref().unwrap().sel_out.is_empty() {
        h.get_by_label("Attach").click();
        h.run_steps(4);
        let b = main(&mut h).batch_ins.as_ref().unwrap();
        assert!(b.batch.as_ref().unwrap().attached.is_empty());
        assert!(b.error.as_deref().is_some_and(|e| e.contains("no valid received payments")), "{:?}", b.error);
    }
    // Close keeps it partial (amounts differ) and returns to the list, which shows it.
    assert!(h.query_by_label("Save").is_none(), "no Save from Batch Insurance");
    h.get_by_label("Close").click();
    h.run_steps(6);
    {
        let b = main(&mut h).batch_ins.as_mut().unwrap();
        assert!(b.batch.is_none(), "{:?}", b.error);
        let i = b.rows.iter().position(|r| r.payment.claim_payment_num == num).expect("the check is listed");
        assert_eq!(b.rows[i].cells[3], "X", "still partial");
        let s = &mut main(&mut h).session;
        let log = s.db.select::<cd_model::SecurityLog>("WHERE LogText = ?", (format!("Claim Payment: {num}"),)).unwrap();
        assert_eq!(log.len(), 1);
    }
    // Reopened (double-click in 24.3) and deleted.
    {
        let b = main(&mut h).batch_ins.as_mut().unwrap();
        let cp = b.rows.iter().find(|r| r.payment.claim_payment_num == num).unwrap().payment.clone();
        let w = super::manage::BatchWin::for_test(cp);
        b.batch = Some(w);
    }
    h.run_steps(4);
    h.get_by_label("Delete").click();
    h.run_steps(4);
    click(&mut h, "OK");
    h.run_steps(6);
    assert!(main(&mut h).batch_ins.as_ref().unwrap().batch.is_none());
    assert!(main(&mut h).session.db.select_one::<cd_model::ClaimPayment>(num).unwrap().is_none());
    h.get_by_label("Close").click();
    h.run_steps(4);
    assert!(main(&mut h).batch_ins.is_none());
}

#[test]
fn deposit_slips() {
    // Manage > Deposits > Add: nothing selected is refused; one payment saved on a new deposit; reopened and deleted
    // (the payment comes off again).
    let mut h = started("cd-test-deposits");
    main(&mut h).module = super::shell::Module::Manage;
    h.run_steps(4);
    h.get_by_label("Deposits").click();
    h.run_steps(4);
    assert!(main(&mut h).deposits.is_some(), "{:?}", main(&mut h).info);
    h.get_by_label("Add").click();
    h.run_steps(4);
    let pay_num = {
        let d = main(&mut h).deposits.as_mut().unwrap();
        let (v, _) = d.edit.as_mut().expect("the deposit window");
        assert!(v.is_new);
        assert!(v.sel_pats.iter().all(|x| *x), "a new deposit starts with every row selected");
        v.sel_pats.iter_mut().for_each(|x| *x = false);
        v.sel_ins.iter_mut().for_each(|x| *x = false);
        v.pats.first().map(|p| p.pay_num)
    };
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(4);
    assert_eq!(main(&mut h).deposits.as_ref().unwrap().error.as_deref(), Some("Please select at least one payment for this deposit first."));
    let Some(pay_num) = pay_num else {
        return; // nothing waiting for a deposit in this database
    };
    {
        let d = main(&mut h).deposits.as_mut().unwrap();
        let (v, f) = d.edit.as_mut().unwrap();
        v.sel_pats[0] = true;
        f.memo = "Test deposit".into();
    }
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(6);
    let num = {
        let m = main(&mut h);
        let d = m.deposits.as_ref().unwrap();
        assert!(d.edit.is_none(), "saved: {:?}", d.error);
        let dep = m.session.db.select::<cd_model::Deposit>("WHERE Memo = 'Test deposit' ORDER BY DepositNum DESC", ()).unwrap();
        let dep = dep.first().expect("the deposit is saved").clone();
        let p = m.session.db.select_one::<cd_model::Payment>(pay_num).unwrap().unwrap();
        assert_eq!(p.deposit_num, dep.deposit_num);
        assert_eq!(dep.amount, p.pay_amt);
        dep.deposit_num
    };
    // Reopened from the list (double-click in 24.3), then deleted.
    {
        let m = main(&mut h);
        let e = m.session.deposit_open(num).unwrap();
        m.deposits.as_mut().unwrap().edit = Some(e);
    }
    h.run_steps(4);
    h.get_by_label("Delete").click();
    h.run_steps(4);
    click(&mut h, "OK");
    h.run_steps(6);
    let m = main(&mut h);
    assert!(m.deposits.as_ref().unwrap().edit.is_none(), "{:?}", m.deposits.as_ref().unwrap().error);
    assert!(m.session.db.select_one::<cd_model::Deposit>(num).unwrap().is_none());
    assert_eq!(m.session.db.select_one::<cd_model::Payment>(pay_num).unwrap().unwrap().deposit_num, 0);
}

#[test]
fn time_clock() {
    // Manage: the employees with their status; Clock In, then Clock Out For: Lunch, for a fictional employee added for
    // the test (and removed after).
    let mut h = started("cd-test-timeclock");
    let emp = {
        let db = &mut main(&mut h).session.db;
        // A run that failed part way leaves its employee: take it away first.
        for sql in [
            "DELETE c FROM clockevent c JOIN employee e ON e.EmployeeNum=c.EmployeeNum WHERE e.FName='Zztest'",
            "DELETE t FROM timeadjust t JOIN employee e ON e.EmployeeNum=t.EmployeeNum WHERE e.FName='Zztest'",
            "DELETE FROM employee WHERE FName='Zztest'",
        ] {
            db.execute(sql, ()).unwrap();
        }
        let mut e = cd_model::Employee { f_name: "Zztest".into(), l_name: "Clock".into(), ..Default::default() };
        db.insert(&mut e).unwrap();
        e.employee_num
    };
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    {
        let m = main(&mut h);
        m.manage_filter("Zztest");
        assert_eq!(m.manage_ui.emps.len(), 1);
        assert_eq!(m.manage_ui.emps[0].1[0], "Zztest  Clock");
        m.manage_select(0);
        assert!(m.manage_ui.buttons.clock_in && !m.manage_ui.buttons.clock_out, "a new employee clocks in first");
    }
    h.run_steps(2);
    h.get_by_label("Clock In").click();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let e = m.session.db.select_one::<cd_model::Employee>(emp).unwrap().unwrap();
        assert_eq!(e.clock_status, "Working", "{:?}", m.manage_ui.message);
        // ModuleSelected selects the user's own employee (none for admin): pick the test employee again.
        m.manage_filter("Zztest");
        m.manage_select(0);
        assert!(m.manage_ui.buttons.clock_out && m.manage_ui.buttons.status_enabled);
        m.manage_ui.status = m.manage_ui.statuses.iter().position(|x| x.0 == cd_model::TimeClockStatus::Lunch);
    }
    h.run_steps(2);
    h.get_by_label("Clock Out For:").click();
    h.run_steps(4);
    let m = main(&mut h);
    let e = m.session.db.select_one::<cd_model::Employee>(emp).unwrap().unwrap();
    assert_eq!(e.clock_status, "Lunch", "{:?}", m.manage_ui.message);
    let events = m.session.db.select::<cd_model::ClockEvent>("WHERE EmployeeNum = ?", (emp,)).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].clock_status, cd_model::TimeClockStatus::Lunch);
    assert!(chrono::Datelike::year(&events[0].time_displayed2) > 1880);
    // View Time Card: today's event in this pay period; a pay period note saved.
    m.manage_filter("Zztest");
    m.manage_select(0);
    h.run_steps(2);
    h.get_by_label("View Time Card").click();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let w = m.time_card.as_mut().expect("the time card");
        assert_eq!(w.view.title, "Time Card for Zztest Clock");
        assert_eq!(w.view.rows.len(), 1);
        assert_eq!(w.view.rows[0].cells[4].is_empty(), false, "the event's total shows");
        w.view.note_text = "Test note".into();
    }
    // Add Adjustment: 1.5 hours, saved; the time card shows it.
    h.get_by_label("Add Adjustment").click();
    h.run_steps(4);
    {
        let w = main(&mut h).time_card.as_mut().unwrap();
        let (_, f) = w.adjust.as_mut().expect("the adjustment window");
        f.hours = "1.5".into();
        f.note = "test adj".into();
    }
    h.run_steps(2);
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    {
        let w = main(&mut h).time_card.as_ref().unwrap();
        assert!(w.adjust.is_none(), "saved: {:?}", w.sub_error);
        assert_eq!(w.view.rows.len(), 2);
    }
    // Calc Daily and Calc Week OT run (no rules: nothing to change but the auto columns).
    h.get_by_label("Calc Daily").click();
    h.run_steps(4);
    h.get_by_label("Calc Week OT").click();
    h.run_steps(4);
    {
        let w = main(&mut h).time_card.as_ref().unwrap();
        assert!(w.error.is_none(), "{:?}", w.error);
        assert_eq!(w.view.rows.len(), 2);
    }
    // The clock event's window: a note saved.
    {
        let m = main(&mut h);
        let w = m.time_card.as_mut().unwrap();
        let i = w.view.rows.iter().position(|r| matches!(r.item, cd_core::time_card::TimeCardItem::Clock(_))).unwrap();
        let cd_core::time_card::TimeCardItem::Clock(n) = w.view.rows[i].item else { unreachable!() };
        let (cv, mut cf) = m.session.clock_event_open(n).unwrap();
        cf.note = "edited".into();
        w.clock = Some((cv, cf));
    }
    h.run_steps(4);
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let w = m.time_card.as_ref().unwrap();
        assert!(w.clock.is_none(), "saved: {:?}", w.sub_error);
        let ev = m.session.db.select::<cd_model::ClockEvent>("WHERE EmployeeNum = ?", (emp,)).unwrap();
        assert_eq!(ev[0].note, "edited");
    }
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(4);
    h.get_by_label("Close").click();
    h.run_steps(4);
    let m = main(&mut h);
    assert!(m.time_card.is_none());
    let notes = m.session.db.select::<cd_model::TimeAdjust>("WHERE EmployeeNum = ? AND Note = 'Test note'", (emp,)).unwrap();
    assert_eq!(notes.len(), 1);
    // The time card Manage window lists the employee with the note; Daily Calcs for that row says Done.
    m.open_time_manage().unwrap();
    {
        let w = m.time_manage.as_mut().expect("the manage window");
        let i = w.rows.iter().position(|r| r.employee_num == emp).expect("the employee is listed");
        assert_eq!(w.rows[i].cells[10], "Test note");
        w.selected = vec![i];
    }
    h.run_steps(4);
    h.get_by_label("Daily Calcs").click();
    h.run_steps(4);
    let m = main(&mut h);
    assert_eq!(m.time_manage.as_ref().unwrap().notice.as_deref(), Some("Done."), "{:?}", m.time_manage.as_ref().unwrap().error);
    m.time_manage = None;
    m.session.db.execute("DELETE FROM timeadjust WHERE EmployeeNum = ?", (emp,)).unwrap();
    m.session.db.execute("DELETE FROM clockevent WHERE EmployeeNum = ?", (emp,)).unwrap();
    m.session.db.execute("DELETE FROM employee WHERE EmployeeNum = ?", (emp,)).unwrap();
}

#[test]
fn supply_inventory() {
    // Manage > Supply Inventory: a supply needed added; a supplier, a supply and an order made through the windows;
    // everything taken away again after.
    let mut h = started("cd-test-supplies");
    {
        let db = &mut main(&mut h).session.db;
        for sql in [
            "DELETE FROM supplyorderitem WHERE SupplyNum IN (SELECT SupplyNum FROM supply WHERE Descript='Zztest gloves')",
            "DELETE FROM supplyorder WHERE SupplierNum IN (SELECT SupplierNum FROM supplier WHERE Name='Zztest supplier')",
            "DELETE FROM supply WHERE Descript='Zztest gloves'",
            "DELETE FROM supplier WHERE Name='Zztest supplier'",
            "DELETE FROM supplyneeded WHERE Description='Zztest needed'",
            "DELETE FROM definition WHERE DefNum=99611",
            "INSERT INTO definition (DefNum,Category,ItemOrder,ItemName,ItemValue,ItemColor,IsHidden) VALUES (99611,28,0,'Zztest cat','',0,0)",
        ] {
            db.execute(sql, ()).unwrap();
        }
    }
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    h.get_by_label("Supply Inventory").click();
    h.run_steps(4);
    assert!(main(&mut h).supplies.is_some());
    // Supplies needed: Add, typed, Save.
    h.get_by_label("Add").click();
    h.run_steps(4);
    if let Some(super::supplies::SupplyWin::Needed { desc, .. }) = main(&mut h).supplies.as_mut().unwrap().stack.last_mut() {
        *desc = "Zztest needed".into();
    } else {
        panic!("the needed window");
    }
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(4);
    assert!(main(&mut h).supplies.as_ref().unwrap().needed.iter().any(|n| n.description == "Zztest needed"));
    // Suppliers > Add.
    h.get_by_label("Suppliers").click();
    h.run_steps(4);
    h.get_by_label("Add").click();
    h.run_steps(4);
    if let Some(super::supplies::SupplyWin::SupplierEdit { edit, .. }) = main(&mut h).supplies.as_mut().unwrap().stack.last_mut() {
        edit.name = "Zztest supplier".into();
    }
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(4);
    let sup = {
        let st = main(&mut h).supplies.as_ref().unwrap();
        let Some(super::supplies::SupplyWin::Suppliers { rows, .. }) = st.stack.last() else { panic!("back on suppliers: {:?}", st.error) };
        rows.iter().find(|x| x.name == "Zztest supplier").expect("the supplier is listed").supplier_num
    };
    h.get_by_label("Close").click();
    h.run_steps(4);
    // Supplies: the supplier chosen, Add, saved with an order quantity; then Create Orders from Order Qtys.
    h.get_by_label("Supplies").click();
    h.run_steps(4);
    if let Some(super::supplies::SupplyWin::Supplies { supplier, .. }) = main(&mut h).supplies.as_mut().unwrap().stack.last_mut() {
        *supplier = Some(sup);
    }
    h.run_steps(2);
    h.get_by_label("Add").click();
    h.run_steps(4);
    if let Some(super::supplies::SupplyWin::SupplyEdit { fields, .. }) = main(&mut h).supplies.as_mut().unwrap().stack.last_mut() {
        fields.category = 99611;
        fields.descript = "Zztest gloves".into();
        fields.price = "12.50".into();
        fields.order_qty = "3".into();
    } else {
        panic!("the supply window: {:?}", main(&mut h).supplies.as_ref().unwrap().error);
    }
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(4);
    h.get_by_label("Order Qtys").click();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let st = m.supplies.as_ref().unwrap();
        assert_eq!(st.notice.as_deref(), Some("Done. Added 1 orders.  Manage orders from Orders window"), "{:?}", st.error);
        let orders = m.session.db.select::<cd_model::SupplyOrder>("WHERE SupplierNum = ?", (sup,)).unwrap();
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].amount_total, 37.5);
    }
    click(&mut h, "OK");
    h.run_steps(2);
    h.get_by_label("Close").click();
    h.run_steps(4);
    assert!(main(&mut h).supplies.is_none());
    let db = &mut main(&mut h).session.db;
    for sql in [
        "DELETE FROM supplyorderitem WHERE SupplyNum IN (SELECT SupplyNum FROM supply WHERE Descript='Zztest gloves')",
        "DELETE FROM supplyorder WHERE SupplierNum IN (SELECT SupplierNum FROM supplier WHERE Name='Zztest supplier')",
        "DELETE FROM supply WHERE Descript='Zztest gloves'",
        "DELETE FROM supplier WHERE Name='Zztest supplier'",
        "DELETE FROM supplyneeded WHERE Description='Zztest needed'",
        "DELETE FROM definition WHERE DefNum=99611",
    ] {
        db.execute(sql, ()).unwrap();
    }
}

#[test]
fn manage_messaging() {
    // Manage > Messaging: a message typed and sent to Doctor shows in the list; Ack takes it off.
    let mut h = started("cd-test-messaging");
    main(&mut h).session.db.execute("DELETE FROM sigmessage WHERE SigText = 'Zztest message'", ()).unwrap();
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    {
        let m = &mut main(&mut h).manage_ui.msg;
        m.compose.text = "Zztest message".into();
        m.compose.to = m.defs.users.iter().position(|d| d.sig_text == "Doctor");
    }
    h.run_steps(2);
    h.get_by_label("Send Message").click();
    h.run_steps(4);
    let i = {
        let m = &main(&mut h).manage_ui.msg;
        assert!(m.compose.text.is_empty(), "{:?}", m.error);
        let i = m.rows.iter().position(|r| r.cells[4] == "Zztest message").expect("the message is listed");
        assert_eq!(m.rows[i].cells[0], "Doctor");
        i
    };
    main(&mut h).manage_ui.msg.selected = vec![i];
    h.run_steps(2);
    h.get_by_label("Ack").click();
    h.run_steps(4);
    let m = main(&mut h);
    assert!(!m.manage_ui.msg.rows.iter().any(|r| r.cells[4] == "Zztest message"), "acknowledged messages leave the list");
    let saved = m.session.db.select::<cd_model::SigMessage>("WHERE SigText = 'Zztest message'", ()).unwrap();
    assert!(chrono::Datelike::year(&saved[0].ack_date_time) > 1880);
    m.session.db.execute("DELETE FROM signalod WHERE FKeyType = 'SigMessage' AND FKey = ?", (saved[0].sig_message_num,)).unwrap();
    m.session.db.execute("DELETE FROM sigmessage WHERE SigText = 'Zztest message'", ()).unwrap();
}

#[test]
fn view_schedule() {
    // Manage > View Schedule: admin gets Setup mode (a year from the first of the month); picking provider 1 shows
    // that provider's hours on the calendar.
    let mut h = started("cd-test-schedule");
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    h.get_by_label("View Schedule").click();
    h.run_steps(4);
    let m = main(&mut h);
    let st = m.sched_win.as_mut().expect("the schedule window");
    assert!(st.win.setup);
    assert!(st.rows.len() >= 52, "a year of weeks");
    st.win.filter.providers = vec![1];
    st.win.filter.from = "11/1/2027".into();
    st.win.filter.to = "11/12/2027".into();
    let s = &mut m.session;
    let (_, rows) = s.schedule_period(&st.win.filter).unwrap();
    assert!(rows.iter().flatten().any(|c| c.contains("-")), "a provider time range shows: {rows:?}");
    // A day opened (double-click in 24.3): Note, typed, Save, then the day saved.
    let date = chrono::NaiveDate::from_ymd_opt(2028, 2, 14).unwrap();
    {
        let m = main(&mut h);
        m.session.db.execute("DELETE FROM schedule WHERE SchedDate = '2028-02-14'", ()).unwrap();
        let day = m.session.schedule_day_open(date).unwrap();
        m.sched_win.as_mut().unwrap().day = Some(super::schedule::DayWin { day, provs: vec![], emps: vec![], tab_providers: true, search: String::new(), selected: vec![], error: None, edit: None, question: None });
    }
    h.run_steps(4);
    h.query_all_by_role_and_label(Role::Button, "Note").last().unwrap().click();
    h.run_steps(4);
    if let Some((_, f, _)) = main(&mut h).sched_win.as_mut().unwrap().day.as_mut().unwrap().edit.as_mut() {
        f.note = "Zztest closed".into();
    } else {
        panic!("the schedule window");
    }
    h.run_steps(2);
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    assert_eq!(main(&mut h).sched_win.as_ref().unwrap().day.as_ref().unwrap().day.items.len(), 1);
    h.get_by_label("Save").click();
    h.run_steps(4);
    {
        let m = main(&mut h);
        assert!(m.sched_win.as_ref().unwrap().day.is_none(), "the day closes");
        let saved = m.session.db.select::<cd_model::Schedule>("WHERE SchedDate = '2028-02-14'", ()).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].note, "Zztest closed");
        assert_eq!(saved[0].sched_type, cd_model::ScheduleType::Practice);
        m.session.db.execute("DELETE FROM schedule WHERE SchedDate = '2028-02-14'", ()).unwrap();
        m.session.db.execute("DELETE FROM signalod WHERE DateViewing = '2028-02-14'", ()).unwrap();
    }
    // Copy Day (provider 1, Monday Nov 1 2027) and Paste onto Monday Nov 15 (empty), without Replace or the warning.
    {
        let m = main(&mut h);
        m.session.db.execute("DELETE FROM schedule WHERE SchedDate = '2027-11-15'", ()).unwrap();
        let st = m.sched_win.as_mut().unwrap();
        st.win.filter.providers = vec![1];
        st.win.filter.employees.clear();
        st.win.filter.from = "11/1/2027".into();
        st.win.filter.to = "11/30/2027".into();
        let (start, rows) = m.session.schedule_period(&st.win.filter).unwrap();
        st.start = start;
        st.rows = rows;
        st.cell = Some((0, 0));
    }
    h.run_steps(2);
    h.get_by_label("Copy Day").click();
    h.run_steps(4);
    {
        let st = main(&mut h).sched_win.as_mut().unwrap();
        assert_eq!(st.clip_text, "11/1/2027", "{:?}", st.error);
        st.cell = Some((2, 0));
        st.replace = false;
        st.warn = false;
    }
    h.run_steps(2);
    h.query_all_by_role_and_label(Role::Button, "Paste").last().unwrap().click();
    h.run_steps(4);
    {
        let m = main(&mut h);
        assert!(m.sched_win.as_ref().unwrap().error.is_none(), "{:?}", m.sched_win.as_ref().unwrap().error);
        let pasted = m.session.db.select::<cd_model::Schedule>("WHERE SchedDate = '2027-11-15' AND ProvNum = 1", ()).unwrap();
        assert!(!pasted.is_empty(), "provider 1's Monday pasted");
        for p in &pasted {
            m.session.db.execute("DELETE FROM scheduleop WHERE ScheduleNum = ?", (p.schedule_num,)).unwrap();
        }
        m.session.db.execute("DELETE FROM schedule WHERE SchedDate = '2027-11-15'", ()).unwrap();
    }
    h.get_by_label("Close").click();
    h.run_steps(4);
    assert!(main(&mut h).sched_win.is_none());
}

#[test]
fn accounting_window() {
    // Changes preferences: take turns with the Preferences tests, which compare the whole table.
    let _prefs_turn = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    // Manage > Accounting: the chart; the Checking register; Add Entry with Supplies for -12.34, saved; the register
    // shows it; the transaction is deleted again.
    let mut h = started("cd-test-accounting");
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    h.get_by_label("Accounting").click();
    h.run_steps(4);
    let (checking, supplies) = {
        let m = main(&mut h);
        let st = m.accounting.as_mut().expect("the chart of accounts");
        assert!(st.rows.iter().any(|r| r.cells[1] == "Checking Account"));
        let c = m.session.db.select::<cd_model::Account>("WHERE Description = 'Checking Account'", ()).unwrap()[0].clone();
        let s = m.session.db.select::<cd_model::Account>("WHERE Description = 'Supplies'", ()).unwrap()[0].clone();
        (c, s)
    };
    {
        let m = main(&mut h);
        let (from, to) = m.session.register_dates(&checking, m.session.today());
        let rows = m.session.register_rows(&checking, &from, &to, "", "", "").unwrap();
        m.accounting.as_mut().unwrap().stack.push(super::accounting::AcctWin::Register { account: checking.clone(), from, to, amt_from: String::new(), amt_to: String::new(), find: String::new(), rows, selected: None });
    }
    h.run_steps(4);
    h.get_by_label("Add Entry").click();
    h.run_steps(4);
    let num = {
        let st = main(&mut h).accounting.as_mut().unwrap();
        let Some(super::accounting::AcctWin::Trans { view, .. }) = st.stack.last_mut() else { panic!("the transaction window: {:?}", st.error) };
        view.amount = "-12.34".into();
        view.memo = "Zztest gloves".into();
        view.picked = Some(supplies.clone());
        view.transaction.transaction_num
    };
    h.run_steps(2);
    h.query_all_by_label("Save").last().unwrap().click();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let st = m.accounting.as_ref().unwrap();
        let Some(super::accounting::AcctWin::Register { rows, .. }) = st.stack.last() else { panic!("back on the register: {:?}", st.error) };
        assert!(rows.iter().any(|r| r.cells[2] == "Zztest gloves" && r.cells[5] == "12.34"), "{rows:?}");
        let entries = m.session.db.select::<cd_model::JournalEntry>("WHERE TransactionNum = ?", (num,)).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().any(|j| j.account_num == supplies.account_num && j.debit_amt == 12.34 && j.splits == "Checking Account"));
        let v = m.session.transaction_open(num, &checking).unwrap();
        m.session.transaction_delete(&v).unwrap();
        assert!(m.session.db.select_one::<cd_model::Transaction>(num).unwrap().is_none());
        // Lock: with a lock date after today, a new transaction is refused; the lock date is put back after.
        let before = m.session.db.pref("AccountingLockDate").unwrap().unwrap_or_default();
        m.session.accounting_lock_save("12/31/2099").unwrap();
        let refused = m.session.transaction_new(&checking).err().map(|e| e.0);
        // Put the lock date back before checking, so a failure doesn't leave the books locked for the other tests.
        m.session.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'AccountingLockDate'", (before,)).unwrap();
        assert_eq!(refused.as_deref(), Some("Locked by Administrator."));
    }
}

#[test]
fn tasks_window() {
    // Manage > Tasks: a list opened, a task added and saved in it, a note added, the task marked done; everything
    // taken away again after.
    let mut h = started("cd-test-tasks");
    let clean = [
        "DELETE FROM tasknote WHERE TaskNum IN (SELECT TaskNum FROM task WHERE TaskListNum=99701)",
        "DELETE FROM taskunread WHERE TaskNum IN (SELECT TaskNum FROM task WHERE TaskListNum=99701)",
        "DELETE FROM taskhist WHERE TaskListNum=99701",
        "DELETE FROM taskancestor WHERE TaskListNum=99701",
        "DELETE FROM task WHERE TaskListNum=99701 OR (TaskListNum=-1 AND Descript='')",
        "DELETE FROM tasklist WHERE TaskListNum=99701",
    ];
    {
        let db = &mut main(&mut h).session.db;
        for sql in clean {
            db.execute(sql, ()).unwrap();
        }
        db.execute("INSERT INTO tasklist (TaskListNum,Descript,Parent,DateTL,IsRepeating,DateType,FromNum,ObjectType,DateTimeEntry,GlobalTaskFilterType,TaskListStatus) VALUES (99701,'Zztest list',0,'0001-01-01',0,0,0,0,NOW(),1,0)", ()).unwrap();
    }
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    // The Manage module's Tasks (the main toolbar has a Tasks button too, drawn before the module).
    h.get_all_by_role_and_label(Role::Button, "Tasks").last().expect("Manage's Tasks").click();
    h.run_steps(4);
    assert!(main(&mut h).tasks.is_some());
    // The Main tab lists it; it is opened.
    h.get_by_label("Main").click();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let t = m.tasks.as_mut().unwrap();
        let list = t.view.rows.iter().find_map(|r| r.list.clone().filter(|l| l.task_list_num == 99701)).expect("the list shows on Main");
        m.session.tasks_open_list(&mut t.view, list).unwrap();
    }
    h.run_steps(2);
    // Add Task: typed and saved.
    h.get_by_label("Add Task").click();
    h.run_steps(4);
    main(&mut h).tasks.as_mut().unwrap().edits[0].e.descript = "Zztest call the lab".into();
    h.run_steps(2);
    click(&mut h, "Save");
    h.run_steps(4);
    let task_num = {
        let m = main(&mut h);
        let t = m.tasks.as_ref().unwrap();
        assert!(t.edits.is_empty(), "the task window closed: {:?}", t.error);
        let row = t.view.rows.iter().find_map(|r| r.task.clone().filter(|x| x.descript == "Zztest call the lab")).expect("the task shows in the list");
        assert_eq!(row.task_list_num, 99701);
        row.task_num
    };
    // Opened again; a note added; saved.
    {
        let m = main(&mut h);
        let e = m.session.task_edit_open(task_num).unwrap();
        let t = m.tasks.as_mut().unwrap();
        t.edits.push(super::tasks::TaskEditWin::for_test(e));
    }
    h.run_steps(2);
    h.get_by_label("Add Note").click();
    h.run_steps(4);
    main(&mut h).tasks.as_mut().unwrap().edits[0].note.as_mut().expect("the note window").text = "Zztest left a message".into();
    h.run_steps(2);
    click(&mut h, "Save");
    h.run_steps(4);
    {
        let m = main(&mut h);
        assert!(m.tasks.as_ref().unwrap().edits[0].note.is_none(), "the note window closed");
        let notes = m.session.db.rows("SELECT Note FROM tasknote WHERE TaskNum = ?", (task_num,)).unwrap();
        assert_eq!(notes.len(), 1);
    }
    click(&mut h, "Save");
    h.run_steps(4);
    {
        let m = main(&mut h);
        let t = m.tasks.as_mut().unwrap();
        assert!(t.edits.is_empty());
        let row = t.view.rows.iter().find(|r| r.task.as_ref().is_some_and(|x| x.task_num == task_num)).unwrap();
        assert!(row.text.contains("Zztest left a message"), "the note shows under the task: {}", row.text);
        // Done (the right-click menu's action): gone from the list, as finished tasks are hidden.
        m.session.tasks_done(&mut t.view, task_num).unwrap();
        assert!(!t.view.rows.iter().any(|r| r.task.as_ref().is_some_and(|x| x.task_num == task_num)));
    }
    let db = &mut main(&mut h).session.db;
    for sql in clean {
        db.execute(sql, ()).unwrap();
    }
}

#[test]
fn billing_window() {
    // Manage > Billing: the list opens (an unsent statement is put in first); a statement edited and saved; the options
    // window's Create List makes statements with the general message; closing answers No. Everything made is taken
    // away again after.
    let mut h = started("cd-test-billing");
    {
        // Its own unsent statement (the account tests reload statement 9902 at the same time).
        let db = &mut main(&mut h).session.db;
        db.execute("DELETE FROM statement WHERE Note LIKE 'Zztest%' OR StatementNum=99801", ()).unwrap();
        db.execute("INSERT INTO statement (StatementNum,PatNum,DateSent,DateRangeFrom,DateRangeTo,Note,NoteBold,Mode_,IsSent,StatementType) VALUES (99801,8,CURDATE(),'0001-01-01','2200-01-01','Zztest unsent','',0,0,'NotSet')", ()).unwrap();
    }
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    h.get_by_label("Billing").click();
    h.run_steps(4);
    {
        let info = main(&mut h).info.clone();
        let b = main(&mut h).billing.as_ref().unwrap_or_else(|| panic!("billing opened: {info:?}"));
        let l = b.list.as_ref().expect("the list opens when unsent statements exist");
        assert!(l.rows.iter().any(|r| r.statement_num == 99801));
        assert_eq!(l.selected.len(), l.rows.len(), "all selected at first");
    }
    // The statement window: the note changed, saved.
    {
        let m = main(&mut h);
        let mut e = m.session.statement_open(&[99801], false).unwrap();
        e.note = "Zztest edited".into();
        m.billing.as_mut().unwrap().stmt = Some(e);
    }
    h.run_steps(2);
    click(&mut h, "Save");
    h.run_steps(4);
    {
        let m = main(&mut h);
        assert!(m.billing.as_ref().unwrap().stmt.is_none(), "the statement window closed: {:?}", m.billing.as_ref().unwrap().error);
        let n = m.session.db.rows("SELECT Note FROM statement WHERE StatementNum=99801", ()).unwrap();
        assert_eq!(n[0][0].as_str(), "Zztest edited");
    }
    // The options window: Create List with a message.
    {
        let m = main(&mut h);
        let (mut o, lists) = m.session.billing_options_open().unwrap();
        o.note = "Zztest message".into();
        let b = m.billing.as_mut().unwrap();
        b.list = None;
        b.options = Some((o, lists));
    }
    h.run_steps(2);
    h.get_by_label("Create List").click();
    h.run_steps(6);
    {
        let m = main(&mut h);
        let b = m.billing.as_ref().unwrap();
        assert!(b.options.is_none(), "the options window closed: {:?}", b.notice);
        let made = m.session.db.rows("SELECT COUNT(*) FROM statement WHERE Note LIKE 'Zztest message%' AND IsSent=0", ()).unwrap()[0][0].as_i64();
        assert!(made > 0, "statements were made");
        assert!(b.list.as_ref().unwrap().rows.len() as i64 >= made);
    }
    // Close: "delete all unsent bills?" No keeps them.
    h.get_by_label("Close").click();
    h.run_steps(4);
    click(&mut h, "No");
    h.run_steps(4);
    assert!(main(&mut h).billing.is_none());
    let db = &mut main(&mut h).session.db;
    db.execute("DELETE FROM statement WHERE Note LIKE 'Zztest%' OR StatementNum=99801", ()).unwrap();
}

#[test]
fn claims_send_window() {
    // Manage > Send Claims: a waiting claim (its own copy of claim 15) is in the queue, the carrier filter hides it,
    // and a sent entry in the history is undone (the claim goes back to waiting). Everything made is taken away after.
    let mut h = started("cd-test-claimsend");
    let clean = "DELETE FROM claim WHERE ClaimNum=99811; DELETE FROM etrans WHERE EtransNum=99811";
    {
        let db = &mut main(&mut h).session.db;
        for q in clean.split("; ") {
            db.execute(q, ()).unwrap();
        }
        db.execute("CREATE TEMPORARY TABLE zz_claim AS SELECT * FROM claim WHERE ClaimNum=15", ()).unwrap();
        db.execute("UPDATE zz_claim SET ClaimNum=99811, ClaimStatus='S'", ()).unwrap();
        db.execute("INSERT INTO claim SELECT * FROM zz_claim", ()).unwrap();
        db.execute("DROP TEMPORARY TABLE zz_claim", ()).unwrap();
        db.execute("INSERT INTO etrans (EtransNum,DateTimeTrans,ClearingHouseNum,Etype,ClaimNum,OfficeSequenceNumber,CarrierTransCounter,CarrierTransCounter2,CarrierNum,CarrierNum2,PatNum,BatchNumber,AckCode,TransSetNum,Note,EtransMessageTextNum,AckEtransNum,PlanNum,InsSubNum,TranSetId835,CarrierNameRaw,PatientNameRaw,UserNum) VALUES (99811,NOW(),5,0,99811,0,0,0,0,0,8,0,'',0,'Zztest sent',0,0,0,0,'','','',1)", ()).unwrap();
    }
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    h.get_by_label("Send Claims").click();
    h.run_steps(4);
    {
        let info = main(&mut h).info.clone();
        let st = main(&mut h).claims_send.as_ref().unwrap_or_else(|| panic!("send claims opened: {info:?}"));
        assert!(st.v.all.iter().all(|q| q.claim_num != 99811), "a sent claim is not waiting");
        let k = st.v.history.iter().position(|r| r.etrans_num == 99811).expect("the sent entry is in the history");
        main(&mut h).claims_send.as_mut().unwrap().hist_selected = vec![k];
    }
    h.run_steps(2);
    h.get_by_label("Undo").click();
    h.run_steps(4);
    click(&mut h, "Yes");
    h.run_steps(4);
    {
        let m = main(&mut h);
        let st = m.claims_send.as_ref().unwrap();
        assert!(st.notice.is_none(), "{:?}", st.notice);
        let status = m.session.db.rows("SELECT ClaimStatus FROM claim WHERE ClaimNum=99811", ()).unwrap()[0][0].as_str();
        assert_eq!(status, "W");
        let q = st.v.all.iter().find(|q| q.claim_num == 99811).expect("the claim is waiting again");
        assert_eq!(q.missing_data, "(validated when sending)");
    }
    // Validate Claims with the claim selected: it is checked for the clearinghouse.
    main(&mut h).claims_send.as_mut().unwrap().selected = vec![99811];
    h.run_steps(2);
    h.get_by_label("Validate Claims").click();
    h.run_steps(4);
    {
        let st = main(&mut h).claims_send.as_ref().unwrap();
        assert!(st.notice.is_none(), "{:?}", st.notice);
        let q = st.v.all.iter().find(|q| q.claim_num == 99811).unwrap();
        assert_ne!(q.missing_data, "(validated when sending)", "validated");
    }
    // The carrier filter.
    let carrier = main(&mut h).claims_send.as_ref().unwrap().v.all.iter().find(|q| q.claim_num == 99811).unwrap().carrier.clone();
    main(&mut h).claims_send.as_mut().unwrap().v.carrier_filter = "zz no such carrier".into();
    assert!(main(&mut h).claims_send.as_ref().unwrap().v.filtered().iter().all(|q| q.claim_num != 99811));
    main(&mut h).claims_send.as_mut().unwrap().v.carrier_filter = carrier.to_uppercase();
    assert!(main(&mut h).claims_send.as_ref().unwrap().v.filtered().iter().any(|q| q.claim_num == 99811));
    h.run_steps(2);
    click(&mut h, "Close");
    h.run_steps(4);
    assert!(main(&mut h).claims_send.is_none());
    let db = &mut main(&mut h).session.db;
    for q in clean.split("; ") {
        db.execute(q, ()).unwrap();
    }
}

#[test]
fn email_window() {
    // Manage > Emails: an address for the user and two messages (not attached to patients, so the chart tests don't
    // see them). The unread one is bold, Mark Read clears that, and Delete removes it. Everything is taken away after.
    let mut h = started("cd-test-email");
    let clean = "DELETE FROM emailaddress WHERE EmailAddressNum=99821; DELETE FROM emailmessage WHERE EmailMessageNum IN (99821,99822)";
    {
        let db = &mut main(&mut h).session.db;
        for q in clean.split("; ") {
            db.execute(q, ()).unwrap();
        }
        db.execute("INSERT INTO emailaddress (EmailAddressNum,SMTPserver,EmailUsername,EmailPassword,ServerPort,UseSSL,SenderAddress,Pop3ServerIncoming,ServerPortIncoming,UserNum,AccessToken,RefreshToken,DownloadInbox,QueryString,AuthenticationType) VALUES (99821,'','zztest@office.test','',0,0,'','',0,1,'','',0,'',0)", ()).unwrap();
        db.execute("INSERT INTO emailmessage (EmailMessageNum,PatNum,ToAddress,FromAddress,Subject,BodyText,MsgDateTime,SentOrReceived,RecipientAddress,RawEmailIn,ProvNumWebMail,PatNumSubj,CcAddress,BccAddress,HideIn,AptNum,UserNum,HtmlType,SecDateTEntry,MsgType,FailReason) VALUES (99821,0,'zztest@office.test','someone@mail.test','Zztest hello','Body',NOW()-INTERVAL 1 DAY,2,'zztest@office.test','',0,0,'','',0,0,0,0,NOW(),'Legacy',''),(99822,0,'someone@mail.test','zztest@office.test','Zztest sent','Body',NOW()-INTERVAL 1 DAY,1,'','',0,0,'','',0,0,1,0,NOW(),'Manual','')", ()).unwrap();
    }
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    h.get_by_label("Emails").click();
    h.run_steps(4);
    {
        let info = main(&mut h).info.clone();
        let st = main(&mut h).email.as_mut().unwrap_or_else(|| panic!("email opened: {info:?}"));
        let k = st.v.addresses.iter().position(|a| a.address.email_address_num == 99821).expect("the user's address");
        assert_eq!(k, 0, "the user's own address comes first");
        let rows = st.v.inbox_rows();
        let r = rows.iter().find(|r| r.email_message_num == 99821).expect("in the inbox");
        assert!(r.bold, "unread is bold");
        st.selected = vec![99821];
    }
    h.run_steps(2);
    h.get_by_label("Mark Read").click();
    h.run_steps(4);
    {
        let st = main(&mut h).email.as_ref().unwrap();
        assert!(st.notice.is_none(), "{:?}", st.notice);
        assert!(!st.v.inbox_rows().iter().find(|r| r.email_message_num == 99821).unwrap().bold);
    }
    let status = main(&mut h).session.db.rows("SELECT SentOrReceived FROM emailmessage WHERE EmailMessageNum=99821", ()).unwrap()[0][0].as_i64();
    assert_eq!(status, 3, "read");
    h.get_by_label("Delete").click();
    h.run_steps(4);
    click(&mut h, "OK");
    h.run_steps(4);
    let left = main(&mut h).session.db.rows("SELECT COUNT(*) FROM emailmessage WHERE EmailMessageNum=99821", ()).unwrap()[0][0].as_i64();
    assert_eq!(left, 0, "deleted");
    // The sent list.
    main(&mut h).email.as_mut().unwrap().v.sent_tab = true;
    assert!(main(&mut h).email.as_ref().unwrap().v.sent_rows().iter().any(|r| r.email_message_num == 99822));
    h.run_steps(2);
    click(&mut h, "Close");
    h.run_steps(4);
    assert!(main(&mut h).email.is_none());
    let db = &mut main(&mut h).session.db;
    for q in clean.split("; ") {
        db.execute(q, ()).unwrap();
    }
}

#[test]
fn spell_check_note() {
    // A note box underlines "patiant"; right-clicking it offers suggestions, and choosing "patient" replaces the word.
    super::spell::speller_for_test(cd_core::spell::Speller::new(true, vec![]));
    let mut h = Harness::new_ui_state(
        |ui, text: &mut String| {
            let l = ui.label("Note");
            super::spell::note(ui, text, |t| t.desired_rows(1).desired_width(60.0)).labelled_by(l.id);
        },
        "patiant".to_string(),
    );
    h.run_steps(2);
    h.get_by_role(Role::MultilineTextInput).click_secondary();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "patient").click();
    h.run_steps(3);
    assert_eq!(h.state(), "patient");
}

#[test]
fn spell_check_setup() {
    // Setup > Spell Check: a custom word added (punctuation dropped) and deleted again.
    let mut h = started("cd-test-spellsetup");
    main(&mut h).session.db.execute("DELETE FROM dictcustom WHERE WordText LIKE 'Zztest%'", ()).unwrap();
    main(&mut h).open_spell_setup().unwrap();
    main(&mut h).spell_setup.as_mut().unwrap().v.new_word = "Zztest,word".into();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Add").click();
    h.run_steps(3);
    let k = main(&mut h).spell_setup.as_ref().unwrap().v.words.iter().position(|w| w.word_text == "Zztestword").expect("added without the comma");
    let n = main(&mut h).session.db.rows("SELECT COUNT(*) FROM dictcustom WHERE WordText='Zztestword'", ()).unwrap()[0][0].as_i64();
    assert_eq!(n, 1);
    let mut v = std::mem::take(&mut main(&mut h).spell_setup.as_mut().unwrap().v);
    main(&mut h).session.spell_setup_delete(&mut v, Some(k)).unwrap();
    let n = main(&mut h).session.db.rows("SELECT COUNT(*) FROM dictcustom WHERE WordText='Zztestword'", ()).unwrap()[0][0].as_i64();
    assert_eq!(n, 0);
    main(&mut h).spell_setup.as_mut().unwrap().v = v;
    h.run_steps(2);
    click(&mut h, "Close");
    h.run_steps(3);
    assert!(main(&mut h).spell_setup.is_none());
}

#[test]
fn eras_window() {
    // Manage > ERAs: an 835 imported (one claim matched to claim 1, one for nobody) shows in the list; in the ERA
    // window the matched claim is detached and Save writes the list row. Everything made is taken away after.
    let mut h = started("cd-test-eras");
    let isa = ["ISA", "00", "          ", "00", "          ", "ZZ", "PAYERSENDER    ", "ZZ", "OFFICERECV     ", "261224", "1000", "^", "00501", "000000009", "0", "P", ":"].join("*") + "~";
    let segs = [
        "GS*HP*PAYER*OFFICE*20261224*1000*9*X*005010X221A1",
        "ST*835*9001",
        "BPR*I*55*C*CHK************20261223",
        "TRN*1*ZZTESTCHK*1999",
        "N1*PR*ZZTEST PAYER",
        "N3*1 ST",
        "N4*A*OR*97301",
        "CLP*15/1*1*140*55*0*12*PCNZZ1",
        "NM1*QC*1*SMITH*JOHN****MI*352664588",
        "DTM*232*20251213",
        "SVC*AD:T1356*60*55",
        "REF*6R*x12/1/14",
        "CLP*99/98*1*10*0*0",
        "NM1*QC*1*NOBODY*NORA",
        "DTM*232*20251213",
        "SE*14*9001",
        "GE*1*9",
        "IEA*1*000000009",
    ];
    let text = isa + "\r\n" + &segs.iter().map(|s| format!("{s}~\r\n")).collect::<String>();
    let etrans_num = {
        let s = &mut main(&mut h).session;
        // Anything a failed run left behind.
        for q in [
            "DELETE m FROM etransmessagetext m JOIN etrans e ON e.EtransMessageTextNum=m.EtransMessageTextNum WHERE e.CarrierNameRaw='ZZTEST PAYER'",
            "DELETE a FROM etrans835attach a JOIN etrans e ON e.EtransNum=a.EtransNum WHERE e.CarrierNameRaw='ZZTEST PAYER'",
            "DELETE x FROM etrans835 x JOIN etrans e ON e.EtransNum=x.EtransNum WHERE e.CarrierNameRaw='ZZTEST PAYER'",
            "DELETE FROM etrans WHERE CarrierNameRaw='ZZTEST PAYER'",
        ] {
            s.db.execute(q, ()).unwrap();
        }
        let now = s.db.now().unwrap();
        s.era_process_incoming_report(now, 5, &text).unwrap();
        s.db.rows("SELECT MAX(EtransNum) FROM etrans WHERE CarrierNameRaw='ZZTEST PAYER'", ()).unwrap()[0][0].as_i64()
    };
    let clean = move |s: &mut cd_core::Session| {
        let mt = s.db.rows("SELECT EtransMessageTextNum FROM etrans WHERE EtransNum=?", (etrans_num,)).unwrap().first().map_or(0, |r| r[0].as_i64());
        s.db.execute("DELETE FROM etransmessagetext WHERE EtransMessageTextNum=?", (mt,)).unwrap();
        for t in ["etrans835attach", "etrans835", "etrans"] {
            s.db.execute(&format!("DELETE FROM {t} WHERE EtransNum=?"), (etrans_num,)).unwrap();
        }
        s.db.execute("DELETE FROM securityloghash WHERE SecurityLogNum IN (SELECT SecurityLogNum FROM securitylog WHERE PermType=36 AND LogText LIKE ?)", (format!("ERA edit window closed for eTrans number: {etrans_num},%"),)).unwrap();
        s.db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PermType=36 AND l.LogText LIKE ?", (format!("ERA edit window closed for eTrans number: {etrans_num},%"),)).unwrap();
    };
    main(&mut h).switch_module(super::shell::Module::Manage).unwrap();
    h.run_steps(4);
    h.get_by_label("ERAs").click();
    h.run_steps(4);
    {
        let info = main(&mut h).info.clone();
        let st = main(&mut h).eras.as_ref().unwrap_or_else(|| panic!("ERAs opened: {info:?}"));
        assert!(st.notice.is_none(), "{:?}", st.notice);
        let row = st.rows.iter().find(|r| r.etrans.etrans_num == etrans_num).expect("the imported ERA is listed");
        assert_eq!(row.e835.patient_name, "(2)");
        assert_eq!(row.e835.status, cd_model::X835Status::Unprocessed);
    }
    // The ERA window: the claim matched to claim 1 is detached (no warning for one claim not received).
    {
        let m = main(&mut h);
        let v = m.session.era_view_open(etrans_num).unwrap();
        assert_eq!(v.era.claims[0].claim_num, 1);
        let st = m.eras.as_mut().unwrap();
        st.view = Some(super::eras::EraViewState::for_test(v, vec![0]));
    }
    h.run_steps(2);
    h.get_by_label("Detach").click();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let st = m.eras.as_ref().unwrap();
        assert!(st.notice.is_none(), "{:?}", st.notice);
        assert_eq!(st.view.as_ref().unwrap().v.claim_rows()[0][0], "N/A");
        let n = m.session.db.rows("SELECT COUNT(*) FROM etrans835attach WHERE EtransNum=? AND ClaimNum=0", (etrans_num,)).unwrap()[0][0].as_i64();
        assert_eq!(n, 1, "a manual detach is saved");
    }
    click(&mut h, "Save");
    h.run_steps(4);
    {
        let m = main(&mut h);
        let st = m.eras.as_ref().unwrap();
        assert!(st.view.is_none(), "the ERA window closed: {:?}", st.notice);
        let r = m.session.db.rows("SELECT PatientName,Status FROM etrans835 WHERE EtransNum=?", (etrans_num,)).unwrap();
        assert_eq!(r[0][0].as_str(), "(2)");
    }
    click(&mut h, "Close");
    h.run_steps(4);
    assert!(main(&mut h).eras.is_none());
    clean(&mut main(&mut h).session);
}

#[test]
fn rx_window() {
    // The Rx list for patient 15: Zovirax (no alerts) chosen, saved as a prescription with its medication order;
    // then opened again from its number and deleted. Everything made is taken away after.
    let mut h = started("cd-test-rx");
    main(&mut h).open_rx_select(15).unwrap();
    let def = main(&mut h).rx.as_ref().unwrap().select.as_ref().unwrap().defs.iter().find(|d| d.drug.starts_with("Zovirax")).expect("a Zovirax prescription").rx_def_num;
    h.run_steps(2);
    h.get_by_label("Zovirax 200 mg").click();
    h.run_steps(2);
    click(&mut h, "OK");
    h.run_steps(3);
    {
        let st = main(&mut h).rx.as_mut().unwrap();
        let e = st.edit.as_mut().expect("the Rx window opened");
        assert_eq!(e.rx.drug, "Zovirax 200 mg");
        assert_eq!(e.from_def, Some(def));
        e.rx.notes = "Zztest rx".into();
    }
    h.run_steps(2);
    click(&mut h, "Save");
    h.run_steps(3);
    assert!(main(&mut h).rx.is_none(), "closed after saving");
    let num = main(&mut h).session.db.rows("SELECT RxNum FROM rxpat WHERE Notes='Zztest rx'", ()).unwrap()[0][0].as_i64();
    let med = main(&mut h).session.db.rows("SELECT COUNT(*) FROM medicationpat WHERE PatNum=15 AND MedDescript='Zovirax 200 mg'", ()).unwrap()[0][0].as_i64();
    assert!(med >= 1, "the medication order");
    main(&mut h).open_rx_edit(num).unwrap();
    h.run_steps(2);
    click(&mut h, "Delete");
    h.run_steps(2);
    click(&mut h, "OK");
    h.run_steps(3);
    assert!(main(&mut h).rx.is_none());
    let left = main(&mut h).session.db.rows("SELECT COUNT(*) FROM rxpat WHERE RxNum=?", (num,)).unwrap()[0][0].as_i64();
    assert_eq!(left, 0);
    let db = &mut main(&mut h).session.db;
    db.execute("DELETE FROM ehrmeasureevent WHERE FKey IN (SELECT MedicationPatNum FROM medicationpat WHERE PatNum=15 AND MedDescript='Zovirax 200 mg') AND EventType=11", ()).unwrap();
    db.execute("DELETE FROM medicationpat WHERE PatNum=15 AND MedDescript='Zovirax 200 mg'", ()).unwrap();
}

#[test]
fn recalls_window() {
    // A patient's recalls: a Child Prophy recall added (a manual type, so due one interval from today) and deleted.
    let mut h = started("cd-test-recall");
    main(&mut h).session.db.execute("DELETE FROM recall WHERE Note='Zztest recall'", ()).unwrap();
    main(&mut h).open_recalls(15).unwrap();
    h.run_steps(2);
    click(&mut h, "Add");
    h.run_steps(2);
    {
        let m = main(&mut h);
        let st = m.recall.as_mut().unwrap();
        let e = st.edit.as_mut().expect("the Edit Recall window");
        let i = e.types.iter().position(|t| t.description == "Child Prophy").expect("a Child Prophy type");
        m.session.recall_edit_type(st.edit.as_mut().unwrap(), i).unwrap();
        st.edit.as_mut().unwrap().note = "Zztest recall".into();
    }
    h.run_steps(2);
    click(&mut h, "Save");
    h.run_steps(3);
    let num = {
        let st = main(&mut h).recall.as_ref().unwrap();
        assert!(st.edit.is_none(), "saved");
        let r = st.v.recalls.iter().find(|r| r.note == "Zztest recall").expect("in the list");
        r.recall_num
    };
    let e = main(&mut h).session.recall_edit_open(15, Some(num)).unwrap();
    main(&mut h).recall.as_mut().unwrap().edit = Some(e);
    h.run_steps(2);
    click(&mut h, "Delete");
    h.run_steps(2);
    click(&mut h, "OK");
    h.run_steps(3);
    let left = main(&mut h).session.db.rows("SELECT COUNT(*) FROM recall WHERE RecallNum=?", (num,)).unwrap()[0][0].as_i64();
    assert_eq!(left, 0);
    click(&mut h, "Close");
    h.run_steps(3);
    assert!(main(&mut h).recall.is_none());
}

#[test]
fn rx_setup_window() {
    // Setup > Prescriptions: a template added (saved after the RxNorm warning), then opened and deleted.
    let mut h = started("cd-test-rxsetup");
    main(&mut h).session.db.execute("DELETE FROM rxdef WHERE Drug='Zztest drug'", ()).unwrap();
    main(&mut h).open_rx_setup().unwrap();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Add").click();
    h.run_steps(2);
    main(&mut h).rx_setup.as_mut().unwrap().edit.as_mut().expect("the template window").def.drug = "Zztest drug".into();
    h.run_steps(2);
    click(&mut h, "Save");
    h.run_steps(2);
    click(&mut h, "OK");
    h.run_steps(3);
    let num = main(&mut h).session.db.rows("SELECT RxDefNum FROM rxdef WHERE Drug='Zztest drug'", ()).unwrap()[0][0].as_i64();
    assert!(main(&mut h).rx_setup.as_ref().unwrap().edit.is_none(), "saved and closed");
    let e = main(&mut h).session.rx_def_open(Some(num), None).unwrap();
    main(&mut h).rx_setup.as_mut().unwrap().edit = Some(e);
    h.run_steps(2);
    click(&mut h, "Delete");
    h.run_steps(2);
    click(&mut h, "OK");
    h.run_steps(3);
    let left = main(&mut h).session.db.rows("SELECT COUNT(*) FROM rxdef WHERE RxDefNum=?", (num,)).unwrap()[0][0].as_i64();
    assert_eq!(left, 0);
    click(&mut h, "Close");
    h.run_steps(2);
    assert!(main(&mut h).rx_setup.is_none());
}

#[test]
fn recall_list_window() {
    // Lists > Recall: the list opens with the default dates; a row chosen, Commlog makes the recall commlog window,
    // Save writes it for that patient. The commlog and its audit row are taken away after.
    let mut h = started("cd-test-recall-list");
    let max = main(&mut h).session.db.rows("SELECT IFNULL(MAX(CommlogNum),0) FROM commlog", ()).unwrap()[0][0].as_i64();
    main(&mut h).open_recall_list().unwrap();
    h.run_steps(3);
    let (i, pat) = {
        let st = main(&mut h).recall_list.as_ref().expect("the recall list opened");
        assert!(!st.v.rows.is_empty(), "recalls due in the default range");
        (0usize, st.v.rows[0].pat_num)
    };
    main(&mut h).recall_list.as_mut().unwrap().selected = vec![i];
    h.run_steps(2);
    click(&mut h, "Commlog");
    h.run_steps(3);
    assert!(main(&mut h).recall_list.as_ref().unwrap().commlog.is_some(), "the commlog window");
    click(&mut h, "Save");
    h.run_steps(3);
    let rows = main(&mut h).session.db.rows("SELECT CommlogNum,PatNum,Mode_ FROM commlog WHERE CommlogNum > ? AND CommType=(SELECT DefNum FROM definition WHERE Category=27 AND ItemValue='RECALL' LIMIT 1)", (max,)).unwrap();
    assert_eq!(rows.len(), 1, "one commlog saved");
    assert_eq!(rows[0][1].as_i64(), pat);
    assert_eq!(rows[0][2].as_i64(), 3, "Phone");
    let db = &mut main(&mut h).session.db;
    db.execute("DELETE FROM securityloghash WHERE SecurityLogNum IN (SELECT SecurityLogNum FROM securitylog WHERE PermType=193 AND LogText='' AND PatNum=?)", (pat,)).unwrap();
    db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PermType=193 AND l.LogText='' AND l.PatNum=?", (pat,)).unwrap();
    db.execute("DELETE FROM commlog WHERE CommlogNum = ?", (rows[0][0].as_i64(),)).unwrap();
    h.run_steps(2);
}

#[test]
fn signals_from_other_workstations() {
    // Another workstation changes an appointment on the day shown: its signal makes the book read the day again.
    let mut h = started("cd-test-signals");
    h.run_steps(3);
    main(&mut h).last_signal = main(&mut h).session.signal_last().unwrap();
    let date = main(&mut h).schedule.date;
    h.run_steps(2);
    assert!(main(&mut h).schedule.day.is_some(), "the book is loaded");
    main(&mut h).session.db.execute(&format!("INSERT INTO signalod (DateViewing,SigDateTime,FKey,FKeyType,IType,RemoteRole,MsgValue) VALUES ('{}',NOW(),0,'Operatory',{},0,'')", date.format("%Y-%m-%d"), cd_model::InvalidType::Appointment.0), ()).unwrap();
    let num = main(&mut h).session.signal_last().unwrap();
    // Other workstations (or tests) may write signals too; reading takes at most 500 at a time, so poll until ours is read.
    for _ in 0..20 {
        main(&mut h).signals_read = std::time::Instant::now() - std::time::Duration::from_secs(3);
        h.step();
        if main(&mut h).last_signal >= num {
            break;
        }
    }
    assert!(main(&mut h).last_signal >= num, "the signal was read");
    main(&mut h).session.db.execute("DELETE FROM signalod WHERE SignalNum=?", (num,)).unwrap();
}

#[test]
fn perio_window() {
    // The Perio Chart for patient 17 (no exams in cdtest): Add makes an exam, typed values go into the first cells and
    // are saved on Close; then the exam is deleted again. Everything made is taken away after.
    let mut h = started("cd-test-perio");
    let clean = |m: &mut Main| {
        let db = &mut m.session.db;
        db.execute("DELETE FROM periomeasure WHERE PerioExamNum IN (SELECT PerioExamNum FROM perioexam WHERE PatNum=17)", ()).unwrap();
        db.execute("DELETE FROM perioexam WHERE PatNum=17", ()).unwrap();
    };
    clean(main(&mut h));
    // The user's two perio choices are saved on Close; put them back as they were after.
    let prefs_before = main(&mut h).session.db.rows("SELECT UserOdPrefNum FROM userodpref WHERE UserNum=1 AND FkeyType IN (8,19)", ()).unwrap().len();
    main(&mut h).open_perio(17).unwrap();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Add").click();
    h.run_steps(3);
    {
        let st = main(&mut h).perio.as_mut().expect("the perio chart");
        assert_eq!(st.v.chart.exams.len(), 1, "an exam was added");
        assert!(st.v.chart.allow_edit);
        let (c, r) = st.v.chart.sel[0];
        assert_eq!((c, r), (1, 5), "the first probing cell of tooth 1");
    }
    for n in ["3", "4", "5"] {
        // The perio window's keypad: the appointment panel's month calendar has day buttons with the same labels underneath.
        h.get_all_by_role_and_label(Role::Button, n).last().expect("the keypad button").click();
        h.run_steps(1);
    }
    {
        let st = main(&mut h).perio.as_ref().unwrap();
        assert_eq!(st.v.chart.cell_text(1, 5), "3");
        assert_eq!(st.v.chart.cell_text(2, 5), "4");
        assert_eq!(st.v.chart.cell_text(3, 5), "5");
        assert_eq!(st.v.chart.sel[0], (4, 5), "advanced to tooth 2");
    }
    click(&mut h, "Close");
    h.run_steps(3);
    assert!(main(&mut h).perio.is_none());
    let vals = main(&mut h)
        .session
        .db
        .rows("SELECT DBvalue,Bvalue,MBvalue FROM periomeasure WHERE SequenceType=4 AND IntTooth=1 AND PerioExamNum IN (SELECT PerioExamNum FROM perioexam WHERE PatNum=17)", ())
        .unwrap();
    assert_eq!((vals[0][0].as_i64(), vals[0][1].as_i64(), vals[0][2].as_i64()), (3, 4, 5), "saved on Close");
    clean(main(&mut h));
    if prefs_before == 0 {
        main(&mut h).session.db.execute("DELETE FROM userodpref WHERE UserNum=1 AND FkeyType IN (8,19)", ()).unwrap();
    }
}

#[test]
fn reports_window() {
    // Reports > Standard: the display reports by category, as the user's groups allow them.
    let mut h = started("cd-test-reports");
    main(&mut h).open_reports().unwrap();
    h.run_steps(2);
    let st = main(&mut h).reports.as_ref().unwrap();
    let names: Vec<&str> = st.list.categories.iter().map(|c| c.0).collect();
    assert_eq!(names[0], "Production and Income");
    assert!(st.list.categories[2].1.iter().any(|e| e.report.internal_name == "ODAgingAR"), "Aging of A/R is a monthly report");
    assert!(st.list.categories.iter().flat_map(|c| &c.1).all(|e| e.report.is_hidden == false));
    click(&mut h, "Close");
    h.run_steps(2);
    assert!(main(&mut h).reports.is_none());
}

#[test]
fn images_module() {
    // Images: a picture of patient 15 kept in its row (cdtest keeps files in the database) shows in its category;
    // Rotate R turns it, Info changes its description, Delete (after OK) removes it. Everything made is taken away.
    let mut h = started("cd-test-images");
    let mut png = vec![];
    image::RgbImage::from_pixel(8, 6, image::Rgb([30, 90, 200])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    {
        let db = &mut main(&mut h).session.db;
        db.execute("DELETE FROM document WHERE DocNum=99831", ()).unwrap();
        db.execute("INSERT INTO document (DocNum,Description,DateCreated,DocCategory,PatNum,FileName,ImgType,RawBase64,ToothNumbers,Note) VALUES (99831,'Zztest picture','2026-12-01 10:00:00',182,15,'zz.png',2,TO_BASE64(?),'','')", (png,)).unwrap();
    }
    main(&mut h).select_patient_num(15).unwrap();
    main(&mut h).switch_module(super::shell::Module::Images).unwrap();
    h.run_steps(4);
    {
        let st = main(&mut h).images.as_mut().expect("the module opened");
        assert!(st.v.rows.iter().any(|r| r.doc_num == 99831 && r.doc_category == 182), "listed in Photos");
        st.sel = Some(super::images::Sel::Doc(99831));
    }
    let ctx = h.ctx.clone();
    main(&mut h).images_load(&ctx).unwrap();
    h.run_steps(2);
    h.get_by_label("Rotate R").click();
    h.run_steps(3);
    let deg = main(&mut h).session.db.rows("SELECT DegreesRotated FROM document WHERE DocNum=99831", ()).unwrap()[0][0].as_f64();
    assert_eq!(deg, 90.0);
    h.get_by_label("Info").click();
    h.run_steps(3);
    main(&mut h).images.as_mut().unwrap().info.as_mut().expect("the info window").description = "Zztest renamed".into();
    h.run_steps(2);
    click(&mut h, "Save");
    h.run_steps(3);
    let d = main(&mut h).session.db.rows("SELECT Description FROM document WHERE DocNum=99831", ()).unwrap()[0][0].as_str();
    assert_eq!(d, "Zztest renamed");
    h.get_by_label("Delete").click();
    h.run_steps(3);
    click(&mut h, "OK");
    h.run_steps(3);
    let left = main(&mut h).session.db.rows("SELECT COUNT(*) FROM document WHERE DocNum=99831", ()).unwrap()[0][0].as_i64();
    assert_eq!(left, 0, "deleted");
    let db = &mut main(&mut h).session.db;
    db.execute("DELETE FROM document WHERE DocNum=99831", ()).unwrap();
}

#[test]
fn report_lists_window() {
    // Reports > Standard > Insurance Plans: its options window, OK, and the report in the viewer.
    let mut h = started("cd-test-reportlists");
    let max_log = main(&mut h).session.db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    main(&mut h).open_reports().unwrap();
    {
        let m = main(&mut h);
        let d = super::reports_lists::open("ODInsurancePlans", &mut m.session).expect("a Lists report").unwrap();
        m.reports.as_mut().unwrap().dialog = Some(d);
    }
    h.run_steps(2);
    let n = h.query_all_by_label("OK").count();
    let nb = h.query_all_by_role_and_label(Role::Button, "OK").count();
    assert!(nb > 0, "OK nodes {n} buttons {nb}");
    click(&mut h, "OK");
    h.run_steps(3);
    let st = main(&mut h).reports.as_ref().unwrap();
    let out = st.output.clone().unwrap_or_else(|| panic!("the report; dialog open: {}, notice {:?}, ok nodes {n}/{nb}", st.dialog.is_some(), st.notice));
    assert_eq!(out.title, "Insurance Plan List");
    assert!(out.footer.iter().any(|f| f.starts_with("Total: ")));
    // A Birthdays range over a year is refused with 24.3's message.
    let e = main(&mut h).session.rpt_birthdays("1/1/2026", "1/1/2027").unwrap_err();
    assert_eq!(e.0, "Date range must not exceed 1 year.");
    // Its "report run" audit entry, with its hash.
    main(&mut h).session.db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=22 AND l.LogText='Insurance Plans report run.'", (max_log,)).unwrap();
}

#[test]
fn reports_daily_windows() {
    // Reports > Standard: Today runs Production and Income at once; Adjustments opens its options and OK shows the
    // report. Only Reports audit rows are written (removed again after).
    let mut h = started("cd-test-rptdaily");
    let max = main(&mut h).session.db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    main(&mut h).open_reports().unwrap();
    {
        let m = main(&mut h);
        let d = super::reports_daily::open("ODToday", &mut m.session).expect("in this group").expect("opens");
        m.reports.as_mut().unwrap().dialog = Some(d);
    }
    h.run_steps(3);
    {
        let st = main(&mut h).reports.as_ref().unwrap();
        assert!(st.dialog.is_none(), "Today closes its window after running");
        assert_eq!(st.output.as_ref().expect("the report").title, "Daily Production and Income");
        main(&mut h).reports.as_mut().unwrap().output = None;
    }
    {
        let m = main(&mut h);
        let d = super::reports_daily::open("ODAdjustments", &mut m.session).unwrap().unwrap();
        m.reports.as_mut().unwrap().dialog = Some(d);
    }
    h.run_steps(2);
    click(&mut h, "OK");
    h.run_steps(3);
    {
        let st = main(&mut h).reports.as_ref().unwrap();
        let out = st.output.as_ref().expect("the adjustments report");
        assert_eq!(out.title, "Daily Adjustments");
        assert_eq!(out.subtitles[2], "All Providers");
    }
    // Routing slips have their own window now (reports_routing.rs; covered by sheets_fill's rx_routing_test).
    assert!(super::reports_daily::open("ODRoutingSlips", &mut main(&mut h).session).is_none(), "routing slips aren't a daily options window");
    let db = &mut main(&mut h).session.db;
    db.execute("DELETE h FROM securityloghash h JOIN securitylog l ON l.SecurityLogNum=h.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=22 AND l.LogText IN ('Adjustments report run.','Production and Income report run for today.')", (max,)).unwrap();
    db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=22 AND l.LogText IN ('Adjustments report run.','Production and Income report run for today.')", (max,)).unwrap();
}

#[test]
fn report_monthly_window() {
    // Reports > Standard > Aging of A/R: its options window, OK, and the report in the viewer.
    let mut h = started("cd-test-reportmonthly");
    let max_log = main(&mut h).session.db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    main(&mut h).open_reports().unwrap();
    {
        let m = main(&mut h);
        let d = super::reports_monthly::open("ODAgingAR", &mut m.session).expect("a Monthly report").unwrap();
        m.reports.as_mut().unwrap().dialog = Some(d);
    }
    h.run_steps(3);
    let nb = h.query_all_by_role_and_label(Role::Button, "OK").count();
    h.query_all_by_role_and_label(Role::Button, "OK").last().expect("the OK button").scroll_to_me();
    h.run_steps(3);
    h.query_all_by_role_and_label(Role::Button, "OK").last().expect("the OK button").click();
    h.run_steps(5);
    let st = main(&mut h).reports.as_ref().unwrap();
    let out = st.output.clone().unwrap_or_else(|| panic!("the report; dialog open: {}, notice {:?}, OK buttons {nb}", st.dialog.is_some(), st.notice));
    assert_eq!(out.title, "AGING OF ACCOUNTS RECEIVABLE");
    // Not built: no window.
    assert!(super::reports_monthly::open("ODCustomAging", &mut main(&mut h).session).is_none());
    // Capitation without a carrier is refused with 24.3's message.
    let m = main(&mut h);
    let mut o = m.session.rpt_capitation_defaults();
    o.carrier.clear();
    let e = m.session.rpt_capitation(&o).unwrap_err();
    assert_eq!(e.0, "Carrier can not be blank. Please input a value for carrier.");
    // Its "report run" audit entry, with its hash.
    main(&mut h).session.db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=22 AND l.LogText='Aging of A/R report run.'", (max_log,)).unwrap();
}

#[test]
fn definitions_window() {
    // Setup > Definitions: opens on Account Colors; an account quick charge (procedure T1356) is added through the edit window, then deleted.
    let mut h = started("cd-test-defs");
    main(&mut h).session.db.execute("DELETE FROM definition WHERE Category=37 AND ItemName LIKE 'Zztest%'", ()).unwrap();
    {
        let m = main(&mut h);
        m.session.defs_open().unwrap();
    }
    h.run_steps(2);
    let s = &mut main(&mut h).session;
    let o = cd_core::setup_core::defs::cat_options(cd_model::DefCat(37));
    let d = s.def_new(cd_model::DefCat(37)).unwrap();
    let mut e = s.def_edit_open(d, &o, true).unwrap();
    e.name = "Zztest supplies".into();
    e.value = "T1356".into();
    assert!(s.def_edit_save(&mut e, false).unwrap().is_empty());
    let rows = s.defs_rows(&o).unwrap();
    let r = rows.iter().find(|r| r.def.item_name == "Zztest supplies").expect("added");
    let e = s.def_edit_open(r.def.clone(), &o, false).unwrap();
    s.def_delete(&e).unwrap();
    assert!(s.defs_rows(&o).unwrap().iter().all(|r| r.def.item_name != "Zztest supplies"));
    s.db.execute("DELETE FROM definition WHERE Category=37 AND ItemName LIKE 'Zztest%'", ()).unwrap();
}

#[test]
fn setup_insurance_windows() {
    // Setup > Family / Insurance: the categories window opens; a filing code is added and deleted again.
    let mut h = started("cd-test-setupins");
    main(&mut h).session.db.execute("DELETE FROM insfilingcode WHERE Descript='Zztest code'", ()).unwrap();
    main(&mut h).open_ins_cats();
    h.run_steps(2);
    assert!(main(&mut h).setup_ins.cats_open(), "{:?}", main(&mut h).setup_ins.notice);
    click(&mut h, "Close");
    h.run_steps(2);
    assert!(!main(&mut h).setup_ins.cats_open());
    main(&mut h).open_filing_codes();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Add").click();
    h.run_steps(2);
    assert!(main(&mut h).setup_ins.code_edit_fields("Zztest code", "ZQ"));
    h.run_steps(2);
    click(&mut h, "Save");
    h.run_steps(3);
    assert!(!main(&mut h).setup_ins.code_edit_is_open(), "saved: {:?}", main(&mut h).setup_ins.notice);
    let rows = main(&mut h).session.db.rows("SELECT InsFilingCodeNum,ItemOrder FROM insfilingcode WHERE Descript='Zztest code'", ()).unwrap();
    assert_eq!(rows.len(), 1);
    let n = main(&mut h).session.db.rows("SELECT COUNT(*) FROM insfilingcode", ()).unwrap()[0][0].as_i64();
    assert_eq!(rows[0][1].as_i64(), n - 1, "added at the end");
    click(&mut h, "Close");
    h.run_steps(2);
    assert!(!main(&mut h).setup_ins.codes_open());
    main(&mut h).session.db.execute("DELETE FROM insfilingcode WHERE Descript='Zztest code'", ()).unwrap();
}

#[test]
fn setup_employees_and_practice() {
    // Lists > Employees: an employee added and deleted again; Setup > Practice opens with the office's values and
    // Cancel leaves them alone (only 24.3's "Practice Info" entry is written).
    let mut h = started("cd-test-setupprovs");
    main(&mut h).session.db.execute("DELETE FROM employee WHERE LName='Zztest'", ()).unwrap();
    let v = main(&mut h).session.employees_open().unwrap();
    main(&mut h).setup_provs.employees = Some(v);
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Add").click();
    h.run_steps(3);
    main(&mut h).setup_provs.employee.as_mut().expect("the Employee window").emp.l_name = "Zztest".into();
    h.run_steps(2);
    click(&mut h, "Save");
    h.run_steps(3);
    let num = main(&mut h).session.db.rows("SELECT EmployeeNum FROM employee WHERE LName='Zztest'", ()).unwrap()[0][0].as_i64();
    assert!(main(&mut h).setup_provs.employee.is_none(), "saved");
    main(&mut h).session.employee_delete(num).unwrap();
    {
        let m = main(&mut h);
        let v = m.setup_provs.employees.as_mut().unwrap();
        m.session.employees_refresh(v).unwrap();
        assert!(v.all.iter().all(|e| e.employee_num != num));
    }
    click(&mut h, "Close");
    h.run_steps(3);
    assert!(main(&mut h).setup_provs.employees.is_none());
    let title = main(&mut h).session.db.pref("PracticeTitle").unwrap().unwrap_or_default();
    let p = main(&mut h).session.practice_open().unwrap();
    assert_eq!(p.title, title);
    main(&mut h).setup_provs.practice = Some(p);
    h.run_steps(2);
    click(&mut h, "Cancel");
    h.run_steps(3);
    assert!(main(&mut h).setup_provs.practice.is_none());
    assert_eq!(main(&mut h).session.db.pref("PracticeTitle").unwrap().unwrap_or_default(), title);
}

#[test]
fn setup_appointments_windows() {
    // Setup > Appointments: Operatories, Appointment Types and Recall Types open with cdtest's rows and close without
    // changing anything (closing the operatories writes only its signal, which is taken away again).
    let mut h = started("cd-test-setupappts");
    let max_sig = main(&mut h).session.db.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
    let before = main(&mut h).session.db.rows("SELECT OperatoryNum,ItemOrder,OpName FROM operatory ORDER BY 1", ()).unwrap().len();
    {
        let m = main(&mut h);
        m.setup_appts.ops = Some(m.session.ops_setup_open().unwrap());
        assert_eq!(m.setup_appts.ops.as_ref().unwrap().rows().len(), before);
    }
    h.run_steps(3);
    press(&mut h, "Close");
    h.run_steps(3);
    assert!(main(&mut h).setup_appts.ops.is_none(), "closed; notice {:?}", main(&mut h).setup_appts.notice);
    {
        let m = main(&mut h);
        m.setup_appts.types = Some(m.session.appt_types_open().unwrap());
    }
    h.run_steps(3);
    press(&mut h, "Close");
    h.run_steps(3);
    assert!(main(&mut h).setup_appts.types.is_none());
    {
        let m = main(&mut h);
        let v = m.session.recall_types_open().unwrap();
        assert!(v.rows.iter().any(|r| r[1] == "Prophy"), "the special Prophy type");
        m.setup_appts.recalls = Some(v);
    }
    h.run_steps(3);
    press(&mut h, "Close");
    h.run_steps(3);
    assert!(main(&mut h).setup_appts.recalls.is_none(), "unchanged, so no synch question");
    let after = main(&mut h).session.db.rows("SELECT OperatoryNum,ItemOrder,OpName FROM operatory ORDER BY 1", ()).unwrap().len();
    assert_eq!(before, after);
    main(&mut h).session.db.execute("DELETE FROM signalod WHERE SignalNum>? AND IType=27 AND FKey=0", (max_sig,)).unwrap();
}

#[test]
fn setup_fees_windows() {
    // Lists > Procedure Codes with a fixture fee schedule in column 1: a fee typed into the grid is saved when the
    // window closes (with its two audit entries); Setup > Fee Schedules adds and renames a schedule. Fixture rows
    // (fee schedules 9690-9699 and their fees) are removed before and after.
    let mut h = started("cd-test-setupfees");
    let clean = |m: &mut Main| {
        let db = &mut m.session.db;
        db.execute("DELETE FROM fee WHERE FeeSched BETWEEN 9690 AND 9699", ()).unwrap();
        db.execute("DELETE FROM feesched WHERE FeeSchedNum BETWEEN 9690 AND 9699 OR Description LIKE 'Zztest%'", ()).unwrap();
    };
    clean(main(&mut h));
    let max = main(&mut h).session.db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    main(&mut h).session.db.execute("INSERT INTO feesched (FeeSchedNum,Description,FeeSchedType,ItemOrder,IsHidden,IsGlobal,SecUserNumEntry,SecDateEntry) VALUES (9690,'Zztest Sched',0,(SELECT n FROM (SELECT IFNULL(MAX(ItemOrder),0)+1 n FROM feesched) x),0,1,0,'2026-01-01')", ()).unwrap();
    let code = main(&mut h).session.db.rows("SELECT CodeNum FROM procedurecode WHERE ProcCode='T1356'", ()).unwrap()[0][0].as_i64();
    {
        let m = main(&mut h);
        let mut v = m.session.proc_codes_open().unwrap();
        m.session.proc_codes_set_column(&mut v, 0, cd_core::setup_fees::FeeColumn { fee_sched: 9690, prov: 0, clinic: 0, ..Default::default() }).unwrap();
        let shown = m.session.proc_codes_edit_fee(&mut v, code, 0, "123.4").unwrap();
        assert_eq!(shown, "123.40");
        assert!(v.needs_synch);
        m.setup_fees.codes = Some(v);
    }
    h.run_steps(3);
    assert!(h.query_all_by_label("Fee Schedules").count() > 0, "the window is drawn");
    {
        // Closing (FormProcedures_Closing): the typed fee is saved.
        let m = main(&mut h);
        let mut v = m.setup_fees.codes.take().unwrap();
        m.session.proc_codes_close(&mut v).unwrap();
    }
    let amt = main(&mut h).session.db.rows("SELECT Amount FROM fee WHERE FeeSched=9690 AND CodeNum=?", (code,)).unwrap()[0][0].as_f64();
    assert_eq!(amt, 123.4, "saved on close");
    // Fee Schedules: rename the fixture.
    {
        let m = main(&mut h);
        let mut v = m.session.fee_scheds_open().unwrap();
        let mut e = m.session.fee_sched_edit_open(&v, Some(9690));
        e.description = "Zztest Renamed".into();
        m.session.fee_sched_save(&mut v, &mut e).unwrap();
        assert!(v.rows().iter().any(|r| r.1[0] == "Zztest Renamed"));
        m.session.fee_scheds_close(&v).unwrap();
    }
    let log = main(&mut h).session.db.rows("SELECT COUNT(*) FROM securitylog WHERE PermType=92 AND LogText='EDIT Fee Schedule: \"Zztest Sched\" to \"Zztest Renamed\"' AND SecurityLogNum > ?", (max,)).unwrap()[0][0].as_i64();
    assert_eq!(log, 1);
    let m = main(&mut h);
    // Only this test's own entries: fee schedule edits and fee edits naming the fixture, and "Fee changed" rows
    // written after it started.
    let mine = "(l.PermType IN (64,92) AND l.LogText LIKE '%Zztest%') OR (l.PermType=154 AND l.LogText='Fee changed' AND l.SecurityLogNum>?)";
    m.session.db.execute(&format!("DELETE h FROM securityloghash h JOIN securitylog l ON l.SecurityLogNum=h.SecurityLogNum WHERE {mine}"), (max,)).unwrap();
    m.session.db.execute(&format!("DELETE l FROM securitylog l WHERE {mine}"), (max,)).unwrap();
    clean(m);
}

#[test]
fn setup_providers_window() {
    // Lists > Providers: the list shows cdtest's providers; Add makes a provider (put after the selected row), saved
    // with its default license row and audit entry; everything made is taken away again.
    let mut h = started("cd-test-providers");
    let clean = |m: &mut Main| {
        let nums: Vec<i64> = m.session.db.rows("SELECT ProvNum FROM provider WHERE Abbr='ZZTP'", ()).unwrap().iter().map(|r| r[0].as_i64()).collect();
        for n in nums {
            m.session.db.execute("DELETE FROM providerclinic WHERE ProvNum=?", (n,)).unwrap();
            m.session.db.execute("DELETE FROM provider WHERE ProvNum=?", (n,)).unwrap();
        }
    };
    clean(main(&mut h));
    let orders: Vec<(i64, i64)> = main(&mut h).session.db.rows("SELECT ProvNum,ItemOrder FROM provider ORDER BY ProvNum", ()).unwrap().iter().map(|r| (r[0].as_i64(), r[1].as_i64())).collect();
    main(&mut h).open_providers();
    h.run_steps(3);
    let n = main(&mut h).setup_provs.providers.list.as_ref().expect("the list").grid().len();
    assert!(n >= 4, "cdtest's providers");
    press(&mut h, "Add");
    h.run_steps(3);
    main(&mut h).setup_provs.providers.edit.as_mut().expect("the provider window").p.abbr = "ZZTP".into();
    h.run_steps(2);
    press(&mut h, "Save");
    h.run_steps(3);
    let m = main(&mut h);
    assert!(m.setup_provs.providers.edit.is_none(), "saved");
    let num = m.session.db.rows("SELECT ProvNum FROM provider WHERE Abbr='ZZTP'", ()).unwrap()[0][0].as_i64();
    let lic = m.session.db.rows("SELECT COUNT(*) FROM providerclinic WHERE ProvNum=? AND ClinicNum=0", (num,)).unwrap()[0][0].as_i64();
    assert_eq!(lic, 1, "the default license row");
    clean(m);
    for (p, o) in orders {
        m.session.db.execute("UPDATE provider SET ItemOrder=? WHERE ProvNum=?", (o, p)).unwrap();
    }
    m.session.db.execute("DELETE FROM securityloghash WHERE SecurityLogNum IN (SELECT SecurityLogNum FROM securitylog WHERE PermType=? AND LogText='Provider: ZZTP added.')", (cd_model::EnumPermType::ProviderAdd.0,)).unwrap();
    m.session.db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.PermType=? AND l.LogText='Provider: ZZTP added.'", (cd_model::EnumPermType::ProviderAdd.0,)).unwrap();
    h.run_steps(1);
    press(&mut h, "Close");
    h.run_steps(3);
    assert!(main(&mut h).setup_provs.providers.list.is_none());
}
// Lists > Insurance Carriers and Insurance Plans. Meant to sit next to the tests in crates/cd-app/src/app/tests.rs (it
// uses that file's started/click/main helpers).
#[test]
fn setup_carriers_and_plans() {
    // A carrier is added in the carrier window and deleted again; Insurance Plans opens, gets every plan and closes.
    // Only rows this test wrote are removed afterwards.
    let mut h = started("cd-test-setupcar");
    let q = |h: &mut Ui, sql: &str| main(h).session.db.rows(sql, ()).unwrap()[0][0].as_i64();
    let ml = q(&mut h, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    let me = q(&mut h, "SELECT IFNULL(MAX(InsEditLogNum),0) FROM inseditlog");
    let mg = q(&mut h, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
    main(&mut h).open_carriers();
    h.run_steps(2);
    assert!(main(&mut h).setup_ins.carriers.is_some(), "{:?}", main(&mut h).setup_ins.notice);
    let shown = main(&mut h).setup_ins.carriers.as_ref().unwrap().rows.len();
    assert!(shown > 0, "the carriers are listed");
    h.get_by_role_and_label(Role::Button, "Add").click();
    h.run_steps(2);
    {
        let e = main(&mut h).setup_ins.carriers.as_mut().unwrap().edit.as_mut().expect("the carrier window");
        assert!(e.is_new);
        e.carrier.carrier_name = "Zztest Carrier".into();
        e.carrier.phone = cd_core::setup_ins::phone_auto_format("5035550101");
    }
    h.run_steps(1);
    click(&mut h, "Save");
    h.run_steps(3);
    assert!(main(&mut h).setup_ins.carriers.as_ref().unwrap().edit.is_none(), "saved: {:?}", main(&mut h).setup_ins.notice);
    let rows = main(&mut h).session.db.rows("SELECT CarrierNum,Phone FROM carrier WHERE CarrierName='Zztest Carrier'", ()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1].as_str(), "(503)555-0101");
    let num = rows[0][0].as_i64();
    assert_eq!(q(&mut h, &format!("SELECT COUNT(*) FROM inseditlog WHERE InsEditLogNum>{me} AND FKey={num} AND OldValue='NEW'")), 1);
    assert_eq!(q(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{ml} AND PermType=58")), 2);
    // Open it again and delete it (Delete asks first).
    let e = main(&mut h).session.carrier_open(num).unwrap();
    main(&mut h).setup_ins.carriers.as_mut().unwrap().edit = Some(e);
    h.run_steps(2);
    click(&mut h, "Delete");
    h.run_steps(2);
    click(&mut h, "OK");
    h.run_steps(3);
    assert_eq!(q(&mut h, "SELECT COUNT(*) FROM carrier WHERE CarrierName='Zztest Carrier'"), 0, "{:?}", main(&mut h).setup_ins.notice);
    click(&mut h, "Close");
    h.run_steps(2);
    assert!(main(&mut h).setup_ins.carriers.is_none());
    main(&mut h).open_plans();
    h.run_steps(2);
    // Other tests add and remove their own plans meanwhile, so list and count again until both agree.
    let (mut n, mut count) = (-1, -2);
    for _ in 0..5 {
        click(&mut h, "Get All");
        h.run_steps(2);
        n = main(&mut h).setup_ins.plans.as_ref().expect("the plans window").rows.len() as i64;
        count = q(&mut h, "SELECT COUNT(*) FROM insplan WHERE IsHidden=0");
        if n == count {
            break;
        }
    }
    assert_eq!(n, count, "every visible plan");
    click(&mut h, "Close");
    h.run_steps(2);
    assert!(main(&mut h).setup_ins.plans.is_none());
    let db = &mut main(&mut h).session.db;
    db.execute(&format!("DELETE FROM inseditlog WHERE InsEditLogNum>{me} AND LogType=1 AND FKey={num}"), ()).unwrap();
    db.execute(&format!("DELETE h FROM securityloghash h JOIN securitylog l ON l.SecurityLogNum=h.SecurityLogNum WHERE l.SecurityLogNum>{ml} AND l.PermType IN (58,224)"), ()).unwrap();
    db.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{ml} AND l.PermType IN (58,224)"), ()).unwrap();
    db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{mg} AND IType=8 AND FKey=0"), ()).unwrap();
}
#[test]
fn setup_security_window() {
    // Setup > Security: the users list and its filters, the User Groups tab with a group's permission tree, and
    // Global Security Settings opened and cancelled. Nothing is saved (closing writes 24.3's Security signal).
    let mut h = started("cd-test-setupsecurity");
    let v = main(&mut h).session.security_open().unwrap();
    main(&mut h).setup_security.view = Some(v);
    h.run_steps(3);
    assert!(h.query_by_label("Admin").is_some(), "the Admin user is listed");
    {
        let v = main(&mut h).setup_security.view.as_mut().unwrap();
        v.search = "adm".into();
        assert_eq!(v.user_rows().len(), 1);
        v.search.clear();
        v.filter = 1;
        assert!(v.user_rows().iter().all(|r| r.1[0] == "Doctor"), "providers only");
        v.filter = 0;
    }
    click(&mut h, "User Groups");
    {
        let v = main(&mut h).setup_security.view.as_mut().unwrap();
        v.selected_group = Some(1);
        let t = v.tree(&[1]);
        assert!(t.iter().any(|r| r.text == "Security Admin" && r.status == 2), "the admin group has Security Admin");
    }
    h.run_steps(3);
    assert!(h.query_all_by_label("Set All").count() == 1, "one group: the tree can be edited");
    click(&mut h, "Global Security Settings");
    assert!(main(&mut h).setup_security.global.is_some());
    press(&mut h, "Cancel");
    assert!(main(&mut h).setup_security.global.is_none());
    // The Security window's Close (other screens behind it have their own).
    let n = h.query_all_by_role_and_label(Role::Button, "Close").count();
    for i in (0..n).rev() {
        if main(&mut h).setup_security.view.is_none() {
            break;
        }
        h.query_all_by_role_and_label(Role::Button, "Close").nth(i).unwrap().click();
        h.run_steps(4);
    }
    assert!(main(&mut h).setup_security.view.is_none());
}

#[test]
fn setup_quick_paste_window() {
    // Setup > Quick Paste Notes: opens with cdtest's categories and notes; a note added to the first category and saved
    // is in the table, then removed again (the cdtest rows are left as found).
    let mut h = started("cd-test-quickpaste");
    let db_notes = main(&mut h).session.db.rows("SELECT COUNT(*) FROM quickpastenote", ()).unwrap()[0][0].as_i64();
    let max_note = main(&mut h).session.db.rows("SELECT IFNULL(MAX(QuickPasteNoteNum),0) FROM quickpastenote", ()).unwrap()[0][0].as_i64();
    let max_log = main(&mut h).session.db.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
    let max_sig = main(&mut h).session.db.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
    let saved: Vec<(i64, i64)> = main(&mut h).session.db.rows("SELECT QuickPasteNoteNum,ItemOrder FROM quickpastenote", ()).unwrap().iter().map(|r| (r[0].as_i64(), r[1].as_i64())).collect();
    {
        let m = main(&mut h);
        let v = m.session.quick_paste_open().unwrap();
        assert_eq!(v.notes.len() as i64, db_notes);
        m.setup_clinical.quick_paste = Some(v);
    }
    h.run_steps(3);
    {
        let v = main(&mut h).setup_clinical.quick_paste.as_mut().unwrap();
        v.select_cat(0);
        v.note_sel = None;
        let cat = v.cats[0].quick_paste_cat_num;
        v.add_note(cd_model::QuickPasteNote { quick_paste_cat_num: cat, abbreviation: "zzqp".into(), note: "Zztest quick paste".into(), ..Default::default() });
    }
    h.run_steps(2);
    press(&mut h, "Save");
    h.run_steps(3);
    assert!(main(&mut h).setup_clinical.quick_paste.is_none(), "closed");
    let db = &mut main(&mut h).session.db;
    let n = db.rows("SELECT COUNT(*) FROM quickpastenote WHERE Note='Zztest quick paste'", ()).unwrap()[0][0].as_i64();
    assert_eq!(n, 1, "saved");
    // Put cdtest back: the new note, the item orders, our audit entry and signal.
    db.execute("DELETE FROM quickpastenote WHERE QuickPasteNoteNum>?", (max_note,)).unwrap();
    for (num, order) in saved {
        db.execute("UPDATE quickpastenote SET ItemOrder=? WHERE QuickPasteNoteNum=?", (order, num)).unwrap();
    }
    db.execute("DELETE h FROM securityloghash h JOIN securitylog l USING(SecurityLogNum) WHERE l.SecurityLogNum>? AND l.PermType=60", (max_log,)).unwrap();
    db.execute("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>? AND l.PermType=60", (max_log,)).unwrap();
    db.execute("DELETE FROM signalod WHERE SignalNum>? AND IType=18", (max_sig,)).unwrap();
}
// Setup > Appointments > Appointment Views, driven on screen. Uses tests.rs' helpers (started, main, press, click).
// Paste into crates/cd-app/src/app/tests.rs.

#[test]
fn setup_appointment_views() {
    // Add a view (it is saved at once), name it, pick an operatory, a provider and an element, Save: the appointment
    // book shows that view with its one column and rows per increment. Open it again, Delete (after "Delete this
    // view?"), Close: the Views signal. Cancel on a second new view takes its row away again. cdtest's views are
    // checked unchanged; the signal and any left-over rows above the recorded maxima are removed.
    let mut h = started("cd-test-setupviews");
    let q = |m: &mut Main, sql: &str| m.session.db.rows(sql, ()).unwrap()[0][0].as_i64();
    let (max_view, max_item, max_sig) = {
        let m = main(&mut h);
        (
            q(m, "SELECT IFNULL(MAX(ApptViewNum),0) FROM apptview"),
            q(m, "SELECT IFNULL(MAX(ApptViewItemNum),0) FROM apptviewitem"),
            q(m, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod"),
        )
    };
    let snap = |m: &mut Main| {
        let mut out = String::new();
        for r in m.session.db.rows_text("SELECT CONCAT_WS('|',ApptViewNum,Description,ItemOrder,RowsPerIncr,ApptTimeScrollStart) FROM apptview ORDER BY 1").unwrap() {
            out += &r[0].as_str();
        }
        for r in m.session.db.rows_text("SELECT CONCAT_WS('|',ApptViewItemNum,ApptViewNum,OpNum,ProvNum,ElementDesc,ElementOrder,ElementColor,ElementAlignment) FROM apptviewitem ORDER BY 1").unwrap() {
            out += &r[0].as_str();
        }
        out
    };
    let before = snap(main(&mut h));
    // Whatever happens, the rows the test made are taken away again.
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    {
        let m = main(&mut h);
        m.setup_appts.views = Some(m.session.views_setup_open().unwrap());
    }
    h.run_steps(3);
    assert!(h.query_all_by_label("F1-All").count() > 0, "the list shows the views with their F keys");
    press(&mut h, "Add");
    h.run_steps(3);
    let num = main(&mut h).setup_appts.view_edit.as_ref().expect("the view window").view.appt_view_num;
    assert!(num > max_view, "Add saves the new view at once");
    {
        let e = main(&mut h).setup_appts.view_edit.as_mut().unwrap();
        e.description = "Zztest View".into();
        e.rows_per_incr = "2".into();
        e.ops_sel[0] = true;
        e.provs_sel[0] = true;
    }
    h.run_steps(2);
    press(&mut h, "Save");
    assert_eq!(main(&mut h).setup_appts.notice.as_deref(), Some("At least one row type must be displayed."));
    main(&mut h).setup_appts.notice = None;
    h.run_steps(2);
    // An available row, then the arrow that shows it.
    h.query_all_by_label("Address").last().expect("Address in Available Rows").scroll_to_me();
    h.run_steps(2);
    h.query_all_by_label("Address").last().expect("Address in Available Rows").click();
    h.run_steps(2);
    press(&mut h, ">>");
    assert_eq!(main(&mut h).setup_appts.view_edit.as_ref().unwrap().rows(cd_core::setup_appts::views::Area::Main).len(), 1);
    press(&mut h, "Save");
    assert!(main(&mut h).setup_appts.view_edit.is_none(), "saved; notice {:?}", main(&mut h).setup_appts.notice);
    assert!(h.query_all_by_label("F4-Zztest View").count() > 0);
    {
        // The appointment book draws the saved view.
        let m = main(&mut h);
        let day = m.session.schedule(chrono::Local::now().date_naive(), Some(num)).unwrap();
        assert_eq!(day.view, num);
        assert_eq!(day.columns.len(), 1);
        assert_eq!(day.rows_per_incr, 2);
        assert!(day.views.iter().any(|v| v.1 == "Zztest View"));
        let items = m.session.db.rows(&format!("SELECT COUNT(*) FROM apptviewitem WHERE ApptViewNum={num}"), ()).unwrap()[0][0].as_i64();
        assert_eq!(items, 3, "one operatory, one provider, one element");
    }
    {
        let m = main(&mut h);
        let v = m.setup_appts.views.as_ref().unwrap();
        let i = v.views.iter().position(|x| x.appt_view_num == num).unwrap();
        let e = m.session.view_open(v, i).unwrap();
        m.setup_appts.view_edit = Some(e);
    }
    h.run_steps(3);
    press(&mut h, "Delete");
    assert!(h.query_all_by_label("Delete this view?").count() > 0);
    press(&mut h, "OK");
    h.run_steps(2);
    assert!(main(&mut h).setup_appts.view_edit.is_none());
    assert_eq!(q(main(&mut h), &format!("SELECT COUNT(*) FROM apptview WHERE ApptViewNum={num}")), 0);
    // Add, then close the window: the new view is taken out again.
    press(&mut h, "Add");
    h.run_steps(3);
    let num2 = main(&mut h).setup_appts.view_edit.as_ref().unwrap().view.appt_view_num;
    {
        // The window's close box.
        let m = main(&mut h);
        let mut v = m.setup_appts.views.take().unwrap();
        let e = m.setup_appts.view_edit.take().unwrap();
        m.session.view_delete(&mut v, &e).unwrap();
        m.setup_appts.views = Some(v);
    }
    assert_eq!(q(main(&mut h), &format!("SELECT COUNT(*) FROM apptview WHERE ApptViewNum={num2}")), 0);
    h.run_steps(3);
    press(&mut h, "Close");
    h.run_steps(3);
    assert!(main(&mut h).setup_appts.views.is_none());
    assert_eq!(q(main(&mut h), &format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{max_sig} AND IType=6")), 1, "the Views signal");
    }));
    {
        let m = main(&mut h);
        let db = &mut m.session.db;
        db.execute(&format!("DELETE FROM signalod WHERE SignalNum>{max_sig} AND IType IN (5,6) AND FKey=0"), ()).unwrap();
        db.execute(&format!("DELETE FROM apptviewitem WHERE ApptViewItemNum>{max_item}"), ()).unwrap();
        db.execute(&format!("DELETE FROM apptview WHERE ApptViewNum>{max_view}"), ()).unwrap();
    }
    if let Err(e) = run {
        std::panic::resume_unwind(e);
    }
    assert_eq!(snap(main(&mut h)), before, "cdtest's views unchanged");
}
// Lists > Insurance Plans > a plan's window. Meant to sit next to the tests in crates/cd-app/src/app/tests.rs (it uses
// that file's started/click/press/main helpers).
#[test]
fn setup_plan_window() {
    // A fixture plan 9802 (a copy of plan 12 with its benefits as 9821-9838) is opened from the plans list, its group
    // name changed and a benefit removed; the benefits window opens and is cancelled; Save writes the plan, the benefit
    // delete, their insurance edit log and the audit entry. Only rows this test wrote are removed afterwards.
    let mut h = started("cd-test-setupplan");
    let q = |h: &mut Ui, sql: &str| main(h).session.db.rows(sql, ()).unwrap()[0][0].as_i64();
    assert_eq!(q(&mut h, "SELECT COUNT(*) FROM insplan WHERE PlanNum=9802"), 0, "plan 9802 is free");
    assert_eq!(q(&mut h, "SELECT COUNT(*) FROM benefit WHERE BenefitNum BETWEEN 9821 AND 9838"), 0, "benefits 9821-9838 are free");
    let ml = q(&mut h, "SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog");
    let me = q(&mut h, "SELECT IFNULL(MAX(InsEditLogNum),0) FROM inseditlog");
    {
        let db = &mut main(&mut h).session.db;
        db.execute("CREATE TEMPORARY TABLE pl_tp AS SELECT * FROM insplan WHERE PlanNum=12", ()).unwrap();
        db.execute("UPDATE pl_tp SET PlanNum=9802, GroupName='PLKIT', GroupNum='PL-K'", ()).unwrap();
        db.execute("INSERT INTO insplan SELECT * FROM pl_tp", ()).unwrap();
        db.execute("CREATE TEMPORARY TABLE pl_tb AS SELECT * FROM benefit WHERE PlanNum=12", ()).unwrap();
        db.execute("UPDATE pl_tb SET BenefitNum=BenefitNum-97+9821, PlanNum=9802", ()).unwrap();
        db.execute("INSERT INTO benefit SELECT * FROM pl_tb", ()).unwrap();
        db.execute("DROP TEMPORARY TABLE pl_tp", ()).unwrap();
        db.execute("DROP TEMPORARY TABLE pl_tb", ()).unwrap();
    }
    main(&mut h).open_plans();
    h.run_steps(2);
    {
        let m = main(&mut h);
        let w = m.setup_ins.plans.as_mut().expect("the plans window");
        w.filter.plan_num = "9802".into();
        w.rows = m.session.ins_plans_list(&w.filter).unwrap();
        assert_eq!(w.rows.len(), 1);
        assert_eq!(w.rows[0].plan_num, 9802);
        // What a double click on the row does.
        w.plan = Some(crate::app::setup_ins::plan::open(&mut m.session, 9802).unwrap());
    }
    h.run_steps(3);
    assert!(h.query_by_label("Edit Insurance Plan").is_some(), "the plan window shows");
    let n = main(&mut h).setup_ins.plans.as_ref().unwrap().plan.as_ref().unwrap().e.benefits.len();
    assert_eq!(n, 18);
    click(&mut h, "Edit Benefits");
    h.run_steps(2);
    assert!(main(&mut h).setup_ins.plans.as_ref().unwrap().plan.as_ref().unwrap().benefits_open(), "the benefits window");
    press(&mut h, "Cancel");
    h.run_steps(2);
    {
        let p = main(&mut h).setup_ins.plans.as_mut().unwrap().plan.as_mut().expect("the plan window stays open");
        assert!(!p.benefits_open());
        p.e.plan.group_name = "PLKIT2".into();
        p.e.benefits.remove(0);
    }
    h.run_steps(1);
    press(&mut h, "Save");
    h.run_steps(3);
    let notice = main(&mut h).setup_ins.notice.clone();
    assert!(main(&mut h).setup_ins.plans.as_ref().unwrap().plan.is_none(), "saved and closed: {notice:?}");
    let name = main(&mut h).session.db.rows("SELECT GroupName FROM insplan WHERE PlanNum=9802", ()).unwrap()[0][0].as_str();
    assert_eq!(name, "PLKIT2");
    assert_eq!(q(&mut h, "SELECT COUNT(*) FROM benefit WHERE PlanNum=9802"), 17);
    assert_eq!(q(&mut h, &format!("SELECT COUNT(*) FROM inseditlog WHERE InsEditLogNum>{me} AND LogType=0 AND FKey=9802 AND FieldName='GroupName' AND NewValue='PLKIT2'")), 1);
    assert_eq!(q(&mut h, &format!("SELECT COUNT(*) FROM inseditlog WHERE InsEditLogNum>{me} AND LogType=2 AND ParentKey=9802 AND NewValue='DELETED'")), 14);
    assert_eq!(q(&mut h, &format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{ml} AND PermType=110 AND FKey=9802")), 1);
    click(&mut h, "Close");
    h.run_steps(2);
    assert!(main(&mut h).setup_ins.plans.is_none());
    let db = &mut main(&mut h).session.db;
    db.execute(&format!("DELETE FROM inseditlog WHERE InsEditLogNum>{me} AND ((LogType=0 AND FKey=9802) OR (LogType=2 AND ParentKey=9802))"), ()).unwrap();
    db.execute(&format!("DELETE h FROM securityloghash h JOIN securitylog l ON l.SecurityLogNum=h.SecurityLogNum WHERE l.SecurityLogNum>{ml} AND l.FKey=9802 AND l.PermType=110"), ()).unwrap();
    db.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{ml} AND l.FKey=9802 AND l.PermType=110"), ()).unwrap();
    db.execute("DELETE FROM benefit WHERE PlanNum=9802", ()).unwrap();
    db.execute("DELETE FROM insplan WHERE PlanNum=9802", ()).unwrap();
}
