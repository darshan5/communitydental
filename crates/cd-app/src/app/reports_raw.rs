//! Patients - Raw (FormRpPatients: its result opens in the User Query window), Referrals - Raw (FormRpReferrals) and
//! Patient Notes (FormSearchPatNotes), whose results show in 24.3's older query window (FormQuery), drawn here
//! over the builder with its Human-readable / Raw choice.
use super::reports::{ReportDialog, ReportNav};
use super::widgets;
use cd_core::grid::{cells, Grid};
use cd_core::report::ReportOutput;
use cd_core::report_raw::{self, FilterKind, FilterValue, PatientsRaw, RawReport, ReferralsRaw, CONDITIONS};
use cd_core::user_query::old::OldGrid;
use cd_core::user_query::{Lookups, QueryResult};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

/// The window for the report with this internal name, if it belongs to this group (UserQuery needed first).
pub(super) fn open(name: &str, s: &mut Session) -> Option<Result<Box<dyn ReportDialog>, String>> {
    let kind = RawReport::from_name(name)?;
    let r = (|| {
        // FQHC Dental Sealant Measure opens without the UserQuery check.
        if kind != RawReport::SealantMeasure {
            s.report_raw_open().map_err(|e| e.0)?;
        }
        let d: Box<dyn ReportDialog> = match kind {
            RawReport::Patients => Box::new(PatientsDialog {
                p: s.patients_raw_new().map_err(|e| e.0)?,
                f: Filter::default(),
                tab: Tab::Select,
                nav: None,
                notice: None,
            }),
            RawReport::Referrals => Box::new(ReferralsDialog {
                r: s.referrals_raw_new().map_err(|e| e.0)?,
                f: Filter::default(),
                tab: Tab::Select,
                result: None,
                notice: None,
            }),
            RawReport::Screening => {
                let (from, to) = report_raw::screening_raw_dates(s.today());
                Box::new(ScreeningDialog { from: cd_core::format::short_date(from), to: cd_core::format::short_date(to), result: None, notice: None })
            }
            RawReport::Population => {
                let (from, to) = report_raw::screening_raw_dates(s.today());
                Box::new(PopulationDialog {
                    from: cd_core::format::short_date(from),
                    to: cd_core::format::short_date(to),
                    types: s.population_raw_types().map_err(|e| e.0)?,
                    chosen: vec![],
                    result: None,
                    notice: None,
                })
            }
            RawReport::SealantMeasure => Box::new(SealantDialog { year: s.sealant_measure_year(), notice: None }),
            RawReport::PatientNotes => Box::new(NotesDialog {
                phrase: String::new(),
                result: None,
                notice: None,
            }),
        };
        Ok(d)
    })();
    Some(r)
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Select,
    Where,
}

fn tabs(ui: &mut egui::Ui, tab: &mut Tab) {
    ui.horizontal(|ui| {
        ui.selectable_value(tab, Tab::Select, RichText::new("SELECT").strong());
        ui.selectable_value(tab, Tab::Where, RichText::new("WHERE").strong());
    });
    ui.separator();
}

/// The WHERE tab's inputs.
#[derive(Default)]
struct Filter {
    field: Option<String>,
    cond: usize,
    text: String,
    items: Vec<usize>,
    prereq_sel: Vec<usize>,
}

fn notice(ui: &mut egui::Ui, n: &mut Option<String>) {
    if let Some(m) = n.clone() {
        ui.horizontal(|ui| {
            ui.colored_label(egui::Color32::DARK_RED, m);
            if ui.small_button("OK").clicked() {
                *n = None;
            }
        });
    }
}

/// A multi-select list (rows in list order, as 24.3's list box gives them).
fn multi_list(ui: &mut egui::Ui, id: &str, items: &[String], sel: &mut Vec<usize>, height: f32) -> bool {
    let mut changed = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(id).max_height(height).min_scrolled_height(height).show(ui, |ui| {
            ui.set_min_width(170.0);
            for (i, t) in items.iter().enumerate() {
                let on = sel.contains(&i);
                if ui.selectable_label(on, t).clicked() {
                    if on {
                        sel.retain(|x| *x != i);
                    } else {
                        sel.push(i);
                        sel.sort();
                    }
                    changed = true;
                }
            }
        });
    });
    changed
}

/// The WHERE drop-down, conditions, the value box or list, Add; then the WHERE rows with Delete Row.
/// Gives Some((field, cond, value)) when Add is clicked, and true in the second place when Delete Row is.
fn where_tab(
    ui: &mut egui::Ui,
    id: &str,
    fields: &[&str],
    kind_of: &dyn Fn(&str) -> Option<FilterKind>,
    help: &dyn Fn(&str) -> &'static str,
    f: &mut Filter,
    prereq: &[String],
) -> (Option<(String, usize, FilterValue)>, bool) {
    let mut add = None;
    let mut delete = false;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.label("WHERE");
            let shown = f.field.clone().unwrap_or_else(|| "WHERE".into());
            egui::ComboBox::from_id_salt(format!("{id}_field"))
                .selected_text(shown)
                .width(172.0)
                .height(400.0)
                .show_ui(ui, |ui| {
                    for name in fields {
                        if ui.selectable_label(f.field.as_deref() == Some(*name), *name).clicked() && f.field.as_deref() != Some(*name) {
                            f.field = Some(name.to_string());
                            f.text.clear();
                            f.items.clear();
                            f.cond = 0;
                        }
                    }
                });
        });
        let kind = f.field.as_deref().and_then(|x| kind_of(x));
        let fixed = matches!(kind, Some(FilterKind::List { fixed_condition: true, .. }));
        if fixed {
            f.cond = 1;
        }
        ui.vertical(|ui| {
            ui.label("Condition");
            ui.add_enabled_ui(kind.is_some() && !fixed, |ui| {
                for (i, c) in CONDITIONS.iter().enumerate() {
                    ui.radio_value(&mut f.cond, i, *c);
                }
            });
        });
        ui.vertical(|ui| {
            let mut can_add = false;
            match &kind {
                Some(FilterKind::List { options, .. }) => {
                    let opts: Vec<String> = options.clone();
                    multi_list(ui, &format!("{id}_opts"), &opts, &mut f.items, 150.0);
                    can_add = !f.items.is_empty();
                }
                Some(_) => {
                    ui.add(TextEdit::singleline(&mut f.text).desired_width(180.0));
                    can_add = true;
                }
                None => {}
            }
            if let Some(field) = &f.field {
                let h = help(field);
                if !h.is_empty() && !matches!(kind, Some(FilterKind::Text) if field != "SSN" && !field.starts_with("Referred")) {
                    ui.label(RichText::new(h).small());
                }
            }
            if ui.add_enabled(can_add, Button::new("Add").min_size(vec2(80.0, 24.0))).clicked() {
                let v = if matches!(kind, Some(FilterKind::List { .. })) {
                    FilterValue::Items(f.items.clone())
                } else {
                    FilterValue::Text(f.text.clone())
                };
                add = Some((f.field.clone().unwrap(), f.cond, v));
            }
        });
    });
    ui.add_space(4.0);
    let rows: Vec<String> = prereq.to_vec();
    multi_list(ui, &format!("{id}_pre"), &rows, &mut f.prereq_sel, 110.0);
    if ui.add_enabled(!f.prereq_sel.is_empty(), Button::new("Delete Row").min_size(vec2(90.0, 24.0))).clicked() {
        delete = true;
    }
    (add, delete)
}

/// The SQL the builder made (read only).
fn sql_box(ui: &mut egui::Ui, sql: &str) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_size(vec2(680.0, 64.0));
        ui.add(egui::Label::new(egui::RichText::new(sql).monospace()).wrap());
    });
}

struct PatientsDialog {
    p: PatientsRaw,
    f: Filter,
    /// 24.3's two tabs: SELECT and WHERE.
    tab: Tab,
    nav: Option<ReportNav>,
    notice: Option<String>,
}

impl ReportDialog for PatientsDialog {
    fn title(&self) -> String {
        "Patients Report".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        ui.set_min_width(700.0);
        notice(ui, &mut self.notice);
        tabs(ui, &mut self.tab);
        if self.tab == Tab::Select {
            ui.horizontal_top(|ui| {
                let mut pat = self.p.pat_selected.clone();
                let mut refs = self.p.ref_selected.clone();
                let mut types: Vec<usize> = self.p.ref_types.iter().map(|x| *x as usize).collect();
                let mut changed = false;
                ui.vertical(|ui| {
                    ui.label("Patient");
                    let items: Vec<String> = report_raw::pat_select().iter().map(|x| x.to_string()).collect();
                    changed |= multi_list(ui, "rpp_sel", &items, &mut pat, 200.0);
                    ui.horizontal(|ui| {
                        if ui.button("All").clicked() {
                            pat = (0..items.len()).collect();
                            changed = true;
                        }
                        if ui.button("None").clicked() {
                            pat.clear();
                            changed = true;
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.label("Referred To / From");
                    let items: Vec<String> = report_raw::PAT_REF_SELECT.iter().map(|x| x.to_string()).collect();
                    changed |= multi_list(ui, "rpp_ref", &items, &mut refs, 200.0);
                });
                ui.vertical(|ui| {
                    ui.label("Referral Type");
                    let items: Vec<String> = cd_core::user_query::old::referral_type_names().iter().map(|x| x.to_string()).collect();
                    changed |= multi_list(ui, "rpp_types", &items, &mut types, 60.0);
                });
                if changed {
                    self.p.set_selected(pat, refs, types.into_iter().map(|x| x as i64).collect());
                }
            });
        } else {
            let p = &self.p;
            let kind_of = |x: &str| p.kind(x);
            let (add, delete) = where_tab(ui, "rpp", report_raw::pat_filters(), &kind_of, &PatientsRaw::help, &mut self.f, &self.p.prereq.clone());
            if let Some((field, cond, v)) = add {
                match self.p.add_filter(&field, cond, &v, s.today()) {
                    Ok(()) => {
                        self.f.text.clear();
                        self.f.items.clear();
                    }
                    Err(e) => self.notice = Some(e),
                }
            }
            if delete {
                let sel = std::mem::take(&mut self.f.prereq_sel);
                self.p.delete_filters(&sel);
            }
        }
        ui.separator();
        sql_box(ui, &self.p.sql);
        ui.separator();
        ui.push_id("rpp_buttons", |ui| {
            ui.horizontal(|ui| {
                if ui.add_enabled(self.p.ok_enabled, Button::new("OK").min_size(vec2(80.0, 26.0))).clicked() {
                    self.nav = Some(ReportNav::UserQuery(self.p.sql.clone(), "Patients Raw Report".into()));
                }
                if ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked() {
                    *close = true;
                }
            });
        });
        None
    }
    fn take_nav(&mut self) -> Option<ReportNav> {
        self.nav.take()
    }
    fn closed(&mut self, s: &mut Session) {
        let _ = s.report_raw_closed(RawReport::Patients);
    }
}

/// FormQuery over the builder: the result with Human-readable / Raw.
pub(super) struct OldWindow {
    query: String,
    result: QueryResult,
    lookups: Lookups,
    human: bool,
    grid: OldGrid,
    sel: Option<usize>,
}

impl OldWindow {
    /// SubmitQuery then FillForm (logged with the text box still blank, as the reports set it afterwards).
    pub(super) fn submit(s: &mut Session, query: &str) -> Result<OldWindow, String> {
        let result = s.old_query_run(query).map_err(|e| e.0)?;
        let mut lookups = s.user_query_lookups().map_err(|e| e.0)?;
        let grid = s.old_query_fill(&result, &mut lookups, true, query, "").map_err(|e| e.0)?;
        Ok(OldWindow {
            query: query.into(),
            result,
            lookups,
            human: true,
            grid,
            sel: None,
        })
    }

    /// The window over the builder (FormQuery is modal there). Returns true when it is closed.
    pub(super) fn show(&mut self, ctx: &egui::Context, s: &mut Session, notice: &mut Option<String>) -> bool {
        let mut closed = false;
        let mut open = true;
        egui::Window::new("User Query")
            .id(egui::Id::new("rr_old_window"))
            .default_size([900.0, 560.0])
            .collapsible(false)
            .open(&mut open)
            .show(ctx, |ui| {
                let mut q = self.query.clone();
                ui.add(TextEdit::multiline(&mut q).desired_rows(3).desired_width(f32::INFINITY).interactive(false));
                ui.horizontal(|ui| {
                    let before = self.human;
                    ui.radio_value(&mut self.human, true, "Human-readable");
                    ui.radio_value(&mut self.human, false, "Raw");
                    if before != self.human {
                        // FormQuery.FillForm again, logged with the query now in the box.
                        match s.old_query_fill(&self.result, &mut self.lookups, self.human, &self.query, &self.query) {
                            Ok(g) => self.grid = g,
                            Err(e) => *notice = Some(e.0),
                        }
                    }
                });
                let widths: Vec<f32> = (0..self.grid.columns.len())
                    .map(|i| {
                        let longest = self
                            .grid
                            .rows
                            .iter()
                            .map(|r| r.get(i).map_or(0, |c| c.chars().count()))
                            .max()
                            .unwrap_or(0)
                            .max(self.grid.columns[i].chars().count());
                        (longest as f32 * 7.0 + 18.0).min(412.0)
                    })
                    .collect();
                let mut grid = Grid::new("", &[]);
                grid.columns = self
                    .grid
                    .columns
                    .iter()
                    .zip(&widths)
                    .map(|(c, w)| cd_core::grid::GridColumn { heading: c.clone(), width: *w })
                    .collect();
                for r in &self.grid.rows {
                    grid.rows.push(cd_core::grid::GridRow {
                        cells: cells(r.clone()),
                        ..Default::default()
                    });
                }
                if ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked() {
                    closed = true;
                }
                egui::ScrollArea::both().id_salt("rr_old_scroll").auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_min_width(widths.iter().sum::<f32>() + 40.0);
                    let resp = widgets::grid(ui, "rr_old_grid", &grid, self.sel);
                    if let Some(i) = resp.clicked {
                        self.sel = Some(i);
                    }
                });
            });
        closed || !open
    }
}

struct ReferralsDialog {
    r: ReferralsRaw,
    f: Filter,
    tab: Tab,
    result: Option<OldWindow>,
    notice: Option<String>,
}

impl ReportDialog for ReferralsDialog {
    fn title(&self) -> String {
        "Referral Report".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        ui.set_min_width(700.0);
        notice(ui, &mut self.notice);
        if let Some(w) = &mut self.result {
            ui.label("The result is open in the User Query window.");
            if w.show(ui.ctx(), s, &mut self.notice) {
                self.result = None;
            }
            return None;
        }
        tabs(ui, &mut self.tab);
        if self.tab == Tab::Select {
            let items: Vec<String> = report_raw::REF_FIELDS.iter().map(|x| x.to_string()).collect();
            let mut sel = self.r.selected.clone();
            let mut changed = multi_list(ui, "rpr_sel", &items, &mut sel, 160.0);
            ui.horizontal(|ui| {
                if ui.button("All").clicked() {
                    sel = (0..items.len()).collect();
                    changed = true;
                }
                if ui.button("None").clicked() {
                    sel.clear();
                    changed = true;
                }
            });
            if changed {
                self.r.set_selected(sel);
            }
        } else {
            let r = &self.r;
            let kind_of = |x: &str| r.kind(x);
            let (add, delete) = where_tab(ui, "rpr", &report_raw::REF_FIELDS, &kind_of, &|_| "", &mut self.f, &self.r.prereq.clone());
            if let Some((field, cond, v)) = add {
                self.r.add_filter(&field, cond, &v);
                self.f.text.clear();
                self.f.items.clear();
            }
            if delete {
                let sel = std::mem::take(&mut self.f.prereq_sel);
                self.r.delete_filters(&sel);
            }
        }
        ui.separator();
        sql_box(ui, &self.r.sql);
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(self.r.ok_enabled, Button::new("OK").min_size(vec2(80.0, 26.0))).clicked() {
                match OldWindow::submit(s, &self.r.sql) {
                    Ok(w) => self.result = Some(w),
                    Err(e) => self.notice = Some(e),
                }
            }
            if ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked() {
                *close = true;
            }
        });
        None
    }
    fn closed(&mut self, s: &mut Session) {
        let _ = s.report_raw_closed(RawReport::Referrals);
    }
}

struct NotesDialog {
    phrase: String,
    result: Option<OldWindow>,
    notice: Option<String>,
}

impl ReportDialog for NotesDialog {
    fn title(&self) -> String {
        "Search Patient Notes".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        notice(ui, &mut self.notice);
        if let Some(w) = &mut self.result {
            ui.label("The result is open in the User Query window.");
            if w.show(ui.ctx(), s, &mut self.notice) {
                self.result = None;
            }
            return None;
        }
        ui.label("Search for phrase in patient notes");
        ui.add(TextEdit::singleline(&mut self.phrase).desired_width(320.0));
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.phrase.trim().is_empty(), Button::new("OK").min_size(vec2(80.0, 26.0))).clicked() {
                match OldWindow::submit(s, &report_raw::patient_notes_sql(&self.phrase)) {
                    Ok(w) => self.result = Some(w),
                    Err(e) => self.notice = Some(e),
                }
            }
            if ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked() {
                *close = true;
            }
        });
        None
    }
    fn closed(&mut self, s: &mut Session) {
        let _ = s.report_raw_closed(RawReport::PatientNotes);
    }
}

/// Public Health > Raw Screening Data (FormRpPHRawScreen): two dates, then the screenings in the query window.
struct ScreeningDialog {
    from: String,
    to: String,
    result: Option<OldWindow>,
    notice: Option<String>,
}

impl ReportDialog for ScreeningDialog {
    fn title(&self) -> String {
        "Raw Screening Data".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        notice(ui, &mut self.notice);
        if let Some(w) = &mut self.result {
            ui.label("The result is open in the User Query window.");
            if w.show(ui.ctx(), s, &mut self.notice) {
                // butOK_Click closes the window after the query window.
                self.result = None;
                *close = true;
            }
            return None;
        }
        egui::Grid::new("rph_dates").num_columns(2).show(ui, |ui| {
            ui.label("From");
            ui.add(TextEdit::singleline(&mut self.from).desired_width(100.0));
            ui.end_row();
            ui.label("To");
            ui.add(TextEdit::singleline(&mut self.to).desired_width(100.0));
            ui.end_row();
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add(Button::new("OK").min_size(vec2(80.0, 26.0))).clicked() {
                let p = cd_core::format::parse_short_date;
                match (p(&self.from), p(&self.to)) {
                    (Some(a), Some(b)) if b < a => self.notice = Some("End date cannot be before start date.".into()),
                    (Some(a), Some(b)) => {
                        let medical = cd_core::clinics_reports::is_medical(&mut s.db, cd_core::clinics::current()).unwrap_or(false);
                        match OldWindow::submit(s, &report_raw::screening_raw_sql(a, b, medical)) {
                            Ok(w) => self.result = Some(w),
                            Err(e) => self.notice = Some(e),
                        }
                    }
                    _ => self.notice = Some("Please fix data entry errors first.".into()),
                }
            }
            if ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked() {
                *close = true;
            }
        });
        None
    }
    fn closed(&mut self, s: &mut Session) {
        let _ = s.report_raw_closed(RawReport::Screening);
    }
}

/// Public Health > Raw Population Data (FormRpPHRawPop): two dates and the broken appointment adjustment types,
/// then the patients in the query window.
struct PopulationDialog {
    from: String,
    to: String,
    types: Vec<cd_model::Def>,
    /// Rows of the type list chosen.
    chosen: Vec<usize>,
    result: Option<OldWindow>,
    notice: Option<String>,
}

impl ReportDialog for PopulationDialog {
    fn title(&self) -> String {
        "Raw Population Data".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        notice(ui, &mut self.notice);
        if let Some(w) = &mut self.result {
            ui.label("The result is open in the User Query window.");
            if w.show(ui.ctx(), s, &mut self.notice) {
                self.result = None;
                *close = true;
            }
            return None;
        }
        ui.horizontal_top(|ui| {
            egui::Grid::new("rpop_dates").num_columns(2).show(ui, |ui| {
                ui.label("From");
                ui.add(TextEdit::singleline(&mut self.from).desired_width(100.0));
                ui.end_row();
                ui.label("TO");
                ui.add(TextEdit::singleline(&mut self.to).desired_width(100.0));
                ui.end_row();
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(200.0);
                ui.label("Adjustment types for broken appointments (hold down the control key to select multiple)");
                egui::ScrollArea::vertical().id_salt("rpop_types").max_height(238.0).show(ui, |ui| {
                    let multi = ui.input(|i| i.modifiers.command || i.modifiers.shift);
                    for (i, t) in self.types.iter().enumerate() {
                        let on = self.chosen.contains(&i);
                        if ui.selectable_label(on, &t.item_name).clicked() {
                            if multi {
                                if on {
                                    self.chosen.retain(|x| *x != i);
                                } else {
                                    self.chosen.push(i);
                                }
                            } else {
                                self.chosen = vec![i];
                            }
                        }
                    }
                });
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add(Button::new("OK").min_size(vec2(80.0, 26.0))).clicked() {
                let p = cd_core::format::parse_short_date;
                match (p(&self.from), p(&self.to)) {
                    (Some(a), Some(b)) => match report_raw::population_raw_run_sql(a, b, &self.types, &self.chosen) {
                        Err(e) => self.notice = Some(e),
                        Ok(sql) => match OldWindow::submit(s, &sql) {
                            Ok(w) => self.result = Some(w),
                            Err(e) => self.notice = Some(e),
                        },
                    },
                    _ => self.notice = Some("Please fix data entry errors first.".into()),
                }
            }
            if ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked() {
                *close = true;
            }
        });
        None
    }
    fn closed(&mut self, s: &mut Session) {
        let _ = s.report_raw_closed(RawReport::Population);
    }
}

/// Public Health > FQHC Dental Sealant Measure (FormRpDentalSealantMeasure): a year, then the measure report.
struct SealantDialog {
    year: String,
    notice: Option<String>,
}

impl ReportDialog for SealantDialog {
    fn title(&self) -> String {
        "UDS Report for FQHC Dental Sealant Measure".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        notice(ui, &mut self.notice);
        ui.horizontal(|ui| {
            ui.label("Year");
            ui.add(TextEdit::singleline(&mut self.year).desired_width(153.0));
        });
        ui.separator();
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.add(Button::new("OK").min_size(vec2(80.0, 26.0))).clicked() {
                match s.sealant_measure_run(&self.year) {
                    // The window closes after the report (DialogResult OK).
                    Ok(o) => {
                        *close = true;
                        out = Some(Ok(o));
                    }
                    Err(e) => self.notice = Some(e.0),
                }
            }
            if ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked() {
                *close = true;
            }
        });
        out
    }
    fn closed(&mut self, s: &mut Session) {
        let _ = s.report_raw_closed(RawReport::SealantMeasure);
    }
}
