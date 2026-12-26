//! Tools > Misc Tools merge windows (FormPatientMerge, FormProviderMerge, FormReferralMerge, FormMedicationMerge,
//! FormBillingTypeMerge, FormImageCatMerge, FormDiscountPlanMerge) and Tools > Database Maintenance
//! (FormDatabaseMaintenance).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::dbm::{self, DbmLists, DbmMethod, DbmMode};
use cd_core::grid::{cells, Grid};
use cd_core::merge_tools::FieldConflict;
use cd_core::Session;
use cd_model::*;
use eframe::egui::{self, Button, TextEdit};
use std::collections::{BTreeSet, VecDeque};

#[cfg(test)]
#[path = "tools_more_test.rs"]
mod tools_more_test;

/// A question still to answer: its text and its buttons.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Q {
    YesNo(String),
    OkCancel(String),
    /// MergeTwoPatients' patient field question (Yes, No or Cancel).
    Field(String),
}

/// What runs once every question was answered Yes / OK.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Then {
    Patients,
    Providers,
    Referrals,
    Medications,
    BillingTypes,
    ImageCats,
    DiscountPlans,
    /// Run the DBM grid after the CHECK TABLE warning.
    DbmRun,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Pending {
    pub qs: VecDeque<Q>,
    pub then: Option<Then>,
    /// The field answers (true = Yes), in order.
    pub fields: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Providers,
    Referrals,
    Medications,
    BillingTypes,
    ImageCats,
    DiscountPlans,
}

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Kind::Providers => "Merge Providers",
            Kind::Referrals => "Merge Referrals",
            Kind::Medications => "Merge Medications",
            Kind::BillingTypes => "Merge Billing Types",
            Kind::ImageCats => "Merge Image Categories",
            Kind::DiscountPlans => "Merge Discount Plans",
        }
    }
}

/// A two-item merge window: the choices, the item merged into (top) and the item merged from (bottom).
pub(super) struct PickMerge {
    pub kind: Kind,
    /// (key, list text, the detail lines the window shows).
    pub items: Vec<(i64, String, Vec<(String, String)>)>,
    pub into: Option<i64>,
    pub from: Option<i64>,
}

pub(super) struct PatMerge {
    pub into: Option<(i64, String, String)>,
    pub from: Option<(i64, String, String)>,
}

pub(super) struct DbmWin {
    pub methods: Vec<&'static DbmMethod>,
    pub lists: DbmLists,
    pub tab: usize,
    pub verbose: bool,
    pub show_hidden: bool,
    pub sel_checks: BTreeSet<usize>,
    pub sel_hidden: BTreeSet<usize>,
    pub sel_old: BTreeSet<usize>,
    pub sel_tool: Option<usize>,
    pub res_checks: Vec<String>,
    pub res_old: Vec<String>,
    /// The run under way: old tab, mode, the rows still to run and the log so far.
    pub run: Option<(bool, DbmMode, VecDeque<usize>, String)>,
    pub pending_run: Option<(bool, DbmMode)>,
    pub update_in_progress: String,
    pub skip_check_table: bool,
    pub tools: Vec<(&'static str, &'static str)>,
    /// A Fix ran: every cached table gets a refresh signal when the window closes.
    pub cache_invalid: bool,
}

#[derive(Default)]
pub(super) struct State {
    pub msgs: VecDeque<String>,
    pub text: Option<String>,
    pub pending: Option<Pending>,
    pub pat: Option<PatMerge>,
    pub pick: Option<PickMerge>,
    pub dbm: Option<DbmWin>,
}

/// The Misc Tools items 24.3 lists, with whether this program has built them.
const MISC_TOOLS: &[(&str, bool)] = &[
    ("Close Payment Plans", true),
    ("Clear Duplicate Blockouts", true),
    ("Create A to Z Folders", true),
    ("Database Maintenance Pat", true),
    ("Merge Billing Types", true),
    ("Merge Discount Plans", true),
    ("Merge Image Categories", true),
    ("Merge Medications", true),
    ("Merge Patients", true),
    ("Merge Providers", true),
    ("Merge Referrals", true),
    ("Move Subscribers", true),
    ("Patient Status Setter", true),
    ("Procedure Lock Tool", true),
    ("Service Manager", false),
    ("Shutdown All Workstations", false),
    ("Telephone Numbers", true),
    ("Test Latency", false),
];

impl Main {
    /// Tools > Misc Tools.
    pub(super) fn tools_more_misc_menu(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.menu_button("Misc Tools", |ui| {
            let proc_lock_allowed = self.session.db.pref("ProcLockingIsAllowed").ok().flatten().as_deref() == Some("1");
            for (name, built) in MISC_TOOLS {
                // _menuItemProcLockTool is only shown when procedure locking is allowed.
                if *name == "Procedure Lock Tool" && !proc_lock_allowed {
                    continue;
                }
                let r = ui.add_enabled(!busy && *built, Button::new(*name));
                let r = if *built { r } else { r.on_disabled_hover_text("Not built yet in this program.") };
                if r.clicked() {
                    if *name == "Database Maintenance Pat" {
                        self.pat_dbm_open();
                    } else if super::tools_more2::MISC.contains(name) {
                        self.tools_more2_open(name);
                    } else if super::note_tools::MISC_BUILT.contains(name) {
                        self.note_tools_misc_open(name);
                    } else {
                        self.tools_more_open(name);
                    }
                    ui.close();
                }
            }
        });
    }

    /// Tools > Database Maintenance.
    pub(super) fn tools_more_dbm_menu(&mut self, ui: &mut egui::Ui, busy: bool) {
        if ui.add_enabled(!busy, Button::new("Database Maintenance")).clicked() {
            self.tools_more_open("Database Maintenance");
            ui.close();
        }
    }

    pub(super) fn tools_more_open(&mut self, name: &str) {
        let s = &mut self.session;
        let st = &mut self.tools_more;
        let perm = match name {
            "Merge Patients" => Some(EnumPermType::PatientMerge),
            "Merge Providers" => Some(EnumPermType::ProviderMerge),
            "Merge Referrals" => Some(EnumPermType::ReferralMerge),
            "Merge Medications" => Some(EnumPermType::MedicationMerge),
            "Merge Billing Types" | "Merge Image Categories" | "Database Maintenance" => Some(EnumPermType::Setup),
            _ => None,
        };
        if let Some(p) = perm {
            if let Err(e) = s.require(p) {
                st.msgs.push_back(e.0);
                return;
            }
        }
        let r = (|| -> cd_core::Result<()> {
            match name {
                "Merge Patients" => st.pat = Some(PatMerge { into: None, from: None }),
                "Merge Providers" => st.pick = Some(PickMerge { kind: Kind::Providers, items: items(s, Kind::Providers)?, into: None, from: None }),
                "Merge Referrals" => st.pick = Some(PickMerge { kind: Kind::Referrals, items: items(s, Kind::Referrals)?, into: None, from: None }),
                "Merge Medications" => st.pick = Some(PickMerge { kind: Kind::Medications, items: items(s, Kind::Medications)?, into: None, from: None }),
                "Merge Billing Types" => st.pick = Some(PickMerge { kind: Kind::BillingTypes, items: items(s, Kind::BillingTypes)?, into: None, from: None }),
                "Merge Image Categories" => st.pick = Some(PickMerge { kind: Kind::ImageCats, items: items(s, Kind::ImageCats)?, into: None, from: None }),
                "Merge Discount Plans" => st.pick = Some(PickMerge { kind: Kind::DiscountPlans, items: items(s, Kind::DiscountPlans)?, into: None, from: None }),
                "Database Maintenance" => {
                    let clinic = 0;
                    let methods = s.dbm_methods(clinic)?;
                    let lists = s.dbm_open(clinic)?;
                    let n = lists.checks.len();
                    let medical = cd_core::clinics_reports::is_medical(&mut s.db, clinic)?;
                    let admin = s.has_permission(EnumPermType::SecurityAdmin)?;
                    let rc = s.has_permission(EnumPermType::RepeatChargeTool)?;
                    let opt_off = matches!(s.db.pref("DatabaseMaintenanceDisableOptimize")?.unwrap_or_default().as_str(), "1" | "true");
                    st.dbm = Some(DbmWin {
                        methods,
                        lists,
                        tab: 0,
                        verbose: false,
                        show_hidden: false,
                        sel_checks: BTreeSet::new(),
                        sel_hidden: BTreeSet::new(),
                        sel_old: BTreeSet::new(),
                        sel_tool: None,
                        res_checks: vec![String::new(); n],
                        res_old: vec![],
                        run: None,
                        pending_run: None,
                        update_in_progress: s.db.pref("UpdateInProgressOnComputerName")?.unwrap_or_default(),
                        skip_check_table: matches!(s.db.pref("DatabaseMaintenanceSkipCheckTable")?.unwrap_or_default().as_str(), "1" | "true"),
                        tools: dbm::tools_rows(medical, admin, opt_off, rc),
                        cache_invalid: false,
                    });
                }
                _ => {}
            }
            Ok(())
        })();
        if let Err(e) = r {
            st.msgs.push_back(e.0);
        }
    }

    pub(super) fn tools_more_pat_picked(&mut self, pat_num: i64, into: bool) -> Outcome<()> {
        let d = self.session.merge_pat_display(pat_num).map_err(|e| e.0)?;
        if let Some(w) = self.tools_more.pat.as_mut() {
            let v = Some((pat_num, d.0, d.1));
            if into {
                w.into = v;
            } else {
                w.from = v;
            }
        }
        Ok(())
    }

    pub(super) fn tools_more_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let mut pick_pat = None;
        let r = self.tools_more_inner(ctx, &mut pick_pat);
        if let Some(into) = pick_pat {
            self.find = Some(super::shell::Find { is_new: true, ..Default::default() });
            self.pick_for = Some(if into { super::shell::PickFor::MergeInto } else { super::shell::PickFor::MergeFrom });
        }
        r
    }

    fn tools_more_inner(&mut self, ctx: &egui::Context, pick_pat: &mut Option<bool>) -> Outcome<()> {
        let cur_pat = self.patient.as_ref().map(|p| p.pat_num);
        let st = &mut self.tools_more;
        let s = &mut self.session;
        if let Some(m) = st.msgs.front().cloned() {
            egui::Modal::new(egui::Id::unique("tm_msg")).show(ctx, |ui| {
                ui.set_max_width(560.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.msgs.pop_front();
                }
            });
            return Ok(());
        }
        if let Some(t) = st.text.clone() {
            egui::Modal::new(egui::Id::unique("tm_text")).show(ctx, |ui| {
                let mut t = t.clone();
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| ui.add(TextEdit::multiline(&mut t).desired_width(560.0)));
                if ui.button("OK").clicked() {
                    st.text = None;
                }
            });
            return Ok(());
        }
        if let Some(p) = st.pending.as_mut() {
            if let Some(q) = p.qs.front().cloned() {
                let mut ans: Option<Option<bool>> = None;
                egui::Modal::new(egui::Id::unique("tm_q")).show(ctx, |ui| {
                    ui.set_max_width(600.0);
                    let (text, yes, no, cancel) = match &q {
                        Q::YesNo(t) => (t, "Yes", "No", None),
                        Q::OkCancel(t) => (t, "OK", "Cancel", None),
                        Q::Field(t) => (t, "Yes", "No", Some("Cancel")),
                    };
                    ui.label(text);
                    ui.horizontal(|ui| {
                        if ui.button(yes).clicked() {
                            ans = Some(Some(true));
                        }
                        if ui.button(no).clicked() {
                            ans = Some(Some(false));
                        }
                        if let Some(c) = cancel {
                            if ui.button(c).clicked() {
                                ans = Some(None);
                            }
                        }
                    });
                });
                match (ans, &q) {
                    (Some(Some(a)), Q::Field(_)) => {
                        p.fields.push(a);
                        p.qs.pop_front();
                    }
                    (Some(Some(true)), _) => {
                        p.qs.pop_front();
                    }
                    (Some(_), _) => st.pending = None,
                    _ => {}
                }
                return Ok(());
            }
            let p = st.pending.take().unwrap_or_default();
            if let Some(t) = p.then {
                finish(st, s, t, &p.fields, cur_pat);
            }
            return Ok(());
        }
        pat_window(ctx, st, s, pick_pat);
        pick_window(ctx, st, s);
        dbm_window(ctx, st, s);
        Ok(())
    }
}

/// The choices each merge window's picker offers.
fn items(s: &mut Session, k: Kind) -> cd_core::Result<Vec<(i64, String, Vec<(String, String)>)>> {
    let kv = |a: &str, b: String| (a.to_string(), b);
    Ok(match k {
        Kind::Providers => s
            .db
            .select::<Provider>("WHERE ProvStatus != ? ORDER BY ItemOrder", (ProviderStatus::Deleted.0,))?
            .into_iter()
            .map(|p| {
                let full = format!("{} {}", p.f_name, p.l_name);
                (p.prov_num, format!("{} - {full}", p.abbr), vec![kv("Abbr", p.abbr.clone()), kv("ProvNum", p.prov_num.to_string()), kv("NPI", p.national_prov_id.clone()), kv("Full Name", full)])
            })
            .collect(),
        Kind::Referrals => s
            .db
            .select::<Referral>("ORDER BY LName, FName", ())?
            .into_iter()
            .map(|r| {
                let name = format!("{}, {}", r.l_name, r.f_name);
                (
                    r.referral_num,
                    name.clone(),
                    vec![kv("Name", name), kv("Title", r.title.clone()), kv("Is Person", yn(!r.not_person)), kv("Is Doctor", yn(r.is_doctor))],
                )
            })
            .collect(),
        Kind::Medications => s
            .db
            .select::<Medication>("ORDER BY MedName", ())?
            .into_iter()
            .map(|m| {
                (
                    m.medication_num,
                    m.med_name.clone(),
                    vec![kv("MedicationNum", m.medication_num.to_string()), kv("Medication Name", m.med_name.clone()), kv("GenericNum", m.generic_num.to_string()), kv("RxCui", m.rx_cui.to_string())],
                )
            })
            .collect(),
        Kind::BillingTypes | Kind::ImageCats => {
            let cat = if k == Kind::BillingTypes { DefCat::BillingTypes } else { DefCat::ImageCats };
            s.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (cat.0,))?
                .into_iter()
                .map(|d| (d.def_num, d.item_name.clone(), vec![kv("DefNum", d.def_num.to_string()), kv("Name", d.item_name.clone()), kv("Value", d.item_value.clone())]))
                .collect()
        }
        Kind::DiscountPlans => {
            let plans = s.db.select::<DiscountPlan>("WHERE IsHidden = 0 ORDER BY Description", ())?;
            let mut v = vec![];
            for p in plans {
                let fee = s.db.select_one::<FeeSched>(p.fee_sched_num)?.map(|f| f.description).unwrap_or_default();
                let adj = s.db.select_one::<Def>(p.def_num)?.map(|d| d.item_name).unwrap_or_default();
                v.push((p.discount_plan_num, p.description.clone(), vec![kv("Description", p.description.clone()), kv("Fee Schedule", fee), kv("Adjustment Type", adj)]));
            }
            v
        }
    })
}

fn yn(b: bool) -> String {
    if b { "X".into() } else { String::new() }
}

/// Runs the merge after its questions.
fn finish(st: &mut State, s: &mut Session, t: Then, fields: &[bool], cur_pat: Option<i64>) {
    let _ = cur_pat;
    let r: cd_core::Result<()> = (|| {
        match t {
            Then::Patients => {
                let Some(w) = st.pat.as_mut() else { return Ok(()) };
                let (Some(i), Some(f)) = (w.into.clone(), w.from.clone()) else { return Ok(()) };
                let failures = s.merge_patients(i.0, f.0, fields)?;
                if failures > 0 {
                    st.msgs.push_back(format!("Some files belonging to the from patient were not copied.\r\nNumber of files not copied: {failures}"));
                }
                w.from = None;
                st.msgs.push_back("Patients merged successfully.".into());
            }
            Then::DbmRun => {
                if let Some(w) = st.dbm.as_mut() {
                    if let Some((old, mode)) = w.pending_run.take() {
                        start_run(st_msgs(&mut st.msgs), &mut st.text, w, s, old, mode)?;
                    }
                }
            }
            _ => {
                let Some(w) = st.pick.as_mut() else { return Ok(()) };
                let (Some(i), Some(f)) = (w.into, w.from) else { return Ok(()) };
                let done = match t {
                    Then::Providers => {
                        s.merge_providers(f, i)?;
                        "Done."
                    }
                    Then::Referrals => {
                        s.merge_referrals(i, f)?;
                        "Referrals merged successfully."
                    }
                    Then::Medications => {
                        s.merge_medications(f, i)?;
                        "Done."
                    }
                    Then::BillingTypes => {
                        s.merge_billing_types(f, i)?;
                        "Billing Types merged successfully."
                    }
                    Then::ImageCats => {
                        s.merge_image_cats(f, i)?;
                        "Image Categories merged successfully."
                    }
                    _ => {
                        s.merge_discount_plans(i, f)?;
                        "Plans merged successfully."
                    }
                };
                st.msgs.push_back(done.into());
                w.from = None;
                w.items = items(s, w.kind)?;
            }
        }
        Ok(())
    })();
    if let Err(e) = r {
        st.msgs.push_back(e.0);
    }
}

fn st_msgs(m: &mut VecDeque<String>) -> &mut VecDeque<String> {
    m
}

fn pat_window(ctx: &egui::Context, st: &mut State, s: &mut Session, pick_pat: &mut Option<bool>) {
    let Some(w) = st.pat.as_mut() else { return };
    let mut open = true;
    let mut merge = false;
    egui::Window::new("Merge Patients").id(egui::Id::unique("tm_pat")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        for (into, label) in [(true, "Patient to merge into.  The patient chosen below will be merged into this account."), (false, "Patient to merge from.  This patient will be merged into the patient above.")] {
            ui.group(|ui| {
                ui.label(label);
                let v = if into { &w.into } else { &w.from };
                egui::Grid::new(if into { "tm_pi" } else { "tm_pf" }).num_columns(2).show(ui, |ui| {
                    ui.label("Patient Number");
                    ui.label(v.as_ref().map_or(String::new(), |x| x.0.to_string()));
                    ui.end_row();
                    ui.label("Patient Name");
                    ui.label(v.as_ref().map_or(String::new(), |x| x.1.clone()));
                    ui.end_row();
                    ui.label("Patient Birthdate");
                    ui.label(v.as_ref().map_or(String::new(), |x| x.2.clone()));
                    ui.end_row();
                });
                if ui.button("Change").clicked() {
                    *pick_pat = Some(into);
                }
            });
        }
        if ui.add_enabled(w.into.is_some() && w.from.is_some(), Button::new("Merge")).clicked() {
            merge = true;
        }
    });
    if merge {
        if let (Some(i), Some(f)) = (w.into.clone(), w.from.clone()) {
            match s.merge_pat_check(i.0, f.0).and_then(|q| Ok((q, s.merge_pat_field_conflicts(i.0, f.0)?))) {
                Err(e) => st.msgs.push_back(e.0),
                Ok((q, conflicts)) => {
                    let mut qs = VecDeque::new();
                    if let Some(b) = q.both_discount {
                        qs.push_back(Q::YesNo(b));
                    }
                    qs.push_back(Q::YesNo(q.confirm));
                    if let Some(g) = q.guarantor {
                        qs.push_back(Q::YesNo(g));
                    }
                    for c in conflicts.iter().map(FieldConflict::question) {
                        qs.push_back(Q::Field(c));
                    }
                    st.pending = Some(Pending { qs, then: Some(Then::Patients), fields: vec![] });
                }
            }
        }
    }
    if !open {
        st.pat = None;
    }
}

fn pick_window(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.pick.as_mut() else { return };
    let mut open = true;
    let mut merge = false;
    egui::Window::new(w.kind.title()).id(egui::Id::unique("tm_pick")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        let into_label = match w.kind {
            Kind::Providers => "Provider to merge into. The provider chosen below will be merged into this provider.",
            Kind::Referrals => "Referral to merge into. The referral chosen below will be merged into this referral.",
            Kind::Medications => "Medication to merge into. The medication chosen below will be merged into this medication.",
            Kind::BillingTypes => "Billing Type to merge into. The Billing Type chosen below will be merged into this Billing Type.",
            Kind::ImageCats => "Image Category to merge into. The Image Category chosen below will be merged into this Image Category.",
            Kind::DiscountPlans => "Discount Plan to merge into. The Discount Plan chosen below will be merged into this Discount Plan.",
        };
        for (into, label) in [(true, into_label), (false, "To merge from. This item will be merged into the one above.")] {
            ui.group(|ui| {
                ui.label(label);
                let cur = if into { w.into } else { w.from };
                let text = cur.and_then(|k| w.items.iter().find(|x| x.0 == k)).map_or("(choose)".to_string(), |x| x.1.clone());
                let mut sel = cur;
                egui::ComboBox::from_id_salt(if into { "tm_ci" } else { "tm_cf" }).selected_text(text).width(320.0).height(400.0).show_ui(ui, |ui| {
                    for (k, t, _) in &w.items {
                        ui.selectable_value(&mut sel, Some(*k), t);
                    }
                });
                if into {
                    w.into = sel;
                } else {
                    w.from = sel;
                }
                if let Some(item) = sel.and_then(|k| w.items.iter().find(|x| x.0 == k)) {
                    egui::Grid::new(if into { "tm_di" } else { "tm_df" }).num_columns(2).show(ui, |ui| {
                        for (a, b) in &item.2 {
                            ui.label(a);
                            ui.label(b);
                            ui.end_row();
                        }
                    });
                }
            });
        }
        if ui.add_enabled(w.into.is_some() && w.from.is_some(), Button::new("Merge")).clicked() {
            merge = true;
        }
    });
    if merge {
        if let (Some(i), Some(f)) = (w.into, w.from) {
            let sure = "Are you sure?  The results are permanent and cannot be undone.".to_string();
            let r: cd_core::Result<Pending> = (|| {
                Ok(match w.kind {
                    Kind::Providers => {
                        let q = s.merge_prov_question(f, i)?;
                        Pending { qs: VecDeque::from([Q::YesNo(sure), Q::OkCancel(q)]), then: Some(Then::Providers), fields: vec![] }
                    }
                    Kind::Referrals => {
                        let q = s.merge_ref_question(i, f)?;
                        Pending { qs: VecDeque::from([Q::YesNo(sure), Q::YesNo(q)]), then: Some(Then::Referrals), fields: vec![] }
                    }
                    Kind::Medications => {
                        let q = s.merge_med_question(f, i)?;
                        Pending { qs: VecDeque::from([Q::YesNo(sure), Q::OkCancel(q)]), then: Some(Then::Medications), fields: vec![] }
                    }
                    Kind::BillingTypes => {
                        s.require(EnumPermType::DefEdit)?;
                        if f == i {
                            return Err(cd_core::Error("Cannot merge the same Billing Type. Please update either the merge into field or the merge From field.".into()));
                        }
                        Pending { qs: VecDeque::from([Q::YesNo("Are you sure? The results are permanent and cannot be undone.".into())]), then: Some(Then::BillingTypes), fields: vec![] }
                    }
                    Kind::ImageCats => {
                        s.require(EnumPermType::DefEdit)?;
                        let mut qs = VecDeque::new();
                        if let Some(t) = s.merge_image_cat_question(f, i)? {
                            qs.push_back(Q::YesNo(t));
                        }
                        qs.push_back(Q::YesNo("Are you sure? The results are permanent and cannot be undone.".into()));
                        Pending { qs, then: Some(Then::ImageCats), fields: vec![] }
                    }
                    Kind::DiscountPlans => {
                        if f == i {
                            return Err(cd_core::Error("You must select two different Discount Plans to merge.".into()));
                        }
                        Pending { qs: VecDeque::from([Q::YesNo("Merge the Discount Plan at the bottom into the Discount Plan shown at the top?".into())]), then: Some(Then::DiscountPlans), fields: vec![] }
                    }
                })
            })();
            match r {
                Ok(p) => st.pending = Some(p),
                Err(e) => st.msgs.push_back(e.0),
            }
        }
    }
    if !open {
        st.pick = None;
    }
}

/// Run's start after any warning: CHECK TABLE, then the selected rows (all when none) queued.
fn start_run(msgs: &mut VecDeque<String>, text: &mut Option<String>, w: &mut DbmWin, s: &mut Session, old: bool, mode: DbmMode) -> cd_core::Result<()> {
    let n = if old { w.lists.old_rows(w.show_hidden).len() } else { w.lists.checks.len() };
    if old {
        w.res_old = vec![String::new(); n];
    } else {
        w.res_checks = vec![String::new(); n];
    }
    let (ok, msg) = s.dbm_tables(w.verbose)?;
    if !ok {
        *text = Some(msg);
        return Ok(());
    }
    let sel = if old { &mut w.sel_old } else { &mut w.sel_checks };
    if sel.is_empty() {
        *sel = (0..n).collect();
    }
    let _ = msgs;
    w.run = Some((old, mode, sel.iter().cloned().collect(), msg));
    Ok(())
}

fn dbm_window(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    let Some(w) = st.dbm.as_mut() else { return };
    // One check per frame while a run is under way.
    if let Some((old, mode, queue, log)) = w.run.as_mut() {
        if let Some(i) = queue.pop_front() {
            let rows: Vec<&'static DbmMethod> = if *old { w.lists.old_rows(w.show_hidden) } else { w.lists.checks.clone() };
            if let Some(m) = rows.get(i) {
                let r = match s.dbm_run(m.name, w.verbose, *mode) {
                    Ok(r) => r,
                    Err(e) => format!("ERROR: {}", e.0),
                };
                let status = if r.trim().is_empty() { "Done.  No maintenance needed.".to_string() } else {
                    log.push_str(r.trim());
                    log.push_str("\r\n");
                    String::new()
                };
                let res = if *old { &mut w.res_old } else { &mut w.res_checks };
                if let Some(c) = res.get_mut(i) {
                    *c = format!("{r}{status}");
                }
            }
            ctx.request_repaint();
        } else {
            let log = log.clone();
            w.run = None;
            if let Err(e) = s.dbm_save_log(&log) {
                st.msgs.push_back(e.0);
            }
        }
    }
    let running = w.run.is_some();
    let mut open = true;
    let mut act: Option<&str> = None;
    let mut dbl: Option<(bool, usize)> = None;
    egui::Window::new("Database Maintenance").id(egui::Id::unique("tm_dbm")).collapsible(false).resizable(true).default_size([980.0, 640.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (i, t) in ["Checks", "Hidden", "Old", "Tools"].iter().enumerate() {
                if ui.add_enabled(!running, egui::Button::selectable(w.tab == i, *t)).clicked() {
                    w.tab = i;
                }
            }
        });
        ui.separator();
        match w.tab {
            0 => {
                if w.skip_check_table {
                    ui.colored_label(egui::Color32::DARK_RED, "Table check is disabled.");
                }
                ui.horizontal(|ui| {
                    ui.checkbox(&mut w.verbose, "Show me everything in the log  (only for advanced users)");
                });
                let g = w.lists.checks_grid(&w.res_checks);
                egui::Frame::new().show(ui, |ui| {
                    ui.set_height(ui.available_height() - 40.0);
                    let r = widgets::grid_with(ui, "tm_dbm_g", &g, |i| w.sel_checks.contains(&i));
                    if let Some(i) = r.clicked {
                        toggle(&mut w.sel_checks, i, ui);
                    }
                    if let Some(i) = r.double_clicked {
                        dbl = Some((false, i));
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!running, |ui| {
                        if ui.button("None").clicked() {
                            w.sel_checks.clear();
                        }
                        if ui.button("Hide").clicked() {
                            act = Some("hide");
                        }
                        if ui.button("Explain").clicked() {
                            act = Some("explain");
                        }
                        if ui.button("Print").clicked() {
                            act = Some("print");
                        }
                        if ui.button("Check").clicked() {
                            act = Some("check");
                        }
                        if ui.button("Fix").clicked() {
                            act = Some("fix");
                        }
                    });
                    if ui.add_enabled(running, Button::new("Stop DBM")).clicked() {
                        act = Some("stop");
                    }
                });
            }
            1 => {
                let g = w.lists.hidden_grid();
                egui::Frame::new().show(ui, |ui| {
                    ui.set_height(ui.available_height() - 40.0);
                    let r = widgets::grid_with(ui, "tm_dbm_h", &g, |i| w.sel_hidden.contains(&i));
                    if let Some(i) = r.clicked {
                        toggle(&mut w.sel_hidden, i, ui);
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Select All").clicked() {
                        w.sel_hidden = (0..w.lists.hidden.len()).collect();
                    }
                    if ui.button("Unhide").clicked() {
                        act = Some("unhide");
                    }
                    if ui.button("Explain").clicked() {
                        act = Some("explain");
                    }
                });
            }
            2 => {
                ui.checkbox(&mut w.show_hidden, "Show Hidden");
                let g = w.lists.old_grid(w.show_hidden, &w.res_old);
                egui::Frame::new().show(ui, |ui| {
                    ui.set_height(ui.available_height() - 40.0);
                    let r = widgets::grid_with(ui, "tm_dbm_o", &g, |i| w.sel_old.contains(&i));
                    if let Some(i) = r.clicked {
                        toggle(&mut w.sel_old, i, ui);
                    }
                    if let Some(i) = r.double_clicked {
                        dbl = Some((true, i));
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!running, |ui| {
                        if ui.button("None").clicked() {
                            w.sel_old.clear();
                        }
                        if ui.button("Hide").clicked() {
                            act = Some("hide");
                        }
                        if ui.button("Unhide").clicked() {
                            act = Some("unhide");
                        }
                        if ui.button("Explain").clicked() {
                            act = Some("explain");
                        }
                        if ui.button("Check").clicked() {
                            act = Some("checkold");
                        }
                        if ui.button("Fix").clicked() {
                            act = Some("fixold");
                        }
                    });
                    if ui.add_enabled(running, Button::new("Stop DBM")).clicked() {
                        act = Some("stop");
                    }
                });
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.label("Update in progress on computer:");
                    ui.add_enabled(false, TextEdit::singleline(&mut w.update_in_progress.clone()).desired_width(200.0));
                    if ui.add_enabled(!w.update_in_progress.trim().is_empty(), Button::new("Clear")).clicked() {
                        act = Some("clearupdate");
                    }
                });
                let mut g = Grid::new("", &[("Name", 300.0), ("Description", 300.0)]);
                for (n, d) in &w.tools {
                    g.add(cells([*n, *d]));
                }
                egui::Frame::new().show(ui, |ui| {
                    ui.set_height(ui.available_height() - 40.0);
                    let r = widgets::grid(ui, "tm_dbm_t", &g, w.sel_tool);
                    if let Some(i) = r.clicked {
                        w.sel_tool = Some(i);
                    }
                });
                if ui.button("Fix").clicked() {
                    act = Some("tool");
                }
            }
        }
    });
    if let Some((old, i)) = dbl {
        let rows: Vec<&'static DbmMethod> = if old { w.lists.old_rows(w.show_hidden) } else { w.lists.checks.clone() };
        if let Some(m) = rows.get(i).filter(|m| m.break_down) {
            match s.dbm_run(m.name, w.verbose, DbmMode::Breakdown) {
                Ok(mut r) => {
                    if r.is_empty() {
                        r = "Done.  No maintenance needed.".into();
                    }
                    let _ = s.dbm_save_log(&format!("{}:\r\n{r}", m.name));
                    st.text = Some(r);
                }
                Err(e) => st.msgs.push_back(e.0),
            }
        }
    }
    let selected_names = |w: &DbmWin| -> Vec<&'static str> {
        match w.tab {
            0 => w.sel_checks.iter().filter_map(|i| w.lists.checks.get(*i)).map(|m| m.name).collect(),
            1 => w.sel_hidden.iter().filter_map(|i| w.lists.hidden.get(*i)).map(|m| m.name).collect(),
            _ => {
                let rows = w.lists.old_rows(w.show_hidden);
                w.sel_old.iter().filter_map(|i| rows.get(*i)).map(|m| m.name).collect()
            }
        }
    };
    match act {
        Some("hide") | Some("unhide") => {
            let names = selected_names(w);
            let hide = act == Some("hide");
            let r = s.dbm_set_hidden(&names, hide).and_then(|_| s.dbm_lists(&w.methods));
            match r {
                Ok(l) => {
                    w.lists = l;
                    w.sel_checks.clear();
                    w.sel_hidden.clear();
                    w.sel_old.clear();
                    w.res_checks = vec![String::new(); w.lists.checks.len()];
                    w.res_old.clear();
                }
                Err(e) => st.msgs.push_back(e.0),
            }
        }
        Some("explain") => {
            let names = selected_names(w);
            if names.len() != 1 {
                st.msgs.push_back("You must select a single method to view explanation".into());
            } else if !dbm::method(names[0]).is_some_and(|m| m.explain) {
                st.msgs.push_back("Selected Method does not have an explanation".into());
            } else if let Some(t) = dbm::explain_text(names[0]) {
                st.text = Some(t);
            }
        }
        Some("print") => {
            let mut t = String::new();
            for (i, m) in w.lists.checks.iter().enumerate() {
                if let Some(r) = w.res_checks.get(i).filter(|r| !r.is_empty()) {
                    t += &format!("{}: {}\r\n", m.name, r.trim());
                }
            }
            st.text = Some(t);
        }
        Some("check") | Some("fix") | Some("checkold") | Some("fixold") => {
            let old = matches!(act, Some("checkold") | Some("fixold"));
            let mode = if matches!(act, Some("fix") | Some("fixold")) { DbmMode::Fix } else { DbmMode::Check };
            if mode == DbmMode::Fix {
                w.cache_invalid = true;
            }
            match s.dbm_run_question() {
                Ok(Some((ok_cancel, q))) => {
                    w.pending_run = Some((old, mode));
                    st.pending = Some(Pending { qs: VecDeque::from([if ok_cancel { Q::OkCancel(q) } else { Q::YesNo(q) }]), then: Some(Then::DbmRun), fields: vec![] });
                }
                Ok(None) => {
                    if let Err(e) = start_run(&mut st.msgs, &mut st.text, w, s, old, mode) {
                        st.msgs.push_back(e.0);
                    }
                }
                Err(e) => st.msgs.push_back(e.0),
            }
        }
        Some("stop") => {
            if let Some((_, _, q, _)) = w.run.as_mut() {
                q.clear();
            }
        }
        Some("clearupdate") => {
            if s.db.execute("UPDATE preference SET ValueString = '' WHERE PrefName = 'UpdateInProgressOnComputerName'", ()).is_ok() {
                w.update_in_progress.clear();
            }
        }
        Some("tool") => {
            if let Some(t) = w.sel_tool.and_then(|i| w.tools.get(i)) {
                st.msgs.push_back(format!("The {} tool is not built yet in this program.", t.0));
            }
        }
        _ => {}
    }
    if !open && !running {
        let user = s.user.clone();
        let _ = cd_core::security_log::write(&mut s.db, &user, EnumPermType::Setup, 0, "Database Maintenance", 0);
        if w.cache_invalid {
            if let Err(e) = s.dbm_close_signals() {
                st.msgs.push_back(e.0);
            }
        }
        st.dbm = None;
    }
}

/// A row click: Ctrl toggles, a plain click selects just the row.
fn toggle(set: &mut BTreeSet<usize>, i: usize, ui: &egui::Ui) {
    if ui.input(|i| i.modifiers.command || i.modifiers.shift) {
        if !set.remove(&i) {
            set.insert(i);
        }
    } else {
        set.clear();
        set.insert(i);
    }
}
