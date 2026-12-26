//! Manage > Import Ins Plans (only with public health on): the 834 files in the import folder (FormEtrans834Import),
//! then the oldest one's members in the preview (FormEtrans834Preview) and its Save, which imports them.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::ins_import834::{FileList, ImportCounts, Preview, PREVIEW_COLUMNS};
use cd_core::Session;
use cd_model::Patient;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

const FILES_HELP: &str = "All files in the selected directory are shown below.\nIf a file is not an X12 file or is an X12 file but is not an 834, then an error will display in the Errors column.\nEach 834 contains a date and time.  The oldest 834 must be imported before newer 834s are imported to preserve the order of insurance plan changes.\nThe oldest 834 will be automatically selected.  When you click OK, only the selected 834 will be imported.\nIf there are multiple 834s displayed below, then run this tool multiple times to import all 834s.";
const PREVIEW_HELP: &str = "The PatNum column is set automatically based on patient first name, last name and birth date if there is exactly one match.\nIf multiple patients are matched, then the PatNum column will say \"Multiple\".\nIf no patient was matched, then the PatNum will be blank.\nDouble-click on a row in the grid to pick a patient if the matching did not work automatically.\nWhen you click OK, patients with multiple matches will be skipped and patients without a match will be created automatically if the checkbox is set below.";

#[derive(Default)]
struct PatPick {
    row: usize,
    text: String,
    found: Vec<Patient>,
    selected: Option<usize>,
}

/// The import window, then the preview (24.3 closes the first as the second opens).
#[derive(Default)]
pub(super) struct Ins834State {
    pub(super) path: String,
    pub(super) list: FileList,
    pub(super) preview: Option<Preview>,
    sel: Option<usize>,
    /// The question Save is asking (index into its questions).
    question: Option<usize>,
    pick: Option<PatPick>,
    pub(super) notice: Option<String>,
    /// The summary after the import (MsgBoxCopyPaste), and the archive failures before it.
    pub(super) done: Option<(ImportCounts, String)>,
}

impl Ins834State {
    /// FormEtrans834Import_Load.
    pub(super) fn open(s: &mut Session) -> Result<Ins834State, String> {
        let path = s.ins834_open().map_err(|e| e.0)?;
        let list = cd_core::ins_import834::list_files(&path);
        Ok(Ins834State { path, list, ..Default::default() })
    }
}

impl Main {
    pub(super) fn open_ins834(&mut self) -> Outcome<()> {
        // A preview still open comes to the front instead.
        if self.ins834.is_some() {
            return Ok(());
        }
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match Ins834State::open(&mut self.session) {
            Ok(st) => self.ins834 = Some(Box::new(st)),
            Err(e) => self.manage_ui.message = Some(e),
        }
        Ok(())
    }

    pub(super) fn show_ins834(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.ins834 else { return Ok(()) };
        let close = show(ctx, &mut self.session, st);
        if close {
            self.ins834 = None;
        }
        Ok(())
    }
}

/// Draws the open window; true when it closed.
pub(super) fn show(ctx: &egui::Context, s: &mut Session, st: &mut Ins834State) -> bool {
    if let Some((counts, text)) = &st.done {
        let mut ok = false;
        egui::Modal::new(egui::Id::unique("ins834_done")).show(ctx, |ui| {
            ui.set_min_width(420.0);
            for m in &counts.messages {
                ui.colored_label(Color32::DARK_RED, m);
            }
            let mut t = text.clone();
            ui.add(TextEdit::multiline(&mut t).desired_width(400.0).desired_rows(8));
            ok = ui.add(Button::new("OK").min_size(vec2(80.0, 26.0))).clicked();
        });
        return ok;
    }
    if st.preview.is_some() {
        return show_preview(ctx, s, st);
    }
    let mut open = true;
    let (mut refresh, mut save, mut cancel) = (false, false, false);
    egui::Window::new("Import Ins Plans 834").id(egui::Id::unique("ins834_files")).default_size([760.0, 520.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
        ui.label(FILES_HELP);
        ui.horizontal(|ui| {
            ui.label("Import Path");
            ui.add(TextEdit::singleline(&mut st.path).desired_width(460.0));
            if ui.button("...").clicked() {
                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                    st.path = d.display().to_string();
                    refresh = true;
                }
            }
            if ui.button("Refresh").clicked() {
                refresh = true;
            }
        });
        let mut g = Grid::new("", &[("FileName", 300.0), ("Date", 80.0), ("PatCount", 80.0), ("PlanCount", 80.0), ("Errors", 200.0)]);
        for (i, r) in st.list.rows.iter().enumerate() {
            let mut row = cd_core::grid::GridRow { cells: cells(vec![r.name.clone(), r.date.clone(), r.pat_count.clone(), r.plan_count.clone(), r.error.clone()]), ..Default::default() };
            if st.list.selected == Some(i) {
                row.back_color = Some(0xFFFFE0);
            }
            g.rows.push(row);
        }
        egui::ScrollArea::vertical().id_salt("ins834_files_scroll").max_height(320.0).show(ui, |ui| {
            let r = widgets::grid(ui, "ins834_files_grid", &g, st.sel);
            if let Some(i) = r.clicked {
                st.sel = Some(i);
            }
        });
        if let Some(n) = &st.notice {
            ui.colored_label(Color32::DARK_RED, n);
        }
        ui.horizontal(|ui| {
            save = ui.add(Button::new("Save").min_size(vec2(80.0, 26.0))).clicked();
            cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
        });
    });
    if refresh {
        st.list = cd_core::ins_import834::list_files(&st.path);
        st.sel = None;
    }
    if save {
        st.notice = None;
        match s.ins834_save(&st.path.clone(), &st.list) {
            Ok(p) => st.preview = Some(p),
            Err(e) => st.notice = Some(e.0),
        }
    }
    !open || cancel
}

fn show_preview(ctx: &egui::Context, s: &mut Session, st: &mut Ins834State) -> bool {
    // Save's questions, one at a time.
    if let Some(q) = st.question {
        let qs = Session::ins834_questions(st.preview.as_ref().unwrap());
        let mut answer: Option<bool> = None;
        egui::Modal::new(egui::Id::unique("ins834_q")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(qs[q]);
            ui.horizontal(|ui| {
                let (yes, no) = if q + 1 < qs.len() { ("Yes", "No") } else { ("OK", "Cancel") };
                if ui.add(Button::new(yes).min_size(vec2(80.0, 26.0))).clicked() {
                    answer = Some(true);
                }
                if ui.add(Button::new(no).min_size(vec2(80.0, 26.0))).clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(false) => st.question = None,
            Some(true) if q + 1 < qs.len() => st.question = Some(q + 1),
            Some(true) => {
                st.question = None;
                let p = st.preview.as_mut().unwrap();
                match s.ins834_import(p) {
                    Ok(c) => {
                        let text = c.summary();
                        st.done = Some((c, text));
                    }
                    Err(e) => st.notice = Some(e.0),
                }
            }
            None => {}
        }
        return false;
    }
    if let Some(pk) = &mut st.pick {
        let (mut search, mut chosen, mut cancel) = (false, None, false);
        egui::Modal::new(egui::Id::unique("ins834_pick")).show(ctx, |ui| {
            ui.label(RichText::new("Select Patient").strong().size(15.0));
            search = ui.add(TextEdit::singleline(&mut pk.text).hint_text("Last name, first name or patient number").desired_width(300.0)).changed();
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (i, p) in pk.found.iter().enumerate() {
                    let r = ui.selectable_label(pk.selected == Some(i), format!("{}  ({})  {}", cd_core::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i), p.pat_num, cd_core::format::short_date(p.birthdate)));
                    if r.clicked() {
                        pk.selected = Some(i);
                    }
                    if r.double_clicked() {
                        chosen = Some(p.pat_num);
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(pk.selected.is_some(), Button::new("OK")).clicked() {
                    chosen = Some(pk.found[pk.selected.unwrap()].pat_num);
                }
                cancel = ui.button("Cancel").clicked();
            });
        });
        if search {
            if let Ok(f) = s.find_patients(&pk.text.clone()) {
                pk.selected = (!f.is_empty()).then_some(0);
                pk.found = f;
            }
        }
        if let Some(n) = chosen {
            let row = pk.row;
            st.pick = None;
            st.preview.as_mut().unwrap().pick_patient(row, n);
        } else if cancel {
            st.pick = None;
        }
        return false;
    }
    let mut open = true;
    let mut save = false;
    let mut pick: Option<usize> = None;
    let p = st.preview.as_mut().unwrap();
    egui::Window::new("Import Ins Plans 834 Preview").id(egui::Id::unique("ins834_preview")).default_size([1000.0, 600.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
        ui.label(PREVIEW_HELP);
        let mut g = Grid::new("", &PREVIEW_COLUMNS);
        for r in &p.rows {
            g.add(cells(r.cells.clone()));
        }
        egui::ScrollArea::both().id_salt("ins834_preview_scroll").max_height(380.0).show(ui, |ui| {
            let r = widgets::grid(ui, "ins834_preview_grid", &g, st.sel);
            if let Some(i) = r.clicked {
                st.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                pick = Some(i);
            }
        });
        ui.checkbox(&mut p.create_patients, "Automatically create new patients when importing plans for unknown patients.  If unchecked, you can still add patients by selecting manually.");
        ui.checkbox(&mut p.create_employers, "Automatically create new employers when importing plans for unknown employers.");
        ui.checkbox(&mut p.drop_existing, "Drop all existing patient plans when importing new plans.");
        if let Some(n) = &st.notice {
            ui.colored_label(Color32::DARK_RED, n);
        }
        save = ui.add(Button::new("Save").min_size(vec2(80.0, 26.0))).clicked();
    });
    if let Some(i) = pick {
        // FrmPatientSelect with the member's names filled in.
        let r = &p.rows[i];
        let m = &p.doc.trans[r.tran].members[r.member];
        let text = m.pat.l_name.clone();
        let found = s.find_patients(&text).unwrap_or_default();
        st.pick = Some(PatPick { row: i, text, selected: (!found.is_empty()).then_some(0), found });
    }
    if save {
        st.notice = None;
        st.question = Some(0);
    }
    !open
}
