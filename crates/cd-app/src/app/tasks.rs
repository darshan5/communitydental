//! Manage > Tasks: the task control (tabs, the lists opened, the grid of lists and tasks with its right-click menu)
//! and the windows it opens: Task (with its notes, Send To and patient pick), Task List and Options.
use super::shell::Main;
use super::Outcome;
use cd_core::tasks::{TaskRow, TaskTab, TaskView};
use cd_core::tasks_edit::{TaskClip, TaskEdit, TaskListEdit, REMINDER_TYPES};
use cd_core::Session;
use cd_model::{Def, Patient, TaskDateType, TaskList, TaskObjectType};
use eframe::egui::{self, vec2, Align2, Button, Color32, ComboBox, FontId, RichText, Sense, Stroke, TextEdit};

/// A question waiting for OK.
#[derive(Clone, Copy)]
enum Ask {
    DeleteTask(i64),
    DeleteList(i64),
    Archive(i64),
}

#[derive(Clone, Copy, PartialEq)]
enum EditAsk {
    Delete,
    ReadOnlySave,
    NoteDelete(i64),
}

pub(super) struct NoteForm {
    num: Option<i64>,
    when: String,
    user: String,
    pub(super) text: String,
}

struct SendForm {
    include_all: bool,
    choices: Vec<(TaskList, String)>,
    selected: Vec<usize>,
    multi: bool,
}

#[derive(Default)]
struct PatPick {
    text: String,
    found: Vec<Patient>,
    selected: Option<usize>,
}

/// An open Task window (24.3 lets several stay open).
pub(super) struct TaskEditWin {
    id: u64,
    pub(super) e: TaskEdit,
    /// The user Reply sends to (0: no Reply button), worked out when the window opens.
    reply_to: Option<(i64, String)>,
    /// The note being written for Reply (the window then goes to the reply-to user's inbox).
    reply_note: bool,
    /// FormTaskHist's rows, while it is open.
    hist: Option<Vec<[String; 4]>>,
    /// The attachment box (text, label), loaded when the window first shows and after the attachments change.
    attach_label: Option<(String, String)>,
    /// FormTaskAttachments, while open.
    attach: Option<AttachWin>,
    /// FrmAutoNoteCompose, while open: for the description (appended, or Edit Auto Note replacing it) or the note.
    compose: Option<(ComposeFor, super::auto_note_compose::ComposeWin)>,
    /// Change User: the simple switch log on (user name, password).
    change_user: Option<(String, String)>,
    pub(super) note: Option<NoteForm>,
    send: Option<SendForm>,
    pick: Option<PatPick>,
    ask: Option<EditAsk>,
    error: Option<String>,
}

/// What the auto note being composed is for.
#[derive(Clone, Copy, PartialEq)]
enum ComposeFor {
    /// butAutoNote: appended to the description.
    Append,
    /// ButEditAutoNote: the description's prompts answered, the description replaced.
    Edit,
    /// The note window's Auto Note: appended to the note.
    Note,
}

/// FormTaskAttachments: the grid, whether anything changed, and FormTaskAttachmentEdit over it.
struct AttachWin {
    list: Vec<cd_model::TaskAttachment>,
    changed: bool,
    read_only: bool,
    edit: Option<cd_core::task_attach::AttachEdit>,
    /// The delete question showing (its text).
    ask_delete: Option<String>,
    msg: Option<String>,
}

struct OptionsForm {
    sort_appt: bool,
    show_done: bool,
    since: String,
    show_archived: bool,
    collapsed: bool,
    sound: bool,
}

/// FrmTaskFilter: clinics or regions (none picked: All), dates, and the patient.
pub(super) struct FilterForm {
    clinics: Vec<(i64, String)>,
    regions: Vec<(i64, String)>,
    pick_clinics: Vec<i64>,
    pick_regions: Vec<i64>,
    start: String,
    end: String,
    /// 0 all patients, 1 the patient in the main window, 2 the selected task's patient.
    pat_mode: u8,
    main_pat: i64,
    task_pat: i64,
}

/// FormTaskSearch: the boxes (dates as typed) and the rows found.
pub(super) struct SearchForm {
    users: Vec<(i64, String)>,
    /// 0 All, 1 Me, else users[i - 2].
    user: usize,
    priorities: Vec<(i64, String)>,
    /// 0 All, else priorities[i - 1].
    priority: usize,
    task_list: String,
    task_nums: String,
    pat_num: String,
    created_from: String,
    created_to: String,
    completed_from: String,
    completed_to: String,
    including: String,
    excluding: String,
    notes: bool,
    completed: bool,
    attachments: bool,
    limit: bool,
    rows: Vec<cd_core::task_search::TaskSearchRow>,
    error: Option<String>,
}

pub(super) struct TasksState {
    /// Search, while open.
    search: Option<SearchForm>,
    /// Manage Blocks (FormTaskListBlocks), while open.
    pub(super) blocks: Option<cd_core::task_blocks::TaskBlocks>,
    /// The date box's text while being typed (the dated tabs).
    date_text: Option<String>,
    filter_form: Option<FilterForm>,
    filter_shown: bool,
    pub(super) view: TaskView,
    tabs: Vec<TaskTab>,
    selected: Option<usize>,
    clip: TaskClip,
    pub(super) edits: Vec<TaskEditWin>,
    next_id: u64,
    list_edit: Option<TaskListEdit>,
    options: Option<OptionsForm>,
    ask: Option<Ask>,
    pub(super) error: Option<String>,
    priorities: Vec<Def>,
    tracked: bool,
}

/// What a click in the grid asked for.
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Open(usize),
    Cell(usize, usize),
    Edit(usize),
    Done(usize),
    Cut(usize),
    Copy(usize),
    Paste,
    Delete(usize),
    Subscribe(usize),
    Unsubscribe(usize),
    SendToMe(usize),
    GoTo(usize),
    MarkRead(usize),
    Priority(usize, i64),
    Archive(usize),
    Unarchive(usize),
}

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// The status icon: a folder for a list (orange with new tasks), a box for a task (checked when done, starred when new).
fn draw_icon(p: &egui::Painter, r: egui::Rect, icon: u8) {
    let c = r.center();
    match icon {
        0 | 3 => {
            let fill = if icon == 3 { Color32::from_rgb(255, 165, 0) } else { Color32::from_rgb(230, 200, 110) };
            let body = egui::Rect::from_center_size(c + vec2(0.0, 1.0), vec2(12.0, 8.0));
            p.rect_filled(egui::Rect::from_min_size(body.min - vec2(0.0, 2.0), vec2(5.0, 3.0)), 1.0, fill);
            p.rect_filled(body, 1.0, fill);
            p.rect_stroke(body, 1.0, Stroke::new(0.8, Color32::from_gray(120)), egui::StrokeKind::Inside);
        }
        _ => {
            let b = egui::Rect::from_center_size(c, vec2(11.0, 11.0));
            p.rect_filled(b, 1.0, if icon == 4 { Color32::from_rgb(255, 245, 160) } else { Color32::WHITE });
            p.rect_stroke(b, 1.0, Stroke::new(1.0, Color32::from_gray(90)), egui::StrokeKind::Inside);
            if icon == 1 {
                p.line_segment([b.left_center() + vec2(2.0, 0.0), b.center_bottom() - vec2(0.0, 2.5)], Stroke::new(1.6, Color32::DARK_GREEN));
                p.line_segment([b.center_bottom() - vec2(0.0, 2.5), b.right_top() + vec2(-2.0, 2.0)], Stroke::new(1.6, Color32::DARK_GREEN));
            }
            if icon == 4 {
                p.circle_filled(c, 2.2, Color32::from_rgb(200, 120, 0));
            }
        }
    }
}

impl TasksState {
    /// The grid's columns for the tab, as 24.3 adds them.
    fn columns(&self) -> Vec<(&'static str, f32)> {
        let v = &self.view;
        let mut c = vec![("", 20.0)];
        if v.tab == TaskTab::UserNew && !self.tracked {
            c.push(("Read", 38.0));
        }
        if matches!(v.tab, TaskTab::UserNew | TaskTab::OpenTickets | TaskTab::PatientTickets) {
            c.push(("Task List", 90.0));
        }
        c.push(("+/-", 22.0));
        c.push(("Att", 30.0));
        c.push(("Description", 0.0));
        c
    }

    fn expand_col(&self) -> usize {
        self.columns().iter().position(|c| c.0 == "+/-").unwrap_or(1)
    }

    fn cells(&self, r: &TaskRow) -> Vec<String> {
        let mut out = vec![String::new()];
        for (name, _) in self.columns().iter().skip(1) {
            out.push(match *name {
                "Read" => if r.task.is_some() { "read".into() } else { String::new() },
                "Task List" => r.parent.clone(),
                "+/-" => r.expand.clone(),
                "Att" => if r.attachment { "X".into() } else { String::new() },
                _ => r.text.replace("\r\n", "\n").replace('\u{22EE}', "..."),
            });
        }
        out
    }

    /// Draws the grid; returns what was clicked or chosen from the right-click menu.
    fn grid(&self, ui: &mut egui::Ui, height: f32) -> Option<Act> {
        let mut act: Option<Act> = None;
        let cols = self.columns();
        let width = ui.available_width();
        let fixed: f32 = cols.iter().map(|c| c.1).sum();
        let widths: Vec<f32> = cols.iter().map(|c| if c.1 == 0.0 { (width - fixed - 14.0).max(120.0) } else { c.1 }).collect();
        let font = FontId::proportional(13.0);
        // Header.
        let (hr, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(hr, 0.0, Color32::from_rgb(223, 234, 245));
        let mut x = hr.left();
        for (i, (name, _)) in cols.iter().enumerate() {
            p.text(egui::pos2(x + 4.0, hr.center().y), Align2::LEFT_CENTER, *name, FontId::proportional(12.5), Color32::from_gray(30));
            x += widths[i];
            p.line_segment([egui::pos2(x, hr.top()), egui::pos2(x, hr.bottom())], Stroke::new(0.5, Color32::from_gray(180)));
        }
        let priorities = &self.priorities;
        egui::ScrollArea::vertical().id_salt("task_grid_scroll").max_height(height).auto_shrink([false, false]).show(ui, |ui| {
            for (ri, row) in self.view.rows.iter().enumerate() {
                let cells = self.cells(row);
                let desc_w = *widths.last().unwrap() - 8.0;
                let galley = ui.painter().layout(cells.last().cloned().unwrap_or_default(), font.clone(), Color32::BLACK, desc_w);
                let h = (galley.size().y + 6.0).max(20.0);
                let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::click());
                let p = ui.painter();
                let selected = self.selected == Some(ri);
                let back = if selected { Color32::from_rgb(186, 214, 245) } else { row.color.map(rgb).unwrap_or(Color32::WHITE) };
                p.rect_filled(rect, 0.0, back);
                let mut x = rect.left();
                for (ci, text) in cells.iter().enumerate() {
                    let cell = egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(widths[ci], h));
                    if ci == 0 {
                        draw_icon(p, egui::Rect::from_min_size(cell.min, vec2(widths[0], 20.0)), row.icon);
                    } else if ci == cells.len() - 1 {
                        p.galley(cell.min + vec2(4.0, 3.0), galley.clone(), Color32::BLACK);
                    } else {
                        let centered = matches!(cols[ci].0, "+/-" | "Att" | "Read");
                        let pos = if centered { egui::pos2(cell.center().x, cell.top() + 10.0) } else { egui::pos2(cell.left() + 4.0, cell.top() + 10.0) };
                        p.text(pos, if centered { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER }, text, font.clone(), Color32::BLACK);
                    }
                    x += widths[ci];
                    p.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], Stroke::new(0.5, Color32::from_gray(200)));
                }
                p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(0.5, Color32::from_gray(200)));
                let col_at = |px: f32| -> usize {
                    let mut x = rect.left();
                    for (i, w) in widths.iter().enumerate() {
                        x += w;
                        if px < x {
                            return i;
                        }
                    }
                    widths.len() - 1
                };
                if resp.double_clicked() {
                    let c = resp.interact_pointer_pos().map_or(cols.len() - 1, |p| col_at(p.x));
                    act = Some(if row.list.is_some() { Act::Open(ri) } else { Act::Cell(ri, c + 1000) });
                } else if resp.clicked() {
                    let c = resp.interact_pointer_pos().map_or(cols.len() - 1, |p| col_at(p.x));
                    act = Some(if row.list.is_some() { Act::Open(ri) } else { Act::Cell(ri, c) });
                }
                let is_list = row.list.is_some();
                let is_pat = row.task.as_ref().is_some_and(|t| t.object_type == TaskObjectType::Patient && t.key_num != 0);
                let archived = row.list.as_ref().is_some_and(|l| l.task_list_status.0 == 1);
                resp.context_menu(|ui| {
                    let mut pick = |ui: &mut egui::Ui, label: &str, a: Act| {
                        if ui.button(label).clicked() {
                            act = Some(a);
                            ui.close();
                        }
                    };
                    if !is_list {
                        pick(ui, "Done (affects all users)", Act::Done(ri));
                    }
                    pick(ui, "Edit", Act::Edit(ri));
                    ui.separator();
                    pick(ui, "Cut", Act::Cut(ri));
                    pick(ui, "Copy", Act::Copy(ri));
                    pick(ui, "Paste", Act::Paste);
                    pick(ui, "Delete", Act::Delete(ri));
                    ui.separator();
                    if is_list {
                        pick(ui, "Subscribe", Act::Subscribe(ri));
                        pick(ui, "Unsubscribe", Act::Unsubscribe(ri));
                        if archived {
                            pick(ui, "Unarchive", Act::Unarchive(ri));
                        } else {
                            pick(ui, "Archive", Act::Archive(ri));
                        }
                    } else {
                        pick(ui, "Send to Me", Act::SendToMe(ri));
                        if is_pat {
                            pick(ui, "Go To", Act::GoTo(ri));
                        }
                        pick(ui, "Mark as Read", Act::MarkRead(ri));
                        ui.menu_button("Set Priority", |ui| {
                            for d in priorities {
                                if ui.button(&d.item_name).clicked() {
                                    act = Some(Act::Priority(ri, d.def_num));
                                    ui.close();
                                }
                            }
                        });
                    }
                });
            }
            // The empty space below: right-click to paste.
            let rest = ui.available_height().max(40.0);
            let (_, resp) = ui.allocate_exact_size(vec2(width, rest), Sense::click());
            resp.context_menu(|ui| {
                if ui.button("Paste").clicked() {
                    act = Some(Act::Paste);
                    ui.close();
                }
            });
        });
        act
    }
}

fn modal_ok_cancel(ctx: &egui::Context, id: &str, text: &str, ok: &str) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_max_width(440.0);
        ui.label(text);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(Button::new(ok).min_size(vec2(75.0, 24.0))).clicked() {
                answer = Some(true);
            }
            if ui.add(Button::new(if ok == "Yes" { "No" } else { "Cancel" }).min_size(vec2(75.0, 24.0))).clicked() {
                answer = Some(false);
            }
        });
    });
    answer
}

impl TaskEditWin {
    #[cfg(test)]
    pub(super) fn for_test(e: TaskEdit) -> Self {
        Self::new(9999, e)
    }

    fn new(id: u64, e: TaskEdit) -> Self {
        TaskEditWin { id, e, reply_to: None, reply_note: false, hist: None, attach_label: None, attach: None, compose: None, change_user: None, note: None, send: None, pick: None, ask: None, error: None }
    }
}

/// What a Task window asked for this frame.
enum EditAct {
    None,
    Save,
    Cancel,
    Delete,
    AddNote,
    OpenNote(usize),
    NoteSave,
    NoteDelete,
    SendOpen,
    Send(Vec<i64>),
    ObjectType(TaskObjectType),
    PickSearch,
    Pick(i64),
    Copy,
    GoTo,
    NowEntry,
    NowFinished,
    Reply,
    History,
    Attachments,
    ChangeUserOpen,
    ChangeUser(String, String),
}

/// FrmAutoNoteCompose over a Task window (or its note window): Auto Note appends the completed note; Edit Auto Note
/// opens with the description and replaces it.
fn show_task_compose(ctx: &egui::Context, s: &mut cd_core::Session, w: &mut TaskEditWin) {
    let Some((target, cw)) = w.compose.as_mut() else { return };
    let target = *target;
    if !cw.started {
        cw.started = true;
        let start = if target == ComposeFor::Edit { w.e.descript.clone() } else { String::new() };
        match s.auto_note_compose_open(&start) {
            Ok(c) => cw.c = c,
            Err(e) => {
                w.error = Some(e.0);
                w.compose = None;
                return;
            }
        }
    }
    let done = match super::auto_note_compose::show(ctx, cw) {
        super::auto_note_compose::Closed::Open => return,
        super::auto_note_compose::Closed::Saved(t) => Some(t),
        super::auto_note_compose::Closed::Cancelled => None,
    };
    if let Err(e) = s.auto_note_compose_close(&cw.c) {
        w.error = Some(e.0);
    }
    w.compose = None;
    if let Some(t) = done {
        match target {
            ComposeFor::Append => w.e.descript.push_str(&t),
            ComposeFor::Edit => w.e.descript = t,
            ComposeFor::Note => {
                if let Some(n) = &mut w.note {
                    n.text.push_str(&t);
                }
            }
        }
    }
}

/// FormTaskAttachments over a Task window (the Task window waits beneath it).
fn show_attachments(ctx: &egui::Context, s: &mut cd_core::Session, w: &mut TaskEditWin) {
    let task = w.e.task.clone();
    let task_is_new = w.e.is_new;
    let Some(a) = &mut w.attach else { return };
    let (mut add, mut open_row, mut close) = (false, None, false);
    if a.edit.is_none() {
        egui::Modal::new(egui::Id::unique(("task_att", w.id))).show(ctx, |ui| {
            ui.set_min_width(600.0);
            ui.label(RichText::new("Task Attachments").strong().size(15.0));
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                egui::Grid::new(("task_att_g", w.id)).num_columns(2).striped(true).min_col_width(50.0).show(ui, |ui| {
                    ui.strong("Doc");
                    ui.strong("Description");
                    ui.end_row();
                    for (i, r) in cd_core::task_attach::attachment_rows(&a.list).iter().enumerate() {
                        ui.vertical_centered(|ui| ui.label(&r[0]));
                        if ui.add(egui::Label::new(&r[1]).sense(Sense::click())).double_clicked() {
                            open_row = Some(i);
                        }
                        ui.end_row();
                    }
                });
            });
            if let Some(m) = &a.msg {
                ui.colored_label(Color32::DARK_RED, m);
            }
            ui.horizontal(|ui| {
                add = ui.add_enabled(!a.read_only, Button::new("Add")).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
    }
    if add {
        a.msg = None;
        match s.task_attach_can_add(&task) {
            Ok(Some(m)) => a.msg = Some(m.trim_end().to_string()),
            Ok(None) => match s.task_attach_edit_open(&task, task_is_new, None, false) {
                Ok((e, _)) => a.edit = Some(e),
                Err(e) => a.msg = Some(e.0),
            },
            Err(e) => a.msg = Some(e.0),
        }
    }
    if let Some(i) = open_row {
        a.msg = None;
        match s.task_attach_edit_open(&task, task_is_new, a.list.get(i).cloned(), a.read_only) {
            Ok((e, m)) => {
                a.edit = Some(e);
                a.msg = m;
            }
            Err(e) => a.msg = Some(e.0),
        }
    }
    let mut done = false;
    if let Some(e) = &mut a.edit {
        let (mut save, mut delete, mut cancel) = (false, false, false);
        egui::Modal::new(egui::Id::unique(("task_att_e", w.id))).show(ctx, |ui| {
            ui.set_min_width(460.0);
            ui.label(RichText::new("Task Attachment").strong().size(15.0));
            let editable = e.can_edit && !e.read_only;
            egui::Grid::new(("task_att_eg", w.id)).num_columns(2).show(ui, |ui| {
                ui.label("Task Num");
                ui.label(task.task_num.to_string());
                ui.end_row();
                ui.label("Doc Num");
                ui.horizontal(|ui| {
                    ui.label(&e.doc_text);
                    ui.add_enabled(false, Button::new("Attach")).on_disabled_hover_text("Picking a patient image is not built yet in this program.");
                    ui.add_enabled(false, Button::new("Import")).on_disabled_hover_text("Importing a document is not built yet in this program.");
                    ui.add_enabled(false, Button::new("View Doc")).on_disabled_hover_text("Not built yet.");
                });
                ui.end_row();
                ui.label("Description");
                ui.add_enabled(editable, TextEdit::singleline(&mut e.description).desired_width(320.0));
                ui.end_row();
                ui.label("Text");
                if editable {
                    ui.add(TextEdit::multiline(&mut e.text_value).desired_width(320.0).desired_rows(5));
                } else {
                    ui.add(TextEdit::multiline(&mut e.text_value.as_str()).desired_width(320.0).desired_rows(5));
                }
                ui.end_row();
            });
            if let Some(m) = &a.msg {
                ui.colored_label(Color32::DARK_RED, m);
            }
            ui.horizontal(|ui| {
                delete = ui.add_enabled(editable, Button::new("Delete")).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    save = ui.add_enabled(editable, Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if save {
            match s.task_attach_save(&task, e) {
                Ok(()) => {
                    a.changed = true;
                    done = true;
                }
                Err(err) => a.msg = Some(err.0),
            }
        } else if delete {
            match s.task_attach_delete_question(&task, e) {
                Ok(None) => done = true,
                Ok(Some(q)) => a.ask_delete = Some(q),
                Err(err) => a.msg = Some(err.0),
            }
        } else if cancel {
            done = true;
            a.msg = None;
        }
        if let Some(q) = a.ask_delete.clone() {
            let (mut yes, mut no) = (false, false);
            egui::Modal::new(egui::Id::unique(("task_att_q", w.id))).show(ctx, |ui| {
                ui.label(q.trim_end());
                ui.horizontal(|ui| {
                    yes = ui.button("Yes").clicked();
                    no = ui.button("No").clicked();
                });
            });
            if yes {
                a.ask_delete = None;
                match s.task_attach_delete(e) {
                    Ok(()) => {
                        a.changed = true;
                        done = true;
                    }
                    Err(err) => a.msg = Some(err.0),
                }
            } else if no {
                a.ask_delete = None;
            }
        }
    }
    if done {
        a.edit = None;
        if let Ok(list) = s.task_attachments(task.task_num) {
            a.list = list;
        }
    }
    if close {
        let changed = a.changed;
        w.attach = None;
        if changed {
            let list = s.task_attachments(task.task_num).unwrap_or_default();
            w.attach_label = Some(cd_core::task_attach::attachments_text(&list));
            if let Err(e) = s.task_attach_changed(task.task_num) {
                w.error = Some(e.0);
            }
        }
    }
}

/// Reply's last step: the task moved to the inbox and saved; the window closes.
fn return_reply(s: &mut cd_core::Session, w: &mut TaskEditWin, to: i64, closed: &mut Vec<u64>) -> Result<(), cd_core::Error> {
    s.task_edit_reply(&mut w.e, to).map(|_| closed.push(w.id))
}

fn show_edit(ctx: &egui::Context, w: &mut TaskEditWin) -> EditAct {
    let mut act = EditAct::None;
    let mut open = true;
    let e = &mut w.e;
    egui::Window::new(if e.deleted { "Task - {Deleted}".to_string() } else { "Task".into() })
        .id(egui::Id::unique(("task_edit", w.id)))
        .default_size([820.0, 600.0])
        .open(&mut open)
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                // Left: the fields.
                ui.vertical(|ui| {
                    ui.set_width(430.0);
                    egui::Grid::new(("task_fields", w.id)).num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Task Num");
                        ui.label(e.task.task_num.to_string());
                        ui.end_row();
                        if !e.date_time_created.is_empty() {
                            ui.label("Date/Time Created");
                            ui.label(&e.date_time_created);
                            ui.end_row();
                        }
                        ui.label("Date/Time Entry");
                        ui.horizontal(|ui| {
                            ui.add(TextEdit::singleline(&mut e.date_time_entry).desired_width(170.0));
                            if ui.small_button("Now").clicked() {
                                act = EditAct::NowEntry;
                            }
                        });
                        ui.end_row();
                        ui.label("Date/Time Finished");
                        ui.horizontal(|ui| {
                            ui.add(TextEdit::singleline(&mut e.date_time_finished).desired_width(170.0));
                            if ui.small_button("Now").clicked() {
                                act = EditAct::NowFinished;
                            }
                        });
                        ui.end_row();
                        ui.label("From");
                        ui.horizontal(|ui| {
                            ui.label(&e.user_name);
                            if ui.add_enabled(!e.deleted, Button::new("Change User")).clicked() {
                                act = EditAct::ChangeUserOpen;
                            }
                        });
                        ui.end_row();
                        ui.label("Task List");
                        ui.horizontal(|ui| {
                            ui.label(if e.list_desc.is_empty() && e.task.task_list_num == 0 { "Main".to_string() } else { e.list_desc.clone() });
                            if ui.add_enabled(!e.deleted, Button::new("Send To...")).clicked() {
                                act = EditAct::SendOpen;
                            }
                        });
                        ui.end_row();
                        ui.label("Priority");
                        let name = e.priorities.iter().find(|d| d.def_num == e.priority).map_or(String::new(), |d| d.item_name.clone());
                        ComboBox::from_id_salt(("task_pri", w.id)).width(160.0).selected_text(name).show_ui(ui, |ui| {
                            for d in &e.priorities {
                                ui.selectable_value(&mut e.priority, d.def_num, &d.item_name);
                            }
                        });
                        ui.end_row();
                        ui.label("Object Type");
                        ui.horizontal(|ui| {
                            for (ot, n) in [(TaskObjectType::None, "None"), (TaskObjectType::Patient, "Patient"), (TaskObjectType::Appointment, "Appointment")] {
                                if ui.add_enabled(!e.task.is_repeating, egui::RadioButton::new(e.task.object_type == ot, n)).clicked() && e.task.object_type != ot {
                                    act = EditAct::ObjectType(ot);
                                }
                            }
                        });
                        ui.end_row();
                        if let Some((text, label)) = &w.attach_label {
                            ui.label(label);
                            ui.horizontal(|ui| {
                                ui.add(TextEdit::singleline(&mut text.as_str()).desired_width(260.0));
                                if ui.button("...").on_hover_text("Attachments").clicked() {
                                    act = EditAct::Attachments;
                                }
                            });
                            ui.end_row();
                        }
                        if e.task.object_type == TaskObjectType::Patient {
                            ui.label("Patient Name");
                            ui.horizontal(|ui| {
                                ui.label(&e.object_desc);
                                if ui.button("Change").clicked() {
                                    w.pick = Some(PatPick::default());
                                }
                                if e.task.key_num != 0 && ui.button("Go To").clicked() {
                                    act = EditAct::GoTo;
                                }
                            });
                            ui.end_row();
                        }
                        if e.uses_repeating {
                            ui.label("Date");
                            ui.add_enabled(!e.task.is_repeating, TextEdit::singleline(&mut e.date_task).desired_width(100.0));
                            ui.end_row();
                            ui.label("Date Type");
                            ComboBox::from_id_salt(("task_dt", w.id)).selected_text(e.date_type.name()).show_ui(ui, |ui| {
                                for t in [TaskDateType::None, TaskDateType::Day, TaskDateType::Week, TaskDateType::Month] {
                                    ui.selectable_value(&mut e.date_type, t, t.name());
                                }
                            });
                            ui.end_row();
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.add_enabled(e.check_new_enabled && !e.task.is_repeating, egui::Checkbox::new(&mut e.check_new, "New")).changed() {
                            if e.check_new && e.check_done {
                                e.check_done = false;
                            }
                            e.has_status_changed = true;
                        }
                        if ui.add_enabled(!e.task.is_repeating, egui::Checkbox::new(&mut e.check_done, "Done (affects all users)")).changed() && e.check_new && e.check_done {
                            e.check_new = false;
                        }
                        ui.checkbox(&mut e.is_read_only, "Read Only");
                        if e.check_from_num {
                            ui.checkbox(&mut e.check_from_num, "Is From Repeating");
                        }
                    });
                    if !e.uses_repeating {
                        ui.group(|ui| {
                            ui.label(RichText::new("Reminder").strong());
                            ui.horizontal(|ui| {
                                ComboBox::from_id_salt(("task_rem", w.id)).selected_text(REMINDER_TYPES[e.reminder].1).show_ui(ui, |ui| {
                                    for (i, (_, n)) in REMINDER_TYPES.iter().enumerate() {
                                        ui.selectable_value(&mut e.reminder, i, *n);
                                    }
                                });
                                if e.reminder >= 2 {
                                    ui.label("Every");
                                    ui.add(TextEdit::singleline(&mut e.reminder_freq).desired_width(36.0));
                                    ui.label(["", "", "day(s)", "week(s)", "month(s)", "year(s)"][e.reminder]);
                                }
                            });
                            if e.reminder == 3 {
                                ui.horizontal(|ui| {
                                    for (i, d) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate() {
                                        ui.checkbox(&mut e.weekdays[i], *d);
                                    }
                                });
                            }
                            if e.reminder == 1 {
                                let mut text = cd_core::format::date_time(e.reminder_at);
                                ui.horizontal(|ui| {
                                    ui.label("Date/Time");
                                    if ui.add(TextEdit::singleline(&mut text).desired_width(170.0)).changed() {
                                        if let Some(t) = cd_core::format::parse_date_time(&text) {
                                            e.reminder_at = t;
                                        }
                                    }
                                });
                            }
                        });
                    }
                });
                // Right: description and notes.
                ui.vertical(|ui| {
                    ui.label("Description");
                    super::spell::note_qp_enabled(ui, e.can_edit_text && !e.deleted, &mut e.descript, super::note_box::NoteOpts::qp_auto(27), |t| t.desired_width(f32::INFINITY).desired_rows(7));
                    ui.horizontal(|ui| {
                        if ui.add_enabled(e.can_edit_text && !e.deleted && !e.is_read_only, Button::new("Auto Note")).clicked() {
                            w.compose = Some((ComposeFor::Append, super::auto_note_compose::ComposeWin::new(Default::default())));
                        }
                        if cd_core::auto_note_compose::has_prompt(&e.descript)
                            && ui.add_enabled(e.can_edit_text && !e.deleted && !e.is_read_only, Button::new("Edit Auto Note")).clicked()
                        {
                            w.compose = Some((ComposeFor::Edit, super::auto_note_compose::ComposeWin::new(Default::default())));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Override");
                        ui.add_enabled(e.can_edit_text && !e.deleted, TextEdit::singleline(&mut e.descript_override).desired_width(f32::INFINITY));
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Notes").strong());
                        if ui.add_enabled(!e.deleted && !e.is_read_only, Button::new("Add Note")).clicked() {
                            act = EditAct::AddNote;
                        }
                    });
                    egui::ScrollArea::vertical().id_salt(("task_notes", w.id)).max_height(220.0).show(ui, |ui| {
                        egui::Grid::new(("task_notes_g", w.id)).num_columns(3).striped(true).spacing([10.0, 4.0]).show(ui, |ui| {
                            ui.strong("Date Time");
                            ui.strong("User");
                            ui.strong("Note");
                            ui.end_row();
                            for (i, n) in e.notes.iter().enumerate() {
                                let when = format!("{} {}", cd_core::format::short_date_raw(n.date_time_note.date()), cd_core::format::short_time(n.date_time_note));
                                if ui.add(egui::Label::new(when).sense(Sense::click())).double_clicked() {
                                    act = EditAct::OpenNote(i);
                                }
                                ui.label(n.user_num.to_string());
                                if ui.add(egui::Label::new(&n.note).wrap().sense(Sense::click())).double_clicked() {
                                    act = EditAct::OpenNote(i);
                                }
                                ui.end_row();
                            }
                        });
                    });
                });
            });
            if let Some(err) = &w.error {
                ui.colored_label(Color32::DARK_RED, err);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.add_enabled(e.can_delete && !e.deleted, Button::new("Delete")).clicked() {
                    if e.is_new {
                        act = EditAct::Delete;
                    } else {
                        w.ask = Some(EditAsk::Delete);
                    }
                }
                if ui.button("Copy").on_hover_text("Copy the task and its notes to the clipboard").clicked() {
                    act = EditAct::Copy;
                }
                if ui.button("Audit").on_hover_text("The task's history").clicked() {
                    act = EditAct::History;
                }
                if let Some((n, name)) = &w.reply_to {
                    if *n != 0 && ui.add_enabled(!e.deleted, Button::new("Reply")).on_hover_text(format!("(Send to {name})")).clicked() {
                        act = EditAct::Reply;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        act = EditAct::Cancel;
                    }
                    if ui.add_enabled(!e.deleted, Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked() {
                        if TaskEditWin::asks_read_only(e) {
                            w.ask = Some(EditAsk::ReadOnlySave);
                        } else {
                            act = EditAct::Save;
                        }
                    }
                });
            });
        });
    if !open {
        act = EditAct::Cancel;
    }
    // The windows it opens, over it.
    if let Some(rows) = &w.hist {
        let mut close = false;
        egui::Modal::new(egui::Id::unique(("task_hist", w.id))).show(ctx, |ui| {
            ui.set_min_width(720.0);
            ui.label(RichText::new("Task History").strong().size(15.0));
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                egui::Grid::new(("task_hist_g", w.id)).num_columns(4).striped(true).show(ui, |ui| {
                    for h in ["Create Date", "Edit Date", "Editing User", "Changes"] {
                        ui.strong(h);
                    }
                    ui.end_row();
                    for r in rows {
                        ui.label(&r[0]);
                        ui.label(&r[1]);
                        ui.label(&r[2]);
                        ui.add(egui::Label::new(r[3].replace("\r\n", "\n")).wrap());
                        ui.end_row();
                    }
                });
            });
            close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
        });
        if close {
            w.hist = None;
        }
    }
    if let Some((name, pw)) = &mut w.change_user {
        let (mut ok, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique(("task_cu", w.id))).show(ctx, |ui| {
            ui.set_min_width(320.0);
            ui.label(RichText::new("Log On").strong().size(15.0));
            egui::Grid::new(("task_cu_g", w.id)).num_columns(2).show(ui, |ui| {
                ui.label("User");
                ui.add(TextEdit::singleline(name).desired_width(180.0));
                ui.end_row();
                ui.label("Password");
                ui.add(TextEdit::singleline(pw).password(true).desired_width(180.0));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    ok = ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if ok {
            act = EditAct::ChangeUser(name.clone(), pw.clone());
        } else if cancel {
            w.change_user = None;
        }
    }
    let (mut close_note, mut note_ask, mut open_compose) = (false, None, false);
    if let Some(n) = &mut w.note {
        egui::Modal::new(egui::Id::unique(("task_note", w.id))).show(ctx, |ui| {
            ui.set_min_width(460.0);
            ui.label(RichText::new("Task Note").strong().size(15.0));
            egui::Grid::new(("task_note_g", w.id)).num_columns(2).show(ui, |ui| {
                ui.label("Date Time");
                ui.add_enabled(n.num.is_some(), TextEdit::singleline(&mut n.when).desired_width(180.0));
                ui.end_row();
                ui.label("User");
                ui.label(&n.user);
                ui.end_row();
            });
            super::spell::note_qp(ui, &mut n.text, super::note_box::NoteOpts::qp_auto(27), |t| t.desired_width(440.0).desired_rows(6));
            ui.horizontal(|ui| {
                if ui.button("Auto Note").clicked() {
                    open_compose = true;
                }
                if ui.button("Delete").clicked() {
                    match n.num {
                        Some(num) => note_ask = Some(EditAsk::NoteDelete(num)),
                        None => act = EditAct::NoteDelete,
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        close_note = true;
                    }
                    if ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked() {
                        act = EditAct::NoteSave;
                    }
                });
            });
        });
    }
    if open_compose {
        w.compose = Some((ComposeFor::Note, super::auto_note_compose::ComposeWin::new(Default::default())));
    }
    if close_note {
        w.note = None;
        w.reply_note = false;
    }
    if note_ask.is_some() {
        w.ask = note_ask;
    }
    if let Some(sf) = &mut w.send {
        let mut close = false;
        let mut toggled_all = false;
        egui::Modal::new(egui::Id::unique(("task_send", w.id))).show(ctx, |ui| {
            ui.set_min_width(520.0);
            ui.label(RichText::new("Task Send").strong().size(15.0));
            ui.horizontal(|ui| {
                toggled_all = ui.checkbox(&mut sf.include_all, "Include All").changed();
                if ui.checkbox(&mut sf.multi, "Send copies to multiple").changed() && !sf.multi {
                    sf.selected.truncate(1);
                }
            });
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                egui::Grid::new(("task_send_g", w.id)).num_columns(2).striped(true).show(ui, |ui| {
                    ui.strong("Task List");
                    ui.strong("Full Path");
                    ui.end_row();
                    for (i, (l, path)) in sf.choices.iter().enumerate() {
                        let sel = sf.selected.contains(&i);
                        if ui.selectable_label(sel, &l.descript).clicked() {
                            if sf.multi {
                                if sel {
                                    sf.selected.retain(|x| *x != i);
                                } else {
                                    sf.selected.push(i);
                                }
                            } else {
                                sf.selected = vec![i];
                            }
                        }
                        ui.label(path);
                        ui.end_row();
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(!sf.selected.is_empty(), Button::new(RichText::new("OK").strong()).min_size(vec2(75.0, 24.0))).clicked() {
                    act = EditAct::Send(sf.selected.iter().map(|i| sf.choices[*i].0.task_list_num).collect());
                }
                close = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
            });
        });
        if toggled_all {
            act = EditAct::SendOpen;
        }
        if close {
            w.send = None;
        }
    }
    if let Some(pk) = &mut w.pick {
        let mut close = false;
        egui::Modal::new(egui::Id::unique(("task_pick", w.id))).show(ctx, |ui| {
            ui.set_min_width(480.0);
            ui.label(RichText::new("Select Patient").strong().size(15.0));
            if ui.add(TextEdit::singleline(&mut pk.text).hint_text("Last name, first name or patient number").desired_width(300.0)).changed() {
                act = EditAct::PickSearch;
            }
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (i, p) in pk.found.iter().enumerate() {
                    let r = ui.selectable_label(pk.selected == Some(i), format!("{}, {}  ({})", p.l_name, p.f_name, p.pat_num));
                    if r.clicked() {
                        pk.selected = Some(i);
                    }
                    if r.double_clicked() {
                        act = EditAct::Pick(p.pat_num);
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(pk.selected.is_some(), Button::new("OK")).clicked() {
                    act = EditAct::Pick(pk.found[pk.selected.unwrap()].pat_num);
                }
                close = ui.button("Cancel").clicked();
            });
        });
        if close {
            w.pick = None;
        }
    }
    act
}

impl TaskEditWin {
    fn asks_read_only(e: &TaskEdit) -> bool {
        Session::task_edit_asks_read_only(e)
    }
}

impl Main {
    /// A task window opened from elsewhere (Edit Appointment's To Task List): the Tasks window is opened to host it.
    pub(super) fn tasks_push_edit(&mut self, e: TaskEdit) -> Outcome<()> {
        if self.tasks.is_none() {
            self.open_tasks()?;
        }
        let t = self.tasks.as_mut().unwrap();
        t.next_id += 1;
        t.edits.push(TaskEditWin::new(t.next_id, e));
        Ok(())
    }

    /// Whether a task window for this task is still open.
    pub(super) fn task_edit_open_for(&self, task_num: i64) -> bool {
        self.tasks.as_ref().is_some_and(|t| t.edits.iter().any(|w| w.e.task.task_num == task_num))
    }

    pub(super) fn open_tasks(&mut self) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let s = &mut self.session;
        let view = s.tasks_open().map_err(|e| e.0)?;
        let tabs = s.tasks_offered().map_err(|e| e.0)?;
        let priorities = s.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cd_model::DefCat::TaskPriorities.0,)).map_err(|e| e.to_string())?;
        let tracked = s.db.pref("TasksNewTrackedByUser").map_err(|e| e.to_string())?.as_deref() == Some("1");
        let filter_shown = s.tasks_filter_shown().map_err(|e| e.0)?;
        self.tasks = Some(Box::new(TasksState {
            search: None,
            blocks: None,
            date_text: None,
            filter_form: None,
            filter_shown,
            view,
            tabs,
            selected: None,
            clip: TaskClip::default(),
            edits: vec![],
            next_id: 1,
            list_edit: None,
            options: None,
            ask: None,
            error: None,
            priorities,
            tracked,
        }));
        Ok(())
    }

    pub(super) fn show_tasks(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(t) = &mut self.tasks else { return Ok(()) };
        let s = &mut self.session;
        let mut goto: Option<i64> = None;
        // The Task windows first, each on its own.
        let mut closed: Vec<u64> = vec![];
        for w in t.edits.iter_mut() {
            if let Some(a) = w.ask {
                let (text, ok) = match a {
                    EditAsk::Delete | EditAsk::NoteDelete(_) => ("Delete?", "OK"),
                    EditAsk::ReadOnlySave => ("Original task was read only. Set updated task to read only?", "Yes"),
                };
                if let Some(ans) = modal_ok_cancel(ctx, &format!("task_edit_ask_{}", w.id), text, ok) {
                    w.ask = None;
                    match a {
                        EditAsk::Delete if ans => match s.task_edit_delete(&mut w.e) {
                            Ok(msg) => {
                                if !msg.is_empty() {
                                    t.error = Some(msg);
                                }
                                closed.push(w.id);
                            }
                            Err(err) => w.error = Some(err.0),
                        },
                        EditAsk::NoteDelete(num) if ans => {
                            w.note = None;
                            if let Err(err) = s.task_note_delete(&mut w.e, num) {
                                w.error = Some(err.0);
                            }
                        }
                        EditAsk::ReadOnlySave => {
                            w.e.read_only_answer = Some(ans);
                            match s.task_edit_save(&mut w.e) {
                                Ok(()) => closed.push(w.id),
                                Err(err) => {
                                    w.e.read_only_answer = None;
                                    w.error = Some(err.0);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
            if w.reply_to.is_none() {
                let n = s.task_reply_to(&w.e).unwrap_or(0);
                let name = s.db.select_one::<cd_model::Userod>(n).ok().flatten().map_or(String::new(), |u| u.user_name);
                w.reply_to = Some((n, name));
            }
            if w.attach_label.is_none() {
                let list = s.task_attachments(w.e.task.task_num).unwrap_or_default();
                w.attach_label = Some(cd_core::task_attach::attachments_text(&list));
            }
            if w.attach.is_some() {
                show_attachments(ctx, s, w);
                continue;
            }
            if w.compose.is_some() {
                show_task_compose(ctx, s, w);
                continue;
            }
            let act = show_edit(ctx, w);
            let r: Result<(), cd_core::Error> = match act {
                EditAct::None => Ok(()),
                EditAct::Save => s.task_edit_save(&mut w.e).map(|_| closed.push(w.id)),
                EditAct::Cancel => s.task_edit_cancel(&mut w.e).map(|_| closed.push(w.id)),
                EditAct::Delete => s.task_edit_delete(&mut w.e).map(|_| closed.push(w.id)),
                EditAct::AddNote => {
                    w.note = Some(NoteForm { num: None, when: cd_core::format::date_time(cd_core::tasks_edit::client_now()), user: s.user.user_name.clone(), text: String::new() });
                    Ok(())
                }
                EditAct::OpenNote(i) => {
                    if !w.e.is_read_only {
                        if let Some(n) = w.e.notes.get(i) {
                            let user = s.db.select_one::<cd_model::Userod>(n.user_num).ok().flatten().map_or(String::new(), |u| u.user_name);
                            w.note = Some(NoteForm { num: Some(n.task_note_num), when: cd_core::format::date_time(n.date_time_note), user, text: n.note.clone() });
                        }
                    }
                    Ok(())
                }
                EditAct::NoteSave => {
                    let n = w.note.as_ref().unwrap();
                    let r = match n.num {
                        None => s.task_note_add(&mut w.e, &n.text.clone()),
                        Some(num) => s.task_note_edit(&mut w.e, num, &n.when.clone(), &n.text.clone()),
                    };
                    if r.is_ok() {
                        w.note = None;
                        if w.reply_note {
                            // FormTaskNoteEdit_FormClosed_Reply: the note saved, the task goes to the inbox.
                            w.reply_note = false;
                            let to = w.reply_to.as_ref().map_or(0, |x| x.0);
                            return_reply(s, w, to, &mut closed)
                        } else {
                            Ok(())
                        }
                    } else {
                        r
                    }
                }
                EditAct::Reply => {
                    let to = w.reply_to.as_ref().map_or(0, |x| x.0);
                    match s.task_reply_needs_note(&w.e, to) {
                        Ok(true) => {
                            w.reply_note = true;
                            w.note = Some(NoteForm { num: None, when: cd_core::format::date_time(cd_core::tasks_edit::client_now()), user: s.user.user_name.clone(), text: String::new() });
                            Ok(())
                        }
                        Ok(false) => return_reply(s, w, to, &mut closed),
                        Err(e) => Err(e),
                    }
                }
                EditAct::Attachments => s.task_attachments(w.e.task.task_num).map(|list| {
                    w.attach = Some(AttachWin { list, changed: false, read_only: w.e.is_read_only, edit: None, ask_delete: None, msg: None });
                }),
                EditAct::History => s.task_history(w.e.task.task_num).map(|rows| w.hist = Some(rows)),
                EditAct::ChangeUserOpen => {
                    if w.e.is_new {
                        Err(cd_core::Error("From User cannot be changed on new tasks. Save the task first.".into()))
                    } else {
                        w.change_user = Some((String::new(), String::new()));
                        Ok(())
                    }
                }
                EditAct::ChangeUser(name, pw) => s.task_edit_change_user(&mut w.e, &name, &pw).map(|_| w.change_user = None),
                EditAct::NoteDelete => {
                    w.note = None;
                    w.reply_note = false;
                    Ok(())
                }
                EditAct::SendOpen => {
                    let (include_all, multi) = w.send.as_ref().map_or((false, false), |f| (f.include_all, f.multi));
                    s.task_send_choices(w.e.task.object_type, include_all).map(|choices| {
                        w.send = Some(SendForm { include_all, selected: if choices.is_empty() { vec![] } else { vec![0] }, choices, multi });
                    })
                }
                EditAct::Send(lists) => s.task_edit_send(&mut w.e, &lists).map(|_| {
                    w.send = None;
                    closed.push(w.id);
                }),
                EditAct::ObjectType(ot) => s.task_edit_object_type(&mut w.e, ot),
                EditAct::PickSearch => {
                    let pk = w.pick.as_mut().unwrap();
                    s.find_patients(&pk.text.clone()).map(|f| {
                        pk.selected = (!f.is_empty()).then_some(0);
                        pk.found = f;
                    })
                }
                EditAct::Pick(pat) => {
                    w.pick = None;
                    s.task_edit_patient(&mut w.e, pat)
                }
                EditAct::Copy => s.task_copy_text(&w.e).map(|text| ctx.copy_text(text.replace("\r\n", "\n"))),
                EditAct::GoTo => s.task_edit_save(&mut w.e).map(|_| {
                    goto = Some(w.e.task.key_num);
                    closed.push(w.id);
                }),
                EditAct::NowEntry => {
                    w.e.date_time_entry = cd_core::format::date_time(cd_core::tasks_edit::client_now());
                    Ok(())
                }
                EditAct::NowFinished => {
                    w.e.date_time_finished = cd_core::format::date_time(cd_core::tasks_edit::client_now());
                    Ok(())
                }
            };
            if let Err(err) = r {
                w.error = Some(err.0);
            }
        }
        if !closed.is_empty() {
            t.edits.retain(|w| !closed.contains(&w.id));
            if let Err(err) = s.tasks_refresh(&mut t.view, false) {
                t.error = Some(err.0);
            }
            t.selected = None;
        }
        // The control's own questions and windows.
        if let Some(a) = t.ask {
            let text = match a {
                Ask::DeleteTask(_) => "Delete Task?",
                Ask::DeleteList(_) => "Delete this empty list?",
                Ask::Archive(_) => "Archiving a task list will remove all Subscribers. Continue?",
            };
            if let Some(ans) = modal_ok_cancel(ctx, "tasks_ask", text, if matches!(a, Ask::Archive(_)) { "Yes" } else { "OK" }) {
                t.ask = None;
                if ans {
                    let r = match a {
                        Ask::DeleteTask(n) => s.tasks_delete_task(&mut t.view, n).map(|m| {
                            if !m.is_empty() {
                                t.error = Some(m)
                            }
                        }),
                        Ask::DeleteList(n) => s.tasks_delete_list(&mut t.view, n),
                        Ask::Archive(n) => s.tasks_archive(&mut t.view, n),
                    };
                    if let Err(e) = r {
                        t.error = Some(e.0);
                    }
                    t.selected = None;
                }
            }
        }
        if let Some(le) = &mut t.list_edit {
            let (mut save, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("task_list_edit")).show(ctx, |ui| {
                ui.set_min_width(420.0);
                ui.label(RichText::new("Task List").strong().size(15.0));
                egui::Grid::new("task_list_g").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut le.descript).desired_width(260.0));
                    ui.end_row();
                    if le.list.is_repeating || le.date_type != TaskDateType::None || !le.date_tl.is_empty() {
                        ui.label("Date");
                        ui.add_enabled(!le.list.is_repeating, TextEdit::singleline(&mut le.date_tl).desired_width(100.0));
                        ui.end_row();
                        ui.label("Date Type");
                        ComboBox::from_id_salt("task_list_dt").selected_text(le.date_type.name()).show_ui(ui, |ui| {
                            for d in [TaskDateType::None, TaskDateType::Day, TaskDateType::Week, TaskDateType::Month] {
                                ui.selectable_value(&mut le.date_type, d, d.name());
                            }
                        });
                        ui.end_row();
                    }
                    if le.check_from_num {
                        ui.label("");
                        ui.checkbox(&mut le.check_from_num, "Is From Repeating");
                        ui.end_row();
                    }
                    ui.label("Object Type");
                    ui.vertical(|ui| {
                        for (ot, n) in [(TaskObjectType::None, "None"), (TaskObjectType::Patient, "Patient"), (TaskObjectType::Appointment, "Appointment")] {
                            ui.radio_value(&mut le.object_type, ot, n);
                        }
                    });
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if save {
                match s.task_list_save(&mut t.view, le) {
                    Ok(()) => t.list_edit = None,
                    Err(e) => t.error = Some(e.0),
                }
            } else if cancel {
                // Editing a list signals its parent whatever the answer; a new list does only when saved.
                if !le.is_new {
                    let le2 = le.clone();
                    if let Err(e) = s.task_list_closed(&mut t.view, &le2) {
                        t.error = Some(e.0);
                    }
                }
                t.list_edit = None;
            }
        }
        if let Some(f) = &mut t.filter_form {
            let (mut ok, mut cancel, mut clear) = (false, false, false);
            egui::Modal::new(egui::Id::unique("task_filter")).show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(RichText::new("Task Filter").strong().size(15.0));
                egui::Grid::new("task_filter_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Clinics");
                    let txt = if f.pick_clinics.is_empty() { "All".to_string() } else { f.clinics.iter().filter(|c| f.pick_clinics.contains(&c.0)).map(|c| c.1.clone()).collect::<Vec<_>>().join(",") };
                    ComboBox::from_id_salt("tf_clinics").selected_text(txt).width(200.0).show_ui(ui, |ui| {
                        if ui.selectable_label(f.pick_clinics.is_empty(), "All").clicked() {
                            f.pick_clinics.clear();
                        }
                        for (n, name) in &f.clinics {
                            let on = f.pick_clinics.contains(n);
                            if ui.selectable_label(on, name).clicked() {
                                if on {
                                    f.pick_clinics.retain(|x| x != n);
                                } else {
                                    f.pick_clinics.push(*n);
                                }
                                // A clinic picked: regions back to All.
                                if !f.pick_clinics.is_empty() {
                                    f.pick_regions.clear();
                                }
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Regions");
                    let txt = if f.pick_regions.is_empty() { "All".to_string() } else { f.regions.iter().filter(|c| f.pick_regions.contains(&c.0)).map(|c| c.1.clone()).collect::<Vec<_>>().join(",") };
                    ComboBox::from_id_salt("tf_regions").selected_text(txt).width(200.0).show_ui(ui, |ui| {
                        if ui.selectable_label(f.pick_regions.is_empty(), "All").clicked() {
                            f.pick_regions.clear();
                        }
                        for (n, name) in &f.regions {
                            let on = f.pick_regions.contains(n);
                            if ui.selectable_label(on, name).clicked() {
                                if on {
                                    f.pick_regions.retain(|x| x != n);
                                } else {
                                    f.pick_regions.push(*n);
                                }
                                if !f.pick_regions.is_empty() {
                                    f.pick_clinics.clear();
                                }
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Date Start");
                    ui.add(TextEdit::singleline(&mut f.start).desired_width(100.0));
                    ui.end_row();
                    ui.label("Date End");
                    ui.add(TextEdit::singleline(&mut f.end).desired_width(100.0));
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    let today = cd_core::format::short_date_raw(chrono::Local::now().date_naive());
                    let tomorrow = cd_core::format::short_date_raw(chrono::Local::now().date_naive() + chrono::Duration::days(1));
                    let week = cd_core::format::short_date_raw(chrono::Local::now().date_naive() + chrono::Duration::days(6));
                    if ui.button("All Dates").clicked() {
                        f.start.clear();
                        f.end.clear();
                    }
                    if ui.button("Today").clicked() {
                        f.start = today.clone();
                        f.end = today.clone();
                    }
                    if ui.button("Tomorrow").clicked() {
                        f.start = tomorrow.clone();
                        f.end = tomorrow;
                    }
                    if ui.button("Next 7 Days").clicked() {
                        f.start = today;
                        f.end = week;
                    }
                    if ui.button("All").on_hover_text("All clinics and regions").clicked() {
                        f.pick_clinics.clear();
                        f.pick_regions.clear();
                    }
                });
                ui.radio_value(&mut f.pat_mode, 0, "All Patients");
                ui.add_enabled_ui(f.main_pat != 0, |ui| {
                    ui.radio_value(&mut f.pat_mode, 1, "Patient selected in main window");
                });
                ui.add_enabled_ui(f.task_pat != 0, |ui| {
                    ui.radio_value(&mut f.pat_mode, 2, "Patient of selected task");
                });
                ui.horizontal(|ui| {
                    clear = ui.button("Clear All").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        ok = ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if clear {
                t.filter_form = None;
                if let Err(e) = s.tasks_filter_set(&mut t.view, None) {
                    t.error = Some(e.0);
                }
            } else if ok {
                let pd = |x: &str| if x.trim().is_empty() { Ok(None) } else { cd_core::format::parse_short_date(x).map(Some).ok_or(()) };
                match (pd(&f.start), pd(&f.end)) {
                    (_, Err(())) => t.error = Some("Please input a valid End Date.".into()),
                    (Err(()), _) => t.error = Some("Please input a valid Start Date.".into()),
                    (Ok(a), Ok(b)) if b.is_some() && a.is_some_and(|a| Some(a) > b) => t.error = Some("End Date cannot be before Start Date.".into()),
                    (Ok(a), Ok(b)) => {
                        let pat = match f.pat_mode {
                            1 => f.main_pat,
                            2 => f.task_pat,
                            _ => 0,
                        };
                        let nf = cd_core::clinics_billing::TaskFilter { clinics: f.pick_clinics.clone(), regions: f.pick_regions.clone(), date_start: a, date_end: b, pat_num: pat };
                        t.filter_form = None;
                        if let Err(e) = s.tasks_filter_set(&mut t.view, Some(nf)) {
                            t.error = Some(e.0);
                        }
                    }
                }
            } else if cancel {
                t.filter_form = None;
            }
        }
        if let Some(o) = &mut t.options {
            let (mut save, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::unique("task_options")).show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.label(RichText::new("Task Options").strong().size(15.0));
                ui.checkbox(&mut o.show_done, "Show Finished Tasks");
                ui.add_enabled_ui(o.show_done, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Start Date");
                        ui.add(TextEdit::singleline(&mut o.since).desired_width(100.0));
                    });
                });
                ui.checkbox(&mut o.collapsed, "Tasks Collapsed by Default");
                ui.checkbox(&mut o.show_archived, "Show Archived Task Lists");
                ui.checkbox(&mut o.sound, "Play sound for blocked tasks");
                ui.checkbox(&mut o.sort_appt, "Sort appointment type tasks by AptDateTime");
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if save {
                let (a, b, c, d, e2) = (o.show_done, o.since.clone(), o.show_archived, o.collapsed, o.sound);
                t.view.sort_appt = o.sort_appt;
                match s.tasks_options_save(&mut t.view, a, &b, c, d, e2) {
                    Ok(()) => t.options = None,
                    Err(e) => t.error = Some(e.0),
                }
            } else if cancel {
                t.options = None;
            }
        }
        // The control.
        let mut open = true;
        let mut act: Option<Act> = None;
        let mut tab_pick: Option<TaskTab> = None;
        let mut tree_to: Option<usize> = None;
        let mut date_pick: Option<chrono::NaiveDate> = None;
        let mut search_btn = false;
        let mut blocks_btn = false;
        let mut search_goto: Option<i64> = None;
        let (mut add_list, mut add_task, mut add_reminder, mut options, mut refilter) = (false, false, false, false, false);
        let mut filter_btn = false;
        let filter_text = if t.view.tree.is_empty() { String::new() } else { s.tasks_filter_text(&t.view).unwrap_or_default() };
        let user_name = s.user.user_name.clone();
        egui::Window::new("Tasks").id(egui::Id::unique("tasks_window")).default_size([980.0, 640.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                options = ui.button("Options").on_hover_text("Set session specific task options.").clicked();
                add_list = ui.button("Add Task List").clicked();
                add_task = ui.button("Add Task").clicked();
                ui.menu_button("v", |ui| {
                    if ui.button("Reminder").clicked() {
                        add_reminder = true;
                        ui.close();
                    }
                });
                search_btn = ui.button("Search").clicked();
                blocks_btn = ui.button("Manage Blocks").clicked();
                if t.filter_shown {
                    filter_btn = ui.button("Task Filter").on_hover_text("Select filter.").clicked();
                }
            });
            ui.horizontal_wrapped(|ui| {
                for tab in &t.tabs {
                    if ui.selectable_label(t.view.tab == *tab, tab.title(&user_name)).clicked() && t.view.tab != *tab {
                        tab_pick = Some(*tab);
                    }
                }
            });
            if cd_core::Session::tasks_tab_dated(&t.view) {
                // 24.3's month calendar: the date the dated tabs show (and copy repeating items onto).
                ui.horizontal(|ui| {
                    ui.label("Date");
                    if ui.small_button("<").on_hover_text("Previous day").clicked() {
                        date_pick = Some(t.view.date - chrono::Duration::days(1));
                    }
                    let mut txt = t.date_text.clone().unwrap_or_else(|| cd_core::format::short_date_raw(t.view.date));
                    let r = ui.add(TextEdit::singleline(&mut txt).desired_width(90.0));
                    if r.changed() {
                        t.date_text = Some(txt.clone());
                    }
                    if r.lost_focus() {
                        if let Some(d) = t.date_text.take().and_then(|x| cd_core::format::parse_short_date(&x)) {
                            date_pick = Some(d);
                        }
                    }
                    if ui.small_button(">").on_hover_text("Next day").clicked() {
                        date_pick = Some(t.view.date + chrono::Duration::days(1));
                    }
                    if ui.small_button("Today").clicked() {
                        date_pick = Some(chrono::Local::now().date_naive());
                    }
                });
            }
            ui.horizontal(|ui| {
                // The lists opened (24.3's tree): click one to go back to it.
                if ui.link("Top").on_hover_text("Back to the tab's own lists").clicked() {
                    tree_to = Some(0);
                }
                let last = t.view.tree.len();
                for (i, l) in t.view.tree.iter().enumerate() {
                    ui.label(">");
                    let text = if i + 1 == last && !filter_text.is_empty() { format!("{} ({filter_text})", l.descript) } else { l.descript.clone() };
                    if ui.link(text).clicked() {
                        tree_to = Some(i + 1);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    refilter = ui.add(TextEdit::singleline(&mut t.view.list_filter).hint_text("Filter lists").desired_width(150.0)).changed();
                });
            });
            if let Some(e) = &t.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            let h = ui.available_height() - 4.0;
            act = t.grid(ui, h);
        });
        if !open && t.edits.is_empty() {
            self.tasks = None;
            return Ok(());
        }
        let t = self.tasks.as_mut().unwrap();
        let s = &mut self.session;
        let mut err: Option<String> = None;
        if tab_pick.is_some() || tree_to.is_some() || add_list || add_task || add_reminder || options || act.is_some() {
            t.error = None;
        }
        if let Some(tab) = tab_pick {
            t.selected = None;
            if let Err(e) = s.tasks_tab(&mut t.view, tab) {
                err = Some(e.0);
            }
        }
        if filter_btn {
            let user = s.user.clone();
            match cd_core::clinics_billing::task_filter_choices(&mut s.db, &user) {
                Ok((clinics, regions)) => {
                    let pick_clinics: Vec<i64> = t.view.filter.clinics.iter().copied().filter(|c| clinics.iter().any(|x| x.0 == *c)).collect();
                    let pick_regions: Vec<i64> = t.view.filter.regions.iter().copied().filter(|c| regions.iter().any(|x| x.0 == *c)).collect();
                    let sd = |d: Option<chrono::NaiveDate>| d.map_or(String::new(), cd_core::format::short_date_raw);
                    let task_pat = t
                        .selected
                        .and_then(|i| t.view.rows.get(i))
                        .and_then(|r| r.task.as_ref())
                        .map_or(0, |tk| if tk.object_type == cd_model::TaskObjectType::Patient { tk.key_num } else { 0 });
                    let main_pat = self.patient.as_ref().map_or(0, |p| p.pat_num);
                    let pat_mode = if t.view.filter.pat_num != 0 && t.view.filter.pat_num == main_pat { 1 } else if t.view.filter.pat_num != 0 && t.view.filter.pat_num == task_pat { 2 } else { 0 };
                    t.filter_form = Some(FilterForm { clinics, regions, pick_clinics, pick_regions, start: sd(t.view.filter.date_start), end: sd(t.view.filter.date_end), pat_mode, main_pat, task_pat });
                }
                Err(e) => err = Some(e.0),
            }
        }
        if blocks_btn {
            match s.task_blocks_open() {
                Ok(b) => t.blocks = Some(b),
                Err(e) => err = Some(e.0),
            }
        }
        if let Some(b) = &mut t.blocks {
            let (mut save, mut cancel, mut all, mut none) = (false, false, false, false);
            let mut toggled: Option<Vec<usize>> = None;
            fn tree(ui: &mut egui::Ui, nodes: &[cd_core::task_blocks::BlockNode], path: &mut Vec<usize>, toggled: &mut Option<Vec<usize>>) {
                for (i, n) in nodes.iter().enumerate() {
                    path.push(i);
                    let mut on = n.checked;
                    if n.children.is_empty() {
                        if ui.checkbox(&mut on, &n.descript).changed() {
                            *toggled = Some(path.clone());
                        }
                    } else {
                        egui::CollapsingHeader::new(&n.descript).id_salt(("blk", n.task_list_num)).default_open(true).show(ui, |ui| {
                            if ui.checkbox(&mut on, "(this list and all below)").changed() {
                                *toggled = Some(path.clone());
                            }
                            tree(ui, &n.children, path, toggled);
                        });
                    }
                    path.pop();
                }
            }
            egui::Window::new("Task List Blocks").id(egui::Id::unique("task_blocks")).default_size([380.0, 480.0]).collapsible(false).show(ctx, |ui| {
                ui.label("Checked task lists won't pop up their tasks.");
                egui::ScrollArea::vertical().max_height(ui.available_height() - 40.0).show(ui, |ui| {
                    tree(ui, &b.roots, &mut vec![], &mut toggled);
                });
                ui.horizontal(|ui| {
                    all = ui.button("Set All").clicked();
                    none = ui.button("Set None").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.button("Cancel").clicked();
                        save = ui.button("Save").clicked();
                    });
                });
            });
            if let Some(p) = toggled {
                cd_core::task_blocks::toggle(&mut b.roots, &p);
            }
            if all || none {
                for r in &mut b.roots {
                    r.set_all(all);
                }
            }
            if save {
                match s.task_blocks_save(b) {
                    Ok(()) => t.blocks = None,
                    Err(e) => err = Some(e.0),
                }
            } else if cancel {
                t.blocks = None;
            }
        }
        if search_btn && t.search.is_none() {
            let users = s.task_search_users().unwrap_or_default();
            let priorities: Vec<(i64, String)> = t.priorities.iter().map(|d| (d.def_num, d.item_name.clone())).collect();
            t.search = Some(SearchForm {
                users,
                user: 0,
                priorities,
                priority: 0,
                task_list: String::new(),
                task_nums: String::new(),
                pat_num: String::new(),
                created_from: String::new(),
                created_to: String::new(),
                completed_from: String::new(),
                completed_to: String::new(),
                including: String::new(),
                excluding: String::new(),
                notes: false,
                completed: false,
                attachments: false,
                limit: true,
                rows: vec![],
                error: None,
            });
        }
        // The Patient Tickets tab follows the patient selected in the main window.
        let main_pat = self.patient.as_ref().map_or(0, |p| p.pat_num);
        if t.view.pat_num != main_pat {
            t.view.pat_num = main_pat;
            if t.view.tab == TaskTab::PatientTickets {
                if let Err(e) = s.tasks_refresh(&mut t.view, false) {
                    err = Some(e.0);
                }
            }
        }
        let mut search_open: Option<i64> = None;
        if let Some(f) = &mut t.search {
            let (mut go, mut close) = (false, false);
            egui::Window::new("Task Search").id(egui::Id::unique("task_search")).default_size([860.0, 560.0]).show(ctx, |ui| {
                egui::Grid::new("task_search_g").num_columns(4).show(ui, |ui| {
                    ui.label("Users");
                    let uname = match f.user {
                        0 => "All".to_string(),
                        1 => "Me".to_string(),
                        i => f.users.get(i - 2).map_or(String::new(), |u| u.1.clone()),
                    };
                    ComboBox::from_id_salt("ts_user").selected_text(uname).show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.user, 0, "All");
                        ui.selectable_value(&mut f.user, 1, "Me");
                        for (i, u) in f.users.iter().enumerate() {
                            ui.selectable_value(&mut f.user, i + 2, &u.1);
                        }
                    });
                    ui.label("Priority");
                    let pname = if f.priority == 0 { "All".to_string() } else { f.priorities.get(f.priority - 1).map_or(String::new(), |p| p.1.clone()) };
                    ComboBox::from_id_salt("ts_pri").selected_text(pname).show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.priority, 0, "All");
                        for (i, p) in f.priorities.iter().enumerate() {
                            ui.selectable_value(&mut f.priority, i + 1, &p.1);
                        }
                    });
                    ui.end_row();
                    ui.label("Task List");
                    ui.text_edit_singleline(&mut f.task_list);
                    ui.label("Task Num(s)");
                    ui.text_edit_singleline(&mut f.task_nums);
                    ui.end_row();
                    ui.label("PatNum");
                    ui.text_edit_singleline(&mut f.pat_num);
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                    ui.label("Created From");
                    ui.text_edit_singleline(&mut f.created_from);
                    ui.label("To");
                    ui.text_edit_singleline(&mut f.created_to);
                    ui.end_row();
                    ui.label("Completed From");
                    ui.text_edit_singleline(&mut f.completed_from);
                    ui.label("To");
                    ui.text_edit_singleline(&mut f.completed_to);
                    ui.end_row();
                    ui.label("Including");
                    ui.text_edit_singleline(&mut f.including);
                    ui.label("Excluding");
                    ui.text_edit_singleline(&mut f.excluding);
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut f.notes, "Include Task Notes");
                    ui.checkbox(&mut f.completed, "Include Completed");
                    ui.checkbox(&mut f.attachments, "Include Attachments");
                    ui.checkbox(&mut f.limit, "Limit Results (50)");
                    go = ui.add(Button::new(RichText::new("Search").strong()).min_size(vec2(75.0, 24.0))).clicked();
                });
                if let Some(e) = &f.error {
                    ui.colored_label(Color32::DARK_RED, e);
                }
                egui::ScrollArea::vertical().max_height(ui.available_height() - 34.0).show(ui, |ui| {
                    egui::Grid::new("task_search_rows").num_columns(3).striped(true).show(ui, |ui| {
                        ui.strong("Created");
                        ui.strong("Completed");
                        ui.strong("Description");
                        ui.end_row();
                        for r in &f.rows {
                            let c = Color32::from_rgb((r.color >> 16) as u8, (r.color >> 8) as u8, r.color as u8);
                            ui.colored_label(c, &r.created);
                            ui.colored_label(c, &r.completed);
                            let resp = ui.add(egui::Label::new(RichText::new(format!("{}\n{}", r.description, r.note.replace("\r\n", "\n"))).color(c)).wrap().sense(Sense::click()));
                            if resp.double_clicked() {
                                search_open = Some(r.task_num);
                            }
                            // The grid's right-click Go To (enabled for a task attached to a patient or appointment).
                            let num = r.task_num;
                            resp.context_menu(|ui| {
                                let attached = s.db.select_one::<cd_model::Task>(num).ok().flatten().is_some_and(|tk| tk.object_type != cd_model::TaskObjectType::None && tk.key_num > 0);
                                if ui.add_enabled(attached, Button::new("Go To")).clicked() {
                                    search_goto = Some(num);
                                    ui.close();
                                }
                            });
                            ui.end_row();
                        }
                    });
                });
                close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
            });
            if go {
                let d = |x: &str| cd_core::format::parse_short_date(x);
                let q = cd_core::task_search::TaskSearch {
                    user_num: match f.user {
                        0 => 0,
                        1 => s.user.user_num,
                        i => f.users.get(i - 2).map_or(0, |u| u.0),
                    },
                    task_list: f.task_list.clone(),
                    task_nums: f.task_nums.clone(),
                    created_from: d(&f.created_from),
                    created_to: d(&f.created_to),
                    completed_from: d(&f.completed_from),
                    completed_to: d(&f.completed_to),
                    including: f.including.clone(),
                    excluding: f.excluding.clone(),
                    priority: if f.priority == 0 { 0 } else { f.priorities.get(f.priority - 1).map_or(0, |p| p.0) },
                    pat_num: f.pat_num.clone(),
                    include_notes: f.notes,
                    include_completed: f.completed,
                    include_attachments: f.attachments,
                    limit: f.limit,
                };
                match s.task_search(&q) {
                    Ok(rows) => {
                        f.rows = rows;
                        f.error = None;
                    }
                    Err(e) => f.error = Some(e.0),
                }
            }
            if close {
                t.search = None;
            }
        }
        if let Some(num) = search_open {
            match s.task_edit_open(num) {
                Ok(e) => {
                    t.edits.push(TaskEditWin::new(t.next_id, e));
                    t.next_id += 1;
                }
                Err(e) => err = Some(e.0),
            }
        }
        if let Some(d) = date_pick {
            t.selected = None;
            t.date_text = None;
            if let Err(e) = s.tasks_set_date(&mut t.view, d) {
                err = Some(e.0);
            }
        }
        if let Some(level) = tree_to {
            t.selected = None;
            if let Err(e) = s.tasks_tree_to(&mut t.view, level) {
                err = Some(e.0);
            }
        }
        if refilter {
            if let Err(e) = s.tasks_refresh(&mut t.view, false) {
                err = Some(e.0);
            }
        }
        if options {
            match s.tasks_options_load() {
                Ok((collapsed, sound)) => {
                    t.options = Some(OptionsForm { sort_appt: t.view.sort_appt, show_done: t.view.show_done, since: cd_core::format::short_date_raw(t.view.done_since), show_archived: t.view.show_archived, collapsed, sound })
                }
                Err(e) => err = Some(e.0),
            }
        }
        if add_list {
            match s.task_list_new(&t.view) {
                Ok(le) => t.list_edit = Some(le),
                Err(e) => err = Some(e.0),
            }
        }
        if add_task || add_reminder {
            match s.task_new(&t.view, add_reminder) {
                Ok(e) => {
                    t.edits.push(TaskEditWin::new(t.next_id, e));
                    t.next_id += 1;
                }
                Err(e) => err = Some(e.0),
            }
        }
        let row = |i: usize| t.view.rows.get(i).cloned();
        if let Some(a) = act {
            match a {
                Act::Open(i) => {
                    if let Some(l) = row(i).and_then(|r| r.list) {
                        t.selected = None;
                        if let Err(e) = s.tasks_open_list(&mut t.view, l) {
                            err = Some(e.0);
                        }
                    }
                }
                Act::Cell(i, c) => {
                    t.selected = Some(i);
                    let Some(task) = row(i).and_then(|r| r.task) else { return Ok(()) };
                    if c >= 1000 {
                        // Double-click: the task opens, except on the checkbox, Task List and +/- columns.
                        let c = c - 1000;
                        let name = t.columns()[c].0;
                        if c != 0 && name != "Task List" && name != "+/-" && name != "Read" {
                            match s.task_edit_open(task.task_num) {
                                Ok(e) => {
                                    t.edits.push(TaskEditWin::new(t.next_id, e));
                                    t.next_id += 1;
                                }
                                Err(e) => err = Some(e.0),
                            }
                        }
                    } else if t.view.tab == TaskTab::UserNew && !t.tracked {
                        if c == 1 {
                            if let Err(e) = s.tasks_read_cell(&mut t.view, task.task_num) {
                                err = Some(e.0);
                            }
                        } else if c == t.expand_col() {
                            if let Err(e) = s.tasks_toggle_expand(&mut t.view, task.task_num) {
                                err = Some(e.0);
                            }
                        }
                    } else if c == 0 {
                        if let Err(e) = s.tasks_mark_read(&mut t.view, task.task_num) {
                            err = Some(e.0);
                        }
                    } else if c == t.expand_col() {
                        if let Err(e) = s.tasks_toggle_expand(&mut t.view, task.task_num) {
                            err = Some(e.0);
                        }
                    }
                }
                Act::Edit(i) => match row(i) {
                    Some(TaskRow { list: Some(l), .. }) => match s.task_list_open(l.task_list_num) {
                        Ok(le) => t.list_edit = Some(le),
                        Err(e) => err = Some(e.0),
                    },
                    Some(TaskRow { task: Some(tk), .. }) => match s.task_edit_open(tk.task_num) {
                        Ok(e) => {
                            t.edits.push(TaskEditWin::new(t.next_id, e));
                            t.next_id += 1;
                        }
                        Err(e) => err = Some(e.0),
                    },
                    _ => err = Some("Please select a valid task or task list.".into()),
                },
                Act::Done(i) => {
                    if let Some(tk) = row(i).and_then(|r| r.task) {
                        if let Err(e) = s.tasks_done(&mut t.view, tk.task_num) {
                            err = Some(e.0);
                        }
                    }
                }
                Act::Cut(i) => {
                    let r = row(i).unwrap();
                    s.tasks_cut(&mut t.clip, r.list, r.task);
                }
                Act::Copy(i) => {
                    let r = row(i).unwrap();
                    if let Err(e) = s.tasks_copy(&mut t.clip, r.list, r.task) {
                        err = Some(e.0);
                    }
                }
                Act::Paste => {
                    if let Err(e) = s.tasks_paste(&mut t.view, &mut t.clip) {
                        err = Some(e.0);
                    }
                }
                Act::Delete(i) => match row(i) {
                    Some(TaskRow { list: Some(l), .. }) => match s.tasks_delete_list_check(l.task_list_num) {
                        Ok(()) => t.ask = Some(Ask::DeleteList(l.task_list_num)),
                        Err(e) => err = Some(e.0),
                    },
                    Some(TaskRow { task: Some(tk), .. }) => match s.require(cd_model::EnumPermType::TaskDelete) {
                        Ok(()) => t.ask = Some(Ask::DeleteTask(tk.task_num)),
                        Err(e) => err = Some(e.0),
                    },
                    _ => {}
                },
                Act::Subscribe(i) => {
                    if let Some(l) = row(i).and_then(|r| r.list) {
                        match s.tasks_subscribe(&mut t.view, l.task_list_num) {
                            Ok(()) => err = Some("Done".into()),
                            Err(e) => err = Some(e.0),
                        }
                    }
                }
                Act::Unsubscribe(i) => {
                    if let Some(l) = row(i).and_then(|r| r.list) {
                        if let Err(e) = s.tasks_unsubscribe(&mut t.view, l.task_list_num) {
                            err = Some(e.0);
                        }
                    }
                }
                Act::SendToMe(i) => {
                    if let Some(tk) = row(i).and_then(|r| r.task) {
                        match s.tasks_send_to_me(&mut t.view, tk.task_num) {
                            Ok(e) => {
                                t.edits.push(TaskEditWin::new(t.next_id, e));
                                t.next_id += 1;
                            }
                            Err(e) => err = Some(e.0),
                        }
                    }
                }
                Act::GoTo(i) => {
                    if let Some(tk) = row(i).and_then(|r| r.task) {
                        goto = Some(tk.key_num);
                    }
                }
                Act::MarkRead(i) => {
                    if let Some(tk) = row(i).and_then(|r| r.task) {
                        if let Err(e) = s.tasks_mark_read(&mut t.view, tk.task_num) {
                            err = Some(e.0);
                        }
                    }
                }
                Act::Priority(i, d) => {
                    if let Some(tk) = row(i).and_then(|r| r.task) {
                        if let Err(e) = s.tasks_set_priority(&mut t.view, tk.task_num, d) {
                            err = Some(e.0);
                        }
                    }
                }
                Act::Archive(i) => {
                    if let Some(l) = row(i).and_then(|r| r.list) {
                        t.ask = Some(Ask::Archive(l.task_list_num));
                    }
                }
                Act::Unarchive(i) => {
                    if let Some(l) = row(i).and_then(|r| r.list) {
                        if let Err(e) = s.tasks_unarchive(&mut t.view, l.task_list_num) {
                            err = Some(e.0);
                        }
                    }
                }
            }
            if !matches!(a, Act::Cell(..)) && t.selected.is_some_and(|i| i >= t.view.rows.len()) {
                t.selected = None;
            }
        }
        if err.is_some() {
            t.error = err;
        }
        if let Some(p) = goto {
            self.select_patient_num(p)?;
        }
        if let Some(num) = search_goto {
            self.task_go_to(num)?;
        }
        Ok(())
    }

    /// FormOpenDental.TaskGoTo for a task: a patient is selected; an appointment's day opens in the book with it
    /// selected (a planned or unscheduled one says so and stays on the shown day).
    pub(super) fn task_go_to(&mut self, task_num: i64) -> Outcome<()> {
        let Some(tk) = self.session.db.select_one::<cd_model::Task>(task_num).map_err(|e| e.to_string())? else { return Ok(()) };
        if tk.object_type == cd_model::TaskObjectType::None || tk.key_num == 0 {
            return Ok(());
        }
        if tk.object_type == cd_model::TaskObjectType::Patient {
            return self.select_patient_num(tk.key_num);
        }
        if tk.object_type == cd_model::TaskObjectType::Appointment {
            let Some(a) = self.session.db.select_one::<cd_model::Appointment>(tk.key_num).map_err(|e| e.to_string())? else {
                return Err("Appointment has been deleted, so it's not available.".into());
            };
            self.select_patient_num(a.pat_num)?;
            if a.apt_status == cd_model::ApptStatus::Planned || a.apt_status == cd_model::ApptStatus::UnschedList {
                self.module = super::shell::Module::Appointments;
                return Err("Cannot navigate to appointment.  Use the Other Appointments button.".into());
            }
            self.schedule.date = a.apt_date_time.date();
            self.schedule.selected_apt = a.apt_num;
            self.switch_module(super::shell::Module::Appointments)?;
        }
        Ok(())
    }
}
