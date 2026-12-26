//! The Family module's toolbar (ControlFamily.LayoutToolBar and its buttons): Add, Delete, Set Guarantor and Move
//! for family members, and the Super Family buttons, with 24.3's questions.
use super::shell::{Main, PickFor};
use super::Outcome;
use cd_core::family_tools::{DeleteStart, MoveStart, SuperAddStart, MOVE_GUAR_Q, MOVE_MEMBER_Q, MOVE_NEW_FAMILY_Q, MOVE_SELECT_Q, SUPER_MERGE_Q};
use eframe::egui::{self, Id};

/// A question the toolbar is waiting on, and what each answer goes on to.
#[derive(Clone, Debug, PartialEq)]
pub enum Q {
    /// "Delete Patient?" (OK/Cancel).
    Delete(i64),
    /// "Make the selected patient the guarantor?" (OK/Cancel).
    Guarantor(i64),
    /// MovePats' first question (Yes/No), then the select question.
    MoveGuar(i64, bool),
    /// "Select the family to move this patient to ..." (OK/Cancel), then Select Patient for the guarantor (true) or a member.
    MoveSelect(i64, Option<bool>),
    /// "Preparing to move family member ..." (Yes/No).
    MoveMember(i64),
    /// "Create new family instead ...?" (Yes/No/Cancel).
    MoveNewFamily(i64),
    /// The super family merge question (Yes/No/Cancel) for the picked patient.
    SuperMerge(i64, i64),
    /// Disband's question (OK/Cancel).
    Disband(i64, String),
}

#[derive(Default)]
pub struct State {
    pub q: Option<Q>,
    /// The window's patient and how a picked patient is used (the guarantor's merged members for Move).
    pub moving: Option<(i64, Option<bool>)>,
    pub super_adding: Option<i64>,
    /// Add Insurance's steps and the insurance plan window opened from the module.
    pub ins: super::acct_ins::AddIns,
}

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Yes,
    No,
    Cancel,
}

fn text(q: &Q) -> String {
    match q {
        Q::Delete(_) => "Delete Patient?".into(),
        Q::Guarantor(_) => "Make the selected patient the guarantor?".into(),
        Q::MoveGuar(..) => MOVE_GUAR_Q.into(),
        Q::MoveSelect(..) => MOVE_SELECT_Q.into(),
        Q::MoveMember(_) => MOVE_MEMBER_Q.into(),
        Q::MoveNewFamily(_) => MOVE_NEW_FAMILY_Q.into(),
        Q::SuperMerge(..) => SUPER_MERGE_Q.into(),
        Q::Disband(_, t) => t.clone(),
    }
}

/// The buttons each question has: OK/Cancel, Yes/No or Yes/No/Cancel.
fn buttons(q: &Q) -> &'static [(&'static str, Answer)] {
    match q {
        Q::Delete(_) | Q::Guarantor(_) | Q::MoveSelect(..) | Q::Disband(..) => &[("OK", Answer::Yes), ("Cancel", Answer::Cancel)],
        Q::MoveGuar(..) | Q::MoveMember(_) => &[("Yes", Answer::Yes), ("No", Answer::No)],
        Q::MoveNewFamily(_) | Q::SuperMerge(..) => &[("Yes", Answer::Yes), ("No", Answer::No), ("Cancel", Answer::Cancel)],
    }
}

impl Main {
    /// The toolbar row above the Family module's grids.
    pub(super) fn family_toolbar(&mut self, ui: &mut egui::Ui, pat_num: i64) -> Outcome<()> {
        let super_shown = self.session.family_super_shown().unwrap_or(false);
        let hide_ins = self.session.db.pref("EasyHideInsurance").ok().flatten().as_deref() == Some("1");
        let mut clicked = None;
        ui.horizontal(|ui| {
            ui.label("Family Members:");
            if ui.button("Add").on_hover_text("Add Family Member").clicked() {
                clicked = Some("Add");
            }
            if ui.button("Delete").on_hover_text("Delete Family Member").clicked() {
                clicked = Some("Delete");
            }
            if ui.button("Set Guarantor").on_hover_text("Set as Guarantor").clicked() {
                clicked = Some("Guarantor");
            }
            if ui.button("Move").on_hover_text("Move to Another Family").clicked() {
                clicked = Some("Move");
            }
            if super_shown {
                ui.add_space(12.0);
                ui.label("Super Family:");
                if ui.button("Add").on_hover_text("Add selected patient to a super family").clicked() {
                    clicked = Some("AddSuper");
                }
                if ui.button("Remove").on_hover_text("Remove selected patient, and their family, from super family").clicked() {
                    clicked = Some("RemoveSuper");
                }
                if ui.button("Disband").on_hover_text("Disband the current super family by removing all members of the super family.").clicked() {
                    clicked = Some("DisbandSuper");
                }
            }
            if !hide_ins {
                ui.add_space(12.0);
                if ui.button("Add Insurance").on_hover_text("Add insurance plan for the selected patient").clicked() {
                    clicked = Some("Ins");
                }
                ui.add_space(12.0);
                if ui.button("Discount Plan").clicked() {
                    clicked = Some("Discount");
                }
            }
        });
        let Some(c) = clicked else { return Ok(()) };
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let s = &mut self.session;
        match c {
            "Ins" => return self.acct_ins_add(pat_num),
            "Add" => {
                let e = s.family_add_start(pat_num).map_err(|e| e.0)?;
                self.patient_add.edit = Some(e);
                self.patient_add.yes.clear();
                self.patient_add.family_add_from = Some(pat_num);
            }
            "Delete" => match s.family_delete_start(pat_num).map_err(|e| e.0)? {
                DeleteStart::Refuse(m) => return Err(m),
                DeleteStart::Ask => self.fam_tools.q = Some(Q::Delete(pat_num)),
            },
            "Guarantor" => match s.family_set_guarantor_check(pat_num).map_err(|e| e.0)? {
                Some(m) => return Err(m),
                None => self.fam_tools.q = Some(Q::Guarantor(pat_num)),
            },
            "Move" => match s.family_move_start(pat_num).map_err(|e| e.0)? {
                MoveStart::Refuse(m) => return Err(m),
                MoveStart::Guarantor { with_merged } => self.fam_tools.q = Some(Q::MoveGuar(pat_num, with_merged)),
                MoveStart::Member => self.fam_tools.q = Some(Q::MoveMember(pat_num)),
            },
            "AddSuper" => {
                if s.family_super_add_self(pat_num).map_err(|e| e.0)? {
                    return self.fam_reselect(pat_num);
                }
                self.fam_tools.super_adding = Some(pat_num);
                self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
                self.pick_for = Some(PickFor::FamSuperAdd);
            }
            "RemoveSuper" => {
                if let Some(m) = s.family_super_remove(pat_num).map_err(|e| e.0)? {
                    return Err(m);
                }
                return self.fam_reselect(pat_num);
            }
            "DisbandSuper" => {
                if let Some(t) = s.family_super_disband_question(pat_num).map_err(|e| e.0)? {
                    self.fam_tools.q = Some(Q::Disband(pat_num, t));
                }
            }
            _ => self.discount_plan_family_button(pat_num),
        }
        Ok(())
    }

    /// The module filled again for the patient (ModuleSelected), or emptied when the patient is gone.
    fn fam_reselect(&mut self, pat_num: i64) -> Outcome<()> {
        self.family = None;
        match self.session.db.select_one::<cd_model::Patient>(pat_num).map_err(|e| e.to_string())? {
            Some(p) => self.select_patient(p),
            None => {
                self.patient = None;
                Ok(())
            }
        }
    }

    /// The toolbar's questions, each frame.
    pub(super) fn family_tools_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        self.acct_ins_show(ctx)?;
        let Some(q) = self.fam_tools.q.clone() else { return Ok(()) };
        let mut answer = None;
        egui::Modal::new(Id::unique("family_tools_q")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            for line in text(&q).split("\r\n") {
                ui.label(line);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (label, a) in buttons(&q) {
                    if ui.button(*label).clicked() {
                        answer = Some(*a);
                    }
                }
            });
        });
        let Some(a) = answer else { return Ok(()) };
        self.fam_tools.q = None;
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        match (q, a) {
            (Q::Delete(p), Answer::Yes) => {
                let next = self.session.family_delete(p).map_err(|e| e.0)?;
                match next {
                    Some(g) => self.fam_reselect(g),
                    None => {
                        self.family = None;
                        self.patient = None;
                        Ok(())
                    }
                }
            }
            (Q::Guarantor(p), Answer::Yes) => {
                self.session.family_set_guarantor(p).map_err(|e| e.0)?;
                self.fam_reselect(p)
            }
            (Q::MoveGuar(p, merged), Answer::Yes) => {
                self.fam_tools.q = Some(Q::MoveSelect(p, Some(merged)));
                Ok(())
            }
            (Q::MoveMember(p), Answer::Yes) => {
                self.fam_tools.q = Some(Q::MoveNewFamily(p));
                Ok(())
            }
            (Q::MoveNewFamily(p), Answer::Yes) => {
                self.session.family_move_new_family(p).map_err(|e| e.0)?;
                self.fam_reselect(p)
            }
            (Q::MoveNewFamily(p), Answer::No) => {
                self.fam_tools.q = Some(Q::MoveSelect(p, None));
                Ok(())
            }
            (Q::MoveSelect(p, merged), Answer::Yes) => {
                self.fam_tools.moving = Some((p, merged));
                self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
                self.pick_for = Some(PickFor::FamMove);
                Ok(())
            }
            (Q::SuperMerge(p, picked), Answer::Yes) => {
                self.session.family_super_add(p, picked, Some(true)).map_err(|e| e.0)?;
                self.fam_reselect(p)
            }
            (Q::SuperMerge(p, picked), Answer::No) => {
                self.session.family_super_add(p, picked, Some(false)).map_err(|e| e.0)?;
                self.fam_reselect(p)
            }
            (Q::Disband(p, _), Answer::Yes) => {
                self.session.family_super_disband(p).map_err(|e| e.0)?;
                self.fam_reselect(p)
            }
            _ => Ok(()),
        }
    }

    /// Select Patient's pick for Move.
    pub(super) fn family_move_picked(&mut self, picked: i64) -> Outcome<()> {
        let Some((p, merged)) = self.fam_tools.moving.take() else { return Ok(()) };
        match merged {
            Some(with_merged) => self.session.family_move_guarantor(p, with_merged, picked).map_err(|e| e.0)?,
            None => {
                self.session.family_move_existing(p, picked).map_err(|e| e.0)?;
            }
        }
        self.fam_reselect(p)
    }

    /// Select Patient's pick for the super family's Add.
    pub(super) fn family_super_picked(&mut self, picked: i64) -> Outcome<()> {
        let Some(p) = self.fam_tools.super_adding.take() else { return Ok(()) };
        match self.session.family_super_add_check(p, picked).map_err(|e| e.0)? {
            SuperAddStart::Refuse(m) => Err(m),
            SuperAddStart::Ask => {
                self.fam_tools.q = Some(Q::SuperMerge(p, picked));
                Ok(())
            }
            SuperAddStart::Done => self.fam_reselect(p),
        }
    }
}

#[cfg(test)]
#[path = "family_tools_test.rs"]
mod family_tools_test;
