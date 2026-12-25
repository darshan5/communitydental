//! The kiosk window (FormTerminal) in its simple mode (the Forms window's Kiosk) and full mode (Tools > Kiosk), and
//! the Kiosk Manager (FormTerminalManager, Tools > Kiosk Manager).
use super::{refresh_forms, FillWin, State};
use crate::app::widgets;
use cd_core::grid::{cells, Grid};
use cd_core::sheets_fill::kiosk::{self, KioskId, KioskRow};
use cd_core::Session;
use cd_model::Sheet;
use eframe::egui::{self, Color32, RichText};
use std::time::{Duration, Instant};

const WELCOME: &str = "Welcome!\n\nThis kiosk is used for filling out forms.\n\nThe receptionist will prepare the screen for you.";

#[derive(Default)]
pub struct KioskUi {
    pub terminal: Option<TerminalWin>,
    pub manager: Option<ManagerWin>,
    /// A Pre-Fill sheet open in the fill window: the sheet it came from, for the log after OK.
    pub prefill_of: Option<Sheet>,
    /// The patient selected in the main window (FormOpenDental.PatNumCur), for the Kiosk Manager.
    pub main_pat: i64,
    /// Sheets picked with To Kiosk waiting for the eClipboard question (the ones still to make and save).
    pub to_kiosk: Option<(i64, Vec<cd_core::sheets_fill::PickDef>)>,
    /// The fill window open from the kiosk window: when it closes the kiosk carries on.
    pub filling: Option<i64>,
}

pub struct TerminalWin {
    /// Full mode: this workstation's kiosk row. None in simple mode.
    pub id: Option<KioskId>,
    pub pat: i64,
    pub sheets: Vec<Sheet>,
    pub sel: Option<usize>,
    pub welcome: bool,
    pub thank_you: bool,
    /// The sheets shown one after another (AutoShowSheets): the ones already filled in this run.
    pub auto: Option<Vec<i64>>,
    pub tick: Instant,
    /// The exit password being typed (panelClose), with the invalid message shown.
    pub password: Option<(String, bool)>,
    /// Full mode only: the kiosk name being typed because the default one was blank or in use.
    pub naming: Option<(String, bool)>,
    /// The window closed: in full mode the program exits.
    pub done: bool,
}

pub struct ManagerWin {
    pub setup: bool,
    pub rows: Vec<KioskRow>,
    pub sel: Option<usize>,
    pub password: String,
    pub notice: Option<String>,
    /// A question waiting: clear (true) or delete (false) the selected row.
    pub ask: Option<(bool, i64)>,
    pub refreshed: Instant,
}

fn session_id() -> i32 {
    #[cfg(windows)]
    {
        let mut id: u32 = 0;
        // SAFETY: ProcessIdToSessionId only writes the session id of this process into `id`.
        let ok = unsafe { windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut id) };
        if ok != 0 {
            return id as i32;
        }
    }
    0
}

/// The Forms window's Kiosk (butTerminal_Click): some forms set to show in the kiosk, the signal interval set, then
/// the kiosk window in simple mode for the patient.
pub fn open_simple(st: &mut State, s: &mut Session, pat: i64) {
    let rows = st.forms.as_ref().map(|w| w.rows.clone()).unwrap_or_default();
    if rows.iter().all(|r| r.kiosk.is_empty()) {
        st.notice = Some("No forms for this patient are set to show in the kiosk.".into());
        return;
    }
    if s.db.pref("ProcessSigsIntervalInSecs").ok().flatten().unwrap_or_default().trim().parse::<i64>().unwrap_or(0) == 0 {
        st.notice = Some("Cannot open kiosk unless process signal interval is set. To set it, go to Setup > Miscellaneous.".into());
        return;
    }
    let mut t = new_win(None, pat);
    load(st, s, &mut t, false);
    st.kiosk.terminal = Some(t);
}

/// Tools > Kiosk (menuItemTerminal_Click): this workstation becomes a kiosk; the program exits when it closes.
pub fn open_full(st: &mut State, s: &mut Session) {
    if s.db.pref("ProcessSigsIntervalInSecs").ok().flatten().unwrap_or_default().trim().parse::<i64>().unwrap_or(0) == 0 {
        st.notice = Some("Cannot open terminal unless process signal interval is set. To set it, go to Setup > Miscellaneous.".into());
        return;
    }
    let id = KioskId::here(session_id());
    let name = Session::kiosk_default_name(id.session);
    let mut t = new_win(Some(id.clone()), 0);
    match s.kiosk_start(&id, &name) {
        Ok(Ok(_)) => load(st, s, &mut t, false),
        Ok(Err(())) => t.naming = Some((String::new(), false)),
        Err(e) => st.notice = Some(e.0),
    }
    st.kiosk.terminal = Some(t);
}

fn new_win(id: Option<KioskId>, pat: i64) -> TerminalWin {
    TerminalWin { id, pat, sheets: vec![], sel: None, welcome: true, thank_you: false, auto: None, tick: Instant::now(), password: None, naming: None, done: false }
}

/// LoadPatient, then AutoShowSheets when the patient was set or changed.
fn load(st: &mut State, s: &mut Session, t: &mut TerminalWin, refresh_only: bool) {
    let mut pat = t.pat;
    match s.kiosk_load(t.id.as_ref(), &mut pat) {
        Ok(k) => {
            if k.closed {
                close(st, s, t);
                return;
            }
            let changed = pat != t.pat;
            t.pat = pat;
            if k.sheets.is_empty() && t.id.is_some() {
                t.welcome = true;
                t.sheets.clear();
                if st.kiosk.filling.is_some() {
                    force_close_fill(st);
                }
                return;
            }
            t.welcome = false;
            t.sheets = k.sheets;
            if changed && st.kiosk.filling.is_some() {
                force_close_fill(st);
            }
            if k.start && !refresh_only {
                t.auto = Some(vec![]);
                next_sheet(st, s, t);
            }
        }
        Err(e) => st.notice = Some(e.0),
    }
}

/// AutoShowSheets' loop: the first sheet not filled yet, fresh from the database, in the fill window.
fn next_sheet(st: &mut State, s: &mut Session, t: &mut TerminalWin) {
    let Some(done) = t.auto.clone() else { return };
    let Some(next) = t.sheets.iter().find(|x| !done.contains(&x.sheet_num)).map(|x| x.sheet_num) else {
        t.auto = None;
        return;
    };
    open_fill(st, s, next, t.pat);
}

fn open_fill(st: &mut State, s: &mut Session, sheet_num: i64, pat: i64) {
    match s.sheet_open(sheet_num) {
        Ok(Some(f)) => {
            st.closed_ok = false;
            st.kiosk.filling = Some(pat);
            st.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
        }
        Ok(None) => st.notice = Some("The selected sheet has been deleted by another workstation.".into()),
        Err(e) => st.notice = Some(e.0),
    }
}

/// _formSheetFillEdit.ForceClose: the fill window goes without saving.
fn force_close_fill(st: &mut State) {
    st.fill = None;
    st.kiosk.filling = None;
    if let Some(t) = st.kiosk.terminal.as_mut() {
        t.auto = None;
    }
}

/// The fill window opened from the kiosk closed: OK goes on to the next sheet, anything else ends the sequence;
/// after a double-click edit the list refreshes (LoadPatient(true)).
pub fn fill_closed(st: &mut State, s: &mut Session) {
    st.kiosk.filling = None;
    let ok = std::mem::take(&mut st.closed_ok);
    let Some(mut t) = st.kiosk.terminal.take() else { return };
    match t.auto.as_mut() {
        Some(done) if ok => {
            if let Some(n) = t.sheets.iter().map(|x| x.sheet_num).find(|n| !done.contains(n)) {
                done.push(n);
            }
            next_sheet(st, s, &mut t);
        }
        Some(_) => t.auto = None,
        None => load(st, s, &mut t, true),
    }
    if !t.done {
        st.kiosk.terminal = Some(t);
    }
}

fn close(st: &mut State, s: &mut Session, t: &mut TerminalWin) {
    if let Some(id) = t.id.clone() {
        if let Err(e) = s.kiosk_close(&id, t.pat) {
            st.notice = Some(e.0);
        }
    }
    force_close_fill(st);
    t.done = true;
}

/// Draws the kiosk window over the whole screen. Returns true when a full-mode kiosk closed (the program exits).
pub fn show_terminal(ctx: &egui::Context, st: &mut State, s: &mut Session) -> bool {
    let Some(mut t) = st.kiosk.terminal.take() else { return false };
    // Full mode: every 4 seconds the kiosk row is checked (timer1_Tick); a patient set or changed by the Kiosk
    // Manager is loaded as the Kiosk signal would load it.
    if let Some(id) = t.id.clone() {
        if t.naming.is_none() && t.tick.elapsed() >= Duration::from_secs(4) {
            t.tick = Instant::now();
            match s.kiosk_tick(&id) {
                Ok(None) => close(st, s, &mut t),
                Ok(Some(row)) => {
                    if st.kiosk.filling.is_some() {
                        let current = st.fill.as_ref().map(|w| w.f.sheet.sheet_num).unwrap_or(0);
                        let list = s.kiosk_sheets(row.pat_num).unwrap_or_default();
                        if row.pat_num == 0 || row.pat_num != t.pat || list.is_empty() || list.iter().all(|x| x.sheet_num != current) {
                            force_close_fill(st);
                        }
                    }
                    if row.pat_num != t.pat {
                        load(st, s, &mut t, false);
                    }
                }
                Err(_) => {}
            }
        }
    }
    if t.done {
        let full = t.id.is_some();
        if !full {
            refresh_forms(st, s);
        }
        return full;
    }
    let rect = ctx.content_rect();
    let mut act: Option<&str> = None;
    egui::Window::new("kiosk")
        .id(egui::Id::unique("sf_kiosk_terminal"))
        .title_bar(false)
        .resizable(false)
        .fixed_rect(rect)
        .order(egui::Order::Background)
        .frame(egui::Frame::new().fill(Color32::from_rgb(240, 240, 240)))
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.vertical_centered(|ui| {
                ui.add_space(rect.height() * 0.22);
                if t.welcome {
                    ui.label(RichText::new(WELCOME).size(20.0));
                }
                if t.thank_you {
                    ui.label(RichText::new("Thank You").size(24.0));
                }
                if !t.welcome && !t.thank_you {
                    ui.label(RichText::new("Forms - Double click to edit").size(16.0));
                    egui::Frame::new().fill(Color32::WHITE).inner_margin(6).show(ui, |ui| {
                        ui.set_width(300.0);
                        for (i, sh) in t.sheets.iter().enumerate() {
                            let r = ui.selectable_label(t.sel == Some(i), &sh.description);
                            if r.clicked() {
                                t.sel = Some(i);
                            }
                            if r.double_clicked() {
                                t.sel = Some(i);
                                act = Some("edit");
                            }
                        }
                    });
                    if ui.button(RichText::new("Done").size(16.0)).clicked() {
                        act = Some("done");
                    }
                }
            });
            // panelClose: an unmarked spot in the lower right corner closes the kiosk.
            let corner = egui::Rect::from_min_size(rect.right_bottom() - egui::vec2(66.0, 59.0), egui::vec2(66.0, 59.0));
            if ui.interact(corner, egui::Id::unique("sf_kiosk_close"), egui::Sense::click()).clicked() {
                act = Some("close");
            }
        });
    if let Some((text, invalid)) = t.password.as_mut() {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sf_kiosk_password")).show(ctx, |ui| {
            ui.label(RichText::new("Kiosk Password").strong());
            if *invalid {
                ui.label("Invalid Password");
            }
            ui.label("Enter password to exit kiosk.");
            ui.add(egui::TextEdit::singleline(text).password(true));
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                if *text == s.db.pref("TerminalClosePassword").ok().flatten().unwrap_or_default() {
                    t.password = None;
                    close(st, s, &mut t);
                } else {
                    *invalid = true;
                    text.clear();
                }
            }
            Some(false) => t.password = None,
            None => {}
        }
    }
    if let Some((text, invalid)) = t.naming.as_mut() {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sf_kiosk_name")).show(ctx, |ui| {
            ui.label(RichText::new("Kiosk Session Name").strong());
            if *invalid {
                ui.label("The name entered is invalid or already in use.");
            }
            ui.label("Please enter a unique name to identify this kiosk.");
            ui.text_edit_singleline(text);
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                let id = t.id.clone().unwrap();
                match s.kiosk_start(&id, text) {
                    Ok(Ok(_)) => {
                        t.naming = None;
                        load(st, s, &mut t, false);
                    }
                    Ok(Err(())) => *invalid = true,
                    Err(e) => st.notice = Some(e.0),
                }
            }
            // Not allowed into kiosk mode without a unique name: the window closes (and the program exits).
            Some(false) => {
                t.naming = None;
                t.done = true;
            }
            None => {}
        }
    }
    match act {
        Some("edit") => {
            if let Some(i) = t.sel {
                if let Some(n) = t.sheets.get(i).map(|x| x.sheet_num) {
                    t.auto = None;
                    open_fill(st, s, n, t.pat);
                }
            }
        }
        Some("done") => {
            match s.kiosk_done(t.id.as_ref(), t.pat) {
                Ok(true) => {
                    if t.id.is_none() {
                        t.pat = 0;
                        t.sheets.clear();
                        t.thank_you = true;
                    } else {
                        t.welcome = true;
                        t.pat = 0;
                        t.sheets.clear();
                    }
                }
                Ok(false) => close(st, s, &mut t),
                Err(e) => st.notice = Some(e.0),
            }
        }
        Some("close") => {
            if s.db.pref("TerminalClosePassword").ok().flatten().unwrap_or_default().is_empty() {
                close(st, s, &mut t);
            } else {
                t.password = Some((String::new(), false));
            }
        }
        _ => {}
    }
    if t.done {
        let full = t.id.is_some();
        if !full {
            refresh_forms(st, s);
        }
        return full;
    }
    st.kiosk.terminal = Some(t);
    false
}

// ---- Kiosk Manager ----

/// Tools > Kiosk Manager (setup mode, with the exit password and Delete).
pub fn open_manager(st: &mut State, s: &mut Session) {
    let password = s.db.pref("TerminalClosePassword").ok().flatten().unwrap_or_default();
    let mut m = ManagerWin { setup: true, rows: vec![], sel: None, password, notice: None, ask: None, refreshed: Instant::now() };
    refill(s, &mut m);
    st.kiosk.manager = Some(m);
}

fn refill(s: &mut Session, m: &mut ManagerWin) {
    let selected = m.sel.and_then(|i| m.rows.get(i)).map(|r| r.term.terminal_active_num);
    match s.kiosk_rows() {
        Ok(rows) => {
            m.sel = selected.and_then(|n| rows.iter().position(|r| r.term.terminal_active_num == n));
            m.rows = rows;
        }
        Err(e) => m.notice = Some(e.0),
    }
    m.refreshed = Instant::now();
}

pub fn show_manager(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let main_pat = st.kiosk.main_pat;
    let Some(m) = st.kiosk.manager.as_mut() else { return };
    // Kiosk signals from the kiosks refill the grid (ProcessSignalODs): checked every few seconds here.
    if m.refreshed.elapsed() >= Duration::from_secs(3) && m.ask.is_none() {
        refill(s, m);
    }
    let clinics = s.db.pref("EasyNoClinics").ok().flatten().as_deref() == Some("0");
    let mut open = true;
    let mut act: Option<&str> = None;
    egui::Window::new("Kiosk Manager").id(egui::Id::unique("sf_kiosk_manager")).open(&mut open).default_width(720.0).show(ctx, |ui| {
        let cols = kiosk::manager_columns(clinics, m.setup);
        let mut g = Grid::new("", &cols);
        for r in &m.rows {
            g.add(cells(r.cells(clinics, m.setup)));
        }
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            let resp = widgets::grid(ui, "sf_kiosk_grid", &g, m.sel);
            if let Some(i) = resp.clicked {
                m.sel = Some(i);
            }
        });
        ui.horizontal(|ui| {
            let sel = m.sel.and_then(|i| m.rows.get(i));
            let label = if sel.is_some_and(|r| r.term.pat_num != 0) { "Clear" } else { "Load" };
            if ui.add_enabled(sel.is_some(), egui::Button::new(label)).clicked() {
                act = Some("load");
            }
            if m.setup && ui.add_enabled(sel.is_some(), egui::Button::new("Delete")).clicked() {
                act = Some("delete");
            }
        });
        // The patient box for the selected device.
        let sel = m.sel.and_then(|i| m.rows.get(i)).cloned();
        egui::Frame::group(ui.style()).show(ui, |ui| match &sel {
            None => {
                ui.label("Select a Device First");
            }
            Some(r) => {
                let (head, forms_label, pat) = if r.term.pat_num == 0 { ("Patient to Load to Device", "Forms to Load to Device", main_pat) } else { ("Patient on Device", "Forms on Device", r.term.pat_num) };
                ui.label(RichText::new(head).strong());
                if r.term.pat_num == 0 && main_pat == 0 {
                    ui.label("None Selected");
                } else if r.term.pat_num == 0 {
                    let name = s.db.select_one::<cd_model::Patient>(main_pat).ok().flatten().map(|p| cd_core::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)).unwrap_or_default();
                    ui.label(name);
                } else {
                    ui.label(&r.pat_name);
                }
                ui.label(forms_label);
                if pat > 0 {
                    for sh in s.kiosk_sheets(pat).unwrap_or_default() {
                        ui.label(format!("  {}", sh.description));
                    }
                }
                // Patient Forms: for the patient to load (a kiosk with a patient on it can't be changed here).
                if ui.add_enabled(r.term.pat_num == 0 && main_pat > 0, egui::Button::new("Patient Forms")).clicked() {
                    act = Some("forms");
                }
            }
        });
        if m.setup {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Password to exit kiosk");
                ui.text_edit_singleline(&mut m.password);
                if ui.button("Save").clicked() {
                    act = Some("password");
                }
            });
        }
    });
    if let Some(n) = m.notice.clone() {
        egui::Modal::new(egui::Id::unique("sf_kiosk_mgr_notice")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(&n);
            if ui.button("OK").clicked() {
                m.notice = None;
            }
        });
        return;
    }
    if let Some((clear, num)) = m.ask {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("sf_kiosk_mgr_ask")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(if clear {
                "A patient is currently using the terminal.  If you continue, they will lose the information that is on their screen.  Continue anyway?"
            } else {
                "A row should not be deleted unless it is showing erroneously and there really is nothing running on the computer or device shown.  Continue anyway?"
            });
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(yes) = answer {
            m.ask = None;
            if yes {
                if let Some(r) = m.rows.iter().find(|r| r.term.terminal_active_num == num).cloned() {
                    let res = if clear { s.kiosk_set_pat(num, 0, std::process::id() as i32) } else { s.kiosk_delete(&r.term) };
                    if let Err(e) = res {
                        m.notice = Some(e.0);
                    }
                }
                refill(s, m);
            }
        }
        return;
    }
    if !open {
        st.kiosk.manager = None;
        return;
    }
    match act {
        Some("load") => {
            // CellClick: the grid is refilled first, then the row is loaded or cleared.
            let num = m.sel.and_then(|i| m.rows.get(i)).map(|r| r.term.terminal_active_num);
            refill(s, m);
            let Some(r) = num.and_then(|n| m.rows.iter().find(|r| r.term.terminal_active_num == n)).cloned() else { return };
            if r.term.pat_num == 0 {
                if main_pat == 0 {
                    m.notice = Some("There is currently no patient selected to send to the device Select a patient in the main window in order to continue.".into());
                    return;
                }
                if s.kiosk_sheets(main_pat).unwrap_or_default().is_empty() {
                    m.notice = Some("There are no sheets to send to the computer or device for the current patient.".into());
                    return;
                }
                if let Err(e) = s.kiosk_set_pat(r.term.terminal_active_num, main_pat, std::process::id() as i32) {
                    m.notice = Some(e.0);
                }
                refill(s, m);
            } else {
                m.ask = Some((true, r.term.terminal_active_num));
            }
        }
        Some("delete") => {
            let num = m.sel.and_then(|i| m.rows.get(i)).map(|r| r.term.terminal_active_num);
            refill(s, m);
            if let Some(n) = num {
                m.ask = Some((false, n));
            }
        }
        Some("password") => match s.kiosk_password_save(&m.password) {
            Ok(()) => m.notice = Some("Done.".into()),
            Err(e) => m.notice = Some(e.0),
        },
        Some("forms") => {
            if main_pat > 0 {
                super::open_forms_for(st, s, main_pat);
            }
        }
        _ => {}
    }
}
