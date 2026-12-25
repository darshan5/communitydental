//! Reports > User Query and Query Favorites: the User Query window (FormUserQuery), the favorites list
//! (FormQueryFavorites), its edit window (FormQueryEdit) and the query variables window (FormQueryParser).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::user_query::{self, Align, FillOptions, Lookups, QueryGrid, QueryResult, SetVar};
use cd_core::Session;
use cd_model::UserQuery;
use eframe::egui::{self, vec2, Button, TextEdit};

/// Where the favorites window's chosen query goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FavTarget {
    /// From the menu: ExecuteQueryFavorite (a User Query window with the query, run at once).
    Menu,
    /// From the User Query window's Favorites button.
    Window,
}

pub struct Win {
    pub title: String,
    pub text: String,
    pub raw: bool,
    pub numbered: bool,
    pub wrap: bool,
    pub align: Align,
    pub landscape: bool,
    pub admin: bool,
    pub result: Option<QueryResult>,
    pub grid: Option<QueryGrid>,
    pub lookups: Option<Lookups>,
    pub user_query: Option<UserQuery>,
    pub grid_title: String,
    pub sel: Option<usize>,
}

pub struct Favs {
    pub all: Vec<UserQuery>,
    pub search: String,
    pub admin: bool,
    pub sel: Option<usize>,
    pub show_text: bool,
    pub wrap_text: bool,
    pub target: FavTarget,
}

pub struct EditFav {
    pub q: UserQuery,
    pub is_new: bool,
    /// From the User Query window's Add To Favorites (its text and grid title follow the saved query).
    pub from_window: bool,
}

pub struct Parser {
    pub q: UserQuery,
    pub vars: Vec<SetVar>,
    pub values: Vec<String>,
    pub show_text: bool,
    pub target: FavTarget,
}

#[derive(Default)]
pub struct State {
    pub win: Option<Win>,
    pub favs: Option<Favs>,
    pub edit: Option<EditFav>,
    pub parser: Option<Parser>,
    pub notice: Option<String>,
    pub ask_delete: bool,
    /// Where Export last wrote (for tests).
    pub last_export: Option<std::path::PathBuf>,
}

fn btn(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, Button::new(text).min_size(vec2(96.0, 24.0))).clicked()
}

impl Win {
    fn new(admin: bool, raw: bool) -> Win {
        Win {
            title: String::new(),
            text: String::new(),
            raw,
            numbered: false,
            wrap: false,
            align: Align::Left,
            landscape: false,
            admin,
            result: None,
            grid: None,
            lookups: None,
            user_query: None,
            grid_title: String::new(),
            sel: None,
        }
    }

    fn options(&self) -> FillOptions {
        FillOptions { raw: self.raw, numbered: self.numbered, align: self.align, display_field_category: self.text.to_lowercase().contains("displayfield") }
    }

    /// FillForm: the grid again from the last result (logged each time, as 24.3).
    fn refill(&mut self, s: &mut Session) -> Result<(), String> {
        let Some(r) = &self.result else { return Ok(()) };
        if self.lookups.is_none() {
            self.lookups = Some(s.user_query_lookups().map_err(|e| e.0)?);
        }
        let opts = self.options();
        let g = s.user_query_fill(r, self.lookups.as_mut().unwrap(), &opts, &self.text).map_err(|e| e.0)?;
        self.grid = Some(g);
        self.sel = None;
        Ok(())
    }

    /// SubmitQueryThreaded: runs the text (checked unless already validated) and fills the grid.
    fn submit(&mut self, s: &mut Session, validated: bool) -> Result<(), String> {
        self.grid = None;
        self.result = None;
        match s.user_query_run(&self.text, validated) {
            Ok(r) => {
                self.result = Some(r);
                self.refill(s)
            }
            Err(e) => Err(e.0),
        }
    }
}

impl Main {
    /// Reports > User Query.
    pub(super) fn user_query_open(&mut self) -> Outcome<()> {
        let admin = self.session.user_query_menu().map_err(|e| e.0)?;
        if admin {
            if self.user_query.win.is_none() {
                let raw = self.session.db.pref("UserQueryDefaultRaw").ok().flatten().as_deref() == Some("1");
                self.user_query.win = Some(Win::new(true, raw));
            }
            return Ok(());
        }
        self.user_query_favs_open(FavTarget::Menu)
    }

    /// A report's query in the window (FormUserQuery(query, submitQueryOnLoad: true) with its title): the SQL is checked
    /// once (Db.IsSqlAllowed), then run.
    pub(super) fn user_query_open_with(&mut self, sql: String, title: String) -> Outcome<()> {
        let s = &mut self.session;
        let admin = s.user_query_admin().map_err(|e| e.0)?;
        let raw = s.db.pref("UserQueryDefaultRaw").ok().flatten().as_deref() == Some("1");
        let mut w = Win::new(admin, raw);
        w.text = sql;
        w.title = title.clone();
        w.grid_title = title;
        let r = match s.user_query_allowed(&w.text) {
            Err(e) => Err(e.0),
            Ok(false) => Err("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\nCommandQuery".into()),
            Ok(true) => w.submit(s, true),
        };
        self.user_query.win = Some(w);
        r
    }

    /// Reports > Query Favorites.
    pub(super) fn user_query_favorites(&mut self) -> Outcome<()> {
        self.session.user_query_favorites_menu().map_err(|e| e.0)?;
        self.user_query_favs_open(FavTarget::Menu)
    }

    fn user_query_favs_open(&mut self, target: FavTarget) -> Outcome<()> {
        let s = &mut self.session;
        let all = s.user_queries().map_err(|e| e.0)?;
        let admin = s.user_query_admin().map_err(|e| e.0)?;
        let mut f = Favs { all, search: String::new(), admin, sel: None, show_text: false, wrap_text: false, target };
        f.sel = if user_query::favorites_rows(&f.all, "", admin).is_empty() { None } else { Some(0) };
        self.user_query.favs = Some(f);
        Ok(())
    }

    /// A favorite chosen (after its variables when it asks for them).
    fn user_query_chosen(&mut self, q: UserQuery, target: FavTarget) -> Outcome<()> {
        let s = &mut self.session;
        match target {
            FavTarget::Window => {
                let Some(w) = self.user_query.win.as_mut() else { return Ok(()) };
                w.text = q.query_text.clone();
                w.title = q.description.clone();
                w.raw = q.default_format_raw;
                w.user_query = Some(q);
                w.submit(s, false)
            }
            FavTarget::Menu => {
                // ExecuteQueryFavorite: the log entry, then the window with the query, run as it opens (its SQL
                // checked once, then run as validated).
                s.user_query_accessed().map_err(|e| e.0)?;
                let admin = s.user_query_admin().map_err(|e| e.0)?;
                let w = self.user_query.win.get_or_insert_with(|| Win::new(admin, q.default_format_raw));
                w.text = q.query_text.clone();
                w.title = q.description.clone();
                w.raw = q.default_format_raw;
                w.user_query = Some(q);
                match s.user_query_allowed(&w.text) {
                    Err(e) => Err(e.0),
                    Ok(false) => Err("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\nCommandQuery".into()),
                    Ok(true) => w.submit(s, true),
                }
            }
        }
    }

    pub(super) fn user_query_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if let Some(m) = self.user_query.notice.clone() {
            egui::Modal::new(egui::Id::unique("uq_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    self.user_query.notice = None;
                }
            });
            return Ok(());
        }
        if self.user_query.ask_delete {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("uq_ask")).show(ctx, |ui| {
                ui.label("Delete Item?");
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                self.user_query.ask_delete = false;
                if a {
                    if let Err(e) = self.user_query_delete_selected() {
                        self.user_query.notice = Some(e);
                    }
                }
            }
            return Ok(());
        }
        if self.user_query.edit.is_some() {
            return self.user_query_edit_show(ctx);
        }
        if self.user_query.parser.is_some() {
            return self.user_query_parser_show(ctx);
        }
        if self.user_query.favs.is_some() {
            return self.user_query_favs_show(ctx);
        }
        self.user_query_win_show(ctx)
    }

    fn user_query_win_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = self.user_query.win.as_mut() else { return Ok(()) };
        let s = &mut self.session;
        let mut open = true;
        let (mut submit, mut refill, mut fav, mut add, mut export, mut print, mut preview, mut copy) = (false, false, false, false, None, false, false, false);
        let mut goto: Option<i64> = None;
        let max = ctx.content_rect().size() - vec2(40.0, 80.0);
        egui::Window::new("User Query").id(egui::Id::unique("user_query")).default_size([1000.0, 700.0]).max_size(max).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.add_enabled(
                        w.admin,
                        TextEdit::multiline(&mut w.text).font(egui::TextStyle::Monospace).desired_rows(7).desired_width(ui.available_width() - 260.0),
                    );
                });
                ui.vertical(|ui| {
                    add = btn(ui, "Add To Favorites", w.admin);
                    fav = btn(ui, "Favorites", true);
                    copy = btn(ui, "Copy", true);
                    submit = btn(ui, "Submit Query", true);
                });
                ui.vertical(|ui| {
                    ui.group(|ui| {
                        ui.label("Format");
                        if ui.radio_value(&mut w.raw, false, "Human-readable").changed() {
                            refill = true;
                        }
                        if ui.radio_value(&mut w.raw, true, "Raw").changed() {
                            refill = true;
                        }
                        refill |= ui.checkbox(&mut w.numbered, "Show Row Numbers").changed();
                        refill |= ui.checkbox(&mut w.wrap, "Enable word wrap").changed();
                        ui.horizontal(|ui| {
                            ui.label("Column Alignment");
                            let before = w.align;
                            egui::ComboBox::from_id_salt("uq_align").selected_text(format!("{:?}", w.align)).show_ui(ui, |ui| {
                                ui.selectable_value(&mut w.align, Align::Left, "Left");
                                ui.selectable_value(&mut w.align, Align::Right, "Right");
                                ui.selectable_value(&mut w.align, Align::Center, "Center");
                            });
                            refill |= before != w.align;
                        });
                    });
                });
            });
            ui.horizontal(|ui| {
                ui.label("Title");
                ui.add(TextEdit::singleline(&mut w.title).desired_width(320.0));
                ui.separator();
                ui.label("Print Orientation");
                ui.radio_value(&mut w.landscape, false, "Portrait");
                ui.radio_value(&mut w.landscape, true, "Landscape");
                print = btn(ui, "Print", true);
                preview = btn(ui, "Print Preview", true);
                if btn(ui, "Export .txt", true) {
                    export = Some("\t");
                }
                if btn(ui, "Export .csv", true) {
                    export = Some(",");
                }
            });
            if let Some(g) = &w.grid {
                ui.label(format!("Row Count: {}", g.row_count));
                let widths: Vec<f32> = (0..g.columns.len())
                    .map(|i| {
                        let longest = g.rows.iter().map(|r| r.cells.get(i).map_or(0, |c| c.chars().count())).max().unwrap_or(0).max(g.columns[i].heading.chars().count());
                        (longest as f32 * 7.0 + 10.0).min(400.0)
                    })
                    .collect();
                let mut grid = Grid::new(&w.grid_title, &[]);
                grid.columns = g.columns.iter().zip(&widths).map(|(c, wd)| cd_core::grid::GridColumn { heading: c.heading.clone(), width: *wd }).collect();
                for r in &g.rows {
                    grid.rows.push(cd_core::grid::GridRow { cells: cells(r.cells.clone()), ..Default::default() });
                }
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    let total: f32 = widths.iter().sum::<f32>() + 40.0;
                    ui.set_min_width(total.max(ui.available_width()));
                    let resp = widgets::grid(ui, "uq_grid", &grid, w.sel);
                    if let Some(i) = resp.clicked {
                        w.sel = Some(i);
                    }
                    if g.has_pat_num {
                        if let Some(i) = w.sel {
                            ui.horizontal(|ui| {
                                if ui.button("Go To Patient").clicked() {
                                    goto = g.rows.get(i).and_then(|r| r.pat_num.as_ref()).and_then(|p| p.parse().ok());
                                }
                            });
                        }
                    }
                });
            }
        });
        if copy {
            ctx.copy_text(w.text.clone());
        }
        let mut err: Option<String> = None;
        if submit {
            if let Err(e) = w.submit(s, false) {
                err = Some(e);
            }
        } else if refill {
            if let Err(e) = w.refill(s) {
                err = Some(e);
            }
        }
        if let Some(delim) = export {
            match &w.grid {
                None => err = Some("Please run query first".into()),
                Some(g) => {
                    let name = user_query::export_file_name(w.user_query.as_ref().map_or("", |q| q.file_name.as_str()), &w.title);
                    let dir = s.db.pref("ExportPath").ok().flatten().filter(|d| !d.is_empty() && std::path::Path::new(d).is_dir()).map(std::path::PathBuf::from);
                    let dir = dir.unwrap_or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Documents")).unwrap_or_else(std::env::temp_dir));
                    let ext = if delim == "\t" { "txt" } else { "csv" };
                    let file = if name.to_lowercase().ends_with(&format!(".{ext}")) { name } else { format!("{name}.{ext}") };
                    let path = dir.join(file);
                    match std::fs::write(&path, user_query::export_text(g, delim)) {
                        Ok(()) => {
                            self.user_query.last_export = Some(path.clone());
                            err = Some(format!("File created successfully\n{}", path.display()));
                        }
                        Err(_) => err = Some("File in use by another program.  Close and try again.".into()),
                    }
                }
            }
        }
        if print || preview {
            match &w.grid {
                None => err = Some(if print { "No report to print. Please run a query." } else { "No report to preview. Please run a query." }.into()),
                Some(g) => {
                    let title = if w.title.is_empty() { "User Query".to_string() } else { w.title.clone() };
                    let doc = user_query::print_doc(g, &w.title, s.today(), w.landscape);
                    if preview {
                        let path = std::env::temp_dir().join("UserQueryPreview.pdf");
                        let bytes = cd_core::sheets_print::pdf::write(&doc, &title);
                        if let Err(e) = std::fs::write(&path, bytes).map_err(|e| e.to_string()).and_then(|_| super::printing::open_file(&path.to_string_lossy())) {
                            err = Some(e);
                        }
                    } else {
                        let r = super::printing::check().and_then(|_| {
                            let target = s.print_target(0, &super::printing::installed()).map_err(|e| e.0)?;
                            let t = w.title.clone();
                            let mut log = || s.user_query_print_log(&t).map_err(|e| e.0);
                            super::printing::print(&doc, &format!("{title} printed"), 1, &target, super::printing::Paper { size: None, landscape: w.landscape }, &mut log)
                        });
                        if let Err(e) = r {
                            err = Some(e);
                        }
                    }
                }
            }
        }
        if add {
            let raw = s.db.pref("UserQueryDefaultRaw").ok().flatten().as_deref() == Some("1");
            let q = UserQuery { query_text: w.text.clone(), is_prompt_setup: true, default_format_raw: raw, ..Default::default() };
            self.user_query.edit = Some(EditFav { q, is_new: true, from_window: true });
        }
        if !open {
            self.user_query.win = None;
        }
        if let Some(e) = err {
            self.user_query.notice = Some(e);
        }
        if fav {
            self.user_query_favs_open(FavTarget::Window)?;
        }
        if let Some(p) = goto {
            self.select_patient_num(p)?;
        }
        Ok(())
    }

    fn user_query_favs_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(f) = self.user_query.favs.as_mut() else { return Ok(()) };
        let mut open = true;
        let (mut ok, mut cancel, mut edit, mut new, mut delete, mut toggle) = (false, false, false, false, false, false);
        let shown: Vec<UserQuery> = user_query::favorites_rows(&f.all, &f.search, f.admin).into_iter().cloned().collect();
        egui::Window::new("User Query Favorites").id(egui::Id::unique("uq_favs")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(450.0);
                    ui.label("Search:");
                    if ui.add(TextEdit::singleline(&mut f.search).desired_width(440.0)).changed() {
                        f.sel = Some(0);
                    }
                    let cols: Vec<(&str, f32)> = if f.admin { vec![("Query", 350.0), ("Released", 55.0)] } else { vec![("Query", 350.0)] };
                    let mut g = Grid::new("", &cols);
                    for q in &shown {
                        let mut c = vec![q.description.clone()];
                        if f.admin {
                            c.push(if q.is_released { "X".into() } else { String::new() });
                        }
                        g.rows.push(cd_core::grid::GridRow { cells: cells(c), ..Default::default() });
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(445.0, 420.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let r = widgets::grid(&mut child, "uq_favs_grid", &g, f.sel.filter(|i| *i < shown.len()));
                    if let Some(i) = r.clicked {
                        f.sel = Some(i);
                    }
                    if let Some(i) = r.double_clicked {
                        f.sel = Some(i);
                        ok = true;
                    }
                    ui.horizontal(|ui| {
                        delete = btn(ui, "Delete", f.admin);
                        if f.admin {
                            let mut rel = f.sel.and_then(|i| shown.get(i)).is_some_and(|q| q.is_released);
                            if ui.add_enabled(f.sel.is_some_and(|i| i < shown.len()), egui::Checkbox::new(&mut rel, "Released")).changed() {
                                toggle = true;
                            }
                        }
                        edit = btn(ui, "Edit", f.admin);
                        new = btn(ui, "New", f.admin);
                    });
                });
                if f.show_text {
                    ui.vertical(|ui| {
                        ui.checkbox(&mut f.wrap_text, "Wrap Text");
                        let mut text = f.sel.and_then(|i| shown.get(i)).map(|q| q.query_text.replace('\n', "\r\n")).unwrap_or_default();
                        egui::ScrollArea::both().max_height(460.0).show(ui, |ui| {
                            let te = TextEdit::multiline(&mut text).font(egui::TextStyle::Monospace).interactive(false).desired_width(if f.wrap_text { 600.0 } else { f32::INFINITY });
                            ui.add(te);
                        });
                    });
                }
            });
            ui.horizontal(|ui| {
                if ui.button(if f.show_text { "Hide Text <" } else { "Show Text >" }).clicked() {
                    f.show_text = !f.show_text;
                }
                ok |= btn(ui, "OK", true);
                cancel = btn(ui, "Cancel", true);
            });
        });
        let chosen = f.sel.and_then(|i| shown.get(i)).cloned();
        let target = f.target;
        if !open || cancel {
            self.user_query.favs = None;
            return Ok(());
        }
        let s = &mut self.session;
        if toggle {
            if let Some(mut q) = chosen.clone() {
                s.user_query_toggle_released(&mut q).map_err(|e| e.0)?;
                f.all = s.user_queries().map_err(|e| e.0)?;
            }
        }
        if delete {
            if chosen.is_none() {
                self.user_query.notice = Some("Please select an item first.".into());
            } else {
                self.user_query.ask_delete = true;
            }
            return Ok(());
        }
        if edit {
            match chosen {
                None => self.user_query.notice = Some("Please select an item first.".into()),
                Some(q) => self.user_query.edit = Some(EditFav { q, is_new: false, from_window: false }),
            }
            return Ok(());
        }
        if new {
            let raw = s.db.pref("UserQueryDefaultRaw").ok().flatten().as_deref() == Some("1");
            self.user_query.edit = Some(EditFav { q: UserQuery { is_prompt_setup: true, default_format_raw: raw, ..Default::default() }, is_new: true, from_window: false });
            return Ok(());
        }
        if ok {
            let Some(q) = chosen else {
                self.user_query.notice = Some("Please select an item first.".into());
                return Ok(());
            };
            self.user_query.favs = None;
            if user_query::needs_prompt(&q) {
                let vars = user_query::query_vars(&q.query_text);
                let values = vars.iter().map(|v| v.value.clone()).collect();
                self.user_query.parser = Some(Parser { q, vars, values, show_text: false, target });
                return Ok(());
            }
            return self.user_query_chosen(q, target);
        }
        Ok(())
    }

    fn user_query_delete_selected(&mut self) -> Outcome<()> {
        let Some(f) = self.user_query.favs.as_mut() else { return Ok(()) };
        let shown: Vec<UserQuery> = user_query::favorites_rows(&f.all, &f.search, f.admin).into_iter().cloned().collect();
        let Some(q) = f.sel.and_then(|i| shown.get(i)).cloned() else { return Ok(()) };
        let s = &mut self.session;
        s.user_query_delete(&q).map_err(|e| e.0)?;
        f.all = s.user_queries().map_err(|e| e.0)?;
        f.sel = Some(0);
        Ok(())
    }

    fn user_query_edit_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(e) = self.user_query.edit.as_mut() else { return Ok(()) };
        let mut open = true;
        let (mut save, mut cancel) = (false, false);
        egui::Window::new("Edit Favorite").id(egui::Id::unique("uq_edit")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("uq_edit_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("Title");
                ui.add(TextEdit::singleline(&mut e.q.description).desired_width(560.0));
                ui.end_row();
                ui.label("Query Text");
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    ui.add(TextEdit::multiline(&mut e.q.query_text).font(egui::TextStyle::Monospace).desired_rows(14).desired_width(560.0));
                });
                ui.end_row();
                ui.label("Export File Name");
                ui.add(TextEdit::singleline(&mut e.q.file_name).desired_width(260.0));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut e.q.is_released, "Released");
                ui.checkbox(&mut e.q.is_prompt_setup, "Prompt for SET statements");
                ui.group(|ui| {
                    ui.label("Format");
                    ui.radio_value(&mut e.q.default_format_raw, false, "Human-readable");
                    ui.radio_value(&mut e.q.default_format_raw, true, "Raw");
                });
            });
            ui.horizontal(|ui| {
                save = btn(ui, "Save", true);
                cancel = btn(ui, "Cancel", true);
            });
        });
        if !open || cancel {
            self.user_query.edit = None;
            return Ok(());
        }
        if save {
            let s = &mut self.session;
            let is_new = e.is_new;
            if let Err(er) = s.user_query_save(&mut e.q, is_new) {
                self.user_query.notice = Some(er.0);
                return Ok(());
            }
            let e = self.user_query.edit.take().unwrap();
            if e.from_window {
                if let Some(w) = self.user_query.win.as_mut() {
                    w.text = e.q.query_text.clone();
                    w.grid_title = e.q.description.clone();
                }
            }
            if let Some(f) = self.user_query.favs.as_mut() {
                f.all = self.session.user_queries().map_err(|e| e.0)?;
            }
        }
        Ok(())
    }

    fn user_query_parser_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(p) = self.user_query.parser.as_mut() else { return Ok(()) };
        let mut open = true;
        let mut ok = false;
        let mut left: Option<usize> = None;
        egui::Window::new(format!("Query Variables - {}", p.q.description)).id(egui::Id::unique("uq_parser")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("uq_vars").striped(true).num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                ui.strong("Variable");
                ui.strong("Value");
                ui.end_row();
                for (i, v) in p.vars.iter().enumerate() {
                    ui.add_sized([200.0, 20.0], egui::Label::new(&v.variable));
                    let r = ui.add(TextEdit::singleline(&mut p.values[i]).desired_width(200.0));
                    if r.lost_focus() {
                        left = Some(i);
                    }
                    ui.end_row();
                }
            });
            if ui.button(if p.show_text { "Hide Text" } else { "Show Text" }).clicked() {
                p.show_text = !p.show_text;
            }
            if p.show_text {
                ui.label("Query Text:");
                let mut t = p.q.query_text.clone();
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    ui.add(TextEdit::multiline(&mut t).font(egui::TextStyle::Monospace).interactive(false).desired_width(560.0));
                });
            }
            ok = btn(ui, "OK", true);
        });
        // CellLeave: the typed value goes into the query text (clicking OK leaves the cell too).
        if ok && left.is_none() {
            left = (0..p.vars.len()).find(|i| p.values[*i] != p.vars[*i].value);
        }
        if let Some(i) = left {
            match user_query::query_var_set(&p.q.query_text, &p.vars[i], &p.values[i]) {
                Err(m) => {
                    p.values[i] = p.vars[i].value.clone();
                    self.user_query.notice = Some(m);
                    return Ok(());
                }
                Ok(None) => {}
                Ok(Some((text, nv))) => {
                    let old_stmt = p.vars[i].stmt.clone();
                    p.q.query_text = text;
                    p.values[i] = nv.value.clone();
                    for v in p.vars.iter_mut().filter(|v| v.stmt == old_stmt) {
                        v.stmt = nv.stmt.clone();
                    }
                    p.vars[i] = nv;
                }
            }
        }
        if !open {
            self.user_query.parser = None;
            return Ok(());
        }
        if ok {
            let p = self.user_query.parser.take().unwrap();
            return self.user_query_chosen(p.q, p.target);
        }
        Ok(())
    }
}
