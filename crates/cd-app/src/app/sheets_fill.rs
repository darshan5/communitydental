//! The patient Forms window (FormPatientForms), the sheet picker (FrmSheetPicker) and the window that fills out a
//! sheet (FormSheetFillEdit): type into its fields, tick its boxes, sign its signature boxes, save or delete it.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::sheets_fill::{self, Filled, FormRow, PickDef, FORM_COLUMNS};
use cd_core::Session;
use cd_model::{GrowthBehaviorEnum, Sheet, SheetFieldType as T, SheetTypeEnum};
use eframe::egui::{self, pos2, vec2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind};

#[path = "sheets_fill/letters.rs"]
mod letters;
#[cfg(test)]
#[path = "sheets_fill/letters_test.rs"]
mod letters_test;
#[cfg(test)]
#[path = "sheets_fill/sheets_fill_test.rs"]
mod sheets_fill_test;
#[cfg(test)]
#[path = "sheets_fill/print_test.rs"]
mod print_test;
#[cfg(test)]
#[path = "sheets_fill/rx_routing_test.rs"]
mod rx_routing_test;

#[path = "sheets_fill/import.rs"]
pub mod import;

#[path = "sheets_fill/combo_chart.rs"]
pub mod combo_chart;

#[path = "sheets_fill/kiosk.rs"]
pub mod kiosk;
#[cfg(test)]
#[path = "sheets_fill/kiosk_test.rs"]
mod kiosk_test;

#[cfg(test)]
#[path = "sheets_fill/sheets_grid_test.rs"]
mod sheets_grid_test;
#[cfg(test)]
#[path = "sheets_fill/sheets_special_test.rs"]
mod sheets_special_test;

#[cfg(test)]
#[path = "sheets_fill/import_test.rs"]
mod import_test;
#[cfg(test)]
#[path = "sheets_fill/sheets_screen_test.rs"]
mod sheets_screen_test;

#[derive(Default)]
pub struct State {
    /// The sheet import window.
    pub import: Option<import::ImportWin>,
    pub forms: Option<FormsWin>,
    pub picker: Option<PickerWin>,
    /// FormSheetProcSelect for a sheet with procedure grids, with the sheets still to make.
    pub proc_select: Option<ProcSelectWin>,
    pub fill: Option<FillWin>,
    pub exams: Option<letters::ExamWin>,
    pub appt_choice: Option<letters::ApptChoice>,
    /// A message box (OK).
    pub notice: Option<String>,
    /// A Yes/No (or OK/Cancel) question waiting for its answer.
    pub ask: Option<Ask>,
    /// The fill window closed with OK (saved, printed, made a PDF or deleted the sheet): its DialogResult, for the
    /// window that opened it (the Rx window's View).
    pub closed_ok: bool,
    /// The kiosk window, the Kiosk Manager and Pre-Fill.
    pub kiosk: kiosk::KioskUi,
    /// A payment plan's sheet saved its signature (Save, Print or PDF): the plan as saved, for the plan window.
    pub pp_saved: Option<cd_model::PayPlan>,
    /// The sheet as the fill window last closed with OK (saved), or None when it closed after deleting it (SheetCur
    /// null): for the screening group window, which reads the saved sheet.
    pub last_ok: Option<Option<Filled>>,
}

pub struct FormsWin {
    pub pat_num: i64,
    pub title: String,
    pub rows: Vec<FormRow>,
    pub sel: Option<usize>,
    pub by_description: bool,
}

/// FormSheetProcSelect: the patient's procedures to show in the sheet's procedure grids.
pub struct ProcSelectWin {
    pub pat_num: i64,
    pub rows: Vec<cd_core::sheets_fill::grids::ProcPick>,
    pub sel: Vec<usize>,
    /// The sheet being made, then the ones after it (each made in turn as FormPatientForms' loop does).
    pub pending: Vec<PickDef>,
    /// The last sheet made so far.
    pub last: Option<Filled>,
    /// To Kiosk: each sheet is saved for the kiosk instead of opening in the fill window.
    pub kiosk: bool,
    /// A referral letter's picks (menuLetter_Click): the referral; the letter goes on to its appointment step.
    pub referral: Option<i64>,
}

pub struct PickerWin {
    pub list: Vec<PickDef>,
    pub sel: Vec<usize>,
    pub search: String,
    pub kind: PickKind,
}

/// What the picker is choosing for (FrmSheetPicker's SheetType), with the patient for letters and exam sheets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PickKind {
    /// Patient forms, medical histories and consents for the Forms window's patient.
    #[default]
    Forms,
    Letter(i64),
    Exam(i64),
    /// Pre-Fill when the sheet's definition isn't found: the sheet to pre-fill from.
    PreFill(i64),
    /// A referral letter from the Letter menu: the patient and the referral.
    ReferralLetter(i64, i64),
}

pub struct FillWin {
    pub f: Filled,
    /// The field being typed in, with its text.
    pub editing: Option<(usize, String)>,
    /// The signature box being drawn in, with the stroke so far.
    pub drawing: Option<(usize, Vec<(f32, f32)>)>,
    /// A copy: the sheet it came from, for the Copy log entry.
    pub copy_of: Option<Sheet>,
    pub saved_label: bool,
    /// A pen drawing in progress (sheet points), saved as a Drawing field on mouse up.
    pub pen: Option<Vec<(i32, i32)>>,
    /// The Erase box: dragging removes drawings instead of drawing.
    pub erase: bool,
    /// An input field's auto note prompts being answered (the field, its text before, the compose window).
    pub compose: Option<(usize, String, super::auto_note_compose::ComposeWin)>,
    /// The signal the last compose window's close wrote (for tests to remove exactly what they made).
    pub compose_signal: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// DeleteSheet's "Delete?".
    Delete,
    /// The kiosk question after Delete? for a sheet sent to the kiosk.
    DeleteKiosk,
    /// OkToSaveBecauseNoOtherEdits: OK continues the save (`true` closes after).
    OtherEdits(bool),
    /// Pre-Fill when the sheet's definition isn't found: pick one by hand? (the sheet to pre-fill from)
    PreFillPick(i64),
    /// To Kiosk for a patient on an eClipboard: the next waiting sheet has no mobile layout; add it anyway?
    KioskNoMobile,
}

impl Ask {
    fn text(self, st: &State) -> String {
        if let Ask::KioskNoMobile = self {
            let d = st.kiosk.to_kiosk.as_ref().and_then(|(_, p)| p.first()).map(|p| p.sheet.def.description.clone()).unwrap_or_default();
            return format!("The patient is currently using an eClipboard to fill out forms, but the {d} sheet does not have a mobile layout and cannot be used with eClipboard. If you add this form to the patient's list it will not be shown in eClipboard. Do you still want to add this form?");
        }
        self.text_fixed().to_string()
    }

    fn text_fixed(self) -> &'static str {
        match self {
            Ask::PreFillPick(_) => "Sheet Def not found. Unable to pre-fill. Would you like to select the correct Sheet Def manually?",
            Ask::KioskNoMobile => "",
            Ask::Delete => "Delete?",
            Ask::DeleteKiosk => "This form has been sent to be filled on a kiosk.  If you continue, the patient will lose any information that is on their screen.\r\nContinue anyway?",
            Ask::OtherEdits(_) => "There have been changes to this sheet since it was loaded.  If you continue those changes will be overwritten.  Continue anyway?",
        }
    }
}

fn win(title: &str, id: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).id(egui::Id::unique(id)).collapsible(false).resizable(false)
}

fn refresh_forms(st: &mut State, s: &mut Session) {
    letters::refresh_exams(st, s);
    if let Some(w) = st.forms.as_mut() {
        match s.patient_forms(w.pat_num) {
            Ok(mut rows) => {
                sheets_fill::sort_forms(&mut rows, w.by_description);
                let selected = w.sel.and_then(|i| w.rows.get(i)).map(|r| (r.sheet_num, r.doc_num, r.eform_num));
                w.sel = selected.and_then(|k| rows.iter().position(|r| (r.sheet_num, r.doc_num, r.eform_num) == k));
                w.rows = rows;
            }
            Err(e) => st.notice = Some(e.0),
        }
    }
}

/// FormPatientForms for the patient.
pub(super) fn open_forms_for(st: &mut State, s: &mut Session, pat_num: i64) {
    let title = match s.db.select_one::<cd_model::Patient>(pat_num) {
        Ok(Some(p)) => format!("Patient Forms for {}", cd_core::format::patient_fl(&p)),
        _ => "Patient Forms".into(),
    };
    st.forms = Some(FormsWin { pat_num, title, rows: vec![], sel: None, by_description: false });
    refresh_forms(st, s);
}

impl Main {
    /// The main toolbar's Forms button (toolButForm_Click).
    pub(super) fn sheets_fill_open(&mut self, pat_num: i64) {
        open_forms_for(&mut self.sheets_fill, &mut self.session, pat_num);
    }

    /// Tools > Kiosk and Tools > Kiosk Manager. Returns true when the kiosk window closed in full mode (the program
    /// exits, as 24.3 does after kiosk mode).
    pub(super) fn kiosk_menu(&mut self, ui: &mut egui::Ui, busy: bool) {
        if ui.add_enabled(!busy, egui::Button::new("Kiosk")).clicked() {
            kiosk::open_full(&mut self.sheets_fill, &mut self.session);
            ui.close();
        }
        if ui.add_enabled(!busy, egui::Button::new("Kiosk Manager")).clicked() {
            if self.sheets_fill.kiosk.manager.is_none() {
                kiosk::open_manager(&mut self.sheets_fill, &mut self.session);
            }
            ui.close();
        }
    }

    /// FormRxEdit.butView_Click (after SaveRx): the prescription's saved sheet in the fill window, non-modal.
    pub(super) fn sheets_fill_view(&mut self, sheet_num: i64) -> Result<(), String> {
        match self.session.sheet_open(sheet_num) {
            Ok(Some(f)) => {
                self.sheets_fill.closed_ok = false;
                self.sheets_fill.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
                Ok(())
            }
            Ok(None) => Err("The sheet has been deleted.".into()),
            Err(e) => Err(e.0),
        }
    }

    /// A new sheet an automation made (FormSheetFillEdit for it).
    pub(super) fn sheets_fill_show_new(&mut self, f: cd_core::sheets_fill::Filled) {
        self.sheets_fill.closed_ok = false;
        self.sheets_fill.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
    }

    /// The fill window is open.
    pub(super) fn sheets_fill_is_open(&self) -> bool {
        self.sheets_fill.fill.is_some()
    }

    /// The main toolbar's Letter button (toolButLetter_Click): a patient letter from the custom letters.
    pub(super) fn sheets_fill_letter(&mut self, pat_num: i64) {
        letters::open_letter_picker(&mut self.sheets_fill, &mut self.session, pat_num);
    }

    /// The Letter menu's referral items (menuLetter_Popup).
    pub(super) fn sheets_fill_letter_referrals(&mut self, pat_num: i64) -> Vec<cd_core::sheets_fill::referral_letter::LetterReferral> {
        self.session.letter_referrals(pat_num).unwrap_or_default()
    }

    /// A referral picked from the Letter menu (menuLetter_Click): the referral letter picker, custom letters only.
    pub(super) fn sheets_fill_referral_letter(&mut self, pat_num: i64, referral_num: i64) {
        match self.session.sheet_picker_for(cd_model::SheetTypeEnum::ReferralLetter) {
            Ok(list) => self.sheets_fill.picker = Some(PickerWin { list, sel: vec![], search: String::new(), kind: PickKind::ReferralLetter(pat_num, referral_num) }),
            Err(e) => self.sheets_fill.notice = Some(e.0),
        }
    }

    /// The Chart's Exam Sheet button (Tool_ExamSheet_Click).
    pub(super) fn sheets_fill_exams(&mut self, pat_num: i64) {
        letters::open_exams(&mut self.sheets_fill, &mut self.session, pat_num);
    }

    pub(super) fn sheets_fill_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        self.sheets_fill.kiosk.main_pat = self.patient.as_ref().map(|p| p.pat_num).unwrap_or(0);
        let st = &mut self.sheets_fill;
        let s = &mut self.session;
        if kiosk::show_terminal(ctx, st, s) {
            // Kiosk mode always closes the program afterwards (menuItemTerminal_Click).
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return Ok(());
        }
        if st.kiosk.terminal.is_none() {
            kiosk::show_manager(ctx, st, s);
        }
        let fill_was_open = st.fill.is_some();
        let r = self.sheets_fill_show_inner(ctx);
        let st = &mut self.sheets_fill;
        let s = &mut self.session;
        if fill_was_open && st.fill.is_none() {
            if st.kiosk.filling.is_some() {
                kiosk::fill_closed(st, s);
            } else if let Some(prev) = st.kiosk.prefill_of.take() {
                if st.closed_ok {
                    if let Err(e) = s.prefill_log(&prev) {
                        st.notice = Some(e.0);
                    }
                    refresh_forms(st, s);
                    // Select the newly added sheet.
                    if let Some(w) = st.forms.as_mut() {
                        let newest = w.rows.iter().enumerate().filter(|(_, r)| r.sheet_num != 0).max_by_key(|(_, r)| r.sheet_num).map(|(i, _)| i);
                        w.sel = newest;
                    }
                }
            }
        }
        r
    }

    fn sheets_fill_show_inner(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.sheets_fill;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("sf_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("sf_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(a.text(st).replace("\r\n", "\n"));
                ui.horizontal(|ui| {
                    let (yes, no) = if matches!(a, Ask::OtherEdits(_)) { ("OK", "Cancel") } else { ("Yes", "No") };
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                st.ask = None;
                answer_ask(st, s, a, yes);
            }
            return Ok(());
        }
        if st.import.is_some() {
            import::show(ctx, st, s);
            return Ok(());
        }
        if st.fill.is_some() {
            show_fill(ctx, st, s);
            show_compose(ctx, st, s);
            return Ok(());
        }
        if st.kiosk.terminal.is_some() {
            return Ok(());
        }
        if st.appt_choice.is_some() {
            letters::show_appt_choice(ctx, st, s);
            return Ok(());
        }
        if st.proc_select.is_some() {
            show_proc_select(ctx, st, s);
            return Ok(());
        }
        if st.picker.is_some() {
            show_picker(ctx, st, s);
            return Ok(());
        }
        if st.forms.is_some() {
            show_forms(ctx, st, s);
        }
        if st.exams.is_some() {
            letters::show_exams(ctx, st, s);
        }
        Ok(())
    }
}

/// After an import: the Forms list again.
pub(super) fn refresh_after_import(st: &mut State, s: &mut Session) {
    refresh_forms(st, s);
}

fn show_forms(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.forms.as_mut() else { return };
    let mut open = true;
    let mut act = None;
    win(&w.title.clone(), "sf_forms").open(&mut open).default_width(745.0).show(ctx, |ui| {
        let mut g = Grid::new("", FORM_COLUMNS);
        for r in &w.rows {
            g.add(cells(r.cells()));
        }
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            let resp = widgets::grid(ui, "sf_forms_grid", &g, w.sel);
            if let Some(i) = resp.clicked {
                w.sel = Some(i);
            }
            if let Some(i) = resp.double_clicked {
                w.sel = Some(i);
                act = Some("open");
            }
        });
        ui.horizontal(|ui| {
            ui.label("Sort forms by");
            let before = w.by_description;
            ui.radio_value(&mut w.by_description, false, "Date and Time");
            ui.radio_value(&mut w.by_description, true, "Description, then Date/Time");
            if before != w.by_description {
                sheets_fill::sort_forms(&mut w.rows, w.by_description);
                w.sel = None;
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Add Sheet").clicked() {
                act = Some("add");
            }
            ui.add_enabled(false, egui::Button::new("Add eForm")).on_disabled_hover_text("eForms are not built yet in this program.");
            if ui.button("Copy").clicked() {
                act = Some("copy");
            }
            if ui.button("Pre-Fill").clicked() {
                act = Some("prefill");
            }
            if ui.button("Import").clicked() {
                act = Some("import");
            }
            if ui.button("Kiosk").clicked() {
                act = Some("kiosk");
            }
        });
    });
    if !open {
        st.forms = None;
        return;
    }
    let sel_row = w.sel.and_then(|i| w.rows.get(i).cloned());
    let pat_num = w.pat_num;
    match act {
        Some("add") => match s.sheet_picker() {
            Ok(list) => st.picker = Some(PickerWin { list, sel: vec![], search: String::new(), kind: PickKind::Forms }),
            Err(e) => st.notice = Some(e.0),
        },
        Some("open") => {
            let Some(r) = sel_row else { return };
            if r.doc_num != 0 {
                st.notice = Some("Documents open in the Images module.".into());
            } else if r.sheet_num != 0 {
                match s.sheet_open(r.sheet_num) {
                    Ok(Some(f)) => st.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None }),
                    Ok(None) => st.notice = Some("The selected sheet has been deleted by another workstation.".into()),
                    Err(e) => st.notice = Some(e.0),
                }
            } else {
                st.notice = Some("eForms are not built yet in this program.".into());
            }
        }
        Some("copy") => {
            let Some(r) = sel_row else {
                st.notice = Some("Please select one completed sheet from the list above first.".into());
                return;
            };
            if r.sheet_num == 0 {
                st.notice = Some("Must select a sheet.".into());
                return;
            }
            let orig = s.db.select_one::<Sheet>(r.sheet_num).ok().flatten();
            match s.sheet_copy(r.sheet_num) {
                Ok(f) => st.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: orig, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None }),
                Err(e) => st.notice = Some(e.0),
            }
        }
        Some("import") => {
            let Some(r) = sel_row else {
                st.notice = Some("Please select one completed form from the list above first.".into());
                return;
            };
            match s.sheet_import_check(&r) {
                Ok(()) => import::open(st, s, r.sheet_num),
                Err(e) => st.notice = Some(e.0),
            }
        }
        Some("kiosk") => kiosk::open_simple(st, s, pat_num),
        Some("prefill") => {
            let Some(r) = sel_row else {
                st.notice = Some("Please select one completed sheet from the list above first.".into());
                return;
            };
            if r.sheet_num == 0 {
                st.notice = Some("Must select a sheet.".into());
                return;
            }
            match s.prefill_def(r.sheet_num) {
                Ok(Ok((prev, def))) => prefill_open(st, s, prev, def),
                Ok(Err(prev)) => st.ask = Some(Ask::PreFillPick(prev.sheet_num)),
                Err(e) => st.notice = Some(e.0),
            }
        }
        _ => {}
    }
}

/// Pre-Fill: the new sheet from the definition and the previous sheet, in the fill window.
fn prefill_open(st: &mut State, s: &mut Session, prev: Sheet, def: cd_core::setup_sheets::Sheet) {
    match s.prefill(&prev, &def) {
        Ok(f) => {
            st.closed_ok = false;
            st.kiosk.prefill_of = Some(prev);
            st.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
        }
        Err(e) => st.notice = Some(e.0),
    }
}

fn show_picker(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(p) = st.picker.as_mut() else { return };
    let consent = s.db.pref("PatientFormsShowConsent").ok().flatten().as_deref() == Some("1");
    let mut open = true;
    let mut ok = false;
    let mut to_kiosk = false;
    win("Select Sheet", "sf_picker").open(&mut open).default_width(320.0).show(ctx, |ui| {
        ui.label(match p.kind {
            PickKind::Forms if consent => "Patient, Consent, and Medical History Forms",
            PickKind::Forms => "Patient Forms and Medical Histories",
            PickKind::Letter(_) => "PatientLetter",
            PickKind::ReferralLetter(..) => "ReferralLetter",
            PickKind::Exam(_) => "ExamSheet",
            PickKind::PreFill(_) => p.list.first().map(|d| d.sheet.def.sheet_type.name()).unwrap_or("PatientForm"),
        });
        ui.horizontal(|ui| {
            ui.label("Search");
            ui.text_edit_singleline(&mut p.search);
        });
        let q = p.search.trim().to_lowercase();
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            for (i, d) in p.list.iter().enumerate() {
                if !d.sheet.def.description.to_lowercase().contains(&q) {
                    continue;
                }
                let on = p.sel.contains(&i);
                let r = ui.selectable_label(on, &d.sheet.def.description);
                if r.clicked() {
                    // AllowMultiSelect: patient forms and exam sheets; a letter is one.
                    if ui.input(|x| x.modifiers.ctrl) && !matches!(p.kind, PickKind::Letter(_) | PickKind::PreFill(_) | PickKind::ReferralLetter(..)) {
                        if on {
                            p.sel.retain(|x| *x != i);
                        } else {
                            p.sel.push(i);
                        }
                    } else {
                        p.sel = vec![i];
                    }
                }
                if r.double_clicked() {
                    p.sel = vec![i];
                    ok = true;
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                ok = true;
            }
            if p.kind == PickKind::Forms && ui.button("To Kiosk").clicked() {
                to_kiosk = true;
            }
        });
    });
    if !open {
        st.picker = None;
        return;
    }
    if to_kiosk {
        // butKiosk_Click: the selected sheets in list order, each made, filled and saved for the kiosk.
        if p.sel.is_empty() {
            st.notice = Some("Please select at least one item first.".into());
            return;
        }
        let mut sel = p.sel.clone();
        sel.sort();
        sel.dedup();
        let picks: Vec<PickDef> = sel.iter().map(|i| p.list[*i].clone()).collect();
        st.picker = None;
        let Some(pat) = st.forms.as_ref().map(|w| w.pat_num) else { return };
        return make_kiosk(st, s, pat, picks, false);
    }
    if !ok {
        return;
    }
    if p.sel.is_empty() {
        st.notice = Some("Please select one item first.".into());
        return;
    }
    let mut sel = p.sel.clone();
    sel.sort();
    let picks: Vec<PickDef> = sel.iter().map(|i| p.list[*i].clone()).collect();
    let kind = p.kind;
    st.picker = None;
    match kind {
        PickKind::Letter(pat) => return letters::letter_picked(st, s, picks[0].clone(), pat),
        PickKind::Exam(pat) => return letters::exams_picked(st, s, &picks, pat),
        PickKind::ReferralLetter(pat, referral) => {
            // FormSheetProcSelect when the letter has procedure grids, then SetApptProcParamsForSheet.
            if cd_core::sheets_fill::grids::has_proc_grids(&picks[0].sheet.fields) {
                match s.sheet_proc_picks(pat) {
                    Ok(rows) => st.proc_select = Some(ProcSelectWin { pat_num: pat, rows, sel: vec![], pending: picks, last: None, kiosk: false, referral: Some(referral) }),
                    Err(e) => st.notice = Some(e.0),
                }
                return;
            }
            return letters::letter_appt_step(st, s, picks[0].clone(), pat, Some(letters::Referral { referral_num: referral, procs: None }));
        }
        PickKind::PreFill(sheet_num) => {
            let Some(prev) = s.db.select_one::<Sheet>(sheet_num).ok().flatten() else { return };
            let mut prev = prev;
            prev.sheet_def_num = picks[0].sheet.def.sheet_def_num;
            return prefill_open(st, s, prev, picks[0].sheet.clone());
        }
        PickKind::Forms => {}
    }
    let Some(pat) = st.forms.as_ref().map(|w| w.pat_num) else { return };
    make_sheets(st, s, pat, picks, None, false);
}

/// To Kiosk's loop: for a patient on an eClipboard, a sheet without a mobile layout asks first (`asked` skips that
/// for the first one); sheets with procedure grids go through FormSheetProcSelect; each is saved for the kiosk. At
/// the end the list refreshes and the Kiosk signal goes out.
fn make_kiosk(st: &mut State, s: &mut Session, pat: i64, mut pending: Vec<PickDef>, mut asked: bool) {
    let on_eclipboard = s.kiosk_pat_on_eclipboard(pat).unwrap_or(false);
    while !pending.is_empty() {
        if on_eclipboard && !asked && !pending[0].sheet.def.has_mobile_layout {
            st.kiosk.to_kiosk = Some((pat, pending));
            st.ask = Some(Ask::KioskNoMobile);
            return;
        }
        asked = false;
        if cd_core::sheets_fill::grids::has_proc_grids(&pending[0].sheet.fields) {
            match s.sheet_proc_picks(pat) {
                Ok(rows) => st.proc_select = Some(ProcSelectWin { pat_num: pat, rows, sel: vec![], pending, last: None, kiosk: true, referral: None }),
                Err(e) => st.notice = Some(e.0),
            }
            return;
        }
        let pick = pending.remove(0);
        let made = s.sheet_create(&pick, pat).and_then(|mut f| s.kiosk_save_new(&mut f));
        if let Err(e) = made {
            st.notice = Some(e.0);
            return;
        }
    }
    refresh_forms(st, s);
    if let Err(e) = s.kiosk_signal(None) {
        st.notice = Some(e.0);
    }
}

/// FormPatientForms' loop over the picked sheets: each is made and filled, the ones with procedure grids after
/// FormSheetProcSelect; the fill window shows the last one.
fn make_sheets(st: &mut State, s: &mut Session, pat: i64, mut pending: Vec<PickDef>, mut last: Option<Filled>, kiosk: bool) {
    if kiosk {
        if let Some(mut f) = last.take() {
            if let Err(e) = s.kiosk_save_new(&mut f) {
                st.notice = Some(e.0);
                return;
            }
        }
        return make_kiosk(st, s, pat, pending, false);
    }
    while !pending.is_empty() {
        if cd_core::sheets_fill::grids::has_proc_grids(&pending[0].sheet.fields) {
            match s.sheet_proc_picks(pat) {
                Ok(rows) => st.proc_select = Some(ProcSelectWin { pat_num: pat, rows, sel: vec![], pending, last, kiosk: false, referral: None }),
                Err(e) => st.notice = Some(e.0),
            }
            return;
        }
        let pick = pending.remove(0);
        match s.sheet_create(&pick, pat) {
            Ok(f) => last = Some(f),
            Err(e) => {
                st.notice = Some(e.0);
                return;
            }
        }
    }
    if let Some(f) = last {
        st.fill = Some(FillWin { f, editing: None, drawing: None, copy_of: None, saved_label: false, pen: None, erase: false, compose: None, compose_signal: None });
    }
}

/// FormSheetProcSelect: OK needs at least one procedure; Cancel makes the sheet without them.
fn show_proc_select(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.proc_select.as_mut() else { return };
    let mut open = true;
    let (mut ok, mut cancel) = (false, false);
    win("Select Procedures", "sf_proc_select").open(&mut open).default_width(620.0).show(ctx, |ui| {
        let heads = [("Date", 67.0), ("Th", 27.0), ("Surf", 40.0), ("Description", 318.0), ("Stat", 30.0), ("Amount", 63.0), ("Code", 60.0)];
        ui.horizontal(|ui| {
            for (h, wd) in heads {
                ui.add_sized(vec2(wd, 16.0), egui::Label::new(RichText::new(h).strong()));
            }
        });
        egui::ScrollArea::vertical().max_height(360.0).stick_to_bottom(true).show(ui, |ui| {
            for (i, r) in w.rows.iter().enumerate() {
                let on = w.sel.contains(&i);
                let resp = ui.horizontal(|ui| {
                    let mut any = false;
                    for (j, (_, wd)) in heads.iter().enumerate() {
                        let text = r.cells.get(j).cloned().unwrap_or_default();
                        any |= ui.add_sized(vec2(*wd, 16.0), egui::Button::selectable(on, text)).clicked();
                    }
                    any
                });
                if resp.inner {
                    // Click toggles the row (the grid is multi-select).
                    if let Some(k) = w.sel.iter().position(|x| *x == i) {
                        w.sel.remove(k);
                    } else {
                        w.sel.push(i);
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                ok = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if ok && w.sel.is_empty() {
        st.notice = Some("Please select at least 1 procedure.".into());
        return;
    }
    if !(ok || cancel || !open) {
        return;
    }
    let mut w = st.proc_select.take().unwrap();
    let mut sel = w.sel.clone();
    sel.sort();
    let procs: Vec<i64> = sel.iter().map(|i| w.rows[*i].proc_num).collect();
    let pick = w.pending.remove(0);
    if let Some(referral_num) = w.referral {
        let procs = if ok { Some(procs) } else { None };
        return letters::letter_appt_step(st, s, pick, w.pat_num, Some(letters::Referral { referral_num, procs }));
    }
    let made = if ok { s.sheet_create_with_procs(&pick, w.pat_num, Some(&procs)) } else { s.sheet_create(&pick, w.pat_num) };
    match made {
        Ok(f) => make_sheets(st, s, w.pat_num, w.pending, Some(f), w.kiosk),
        Err(e) => st.notice = Some(e.0),
    }
}

fn answer_ask(st: &mut State, s: &mut Session, a: Ask, yes: bool) {
    if let Ask::KioskNoMobile = a {
        // No skips the sheet; either way the rest carry on.
        if let Some((pat, mut picks)) = st.kiosk.to_kiosk.take() {
            let first = picks.remove(0);
            let mut todo = picks;
            if yes {
                todo.insert(0, first);
                return make_kiosk(st, s, pat, todo, true);
            }
            return make_kiosk(st, s, pat, todo, false);
        }
        return;
    }
    if !yes {
        return;
    }
    match a {
        Ask::Delete => {
            let kiosk = st.fill.as_ref().is_some_and(|w| w.f.sheet.show_in_terminal > 0);
            if kiosk {
                st.ask = Some(Ask::DeleteKiosk);
            } else {
                delete(st, s);
            }
        }
        Ask::DeleteKiosk => delete(st, s),
        Ask::OtherEdits(close) => save(st, s, close, true),
        Ask::PreFillPick(sheet_num) => {
            let ty = s.db.select_one::<Sheet>(sheet_num).ok().flatten().map(|x| x.sheet_type).unwrap_or_default();
            match s.prefill_choices(ty) {
                Ok(list) => st.picker = Some(PickerWin { list, sel: vec![], search: String::new(), kind: PickKind::PreFill(sheet_num) }),
                Err(e) => st.notice = Some(e.0),
            }
        }
        Ask::KioskNoMobile => {}
    }
}

fn delete(st: &mut State, s: &mut Session) {
    let Some(w) = st.fill.as_ref() else { return };
    if let Err(e) = s.sheet_fill_delete(&w.f) {
        st.notice = Some(e.0);
        return;
    }
    st.fill = None;
    st.closed_ok = true;
    st.last_ok = Some(None);
    refresh_forms(st, s);
}

/// ValidateSaveAndExit (or the exam sheet's Save, which keeps the window open).
fn save(st: &mut State, s: &mut Session, close: bool, asked: bool) {
    let Some(w) = st.fill.as_mut() else { return };
    if let Some(m) = Session::sheet_fill_check(&w.f) {
        st.notice = Some(m);
        return;
    }
    if !asked {
        match s.sheet_edited_elsewhere(&w.f) {
            Ok(true) => {
                st.ask = Some(Ask::OtherEdits(close));
                return;
            }
            Ok(false) => {}
            Err(e) => {
                st.notice = Some(e.0);
                return;
            }
        }
    }
    if let Err(e) = s.sheet_fill_save(&mut w.f, close) {
        st.notice = Some(e.0);
        return;
    }
    if close {
        if let Some(o) = w.copy_of.clone() {
            if let Err(e) = s.sheet_copy_log(&o) {
                st.notice = Some(e.0);
            }
        }
        st.last_ok = Some(Some(w.f.clone()));
        st.fill = None;
        st.closed_ok = true;
    } else {
        w.saved_label = true;
    }
    refresh_forms(st, s);
}

/// The PDF and Print buttons (butPDF_Click, butPrint_Click): the State box checked, the sheet saved and read back
/// from the database, then the PDF file opened (and logged) or the sheet printed; the window closes.
fn output(st: &mut State, s: &mut Session, pdf: bool) {
    let Some(w) = st.fill.as_mut() else { return };
    if let Some(m) = sheets_fill::state_check(&w.f) {
        st.notice = Some(m);
        return;
    }
    // A new referral letter with its procedures or tooth chart prints as it is (IsNewReferralLetterWithProcsOrChart):
    // those aren't saved.
    let keep = w.f.is_new
        && w.f.sheet.sheet_type == cd_model::SheetTypeEnum::ReferralLetter
        && w.f.fields.iter().any(|x| x.field_name == cd_core::sheets_fill::referral_letter::COMPLETED_GRID || x.field_name == "toothChart");
    if !w.f.read_only {
        if let Err(e) = s.sheet_fill_save(&mut w.f, false) {
            st.notice = Some(e.0);
            return;
        }
    }
    let copy_of = w.copy_of.clone();
    let reread = if keep { Ok(Some(w.f.clone())) } else { s.sheet_open(w.f.sheet.sheet_num) };
    let f = match reread {
        Ok(Some(f)) => f,
        Ok(None) => {
            st.notice = Some("The sheet has been deleted.".into());
            st.fill = None;
            refresh_forms(st, s);
            return;
        }
        Err(e) => {
            st.notice = Some(e.0);
            return;
        }
    };
    let done = if pdf { make_pdf(s, &f) } else { print_sheet(s, &f) };
    match done {
        Ok(true) => {}
        Ok(false) => return,
        Err(m) => {
            st.notice = Some(m);
            return;
        }
    }
    if let Some(o) = copy_of {
        if let Err(e) = s.sheet_copy_log(&o) {
            st.notice = Some(e.0);
        }
    }
    st.last_ok = Some(Some(f.clone()));
    st.fill = None;
    st.closed_ok = true;
    refresh_forms(st, s);
}

/// PDF and Print for a payment plan's sheet: the State box checked, SaveSignaturePayPlan, then the sheet as printed
/// (the plan's signature drawn from the plan); the window closes with OK.
fn pp_output(st: &mut State, s: &mut Session, pdf: bool) {
    let Some(w) = st.fill.as_mut() else { return };
    if let Some(m) = sheets_fill::state_check(&w.f) {
        st.notice = Some(m);
        return;
    }
    let plan = match s.pay_plan_sheet_save_sig(&mut w.f) {
        Ok(p) => p,
        Err(e) => {
            st.notice = Some(e.0);
            return;
        }
    };
    st.pp_saved = Some(plan);
    let f = cd_core::pay_plans::sheet::pay_plan_print_copy(&w.f);
    let done = if pdf { make_pdf(s, &f) } else { print_sheet(s, &f) };
    match done {
        Ok(true) => {}
        Ok(false) => return,
        Err(m) => {
            st.notice = Some(m);
            return;
        }
    }
    st.fill = None;
    st.closed_ok = true;
}

/// SheetPrinting.CreatePdf to a temporary file, opened with the computer's PDF program, then the log entry.
fn make_pdf(s: &mut Session, f: &Filled) -> Result<bool, String> {
    let bytes = s.sheet_pdf(f);
    let dir = std::env::temp_dir().join("communitydental");
    let _ = std::fs::create_dir_all(&dir);
    let name: String = format!("{:08x}", (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) as u64) & 0xffff_ffff);
    let path = dir.join(format!("{name}.pdf"));
    std::fs::write(&path, bytes).map_err(|e| format!("An error has occurred while trying to create this document\r\n{e}"))?;
    super::printing::open_file(&path.to_string_lossy())?;
    s.sheet_pdf_log(&f.sheet).map_err(|e| e.0)?;
    Ok(true)
}

/// print_sheet for other windows (a payment plan's sheet printed straight from its window).
pub(super) fn print_sheet_pub(s: &mut Session, f: &Filled) -> Result<bool, String> {
    print_sheet(s, f)
}

/// SheetPrinting.Print: the printer for the sheet's situation, the Printing log entry once it's chosen.
fn print_sheet(s: &mut Session, f: &Filled) -> Result<bool, String> {
    let sit = cd_core::sheets_print::print_situation(f.sheet.sheet_type, false);
    print_sheets(s, std::slice::from_ref(f), sit, &Session::sheet_print_text(&f.sheet), f.sheet.pat_num)
}

/// Prints sheets as one job (SheetPrintingJob.TryPrint for one, PrintBatch for several): every sheet's pages in
/// turn, the printer for the situation (PrintSituation's value), the Printing log entry `title` for `pat` once the
/// printer is chosen. Ok(false) when the print dialog was cancelled.
pub(super) fn print_sheets(s: &mut Session, sheets: &[Filled], situation: i32, title: &str, pat: i64) -> Result<bool, String> {
    use cd_core::sheets_print::{self, Doc, Mode};
    super::printing::check()?;
    let Some(first) = sheets.first() else { return Ok(false) };
    let mut doc = Doc { pages: vec![] };
    for f in sheets {
        doc.pages.extend(s.sheet_layout(f, Mode::Print).pages);
    }
    let target = s.print_target(situation, &super::printing::installed()).map_err(|e| e.0)?;
    let paper = super::printing::Paper { size: sheets_print::paper_size(&first.sheet), landscape: first.sheet.is_landscape };
    let text = title.to_string();
    let mut log = || s.print_log(pat, &text).map_err(|e| e.0);
    match super::printing::print(&doc, title, 1, &target, paper, &mut log)? {
        super::printing::Outcome::Printed => Ok(true),
        super::printing::Outcome::Cancelled => Ok(false),
    }
}

/// FormRpRouting.PrintRoutingSlips: one slip per appointment that still exists, on the given custom sheet (0 for
/// the internal one), printed as one batch (SheetPrinting.PrintBatch, "Batch of ... printed", no patient).
pub(super) fn print_routing_slips(s: &mut Session, apt_nums: &[i64], sheet_def_num: i64) -> Result<(), String> {
    let def = s.routing_slip_def(Some(sheet_def_num)).map_err(|e| e.0)?;
    let sheets = s.routing_slips(&def, apt_nums).map_err(|e| e.0)?;
    let Some(first) = sheets.first() else { return Err("There are no routing slips to print.".into()) };
    // PrintBatch's situation: label sheets on the label printer, everything else the default one.
    let sit = match first.sheet.sheet_type {
        SheetTypeEnum::LabelPatient | SheetTypeEnum::LabelCarrier | SheetTypeEnum::LabelReferral => 2,
        _ => 0,
    };
    let title = format!("Batch of {} printed", first.sheet.description);
    print_sheets(s, &sheets, sit, &title, 0)?;
    Ok(())
}

fn color(argb: i32) -> Color32 {
    if argb == 0 {
        return Color32::BLACK;
    }
    let u = argb as u32;
    Color32::from_rgb((u >> 16) as u8, (u >> 8) as u8, u as u8)
}

/// FrmAutoNoteCompose over the fill window (drawn after it, on top): its Load, then the window until Save or Cancel;
/// either way the floating text box opens on the field with the result (or the text as it was) and the signatures clear.
fn show_compose(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.fill.as_mut() else { return };
    if let Some((i, before, cw)) = w.compose.as_mut() {
        if !cw.started {
            cw.started = true;
            match s.auto_note_compose_open(before) {
                Ok(c) => cw.c = c,
                Err(e) => {
                    st.notice = Some(e.0);
                    w.compose = None;
                    return;
                }
            }
        }
        let done = match super::auto_note_compose::show(ctx, cw) {
            super::auto_note_compose::Closed::Open => None,
            super::auto_note_compose::Closed::Saved(t) => Some(t),
            super::auto_note_compose::Closed::Cancelled => Some(before.clone()),
        };
        if let Some(text) = done {
            let i = *i;
            match s.auto_note_compose_close(&cw.c) {
                Ok(sig) => w.compose_signal = sig,
                Err(e) => st.notice = Some(e.0),
            }
            w.compose = None;
            w.f.clear_sigs();
            w.editing = Some((i, text.replace("\r\n", "\n")));
        }
    }
}

fn show_fill(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    // IsInTerminal: the kiosk hides the boxes and the buttons a patient shouldn't use.
    let terminal = st.kiosk.filling.is_some();
    let Some(w) = st.fill.as_mut() else { return };
    let mut open = true;
    let mut act: Option<&str> = None;
    let editable = !w.f.read_only && !w.f.locked;
    // A payment plan's sheet hides the kiosk box, the note, OK, Delete and To Kiosk; Save saves its signature.
    let pay_plan = w.f.pay_plan.is_some();
    let title = if w.f.is_new { "Fill Sheet (new)" } else { "Fill Sheet" };
    let screen = ctx.content_rect();
    win(title, "sf_fill").open(&mut open).default_pos(pos2(20.0, 20.0)).max_height(screen.height() - 40.0).show(ctx, |ui| {
        if !terminal {
        ui.horizontal(|ui| {
            ui.label("Date time");
            ui.add_enabled(!w.f.read_only, egui::TextEdit::singleline(&mut w.f.date_text).desired_width(130.0));
            ui.label("Description");
            ui.add_enabled(!w.f.read_only, egui::TextEdit::singleline(&mut w.f.description).desired_width(180.0));
            if !pay_plan {
                ui.label("Show in Kiosk");
                ui.add_enabled(!w.f.read_only, egui::TextEdit::singleline(&mut w.f.kiosk_text).desired_width(40.0));
            }
        });
        if !pay_plan {
            ui.horizontal(|ui| {
                ui.label("Note");
                ui.add_enabled(!w.f.read_only, egui::TextEdit::singleline(&mut w.f.note).desired_width(520.0));
            });
        }
        }
        // A fixed size for the sheet area, so the window keeps its size from frame to frame.
        let (pw, ph) = if w.f.sheet.is_landscape { (w.f.sheet.height, w.f.sheet.width) } else { (w.f.sheet.width, w.f.sheet.height) };
        let cw = (pw as f32 + 16.0).min((screen.width() - 80.0).max(400.0));
        let ch = (ph as f32 + 16.0).min((screen.height() - 230.0).max(200.0));
        ui.allocate_ui(vec2(cw, ch), |ui| {
            ui.set_min_size(vec2(cw, ch));
            egui::ScrollArea::both().id_salt("sf_canvas").auto_shrink([false, false]).max_height(ch).max_width(cw).show(ui, |ui| {
                // The compose window is modal: the sheet takes no clicks while it is open.
                let live = editable && w.compose.is_none();
                canvas(ui, w, live);
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled(editable, egui::Checkbox::new(&mut w.erase, "Erase"));
            for k in 0..w.f.sigs.len() {
                let sg = &w.f.sigs[k];
                let name = w.f.fields[sg.field].ui_label_mobile.clone();
                let label = if name.trim().is_empty() { format!("Signature {}", k + 1) } else { name };
                let state = if sg.invalid {
                    "Invalid Signature"
                } else if sg.strokes.is_empty() {
                    "Not signed"
                } else {
                    "Signed"
                };
                ui.label(format!("{label}: {state}"));
                if ui.add_enabled(editable, egui::Button::new("Clear Signature")).clicked() {
                    let fi = sg.field;
                    w.f.sign(fi, vec![]);
                }
            }
        });
        ui.horizontal(|ui| {
            if w.f.locked && !w.f.read_only && ui.button("Unlock").clicked() {
                w.f.locked = false;
            }
            if !terminal {
            if !pay_plan && ui.add_enabled(w.f.can_delete && !w.f.read_only, egui::Button::new("Delete")).clicked() {
                act = Some("delete");
            }
            // To Kiosk (butToKiosk): not for statements or payment plans.
            if !matches!(w.f.sheet.sheet_type, SheetTypeEnum::Statement | SheetTypeEnum::PaymentPlan) && ui.add_enabled(!w.f.read_only, egui::Button::new("To Kiosk")).clicked() {
                act = Some("to_kiosk");
            }
            let out = !w.f.read_only;
            ui.add_enabled(false, egui::Button::new("Print/Email")).on_disabled_hover_text("E-mailing sheets is not built yet in this program.");
            if ui.add_enabled(out, egui::Button::new("PDF")).clicked() {
                act = Some("pdf");
            }
            if ui.add_enabled(out, egui::Button::new("Print")).clicked() {
                act = Some("print");
            }
            ui.add_enabled(false, egui::Button::new("Email")).on_disabled_hover_text("E-mailing sheets is not built yet in this program.");
            }
            if w.f.sheet.sheet_type == SheetTypeEnum::ExamSheet && !w.f.read_only {
                if ui.button(if w.saved_label { "Saved" } else { "Save" }).clicked() {
                    act = Some("save");
                }
            }
            if pay_plan {
                if !w.f.locked && ui.button("Save").clicked() {
                    act = Some("pp_save");
                }
            } else {
                let ok = if w.f.sheet.sheet_type == SheetTypeEnum::ExamSheet { "Save & Close" } else { "OK" };
                if ui.add_enabled(!w.f.read_only, egui::Button::new(ok)).clicked() {
                    act = Some("ok");
                }
            }
            if ui.button("Cancel").clicked() {
                act = Some("cancel");
            }
        });
    });
    if !open || act == Some("cancel") {
        st.fill = None;
        refresh_forms(st, s);
        return;
    }
    // Text typed into a field is written back before any button acts (the text box loses focus).
    if act.is_some() {
        if let Some((i, text)) = w.editing.take() {
            w.f.set_text(i, &text);
        }
    }
    match act {
        Some("ok") => save(st, s, true, false),
        Some("to_kiosk") => {
            // butToKiosk_Click: the next kiosk number (at most 255), saved, logged and closed.
            match s.kiosk_next_number(w.f.sheet.pat_num) {
                Ok(n) => {
                    w.f.kiosk_text = n.to_string();
                    save(st, s, true, false);
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        Some("save") => save(st, s, false, false),
        Some("pp_save") => match s.pay_plan_sheet_save(&mut w.f) {
            Ok(p) => {
                st.pp_saved = Some(p);
                st.fill = None;
                st.closed_ok = true;
            }
            Err(e) => st.notice = Some(e.0),
        },
        Some("pdf") if pay_plan => pp_output(st, s, true),
        Some("print") if pay_plan => pp_output(st, s, false),
        Some("pdf") => output(st, s, true),
        Some("print") => output(st, s, false),
        Some("delete") => {
            if w.f.is_new {
                st.fill = None;
            } else {
                st.ask = Some(Ask::Delete);
            }
        }
        _ => {}
    }
}

/// The sheet drawn as 24.3's panelMain_Paint draws it, with its clicks: check boxes tick, text fields open a box to
/// type in, signature boxes take a drawn signature.
fn canvas(ui: &mut egui::Ui, w: &mut FillWin, editable: bool) {
    let sheet = &w.f.sheet;
    let (pw, ph) = if sheet.is_landscape { (sheet.height, sheet.width) } else { (sheet.width, sheet.height) };
    let bottom = w.f.fields.iter().map(|f| f.y_pos + f.height + 1).max().unwrap_or(0).max(ph);
    let (rect, resp) = ui.allocate_exact_size(vec2(pw as f32, bottom as f32), Sense::click_and_drag());
    let origin = rect.min;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::WHITE);
    let at = |x: f32, y: f32| origin + vec2(x, y);
    let to_doc = |p: Pos2| ((p.x - origin.x).round() as i32, (p.y - origin.y).round() as i32);
    let text_at = |p: &egui::Painter, r: Rect, text: &str, c: Color32, size: f32, bold: bool, align: i32| {
        let fid = FontId::proportional((size.max(2.0) * 96.0 / 72.0).max(6.0));
        let galley = p.layout(text.replace('\r', ""), fid, c, r.width().max(1.0));
        let x = match align {
            1 => r.right() - galley.size().x,
            2 => r.center().x - galley.size().x / 2.0,
            _ => r.left(),
        };
        let clip = p.with_clip_rect(r.expand(1.0).intersect(rect));
        clip.galley(pos2(x, r.top()), galley.clone(), c);
        if bold {
            clip.galley(pos2(x + 0.6, r.top()), galley, c);
        }
    };
    let mut order: Vec<usize> = (0..w.f.fields.len()).collect();
    order.sort_by_key(|&i| match w.f.fields[i].field_type {
        T::Image | T::PatImage => 0,
        T::Line | T::Rectangle => 2,
        T::OutputText | T::InputField | T::StaticText => 4,
        T::CheckBox => 5,
        T::SigBox | T::SigBoxPractice => 6,
        _ => 9,
    });
    for &i in &order {
        let f = &w.f.fields[i];
        let r = Rect::from_min_size(at(f.x_pos as f32, f.y_pos as f32), vec2(f.width as f32, f.height as f32));
        let c = color(f.item_color);
        match f.field_type {
            T::StaticText | T::OutputText => text_at(&painter, r, &f.field_value, c, f.font_size, f.font_is_bold, f.text_align),
            T::InputField => {
                painter.rect_filled(r, 0.0, Color32::from_rgb(245, 245, 200));
                text_at(&painter, r, &f.field_value, c, f.font_size, f.font_is_bold, f.text_align);
            }
            T::CheckBox => {
                if f.field_value == "X" {
                    painter.line_segment([r.left_top(), r.right_bottom()], Stroke::new(1.6, Color32::BLACK));
                    painter.line_segment([r.right_top(), r.left_bottom()], Stroke::new(1.6, Color32::BLACK));
                }
            }
            T::Line => {
                painter.line_segment([at(f.x_pos as f32, f.y_pos as f32), at((f.x_pos + f.width) as f32, (f.y_pos + f.height) as f32)], Stroke::new(1.0, c));
            }
            T::Rectangle => {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, c), StrokeKind::Inside);
            }
            T::SigBox | T::SigBoxPractice => {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(120)), StrokeKind::Inside);
                if let Some(sg) = w.f.sigs.iter().find(|x| x.field == i) {
                    if sg.invalid {
                        text_at(&painter, r, "Invalid Signature", Color32::RED, 9.0, false, 0);
                    }
                    let mut strokes = sg.strokes.clone();
                    if let Some((fi, cur)) = &w.drawing {
                        if *fi == i {
                            strokes.push(cur.clone());
                        }
                    }
                    for st in &strokes {
                        for pair in st.windows(2) {
                            painter.line_segment([r.min + vec2(pair[0].0, pair[0].1), r.min + vec2(pair[1].0, pair[1].1)], Stroke::new(1.5, Color32::BLACK));
                        }
                    }
                    let signed = f.date_time_sig;
                    if !sg.strokes.is_empty() && !sg.changed && signed.date().format("%Y").to_string() != "0001" {
                        let t = format!("Signed: {} {}", cd_core::format::short_date(signed.date()), cd_core::format::short_time(signed));
                        text_at(&painter, Rect::from_min_size(r.left_bottom() + vec2(1.0, -15.0), vec2(r.width(), 14.0)), &t, Color32::BLACK, 8.25, false, 0);
                    }
                }
            }
            T::Image if f.field_name == "Patient Info.gif" => {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(200)), StrokeKind::Inside);
                text_at(&painter, r, "Patient Info", Color32::DARK_GRAY, 9.0, false, 0);
            }
            T::Grid if w.f.grids.iter().any(|(n, _)| *n == f.field_name) => {
                // The grid as DrawFieldGridHelper lays it out: a header band, then each row at its place.
                let g = &w.f.grids.iter().find(|(n, _)| *n == f.field_name).unwrap().1;
                let heights = g.row_heights();
                let page = if sheet.is_landscape { sheet.width } else { sheet.height };
                let (rows, _) = g.sheet_rows(&heights, f.y_pos, page, 40, 60);
                let gw = g.width() as f32;
                for (k, sr) in rows.iter().enumerate() {
                    let mut y = sr.y as f32;
                    if sr.header {
                        let hr = Rect::from_min_size(at(f.x_pos as f32, y), vec2(gw, 15.0));
                        painter.rect_filled(hr, 0.0, Color32::from_gray(211));
                        painter.rect_stroke(hr, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
                        let mut cx = f.x_pos as f32;
                        for c in &g.cols {
                            let cr = Rect::from_min_size(at(cx, y), vec2(c.width as f32, 15.0));
                            text_at(&painter, cr, &c.heading, Color32::BLACK, 8.5, true, 2);
                            cx += c.width as f32;
                        }
                        y += 15.0;
                    }
                    let rr = Rect::from_min_size(at(f.x_pos as f32, y), vec2(gw, heights[k] as f32));
                    painter.line_segment([rr.left_bottom(), rr.right_bottom()], Stroke::new(1.0, Color32::from_gray(220)));
                    let mut cx = f.x_pos as f32;
                    for (j, c) in g.cols.iter().enumerate() {
                        let cr = Rect::from_min_size(at(cx + 2.0, y), vec2(c.width as f32 - 2.0, heights[k] as f32));
                        text_at(&painter, cr, g.rows[k].cells.get(j).map(|x| x.as_str()).unwrap_or(""), Color32::BLACK, g.size, g.font_bold, 0);
                        cx += c.width as f32;
                    }
                }
            }
            T::Drawing => {
                // DrawFieldDrawing: lines through the points, a 2 pixel black pen.
                let pts: Vec<Pos2> = f
                    .field_value
                    .split(';')
                    .filter(|p| !p.is_empty())
                    .filter_map(|p| {
                        let mut it = p.split(',');
                        Some(at(it.next()?.trim().parse::<f32>().ok()?, it.next()?.trim().parse::<f32>().ok()?))
                    })
                    .collect();
                for pair in pts.windows(2) {
                    painter.line_segment([pair[0], pair[1]], Stroke::new(2.0, Color32::BLACK));
                }
            }
            T::Special if f.field_name == "toothChart" && w.f.chart.is_some() => {
                // DrawFieldSpecial: the picture kept in proportion inside the field.
                let img = w.f.chart.as_ref().unwrap();
                let id = ui.scope_id().with(("rl_chart", std::sync::Arc::as_ptr(img) as usize));
                let tex = match ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id)) {
                    Some(t) => t,
                    None => {
                        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                        let t = ui.ctx().load_texture("rl_chart", ci, egui::TextureOptions::LINEAR);
                        ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
                        t
                    }
                };
                let (cw, ch) = (img.width() as f32, img.height() as f32);
                let s = (r.width() / cw).min(r.height() / ch);
                let ir = Rect::from_center_size(r.center(), vec2(cw * s, ch * s));
                painter.image(tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            T::Special if f.field_name == "toothChartLegend" && w.f.legend.is_some() => {
                // DrawToothChartLegend: centered on the sheet, a swatch before each word (Complete is half
                // complete, half existing-current).
                let cols = w.f.legend.unwrap();
                let c32 = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
                let words = cd_core::treat_plan_print::LEGEND_WORDS;
                let total: i32 = words.iter().map(|x| x.1).sum();
                let mut x = 0.5 * (sheet.width - (total + 123)) as f32;
                let y = f.y_pos as f32;
                let sw = |x: f32, wd: f32, c: [u8; 3]| {
                    painter.rect_filled(Rect::from_min_size(at(x, y), vec2(wd, 14.0)), 0.0, c32(c));
                };
                for (i, (text, wd)) in words.iter().enumerate() {
                    match i {
                        0 => sw(x, 14.0, cols[3]),
                        1 => {
                            sw(x, 7.0, cols[1]);
                            sw(x + 7.0, 7.0, cols[2]);
                        }
                        2 => sw(x, 14.0, cols[4]),
                        _ => sw(x, 14.0, cols[0]),
                    }
                    text_at(&painter, Rect::from_min_size(at(x + 16.0, y), vec2(*wd as f32 + 4.0, 14.0)), text, Color32::BLACK, 9.0, false, 0);
                    x += (wd + 23 + 16) as f32;
                }
            }
            T::ComboBox => {
                let hover = resp.hover_pos().is_some_and(|p| r.contains(p));
                combo_chart::draw_combo(&painter, r, f, editable, hover);
            }
            T::ScreenChart => combo_chart::draw_chart(&painter, origin, f),
            T::MobileHeader | T::Parameter => {}
            _ => {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(200)), StrokeKind::Inside);
            }
        }
    }
    if let Some(pts) = &w.pen {
        for pair in pts.windows(2) {
            painter.line_segment([at(pair[0].0 as f32, pair[0].1 as f32), at(pair[1].0 as f32, pair[1].1 as f32)], Stroke::new(2.0, Color32::BLACK));
        }
    }
    // The floating text box over the field being typed in.
    if let Some((i, text)) = w.editing.as_mut() {
        let f = &w.f.fields[*i];
        let r = Rect::from_min_size(at(f.x_pos as f32 + 2.5, f.y_pos as f32), vec2((f.width - 1) as f32, f.height.max(18) as f32));
        let multiline = f.height > 22 || f.growth_behavior != GrowthBehaviorEnum::None;
        let te = if multiline { egui::TextEdit::multiline(text) } else { egui::TextEdit::singleline(text) };
        let te = te.font(FontId::proportional((f.font_size.max(2.0) * 96.0 / 72.0).max(6.0))).frame(egui::Frame::NONE).background_color(Color32::from_rgb(245, 245, 200));
        let r2 = ui.put(r, te.interactive(!f.is_locked));
        if !r2.has_focus() && !r2.gained_focus() {
            r2.request_focus();
        }
    }
    if !editable {
        return;
    }
    // A combo box's or screen chart box's menu takes the clicks while it is open.
    if combo_chart::show_menu(ui.ctx(), origin, &mut w.f) {
        return;
    }
    let (pressed, down, released, latest) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.interact_pos()));
    if pressed && resp.hovered() {
        let Some(p) = latest else { return };
        let (x, y) = to_doc(p);
        if let Some(m) = combo_chart::chart_hit(&w.f.fields, x, y) {
            // The screen chart is a control over the sheet: its boxes open their menus, the rest of it takes the click.
            if let Some((i, text)) = w.editing.take() {
                w.f.set_text(i, &text);
            }
            if m.tooth.is_some() {
                combo_chart::set_menu(ui.ctx(), Some(m));
            }
            return;
        }
        // Typing stops when the user clicks elsewhere.
        if let Some((i, text)) = w.editing.take() {
            let f = &w.f.fields[i];
            if x >= f.x_pos && x <= f.x_pos + f.width && y >= f.y_pos && y <= f.y_pos + f.height {
                w.editing = Some((i, text));
                return;
            }
            w.f.set_text(i, &text);
        }
        if let Some(k) = w.f.sigs.iter().find(|sg| {
            let f = &w.f.fields[sg.field];
            x >= f.x_pos && x <= f.x_pos + f.width && y >= f.y_pos && y <= f.y_pos + f.height
        }) {
            let fi = k.field;
            let f = &w.f.fields[fi];
            w.drawing = Some((fi, vec![((x - f.x_pos) as f32, (y - f.y_pos) as f32)]));
            return;
        }
        if w.erase {
            w.f.erase_at(x, y);
            return;
        }
        let Some(i) = sheets_fill::hit_test(&w.f.fields, x, y) else {
            // Can draw everywhere else, unless a signature was started (it would be invalidated).
            if !w.f.sigs.iter().any(|s| s.changed && !s.strokes.is_empty()) {
                w.pen = Some(vec![(x, y)]);
            }
            return;
        };
        match w.f.fields[i].field_type {
            T::CheckBox => w.f.check(i),
            T::ComboBox => {
                // CreateFloatingComboOptions: the options under the box, and ClearSigs.
                w.f.clear_sigs();
                let f = &w.f.fields[i];
                combo_chart::set_menu(ui.ctx(), Some(combo_chart::Menu { field: i, tooth: None, at: (f.x_pos, f.y_pos + f.height) }));
            }
            T::InputField if cd_core::auto_note_compose::has_prompt(&w.f.fields[i].field_value) => {
                // CreateFloatingTextBox: an input field with auto note prompts opens FrmAutoNoteCompose first.
                let value = w.f.fields[i].field_value.clone();
                w.compose = Some((i, value, super::auto_note_compose::ComposeWin::new(Default::default())));
            }
            T::InputField | T::StaticText | T::OutputText => {
                w.f.clear_sigs();
                let text = w.f.fields[i].field_value.replace("\r\n", "\n").replace('\n', "\r\n").replace("\r\n", "\n");
                w.editing = Some((i, text));
            }
            _ => {}
        }
    } else if down && w.erase {
        if let Some(p) = latest {
            let (x, y) = to_doc(p);
            w.f.erase_at(x, y);
        }
    } else if down && w.pen.is_some() {
        if let (Some(pts), Some(p)) = (w.pen.as_mut(), latest) {
            pts.push(to_doc(p));
        }
    } else if down {
        if let (Some((fi, cur)), Some(p)) = (w.drawing.as_mut(), latest) {
            let (x, y) = to_doc(p);
            let f = &w.f.fields[*fi];
            let pt = (((x - f.x_pos).clamp(0, f.width)) as f32, ((y - f.y_pos).clamp(0, f.height)) as f32);
            if cur.last() != Some(&pt) {
                cur.push(pt);
            }
        }
    }
    if released {
        if let Some(pts) = w.pen.take() {
            w.f.add_drawing(&pts);
        }
        if let Some((fi, cur)) = w.drawing.take() {
            let mut strokes = w.f.sigs.iter().find(|x| x.field == fi).map(|x| if x.changed || !x.invalid { x.strokes.clone() } else { vec![] }).unwrap_or_default();
            strokes.push(cur);
            w.f.sign(fi, strokes);
        }
    }
}
