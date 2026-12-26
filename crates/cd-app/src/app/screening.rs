//! Tools > Public Health Screening: the screening groups (FormScreenGroups), a group (FormScreenGroupEdit) with its
//! screenings and patients, and a screening (FormScreenEdit), or with ScreeningsUseSheets the screening sheets in the
//! fill window, whose charts chart sealants for the patient.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::screening::{cycle, ChartOrig, ChartTypes, GroupEdit, ScreenEdit, SCREEN_CHECKS};
use cd_core::sheets_fill::Filled;
use cd_model::*;
use chrono::NaiveDate;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[cfg(test)]
#[path = "screening_test.rs"]
mod screening_test;

/// The open windows and what the group window is waiting on.
#[derive(Default)]
pub(super) struct State {
    pub(super) list: Option<ListWin>,
    pub(super) edit: Option<GroupWin>,
    pub(super) screen: Option<ScreenEdit>,
    pub(super) flow: Flow,
    /// A message box over the windows.
    pub(super) message: Option<String>,
    pub(super) ask: Option<Ask>,
}

/// FormScreenGroups.
pub(super) struct ListWin {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) day: NaiveDate,
    pub(super) groups: Vec<ScreenGroup>,
    pub(super) sel: Option<usize>,
}

/// FormScreenGroupEdit.
pub(super) struct GroupWin {
    pub(super) e: GroupEdit,
    pub(super) sel: Option<usize>,
    pub(super) pat_sel: Option<usize>,
}

/// What the group window waits on: a screening window or the fill window in one of its loops, the patient window,
/// or Select Patient.
#[derive(Default)]
pub(super) enum Flow {
    #[default]
    None,
    /// AddAnonymousScreens: a screening window after another until one is cancelled.
    AnonScreens,
    /// StartScreensForPats: the patient being screened, and the row selected when it started.
    PatScreens { i: usize, sel: Option<usize> },
    /// ViewScreenForPat.
    ViewScreen,
    /// AddAnonymousScreensForSheets: the sheet open and the screening it makes.
    AnonSheets { screen: Screen },
    /// StartScreensForPatsWithSheets.
    PatSheets { i: usize, sel: Option<usize>, screen: Screen, orig: ChartOrig, prov: i64 },
    /// ViewScreenForPatWithSheets: the screening's row, the sheet as loaded and its charts' values.
    ViewSheet { row: usize, loaded: Box<Filled>, orig: ChartOrig, prov: i64 },
    /// The patient window from the patient list.
    PatEdit { pat: i64 },
    /// Select Patient for Add Pat.
    PickPat,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ask {
    DeleteGroup,
    DeleteScreen,
}

fn btn(ui: &mut egui::Ui, label: &str, w: f32) -> bool {
    ui.add(Button::new(label).min_size(vec2(w, 26.0))).clicked()
}

fn list_refresh(w: &mut ListWin, s: &mut cd_core::Session) -> Result<(), String> {
    let d = |t: &str| if t.trim().is_empty() { Some(cd_model::table::MIN_DATE) } else { cd_core::format::parse_short_date(t) };
    let (Some(from), Some(to)) = (d(&w.from), d(&w.to)) else { return Err("Date invalid".into()) };
    w.groups = s.screen_groups(from, to).map_err(|e| e.0)?;
    w.sel = None;
    Ok(())
}

impl Main {
    /// Tools > Public Health Screening (menuItemScreening_Click).
    pub(super) fn screening_open(&mut self) {
        let today = self.session.today();
        let t = cd_core::format::short_date(today);
        let mut w = ListWin { from: t.clone(), to: t, day: today, groups: vec![], sel: None };
        match list_refresh(&mut w, &mut self.session) {
            Ok(()) => self.screening = State { list: Some(w), ..Default::default() },
            Err(m) => self.info = Some(m),
        }
    }

    /// The patient picked in Select Patient for Add Pat.
    pub(super) fn screening_pat_picked(&mut self, pat_num: i64) -> Outcome<()> {
        self.screening.flow = Flow::None;
        let Some(g) = &mut self.screening.edit else { return Ok(()) };
        if let Err((m, sel)) = self.session.screen_group_add_pat(&mut g.e, pat_num) {
            if sel.is_some() {
                g.pat_sel = sel;
            }
            self.screening.message = Some(m);
        }
        Ok(())
    }

    pub(super) fn screening_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.screening.list.is_none() && self.screening.edit.is_none() {
            return Ok(());
        }
        self.screening_waits()?;
        if let Some(m) = self.screening.message.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("scr_msg")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                ok = ui.button("OK").clicked();
            });
            if ok {
                self.screening.message = None;
                // The loops go on once their message is closed.
                self.screening_continue()?;
            }
            return Ok(());
        }
        if let Some(a) = self.screening.ask {
            let text = match a {
                Ask::DeleteGroup => "Are you sure you want to delete this screening group? All screenings in this group will be deleted.",
                Ask::DeleteScreen => "Are you sure you want to delete this screening?",
            };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("scr_ask")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(text);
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
                self.screening.ask = None;
                if yes {
                    match a {
                        Ask::DeleteGroup => self.screening_delete_group()?,
                        Ask::DeleteScreen => self.screening_delete_screen()?,
                    }
                }
            }
            return Ok(());
        }
        // The fill window, the patient window and Select Patient go over these windows while a flow waits on them;
        // each window stays in view, disabled, under the one opened from it.
        let waiting = matches!(self.screening.flow, Flow::AnonSheets { .. } | Flow::PatSheets { .. } | Flow::ViewSheet { .. } | Flow::PatEdit { .. } | Flow::PickPat);
        let has_edit = self.screening.edit.is_some();
        let has_screen = self.screening.screen.is_some();
        self.screening_list_window(ctx, waiting || has_edit)?;
        if has_edit {
            self.screening_group_window(ctx, waiting || has_screen)?;
        }
        if has_screen && !waiting {
            self.screening_screen_window(ctx)?;
        }
        Ok(())
    }

    /// FormScreenGroups.
    fn screening_list_window(&mut self, ctx: &egui::Context, disabled: bool) -> Outcome<()> {
        let s = &mut self.session;
        let Some(w) = &mut self.screening.list else { return Ok(()) };
        let mut open = true;
        let (mut refresh, mut add, mut delete, mut close) = (false, false, false, false);
        let mut day_move: Option<i64> = None;
        let mut dbl = None;
        egui::Window::new("Screening Groups").id(egui::Id::unique("scr_groups")).default_size([420.0, 520.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
            if disabled {
                ui.disable();
            }
            ui.horizontal(|ui| {
                ui.label("From");
                ui.add(TextEdit::singleline(&mut w.from).desired_width(90.0));
                ui.label("To");
                ui.add(TextEdit::singleline(&mut w.to).desired_width(90.0));
                refresh = btn(ui, "Refresh", 70.0);
            });
            ui.horizontal(|ui| {
                if btn(ui, "<", 30.0) {
                    day_move = Some(-1);
                }
                if btn(ui, "Today", 60.0) {
                    day_move = Some(0);
                }
                if btn(ui, ">", 30.0) {
                    day_move = Some(1);
                }
            });
            let mut g = Grid::new("", &[("Date", 70.0), ("Description", 140.0)]);
            for x in &w.groups {
                g.add(cells([cd_core::format::short_date_raw(x.sg_date), x.description.clone()]));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 360.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "scr_groups_grid", &g, w.sel);
            if let Some(i) = r.clicked {
                w.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                w.sel = Some(i);
                dbl = Some(i);
            }
            ui.horizontal(|ui| {
                add = btn(ui, "Add", 70.0);
                delete = btn(ui, "Delete", 70.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = btn(ui, "Close", 70.0);
                });
            });
        });
        if disabled {
            return Ok(());
        }
        if !open || close {
            self.screening = State::default();
            return Ok(());
        }
        if let Some(m) = day_move {
            // butToday/butLeft/butRight: the boxes only; Refresh reads them.
            w.day = if m == 0 { s.today() } else { w.day + chrono::Duration::days(m) };
            w.from = cd_core::format::short_date(w.day);
            w.to = w.from.clone();
        }
        if refresh {
            if let Err(m) = list_refresh(w, s) {
                self.screening.message = Some(m);
            }
            return Ok(());
        }
        if delete {
            let Some(i) = w.sel else {
                self.screening.message = Some("Please select one item first.".into());
                return Ok(());
            };
            let num = w.groups[i].screen_group_num;
            match s.screen_group_delete_from_list(num) {
                Ok(()) => list_refresh(w, s)?,
                Err(e) => self.screening.message = Some(e.0),
            }
            return Ok(());
        }
        if add {
            let g = s.screen_group_new(&w.groups);
            let e = s.screen_group_open(g, true).map_err(|e| e.0)?;
            self.screening_group_opened(e);
            return Ok(());
        }
        if let Some(i) = dbl {
            let g = w.groups[i].clone();
            let e = s.screen_group_open(g, false).map_err(|e| e.0)?;
            self.screening_group_opened(e);
        }
        Ok(())
    }

    fn screening_group_opened(&mut self, e: GroupEdit) {
        let removed = e.grid.removed.clone();
        self.screening.edit = Some(GroupWin { e, sel: None, pat_sel: None });
        if let Some(m) = removed {
            self.screening.message = Some(m);
        }
    }

    /// The group window closed: the list again.
    fn screening_group_closed(&mut self) -> Outcome<()> {
        self.screening.edit = None;
        self.screening.flow = Flow::None;
        if let Some(w) = &mut self.screening.list {
            list_refresh(w, &mut self.session)?;
        }
        Ok(())
    }

    fn screening_refresh(&mut self) -> Outcome<()> {
        let Some(g) = &mut self.screening.edit else { return Ok(()) };
        self.session.screen_group_refresh(&mut g.e).map_err(|e| e.0)?;
        if let Some(m) = g.e.grid.removed.take() {
            self.screening.message = Some(m);
        }
        Ok(())
    }

    /// FormScreenGroupEdit.
    fn screening_group_window(&mut self, ctx: &egui::Context, disabled: bool) -> Outcome<()> {
        let Some(g) = &mut self.screening.edit else { return Ok(()) };
        let mut open = true;
        let mut act: Option<&str> = None;
        let mut dbl = None;
        let mut pat_dbl = None;
        let mut perm: Option<PatScreenPerm> = None;
        let e = &mut g.e;
        egui::Window::new("Edit Screening Group").id(egui::Id::unique("scr_group_edit")).default_size([1000.0, 640.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
            if disabled {
                ui.disable();
            }
            egui::Grid::new("scr_group_boxes").num_columns(4).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                ui.label("Date");
                ui.add(TextEdit::singleline(&mut e.date).desired_width(90.0));
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut e.description).desired_width(260.0));
                ui.end_row();
                ui.label("Prov Name");
                if ui.add(TextEdit::singleline(&mut e.prov_name).desired_width(160.0)).changed() {
                    // textProvName_KeyUp: typing a name clears the provider.
                    e.prov = None;
                }
                ui.label("Provider");
                let shown = e.prov.map_or(String::new(), |i| e.lists.provs[i].abbr.clone());
                ComboBox::from_id_salt("scr_prov").selected_text(shown).width(160.0).show_ui(ui, |ui| {
                    if ui.selectable_label(e.prov.is_none(), "").clicked() {
                        e.prov = None;
                    }
                    for (i, p) in e.lists.provs.iter().enumerate() {
                        if ui.selectable_label(e.prov == Some(i), &p.abbr).clicked() {
                            e.prov = Some(i);
                            e.prov_name = format!("{}, {}", p.l_name, p.f_name);
                        }
                    }
                });
                ui.end_row();
                ui.label("County");
                let shown = e.county.map_or(String::new(), |i| e.lists.counties[i].clone());
                ComboBox::from_id_salt("scr_county").selected_text(shown).width(160.0).show_ui(ui, |ui| {
                    if ui.selectable_label(e.county.is_none(), "").clicked() {
                        e.county = None;
                    }
                    for (i, c) in e.lists.counties.iter().enumerate() {
                        if ui.selectable_label(e.county == Some(i), c).clicked() {
                            e.county = Some(i);
                        }
                    }
                });
                ui.label("Grade School");
                let shown = e.school.map_or(e.school_text.clone(), |i| e.lists.schools[i].clone());
                ComboBox::from_id_salt("scr_school").selected_text(shown).width(160.0).show_ui(ui, |ui| {
                    if ui.selectable_label(e.school.is_none() && e.school_text.is_empty(), "").clicked() {
                        e.school = None;
                        e.school_text.clear();
                    }
                    for (i, c) in e.lists.schools.iter().enumerate() {
                        if ui.selectable_label(e.school == Some(i), c).clicked() {
                            e.school = Some(i);
                            e.school_text.clear();
                        }
                    }
                });
                ui.end_row();
                ui.label("Place of Service");
                ComboBox::from_id_salt("scr_place").selected_text(PlaceOfService(e.place as i64).name()).width(160.0).show_ui(ui, |ui| {
                    for i in 0..15 {
                        ui.selectable_value(&mut e.place, i, PlaceOfService(i as i64).name());
                    }
                });
                if e.lists.use_sheets {
                    ui.label("Sheet");
                    let shown = if e.sheet == 0 { "Default".to_string() } else { e.lists.sheet_defs[e.sheet - 1].sheet.def.description.clone() };
                    ComboBox::from_id_salt("scr_sheet").selected_text(shown).width(160.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.sheet, 0, "Default");
                        for (i, d) in e.lists.sheet_defs.iter().enumerate() {
                            ui.selectable_value(&mut e.sheet, i + 1, &d.sheet.def.description);
                        }
                    });
                }
                ui.end_row();
            });
            ui.add_space(6.0);
            let mut grid = Grid::new(&format!("Screenings - {}", e.grid.screens.len()), &e.grid.columns);
            for r in &e.grid.rows {
                grid.add(cells(r.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 250.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "scr_screens", &grid, g.sel);
            if let Some(i) = r.clicked {
                g.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                g.sel = Some(i);
                dbl = Some(i);
            }
            ui.horizontal(|ui| {
                if btn(ui, "Add Anonymous", 110.0) {
                    act = Some("anon");
                }
            });
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                let mut pg = Grid::new(&format!("Patients for Screening - {}", e.pats.len()), &[("Patient", 200.0), ("Permission", 100.0), ("Screened", 90.0)]);
                for r in &e.pat_rows {
                    pg.add(cells(r.clone()));
                }
                let (rect, _) = ui.allocate_exact_size(vec2(440.0, 200.0), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let r = widgets::grid(&mut child, "scr_pats", &pg, g.pat_sel);
                if let Some(i) = r.clicked {
                    g.pat_sel = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    g.pat_sel = Some(i);
                    pat_dbl = Some(i);
                }
                ui.vertical(|ui| {
                    if btn(ui, "Add Pat", 110.0) {
                        act = Some("addpat");
                    }
                    if btn(ui, "Remove Pat", 110.0) {
                        act = Some("removepat");
                    }
                    // patContextMenu: the selected patient's permission.
                    ui.add_enabled_ui(g.pat_sel.is_some(), |ui| {
                        ui.menu_button("Permission", |ui| {
                            for k in 0..7 {
                                if ui.button(PatScreenPerm(k).name()).clicked() {
                                    perm = Some(PatScreenPerm(k));
                                    ui.close();
                                }
                            }
                        });
                    });
                    if btn(ui, "Start Screens", 110.0) {
                        act = Some("start");
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if btn(ui, "Delete", 80.0) {
                    act = Some("delete");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if btn(ui, "Cancel", 80.0) {
                        act = Some("cancel");
                    }
                    if ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                        act = Some("save");
                    }
                });
            });
        });
        if disabled {
            return Ok(());
        }
        if let Some(p) = perm {
            if let Some(i) = g.pat_sel {
                g.e.pats[i].pat_screen_perm = p;
                g.e.pat_rows = self.session.screen_pats_rows(&g.e.pats, &g.e.grid.screens).map_err(|e| e.0)?;
            }
        }
        if !open || act == Some("cancel") {
            // FormClosing: a new group cancelled is deleted with its screenings.
            if g.e.is_new {
                self.session.screen_group_delete(g.e.group.screen_group_num).map_err(|e| e.0)?;
            }
            return self.screening_group_closed();
        }
        if let Some(i) = dbl {
            return self.screening_view(i);
        }
        if let Some(i) = pat_dbl {
            // gridScreenPats_CellDoubleClick: the patient window (PatientEdit permission).
            if !self.session.has_permission(EnumPermType::PatientEdit).map_err(|e| e.0)? {
                self.screening.message = Some("Not authorized for\r\nEdit Patient Information".into());
                return Ok(());
            }
            let pat = g.e.pats[i].pat_num;
            self.patient_add.saved_pat = None;
            self.patient_edit_existing(pat, false)?;
            self.screening.flow = Flow::PatEdit { pat };
            return Ok(());
        }
        match act {
            Some("anon") => self.screening_add_anonymous(),
            Some("addpat") => {
                self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
                self.pick_for = Some(super::shell::PickFor::ScreenPat);
                self.screening.flow = Flow::PickPat;
                Ok(())
            }
            Some("removepat") => {
                let Some(i) = g.pat_sel else {
                    self.screening.message = Some("Please select a patient to remove first.".into());
                    return Ok(());
                };
                g.e.pats.remove(i);
                g.pat_sel = None;
                g.e.pat_rows = self.session.screen_pats_rows(&g.e.pats, &g.e.grid.screens).map_err(|e| e.0)?;
                Ok(())
            }
            Some("start") => {
                if g.e.pats.is_empty() {
                    self.screening.message = Some("No patients to screen.".into());
                    return Ok(());
                }
                let sel = g.pat_sel;
                if g.e.lists.use_sheets {
                    self.screening_pat_sheets_from(sel.unwrap_or(0), sel)
                } else {
                    self.screening_pat_screens_from(sel.unwrap_or(0), sel)
                }
            }
            Some("delete") => {
                self.screening.ask = Some(Ask::DeleteGroup);
                Ok(())
            }
            Some("save") => {
                match self.session.screen_group_save(&mut g.e) {
                    Ok(()) => return self.screening_group_closed(),
                    Err(e) => self.screening.message = Some(e.0),
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn screening_delete_group(&mut self) -> Outcome<()> {
        let Some(g) = &self.screening.edit else { return Ok(()) };
        self.session.screen_group_delete(g.e.group.screen_group_num).map_err(|e| e.0)?;
        self.screening_group_closed()
    }

    /// The next patient a Start Screens loop screens from row `i` on: permission Allowed and no screening yet. None
    /// once the loop is back where it started.
    fn screening_next_pat(&self, mut i: usize, sel: Option<usize>) -> Option<usize> {
        let g = self.screening.edit.as_ref()?;
        let n = g.e.pats.len();
        if n == 0 {
            return None;
        }
        loop {
            let sp = &g.e.pats[i];
            if sp.pat_screen_perm == PatScreenPerm::Allowed && !g.e.grid.screens.iter().any(|s| s.screen_pat_num == sp.screen_pat_num) {
                return Some(i);
            }
            i = (i + 1) % n;
            if sel == Some(i) || (sel.is_none() && i == 0) {
                return None;
            }
        }
    }

    /// After a screening in a loop: the next row, or None when the loop is back where it started.
    fn screening_after(&self, i: usize, sel: Option<usize>) -> Option<usize> {
        let n = self.screening.edit.as_ref().map_or(0, |g| g.e.pats.len());
        if n == 0 {
            return None;
        }
        let j = (i + 1) % n;
        if sel == Some(j) || (sel.is_none() && j == 0) {
            return None;
        }
        Some(j)
    }

    /// FillScreenPats when a loop ends.
    fn screening_loop_done(&mut self) -> Outcome<()> {
        self.screening.flow = Flow::None;
        let Some(g) = &mut self.screening.edit else { return Ok(()) };
        g.e.pat_rows = self.session.screen_pats_rows(&g.e.pats, &g.e.grid.screens).map_err(|e| e.0)?;
        Ok(())
    }

    /// StartScreensForPats from row `i`: the screening window for the next patient.
    fn screening_pat_screens_from(&mut self, i: usize, sel: Option<usize>) -> Outcome<()> {
        let Some(i) = self.screening_next_pat(i, sel) else { return self.screening_loop_done() };
        let g = self.screening.edit.as_ref().unwrap();
        let sp = g.e.pats[i].clone();
        let screen = self.session.screen_for_pat_new(&g.e, &sp).map_err(|e| e.0)?;
        let w = self.session.screen_edit_open(screen, true, Some(sp)).map_err(|e| e.0)?;
        self.screening.screen = Some(w);
        self.screening.flow = Flow::PatScreens { i, sel };
        Ok(())
    }

    /// Add Anonymous (butAddAnonymous_Click).
    fn screening_add_anonymous(&mut self) -> Outcome<()> {
        let g = self.screening.edit.as_ref().unwrap();
        if g.e.lists.use_sheets {
            // AddAnonymousScreensForSheets: the first custom screening sheet or the internal one.
            let def = self.session.screening_sheet_default().map_err(|e| e.0)?;
            let num = g.e.group.screen_group_num;
            let mut f = self.session.screening_sheet_create(&def, num, 0, None).map_err(|e| e.0)?;
            let order = g.e.grid.screens.last().map_or(1, |s| s.screen_group_order + 1);
            let screen = Screen { screen_group_num: num, screen_group_order: order, ..Default::default() };
            anonymous_unknowns(&mut f);
            self.screening_open_fill(f);
            self.screening.flow = Flow::AnonSheets { screen };
            return Ok(());
        }
        let screen = cd_core::Session::screen_anonymous_new(&g.e);
        let w = self.session.screen_edit_open(screen, true, None).map_err(|e| e.0)?;
        self.screening.screen = Some(w);
        self.screening.flow = Flow::AnonScreens;
        Ok(())
    }

    fn screening_open_fill(&mut self, f: Filled) {
        self.sheets_fill.last_ok = None;
        self.sheets_fill_show_new(f);
    }

    /// StartScreensForPatsWithSheets from row `i`: the sheet for the next patient in the fill window.
    fn screening_pat_sheets_from(&mut self, i: usize, sel: Option<usize>) -> Outcome<()> {
        let Some(i) = self.screening_next_pat(i, sel) else { return self.screening_loop_done() };
        let g = self.screening.edit.as_ref().unwrap();
        let def = self.session.screen_group_sheet(&g.e).map_err(|e| e.0)?;
        let sp = g.e.pats[i].clone();
        let prov = cd_core::Session::screen_group_prov(&g.e);
        let num = g.e.group.screen_group_num;
        let f = self.session.screening_sheet_create(&def, num, sp.pat_num, Some(prov)).map_err(|e| e.0)?;
        let order = g.e.grid.screens.last().map_or(1, |s| s.screen_group_order + 1);
        let screen = Screen { screen_pat_num: sp.screen_pat_num, screen_group_num: num, screen_group_order: order, ..Default::default() };
        let orig = ChartOrig::of_new(&f.fields);
        self.screening_open_fill(f);
        self.screening.flow = Flow::PatSheets { i, sel, screen, orig, prov };
        Ok(())
    }

    /// gridMain_CellDoubleClick: the screening's window or its sheet.
    fn screening_view(&mut self, row: usize) -> Outcome<()> {
        let g = self.screening.edit.as_ref().unwrap();
        let screen = g.e.grid.screens[row].clone();
        if g.e.lists.use_sheets {
            let prov = cd_core::Session::screen_group_prov(&g.e);
            let Some(f) = self.session.sheet_open(screen.sheet_num).map_err(|e| e.0)? else {
                self.screening.message = Some("Sheet no longer exists.  It may have been deleted from the Chart Module.".into());
                return Ok(());
            };
            let orig = ChartOrig::of_saved(&f.fields);
            self.screening_open_fill(f.clone());
            self.screening.flow = Flow::ViewSheet { row, loaded: Box::new(f), orig, prov };
            return Ok(());
        }
        let sp = g.e.pats.iter().find(|p| p.screen_pat_num == screen.screen_pat_num).cloned();
        let w = self.session.screen_edit_open(screen, false, sp).map_err(|e| e.0)?;
        self.screening.screen = Some(w);
        self.screening.flow = Flow::ViewScreen;
        Ok(())
    }

    /// Each frame: a flow whose fill window, patient window or Select Patient closed goes on.
    fn screening_waits(&mut self) -> Outcome<()> {
        match &self.screening.flow {
            Flow::AnonSheets { .. } | Flow::PatSheets { .. } | Flow::ViewSheet { .. } if self.sheets_fill.fill.is_none() => {
                let result = self.sheets_fill.last_ok.take();
                self.sheets_fill.closed_ok = false;
                self.screening_fill_closed(result)
            }
            Flow::PatEdit { pat } if self.patient_add.edit.is_none() => {
                let pat = *pat;
                self.screening.flow = Flow::None;
                if self.patient_add.saved_pat.take() == Some(pat) {
                    if let Some(g) = &mut self.screening.edit {
                        self.session.screen_group_pat_edited(&mut g.e, pat).map_err(|e| e.0)?;
                    }
                }
                Ok(())
            }
            Flow::PickPat if self.find.is_none() => {
                self.screening.flow = Flow::None;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The fill window closed: Some(Some(sheet)) saved with OK, Some(None) deleted, None cancelled.
    fn screening_fill_closed(&mut self, result: Option<Option<Filled>>) -> Outcome<()> {
        let flow = std::mem::take(&mut self.screening.flow);
        match flow {
            Flow::AnonSheets { mut screen } => {
                let Some(Some(f)) = result else { return self.screening_refresh() };
                screen.screen_num = 0;
                let made = self.session.screen_from_sheet(&f, Some(screen.clone())).map_err(|e| e.0)?;
                if let Some(m) = made {
                    screen = m;
                }
                screen.screen_group_order += 1;
                self.screening_refresh()?;
                // The next one keeps the values just entered, sex and race back to Unknown, as a new sheet.
                let mut next = f;
                next.is_new = true;
                next.sheet.sheet_num = 0;
                for x in next.fields.iter_mut() {
                    x.sheet_num = 0;
                }
                anonymous_unknowns(&mut next);
                self.screening_open_fill(next);
                self.screening.flow = Flow::AnonSheets { screen };
                Ok(())
            }
            Flow::PatSheets { i, sel, screen, orig, prov } => {
                let Some(res) = result else { return self.screening_loop_done() };
                if let Some(f) = res {
                    self.session.screen_from_sheet(&f, Some(screen)).map_err(|e| e.0)?;
                    if self.session.screen_code_num("D1351").map_err(|e| e.0)? == 0 {
                        self.screening_refresh()?;
                        self.screening_loop_done()?;
                        self.screening.message = Some("The required sealant code is not present in the database.  The screening chart will not be processed.".into());
                        return Ok(());
                    }
                    self.session.screen_chart_process(&f.sheet, &f.fields, ChartTypes { tp: true, c: true }, prov, &orig).map_err(|e| e.0)?;
                }
                self.screening_refresh()?;
                match self.screening_after(i, sel) {
                    Some(j) => self.screening_pat_sheets_from(j, sel),
                    None => self.screening_loop_done(),
                }
            }
            Flow::ViewSheet { row, loaded, orig, prov } => {
                let screen = self.screening.edit.as_ref().and_then(|g| g.e.grid.screens.get(row).cloned());
                match result {
                    Some(Some(f)) => {
                        if self.session.screen_code_num("D1351").map_err(|e| e.0)? == 0 {
                            self.screening.message = Some("The required sealant code is not present in the database.  The screening chart will not be processed.".into());
                        } else {
                            self.session.screen_chart_process(&f.sheet, &f.fields, ChartTypes { tp: true, c: true }, prov, &orig).map_err(|e| e.0)?;
                            self.session.screen_from_sheet(&f, screen).map_err(|e| e.0)?;
                        }
                    }
                    Some(None) => {}
                    // Cancel: the screening is read again from the sheet as it was.
                    None => {
                        self.session.screen_from_sheet(&loaded, screen).map_err(|e| e.0)?;
                    }
                }
                self.screening_refresh()?;
                self.screening_loop_done()
            }
            other => {
                self.screening.flow = other;
                Ok(())
            }
        }
    }

    /// A loop paused for a message goes on (none do in 24.3: its messages end the loops).
    fn screening_continue(&mut self) -> Outcome<()> {
        Ok(())
    }

    /// FormScreenEdit.
    fn screening_screen_window(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(e) = &mut self.screening.screen else { return Ok(()) };
        let mut open = true;
        let mut act: Option<&str> = None;
        egui::Window::new("Edit Screening").id(egui::Id::unique("scr_screen_edit")).default_size([620.0, 560.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("scr_screen_boxes").num_columns(2).spacing(vec2(8.0, 5.0)).show(ui, |ui| {
                ui.label("Order");
                ui.add(TextEdit::singleline(&mut e.order).desired_width(60.0));
                ui.end_row();
                ui.label("Name");
                let mut n = e.name.clone();
                ui.add_enabled(false, TextEdit::singleline(&mut n).desired_width(220.0));
                ui.end_row();
                ui.label("Gender");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut e.gender, PatientGender::Unknown, "Unknown");
                    ui.radio_value(&mut e.gender, PatientGender::Male, "Male");
                    ui.radio_value(&mut e.gender, PatientGender::Female, "Female");
                });
                ui.end_row();
                ui.label("Race/Ethnicity");
                egui::ScrollArea::vertical().id_salt("scr_race").max_height(110.0).show(ui, |ui| {
                    for k in 0..11 {
                        ui.selectable_value(&mut e.race, PatientRaceOld(k), PatientRaceOld(k).name());
                    }
                });
                ui.end_row();
                ui.label("Grade Level");
                ComboBox::from_id_salt("scr_grade").selected_text(PatientGrade(e.grade).name()).width(140.0).show_ui(ui, |ui| {
                    for k in 0..17 {
                        ui.selectable_value(&mut e.grade, k, PatientGrade(k).name());
                    }
                });
                ui.end_row();
                ui.label("Age");
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut e.age).desired_width(40.0));
                    // updownAgeArrows_MouseDown.
                    if ui.small_button("+").clicked() {
                        if let Ok(v) = if e.age.is_empty() { Ok(0) } else { e.age.trim().parse::<i32>() } {
                            e.age = (v + 1).to_string();
                        }
                    }
                    if ui.small_button("-").clicked() && !e.age.is_empty() {
                        if e.age == "1" {
                            e.age.clear();
                        } else if let Ok(v) = e.age.trim().parse::<i32>() {
                            e.age = (v - 1).to_string();
                        }
                    }
                });
                ui.end_row();
                ui.label("Birthdate");
                ui.add(TextEdit::singleline(&mut e.birthdate).desired_width(90.0));
                ui.end_row();
                ui.label("Urgency");
                ui.horizontal(|ui| {
                    for k in 0..4 {
                        ui.selectable_value(&mut e.urgency, TreatmentUrgency(k), TreatmentUrgency(k).name());
                    }
                });
                ui.end_row();
            });
            if !e.medical {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (k, cap) in SCREEN_CHECKS.iter().enumerate() {
                        // Three states: checked Yes, unchecked No, indeterminate Unknown.
                        let mut on = e.checks[k] == YN::Yes;
                        let unknown = e.checks[k] != YN::Yes && e.checks[k] != YN::No;
                        if ui.add(egui::Checkbox::new(&mut on, *cap).indeterminate(unknown)).clicked() {
                            e.checks[k] = cycle(e.checks[k]);
                        }
                    }
                });
            }
            ui.label("Comments");
            ui.add(TextEdit::multiline(&mut e.comments).desired_width(480.0).desired_rows(3));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if btn(ui, "Delete", 80.0) {
                    act = Some("delete");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if btn(ui, "Cancel", 80.0) {
                        act = Some("cancel");
                    }
                    if ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked() {
                        act = Some("save");
                    }
                });
            });
        });
        if !open || act == Some("cancel") {
            return self.screening_screen_closed(false);
        }
        match act {
            Some("delete") => {
                if e.is_new {
                    // butDelete_Click for a new screening: the patient's permission back to Unknown and the window
                    // closes as cancelled. (24.3 also deletes the screening it copied its values from; nothing is
                    // deleted here.)
                    self.screening_unknown_perm();
                    return self.screening_screen_closed(false);
                }
                self.screening.ask = Some(Ask::DeleteScreen);
                Ok(())
            }
            Some("save") => {
                let group = self.screening.edit.as_ref().map_or(0, |g| g.e.group.screen_group_num);
                match self.session.screen_edit_save(e, group) {
                    Ok(()) => self.screening_screen_closed(true),
                    Err(m) => {
                        self.screening.message = Some(m.0);
                        Ok(())
                    }
                }
            }
            _ => Ok(()),
        }
    }

    /// ScreenPatCur.PatScreenPerm=Unknown for the screening window's patient.
    fn screening_unknown_perm(&mut self) {
        let Some(sp) = self.screening.screen.as_ref().and_then(|w| w.pat.clone()) else { return };
        if let Some(g) = &mut self.screening.edit {
            if let Some(p) = g.e.pats.iter_mut().find(|p| p.screen_pat_num == sp.screen_pat_num) {
                p.pat_screen_perm = PatScreenPerm::Unknown;
            }
        }
    }

    fn screening_delete_screen(&mut self) -> Outcome<()> {
        let Some(w) = &self.screening.screen else { return Ok(()) };
        let num = w.screen.screen_num;
        self.screening_unknown_perm();
        self.session.screen_delete(num).map_err(|e| e.0)?;
        self.screening_screen_closed(false)
    }

    /// The screening window closed (`ok` saved): the loop it belongs to goes on or ends.
    fn screening_screen_closed(&mut self, ok: bool) -> Outcome<()> {
        self.screening.screen = None;
        let flow = std::mem::take(&mut self.screening.flow);
        match flow {
            Flow::AnonScreens => {
                if !ok {
                    return Ok(());
                }
                self.screening_refresh()?;
                self.screening_add_anonymous()
            }
            Flow::PatScreens { i, sel } => {
                if !ok {
                    return self.screening_loop_done();
                }
                self.screening_refresh()?;
                match self.screening_after(i, sel) {
                    Some(j) => self.screening_pat_screens_from(j, sel),
                    None => self.screening_loop_done(),
                }
            }
            Flow::ViewScreen => {
                self.screening_refresh()?;
                self.screening_loop_done()
            }
            _ => Ok(()),
        }
    }
}

/// The anonymous sheets' sex and race combo boxes set to Unknown, their options kept.
fn anonymous_unknowns(f: &mut Filled) {
    for x in f.fields.iter_mut().filter(|x| x.field_type == SheetFieldType::ComboBox) {
        let Some(i) = x.field_value.find(';') else { continue };
        if x.field_name == "Race/Ethnicity" || x.field_name == "Gender" {
            x.field_value = format!("Unknown{}", &x.field_value[i..]);
        }
    }
}
