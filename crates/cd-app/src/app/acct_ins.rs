//! The Family module's Add Insurance (ToolButIns_Click: "Is this patient the subscriber?", FormSubscriberSelect,
//! FrmInsSelectSubscr, then the insurance plan window with the patient plan part), the insurance grid's double click
//! opening a patient's plan, and the Account module's Communications Log grid and Ins Rem / DPlan Rem boxes.
use super::setup_ins::plan as plan_win;
use super::shell::Main;
use super::Outcome;
use cd_core::acct_ins::{InsBox, SubChoice};
use eframe::egui::{self, Id, RichText};

#[derive(Default)]
pub enum Step {
    #[default]
    None,
    /// "Is this patient the subscriber?" (Yes/No/Cancel).
    AskSelf,
    /// FormSubscriberSelect: the family's members.
    Subscriber(Vec<(i64, String)>),
    /// FrmInsSelectSubscr: the subscriber's plans, New.
    Sub(i64, Vec<SubChoice>, Option<usize>),
}

#[derive(Default)]
pub struct AddIns {
    pub pat_num: i64,
    pub step: Step,
    pub win: Option<plan_win::PlanWin>,
}

impl Main {
    /// The Add Insurance button.
    pub(super) fn acct_ins_add(&mut self, pat_num: i64) -> Outcome<()> {
        self.session.fam_add_ins_check(pat_num).map_err(|e| e.0)?;
        self.fam_tools.ins = AddIns { pat_num, step: Step::AskSelf, win: None };
        Ok(())
    }

    /// gridIns_CellDoubleClick on a plan's column.
    pub(super) fn acct_ins_open(&mut self, pat_num: i64, col: usize) -> Outcome<()> {
        if col == 0 {
            return Ok(());
        }
        let plans = self.session.db.select::<cd_model::PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (pat_num,)).map_err(|e| e.to_string())?;
        let Some(pp) = plans.get(col - 1) else { return Ok(()) };
        let e = match self.session.pat_plan_open(pp.pat_plan_num) {
            Ok(e) => e,
            Err(_) => return Err("Insurance plan for this patient no longer exists.  Refresh the module.".into()),
        };
        let w = plan_win::open_pat(&mut self.session, e);
        self.fam_tools.ins = AddIns { pat_num, step: Step::None, win: Some(w) };
        Ok(())
    }

    fn acct_ins_attach(&mut self, subscriber: i64, sub: Option<i64>) -> Outcome<()> {
        let pat_num = self.fam_tools.ins.pat_num;
        let e = self.session.fam_add_ins(pat_num, subscriber, sub).map_err(|e| e.0)?;
        self.fam_tools.ins.win = Some(plan_win::open_pat(&mut self.session, e));
        self.fam_tools.ins.step = Step::None;
        Ok(())
    }

    /// Picking a subscriber done: FrmInsSelectSubscr when they have plans, otherwise a new plan.
    fn acct_ins_subscriber(&mut self, subscriber: i64) -> Outcome<()> {
        let subs = self.session.fam_sub_choices(subscriber).map_err(|e| e.0)?;
        if subs.is_empty() {
            return self.acct_ins_attach(subscriber, None);
        }
        self.fam_tools.ins.step = Step::Sub(subscriber, subs, None);
        Ok(())
    }

    pub(super) fn acct_ins_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let pat_num = self.fam_tools.ins.pat_num;
        match std::mem::take(&mut self.fam_tools.ins.step) {
            Step::None => {}
            Step::AskSelf => {
                let mut answer = None;
                egui::Modal::new(Id::unique("add_ins_self")).show(ctx, |ui| {
                    ui.label("Is this patient the subscriber?");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        for (t, a) in [("Yes", 1), ("No", 2), ("Cancel", 0)] {
                            if ui.button(t).clicked() {
                                answer = Some(a);
                            }
                        }
                    });
                });
                match answer {
                    None => self.fam_tools.ins.step = Step::AskSelf,
                    Some(1) => self.acct_ins_subscriber(pat_num)?,
                    Some(2) => {
                        let list = self.session.fam_subscriber_choices(pat_num).map_err(|e| e.0)?;
                        self.fam_tools.ins.step = Step::Subscriber(list);
                    }
                    _ => {}
                }
            }
            Step::Subscriber(list) => {
                let (mut pick, mut cancel) = (None, false);
                egui::Modal::new(Id::unique("add_ins_subscriber")).show(ctx, |ui| {
                    ui.set_width(320.0);
                    ui.label(RichText::new("Select Subscriber").strong());
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for (n, name) in &list {
                            if ui.selectable_label(false, name).double_clicked() {
                                pick = Some(*n);
                            }
                        }
                    });
                    cancel = ui.button("Cancel").clicked();
                });
                match (pick, cancel) {
                    (Some(n), _) => self.acct_ins_subscriber(n)?,
                    (None, true) => {}
                    _ => self.fam_tools.ins.step = Step::Subscriber(list),
                }
            }
            Step::Sub(subscriber, list, mut sel) => {
                let (mut ok, mut new, mut cancel, mut dbl) = (false, false, false, false);
                egui::Modal::new(Id::unique("add_ins_sub")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.label(RichText::new("Select Insurance Plan").strong());
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for (i, c) in list.iter().enumerate() {
                            let r = ui.selectable_label(sel == Some(i), &c.text);
                            if r.clicked() {
                                sel = Some(i);
                            }
                            if r.double_clicked() {
                                sel = Some(i);
                                dbl = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        new = ui.button("New Plan").clicked();
                        ok = ui.button("OK").clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                });
                if new {
                    return self.acct_ins_attach(subscriber, None);
                }
                if cancel {
                    return Ok(());
                }
                if ok || dbl {
                    match sel {
                        None if ok => {
                            self.fam_tools.ins.step = Step::Sub(subscriber, list, sel);
                            return Err("Please select a plan first.".into());
                        }
                        Some(i) => {
                            let num = list[i].ins_sub_num;
                            if let Err(e) = self.session.fam_sub_pick_check(num, pat_num) {
                                self.fam_tools.ins.step = Step::Sub(subscriber, list, sel);
                                return Err(e.0);
                            }
                            return self.acct_ins_attach(subscriber, Some(num));
                        }
                        None => {}
                    }
                }
                self.fam_tools.ins.step = Step::Sub(subscriber, list, sel);
            }
        }
        let Some(w) = self.fam_tools.ins.win.as_mut() else { return Ok(()) };
        let (mut closed, mut saved) = (false, false);
        let msg = plan_win::show(ctx, &mut self.session, w, &mut closed, &mut saved);
        if closed {
            let mut w = self.fam_tools.ins.win.take().unwrap();
            if !saved {
                if let Some(pp) = plan_win::take_pat(&mut w) {
                    self.session.pat_plan_cancel(&pp).map_err(|e| e.0)?;
                }
            }
            // ModuleSelected.
            self.family = None;
            self.account = None;
        }
        match msg {
            Some(m) => Err(m),
            None => Ok(()),
        }
    }
}

/// The Ins Rem (or DPlan Rem) label and, while the pointer is over it, the boxes (labelInsRem_MouseEnter).
pub(super) fn ins_rem_label(ui: &mut egui::Ui, b: &InsBox) {
    let label = if b.discount.is_some() { "DPlan\nRem" } else { "Ins\nRem" };
    let r = egui::Frame::new().fill(egui::Color32::LIGHT_GRAY).corner_radius(4).inner_margin(4).show(ui, |ui| ui.label(RichText::new(label).small())).response;
    r.on_hover_ui(|ui| {
        if let Some(d) = &b.discount {
            ui.label(RichText::new("Discount Plan").strong());
            egui::Grid::new("dplan_box").num_columns(2).show(ui, |ui| {
                for (n, v) in ["Annual Max", "Adj Used", "Adj Remaining"].iter().zip(d) {
                    ui.label(*n);
                    ui.label(v);
                    ui.end_row();
                }
            });
            return;
        }
        ui.horizontal_top(|ui| {
            for (title, rows, id) in [("Family Insurance", &b.family, "fam_ins_box"), ("Individual Insurance", &b.individual, "ind_ins_box")] {
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).strong());
                    egui::Grid::new(id).num_columns(3).show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new("Primary").small());
                        ui.label(RichText::new("Secondary").small());
                        ui.end_row();
                        for r in rows {
                            ui.label(&r[0]);
                            ui.label(&r[1]);
                            ui.label(&r[2]);
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(10.0);
            }
        });
    });
}

#[cfg(test)]
#[path = "acct_ins_test.rs"]
mod acct_ins_test;
