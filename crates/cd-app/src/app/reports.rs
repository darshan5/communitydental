//! Reports > Standard: the reports by category ([Locked] ones refuse), each report's options window (from the
//! report modules), and the viewer for what a report gives back (its tables with totals, Export to a text file).
use super::shell::Main;
use super::Outcome;
use cd_core::report::{ReportOutput, ReportsMore};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, RichText};

/// A report's options window. `show` draws the options inside the window; it returns the finished report when the
/// user runs it (or an error to show), and `close` becomes true when it is cancelled.
pub(super) trait ReportDialog {
    fn title(&self) -> String;
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>>;
    /// Somewhere the report window asks to go: a claim to edit, or a module for a patient (GoToModule).
    fn take_nav(&mut self) -> Option<ReportNav> {
        None
    }
    /// The window is closing (some reports log their run then, as 24.3 does after the dialog).
    fn closed(&mut self, _s: &mut Session) {}
}

/// A report window's request to leave it for another window or module, which stays open behind.
pub(super) enum ReportNav {
    Claim(i64),
    Module(super::shell::Module, i64),
    /// A referral attachment (patient, attachment) in the patient's referrals.
    RefAttach(i64, i64),
    /// The User Query window with this query and title, run as it opens (Patients - Raw's OK).
    UserQuery(String, String),
    /// An ERA's window (EtransL.ViewFormForEra), by its etrans.
    Era(i64),
}

pub(super) struct ReportsState {
    pub(super) list: ReportsMore,
    pub(super) dialog: Option<Box<dyn ReportDialog>>,
    pub(super) output: Option<ReportOutput>,
    pub(super) notice: Option<String>,
    /// Opened for one report from elsewhere (Accounting's Reports menu): closing it closes everything, without the
    /// Standard Reports list.
    pub(super) standalone: bool,
}

impl Main {
    pub(super) fn open_reports(&mut self) -> Outcome<()> {
        let list = self.session.reports_more_open().map_err(|e| e.0)?;
        self.reports = Some(Box::new(ReportsState { list, dialog: None, output: None, notice: None, standalone: false }));
        Ok(())
    }

    /// One report window opened on its own from another window (Send Claims' Outstanding Claims and Procs Not
    /// Billed, the ERA list's Auto Processed ERAs), without the Standard Reports list and without the report-run log entry the list writes.
    pub(super) fn open_report_standalone(&mut self, name: &str) -> Result<(), String> {
        let s = &mut self.session;
        let d = super::reports_monthly::open_with(name, s, false).or_else(|| super::reports_more::open_with(name, s, false)).or_else(|| super::reports_more2::open_with(name, s, false));
        match d {
            Some(Ok(d)) => {
                self.reports = Some(Box::new(ReportsState { list: Default::default(), dialog: Some(d), output: None, notice: None, standalone: true }));
                Ok(())
            }
            Some(Err(e)) => Err(e),
            None => Err("This report is not built yet in this program.".into()),
        }
    }

    pub(super) fn show_reports(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let shown = self.schedule.date;
        let Some(st) = &mut self.reports else { return Ok(()) };
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("reports_notice")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if st.standalone && st.dialog.is_none() && st.output.is_none() {
            self.reports = None;
            return Ok(());
        }
        // The report viewer.
        if let Some(out) = &st.output {
            let mut open = true;
            let mut export = false;
            egui::Window::new(&out.title).id(egui::Id::unique("report_view")).default_size([1000.0, 700.0]).open(&mut open).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    export = ui.button("Export").on_hover_text("Save as a tab-separated text file").clicked();
                    ui.add_enabled(false, Button::new("Print")).on_disabled_hover_text("Printing reports is not built yet in this program.");
                });
                ui.separator();
                egui::ScrollArea::both().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(&out.title).strong().size(18.0));
                        for t in &out.subtitles {
                            ui.label(t);
                        }
                    });
                    for (ti, t) in out.tables.iter().enumerate() {
                        ui.add_space(8.0);
                        if !t.title.is_empty() {
                            ui.label(RichText::new(&t.title).strong());
                        }
                        egui::Grid::new(("report_table", ti)).striped(true).spacing([10.0, 3.0]).show(ui, |ui| {
                            for c in &t.columns {
                                let w = c.width.max(30.0);
                                ui.add_sized([w, 18.0], egui::Label::new(RichText::new(&c.heading).strong()));
                            }
                            ui.end_row();
                            let row = |ui: &mut egui::Ui, cells: &[String], bold: bool| {
                                for (i, c) in t.columns.iter().enumerate() {
                                    let text = cells.get(i).cloned().unwrap_or_default();
                                    let text = if bold { RichText::new(text).strong() } else { RichText::new(text) };
                                    let layout = if c.right { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) };
                                    ui.allocate_ui_with_layout(vec2(c.width.max(30.0), 18.0), layout, |ui| {
                                        ui.label(text);
                                    });
                                }
                                ui.end_row();
                            };
                            for r in &t.rows {
                                row(ui, r, false);
                            }
                            if let Some(tot) = &t.totals {
                                row(ui, tot, true);
                            }
                        });
                    }
                    if !out.footer.is_empty() {
                        ui.add_space(8.0);
                        for f in &out.footer {
                            ui.label(RichText::new(f).strong());
                        }
                    }
                });
            });
            if export {
                if let Some(path) = rfd_save(&out.title) {
                    if let Err(e) = std::fs::write(&path, out.to_text()) {
                        st.notice = Some(e.to_string());
                    } else {
                        st.notice = Some(format!("Exported to {}", path.display()));
                    }
                }
            }
            if !open {
                st.output = None;
            }
            return Ok(());
        }
        // A report's options.
        if let Some(d) = &mut st.dialog {
            let mut open = true;
            let mut close = false;
            let mut result = None;
            let max_h = ctx.content_rect().height() - 120.0;
            egui::Window::new(d.title()).id(egui::Id::unique("report_options")).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 40.0]).open(&mut open).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                    result = d.show(ui, s, &mut close);
                });
            });
            match result {
                Some(Ok(out)) => {
                    st.output = Some(out);
                }
                Some(Err(e)) => st.notice = Some(e),
                None => {}
            }
            let nav = d.take_nav();
            if !open || close {
                d.closed(s);
                st.dialog = None;
            }
            match nav {
                Some(ReportNav::Claim(n)) => self.open_claim_window(n, false)?,
                Some(ReportNav::Module(m, pat)) => {
                    self.select_patient_num(pat)?;
                    self.switch_module(m)?;
                }
                Some(ReportNav::RefAttach(pat, num)) => self.referral_attach_open(pat, num),
                Some(ReportNav::UserQuery(sql, title)) => self.user_query_open_with(sql, title)?,
                Some(ReportNav::Era(n)) => self.era_view_from(n)?,
                None => {}
            }
            return Ok(());
        }
        let mut open = true;
        let mut chosen: Option<cd_model::DisplayReport> = None;
        let mut close = false;
        egui::Window::new("Standard Reports").id(egui::Id::unique("reports_more")).default_size([820.0, 560.0]).open(&mut open).show(ctx, |ui| {
            ui.columns(3, |cols| {
                for (i, (name, list)) in st.list.categories.iter().enumerate() {
                    if list.is_empty() {
                        continue;
                    }
                    let ui = &mut cols[i % 3];
                    ui.label(RichText::new(*name).strong());
                    for e in list {
                        let text = if e.locked { format!("{} [Locked]", e.report.description) } else { e.report.description.clone() };
                        if ui.selectable_label(false, text).clicked() {
                            chosen = Some(e.report.clone());
                        }
                    }
                    ui.add_space(8.0);
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if let Some(r) = chosen {
            match s.report_check(&r) {
                Err(e) => st.notice = Some(e.0),
                Ok(()) => {
                    let name = r.internal_name.as_str();
                    let d = if name == "ODRoutingSlips" { Some(super::reports_routing::open(s, shown)) } else { None };
                    let d = d.or_else(|| super::reports_daily::open(name, s)).or_else(|| super::reports_monthly::open(name, s)).or_else(|| super::reports_lists::open(name, s)).or_else(|| super::reports_more::open(name, s)).or_else(|| super::reports_more2::open(name, s)).or_else(|| super::reports_raw::open(name, s));
                    match d {
                        Some(Ok(d)) => st.dialog = Some(d),
                        Some(Err(e)) => st.notice = Some(e),
                        None => st.notice = Some(format!("The {} report is not built yet in this program.", r.description)),
                    }
                }
            }
        }
        if !open || close {
            self.reports = None;
        }
        Ok(())
    }
}

/// Where to save an export: a file named after the report in the user's documents folder (no file dialog yet).
fn rfd_save(title: &str) -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Documents")).unwrap_or_else(std::env::temp_dir);
    let name: String = title.chars().map(|c| if c.is_alphanumeric() || c == ' ' { c } else { '_' }).collect();
    Some(dir.join(format!("{name}.txt")))
}
