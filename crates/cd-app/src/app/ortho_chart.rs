//! The ortho chart window (FormOrthoChart) with its Add Date, date range and audit trail windows, and its setup
//! windows: display fields per tab (FormDisplayFieldsOrthoChart), a field (FormDisplayFieldOrthoEdit) and the tabs
//! (FormOrthoChartSetup). Opened from the Chart module's toolbar button (named after the first tab) and from Setup >
//! Display Fields > the ortho chart category.
use super::shell::Main;
use super::sig_box::{self, SigBox};
use super::widgets;
use super::Outcome;
use cd_core::grid::Grid;
use cd_core::ortho_chart::setup::{FieldEdit, OrthoSetup, TabSetup};
use cd_core::ortho_chart::{OView, OrthoAudit, OrthoChartWin};
use cd_core::Session;
use eframe::egui::{self, vec2, Button, RichText, TextEdit};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub struct Win {
    pub w: OrthoChartWin,
    pub v: OView,
    /// Text being typed into cells, by (grid row, column), committed when the cell loses focus (CellLeave).
    pub edits: HashMap<(usize, usize), String>,
    /// The selected grid row (gridMain.SelectedCell.Y).
    pub sel: Option<usize>,
    pub polled: Instant,
    /// The signature box (shown with the Signature column) and the points it was filled with.
    pub sig: SigBox,
    pub sig_shown_points: String,
    /// The box takes drawing: this user may sign, the row's signer is this user, and this window has the lock.
    pub sig_enabled: bool,
    /// textUser.
    pub user_text: String,
    /// _prevRow: the grid row whose signature is saved when another row is picked.
    pub prev: Option<usize>,
    /// The Change User log-on (user name, password) while it shows.
    pub change_user: Option<(String, String)>,
    /// gridMain.SelectedCell.X: the grid column last clicked or typed in (the date is 0).
    pub sel_col: Option<usize>,
    /// FrmAutoNoteCompose for Auto Note: the cell (grid row, column) the completed note is added to.
    pub compose: Option<(usize, usize, super::auto_note_compose::ComposeWin)>,
    /// The ortho case information grid (FillOrtho), when OrthoCaseInfoInOrthoChart is on.
    pub case_info: Vec<(String, String)>,
}

/// FrmOrthoChartAddDate.
#[derive(Default)]
pub struct AddDate {
    pub date: String,
    pub prov: usize,
    pub provs: Vec<(i64, String)>,
}

/// FormChartViewDateFilter for the ortho chart.
#[derive(Default)]
pub struct Range {
    pub from: String,
    pub to: String,
}

pub struct SetupWin {
    pub st: OrthoSetup,
    pub grid: Grid,
    pub sel: Vec<usize>,
    pub avail_sel: Vec<usize>,
    pub custom: String,
    /// Opened from the ortho chart's Setup menu (its grid refreshes after Save).
    pub from_chart: bool,
    /// Opened from Setup > Preferences > Ortho (no Display Fields log entry follows; the Preferences window waits).
    pub from_prefs: bool,
}

pub struct TabsWin {
    pub t: TabSetup,
    pub sel: Option<usize>,
    /// The tab window (FrmOrthoChartTabEdit): which tab (None for a new one), name, hidden.
    pub edit: Option<(Option<usize>, String, bool)>,
}

pub struct AuditWin {
    pub a: OrthoAudit,
    pub sel: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    DeleteRow(usize),
    Unsaved,
    RemoveFields(Vec<usize>, String),
    ClearPickList(u8),
}

#[derive(Default)]
pub struct State {
    pub win: Option<Win>,
    pub add: Option<AddDate>,
    pub range: Option<Range>,
    pub audit: Option<AuditWin>,
    pub setup: Option<SetupWin>,
    pub field: Option<FieldEdit>,
    pub tabs: Option<TabsWin>,
    pub notice: Option<String>,
    pub ask: Option<Ask>,
    /// The chart toolbar button (caption and the other tabs), read every few seconds.
    pub button: Option<(Instant, Option<(String, Vec<String>)>)>,
    /// The appointment menu's item caption, read every few seconds.
    pub appt_item: Option<(Instant, Option<String>)>,
    /// The setup window opened from Setup > Display Fields has closed (its log entry and refresh follow).
    pub display_closed: bool,
    /// A patient field row double-clicked: (tag, key, patient), opened by the main window.
    pub pat_field: Option<(String, i64, i64)>,
}

fn btn(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, Button::new(text).min_size(vec2(84.0, 26.0))).clicked()
}

fn win(title: &str, id: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).id(egui::Id::unique(id)).collapsible(false).resizable(false)
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, size: egui::Vec2, is_sel: impl Fn(usize) -> bool) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid_with(&mut child, id, g, is_sel)
}

/// Click selection for multi-row lists: a click picks one row, Ctrl-click adds or removes it.
fn toggle(sel: &mut Vec<usize>, i: usize, ctrl: bool) {
    if ctrl {
        if let Some(p) = sel.iter().position(|&x| x == i) {
            sel.remove(p);
        } else {
            sel.push(i);
            sel.sort();
        }
    } else {
        *sel = vec![i];
    }
}

fn refresh(s: &mut Session, wn: &mut Win) -> Result<(), String> {
    refresh_keep(s, wn)?;
    // FillGrid's end: the box is cleared and disabled until a row is clicked, and no row is the previous one.
    if wn.w.show_sig_box {
        wn.sig = SigBox::default();
        wn.sig.clear();
        wn.sig_shown_points.clear();
        wn.sig_enabled = false;
        wn.prev = None;
        wn.user_text = wn.w.user.user_name.clone();
    }
    Ok(())
}

/// Rebuilds the grid without touching the signature box (24.3 updates a row's cells in place there).
fn refresh_keep(s: &mut Session, wn: &mut Win) -> Result<(), String> {
    wn.v = s.ortho_view(&mut wn.w).map_err(|e| e.0)?;
    wn.edits.clear();
    if wn.sel.is_some_and(|r| r >= wn.v.grid.rows.len()) {
        wn.sel = None;
    }
    Ok(())
}

/// SaveSignatureToDict for a grid row, with what the box holds now.
fn save_sig(s: &mut Session, wn: &mut Win, gr: usize) -> Result<(), String> {
    if !wn.w.show_sig_box || gr >= wn.v.row_of.len() {
        return Ok(());
    }
    let i = wn.v.row_of[gr];
    let points = if wn.sig.changed { wn.sig.points() } else { wn.sig_shown_points.clone() };
    let changed = wn.w.sig_box_changed && !wn.sig.invalid;
    let v = wn.v.clone();
    s.ortho_sig_save(&mut wn.w, &v, i, &points, changed).map_err(|e| e.0)
}

/// DisplaySignature for a grid row: its Signature cell and color, and (when `to_box`) the box and textUser.
fn show_sig(s: &mut Session, wn: &mut Win, gr: usize, to_box: bool) -> Result<(), String> {
    if !wn.w.show_sig_box || gr >= wn.v.row_of.len() {
        return Ok(());
    }
    let d = s.ortho_sig_display(&wn.w, wn.v.row_of[gr]).map_err(|e| e.0)?;
    if let Some(k) = wn.v.cols.iter().position(|c| c.internal == "Signature") {
        if let Some(cell) = wn.v.grid.rows[gr].cells.get_mut(k + 1) {
            cell.text = d.cell.clone();
        }
    }
    wn.v.grid.rows[gr].back_color = d.back;
    wn.user_text = d.user_text.clone();
    if to_box {
        wn.sig = SigBox::shown(&d.shown);
        wn.sig_shown_points = d.shown.points.clone();
    }
    Ok(())
}

/// gridMain_CellClick / CellEnter (SaveAndSetSignatures): the previous row's signature is saved and shown again, then
/// this row's signature fills the box; the box takes drawing only for a user who may sign, when the row's signer is
/// this window's user and this window has the lock.
pub(super) fn pick_row(s: &mut Session, wn: &mut Win, gr: usize) -> Result<(), String> {
    wn.sel = Some(gr);
    if !wn.w.show_sig_box {
        return Ok(());
    }
    if wn.prev == Some(gr) {
        return Ok(());
    }
    if let Some(p) = wn.prev {
        save_sig(s, wn, p)?;
        show_sig(s, wn, p, false)?;
    }
    show_sig(s, wn, gr, true)?;
    let user = wn.w.user.clone();
    let can_sign = s.ortho_can_sign(&user).map_err(|e| e.0)?;
    wn.sig_enabled = can_sign && wn.user_text == user.user_name && wn.w.locked_by_me;
    wn.prev = Some(gr);
    Ok(())
}

impl Main {
    /// The chart toolbar's ortho chart button (OrthoShowInChart), re-read every few seconds.
    pub(super) fn ortho_chart_button(&mut self) -> Option<(String, Vec<String>)> {
        let fresh = self.ortho_chart.button.as_ref().is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(5));
        if !fresh {
            let b = self.session.ortho_chart_button().ok().flatten();
            self.ortho_chart.button = Some((Instant::now(), b));
        }
        self.ortho_chart.button.as_ref().and_then(|(_, b)| b.clone())
    }

    /// The appointment menu's ortho chart item, read every few seconds.
    pub(super) fn appt_ortho_item(&mut self) -> Option<String> {
        let fresh = self.ortho_chart.appt_item.as_ref().is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(5));
        if !fresh {
            let b = self.session.appt_ortho_item().ok().flatten();
            self.ortho_chart.appt_item = Some((Instant::now(), b));
        }
        self.ortho_chart.appt_item.as_ref().and_then(|(_, b)| b.clone())
    }

    /// Tool_Ortho_Click / menuOrthoChart_Click: the chart on a tab (0 for the button itself).
    pub(super) fn ortho_chart_open(&mut self, pat_num: i64, tab: usize) {
        match self.session.ortho_chart_open(pat_num, tab) {
            Ok(mut w) => match self.session.ortho_view(&mut w) {
                Ok(v) => {
                    let sel = v.grid.rows.len().checked_sub(1);
                    let user_text = w.user.user_name.clone();
                    let mut sig = SigBox::default();
                    sig.clear();
                    let case_info = if w.show_case_info { self.session.ortho_case_info(w.pat.pat_num).unwrap_or_default() } else { vec![] };
                    self.ortho_chart.win = Some(Win { w, v, edits: HashMap::new(), sel, polled: Instant::now(), sig, sig_shown_points: String::new(), sig_enabled: false, user_text, prev: None, change_user: None, sel_col: None, compose: None, case_info });
                }
                Err(e) => self.ortho_chart.notice = Some(e.0),
            },
            Err(e) => self.ortho_chart.notice = Some(e.0),
        }
    }

    /// The display fields window (from Setup > Display Fields, or the chart's Setup menu).
    pub(super) fn ortho_setup_open(&mut self, from_chart: bool) {
        match self.session.ortho_setup_open() {
            Ok(mut st) => {
                let grid = st.grid();
                self.ortho_chart.setup = Some(SetupWin { st, grid, sel: vec![], avail_sel: vec![], custom: String::new(), from_chart, from_prefs: false });
            }
            Err(e) => self.ortho_chart.notice = Some(e.0),
        }
    }

    /// Preferences > Ortho > Ortho Chart Display Fields (butOrthoDisplayFields_Click: the window alone).
    pub(super) fn ortho_setup_open_from_prefs(&mut self) {
        self.ortho_setup_open(false);
        if let Some(w) = self.ortho_chart.setup.as_mut() {
            w.from_prefs = true;
        }
    }

    pub(super) fn ortho_chart_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if self.setup_display.open_ortho {
            self.setup_display.open_ortho = false;
            self.ortho_setup_open(false);
        }
        let mut chart_closed = false;
        let st = &mut self.ortho_chart;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("oc_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(m.replace("\r\n", "\n"));
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask.clone() {
            let text = match &a {
                Ask::DeleteRow(_) => "Delete entire row?".to_string(),
                Ask::Unsaved => "Unsaved changes will be lost.".to_string(),
                Ask::RemoveFields(_, q) => q.replace("\r\n", "\n"),
                Ask::ClearPickList(_) => "Pick list will be cleared.  Continue?".to_string(),
            };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("oc_ask")).show(ctx, |ui| {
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
                st.ask = None;
                if yes {
                    match a {
                        Ask::DeleteRow(r) => {
                            if let Some(wn) = &mut st.win {
                                let v = wn.v.clone();
                                s.ortho_delete_row(&mut wn.w, &v, r).map_err(|e| e.0)?;
                                refresh(s, wn)?;
                            }
                        }
                        Ask::Unsaved => {
                            if let Some(mut wn) = st.win.take() {
                                s.ortho_cancel(&mut wn.w).map_err(|e| e.0)?;
                                chart_closed = true;
                            }
                        }
                        Ask::RemoveFields(rows, _) => {
                            if let Some(sw) = &mut st.setup {
                                sw.st.remove(&rows);
                                sw.sel.clear();
                                sw.grid = sw.st.grid();
                            }
                        }
                        Ask::ClearPickList(kind) => {
                            if let Some(f) = &mut st.field {
                                f.pick_list.clear();
                                f.kind = kind;
                            }
                        }
                    }
                }
            }
            if !chart_closed {
                return Ok(());
            }
        }
        if st.tabs.is_some() {
            show_tabs(ctx, st, s)?;
            return Ok(());
        }
        if st.field.is_some() {
            show_field(ctx, st)?;
            return Ok(());
        }
        if st.setup.is_some() {
            show_setup(ctx, st, s)?;
            return Ok(());
        }
        if st.add.is_some() {
            show_add(ctx, st, s)?;
            return Ok(());
        }
        if st.range.is_some() {
            show_range(ctx, st, s)?;
            return Ok(());
        }
        if st.audit.is_some() {
            show_audit(ctx, st);
            return Ok(());
        }
        let mut open_setup = false;
        if st.win.as_ref().is_some_and(|w| w.compose.is_some()) {
            show_compose(ctx, st, s)?;
            return Ok(());
        }
        if st.win.is_some() {
            show_chart(ctx, st, s, &mut chart_closed, &mut open_setup)?;
        }
        if open_setup {
            if !s.has_permission(cd_model::EnumPermType::Setup).map_err(|e| e.0)? {
                self.ortho_chart.notice = Some(format!("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\n{}", cd_model::EnumPermType::Setup.name()));
            } else {
                self.ortho_setup_open(true);
            }
        }
        if std::mem::take(&mut self.ortho_chart.display_closed) {
            self.setup_display.closed = true;
        }
        if let Some((tag, key, pat)) = self.ortho_chart.pat_field.take() {
            self.note_tools_open_pat_field(&tag, key, pat, true);
        }
        if chart_closed {
            // ModuleSelected(patNum): the Chart module shows the patient again.
            if let Some(c) = self.chart.as_mut() {
                c.refresh(&mut self.session).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}

fn show_chart(ctx: &egui::Context, st: &mut State, s: &mut Session, closed: &mut bool, open_setup: &mut bool) -> Outcome<()> {
    let wn = st.win.as_mut().unwrap();
    // timerLocked_Tick, every 4 seconds.
    if wn.polled.elapsed() >= Duration::from_secs(4) {
        wn.polled = Instant::now();
        if let Some(m) = s.ortho_poll(&mut wn.w).map_err(|e| e.0)? {
            st.notice = Some(m);
        }
        refresh(s, wn)?;
        ctx.request_repaint_after(Duration::from_secs(4));
    }
    let wn = st.win.as_mut().unwrap();
    let unlocked = Session::ortho_unlocked(&wn.w);
    let mut open = true;
    let (mut add, mut del, mut audit, mut save, mut cancel, mut take, mut range, mut setup) = (false, false, false, false, false, false, false, false);
    let mut tab_click: Option<usize> = None;
    let mut pick: Option<usize> = None;
    let (mut change_user, mut sig_cleared) = (false, false);
    let mut commit: Option<(usize, usize, String, bool)> = None;
    let mut msg: Option<String> = None;
    let mut st_pat_field: Option<(String, i64, i64)> = None;
    let mut sel_col: Option<usize> = None;
    let (mut auto_note, mut print) = (false, false);
    let title = wn.w.tabs[0].tab_name.clone();
    egui::Window::new(title).id(egui::Id::unique("oc_win")).open(&mut open).collapsible(false).default_size([1080.0, 640.0]).max_size(ctx.content_rect().size() - vec2(40.0, 60.0)).show(ctx, |ui| {
        ui.horizontal(|ui| {
            if ui.button("Setup").clicked() {
                setup = true;
            }
            ui.separator();
            ui.label(RichText::new(&wn.w.locked_label).strong());
            if !wn.w.read_only && !wn.w.locked_by_me && ui.button("Take Control").clicked() {
                take = true;
            }
            ui.separator();
            ui.label("Date Range");
            let text = range_text(&wn.w);
            ui.add_enabled(false, TextEdit::singleline(&mut text.clone()).desired_width(150.0));
            if ui.button("...").clicked() {
                range = true;
            }
        });
        ui.horizontal(|ui| {
            for (i, t) in wn.w.tabs.iter().enumerate() {
                if ui.selectable_label(wn.w.tab == i, &t.tab_name).clicked() && wn.w.tab != i {
                    tab_click = Some(i);
                }
            }
        });
        let avail = ui.available_size();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width((avail.x - 380.0).max(400.0));
                ui.label(RichText::new(&wn.v.grid.title).strong());
                egui::ScrollArea::both().id_salt("oc_main").max_height((avail.y - 110.0).max(200.0)).stick_to_bottom(true).show(ui, |ui| {
                    egui::Grid::new("oc_cells").striped(true).spacing(vec2(4.0, 4.0)).show(ui, |ui| {
                        for c in &wn.v.grid.columns {
                            ui.add_sized([c.width.max(30.0), 18.0], egui::Label::new(RichText::new(&c.heading).strong()));
                        }
                        ui.end_row();
                        for (r, row) in wn.v.grid.rows.iter().enumerate() {
                            let date = ui.add_sized([135.0, 20.0], egui::Button::selectable(wn.sel == Some(r), &row.cells[0].text));
                            if date.clicked() {
                                pick = Some(r);
                                sel_col = Some(0);
                            }
                            for (ci, col) in wn.v.cols.iter().enumerate() {
                                let c = ci + 1;
                                let width = (col.width as f32).max(30.0);
                                let cur = row.cells.get(c).map(|x| x.text.clone()).unwrap_or_default();
                                if let Some(pick_list) = &col.pick {
                                    let mut chosen: Option<String> = None;
                                    ui.add_enabled_ui(unlocked, |ui| {
                                        egui::ComboBox::from_id_salt(("oc_pick", r, c)).selected_text(cur.clone()).width(width).show_ui(ui, |ui| {
                                            for p in pick_list {
                                                if ui.selectable_label(*p == cur, p).clicked() {
                                                    chosen = Some(p.clone());
                                                }
                                            }
                                        });
                                    });
                                    if let Some(p) = chosen {
                                        pick = Some(r);
                                        sel_col = Some(c);
                                        commit = Some((r, c, p, true));
                                    }
                                } else if col.editable && unlocked {
                                    let buf = wn.edits.entry((r, c)).or_insert_with(|| cur.clone());
                                    let resp = ui.add(TextEdit::multiline(buf).desired_width(width).desired_rows(1));
                                    if resp.gained_focus() || resp.clicked() {
                                        pick = Some(r);
                                        sel_col = Some(c);
                                    }
                                    if resp.lost_focus() && *buf != cur {
                                        commit = Some((r, c, buf.clone(), false));
                                    }
                                } else {
                                    let bg = row.back_color.map(|c| egui::Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
                                    let mut t = RichText::new(cur.replace("\r\n", "\n"));
                                    if let Some(b) = bg {
                                        t = t.background_color(b);
                                    }
                                    if ui.add_sized([width, 20.0], egui::Label::new(t).wrap().sense(egui::Sense::click())).clicked() {
                                        pick = Some(r);
                                        sel_col = Some(c);
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    add = btn(ui, "Add Row", unlocked);
                    if btn(ui, "Auto Note", unlocked) {
                        auto_note = true;
                    }
                    del = btn(ui, "Delete", unlocked);
                    audit = btn(ui, "Audit Trail", true);
                    if btn(ui, "Print", true) {
                        print = true;
                    }
                });
                if wn.w.show_sig_box {
                    // The signature box, the user who signed (textUser) and Change User.
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("User");
                        ui.add_enabled(false, TextEdit::singleline(&mut wn.user_text.clone()).desired_width(160.0));
                        if btn(ui, "Change User", unlocked && wn.sel.is_some()) {
                            change_user = true;
                        }
                    });
                    let user = wn.w.user.clone();
                    if !s.ortho_can_sign(&user).unwrap_or(true) {
                        ui.colored_label(egui::Color32::DARK_RED, "Notes can only be signed by providers.");
                    }
                    let before = (wn.sig.strokes.len(), wn.sig.invalid);
                    if sig_box::show(ui, &mut wn.sig, wn.sig_enabled && unlocked && wn.sel.is_some(), vec2(362.0, 79.0)) && wn.sig.strokes.is_empty() && (before.0 > 0 || before.1) {
                        sig_cleared = true;
                    }
                }
            });
            ui.vertical(|ui| {
                let r = grid_box(ui, "oc_pat", &wn.w.pat_fields, vec2(360.0, (avail.y - 110.0).clamp(160.0, 360.0)), |_| false);
                // gridPat_CellDoubleClick: PatFieldL.OpenPatField from the ortho chart, then FillGridPat.
                if let Some(i) = r.double_clicked {
                    let row = &wn.w.pat_fields.rows[i];
                    if matches!(row.tag.as_str(), "PatFieldDef" | "PatField") {
                        st_pat_field = Some((row.tag.clone(), row.key, wn.w.pat.pat_num));
                    }
                }
                if wn.w.show_case_info {
                    // gridOrtho: two columns without headings, the labels right-aligned.
                    ui.add_space(6.0);
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(340.0);
                        egui::Grid::new("oc_case").num_columns(2).striped(true).show(ui, |ui| {
                            for (k, val) in &wn.case_info {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.set_min_width(150.0);
                                    ui.label(k);
                                });
                                ui.label(val);
                                ui.end_row();
                            }
                        });
                    });
                }
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = btn(ui, "Cancel", true);
                save = ui.add_enabled(unlocked, Button::new(RichText::new("Save").strong()).min_size(vec2(84.0, 26.0))).clicked();
            });
        });
    });
    if let Some(c) = sel_col {
        wn.sel_col = Some(c);
    }
    if let Some(r) = pick {
        pick_row(s, wn, r)?;
    }
    if auto_note {
        // butUseAutoNote_Click.
        let col = if wn.sel.is_some() { wn.sel_col } else { None };
        match cd_core::ortho_chart::more::auto_note_refusal(&wn.w, &wn.v, col) {
            Some(m) => msg = Some(m.into()),
            None => {
                let cw = super::auto_note_compose::ComposeWin::new(Default::default());
                wn.compose = Some((wn.sel.unwrap(), col.unwrap(), cw));
            }
        }
    }
    if print {
        // butPrint_Click: PrinterL.SetPrinter(Default) with the "Ortho chart printed" log entry.
        let pat = wn.w.pat.pat_num;
        let res = s.ortho_print_doc(&wn.w, &wn.v).map_err(|e| e.0).and_then(|doc| {
            super::printing::check()?;
            let target = s.print_target(0, &super::printing::installed()).map_err(|e| e.0)?;
            let mut write_log = || s.print_log(pat, "Ortho chart printed").map_err(|e| e.0);
            super::printing::print(&doc, "Ortho Chart", 1, &target, super::printing::Paper::default(), &mut write_log).map(|_| ())
        });
        if let Err(e) = res {
            msg = Some(e);
        }
    }
    if sig_cleared {
        // signatureBoxWrapper_ClearSignatureClicked: the row's signature goes.
        if let Some(gr) = wn.sel {
            let i = wn.v.row_of[gr];
            s.ortho_sig_clear(&mut wn.w, i).map_err(|e| e.0)?;
            show_sig(s, wn, gr, false)?;
            wn.prev = Some(gr);
        }
    }
    if let Some((r, c, text, is_pick)) = commit {
        let v = wn.v.clone();
        let i = v.row_of[r];
        let field = v.cols[c - 1].field.clone();
        let old = Session::ortho_value(&wn.w, i, &field);
        let res = if is_pick { s.ortho_pick_cell(&mut wn.w, &v, r, c, &text) } else { s.ortho_set_cell(&mut wn.w, &v, r, c, &text) };
        let refused = res.as_ref().map(|m| m.is_some()).unwrap_or(false);
        if let Some(m) = res.map_err(|e| e.0)? {
            msg = Some(m);
        }
        let sel = wn.sel;
        let prev = wn.prev;
        refresh_keep(s, wn)?;
        wn.sel = sel;
        wn.prev = prev;
        // gridMain_CellLeave: a changed cell clears the box (which counts as a change), then the row's signature is saved
        // and shown again, so a signed row loses its signature when one of its cells changes.
        if !refused && wn.w.show_sig_box {
            if old != text {
                wn.sig.clear();
            }
            save_sig(s, wn, r)?;
            show_sig(s, wn, r, false)?;
        }
    }
    if change_user {
        wn.change_user = Some((String::new(), String::new()));
    }
    let mut cu_done: Option<(String, String)> = None;
    if let Some((name, pw)) = wn.change_user.as_mut() {
        let mut open_cu = true;
        let mut ok = false;
        egui::Window::new("Log On").id(egui::Id::unique("oc_change_user")).collapsible(false).resizable(false).open(&mut open_cu).show(ctx, |ui| {
            egui::Grid::new("oc_cu").num_columns(2).show(ui, |ui| {
                ui.label("User");
                ui.add(TextEdit::singleline(name).desired_width(160.0));
                ui.end_row();
                ui.label("Password");
                ui.add(TextEdit::singleline(pw).password(true).desired_width(160.0));
                ui.end_row();
            });
            ok = btn(ui, "OK", true);
        });
        if ok {
            cu_done = Some((name.clone(), pw.clone()));
        } else if !open_cu {
            wn.change_user = None;
        }
    }
    if let Some((name, pw)) = cu_done {
        let v = wn.v.clone();
        match s.ortho_change_user(&mut wn.w, &v, wn.sel, &name, &pw) {
            Ok(()) => {
                wn.change_user = None;
                let user = wn.w.user.clone();
                wn.sig_enabled = s.ortho_can_sign(&user).map_err(|e| e.0)?;
                if let Some(gr) = wn.sel {
                    show_sig(s, wn, gr, true)?;
                    wn.prev = Some(gr);
                }
                wn.user_text = user.user_name.clone();
            }
            Err(e) => msg = Some(e.0),
        }
    }
    if let Some(i) = tab_click {
        wn.w.tab = i;
        refresh(s, wn)?;
    }
    if take {
        if let Some(m) = s.ortho_take_control(&mut wn.w).map_err(|e| e.0)? {
            msg = Some(m);
        }
        refresh(s, wn)?;
    }
    if range {
        st.range = Some(Range { from: date_box(wn.w.date_from), to: date_box(wn.w.date_to) });
    }
    if add {
        let provs = s.db.select::<cd_model::Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())?;
        let mut list = vec![(0, "None".to_string())];
        list.extend(provs.into_iter().map(|p| (p.prov_num, p.abbr)));
        st.add = Some(AddDate { date: String::new(), prov: 0, provs: list });
    }
    if del {
        let v = wn.v.clone();
        match s.ortho_delete_check(&wn.w, &v, wn.sel) {
            Ok(()) => st.ask = Some(Ask::DeleteRow(wn.sel.unwrap())),
            Err(e) => msg = Some(e.0),
        }
    }
    if audit {
        let v = wn.v.clone();
        let a = s.ortho_audit(&wn.w, &v).map_err(|e| e.0)?;
        let sel = (0..a.dates.len()).collect();
        st.audit = Some(AuditWin { a, sel });
    }
    if setup {
        *open_setup = true;
    }
    if save {
        let mut wn = st.win.take().unwrap();
        // SaveToDb saves the selected row's signature first.
        if wn.w.show_sig_box && (wn.w.has_changed || wn.w.sig_box_changed) {
            if let Some(gr) = wn.sel {
                save_sig(s, &mut wn, gr)?;
            }
        }
        s.ortho_save(&mut wn.w).map_err(|e| e.0)?;
        *closed = true;
    } else if cancel || !open {
        let wn = st.win.as_mut().unwrap();
        if !wn.w.read_only && (wn.w.has_changed || wn.w.sig_box_changed) {
            st.ask = Some(Ask::Unsaved);
        } else {
            let mut wn = st.win.take().unwrap();
            s.ortho_cancel(&mut wn.w).map_err(|e| e.0)?;
            *closed = true;
        }
    }
    if let Some(m) = msg {
        st.notice = Some(m);
    }
    if st_pat_field.is_some() {
        st.pat_field = st_pat_field;
    }
    Ok(())
}

fn range_text(w: &OrthoChartWin) -> String {
    use chrono::Datelike;
    let mut t = String::new();
    if w.date_from.year() > 1880 {
        t += &cd_core::format::short_date(w.date_from);
    }
    if w.date_to.year() > 1880 && w.date_from != w.date_to {
        if !t.is_empty() {
            t += "-";
        }
        t += &cd_core::format::short_date(w.date_to);
    }
    if t.is_empty() {
        t = "All Dates".into();
    }
    t
}

fn date_box(d: chrono::NaiveDate) -> String {
    cd_core::format::short_date(d)
}

fn show_add(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let a = st.add.as_mut().unwrap();
    let mut open = true;
    let (mut ok, mut cancel) = (false, false);
    win("Add Date", "oc_add").open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized([60.0, 20.0], egui::Label::new("Date"));
            ui.add(TextEdit::singleline(&mut a.date).desired_width(160.0));
            if ui.button("Today").clicked() {
                a.date = cd_core::format::short_date(chrono::Local::now().date_naive());
            }
            if ui.button("Now").clicked() {
                let n = chrono::Local::now().naive_local();
                a.date = format!("{} {}", cd_core::format::short_date(n.date()), cd_core::format::short_time(n));
            }
        });
        ui.horizontal(|ui| {
            ui.add_sized([60.0, 20.0], egui::Label::new("Provider"));
            let cur = a.provs.get(a.prov).map(|p| p.1.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("oc_add_prov").selected_text(cur).width(160.0).show_ui(ui, |ui| {
                for (i, p) in a.provs.iter().enumerate() {
                    ui.selectable_value(&mut a.prov, i, &p.1);
                }
            });
        });
        ui.horizontal(|ui| {
            ok = btn(ui, "Save", true);
            cancel = btn(ui, "Cancel", true);
        });
    });
    if ok {
        let (date, prov) = (a.date.clone(), a.provs.get(a.prov).map_or(0, |p| p.0));
        let wn = st.win.as_mut().unwrap();
        match s.ortho_add_date(&mut wn.w, &date, prov) {
            Ok(()) => {
                st.add = None;
                refresh(s, wn)?;
                wn.sel = wn.v.grid.rows.len().checked_sub(1);
            }
            Err(e) => st.notice = Some(e.0),
        }
    } else if cancel || !open {
        st.add = None;
    }
    Ok(())
}

fn show_range(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let r = st.range.as_mut().unwrap();
    let mut open = true;
    let (mut ok, mut cancel, mut all) = (false, false, false);
    win("Date Range", "oc_range").open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized([60.0, 20.0], egui::Label::new("From"));
            ui.add(TextEdit::singleline(&mut r.from).desired_width(110.0));
        });
        ui.horizontal(|ui| {
            ui.add_sized([60.0, 20.0], egui::Label::new("To"));
            ui.add(TextEdit::singleline(&mut r.to).desired_width(110.0));
        });
        ui.horizontal(|ui| {
            all = btn(ui, "All Dates", true);
            ok = btn(ui, "OK", true);
            cancel = btn(ui, "Cancel", true);
        });
    });
    if all {
        r.from.clear();
        r.to.clear();
    }
    if ok {
        let parse = |t: &str| if t.trim().is_empty() { Some(cd_model::table::MIN_DATE) } else { cd_core::format::parse_short_date(t) };
        match (parse(&r.from), parse(&r.to)) {
            (Some(f), Some(t)) => {
                let wn = st.win.as_mut().unwrap();
                wn.w.date_from = f;
                wn.w.date_to = t;
                st.range = None;
                refresh(s, wn)?;
            }
            _ => st.notice = Some("Please fix data entry errors first.".into()),
        }
    } else if cancel || !open {
        st.range = None;
    }
    Ok(())
}

fn show_audit(ctx: &egui::Context, st: &mut State) {
    let a = st.audit.as_mut().unwrap();
    let mut open = true;
    let mut close = false;
    win("Audit Trail", "oc_audit").open(&mut open).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            let dates = a.a.date_grid();
            let r = grid_box(ui, "oc_audit_dates", &dates, vec2(160.0, 420.0), |i| a.sel.contains(&i));
            if let Some(i) = r.clicked {
                toggle(&mut a.sel, i, ui.input(|x| x.modifiers.ctrl));
            }
            let g = a.a.entries(&a.sel);
            grid_box(ui, "oc_audit_main", &g, vec2(780.0, 420.0), |_| false);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = btn(ui, "Close", true);
        });
    });
    if close || !open {
        st.audit = None;
    }
}

fn show_setup(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let sw = st.setup.as_mut().unwrap();
    let mut open = true;
    let (mut left, mut right, mut up, mut down, mut save, mut cancel, mut tabs) = (false, false, false, false, false, false, false);
    let mut dbl: Option<usize> = None;
    let mut combo_changed = false;
    win("Setup Display Fields", "oc_setup").open(&mut open).show(ctx, |ui| {
        ui.label(RichText::new(&sw.grid.title).strong().size(15.0));
        ui.horizontal(|ui| {
            ui.label("Tab");
            let names: Vec<String> = sw.st.tabs.iter().map(|t| t.tab_name.clone()).collect();
            let before = sw.st.combo;
            egui::ComboBox::from_id_salt("oc_setup_tab").selected_text(names.get(sw.st.combo).cloned().unwrap_or_default()).width(180.0).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut sw.st.combo, i, n);
                }
            });
            combo_changed = before != sw.st.combo;
            tabs = ui.button("Setup Tabs").clicked();
        });
        ui.horizontal_top(|ui| {
            let r = grid_box(ui, "oc_setup_grid", &sw.grid, vec2(360.0, 380.0), |i| sw.sel.contains(&i));
            if let Some(i) = r.clicked {
                toggle(&mut sw.sel, i, ui.input(|x| x.modifiers.ctrl));
            }
            dbl = r.double_clicked;
            ui.vertical(|ui| {
                ui.add_space(120.0);
                left = ui.add(Button::new("<").min_size(vec2(40.0, 26.0))).clicked();
                right = ui.add(Button::new(">").min_size(vec2(40.0, 26.0))).clicked();
            });
            ui.vertical(|ui| {
                ui.label("Available Fields");
                egui::Frame::new().fill(egui::Color32::WHITE).stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(200))).corner_radius(6).inner_margin(4).show(ui, |ui| {
                    ui.set_width(200.0);
                    egui::ScrollArea::vertical().id_salt("oc_setup_avail").max_height(300.0).show(ui, |ui| {
                        for (i, n) in sw.st.avail_names().iter().enumerate() {
                            if ui.selectable_label(sw.avail_sel.contains(&i), n).clicked() {
                                toggle(&mut sw.avail_sel, i, ui.input(|x| x.modifiers.ctrl));
                                sw.custom.clear();
                            }
                        }
                    });
                });
                ui.label("New Field");
                if ui.add(TextEdit::singleline(&mut sw.custom).desired_width(200.0)).clicked() {
                    sw.avail_sel.clear();
                }
            });
        });
        ui.horizontal(|ui| {
            up = btn(ui, "Up", true);
            down = btn(ui, "Down", true);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = btn(ui, "Cancel", true);
                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(84.0, 26.0))).clicked();
            });
        });
    });
    let mut err: Option<String> = None;
    if combo_changed {
        sw.sel.clear();
        sw.grid = sw.st.grid();
    }
    if left {
        let custom = sw.custom.clone();
        let chosen = if custom.is_empty() { sw.avail_sel.clone() } else { vec![] };
        match sw.st.add(&custom, &chosen) {
            Ok(()) => {
                sw.custom.clear();
                sw.avail_sel.clear();
                sw.grid = sw.st.grid();
            }
            Err(e) => err = Some(e.0),
        }
    }
    if right {
        let rows = sw.sel.clone();
        match sw.st.remove_question(s, &rows) {
            Ok(Some(q)) => st.ask = Some(Ask::RemoveFields(rows, q)),
            Ok(None) => {
                sw.st.remove(&rows);
                sw.sel.clear();
                sw.grid = sw.st.grid();
            }
            Err(e) => err = Some(e.0),
        }
    }
    if up || down {
        let rows = sw.sel.clone();
        match if up { sw.st.up(&rows) } else { sw.st.down(&rows) } {
            Ok(n) => {
                sw.sel = n;
                sw.grid = sw.st.grid();
            }
            Err(e) => err = Some(e.0),
        }
    }
    if let Some(r) = dbl {
        st.field = Some(sw.st.edit_open(r));
    }
    if tabs {
        match s.ortho_tabs_open() {
            Ok(t) => st.tabs = Some(TabsWin { t, sel: None, edit: None }),
            Err(e) => err = Some(e.0),
        }
    }
    if save {
        let sw = st.setup.as_mut().unwrap();
        match s.ortho_setup_save(&mut sw.st) {
            Ok(()) => {
                let from_chart = sw.from_chart;
                st.display_closed = !from_chart && !sw.from_prefs;
                st.setup = None;
                st.button = None;
                if from_chart {
                    if let Some(wn) = &mut st.win {
                        // FillTabs and FillDisplayFields again, keeping the rows and the lock as they are.
                        s.ortho_chart_reload_setup(&mut wn.w).map_err(|e| e.0)?;
                        refresh(s, wn)?;
                    }
                }
            }
            Err(e) => err = Some(e.0),
        }
    } else if cancel || !open {
        let sw = st.setup.as_ref().unwrap();
        st.display_closed = !sw.from_chart && !sw.from_prefs;
        st.setup = None;
    }
    if let Some(e) = err {
        st.notice = Some(e);
    }
    Ok(())
}

fn show_field(ctx: &egui::Context, st: &mut State) -> Outcome<()> {
    let f = st.field.as_mut().unwrap();
    let mut open = true;
    let (mut save, mut cancel) = (false, false);
    let mut kind_click: Option<u8> = None;
    win("Edit Ortho Display Field", "oc_field").open(&mut open).show(ctx, |ui| {
        let row = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
            ui.horizontal(|ui| {
                ui.add_sized([130.0, 20.0], egui::Label::new(label));
                add(ui);
            });
        };
        row(ui, "Description", &mut |ui| {
            ui.add(TextEdit::singleline(&mut f.description).desired_width(220.0));
        });
        row(ui, "Description Override", &mut |ui| {
            ui.add(TextEdit::singleline(&mut f.description_override).desired_width(220.0));
            ui.weak("(optional)");
        });
        row(ui, "Column Width", &mut |ui| {
            ui.add(TextEdit::singleline(&mut f.width).desired_width(60.0));
            ui.weak("(this tab only)");
        });
        let text = if f.description_override.is_empty() { f.description.clone() } else { f.description_override.clone() };
        // GDI+'s width of the text in 8.5pt bold sans serif, approximated.
        let min = (text.chars().count() as f32 * 6.4).round() as i32;
        row(ui, "Minimum Width", &mut |ui| {
            ui.label(min.to_string());
            ui.weak("(based on text above)");
        });
        ui.group(|ui| {
            ui.label("Type");
            for (k, name) in [(0u8, "Text"), (1, "Pick List"), (2, "Signature"), (3, "Provider")] {
                if ui.radio(f.kind == k, name).clicked() && f.kind != k {
                    kind_click = Some(k);
                }
            }
        });
        if f.kind == 1 {
            ui.label("Pick List\n(one entry per line)");
            ui.add(TextEdit::multiline(&mut f.pick_list).desired_width(260.0).desired_rows(6));
        }
        ui.horizontal(|ui| {
            save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(84.0, 26.0))).clicked();
            cancel = btn(ui, "Cancel", true);
        });
    });
    if let Some(k) = kind_click {
        // The radio buttons other than Pick List ask before clearing a pick list.
        if k != 1 && !f.pick_list.is_empty() {
            st.ask = Some(Ask::ClearPickList(k));
        } else {
            f.kind = k;
        }
    }
    if save {
        let e = st.field.clone().unwrap();
        let sw = st.setup.as_mut().unwrap();
        match sw.st.edit_save(&e) {
            Ok(()) => {
                st.field = None;
                sw.grid = sw.st.grid();
            }
            Err(er) => st.notice = Some(er.0),
        }
    } else if cancel || !open {
        st.field = None;
    }
    Ok(())
}

fn show_tabs(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let tw = st.tabs.as_mut().unwrap();
    if let Some((idx, name, hidden)) = &mut tw.edit {
        let mut open = true;
        let (mut ok, mut cancel) = (false, false);
        win("Ortho Chart Tab", "oc_tab_edit").open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Tab Name");
                ui.add(TextEdit::singleline(name).desired_width(200.0));
            });
            ui.checkbox(hidden, "Is Hidden");
            ui.horizontal(|ui| {
                ok = btn(ui, "Save", true);
                cancel = btn(ui, "Cancel", true);
            });
        });
        if ok {
            let (i, n, h) = (*idx, name.clone(), *hidden);
            match tw.t.edit(i, &n, h) {
                Ok(()) => tw.edit = None,
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            tw.edit = None;
        }
        return Ok(());
    }
    let mut open = true;
    let (mut add, mut up, mut down, mut save, mut cancel) = (false, false, false, false, false);
    let mut dbl = None;
    let g = tw.t.grid();
    win("Ortho Chart Tabs", "oc_tabs").open(&mut open).show(ctx, |ui| {
        ui.weak("Double click to edit");
        ui.horizontal_top(|ui| {
            let r = grid_box(ui, "oc_tabs_grid", &g, vec2(300.0, 260.0), |i| tw.sel == Some(i));
            if let Some(i) = r.clicked {
                tw.sel = Some(i);
            }
            dbl = r.double_clicked;
            ui.vertical(|ui| {
                up = btn(ui, "Up", true);
                down = btn(ui, "Down", true);
                add = btn(ui, "Add", true);
            });
        });
        ui.horizontal(|ui| {
            save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(84.0, 26.0))).clicked();
            cancel = btn(ui, "Cancel", true);
        });
    });
    if let Some(i) = dbl {
        tw.edit = Some((Some(i), tw.t.tabs[i].tab_name.clone(), tw.t.tabs[i].is_hidden));
    }
    if add {
        tw.edit = Some((None, String::new(), false));
    }
    if up {
        if let Some(i) = tw.sel {
            tw.sel = Some(tw.t.up(i));
        }
    }
    if down {
        if let Some(i) = tw.sel {
            tw.sel = Some(tw.t.down(i));
        }
    }
    if save {
        let mut t = st.tabs.take().unwrap().t;
        match s.ortho_tabs_save(&mut t) {
            Ok(()) => {
                if let Some(sw) = &mut st.setup {
                    sw.st.tabs_changed(s).map_err(|e| e.0)?;
                    sw.sel.clear();
                    sw.grid = sw.st.grid();
                }
            }
            Err(e) => {
                st.notice = Some(e.0);
                st.tabs = Some(TabsWin { t, sel: None, edit: None });
            }
        }
    } else if cancel || !open {
        st.tabs = None;
    }
    Ok(())
}

/// FrmAutoNoteCompose over the ortho chart: OK adds the completed note to the selected cell (its text plus the note),
/// which clears a signed row's signature as a typed change does.
fn show_compose(ctx: &egui::Context, st: &mut State, s: &mut Session) -> Outcome<()> {
    let wn = st.win.as_mut().unwrap();
    let Some((r, c, cw)) = wn.compose.as_mut() else { return Ok(()) };
    let (r, c) = (*r, *c);
    if !cw.started {
        cw.started = true;
        match s.auto_note_compose_open("") {
            Ok(x) => cw.c = x,
            Err(e) => {
                wn.compose = None;
                st.notice = Some(e.0);
                return Ok(());
            }
        }
    }
    let done = match super::auto_note_compose::show(ctx, cw) {
        super::auto_note_compose::Closed::Open => return Ok(()),
        super::auto_note_compose::Closed::Saved(t) => Some(t),
        super::auto_note_compose::Closed::Cancelled => None,
    };
    let _ = s.auto_note_compose_close(&cw.c);
    wn.compose = None;
    let Some(note) = done else { return Ok(()) };
    if note.is_empty() || r >= wn.v.grid.rows.len() {
        return Ok(());
    }
    let cur = wn.edits.get(&(r, c)).cloned().unwrap_or_else(|| wn.v.grid.rows[r].cells.get(c).map(|x| x.text.clone()).unwrap_or_default());
    let text = cur + &note;
    let v = wn.v.clone();
    if let Some(m) = s.ortho_set_cell(&mut wn.w, &v, r, c, &text).map_err(|e| e.0)? {
        st.notice = Some(m);
        return Ok(());
    }
    wn.w.has_changed = true;
    wn.edits.remove(&(r, c));
    let sel = wn.sel;
    let prev = wn.prev;
    refresh_keep(s, wn)?;
    wn.sel = sel;
    wn.prev = prev;
    if wn.w.show_sig_box {
        wn.sig.clear();
        save_sig(s, wn, r)?;
        show_sig(s, wn, r, false)?;
    }
    Ok(())
}
