//! Tools > Ortho Auto Claims (FormOrthoAutoClaims) and Misc Tools > Move Subscribers (FormSubscriberMove), Patient
//! Status Setter (FormPatientStatusTool) and Telephone Numbers (FormTelephone).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_ins::{PlanFilter, PlanRow};
use cd_core::tools_more2::{status_text, OrthoRow, StatusRow, STATUS_TOOL_STATUSES};
use cd_core::Session;
use cd_model::{EnumPermType, PatientStatus};
use eframe::egui::{self, Button, ComboBox, Id, TextEdit};
use std::collections::VecDeque;

#[cfg(test)]
#[path = "tools_more2_test.rs"]
mod tools_more2_test;

/// The Misc Tools items this file opens.
pub(super) const MISC: [&str; 3] = ["Move Subscribers", "Patient Status Setter", "Telephone Numbers"];

pub(super) struct StatusWin {
    pub from: usize,
    pub to: usize,
    pub since: String,
    pub opts: [bool; 3],
    /// None: All.
    pub clinic: Option<i64>,
    pub clinics: Vec<(i64, String)>,
    pub clinics_on: bool,
    pub rows: Vec<StatusRow>,
    pub sel: Vec<usize>,
    pub ask: bool,
    pub done: Option<String>,
}

impl StatusWin {
    fn to_list(&self) -> Vec<PatientStatus> {
        let from = STATUS_TOOL_STATUSES[self.from];
        STATUS_TOOL_STATUSES.iter().copied().filter(|x| *x != from && *x != PatientStatus::Deleted).collect()
    }
}

pub(super) struct PlanPick {
    pub into: bool,
    pub f: PlanFilter,
    pub rows: Vec<PlanRow>,
    pub sel: Option<usize>,
}

pub(super) struct MoveWin {
    pub from: Option<(i64, String)>,
    pub into: Option<(i64, String)>,
    pub pick: Option<PlanPick>,
    pub ask: bool,
}

pub(super) struct OrthoWin {
    pub rows: Vec<OrthoRow>,
    pub clinics_on: bool,
    pub restricted: bool,
    pub clinic: Option<i64>,
    pub clinics: Vec<(i64, String)>,
    pub sel: Vec<usize>,
    pub ask: bool,
}

impl OrthoWin {
    fn shown(&self) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|i| {
                let c = self.clinic.unwrap_or(0);
                !(self.clinics_on && (self.restricted || self.clinic.is_some()) && c != self.rows[*i].clinic_num)
            })
            .collect()
    }
}

#[derive(Default)]
pub struct State {
    pub(super) msgs: VecDeque<String>,
    pub(super) telephone: bool,
    pub(super) status: Option<StatusWin>,
    pub(super) mv: Option<MoveWin>,
    pub(super) ortho: Option<OrthoWin>,
}

fn clinic_list(s: &mut Session) -> Vec<(i64, String)> {
    let user = s.user.clone();
    cd_core::clinics::for_user(&mut s.db, &user, false).unwrap_or_default().into_iter().map(|c| (c.clinic_num, c.abbr)).collect()
}

fn multi_click(selected: &mut Vec<usize>, i: usize, ctrl: bool) {
    if ctrl {
        if let Some(k) = selected.iter().position(|x| *x == i) {
            selected.remove(k);
        } else {
            selected.push(i);
        }
    } else {
        *selected = vec![i];
    }
}

impl Main {
    /// Tools > Ortho Auto Claims, after Late Charges in 24.3's menu.
    pub(super) fn tools_more2_ortho_menu(&mut self, ui: &mut egui::Ui, busy: bool) {
        if ui.add_enabled(!busy, Button::new("Ortho Auto Claims")).clicked() {
            self.tools_more2_open("Ortho Auto Claims");
            ui.close();
        }
    }

    pub(super) fn tools_more2_open(&mut self, name: &str) {
        let st = &mut self.tools_more2;
        let s = &mut self.session;
        let perm = match name {
            "Move Subscribers" => Some(EnumPermType::InsPlanChangeSubsc),
            "Patient Status Setter" => Some(EnumPermType::SecurityAdmin),
            "Telephone Numbers" => Some(EnumPermType::Setup),
            _ => None,
        };
        if let Some(p) = perm {
            if let Err(e) = s.require(p) {
                st.msgs.push_back(e.0);
                return;
            }
        }
        let today = s.today();
        match name {
            "Telephone Numbers" => st.telephone = true,
            "Move Subscribers" => st.mv = Some(MoveWin { from: None, into: None, pick: None, ask: false }),
            "Patient Status Setter" => {
                let on = cd_core::clinics::enabled(&mut s.db).unwrap_or(false);
                let since = today.checked_sub_months(chrono::Months::new(24)).unwrap_or(today);
                st.status = Some(StatusWin {
                    from: 0,
                    to: 0,
                    since: cd_core::format::short_date_raw(since),
                    opts: [true; 3],
                    clinic: None,
                    clinics: if on { clinic_list(s) } else { vec![] },
                    clinics_on: on,
                    rows: vec![],
                    sel: vec![],
                    ask: false,
                    done: None,
                });
            }
            "Ortho Auto Claims" => match s.ortho_outstanding() {
                Err(e) => st.msgs.push_back(e.0),
                Ok(rows) => {
                    let on = cd_core::clinics::enabled(&mut s.db).unwrap_or(false);
                    let restricted = s.user.clinic_is_restricted;
                    let cur = cd_core::clinics::current();
                    st.ortho = Some(OrthoWin {
                        rows,
                        clinics_on: on,
                        restricted,
                        // IncludeAll unless restricted; All when the current clinic is 0, else the current clinic.
                        clinic: if !restricted && cur == 0 { None } else { Some(cur) },
                        clinics: if on { clinic_list(s) } else { vec![] },
                        sel: vec![],
                        ask: false,
                    });
                }
            },
            _ => {}
        }
    }

    pub(super) fn tools_more2_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.tools_more2;
        let s = &mut self.session;
        if let Some(m) = st.msgs.front().cloned() {
            egui::Modal::new(Id::unique("tm2_msg")).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(m.replace("\r\n", "\n"));
                if ui.button("OK").clicked() {
                    st.msgs.pop_front();
                }
            });
            return Ok(());
        }
        let mut changed = false;
        show_telephone(ctx, st, s);
        changed |= show_status(ctx, st, s);
        changed |= show_move(ctx, st, s);
        changed |= show_ortho(ctx, st, s);
        if changed {
            return self.after_change();
        }
        Ok(())
    }
}

fn show_telephone(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if !st.telephone {
        return;
    }
    let mut open = true;
    egui::Window::new("Telephone Numbers").id(Id::unique("tm2_tel")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.label("This will reformat all telephone numbers in the database (patients, carriers and emergency contacts) as (###)###-####.");
        if ui.button("Reformat").clicked() {
            match s.telephone_reformat() {
                Ok(()) => st.msgs.push_back("Telephone numbers reformatted.".into()),
                Err(e) => st.msgs.push_back(e.0),
            }
        }
    });
    if !open {
        st.telephone = false;
    }
}

fn show_status(ctx: &egui::Context, st: &mut State, s: &mut Session) -> bool {
    let Some(w) = st.status.as_mut() else { return false };
    let mut changed = false;
    if let Some(t) = w.done.clone() {
        egui::Window::new("Done").id(Id::unique("tm2_status_done")).collapsible(false).default_size([560.0, 320.0]).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                let mut t2 = t.replace("\r\n", "\n");
                ui.add(TextEdit::multiline(&mut t2).desired_width(f32::INFINITY));
            });
            if ui.button("OK").clicked() {
                w.done = None;
            }
        });
        return false;
    }
    let from = STATUS_TOOL_STATUSES[w.from];
    let tos = w.to_list();
    let to = tos.get(w.to).copied().unwrap_or(PatientStatus::Patient);
    if w.ask {
        let mut ans = None;
        egui::Modal::new(Id::unique("tm2_status_ask")).show(ctx, |ui| {
            ui.label(Session::status_tool_question(from, to).replace("\r\n", "\n"));
            ui.horizontal(|ui| {
                if ui.button("Yes").clicked() {
                    ans = Some(true);
                }
                if ui.button("No").clicked() {
                    ans = Some(false);
                }
            });
        });
        let Some(yes) = ans else { return false };
        w.ask = false;
        if yes {
            let rows: Vec<StatusRow> = w.sel.iter().filter_map(|i| w.rows.get(*i).cloned()).collect();
            match s.status_tool_run(&rows, from, to) {
                Ok(t) => {
                    w.done = Some(t);
                    changed = true;
                    fill_status(w, s, &mut st.msgs);
                }
                Err(e) => st.msgs.push_back(e.0),
            }
        }
        return changed;
    }
    let mut open = true;
    egui::Window::new("Patient Status Setter").id(Id::unique("tm2_status")).open(&mut open).collapsible(false).default_size([760.0, 560.0]).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label("Criteria");
                ComboBox::from_id_salt("tm2_from").selected_text(status_text(from)).show_ui(ui, |ui| {
                    for (i, x) in STATUS_TOOL_STATUSES.iter().enumerate() {
                        if ui.selectable_label(w.from == i, status_text(*x)).clicked() && w.from != i {
                            w.from = i;
                            w.to = 0;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Since");
                    ui.add(TextEdit::singleline(&mut w.since).desired_width(90.0));
                });
                for (i, t) in ["Planned Procedures", "Completed Procedures", "Appointments"].iter().enumerate() {
                    ui.checkbox(&mut w.opts[i], *t);
                }
                if w.clinics_on {
                    let text = match w.clinic {
                        None => "All".to_string(),
                        Some(c) => w.clinics.iter().find(|x| x.0 == c).map_or(String::new(), |x| x.1.clone()),
                    };
                    ComboBox::from_id_salt("tm2_status_clinic").selected_text(text).show_ui(ui, |ui| {
                        if ui.selectable_label(w.clinic.is_none(), "All").clicked() {
                            w.clinic = None;
                        }
                        for (n, a) in w.clinics.clone() {
                            if ui.selectable_label(w.clinic == Some(n), a).clicked() {
                                w.clinic = Some(n);
                            }
                        }
                    });
                }
                if ui.button("Create List").clicked() {
                    if !w.opts.iter().any(|x| *x) {
                        st.msgs.push_back("Please select an option from the list.".into());
                    } else if cd_core::format::parse_short_date(&w.since).is_none() {
                        st.msgs.push_back("Please select a valid from and to date.".into());
                    } else {
                        fill_status(w, s, &mut st.msgs);
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                let mut cols: Vec<(&str, f32)> = vec![("PatNum", 75.0), ("PatStatusCur", 100.0), ("Last Name", 125.0), ("First Name", 125.0), ("Middle Name", 125.0), ("Birthdate", 75.0)];
                if w.clinics_on {
                    cols.push(("Clinic", 75.0));
                }
                let mut g = Grid::new("Patients", &cols);
                for r in &w.rows {
                    let abbr = if w.clinics_on { Some(w.clinics.iter().find(|x| x.0 == r.clinic_num).map_or(String::new(), |x| x.1.clone())) } else { None };
                    g.add(cells(r.cells(abbr.as_deref())));
                }
                let sel = w.sel.clone();
                let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
                let r = widgets::grid_with_room(ui, "tm2_status_rows", &g, 76.0, f32::INFINITY, |i| sel.contains(&i));
                if let Some(i) = r.clicked {
                    multi_click(&mut w.sel, i, ctrl);
                }
                ui.horizontal(|ui| {
                    if ui.button("Select All").clicked() {
                        w.sel = (0..w.rows.len()).collect();
                    }
                    if ui.button("Deselect All").clicked() {
                        w.sel.clear();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Change Patient Status To");
                    ComboBox::from_id_salt("tm2_to").selected_text(status_text(to)).show_ui(ui, |ui| {
                        for (i, x) in tos.iter().enumerate() {
                            if ui.selectable_label(w.to == i, status_text(*x)).clicked() {
                                w.to = i;
                            }
                        }
                    });
                    if ui.button("Run").clicked() {
                        if w.sel.is_empty() {
                            st.msgs.push_back("Please make a selection first".into());
                        } else {
                            w.ask = true;
                        }
                    }
                });
            });
        });
    });
    if !open {
        st.status = None;
    }
    changed
}

fn fill_status(w: &mut StatusWin, s: &mut Session, msgs: &mut VecDeque<String>) {
    let since = cd_core::format::parse_short_date(&w.since).unwrap_or_else(|| s.today());
    let clinics: Vec<i64> = if !w.clinics_on {
        vec![]
    } else {
        match w.clinic {
            None => w.clinics.iter().map(|x| x.0).collect(),
            Some(c) => vec![c],
        }
    };
    match s.status_tool_list(STATUS_TOOL_STATUSES[w.from], since, w.opts[0], w.opts[1], w.opts[2], &clinics) {
        Ok(r) => {
            w.rows = r;
            w.sel.clear();
        }
        Err(e) => msgs.push_back(e.0),
    }
}

fn show_move(ctx: &egui::Context, st: &mut State, s: &mut Session) -> bool {
    let Some(w) = st.mv.as_mut() else { return false };
    if let Some(p) = w.pick.as_mut() {
        let mut open = true;
        let mut chosen: Option<Option<(i64, String)>> = None;
        egui::Window::new("Select Insurance Plan").id(Id::unique("tm2_plan_pick")).open(&mut open).collapsible(false).default_size([900.0, 480.0]).show(ctx, |ui| {
            let mut search = false;
            ui.horizontal(|ui| {
                ui.label("Carrier");
                search |= ui.add(TextEdit::singleline(&mut p.f.carrier).desired_width(140.0)).changed();
                ui.label("Group Name");
                search |= ui.add(TextEdit::singleline(&mut p.f.group_name).desired_width(120.0)).changed();
                ui.label("Group Num");
                search |= ui.add(TextEdit::singleline(&mut p.f.group_num).desired_width(100.0)).changed();
            });
            if search {
                p.rows = s.ins_plans_list(&p.f).unwrap_or_default();
                p.sel = None;
            }
            let cols = [("Employer", 140.0), ("Carrier", 140.0), ("Phone", 90.0), ("Address", 120.0), ("City", 80.0), ("ST", 30.0), ("Zip", 50.0), ("Group#", 70.0), ("Group Name", 110.0), ("noE", 30.0), ("ElectID", 50.0), ("Subs", 40.0)];
            let mut g = Grid::new("Insurance Plans", &cols);
            for r in &p.rows {
                g.add(cells(r.cells.clone()));
            }
            let r = widgets::grid_with_room(ui, "tm2_plan_rows", &g, 40.0, f32::INFINITY, |i| p.sel == Some(i));
            if let Some(i) = r.clicked {
                p.sel = Some(i);
            }
            let dbl = r.double_clicked.is_some();
            if dbl || ui.button("OK").clicked() {
                if let Some(row) = p.sel.and_then(|i| p.rows.get(i)) {
                    chosen = Some(Some((row.plan_num, row.cells.get(1).cloned().unwrap_or_default())));
                }
            }
        });
        if let Some(Some(c)) = chosen {
            if p.into {
                w.into = Some(c);
            } else {
                w.from = Some(c);
            }
            w.pick = None;
        } else if !open {
            w.pick = None;
        }
        return false;
    }
    if w.ask {
        let mut ans = None;
        egui::Modal::new(Id::unique("tm2_move_ask")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label(Session::SUBSCRIBER_MOVE_QUESTION.replace("\r\n", "\n"));
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    ans = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    ans = Some(false);
                }
            });
        });
        let Some(yes) = ans else { return false };
        w.ask = false;
        if yes {
            let (from, into) = (w.from.as_ref().map_or(0, |x| x.0), w.into.as_ref().map_or(0, |x| x.0));
            match s.subscriber_move(from, into) {
                Ok(n) => {
                    st.msgs.push_back(format!("Count of Subscribers Moved: {n}"));
                    st.mv = None;
                    return true;
                }
                // A validation failure keeps the window open.
                Err(e) => st.msgs.push_back(e.0),
            }
        }
        return false;
    }
    let mut open = true;
    let mut close = false;
    egui::Window::new("Move Subscribers").id(Id::unique("tm2_move")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        for into in [false, true] {
            ui.horizontal(|ui| {
                ui.label(if into { "Insurance Plan To" } else { "Insurance Plan From" });
                let slot = if into { &w.into } else { &w.from };
                let mut t = slot.as_ref().map_or(String::new(), |x| x.1.clone());
                ui.add_enabled(false, TextEdit::singleline(&mut t).desired_width(220.0));
                if ui.button("...").clicked() {
                    let f = PlanFilter::default();
                    let rows = s.ins_plans_list(&f).unwrap_or_default();
                    w.pick = Some(PlanPick { into, f, rows, sel: None });
                }
                if ui.button("View").clicked() {
                    let valid = slot.as_ref().is_some_and(|x| s.db.select_one::<cd_model::InsPlan>(x.0).ok().flatten().is_some());
                    if !valid {
                        st.msgs.push_back("Valid insurance plan not selected.\r\nPlease select a valid insurance plan using the picker button.".into());
                    } else {
                        st.msgs.push_back("Viewing the plan from this window is not built yet in this program; open it from Lists > Insurance Plans.".into());
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                match s.subscriber_move_check(w.from.as_ref().map(|x| x.0), w.into.as_ref().map(|x| x.0)) {
                    Ok(()) => w.ask = true,
                    Err(e) => st.msgs.push_back(e.0),
                }
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    if !open || close {
        let _ = s.subscriber_move_cancel();
        st.mv = None;
    }
    false
}

fn show_ortho(ctx: &egui::Context, st: &mut State, s: &mut Session) -> bool {
    let Some(w) = st.ortho.as_mut() else { return false };
    let today = s.today();
    if w.ask {
        let mut ans = None;
        egui::Modal::new(Id::unique("tm2_ortho_ask")).show(ctx, |ui| {
            ui.label(Session::ORTHO_GENERATE_QUESTION);
            ui.horizontal(|ui| {
                if ui.button("Yes").clicked() {
                    ans = Some(true);
                }
                if ui.button("No").clicked() {
                    ans = Some(false);
                }
            });
        });
        let Some(yes) = ans else { return false };
        w.ask = false;
        if yes {
            let shown = w.shown();
            let rows: Vec<OrthoRow> = w.sel.iter().filter_map(|i| shown.get(*i)).map(|i| w.rows[*i].clone()).collect();
            match s.ortho_generate(&rows) {
                Ok(g) => {
                    st.msgs.push_back(g.message);
                    w.rows.retain(|r| !g.succeeded.contains(&r.pat_plan_num));
                    w.sel.clear();
                    return true;
                }
                Err(e) => st.msgs.push_back(e.0),
            }
        }
        return false;
    }
    let mut open = true;
    egui::Window::new("Ortho Auto Claims").id(Id::unique("tm2_ortho")).open(&mut open).collapsible(false).default_size([900.0, 520.0]).show(ctx, |ui| {
        if w.clinics_on {
            ui.horizontal(|ui| {
                ui.label("Clinic");
                let text = match w.clinic {
                    None => "All".to_string(),
                    Some(c) => w.clinics.iter().find(|x| x.0 == c).map_or(String::new(), |x| x.1.clone()),
                };
                ComboBox::from_id_salt("tm2_ortho_clinic").selected_text(text).show_ui(ui, |ui| {
                    if !w.restricted && ui.selectable_label(w.clinic.is_none(), "All").clicked() {
                        w.clinic = None;
                        w.sel.clear();
                    }
                    for (n, a) in w.clinics.clone() {
                        if ui.selectable_label(w.clinic == Some(n), a).clicked() {
                            w.clinic = Some(n);
                            w.sel.clear();
                        }
                    }
                });
            });
        }
        let (pw, cw) = if w.clinics_on { (140.0, 200.0) } else { (180.0, 220.0) };
        let mut cols: Vec<(&str, f32)> = vec![("Patient", pw), ("Carrier", cw), ("TxMonths", 70.0), ("Banding", 80.0), ("MonthsRem", 100.0), ("#Sent", 60.0), ("LastSent", 80.0), ("NextClaim", 80.0)];
        if w.clinics_on {
            cols.push(("Clinic", 80.0));
        }
        let mut g = Grid::new("Outstanding Auto Ortho Claims", &cols);
        let shown = w.shown();
        ui.horizontal(|ui| {
            if ui.button("Select All").clicked() {
                w.sel = (0..shown.len()).collect();
            }
            if ui.button("Generate Claims").clicked() {
                if w.sel.is_empty() {
                    st.msgs.push_back("Please select the rows for which you would like to create procedures and claims.".into());
                } else {
                    w.ask = true;
                }
            }
        });
        for i in &shown {
            let r = &w.rows[*i];
            let abbr = if w.clinics_on { Some(w.clinics.iter().find(|x| x.0 == r.clinic_num).map_or(String::new(), |x| x.1.clone())) } else { None };
            g.add(cells(r.cells(today, abbr.as_deref())));
        }
        let sel = w.sel.clone();
        let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
        let r = widgets::grid_with(ui, "tm2_ortho_rows", &g, |i| sel.contains(&i));
        if let Some(i) = r.clicked {
            multi_click(&mut w.sel, i, ctrl);
        }
    });
    if !open {
        st.ortho = None;
    }
    false
}
