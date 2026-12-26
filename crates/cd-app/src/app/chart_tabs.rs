//! The Chart module's tabs beside the tooth chart: Enter Treatment (in chart.rs), Missing Teeth, Movements, Primary,
//! Planned Appts and Show (the chart views and the date range), with the chart view and date range windows.
use super::chart::Chart;
use super::Outcome;
use cd_core::chart_tabs::{PlannedGridRow, PlannedRow};
use cd_core::Session;
use cd_model::{ChartView, ChartViewDates, ChartViewObjs, ChartViewProcStat, DisplayField, ToothInitialType};
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};
use std::collections::BTreeSet;

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    #[default]
    Entry,
    Missing,
    Movements,
    Primary,
    Planned,
    Show,
}

/// A question the tabs are waiting on.
pub enum Ask {
    ClearAllMovements,
    DeletePlanned(Vec<i64>),
    DoneDeleteAll,
    /// The Pin button's questions still to answer, and the appointments for the pinboard.
    Pin(Vec<String>, Vec<i64>),
}

/// FormChartView.
pub struct ViewEdit {
    pub view: ChartView,
    pub is_new: bool,
    pub desc: String,
    pub fields: Vec<DisplayField>,
    pub available: Vec<DisplayField>,
    pub field_sel: Option<usize>,
    pub avail_sel: Option<usize>,
    pub changed: bool,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

/// A print asked for from the progress notes' right-click menu (the row index for the day and the routing slip).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PrintReq {
    Notes,
    Day(usize),
    Routing(usize),
}

#[derive(Default)]
pub struct TabsState {
    pub print: Option<PrintReq>,
    pub tab: Tab,
    /// The patient the lists below were read for (0: read again).
    pub loaded_for: i64,
    pub hidden: Vec<String>,
    pub hidden_sel: Option<usize>,
    /// The Movements boxes: shift M, O, B, rotate, tip M, B.
    pub boxes: [String; 6],
    pub planned: Vec<PlannedRow>,
    pub planned_grid: Vec<PlannedGridRow>,
    pub planned_sel: BTreeSet<usize>,
    pub show_completed: bool,
    pub planned_is_done: bool,
    pub views: Vec<ChartView>,
    pub view_sel: Option<usize>,
    pub view_edit: Option<ViewEdit>,
    pub date_edit: Option<(String, String, Option<String>)>,
    pub ask: Option<Ask>,
    pub error: Option<String>,
    /// For the main window: a planned appointment made by New (opens Edit Appointment as new), one double-clicked,
    /// and appointments for the pinboard.
    pub planned_new: Option<i64>,
    pub planned_open: Option<i64>,
    pub planned_pin: Option<Vec<i64>>,
}

fn argb(c: i32) -> Color32 {
    let u = c as u32;
    Color32::from_rgb((u >> 16) as u8, (u >> 8) as u8, u as u8)
}

impl Chart {
    /// Reads the tabs' lists again when the patient changed or the module was refreshed.
    fn tabs_load(&mut self, session: &mut Session) -> cd_core::Result<()> {
        let pat = self.patient.pat_num;
        if self.tabs.loaded_for == pat {
            return Ok(());
        }
        self.tabs.loaded_for = pat;
        self.tabs.hidden = session.chart_hidden_teeth(pat)?;
        self.tabs.hidden_sel = None;
        self.tabs.planned = session.chart_planned(pat)?;
        self.tabs.planned_grid = session.chart_planned_grid(pat, &self.tabs.planned, self.tabs.show_completed)?;
        self.tabs.planned_is_done = session.db.select_one::<cd_model::Patient>(pat)?.is_some_and(|p| p.planned_is_done);
        self.tabs.views = session.chart_views()?;
        Ok(())
    }

    /// After a button changed the tooth chart or the planned appointments: the module again.
    fn tabs_changed(&mut self, session: &mut Session) -> cd_core::Result<()> {
        self.tabs.loaded_for = 0;
        self.refresh(session)
    }

    /// The tab strip and the selected tab, in the panel beside the tooth chart.
    pub(super) fn show_tabs(&mut self, ui: &mut egui::Ui, session: &mut Session) -> Outcome<()> {
        if let Err(e) = self.tabs_load(session) {
            return Err(e.to_string());
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (t, label) in [(Tab::Entry, "Enter Treatment"), (Tab::Missing, "Missing Teeth"), (Tab::Movements, "Movements"), (Tab::Primary, "Primary"), (Tab::Planned, "Planned Appts"), (Tab::Show, "Show")] {
                if ui.selectable_label(self.tabs.tab == t, label).clicked() {
                    self.tabs.tab = t;
                    self.tabs.error = None;
                }
            }
        });
        ui.separator();
        let r = match self.tabs.tab {
            Tab::Entry => return self.show_entry(ui, session),
            Tab::Missing => self.tab_missing(ui, session),
            Tab::Movements => self.tab_movements(ui, session),
            Tab::Primary => self.tab_primary(ui, session),
            Tab::Planned => self.tab_planned(ui, session),
            Tab::Show => self.tab_show(ui, session),
        };
        if let Err(e) = r {
            self.tabs.error = Some(e.0);
        }
        if let Some(e) = &self.tabs.error {
            ui.colored_label(super::RED, e);
        }
        self.tabs_questions(ui.ctx(), session)?;
        self.view_edit_window(ui.ctx(), session)?;
        self.date_range_window(ui.ctx(), session)?;
        Ok(())
    }

    fn teeth_label(&self, ui: &mut egui::Ui) {
        let t = &self.entry.teeth;
        ui.label(if t.is_empty() { "Teeth: click them on the chart".to_string() } else { format!("Teeth: {}", t.join(",")) });
    }

    fn tab_missing(&mut self, ui: &mut egui::Ui, session: &mut Session) -> cd_core::Result<()> {
        self.teeth_label(ui);
        let pat = self.patient.pat_num;
        let mut act: Option<&str> = None;
        ui.group(|ui| {
            ui.label("Set Selected Teeth");
            ui.horizontal(|ui| {
                for b in ["Missing", "Not Missing", "Hidden"] {
                    if ui.add(Button::new(b).min_size(vec2(82.0, 24.0))).clicked() {
                        act = Some(b);
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.add(Button::new("Edentulous").min_size(vec2(82.0, 24.0))).on_hover_text("All 32 permanent teeth missing").clicked() {
                act = Some("Edentulous");
            }
        });
        ui.label("Hidden Teeth");
        let mut unhide = false;
        ui.horizontal(|ui| {
            egui::ScrollArea::vertical().id_salt("chart_hidden").max_height(110.0).max_width(120.0).show(ui, |ui| {
                ui.set_min_width(100.0);
                for (i, t) in self.tabs.hidden.iter().enumerate() {
                    let label = cd_core::tooth_chart::display(t, 0);
                    if ui.selectable_label(self.tabs.hidden_sel == Some(i), label).clicked() {
                        self.tabs.hidden_sel = Some(i);
                    }
                }
            });
            unhide = ui.add(Button::new("Unhide").min_size(vec2(75.0, 24.0))).clicked();
        });
        if unhide {
            let t = self.tabs.hidden_sel.and_then(|i| self.tabs.hidden.get(i)).cloned();
            session.chart_unhide(pat, t.as_deref())?;
            self.tabs.error = None;
            self.tabs_changed(session)?;
        }
        if let Some(b) = act {
            self.tabs.error = None;
            let teeth = self.entry.teeth.clone();
            if b == "Edentulous" {
                session.chart_all_teeth_button(pat, b)?;
            } else {
                session.chart_teeth_button(pat, &teeth, b)?;
            }
            self.tabs_changed(session)?;
        }
        Ok(())
    }

    fn tab_primary(&mut self, ui: &mut egui::Ui, session: &mut Session) -> cd_core::Result<()> {
        self.teeth_label(ui);
        let pat = self.patient.pat_num;
        let mut act: Option<&str> = None;
        ui.group(|ui| {
            ui.label("Set Selected Teeth");
            ui.horizontal(|ui| {
                for b in ["Primary", "Perm"] {
                    if ui.add(Button::new(b).min_size(vec2(82.0, 24.0))).clicked() {
                        act = Some(b);
                    }
                }
            });
        });
        ui.group(|ui| {
            ui.label("Set All Teeth");
            ui.horizontal(|ui| {
                for b in ["All Primary", "All Perm", "Mixed Dent"] {
                    if ui.add(Button::new(b).min_size(vec2(82.0, 24.0))).clicked() {
                        act = Some(b);
                    }
                }
            });
        });
        if let Some(b) = act {
            self.tabs.error = None;
            let teeth = self.entry.teeth.clone();
            if matches!(b, "Primary" | "Perm") {
                session.chart_teeth_button(pat, &teeth, b)?;
            } else {
                session.chart_all_teeth_button(pat, b)?;
            }
            self.tabs_changed(session)?;
        }
        Ok(())
    }

    fn tab_movements(&mut self, ui: &mut egui::Ui, session: &mut Session) -> cd_core::Result<()> {
        self.teeth_label(ui);
        let pat = self.patient.pat_num;
        // (label, box, type, step)
        let rows = [
            ("Mesial", 0, ToothInitialType::ShiftM, 2.0),
            ("Occlusal", 1, ToothInitialType::ShiftO, 2.0),
            ("Buccal", 2, ToothInitialType::ShiftB, 2.0),
            ("Rotate", 3, ToothInitialType::Rotate, 20.0),
            ("Tip Mesial", 4, ToothInitialType::TipM, 10.0),
            ("Tip Buccal", 5, ToothInitialType::TipB, 10.0),
        ];
        let mut nudge: Option<(ToothInitialType, f32)> = None;
        egui::Grid::new("chart_moves").num_columns(4).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
            for (i, (label, b, t, step)) in rows.iter().enumerate() {
                if i == 0 {
                    ui.strong("Shift");
                    ui.end_row();
                }
                if i == 3 {
                    ui.strong("Rotate / Tip");
                    ui.end_row();
                }
                ui.label(*label);
                ui.add(TextEdit::singleline(&mut self.tabs.boxes[*b]).desired_width(50.0));
                if ui.small_button("-").clicked() {
                    nudge = Some((*t, -step));
                }
                if ui.small_button("+").clicked() {
                    nudge = Some((*t, *step));
                }
                ui.end_row();
            }
        });
        let (mut apply, mut clear_sel, mut clear_all) = (false, false, false);
        ui.horizontal(|ui| {
            apply = ui.add(Button::new("Apply").min_size(vec2(70.0, 24.0))).clicked();
            clear_sel = ui.add(Button::new("Clear Selected").min_size(vec2(96.0, 24.0))).clicked();
            clear_all = ui.add(Button::new("Clear All").min_size(vec2(70.0, 24.0))).clicked();
        });
        let teeth = self.entry.teeth.clone();
        if let Some((t, amt)) = nudge {
            self.tabs.error = None;
            session.chart_nudge_movement(pat, &teeth, t, amt)?;
            self.tabs_changed(session)?;
        }
        if apply {
            self.tabs.error = None;
            let boxes = self.tabs.boxes.clone();
            session.chart_apply_movements(pat, &teeth, &boxes)?;
            self.tabs_changed(session)?;
        }
        if clear_sel {
            self.tabs.error = None;
            session.chart_clear_movements(pat, Some(&teeth))?;
            self.tabs_changed(session)?;
        }
        if clear_all {
            self.tabs.ask = Some(Ask::ClearAllMovements);
        }
        Ok(())
    }

    fn tab_planned(&mut self, ui: &mut egui::Ui, session: &mut Session) -> cd_core::Result<()> {
        let pat = self.patient.pat_num;
        let (mut new, mut pin, mut del, mut up, mut down) = (false, false, false, false, false);
        ui.horizontal(|ui| {
            new = ui.add(Button::new("New").min_size(vec2(60.0, 24.0))).clicked();
            pin = ui.add(Button::new("Pin").min_size(vec2(60.0, 24.0))).clicked();
            del = ui.add(Button::new("Delete").min_size(vec2(60.0, 24.0))).clicked();
            up = ui.add(Button::new("Up").min_size(vec2(44.0, 24.0))).clicked();
            down = ui.add(Button::new("Down").min_size(vec2(50.0, 24.0))).clicked();
        });
        let mut done = self.tabs.planned_is_done;
        let mut show_completed = self.tabs.show_completed;
        let (mut done_changed, mut show_changed) = (false, false);
        ui.horizontal(|ui| {
            done_changed = ui.checkbox(&mut done, "Done (no appointment needed)").changed();
            show_changed = ui.checkbox(&mut show_completed, "Show Completed").changed();
        });
        // gridPlanned: #, Min, Procedures, Note, DateSched.
        let widths = [25.0, 35.0, 175.0, 175.0, 80.0];
        let heads = ["#", "Min", "Procedures", "Note", "DateSched"];
        let mut double: Option<usize> = None;
        egui::Frame::new().fill(Color32::WHITE).stroke(egui::Stroke::new(1.0, Color32::from_gray(180))).show(ui, |ui| {
            egui::ScrollArea::both().id_salt("chart_planned").max_height(180.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (h, w) in heads.iter().zip(widths) {
                        ui.add_sized(vec2(w, 18.0), egui::Label::new(RichText::new(*h).strong()));
                    }
                });
                for (i, g) in self.tabs.planned_grid.iter().enumerate() {
                    let sel = self.tabs.planned_sel.contains(&i);
                    let (rect, resp) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 4.0 * ui.spacing().item_spacing.x, 18.0), egui::Sense::click());
                    let back = if sel { ui.visuals().selection.bg_fill } else { argb(g.color_back) };
                    ui.painter().rect_filled(rect, 0.0, back);
                    let mut x = rect.left();
                    for (c, w) in g.cells.iter().zip(widths) {
                        let clip = egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(w, rect.height()));
                        let pos = if w == 25.0 { egui::pos2(x + w / 2.0, rect.center().y) } else { egui::pos2(x + 2.0, rect.center().y) };
                        let align = if w == 25.0 { egui::Align2::CENTER_CENTER } else { egui::Align2::LEFT_CENTER };
                        ui.painter().with_clip_rect(clip).text(pos, align, c, egui::FontId::proportional(12.0), argb(g.color_text));
                        x += w + ui.spacing().item_spacing.x;
                    }
                    if resp.clicked() {
                        let multi = ui.input(|i| i.modifiers.command);
                        if multi {
                            if !self.tabs.planned_sel.insert(i) {
                                self.tabs.planned_sel.remove(&i);
                            }
                        } else {
                            self.tabs.planned_sel = [i].into();
                        }
                    }
                    if resp.double_clicked() {
                        double = Some(i);
                    }
                }
            });
        });
        let sel: Vec<usize> = self.tabs.planned_sel.iter().copied().collect();
        if new {
            self.tabs.error = None;
            let order = self.tabs.planned.len() as i64 + 1;
            let apt = session.create_planned_appt(pat, order, &[])?;
            self.tabs.planned_new = Some(apt);
        }
        if let Some(i) = double {
            self.tabs.planned_open = self.tabs.planned_grid.get(i).map(|g| g.apt_num);
        }
        if up || down {
            self.tabs.error = None;
            if let Some(n) = session.chart_planned_move(pat, &self.tabs.planned, &self.tabs.planned_grid, &sel, up)? {
                self.tabs_changed(session)?;
                self.tabs_load(session)?;
                self.tabs.planned_sel = [n].into();
            }
        }
        if del {
            if sel.is_empty() {
                return Err(cd_core::Error("Please select an item first".into()));
            }
            self.tabs.ask = Some(Ask::DeletePlanned(sel.iter().filter_map(|i| self.tabs.planned_grid.get(*i)).map(|g| g.apt_num).collect()));
        }
        if pin {
            self.tabs.error = None;
            let p = self.patient.clone();
            let plan = session.chart_planned_pin(&p, &self.tabs.planned, &self.tabs.planned_grid, &sel)?;
            if plan.questions.is_empty() {
                self.tabs.planned_pin = Some(plan.apt_nums);
            } else {
                self.tabs.ask = Some(Ask::Pin(plan.questions, plan.apt_nums));
            }
        }
        if show_changed {
            let keep: Vec<i64> = sel.iter().filter_map(|i| self.tabs.planned_grid.get(*i)).map(|g| g.apt_num).collect();
            self.tabs.show_completed = show_completed;
            self.tabs.planned_grid = session.chart_planned_grid(pat, &self.tabs.planned, show_completed)?;
            self.tabs.planned_sel = self.tabs.planned_grid.iter().enumerate().filter(|(_, g)| keep.contains(&g.apt_num)).map(|(i, _)| i).collect();
        }
        if done_changed {
            if done && !self.tabs.planned.is_empty() {
                self.tabs.ask = Some(Ask::DoneDeleteAll);
            } else {
                session.chart_planned_done(pat, done)?;
                self.tabs_changed(session)?;
            }
        }
        Ok(())
    }

    fn tab_show(&mut self, ui: &mut egui::Ui, session: &mut Session) -> cd_core::Result<()> {
        let (mut add, mut up, mut down, mut all, mut none, mut dates) = (false, false, false, false, false, false);
        let mut clicked: Option<usize> = None;
        let mut double: Option<usize> = None;
        ui.horizontal(|ui| {
            all = ui.add(Button::new("Show All").min_size(vec2(70.0, 22.0))).clicked();
            none = ui.add(Button::new("Show None").min_size(vec2(76.0, 22.0))).clicked();
        });
        ui.horizontal(|ui| {
            ui.label("Date range:");
            ui.label(cd_core::chart_tabs::date_range_text(self.show.date_start, self.show.date_end));
            dates = ui.small_button("...").clicked();
        });
        ui.label(RichText::new("Chart Views").strong());
        egui::Frame::new().fill(Color32::WHITE).stroke(egui::Stroke::new(1.0, Color32::from_gray(180))).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("chart_views").max_height(120.0).show(ui, |ui| {
                ui.set_min_width(220.0);
                for (i, v) in self.tabs.views.iter().enumerate() {
                    let fkey = if i <= 11 { format!("F{}", i + 1) } else { String::new() };
                    let r = ui.selectable_label(self.tabs.view_sel == Some(i), format!("{fkey:<4} {}", v.description));
                    if r.clicked() {
                        clicked = Some(i);
                    }
                    if r.double_clicked() {
                        double = Some(i);
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            add = ui.add(Button::new("Add").min_size(vec2(50.0, 22.0))).clicked();
            up = ui.add(Button::new("Up").min_size(vec2(40.0, 22.0))).clicked();
            down = ui.add(Button::new("Down").min_size(vec2(46.0, 22.0))).clicked();
        });
        if all || none {
            let v = all;
            let s = &mut self.show;
            for b in [&mut s.tp, &mut s.completed, &mut s.existing, &mut s.referred, &mut s.conditions, &mut s.appointments, &mut s.commlog, &mut s.family, &mut s.lab_cases, &mut s.rx, &mut s.tasks, &mut s.email, &mut s.sheets, &mut s.notes] {
                *b = v;
            }
            self.refresh(session)?;
        }
        if dates {
            let f = |d: Option<chrono::NaiveDate>| d.map_or(String::new(), cd_core::format::short_date);
            self.tabs.date_edit = Some((f(self.show.date_start), f(self.show.date_end), None));
        }
        if let Some(i) = clicked {
            self.tabs.view_sel = Some(i);
            self.apply_view(session, i)?;
        }
        if let Some(i) = double {
            session.require(cd_model::EnumPermType::ChartViewsEdit)?;
            let v = self.tabs.views[i].clone();
            self.tabs.view_edit = Some(open_view_edit(session, v, false)?);
        }
        if add {
            session.require(cd_model::EnumPermType::ChartViewsEdit)?;
            let v = cd_core::chart_tabs::view_from_show(&self.show, false, false);
            self.tabs.view_edit = Some(open_view_edit(session, v, true)?);
        }
        if up || down {
            session.require(cd_model::EnumPermType::ChartViewsEdit)?;
            let Some(old) = self.tabs.view_sel else { return Err(cd_core::Error("Please select a view first.".into())) };
            let n = old as i64 + if up { -1 } else { 1 };
            if session.chart_view_swap(&mut self.tabs.views, n, old)? {
                self.tabs.views = session.chart_views()?;
                self.tabs.view_sel = Some(n as usize);
                self.apply_view(session, n as usize)?;
            }
        }
        Ok(())
    }

    /// SetChartView: the view's checkboxes, date range and columns.
    fn apply_view(&mut self, session: &mut Session, i: usize) -> cd_core::Result<()> {
        let Some(v) = self.tabs.views.get(i).cloned() else { return Ok(()) };
        let today = chrono::Local::now().date_naive();
        self.show = cd_core::chart_tabs::show_for_view(&v, today);
        self.columns = session.prog_columns_for(Some(v.chart_view_num))?;
        self.refresh(session)
    }

    fn tabs_questions(&mut self, ctx: &egui::Context, session: &mut Session) -> Outcome<()> {
        let Some(ask) = &mut self.tabs.ask else { return Ok(()) };
        let text = match ask {
            Ask::ClearAllMovements => "Clear all movements on all teeth for this patient?".to_string(),
            Ask::DeletePlanned(_) => "Delete planned appointment(s)?".to_string(),
            Ask::DoneDeleteAll => "ALL planned appointment(s) will be deleted. Continue?".to_string(),
            Ask::Pin(q, _) => q.first().cloned().unwrap_or_default(),
        };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("chart_tabs_q")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(&text);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                    answer = Some(true);
                }
                if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                    answer = Some(false);
                }
            });
        });
        let Some(yes) = answer else { return Ok(()) };
        let ask = self.tabs.ask.take().unwrap();
        if !yes {
            return Ok(());
        }
        let pat = self.patient.pat_num;
        let r: cd_core::Result<()> = (|| {
            match ask {
                Ask::ClearAllMovements => session.chart_clear_movements(pat, None)?,
                Ask::DeletePlanned(nums) => {
                    session.chart_planned_delete(&nums)?;
                    self.tabs.planned_sel.clear();
                }
                Ask::DoneDeleteAll => session.chart_planned_done(pat, true)?,
                Ask::Pin(mut q, nums) => {
                    q.remove(0);
                    if q.is_empty() {
                        self.tabs.planned_pin = Some(nums);
                    } else {
                        self.tabs.ask = Some(Ask::Pin(q, nums));
                    }
                    return Ok(());
                }
            }
            self.tabs_changed(session)
        })();
        r.map_err(|e| e.to_string())
    }

    /// FormChartView.
    fn view_edit_window(&mut self, ctx: &egui::Context, session: &mut Session) -> Outcome<()> {
        let Some(w) = &mut self.tabs.view_edit else { return Ok(()) };
        let mut close: Option<bool> = None;
        if w.confirm_delete {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("chart_view_del")).show(ctx, |ui| {
                ui.label("Delete this chart view?");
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
                    session.chart_view_delete(w.view.chart_view_num).map_err(|e| e.to_string())?;
                    close = Some(true);
                }
                Some(false) => w.confirm_delete = false,
                None => return Ok(()),
            }
        }
        if close.is_none() {
            egui::Modal::new(egui::Id::unique("chart_view_edit")).show(ctx, |ui| {
                ui.set_width(640.0);
                ui.label(RichText::new("Chart View").strong().size(15.0));
                ui.horizontal(|ui| {
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut w.desc).desired_width(220.0));
                    ui.label("Dates");
                    let names = ["All", "Today", "Yesterday", "ThisYear", "LastYear"];
                    let mut d = w.view.dates_showing.0 as usize;
                    egui::ComboBox::from_id_salt("cv_dates").selected_text(names.get(d).copied().unwrap_or("All")).show_ui(ui, |ui| {
                        for (i, n) in names.iter().enumerate() {
                            if ui.selectable_value(&mut d, i, *n).changed() {
                                w.changed = true;
                            }
                        }
                    });
                    w.view.dates_showing = ChartViewDates(d as i64);
                });
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(170.0);
                        ui.strong("Procedures");
                        let mut st = w.view.proc_statuses.0;
                        for (f, n) in [(ChartViewProcStat::TP, "Treat Plan"), (ChartViewProcStat::C, "Complete"), (ChartViewProcStat::EC, "Existing"), (ChartViewProcStat::R, "Referred"), (ChartViewProcStat::Cn, "Conditions")] {
                            let mut on = st & f.0 == f.0;
                            if ui.checkbox(&mut on, n).changed() {
                                w.changed = true;
                                st = if on { st | f.0 } else { st & !f.0 };
                            }
                        }
                        w.view.proc_statuses = ChartViewProcStat(st);
                        ui.strong("Object Types");
                        let mut o = w.view.object_types.0;
                        for (f, n) in [
                            (ChartViewObjs::Appointments, "Appointments"),
                            (ChartViewObjs::CommLog, "Comm Log"),
                            (ChartViewObjs::CommLogFamily, "Family"),
                            (ChartViewObjs::Tasks, "Tasks"),
                            (ChartViewObjs::Email, "Email"),
                            (ChartViewObjs::LabCases, "Lab Cases"),
                            (ChartViewObjs::Rx, "Rx"),
                            (ChartViewObjs::Sheets, "Sheets"),
                        ] {
                            let mut on = o & f.0 == f.0;
                            if ui.checkbox(&mut on, n).changed() {
                                w.changed = true;
                                o = if on { o | f.0 } else { o & !f.0 };
                            }
                        }
                        w.view.object_types = ChartViewObjs(o);
                        w.changed |= ui.checkbox(&mut w.view.show_proc_notes, "Proc Notes").changed();
                        w.changed |= ui.checkbox(&mut w.view.selected_teeth_only, "Selected Teeth").changed();
                        w.changed |= ui.checkbox(&mut w.view.is_audit, "Audit").changed();
                        w.changed |= ui.checkbox(&mut w.view.is_tp_charting, "TP Charting").changed();
                    });
                    ui.vertical(|ui| {
                        ui.strong("Columns showing");
                        egui::ScrollArea::vertical().id_salt("cv_fields").max_height(260.0).show(ui, |ui| {
                            ui.set_min_width(220.0);
                            for (i, f) in w.fields.iter().enumerate() {
                                let t = format!("{}  {}  {}", f.internal_name, f.description, f.column_width);
                                if ui.selectable_label(w.field_sel == Some(i), t).clicked() {
                                    w.field_sel = Some(i);
                                }
                            }
                        });
                    });
                    ui.vertical(|ui| {
                        ui.add_space(40.0);
                        if ui.button("<").clicked() {
                            match w.avail_sel {
                                None => w.error = Some("Please select an item in the list on the right first.".into()),
                                Some(i) if i < w.available.len() => {
                                    w.fields.push(w.available.remove(i));
                                    w.avail_sel = None;
                                    w.changed = true;
                                }
                                _ => {}
                            }
                        }
                        if ui.button(">").clicked() {
                            match w.field_sel {
                                None => w.error = Some("Please select an item in the grid on the left first.".into()),
                                Some(i) if i < w.fields.len() => {
                                    let f = w.fields.remove(i);
                                    w.available.push(f);
                                    w.field_sel = None;
                                    w.changed = true;
                                }
                                _ => {}
                            }
                        }
                        for (label, delta) in [("Up", -1i64), ("Down", 1)] {
                            if ui.button(label).clicked() {
                                match w.field_sel {
                                    None => w.error = Some("Please select an item in the grid first.".into()),
                                    Some(i) => {
                                        let j = i as i64 + delta;
                                        if j >= 0 && (j as usize) < w.fields.len() {
                                            w.fields.swap(i, j as usize);
                                            w.field_sel = Some(j as usize);
                                            w.changed = true;
                                        }
                                    }
                                }
                            }
                        }
                    });
                    ui.vertical(|ui| {
                        ui.strong("Available");
                        egui::ScrollArea::vertical().id_salt("cv_avail").max_height(260.0).show(ui, |ui| {
                            ui.set_min_width(140.0);
                            for (i, f) in w.available.iter().enumerate() {
                                if ui.selectable_label(w.avail_sel == Some(i), &f.internal_name).clicked() {
                                    w.avail_sel = Some(i);
                                }
                            }
                        });
                    });
                });
                if let Some(e) = &w.error {
                    ui.colored_label(super::RED, e);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked() {
                        if w.is_new {
                            close = Some(false);
                        } else {
                            w.confirm_delete = true;
                        }
                    }
                    if ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).clicked() {
                        if w.desc.trim().is_empty() {
                            w.error = Some("View description cannot be blank.".into());
                        } else if w.view.description != w.desc || w.changed {
                            w.view.description = w.desc.clone();
                            let fields = w.fields.clone();
                            let is_new = w.is_new;
                            match session.chart_view_save(&mut w.view, is_new, &fields) {
                                Ok(()) => close = Some(true),
                                Err(e) => w.error = Some(e.0),
                            }
                        } else {
                            close = Some(true);
                        }
                    }
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        close = Some(false);
                    }
                });
            });
        }
        let Some(saved) = close else { return Ok(()) };
        let w = self.tabs.view_edit.take().unwrap();
        let before = self.tabs.view_sel;
        self.tabs.views = session.chart_views().map_err(|e| e.to_string())?;
        if self.tabs.views.is_empty() {
            self.tabs.view_sel = None;
            return Ok(());
        }
        // butChartViewAdd / ChartViewsDoubleClicked: the new view (last), or the one edited, or the first.
        let last = self.tabs.views.len() - 1;
        let idx = if w.is_new {
            if saved { last } else { before.filter(|b| *b <= last).unwrap_or(0) }
        } else {
            before.filter(|b| *b <= last && self.tabs.views[*b].chart_view_num == w.view.chart_view_num).unwrap_or(0)
        };
        self.tabs.view_sel = Some(idx);
        self.apply_view(session, idx).map_err(|e| e.to_string())
    }

    /// FormChartViewDateFilter: start and end dates.
    fn date_range_window(&mut self, ctx: &egui::Context, session: &mut Session) -> Outcome<()> {
        let Some((start, end, err)) = &mut self.tabs.date_edit else { return Ok(()) };
        let mut close: Option<bool> = None;
        egui::Modal::new(egui::Id::unique("chart_dates")).show(ctx, |ui| {
            ui.label(RichText::new("Date Range").strong());
            egui::Grid::new("chart_dates_g").num_columns(2).show(ui, |ui| {
                ui.label("Start");
                ui.add(TextEdit::singleline(start).desired_width(100.0));
                ui.end_row();
                ui.label("End");
                ui.add(TextEdit::singleline(end).desired_width(100.0));
                ui.end_row();
            });
            if let Some(e) = err.as_ref() {
                ui.colored_label(super::RED, e);
            }
            ui.horizontal(|ui| {
                if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                    close = Some(true);
                }
                if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                    close = Some(false);
                }
            });
        });
        let Some(ok) = close else { return Ok(()) };
        if !ok {
            self.tabs.date_edit = None;
            return Ok(());
        }
        let parse = |t: &str| -> Result<Option<chrono::NaiveDate>, ()> {
            if t.trim().is_empty() {
                return Ok(None);
            }
            cd_core::format::parse_date_time(t).map(|d| Some(d.date())).ok_or(())
        };
        match (parse(start), parse(end)) {
            (Ok(s), Ok(e)) => {
                self.show.date_start = s;
                self.show.date_end = e;
                self.tabs.date_edit = None;
                self.refresh(session).map_err(|e| e.to_string())
            }
            _ => {
                *err = Some("Please fix data entry errors first.".into());
                Ok(())
            }
        }
    }
}

fn open_view_edit(session: &mut Session, view: ChartView, is_new: bool) -> cd_core::Result<ViewEdit> {
    let fields = session.chart_view_fields(if is_new { 0 } else { view.chart_view_num })?;
    let available = session.chart_view_available(&fields)?;
    Ok(ViewEdit { desc: if is_new { String::new() } else { view.description.clone() }, view, is_new, fields, available, field_sel: None, avail_sel: None, changed: false, confirm_delete: false, error: None })
}

impl super::Main {
    /// What the Chart's tabs asked the main window for: Edit Appointment on a new or double-clicked planned
    /// appointment, or the Appointments module with appointments on the pinboard.
    pub(super) fn chart_tabs_after(&mut self) -> Outcome<()> {
        let Some(c) = self.chart.as_mut() else { return Ok(()) };
        if let Some(req) = c.tabs.print.take() {
            self.chart_print(req)?;
        }
        let Some(c) = self.chart.as_mut() else { return Ok(()) };
        let (new, open, pin, pat) = (c.tabs.planned_new.take(), c.tabs.planned_open.take(), c.tabs.planned_pin.take(), c.patient.pat_num);
        if let Some(apt) = new {
            // AppointmentL.CreatePlannedAppt: Edit Appointment as new; its end (secondary provider, PlannedIsDone)
            // after OK, as Plan Appt's.
            let form = super::appt_edit::ApptEditForm::open_inserted_new(&mut self.session, apt).map_err(|e| e.to_string())?;
            self.pin_next_saved = false;
            self.tp_planned = Some((apt, pat));
            self.appt_edit = Some(Box::new(form));
        }
        if let Some(apt) = open {
            let form = super::appt_edit::ApptEditForm::open(&mut self.session, apt).map_err(|e| e.to_string())?;
            self.appt_edit = Some(Box::new(form));
        }
        if let Some(nums) = pin {
            self.switch_module(super::shell::Module::Appointments)?;
            for n in nums {
                self.add_to_pinboard(n)?;
            }
        }
        Ok(())
    }
}

impl super::Main {
    /// Print Progress Notes, Print Day for Hospital (completed procedures and notes of the row's date) and Print
    /// Routing Slip from the progress notes' right-click menu.
    fn chart_print(&mut self, req: PrintReq) -> Outcome<()> {
        let Some(c) = self.chart.as_ref() else { return Ok(()) };
        let pat = c.patient.clone();
        let columns = c.columns.clone();
        match req {
            PrintReq::Routing(i) => {
                let Some(r) = c.rows.get(i) else { return Err("Please select an appointment first.".into()) };
                if r.apt_num == 0 || !c.picked.is_empty() && c.picked.len() > 1 {
                    return Err("Routing slips can only be printed for single appointments.".into());
                }
                let apt = r.apt_num;
                let def = self.session.routing_slip_menu_def().map_err(|e| e.to_string())?;
                super::sheets_fill::print_routing_slips(&mut self.session, &[apt], def)
            }
            PrintReq::Notes | PrintReq::Day(_) => {
                let (show, title, log) = match req {
                    PrintReq::Day(i) => {
                        let Some(r) = c.rows.get(i) else { return Err("Please select at least one item first.".into()) };
                        (cd_core::chart_tabs::day_print_show(r.proc_date.date()), "Day report for hospital", "Day report for hospital printed")
                    }
                    _ => (c.show.clone(), "Progress notes", "Progress notes printed"),
                };
                // The rows as FillProgNotes gives them with these settings.
                let all = self.session.prog_notes(pat.pat_num, &show.filters()).map_err(|e| e.to_string())?;
                let rows: Vec<cd_core::prog_notes::ProgRow> = all.into_iter().filter(|r| show.keeps(r, pat.pat_num)).collect();
                if matches!(req, PrintReq::Day(_)) && rows.is_empty() {
                    return Err("No completed procedures or notes to print".into());
                }
                let doc = self.session.prog_notes_print_doc(&pat, &columns, &rows, &show, matches!(req, PrintReq::Day(_))).map_err(|e| e.0)?;
                super::printing::check()?;
                let target = self.session.print_target(0, &super::printing::installed()).map_err(|e| e.0)?;
                let s = &mut self.session;
                let mut write_log = || s.print_log(pat.pat_num, log).map_err(|e| e.0);
                super::printing::print(&doc, title, 1, &target, super::printing::Paper::default(), &mut write_log).map(|_| ())
            }
        }
    }
}
