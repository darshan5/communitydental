//! Edit Appointment's To Task List: the existing task (when only one is allowed), else FormTaskListSelect ("Add Task")
//! and a new task attached to the appointment, copied to the other lists picked once it is saved.
use super::shell::Main;
use super::Outcome;
use cd_model::{TaskList, TaskObjectType};
use eframe::egui::{self, vec2, Button, Color32, RichText};

pub(super) struct Pick {
    apt_num: i64,
    /// The main window's Tasks button: a new task on this patient (FormTaskListSelect(Patient), no "Send to multiple").
    pat: Option<i64>,
    multi_allowed: bool,
    multi: bool,
    include_all: bool,
    lists: Vec<(TaskList, String)>,
    checked: Vec<bool>,
    sel: Option<usize>,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) pick: Option<Pick>,
    /// The new task and the other lists to copy it to after its window closes saved.
    pub(super) pending: Option<(i64, Vec<i64>)>,
    /// FormTasksForAppt: the appointment, its rows, and the task opened from it (the grid refills when it closes).
    pub(super) list: Option<(i64, Vec<cd_core::task_search::TaskSearchRow>, Option<i64>)>,
}

impl Main {
    /// butTask_Click.
    pub(super) fn appt_task_start(&mut self, apt_num: i64) -> Outcome<()> {
        let s = &mut self.session;
        s.db.ensure_connected().map_err(|e| e.to_string())?;
        if apt_num == 0 {
            self.info = Some("Save the appointment before adding a task to it.".into());
            return Ok(());
        }
        let multi_allowed = s.db.pref("TasksForApptAllowMultiple").map_err(|e| e.to_string())?.as_deref() == Some("1");
        if !multi_allowed {
            let tasks = s.appt_tasks(apt_num).map_err(|e| e.0)?;
            if tasks.len() == 1 {
                let e = s.task_edit_open(tasks[0].task_num).map_err(|e| e.0)?;
                return self.tasks_push_edit(e);
            }
            if tasks.len() > 1 {
                // Many attached: FormTasksForAppt.
                let rows = s.appt_task_rows(apt_num).map_err(|e| e.0)?;
                self.appt_task.list = Some((apt_num, rows, None));
                return Ok(());
            }
        }
        let lists = s.task_send_choices(TaskObjectType::Appointment, false).map_err(|e| e.0)?;
        let checked = vec![false; lists.len()];
        self.appt_task.pick = Some(Pick { apt_num, pat: None, multi_allowed, multi: false, include_all: false, lists, checked, sel: None, error: None });
        Ok(())
    }

    /// toolButTasks_Click: FormTaskListSelect for the patient's task lists ("Add Task - Select Task List").
    pub(super) fn appt_task_start_patient(&mut self, pat_num: i64) -> Outcome<()> {
        let s = &mut self.session;
        s.db.ensure_connected().map_err(|e| e.to_string())?;
        let lists = s.task_send_choices(TaskObjectType::Patient, false).map_err(|e| e.0)?;
        let checked = vec![false; lists.len()];
        self.appt_task.pick = Some(Pick { apt_num: 0, pat: Some(pat_num), multi_allowed: false, multi: false, include_all: false, lists, checked, sel: None, error: None });
        Ok(())
    }

    pub(super) fn appt_task_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        // The copies once the new task's window has closed saved (a cancelled new task is deleted).
        if let Some((num, lists)) = &self.appt_task.pending {
            if !self.task_edit_open_for(*num) {
                let (num, lists) = (*num, lists.clone());
                self.appt_task.pending = None;
                let saved = self.session.db.select_one::<cd_model::Task>(num).map_err(|e| e.to_string())?;
                if saved.is_some_and(|t| t.task_list_num != -1) && !lists.is_empty() {
                    self.session.task_save_copies(num, &lists).map_err(|e| e.0)?;
                }
            }
        }
        self.appt_task_list_show(ctx)?;
        let Some(p) = &mut self.appt_task.pick else { return Ok(()) };
        let mut open = true;
        let (mut ok, mut cancel, mut refill) = (false, false, false);
        egui::Window::new("Add Task - Select Task List").id(egui::Id::unique("appt_task_pick")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if p.pat.is_none() {
                    ui.add_enabled_ui(p.multi_allowed, |ui| ui.checkbox(&mut p.multi, "Send to multiple"));
                }
                if ui.checkbox(&mut p.include_all, "Include All").changed() {
                    refill = true;
                }
            });
            egui::ScrollArea::vertical().max_height(320.0).min_scrolled_height(320.0).show(ui, |ui| {
                ui.set_width(340.0);
                for (i, (l, path)) in p.lists.iter().enumerate() {
                    let text = if path.is_empty() { l.descript.clone() } else { path.clone() };
                    if p.multi {
                        ui.checkbox(&mut p.checked[i], text);
                    } else {
                        let r = ui.selectable_label(p.sel == Some(i), text);
                        if r.clicked() {
                            p.sel = Some(i);
                        }
                        if r.double_clicked() {
                            ok = true;
                        }
                    }
                }
            });
            if let Some(e) = &p.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    ok |= ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if refill {
            let ot = if p.pat.is_some() { TaskObjectType::Patient } else { TaskObjectType::Appointment };
            p.lists = self.session.task_send_choices(ot, p.include_all).map_err(|e| e.0)?;
            p.checked = vec![false; p.lists.len()];
            p.sel = None;
        }
        if ok {
            let picked: Vec<i64> = if p.multi {
                p.lists.iter().zip(&p.checked).filter(|(_, c)| **c).map(|(l, _)| l.0.task_list_num).collect()
            } else {
                p.sel.and_then(|i| p.lists.get(i)).map(|l| vec![l.0.task_list_num]).unwrap_or_default()
            };
            if picked.is_empty() {
                p.error = Some("Please select an item first.".into());
                return Ok(());
            }
            let (apt, pat) = (p.apt_num, p.pat);
            self.appt_task.pick = None;
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            let e = match pat {
                Some(pn) => self.session.patient_task_new(pn, picked[0]).map_err(|e| e.0)?,
                None => self.session.appt_task_new(apt, picked[0]).map_err(|e| e.0)?,
            };
            let num = e.task.task_num;
            self.tasks_push_edit(e)?;
            self.appt_task.pending = Some((num, picked[1..].to_vec()));
            return Ok(());
        }
        if cancel || !open {
            self.appt_task.pick = None;
        }
        Ok(())
    }
}

impl Main {
    /// FormTasksForAppt: Created, Completed, Description (the row's note under it, its colour); double-click opens the
    /// task, and the grid refills when the task window closes.
    fn appt_task_list_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some((apt, _, editing)) = &self.appt_task.list else { return Ok(()) };
        let apt = *apt;
        if let Some(num) = *editing {
            if self.task_edit_open_for(num) {
                return Ok(());
            }
            let rows = self.session.appt_task_rows(apt).map_err(|e| e.0)?;
            self.appt_task.list = Some((apt, rows, None));
        }
        let Some((_, rows, _)) = &self.appt_task.list else { return Ok(()) };
        let mut open = true;
        let mut opened: Option<i64> = None;
        egui::Window::new("Tasks for Appointment").id(egui::Id::unique("appt_task_list")).collapsible(false).open(&mut open).default_size(vec2(520.0, 360.0)).show(ctx, |ui| {
            egui::Grid::new("appt_task_list_grid").striped(true).num_columns(3).min_col_width(70.0).show(ui, |ui| {
                ui.strong("Created");
                ui.strong("Completed");
                ui.strong("Description");
                ui.end_row();
                for r in rows {
                    let c = Color32::from_rgb((r.color >> 16) as u8, (r.color >> 8) as u8, r.color as u8);
                    let a = ui.add(egui::Label::new(RichText::new(&r.created).color(c)).sense(egui::Sense::click()));
                    let b = ui.add(egui::Label::new(RichText::new(&r.completed).color(c)).sense(egui::Sense::click()));
                    let mut text = r.description.clone();
                    if !r.note.is_empty() {
                        text += &format!("\n{}", r.note);
                    }
                    let d = ui.add(egui::Label::new(RichText::new(text).color(c)).sense(egui::Sense::click()));
                    if a.double_clicked() || b.double_clicked() || d.double_clicked() {
                        opened = Some(r.task_num);
                    }
                    ui.end_row();
                }
            });
        });
        if !open {
            self.appt_task.list = None;
            return Ok(());
        }
        if let Some(num) = opened {
            match self.session.task_edit_open(num) {
                Ok(e) => {
                    self.tasks_push_edit(e)?;
                    if let Some(l) = &mut self.appt_task.list {
                        l.2 = Some(num);
                    }
                }
                Err(_) => self.info = Some("The task no longer exists.".into()),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
impl Main {
    /// FormTasksForAppt's rows, when it is open.
    pub(super) fn appt_task_test_list(&self) -> Option<Vec<String>> {
        self.appt_task.list.as_ref().map(|(_, rows, _)| rows.iter().map(|r| format!("{} {}", r.description, r.note)).collect())
    }

    /// Picks the list with this description in the open picker; false when it isn't offered.
    pub(super) fn appt_task_test_pick(&mut self, descript: &str) -> bool {
        let Some(p) = &mut self.appt_task.pick else { return false };
        match p.lists.iter().position(|(l, _)| l.descript == descript) {
            Some(i) => {
                p.sel = Some(i);
                true
            }
            None => false,
        }
    }
}
