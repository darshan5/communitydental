//! The Chart's Rx Manage window (FormRxManage): the patient's prescriptions, New Rx, double-click to edit, and Print
//! Selected (one on the Rx sheet, several on the RxMulti sheet); and the RxNorm list (FormRxNorms) for picking a code.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::rx_manage::{RxManage, RxPrint};
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

pub(super) struct RxManageState {
    v: RxManage,
    sel: Vec<usize>,
    notice: Option<String>,
    /// The Rx window was opened from here; the grid refills when it closes.
    editing: bool,
}

/// The RxNorm list: search box, Ignore Numbers, the rows found, the picked one.
pub(super) struct RxNormPick {
    pub(super) text: String,
    pub(super) ignore: bool,
    pub(super) rows: Vec<(cd_model::RxNorm, bool, usize)>,
    pub(super) sel: Option<usize>,
    pub(super) small: bool,
    pub(super) notice: Option<String>,
}

/// What the RxNorm list ended with.
pub(super) enum RxNormDone {
    Picked(cd_model::RxNorm),
    Cancel,
}

impl RxNormPick {
    pub(super) fn new(s: &mut cd_core::Session, init: &str) -> RxNormPick {
        let small = s.rx_norm_table_small().unwrap_or(true);
        let mut p = RxNormPick { text: init.to_string(), ignore: true, rows: vec![], sel: None, small, notice: None };
        if !init.trim().is_empty() {
            // FormRxNorms_Load: digits in the starting text turn Ignore Numbers off; exact matches first, else similar.
            if init.chars().any(|c| c.is_ascii_digit()) {
                p.ignore = false;
            }
            p.fill(s, true);
            if p.rows.is_empty() {
                p.fill(s, false);
            }
        }
        p
    }

    fn fill(&mut self, s: &mut cd_core::Session, exact: bool) {
        match s.rx_norms(&self.text, exact, self.ignore) {
            Ok(r) => {
                self.rows = r;
                self.sel = None;
            }
            Err(e) => self.notice = Some(e.0),
        }
    }

    /// The window; Some when it closes.
    pub(super) fn show(&mut self, ctx: &egui::Context, s: &mut cd_core::Session) -> Option<RxNormDone> {
        let mut done = None;
        if let Some(m) = self.notice.clone() {
            egui::Modal::new(egui::Id::unique("rxnorm_notice")).show(ctx, |ui| {
                ui.label(&m);
                if ui.button("OK").clicked() {
                    self.notice = None;
                }
            });
            return None;
        }
        let mut open = true;
        let (mut search, mut exact) = (false, false);
        egui::Window::new("RxNorm").id(egui::Id::unique("rxnorm_win")).default_size([640.0, 520.0]).open(&mut open).show(ctx, |ui| {
            if self.small {
                ui.label(RichText::new("Incomplete RxNorm list detected. Downloading the RxNorm codes is not built yet in this program.").italics());
            }
            ui.horizontal(|ui| {
                ui.label("Code or Description");
                ui.add(TextEdit::singleline(&mut self.text).desired_width(220.0));
                if ui.button("Clear").clicked() {
                    self.text.clear();
                }
                search = ui.button("Similar").clicked();
                exact = ui.button("Exact").clicked();
                ui.checkbox(&mut self.ignore, "Ignore Numbers");
            });
            let mut g = Grid::new("", &[("Code", 80.0), ("InMedList", 60.0), ("MedCount", 60.0), ("Description", 380.0)]);
            for (n, inlist, count) in &self.rows {
                g.add(cells(vec![n.rx_cui.clone(), if *inlist { "X".into() } else { String::new() }, count.to_string(), n.description.clone()]));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), (ui.available_height() - 36.0).max(120.0)), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let sel = self.sel;
            let r = widgets::grid_with(&mut child, "rxnorm_grid", &g, |i| Some(i) == sel);
            if let Some(i) = r.double_clicked {
                done = Some(RxNormDone::Picked(self.rows[i].0.clone()));
            } else if let Some(i) = r.clicked {
                self.sel = Some(i);
            }
            ui.horizontal(|ui| {
                if ui.button("None").clicked() {
                    done = Some(RxNormDone::Picked(cd_model::RxNorm::default()));
                }
                if ui.button("OK").clicked() {
                    match self.sel {
                        Some(i) => done = Some(RxNormDone::Picked(self.rows[i].0.clone())),
                        None => self.notice = Some("Please select an item first.".into()),
                    }
                }
                if ui.button("Cancel").clicked() {
                    done = Some(RxNormDone::Cancel);
                }
            });
        });
        if search {
            self.fill(s, false);
        }
        if exact {
            self.fill(s, true);
        }
        if !open {
            done = Some(RxNormDone::Cancel);
        }
        done
    }
}

impl Main {
    pub(super) fn open_rx_manage(&mut self, pat_num: i64) -> Outcome<()> {
        let v = self.session.rx_manage_open(pat_num).map_err(|e| e.0)?;
        self.rx_manage = Some(Box::new(RxManageState { v, sel: vec![], notice: None, editing: false }));
        Ok(())
    }

    pub(super) fn show_rx_manage(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = self.rx_manage.as_mut() else { return Ok(()) };
        if st.editing {
            if self.rx.is_some() {
                return Ok(());
            }
            st.editing = false;
            if let Err(e) = self.session.rx_manage_fill(&mut st.v) {
                st.notice = Some(e.0);
            }
            st.sel.clear();
        }
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("rxm_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        let mut open = true;
        let (mut new_rx, mut print, mut close) = (false, false, false);
        let mut edit: Option<usize> = None;
        egui::Window::new("Rx Manage").id(egui::Id::unique("rxm_win")).default_size([900.0, 480.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                new_rx = ui.button("New Rx").clicked();
                print = ui.button("Print Selected").clicked();
            });
            let mut g = Grid::new("", &[("Date", 70.0), ("Drug", 140.0), ("Sig", 140.0), ("Disp", 70.0), ("Refills", 70.0), ("Provider", 70.0), ("Notes", 140.0), ("Missing Info", 120.0)]);
            for r in &st.v.rows {
                g.add(cells(r.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), (ui.available_height() - 36.0).max(160.0)), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let sel = st.sel.clone();
            let r = widgets::grid_with(&mut child, "rxm_grid", &g, |i| sel.contains(&i));
            if let Some(i) = r.double_clicked {
                edit = Some(i);
            } else if let Some(i) = r.clicked {
                // Several may be chosen: Ctrl adds or removes one.
                if ui.input(|i| i.modifiers.command) {
                    if let Some(p) = st.sel.iter().position(|x| *x == i) {
                        st.sel.remove(p);
                    } else {
                        st.sel.push(i);
                        st.sel.sort();
                    }
                } else {
                    st.sel = vec![i];
                }
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 24.0))).clicked();
                });
            });
        });
        let pat = st.v.pat_num;
        if let Some(i) = edit {
            if let Some(rx) = st.v.rxs.get(i) {
                let num = rx.rx_num;
                st.editing = true;
                if let Err(e) = self.open_rx_edit(num) {
                    if let Some(st) = self.rx_manage.as_mut() {
                        st.editing = false;
                        st.notice = Some(e);
                    }
                }
            }
            return Ok(());
        }
        if new_rx {
            // butNewRx_Click: RxCreate, then the Rx select window (its Save writes "Created prescription.").
            let r = self.session.require(cd_model::EnumPermType::RxCreate).map_err(|e| e.0).and_then(|_| self.open_rx_select(pat));
            if let Some(st) = self.rx_manage.as_mut() {
                match r {
                    Ok(()) => st.editing = true,
                    Err(e) => st.notice = Some(e),
                }
            }
            return Ok(());
        }
        if print {
            let s = &mut self.session;
            let st = self.rx_manage.as_mut().unwrap();
            match s.rx_manage_print_pick(&st.v, &st.sel) {
                Ok((what, skipped)) => {
                    let mut msgs: Vec<String> = skipped.into_iter().collect();
                    match &what {
                        RxPrint::One(rx) => match s.rx_sheet(rx.rx_num, false) {
                            Ok(f) => {
                                // SheetPrinting.PrintRx: the missing information stops the printing, not what follows.
                                match s.rx_print_missing(rx) {
                                    Ok(m) if !m.is_empty() => msgs.push(format!("Cannot print until missing info is fixed: {m}")),
                                    Ok(_) => {
                                        let sit = cd_core::sheets_print::print_situation(f.sheet.sheet_type, rx.is_controlled);
                                        let title = cd_core::Session::sheet_print_text(&f.sheet);
                                        if let Err(m) = super::sheets_fill::print_sheets(s, std::slice::from_ref(&f), sit, &title, f.sheet.pat_num) {
                                            msgs.push(m);
                                        }
                                    }
                                    Err(e) => msgs.push(e.0),
                                }
                            }
                            Err(e) => msgs.push(e.0),
                        },
                        RxPrint::Many(list) => match s.rx_multi_sheets(list) {
                            Ok(sheets) => {
                                if let Some(first) = sheets.first() {
                                    let title = format!("Batch of {} printed", first.sheet.description);
                                    if let Err(m) = super::sheets_fill::print_sheets(s, &sheets, 11, &title, 0) {
                                        msgs.push(m);
                                    }
                                }
                            }
                            Err(e) => msgs.push(e.0),
                        },
                    }
                    if let Err(e) = s.rx_manage_printed(&what) {
                        msgs.push(e.0);
                    }
                    if let Err(e) = s.rx_manage_fill(&mut st.v) {
                        msgs.push(e.0);
                    }
                    if !msgs.is_empty() {
                        st.notice = Some(msgs.join("\n\n"));
                    }
                }
                Err(e) => st.notice = Some(e.0),
            }
        }
        if !open || close {
            self.rx_manage = None;
            // menuItemRxManage_Click: the module refreshes afterwards.
            self.chart = None;
        }
        Ok(())
    }
}
