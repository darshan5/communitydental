//! The Chart module: progress notes, and new notes typed or written from a recorded visit.
use super::{Outcome, FINISH_FIRST, RED};
use crate::recorder::Recorder;
use cd_core::chart::Line;
use cd_core::chart_entry::EnterTx;
use cd_core::format::short_date;
use cd_core::wave::{self, Audio};
use cd_core::Session;
use cd_model::{Def, Patient};
use eframe::egui::{self, Align, Button, Color32, ComboBox, Layout, ScrollArea, Sense, TextEdit};
use egui_extras::{Column, TableBuilder};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

pub(super) struct Chart {
    pub patient: Patient,
    pub lines: Vec<Line>,
    /// The progress notes as 24.3 builds them, the chart view's columns, and the Show checkboxes.
    pub rows: Vec<cd_core::prog_notes::ProgRow>,
    pub columns: Vec<cd_core::prog_notes::ProgColumn>,
    pub show: cd_core::prog_notes::ProgShow,
    pub selected: Option<usize>,
    pub comm_types: Vec<Def>,
    pub comm_type: i64,
    pub to_procedure: bool,
    pub draft: String,
    pub transcript: String,
    pub visit: Visit,
    pub unfinished: Option<PathBuf>,
    pub entry: Entry,
    /// A procedure double-clicked, for the Edit Procedure window.
    pub open_proc: Option<i64>,
    pub open_rx: Option<i64>,
    /// A commlog double-clicked in the progress notes (FrmCommItem on it).
    pub open_comm: Option<i64>,
    /// A row whose window isn't built was double-clicked: the message to show.
    pub not_built_note: Option<String>,
    /// Rows selected with Ctrl or Shift (indexes into `rows`), and a Delete asked for from the right-click menu.
    pub picked: std::collections::BTreeSet<usize>,
    pub confirm_delete: bool,
    /// Set Complete, EC or EO asked for from the right-click menu: the status, the procedures, the answers so far, and
    /// the procedure whose adjustments question is showing.
    pub status_run: Option<(cd_model::ProcStat, Vec<i64>, Vec<i64>, Option<i64>)>,
    /// Group Note asked for from the right-click menu, with the selected procedures.
    pub group_request: Option<Vec<i64>>,
    /// ProcEditRequireAutoCodes: a procedure charted with a No, for Edit Procedure, and the typed code to go on with
    /// once that window closes.
    pub edit_no_request: Option<(i64, cd_core::chart_entry::EnterTx)>,
    pub typed_resume: Option<(String, cd_core::chart_entry::EnterTx)>,
    /// The graphical tooth chart: its state, the picture drawn for it, and a key that changes when it must be redrawn.
    pub tooth_state: Option<cd_core::tooth_chart::ToothChartState>,
    pub tooth_cache: Option<(u64, super::tooth_draw::ChartPicture)>,
    pub tooth_rev: u64,
    /// Procedures typed without what they need, each for the Edit Procedure window in turn, with the panel's choices.
    pub pending: std::collections::VecDeque<cd_model::Procedure>,
    pub pending_tx: Option<cd_core::chart_entry::EnterTx>,
    /// The procedure buttons, and a click in progress.
    pub buttons: cd_core::proc_buttons::ButtonPanel,
    pub button_cat: i64,
    pub button_run: Option<cd_core::proc_buttons::ButtonRun>,
    /// The auto code questions (FrmAutoCodeLessIntrusive) of a typed code or button, answered before it is charted.
    pub auto_ask: Option<AutoAsk>,
    /// The auto code question of the procedure about to open in Edit Procedure, and the answer once given.
    pub auto_pending: Option<(cd_model::Procedure, cd_core::chart_entry::EnterTx, cd_core::chart_entry::AutoQuestion)>,
    pub auto_pending_answer: Option<bool>,
    /// The patient information grid (gridPtInfo), a row double-clicked in it (its tag and key), and whether a window
    /// it opened is still open (the grid is filled again when it closes, as 24.3's ModuleSelected does).
    pub pt_info: cd_core::grid::Grid,
    pub pt_info_click: Option<(String, i64)>,
    pub pt_info_waiting: bool,
    /// The other tabs beside the tooth chart (Missing Teeth, Movements, Primary, Planned Appts, Show).
    pub tabs: super::chart_tabs::TabsState,
}

/// The Enter Treatment panel.
pub(super) struct Entry {
    pub status: cd_model::ProcStat,
    /// Selected teeth, in the order picked.
    pub teeth: Vec<String>,
    pub surf_pressed: [bool; 6],
    pub surf: String,
    pub code: String,
    /// The date box (empty for today).
    pub date: String,
    /// Today checked: the date box follows today (checkToday).
    pub today: bool,
    /// Diagnosis, priority and prognosis definitions picked (0: none).
    pub dx: i64,
    pub priority: i64,
    pub prognosis: i64,
    /// The three definition lists (Diagnosis, TxPriorities, Prognosis), loaded when first shown.
    pub defs: Option<[Vec<(i64, String)>; 3]>,
    pub error: Option<String>,
}

impl Entry {
    /// The date for charting: empty (today) when Today is checked.
    pub fn tx_date(&self) -> String {
        if self.today { String::new() } else { self.date.clone() }
    }
}

impl Default for Entry {
    fn default() -> Entry {
        Entry { status: cd_model::ProcStat::TP, teeth: vec![], surf_pressed: [false; 6], surf: String::new(), code: String::new(), date: String::new(), today: true, dx: 0, priority: 0, prognosis: 0, defs: None, error: None }
    }
}

pub(super) enum Visit {
    Idle,
    Recording(Recorder),
    /// Audio to send, again if it failed. `owned`: recorded here, to be deleted once the note is saved.
    Ready { audio: Audio, owned: bool },
    Writing { audio: Audio, owned: bool, status: String, from: mpsc::Receiver<Progress>, _cancel: CancelOnDrop },
}
pub(super) enum Progress {
    Status(String),
    Done(cd_core::Result<wave::Note>),
}

/// Stops the work when its visit is gone.
pub(super) struct CancelOnDrop(Arc<AtomicBool>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}


pub(super) fn stop_recording(chart: &mut Chart) -> Result<(), String> {
    if let Visit::Recording(r) = std::mem::replace(&mut chart.visit, Visit::Idle) {
        let path = r.path.clone();
        let result = r.stop();
        chart.visit = Visit::Ready { audio: Audio::new(path), owned: true };
        result?;
    }
    Ok(())
}

/// What the auto code questions are for: a typed code, or a procedure button (or quick button).
pub(super) enum AutoFor {
    Typed(String),
    Button(Option<i64>, Option<i64>),
}

pub(super) struct AutoAsk {
    pub what: AutoFor,
    pub tx: EnterTx,
    pub questions: Vec<cd_core::chart_entry::AutoQuestion>,
    pub answers: Vec<bool>,
}

impl Chart {
    pub fn open(session: &mut Session, patient: Patient) -> cd_core::Result<Chart> {
        session.db.ensure_connected()?;
        let mut c = Chart {
            lines: session.open_chart(patient.pat_num)?,
            rows: session.prog_notes(patient.pat_num, &cd_core::prog_notes::ProgShow::default().filters())?,
            columns: session.prog_columns()?,
            show: Default::default(),
            selected: None,
            comm_types: session.comm_types(false)?,
            comm_type: session.default_comm_type()?,
            to_procedure: false,
            draft: String::new(),
            transcript: String::new(),
            visit: Visit::Idle,
            unfinished: cd_core::recordings::find_unfinished(&cd_core::recordings::folder(), session.user.user_num, patient.pat_num),
            patient,
            entry: Entry::default(),
            open_proc: None,
            open_rx: None,
            open_comm: None,
            not_built_note: None,
            picked: Default::default(),
            confirm_delete: false,
            status_run: None,
            group_request: None,
            edit_no_request: None,
            typed_resume: None,
            tooth_state: None,
            tooth_cache: None,
            tooth_rev: 0,
            pending: Default::default(),
            pending_tx: None,
            buttons: session.proc_button_panel()?,
            button_cat: 0,
            button_run: None,
            auto_ask: None,
            auto_pending: None,
            auto_pending_answer: None,
            pt_info: Default::default(),
            pt_info_click: None,
            pt_info_waiting: false,
            tabs: Default::default(),
        };
        c.pt_info = session.chart_pt_info(c.patient.pat_num, &c.rows)?;
        let shown: Vec<cd_core::prog_notes::ProgRow> = c.rows.iter().filter(|r| c.show.keeps(r, c.patient.pat_num)).cloned().collect();
        c.tooth_state = Some(session.tooth_chart_state(c.patient.pat_num, &shown)?);
        Ok(c)
    }
    /// The progress notes again (after a change), without the module's audit entry.
    pub fn refresh(&mut self, session: &mut Session) -> cd_core::Result<()> {
        self.lines = session.progress_notes(self.patient.pat_num)?;
        self.rows = session.prog_notes(self.patient.pat_num, &self.show.filters())?;
        if self.selected.is_some_and(|i| i >= self.rows.len()) {
            self.selected = None;
        }
        self.picked.clear();
        let shown: Vec<cd_core::prog_notes::ProgRow> = self.rows.iter().filter(|r| self.show.keeps(r, self.patient.pat_num)).cloned().collect();
        self.tooth_state = Some(session.tooth_chart_state(self.patient.pat_num, &shown)?);
        self.tooth_rev += 1;
        self.pt_info = session.chart_pt_info(self.patient.pat_num, &self.rows)?;
        self.tabs.loaded_for = 0;
        Ok(())
    }

    pub fn is_busy(&self) -> bool {
        !self.draft.trim().is_empty() || !matches!(self.visit, Visit::Idle)
    }
    fn target(&self) -> Option<(i64, String)> {
        let r = self.rows.get(self.selected?)?;
        if r.proc_num == 0 {
            return None;
        }
        Some((r.proc_num, format!("{} {} ({})", r.proc_code, r.description, short_date(r.proc_date.date()))))
    }
    /// Ends the visit. The recording is patient data, so it goes as soon as it is no longer needed.
    pub fn end_visit(&mut self) {
        match std::mem::replace(&mut self.visit, Visit::Idle) {
            Visit::Idle => {}
            Visit::Recording(r) => {
                let path = r.path.clone();
                let _ = r.stop();
                let _ = std::fs::remove_file(path);
            }
            Visit::Ready { audio, owned } | Visit::Writing { audio, owned, .. } if owned => {
                let _ = std::fs::remove_file(audio.path);
            }
            _ => {}
        }
        self.draft.clear();
        self.transcript.clear();
    }
}

impl Chart {
    pub fn show(&mut self, ui: &mut egui::Ui, session: &mut Session, folder: &Path) -> Outcome<()> {
        if let Some((st, mut procs, mut answered, asking)) = self.status_run.take() {
            if procs.is_empty() {
                let mut idx: Vec<usize> = self.picked.iter().copied().collect();
                if let Some(s) = self.selected {
                    if !idx.contains(&s) {
                        idx.push(s);
                    }
                }
                idx.sort();
                if idx.iter().any(|i| self.rows.get(*i).is_some_and(|r| r.proc_num == 0)) {
                    return Err("Only procedures, single appointments, or single tasks may be set complete.".into());
                }
                procs = idx.iter().filter_map(|i| self.rows.get(*i)).map(|r| r.proc_num).collect();
            }
            let mut go = asking.is_none();
            if let Some(n) = asking {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("chart_status_q")).show(ui.ctx(), |ui| {
                    ui.set_max_width(420.0);
                    ui.label("This procedure has adjustments attached to it. Changing the status from completed will delete any adjustments for the procedure. Continue?");
                    ui.horizontal(|ui| {
                        if ui.button("Yes").clicked() {
                            answer = Some(true);
                        }
                        if ui.button("No").clicked() {
                            answer = Some(false);
                        }
                    });
                });
                match answer {
                    None => self.status_run = Some((st, procs.clone(), answered.clone(), asking)),
                    Some(false) => {}
                    Some(true) => {
                        answered.push(n);
                        go = true;
                    }
                }
            }
            if go {
                session.db.ensure_connected().map_err(|e| e.to_string())?;
                let date = self.entry.date.clone();
                match session.chart_set_status(self.patient.pat_num, &procs, st, &date, &answered) {
                    Ok(Some(cd_core::proc_edit::StatusAsk::AdjustmentsGo(n))) => self.status_run = Some((st, procs, answered, Some(n))),
                    Ok(None) => self.refresh(session).map_err(|e| e.to_string())?,
                    Err(e) => return Err(e.0),
                }
            }
        }
        if self.confirm_delete {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("chart_delete")).show(ui.ctx(), |ui| {
                ui.label("Delete Selected Item(s)?");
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
                None => {}
                Some(false) => self.confirm_delete = false,
                Some(true) => {
                    self.confirm_delete = false;
                    let mut idx: Vec<usize> = self.picked.iter().copied().collect();
                    if let Some(s) = self.selected {
                        if !idx.contains(&s) {
                            idx.push(s);
                        }
                    }
                    idx.sort();
                    let procs: Vec<i64> = idx.iter().filter_map(|i| self.rows.get(*i)).filter(|r| r.proc_num != 0).map(|r| r.proc_num).collect();
                    session.db.ensure_connected().map_err(|e| e.to_string())?;
                    let result = session.chart_delete_procs(self.patient.pat_num, &procs);
                    self.selected = None;
                    self.refresh(session).map_err(|e| e.to_string())?;
                    match result {
                        Ok(m) if !m.is_empty() => return Err(m.join("\n")),
                        Ok(_) => {}
                        Err(e) => return Err(e.0),
                    }
                }
            }
        }
        if !self.patient.med_urg_note.trim().is_empty() {
            egui::Panel::top("urgent").show(ui, |ui| ui.colored_label(RED, format!("Medical: {}", self.patient.med_urg_note.trim())));
        }
        // As in 24.3: the tooth chart at the top left, Enter Treatment beside it, the progress notes below.
        let top = egui::Panel::top("tooth_top").resizable(false).exact_size(318.0).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                self.show_tooth_chart(ui);
                let entry = ui
                    .vertical(|ui| {
                        ui.set_width(if matches!(self.tabs.tab, super::chart_tabs::Tab::Planned) { 520.0 } else { 440.0 });
                        self.show_tabs(ui, session)
                    })
                    .inner;
                // The patient information grid beside them (gridPtInfo).
                ui.vertical(|ui| {
                    let r = super::widgets::grid(ui, "chart_pt_info", &self.pt_info, None);
                    if let Some(i) = r.double_clicked {
                        if let Some(row) = self.pt_info.rows.get(i) {
                            self.pt_info_click = Some((row.tag.clone(), row.key));
                        }
                    }
                });
                entry
            })
            .inner
        });
        if let Err(e) = top.inner {
            return Err(e);
        }
        let result = egui::Panel::bottom("note").resizable(true).default_size(300.0).show(ui, |ui| self.show_note(ui, session, folder)).inner;
        let mut refill = false;
        egui::CentralPanel::default().show(ui, |ui| refill = self.show_lines(ui));
        if refill {
            session.db.ensure_connected().map_err(|e| e.to_string())?;
            self.refresh(session).map_err(|e| e.to_string())?;
        }
        result
    }

    /// The progress notes grid (gridProg): the Show checkboxes, the chart view's columns, rows in 24.3's colors with
    /// their notes underneath. True when a checkbox changed and the rows must be built again.
    fn show_lines(&mut self, ui: &mut egui::Ui) -> bool {
        let mut refill = false;
        ui.horizontal_wrapped(|ui| {
            let s = &mut self.show;
            ui.label("Show:");
            for (v, t) in [(&mut s.tp, "TP"), (&mut s.completed, "Complete"), (&mut s.existing, "Existing"), (&mut s.referred, "Referred"), (&mut s.conditions, "Conditions")] {
                refill |= ui.checkbox(v, t).changed();
            }
            ui.separator();
            for (v, t) in [
                (&mut s.appointments, "Appointments"),
                (&mut s.commlog, "Comm Log"),
                (&mut s.commlog_auto, "Auto"),
                (&mut s.family, "Family"),
                (&mut s.lab_cases, "Lab Cases"),
                (&mut s.rx, "Rx"),
                (&mut s.tasks, "Tasks"),
                (&mut s.email, "Email"),
                (&mut s.sheets, "Sheets"),
            ] {
                refill |= ui.checkbox(v, t).changed();
            }
            ui.separator();
            refill |= ui.checkbox(&mut s.notes, "Proc Notes").changed();
        });
        let visible: Vec<usize> = (0..self.rows.len()).filter(|i| self.show.keeps(&self.rows[*i], self.patient.pat_num)).collect();
        let cols = self.columns.clone();
        // Columns keep 24.3's widths; the description takes what is left over.
        let fixed: f32 = cols.iter().filter(|c| c.internal != "Description").map(|c| c.width).sum();
        let gaps = cols.len() as f32 * ui.spacing().item_spacing.x + ui.spacing().scroll.allocated_width();
        let desc_w = (ui.available_width() - fixed - gaps).max(cols.iter().find(|c| c.internal == "Description").map_or(200.0, |c| c.width));
        let widths: Vec<f32> = cols.iter().map(|c| if c.internal == "Description" { desc_w } else { c.width }).collect();
        // The note spans columns 2 to 7 (NoteSpanStart and NoteSpanStop), under the row.
        let (span_a, span_b) = if cols.len() < 3 { (0, cols.len().saturating_sub(1)) } else { (2, (cols.len() - 1).min(7)) };
        let note_w: f32 = widths[span_a..=span_b].iter().sum::<f32>() + (span_b - span_a) as f32 * ui.spacing().item_spacing.x;
        let font = egui::TextStyle::Body.resolve(ui.style());
        let small = egui::FontId::proportional(font.size - 1.0);
        let layout = |text: String, f: egui::FontId, w: f32, c: Color32| ui.painter().layout(text, f, c, w);
        let argb = |s: &str| -> Option<Color32> {
            let v: i64 = s.parse().ok()?;
            let u = v as i32 as u32;
            Some(Color32::from_rgb((u >> 16) as u8, (u >> 8) as u8, u as u8))
        };
        let shown_notes: Vec<String> = visible.iter().map(|i| self.rows[*i].grid_note(&self.show)).collect();
        let heights: Vec<f32> = visible
            .iter()
            .zip(&shown_notes)
            .map(|(i, note)| {
                let r = &self.rows[*i];
                let main = cols.iter().zip(&widths).map(|(c, w)| layout(r.cell(&c.internal), font.clone(), (*w - 4.0).max(10.0), Color32::BLACK).size().y).fold(14.0, f32::max);
                let n = if note.is_empty() { 0.0 } else { layout(note.clone(), small.clone(), note_w - 6.0, Color32::BLACK).size().y + 2.0 };
                main + n + 4.0
            })
            .collect();
        let mut table = TableBuilder::new(ui).striped(false).sense(Sense::click()).cell_layout(Layout::left_to_right(Align::Min)).auto_shrink([false, false]);
        for w in &widths {
            table = table.column(Column::exact(*w).clip(false));
        }
        table
            .header(22.0, |mut h| {
                for c in &cols {
                    h.col(|ui| {
                        ui.strong(&c.title);
                    });
                }
            })
            .body(|body| {
                body.heterogeneous_rows(heights.into_iter(), |mut row| {
                    let vi = row.index();
                    let i = visible[vi];
                    let r = &self.rows[i];
                    let text_color = argb(&r.color_text).unwrap_or(Color32::BLACK);
                    let back = argb(&r.color_back).filter(|c| *c != Color32::WHITE);
                    row.set_selected(self.selected == Some(i) || self.picked.contains(&i));
                    let note = &shown_notes[vi];
                    for (ci, c) in cols.iter().enumerate() {
                        let w = widths[ci];
                        row.col(|ui| {
                            let rect = ui.max_rect();
                            if let Some(b) = back {
                                ui.painter().rect_filled(rect.expand2(egui::vec2(ui.spacing().item_spacing.x / 2.0, 1.0)), 0.0, b);
                            }
                            let g = ui.painter().layout(r.cell(&c.internal), font.clone(), text_color, (w - 4.0).max(10.0));
                            let main_h = g.size().y;
                            let x = match c.internal.as_str() {
                                "Amount" => rect.right() - g.size().x - 2.0,
                                "Proc Code" | "User" | "Signed" | "Locked" => rect.center().x - g.size().x / 2.0,
                                _ => rect.left() + 2.0,
                            };
                            ui.painter().galley(egui::pos2(x, rect.top() + 2.0), g, text_color);
                            if ci == span_a && !note.is_empty() {
                                // The note under the row, across the note columns (24.3 draws it in the row's color).
                                let row_h = cols.iter().zip(&widths).map(|(c2, w2)| ui.painter().layout(r.cell(&c2.internal), font.clone(), Color32::BLACK, (*w2 - 4.0).max(10.0)).size().y).fold(14.0, f32::max).max(main_h);
                                let ng = ui.painter().layout(note.clone(), small.clone(), text_color, note_w - 6.0);
                                let clip = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.top()), egui::vec2(note_w, rect.height() + 2.0));
                                ui.painter().with_clip_rect(clip).galley(egui::pos2(rect.left() + 4.0, rect.top() + row_h + 3.0), ng, text_color);
                            }
                        });
                    }
                    let resp = row.response();
                    if resp.clicked() || resp.secondary_clicked() {
                        let mods = resp.ctx.input(|x| x.modifiers);
                        if resp.clicked() && mods.command {
                            if !self.picked.insert(i) {
                                self.picked.remove(&i);
                            }
                            if let Some(s) = self.selected {
                                self.picked.insert(s);
                            }
                        } else if resp.clicked() && mods.shift {
                            let from = self.selected.unwrap_or(i);
                            let (a, b) = if visible.iter().position(|x| *x == from) <= visible.iter().position(|x| *x == i) { (from, i) } else { (i, from) };
                            let (pa, pb) = (visible.iter().position(|x| *x == a).unwrap_or(0), visible.iter().position(|x| *x == b).unwrap_or(0));
                            self.picked = visible[pa..=pb].iter().copied().collect();
                        } else if !(resp.secondary_clicked() && (self.picked.contains(&i) || self.selected == Some(i))) {
                            self.picked.clear();
                        }
                        if !(resp.secondary_clicked() && self.picked.contains(&i)) {
                            self.selected = Some(i);
                        }
                        self.to_procedure = r.proc_num != 0;
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Delete").clicked() {
                            self.confirm_delete = true;
                            ui.close();
                        }
                        for (t, st) in [("Set Complete", cd_model::ProcStat::C), ("Set EC", cd_model::ProcStat::EC), ("Set EO", cd_model::ProcStat::EO)] {
                            if ui.button(t).clicked() {
                                self.status_run = Some((st, vec![], vec![], None));
                                ui.close();
                            }
                        }
                        ui.separator();
                        for (t, req) in [("Print Progress Notes", super::chart_tabs::PrintReq::Notes), ("Print Day for Hospital", super::chart_tabs::PrintReq::Day(i)), ("Print Routing Slip", super::chart_tabs::PrintReq::Routing(i))] {
                            if ui.button(t).clicked() {
                                self.tabs.print = Some(req);
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button("Group Note").clicked() {
                            let mut idx: Vec<usize> = self.picked.iter().copied().collect();
                            if let Some(s) = self.selected {
                                if !idx.contains(&s) {
                                    idx.push(s);
                                }
                            }
                            idx.sort();
                            self.group_request = Some(idx.iter().filter_map(|i| self.rows.get(*i)).map(|r| r.proc_num).collect());
                            ui.close();
                        }
                    });
                    if resp.double_clicked() && r.proc_num != 0 {
                        self.open_proc = Some(r.proc_num);
                    } else if resp.double_clicked() && r.rx_num != 0 {
                        self.open_rx = Some(r.rx_num);
                    } else if resp.double_clicked() && r.commlog_num != 0 {
                        self.open_comm = Some(r.commlog_num);
                    } else if resp.double_clicked() && (r.task_num != 0 || r.email_message_num != 0 || r.sheet_num != 0 || r.eform_num != 0 || r.form_pat_num != 0) {
                        self.not_built_note = Some("The window for this entry is not built yet in this program.".into());
                    }
                });
            });
        refill
    }

    fn show_note(&mut self, ui: &mut egui::Ui, session: &mut Session, folder: &Path) -> Outcome<()> {
        ui.add_space(4.0);
        let mut result = ui.horizontal_wrapped(|ui| self.show_visit(ui, session, folder)).inner;
        let target = self.target();
        let mut save = false;
        ui.horizontal(|ui| {
            ui.label("Save as");
            ui.radio_value(&mut self.to_procedure, false, "Commlog");
            if !self.to_procedure {
                let name = self.comm_types.iter().find(|d| d.def_num == self.comm_type).map_or("", |d| &d.item_name);
                ComboBox::from_id_salt("type").selected_text(name).show_ui(ui, |ui| {
                    for d in &self.comm_types {
                        ui.selectable_value(&mut self.comm_type, d.def_num, &d.item_name);
                    }
                });
            }
            ui.radio_value(&mut self.to_procedure, true, "Procedure note");
            if self.to_procedure {
                ui.label(target.as_ref().map_or("Click a procedure above.", |t| &t.1));
            }
        });
        let writing = matches!(self.visit, Visit::Recording(_) | Visit::Writing { .. });
        ui.horizontal(|ui| {
            let ready = !writing && !self.draft.trim().is_empty() && (!self.to_procedure || target.is_some());
            save = ui.add_enabled(ready, Button::new("Save note")).clicked();
            if ui.add_enabled(self.is_busy(), Button::new("Discard")).clicked() {
                self.end_visit();
            }
            if !self.transcript.is_empty() && ui.button("Add transcript").clicked() {
                let transcript = std::mem::take(&mut self.transcript);
                self.draft = format!("{}\n\nTranscript:\n{transcript}", self.draft.trim_end());
            }
        });
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let label = ui.label("Note");
            ui.add_sized(ui.available_size(), TextEdit::multiline(&mut self.draft)).labelled_by(label.id);
        });
        if save {
            let saved = self.save(session, target.map(|t| t.0)).map_err(|e| e.to_string());
            result = result.and(saved);
        }
        result
    }

    fn save(&mut self, session: &mut Session, proc_num: Option<i64>) -> cd_core::Result<()> {
        session.db.ensure_connected()?;
        match proc_num.filter(|_| self.to_procedure) {
            Some(p) => session.append_proc_note(p, self.draft.trim())?,
            None => {
                session.save_commlog(self.patient.pat_num, self.comm_type, self.draft.trim())?;
            }
        }
        // Saved: from here on nothing may bring the draft back, or it could be saved twice.
        self.end_visit();
        self.selected = None;
        self.to_procedure = false;
        self.refresh(session)?;
        Ok(())
    }

    fn show_visit(&mut self, ui: &mut egui::Ui, session: &Session, folder: &Path) -> Outcome<()> {
        let mut result = Ok(());
        let mut send = false;
        match &mut self.visit {
            Visit::Idle => {
                if !wave::is_configured() {
                    ui.weak("To record visits, set WAVE_API_KEY on this computer.");
                    return Ok(());
                }
                let can = self.draft.trim().is_empty();
                if ui.add_enabled(can, Button::new("Record visit")).on_disabled_hover_text(FINISH_FIRST).clicked() {
                    match Recorder::start(folder, session.user.user_num, self.patient.pat_num) {
                        Ok(r) => self.visit = Visit::Recording(r),
                        Err(e) => result = Err(e),
                    }
                } else if ui.add_enabled(can, Button::new("Use audio file...")).on_disabled_hover_text(FINISH_FIRST).clicked() {
                    let filter = ["wav", "mp3", "m4a", "mp4", "aac", "flac", "ogg", "opus", "webm"];
                    if let Some(path) = rfd::FileDialog::new().add_filter("Audio", &filter).pick_file() {
                        self.visit = Visit::Ready { audio: Audio::new(path), owned: false };
                        send = true;
                    }
                } else if let Some(path) = self.unfinished.clone().filter(|_| can) {
                    ui.label("A recording for this patient was not finished.");
                    if ui.button("Write its note").clicked() {
                        self.unfinished = None;
                        self.visit = Visit::Ready { audio: Audio::new(path), owned: true };
                        send = true;
                    } else if ui.button("Delete it").clicked() {
                        self.unfinished = None;
                        result = std::fs::remove_file(path).map_err(|e| format!("The recording could not be deleted: {e}"));
                    }
                }
                ui.weak("The audio is sent to Wave. Use made-up visits only, until Wave has signed a BAA with the practice.");
            }
            Visit::Recording(r) => {
                let s = r.elapsed().as_secs();
                ui.colored_label(RED, format!("Recording {}:{:02}", s / 60, s % 60));
                ui.add(egui::ProgressBar::new(r.take_level()).desired_width(120.0));
                let error = r.error();
                if ui.button("Stop and write note").clicked() || error.is_some() {
                    send = error.is_none();
                    result = stop_recording(self).and(error.map_or(Ok(()), Err));
                }
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
            Visit::Ready { .. } => {
                if self.draft.trim().is_empty() {
                    ui.label("The recording is kept.");
                    send = ui.button("Write note").clicked();
                }
            }
            Visit::Writing { status, from, audio, owned, .. } => {
                ui.spinner();
                let mut done = None;
                while let Ok(p) = from.try_recv() {
                    match p {
                        Progress::Status(s) => *status = s,
                        Progress::Done(r) => done = Some(r),
                    }
                }
                ui.label(status.as_str());
                if let Some(r) = done {
                    // Kept until the note is saved or discarded, in case the program is closed before that.
                    self.visit = Visit::Ready { audio: audio.clone(), owned: *owned };
                    match r {
                        Ok(note) => (self.draft, self.transcript) = (note.summary, note.transcript),
                        Err(e) => result = Err(e.to_string()),
                    }
                }
            }
        }
        if send {
            self.send(ui.ctx());
        }
        result
    }

    fn send(&mut self, ctx: &egui::Context) {
        let Visit::Ready { audio, owned } = &self.visit else { return };
        let (to, from) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (job, stop, ctx) = (audio.clone(), cancel.clone(), ctx.clone());
        self.visit = Visit::Writing { audio: audio.clone(), owned: *owned, status: String::new(), from, _cancel: CancelOnDrop(cancel) };
        std::thread::spawn(move || {
            let tell = |p| {
                let _ = to.send(p);
                ctx.request_repaint();
            };
            tell(Progress::Done(wave::create_note(&job, |s| tell(Progress::Status(s.into())), &stop)));
        });
    }
}


impl Chart {
    /// The graphical tooth chart (24.3's 410 by 307 chart); a click selects or unselects a tooth.
    fn show_tooth_chart(&mut self, ui: &mut egui::Ui) {
        let Some(st) = &self.tooth_state else {
            ui.allocate_space(egui::vec2(410.0, 307.0));
            return;
        };
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.tooth_rev.hash(&mut h);
        self.entry.teeth.hash(&mut h);
        let key = h.finish();
        if let Some(t) = super::tooth_draw::show(ui, st, &self.entry.teeth, &mut self.tooth_cache, key, egui::vec2(410.0, 307.0)) {
            let e = &mut self.entry;
            if let Some(i) = e.teeth.iter().position(|x| *x == t) {
                e.teeth.remove(i);
            } else {
                e.teeth.push(t);
            }
            e.surf = cd_core::chart_entry::surf_from_buttons(e.surf_pressed, &e.teeth);
        }
    }

    /// The Enter Treatment tab: teeth, surfaces, the new procedures' status, and a typed code.
    pub(super) fn show_entry(&mut self, ui: &mut egui::Ui, session: &mut Session) -> Outcome<()> {
        use cd_core::chart_entry::{surf_from_buttons, EnterTx, SURF_BUTTONS};
        use cd_model::ProcStat;
        let e = &mut self.entry;
        ui.add_space(2.0);
        ui.label(if e.teeth.is_empty() { "Teeth: click them on the chart".to_string() } else { format!("Teeth: {}", e.teeth.join(",")) });
        ui.horizontal(|ui| {
            for (i, label) in SURF_BUTTONS.iter().enumerate() {
                if ui.add(Button::new(*label).selected(e.surf_pressed[i]).min_size(egui::vec2(34.0, 22.0))).clicked() && !e.teeth.is_empty() {
                    e.surf_pressed[i] = !e.surf_pressed[i];
                    e.surf = surf_from_buttons(e.surf_pressed, &e.teeth);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Surfaces");
            ui.add(TextEdit::singleline(&mut e.surf).desired_width(80.0));
        });
        ui.add_space(4.0);
        egui::Grid::new("entry_status").num_columns(2).show(ui, |ui| {
            for (i, (st, label)) in [(ProcStat::TP, "TreatPlan"), (ProcStat::C, "Complete"), (ProcStat::EC, "ExstCurProv"), (ProcStat::EO, "ExstOther"), (ProcStat::R, "Referred"), (ProcStat::Cn, "Condition")].into_iter().enumerate() {
                ui.radio_value(&mut e.status, st, label);
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(6.0);
        let mut enter = false;
        ui.horizontal(|ui| {
            let r = ui.add(TextEdit::singleline(&mut e.code).hint_text("Type Proc Code").desired_width(150.0));
            if e.code == "d" {
                e.code = "D".into();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                enter = true;
            }
            enter |= ui.button("OK").clicked();
        });
        if let Some(err) = &e.error {
            ui.colored_label(RED, err);
        }
        ui.add_space(6.0);
        // Procedure buttons by category, then the quick buttons, as 24.3's panel.
        let mut clicked: Option<(Option<i64>, Option<i64>)> = None;
        let cats = self.buttons.categories.clone();
        if self.button_cat == 0 {
            self.button_cat = cats.first().map_or(0, |c| c.def_num);
        }
        ui.horizontal_wrapped(|ui| {
            for c in &cats {
                if ui.selectable_label(self.button_cat == c.def_num, &c.item_name).clicked() {
                    self.button_cat = c.def_num;
                }
            }
        });
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(270.0);
            ui.horizontal_wrapped(|ui| {
                for b in self.buttons.buttons.iter().filter(|b| b.category == self.button_cat) {
                    if ui.add(Button::new(&b.description).min_size(egui::vec2(84.0, 26.0))).clicked() {
                        clicked = Some((Some(b.proc_button_num), None));
                    }
                }
            });
        });
        if !self.buttons.quick.is_empty() {
            ui.add_space(4.0);
            let mut row = i32::MIN;
            let quick = self.buttons.quick.clone();
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(270.0);
                let mut items: Vec<&cd_model::ProcButtonQuick> = vec![];
                let flush = |ui: &mut egui::Ui, items: &mut Vec<&cd_model::ProcButtonQuick>, clicked: &mut Option<(Option<i64>, Option<i64>)>| {
                    if items.is_empty() {
                        return;
                    }
                    ui.horizontal_wrapped(|ui| {
                        for q in items.iter() {
                            if q.is_label {
                                ui.strong(q.description.trim());
                            } else if ui.add(Button::new(&q.description).min_size(egui::vec2(44.0, 22.0))).clicked() {
                                *clicked = Some((None, Some(q.proc_button_quick_num)));
                            }
                        }
                    });
                    items.clear();
                };
                for q in &quick {
                    if q.y_pos != row {
                        flush(ui, &mut items, &mut clicked);
                        row = q.y_pos;
                    }
                    items.push(q);
                }
                flush(ui, &mut items, &mut clicked);
            });
        }
        self.entry_dx_row(ui, session);
        if let Some((button, quick)) = clicked {
            let e = &mut self.entry;
            let tx = EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: e.status, date: e.tx_date(), priority: e.priority, dx: e.dx, prognosis: e.prognosis, teeth: e.teeth.clone(), surf: e.surf.clone() };
            session.db.ensure_connected().map_err(|x| x.to_string())?;
            match session.proc_button_questions(self.patient.pat_num, button, quick, &tx) {
                Ok(q) if !q.is_empty() => {
                    e.error = None;
                    self.auto_ask = Some(AutoAsk { what: AutoFor::Button(button, quick), tx, questions: q, answers: vec![] });
                }
                Ok(_) => self.start_button(session, button, quick, tx.answered(vec![])),
                Err(x) => e.error = Some(x.0),
            }
        }
        let e = &mut self.entry;
        if enter {
            let tx = EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), status: e.status, date: e.tx_date(), priority: e.priority, dx: e.dx, prognosis: e.prognosis, teeth: e.teeth.clone(), surf: e.surf.clone() };
            session.db.ensure_connected().map_err(|x| x.to_string())?;
            let code = e.code.clone();
            match session.enter_typed_code(self.patient.pat_num, &code, &tx) {
                Ok(r) if !r.questions.is_empty() => {
                    e.error = None;
                    self.auto_ask = Some(AutoAsk { what: AutoFor::Typed(code), tx, questions: r.questions, answers: vec![] });
                }
                Ok(r) => self.typed_done(session, r, tx, &code)?,
                Err(x) => e.error = Some(x.0),
            }
        }
        self.show_auto_questions(ui.ctx(), session)?;
        Ok(())
    }

    pub(super) fn typed_done(&mut self, session: &mut Session, r: cd_core::chart_entry::EnterResult, tx: EnterTx, code: &str) -> Outcome<()> {
        if let Some(resume) = r.resume {
            // ShowFormAutoCodeLessIntrusive: charting waits for Edit Procedure on the procedure just given a No.
            if let Some(n) = r.edit_no.last() {
                self.edit_no_request = Some((*n, tx.clone()));
            }
            self.typed_resume = Some((code.to_string(), resume));
            self.refresh(session).map_err(|x| x.to_string())?;
            return Ok(());
        }
        self.pending = r.pending.into_iter().collect();
        self.pending_tx = Some(tx.answered(vec![]));
        // ClearButtons, and the chart refills without the selection.
        let e = &mut self.entry;
        // The status, date and the diagnosis, priority and prognosis picks stay, as in 24.3.
        *e = Entry { status: e.status, date: std::mem::take(&mut e.date), today: e.today, dx: e.dx, priority: e.priority, prognosis: e.prognosis, defs: e.defs.take(), ..Entry::default() };
        self.refresh(session).map_err(|x| x.to_string())?;
        Ok(())
    }

    fn start_button(&mut self, session: &mut Session, button: Option<i64>, quick: Option<i64>, tx: EnterTx) {
        match session.proc_button_start(self.patient.pat_num, button, quick, &tx) {
            Ok(run) => {
                self.entry.error = None;
                self.button_run = Some(run);
            }
            Err(x) => self.entry.error = Some(x.0),
        }
    }

    /// FrmAutoCodeLessIntrusive: "... is the recommended procedure code for this procedure.  Change procedure code and
    /// fee?" Yes / No, one question at a time; the code or button is charted once all are answered.
    /// Enter Treatment's date box with Today, the Diagnosis list and the Priority and Prognosis combos
    /// (FillDxProcImage, textDate_Leave).
    fn entry_dx_row(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let e = &mut self.entry;
        if e.defs.is_none() {
            let mut load = |cat: cd_model::DefCat| -> Vec<(i64, String)> {
                session.db.select::<cd_model::Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cat.0,)).map(|v| v.into_iter().map(|d| (d.def_num, d.item_name)).collect()).unwrap_or_default()
            };
            e.defs = Some([load(cd_model::DefCat::Diagnosis), load(cd_model::DefCat::TxPriorities), load(cd_model::DefCat::Prognosis)]);
        }
        let today = session.today();
        ui.horizontal_wrapped(|ui| {
            ui.label("Date");
            if ui.checkbox(&mut e.today, "Today").changed() && e.today {
                e.date = cd_core::format::short_date(today);
            }
            if e.today {
                e.date = cd_core::format::short_date(today);
            }
            let r = ui.add_enabled(!e.today, egui::TextEdit::singleline(&mut e.date).desired_width(80.0));
            if r.lost_focus() && !e.today {
                match cd_core::format::parse_short_date(&e.date) {
                    None => e.error = Some("Please enter a valid date.".into()),
                    Some(d) if d > today && session.db.pref("FutureTransDatesAllowed").ok().flatten().as_deref() != Some("1") => {
                        e.error = Some("Procedure cannot be set for future date.".into());
                        e.date = cd_core::format::short_date(today);
                    }
                    Some(_) => {}
                }
            }
            let defs = e.defs.as_ref().unwrap();
            let name = |list: &Vec<(i64, String)>, n: i64, none: &str| list.iter().find(|d| d.0 == n).map_or(none.to_string(), |d| d.1.clone());
            egui::ComboBox::from_id_salt("chart_dx").selected_text(name(&defs[0], e.dx, "")).width(120.0).show_ui(ui, |ui| {
                for (n, t) in &defs[0] {
                    ui.selectable_value(&mut e.dx, *n, t);
                }
            });
            egui::ComboBox::from_id_salt("chart_priority").selected_text(name(&defs[1], e.priority, "no priority")).width(110.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut e.priority, 0, "no priority");
                for (n, t) in &defs[1] {
                    ui.selectable_value(&mut e.priority, *n, t);
                }
            });
            egui::ComboBox::from_id_salt("chart_prognosis").selected_text(name(&defs[2], e.prognosis, "no prognosis")).width(110.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut e.prognosis, 0, "no prognosis");
                for (n, t) in &defs[2] {
                    ui.selectable_value(&mut e.prognosis, *n, t);
                }
            });
        });
    }

    fn show_auto_questions(&mut self, ctx: &egui::Context, session: &mut Session) -> Outcome<()> {
        let mut answer: Option<bool> = None;
        let text = if let Some(a) = &self.auto_ask {
            a.questions.get(a.answers.len()).map(|q| q.text.clone())
        } else {
            self.auto_pending.as_ref().filter(|_| self.auto_pending_answer.is_none()).map(|p| p.2.text.clone())
        };
        let Some(text) = text else { return Ok(()) };
        egui::Window::new("Auto Code").id(egui::Id::unique("auto_code_question")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(&text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Yes").clicked() {
                    answer = Some(true);
                }
                if ui.button("No").clicked() {
                    answer = Some(false);
                }
            });
        });
        let Some(ans) = answer else { return Ok(()) };
        if self.auto_ask.is_none() {
            self.auto_pending_answer = Some(ans);
            return Ok(());
        }
        let a = self.auto_ask.as_mut().expect("asking");
        a.answers.push(ans);
        if a.answers.len() < a.questions.len() {
            return Ok(());
        }
        let a = self.auto_ask.take().expect("asking");
        let tx = a.tx.answered(a.answers);
        session.db.ensure_connected().map_err(|x| x.to_string())?;
        match a.what {
            AutoFor::Typed(code) => match session.enter_typed_code(self.patient.pat_num, &code, &tx) {
                Ok(r) => self.typed_done(session, r, tx, &code)?,
                Err(x) => self.entry.error = Some(x.0),
            },
            AutoFor::Button(button, quick) => self.start_button(session, button, quick, tx),
        }
        Ok(())
    }
}

impl super::shell::Main {
    /// After the Chart module is shown: a double-click in the patient information grid (gridPtInfo_CellDoubleClick),
    /// and the grid filled again when the window it opened has closed.
    pub(super) fn chart_pt_info_after(&mut self) -> Outcome<()> {
        use cd_core::pt_info::tag;
        let Some(chart) = self.chart.as_mut() else { return Ok(()) };
        let pat = chart.patient.pat_num;
        if chart.pt_info_waiting && self.patient_add.edit.is_none() && self.referrals.list.is_none() && self.medical.win.is_none() {
            chart.pt_info_waiting = false;
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            if let Some(p) = self.session.db.select_one::<Patient>(pat).map_err(|e| e.to_string())? {
                chart.patient = p.clone();
                if self.patient.as_ref().is_some_and(|x| x.pat_num == pat) {
                    self.patient = Some(p);
                }
            }
            let chart = self.chart.as_mut().expect("chart");
            chart.refresh(&mut self.session).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let Some((t, key)) = chart.pt_info_click.take() else { return Ok(()) };
        match t.as_str() {
            tag::NONE | tag::DOB => {
                chart.pt_info_waiting = true;
                // The edit window checks the reception terminal and the PatientEdit permission.
                return self.patient_edit_existing(pat, true);
            }
            tag::REFERRAL => {
                chart.pt_info_waiting = true;
                self.referrals_open(pat);
            }
            // Just for display; it can't be edited.
            tag::BROKEN => {}
            // FormMedical on the row's tab; the module is filled again when it closes (ModuleSelected).
            t if cd_core::pt_info::is_medical(t) => {
                chart.pt_info_waiting = true;
                self.medical_open(pat, t);
            }
            tag::PAT_FIELD_DEF | tag::PAT_FIELD => self.note_tools_open_pat_field(&t, key, pat, false),
            tag::PORTAL => self.info = Some("The patient portal window is not built yet in this program.".into()),
            tag::PAYOR_TYPES => self.info = Some("The payor types window is not built yet in this program.".into()),
            _ => self.info = Some("This window is not built yet in this program.".into()),
        }
        Ok(())
    }
}
