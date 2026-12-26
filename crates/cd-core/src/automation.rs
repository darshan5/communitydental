//! Setup > Automation (FormAutomation, FormAutomationEdit, FormAutomationConditionEdit) and the automation triggers
//! (Automations.Trigger with its conditions). Actions that need a window (the commlog, a popup, a sheet to fill, the
//! Deceased question) are queued for the screen: see [`take_pending`].
use crate::sheets_fill::{Filled, PickDef};
use crate::{fail, security_log, Result, Session};
use cd_model::{
    Appointment, AppointmentType, ApptPriority, ApptStatus, AutoCondComparison, AutoCondField, Automation, AutomationAction, AutomationCondition, ClaimProc,
    Commlog, CommItemMode, Def, DefCat, EnumAutomationTrigger, EnumPermType, HistAppointmentAction, InvalidType, PatRestrict, PatRestriction, Patient,
    PatientStatus, RxPat, SheetDef, SheetTypeEnum, Signalod,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

/// 24.3's trigger names, by value (the model has one more the newer layout added).
pub const TRIGGERS: [&str; 11] =
    ["ProcedureComplete", "ApptBreak", "ApptNewPatCreate", "PatientOpen", "ApptCreate", "ProcSchedule", "BillingTypeSet", "RxCreate", "ClaimCreate", "ClaimOpen", "ApptComplete"];

/// 24.3's actions, by value, with their descriptions (GetDescription).
pub const ACTIONS: [(&str, &str); 13] = [
    ("PrintPatientLetter", "PrintPatientLetter"),
    ("CreateCommlog", "CreateCommlog"),
    ("PrintReferralLetter", "PrintReferralLetter"),
    ("ShowExamSheet", "ShowExamSheet"),
    ("PopUp", "PopUp"),
    ("SetApptASAP", "SetApptASAP"),
    ("ShowConsentForm", "ShowConsentForm"),
    ("SetApptType", "SetApptType"),
    ("PopUpThenDisable10Min", "PopUpThenDisable10Min"),
    ("PatRestrictApptSchedTrue", "PatRestrictApptSchedTrue"),
    ("PatRestrictApptSchedFalse", "PatRestrictApptSchedFalse"),
    ("PrintRxInstruction", "PrintRxInstruction"),
    ("ChangePatStatus", "Change Pat Status"),
];

/// 24.3's condition fields, by value: (name, description).
pub const FIELDS: [(&str, &str); 14] = [
    ("NeedsSheet", "Needs Sheet"),
    ("Problem", "Problem"),
    ("Medication", "Medication"),
    ("Allergy", "Allergy"),
    ("Age", "Age"),
    ("Gender", "Gender"),
    ("Labresult", "Lab Result"),
    ("InsuranceNotEffective", "Insurance Not Effective"),
    ("BillingType", "Billing Type"),
    ("IsProcRequired", "Is Proc Required"),
    ("IsControlled", "Is Controlled"),
    ("IsPatientInstructionPresent", "Is Patient Instruction Present"),
    ("PlanNum", "Insurance Plan ID"),
    ("ClaimContainsProcCode", "Claim Contains Procedure Code"),
];

/// The comparisons the condition window lists (None is left out): Equals, GreaterThan, LessThan, Contains.
pub const COMPARISONS: [&str; 4] = ["Equals", "GreaterThan", "LessThan", "Contains"];
const COMPARISON_NAMES: [&str; 5] = ["Equals", "GreaterThan", "LessThan", "Contains", "None"];

/// PatientStatus.GetDescription.
pub fn pat_status_description(s: PatientStatus) -> &'static str {
    match s.0 {
        0 => "Patient",
        1 => "Non-patient",
        2 => "Inactive",
        3 => "Archived",
        4 => "Deleted",
        5 => "Deceased",
        6 => "Prospective",
        _ => "",
    }
}

pub(crate) fn trigger_name(t: EnumAutomationTrigger) -> String {
    TRIGGERS.get(t.0 as usize).map_or(t.0.to_string(), |s| s.to_string())
}

fn action_name(a: AutomationAction) -> String {
    ACTIONS.get(a.0 as usize).map_or(a.0.to_string(), |s| s.0.to_string())
}

/// A field's name as the condition grid shows it (CompareField.ToString()).
pub fn field_name(f: AutoCondField) -> String {
    FIELDS.get(f.0 as usize).map_or(f.0.to_string(), |s| s.0.to_string())
}

/// A comparison's name (Comparison.ToString()).
pub fn comparison_name(c: AutoCondComparison) -> String {
    COMPARISON_NAMES.get(c.0 as usize).map_or(c.0.to_string(), |s| s.to_string())
}

/// What a trigger leaves for the screen, in the order 24.3 shows it.
#[derive(Clone, Debug)]
pub enum AutoUi {
    /// A message box (PopUp, PopUpThenDisable10Min, and the action's own messages).
    Message(String),
    /// FrmCommItem for a new commlog (saved only when the user saves it).
    Commlog(Commlog),
    /// FormSheetFillEdit for a new sheet (patient letter, exam sheet, consent, referral letter, Rx instructions).
    Sheet(Box<Filled>),
    /// The Deceased question of ChangePatStatus: Yes deletes the future appointments and changes the status.
    Deceased { pat_num: i64, status: PatientStatus, text: String, appts: Vec<i64> },
}

thread_local! {
    static PENDING: RefCell<Vec<AutoUi>> = const { RefCell::new(Vec::new()) };
}

/// FormOpenDental.DicBlockedAutomations: automation, patient -> blocked until (one list for the workstation).
static BLOCKED: Mutex<Option<HashMap<i64, HashMap<i64, chrono::NaiveDateTime>>>> = Mutex::new(None);

/// DicBlockedAutomations as (automation, patient, blocked until), for FormPopupsForFam's dummy rows.
pub fn blocked_snapshot() -> Vec<(i64, i64, chrono::NaiveDateTime)> {
    let guard = BLOCKED.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = vec![];
    if let Some(map) = guard.as_ref() {
        let mut autos: Vec<&i64> = map.keys().collect();
        autos.sort();
        for a in autos {
            let mut pats: Vec<(&i64, &chrono::NaiveDateTime)> = map[a].iter().collect();
            pats.sort();
            for (p, t) in pats {
                out.push((*a, *p, *t));
            }
        }
    }
    out
}

fn push(item: AutoUi) {
    PENDING.with(|p| p.borrow_mut().push(item));
}

/// What triggers on this thread left for the screen, oldest first; the list is emptied.
pub fn take_pending() -> Vec<AutoUi> {
    PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()))
}

/// The object some triggers pass along (triggerObj).
#[derive(Clone, Debug, Default)]
pub enum TriggerObj {
    #[default]
    None,
    Rx(Vec<RxPat>),
    ClaimProcs(Vec<ClaimProc>),
}

/// A row of the automation list.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoRow {
    pub automation_num: i64,
    pub cells: [String; 4],
}

/// The automation window (FormAutomationEdit).
#[derive(Clone, Debug)]
pub struct AutoEdit {
    /// The automation as it was opened (the combos fall back to its values when the trigger or action changes).
    pub saved: Automation,
    pub is_new: bool,
    pub description: String,
    pub trigger: usize,
    /// The actions offered for the trigger.
    pub actions: Vec<AutomationAction>,
    pub action: Option<usize>,
    /// The action object combo's items (label, key) and selection.
    pub objects: Vec<(String, i64)>,
    pub object: Option<usize>,
    pub object_label: String,
    pub show_object: bool,
    pub show_message: bool,
    pub show_codes: bool,
    pub proc_codes: String,
    pub message: String,
    pub conds: Vec<AutomationCondition>,
    comm_defs: Vec<Def>,
    appt_types: Vec<AppointmentType>,
    sheet_defs: Vec<SheetDef>,
}

impl AutoEdit {
    /// comboTrigger_SelectedIndexChanged.
    pub fn set_trigger(&mut self, i: usize) {
        self.trigger = i;
        let mut actions: Vec<AutomationAction> = (0..ACTIONS.len() as i64).map(AutomationAction).collect();
        let t = i as i64;
        if t != EnumAutomationTrigger::ApptCreate.0 && t != EnumAutomationTrigger::ApptNewPatCreate.0 {
            actions.retain(|a| *a != AutomationAction::SetApptASAP && *a != AutomationAction::SetApptType);
        }
        if t != EnumAutomationTrigger::RxCreate.0 {
            actions.retain(|a| *a != AutomationAction::PrintRxInstruction);
        }
        self.actions = actions;
        let action = if self.saved.autotrigger.0 == t { self.actions.iter().position(|a| *a == self.saved.auto_action) } else { Some(0) };
        self.show_codes = t == EnumAutomationTrigger::ProcedureComplete.0 || t == EnumAutomationTrigger::ProcSchedule.0;
        self.set_action(action);
    }

    /// comboAction_SelectedIndexChanged: the object combo and the message box for the action.
    pub fn set_action(&mut self, i: Option<usize>) {
        self.action = i;
        self.object_label = "Action Object".into();
        self.show_object = false;
        self.show_message = false;
        self.objects.clear();
        self.object = None;
        let Some(a) = i.and_then(|i| self.actions.get(i)).copied() else { return };
        match a {
            AutomationAction::CreateCommlog => {
                self.show_object = true;
                self.object_label = "Commlog Type".into();
                self.objects = self.comm_defs.iter().map(|d| (d.item_name.clone(), d.def_num)).collect();
                self.object = self.comm_defs.iter().position(|d| d.def_num == self.saved.comm_type);
                self.show_message = true;
            }
            AutomationAction::PopUp | AutomationAction::PopUpThenDisable10Min => self.show_message = true,
            AutomationAction::SetApptType => {
                self.show_object = true;
                self.object_label = "Appointment Type".into();
                self.objects = self.appt_types.iter().map(|t| (t.appointment_type_name.clone(), t.appointment_type_num)).collect();
                self.object = self.appt_types.iter().position(|t| t.appointment_type_num == self.saved.appointment_type_num);
            }
            AutomationAction::PrintPatientLetter
            | AutomationAction::PrintReferralLetter
            | AutomationAction::ShowConsentForm
            | AutomationAction::ShowExamSheet
            | AutomationAction::PrintRxInstruction => {
                self.show_object = true;
                self.object_label = "Sheet Definition".into();
                let t = match a {
                    AutomationAction::PrintPatientLetter => SheetTypeEnum::PatientLetter,
                    AutomationAction::PrintReferralLetter => SheetTypeEnum::ReferralLetter,
                    AutomationAction::ShowConsentForm => SheetTypeEnum::Consent,
                    AutomationAction::ShowExamSheet => SheetTypeEnum::ExamSheet,
                    _ => SheetTypeEnum::RxInstruction,
                };
                self.objects = self.sheet_defs.iter().filter(|d| d.sheet_type == t).map(|d| (d.description.clone(), d.sheet_def_num)).collect();
                self.object = self.objects.iter().position(|o| o.1 == self.saved.sheet_def_num);
            }
            AutomationAction::ChangePatStatus => {
                self.show_object = true;
                self.object_label = "Patient Status".into();
                self.objects = (0..7).filter(|v| *v != PatientStatus::Deleted.0).map(|v| (pat_status_description(PatientStatus(v)).to_string(), v)).collect();
                self.object = self.objects.iter().position(|o| o.1 == self.saved.pat_status.0);
            }
            _ => {}
        }
    }
}

/// The condition window (FormAutomationConditionEdit).
#[derive(Clone, Debug, Default)]
pub struct CondEdit {
    pub cond: AutomationCondition,
    pub is_new: bool,
    pub field: usize,
    pub comparison: usize,
    pub text: String,
}

impl CondEdit {
    fn field_enum(&self) -> AutoCondField {
        AutoCondField(self.field as i64)
    }

    /// ShowOrHideFields: (pick button shown, the text label, the warning when shown, comparison shown, text shown).
    pub fn layout(&self) -> (bool, &'static str, Option<&'static str>, bool, bool) {
        let f = self.field_enum();
        let pick = f == AutoCondField::BillingType || f == AutoCondField::ClaimContainsProcCode;
        let label = if pick { "Text (Type or pick from list) " } else { "Text" };
        if [AutoCondField::InsuranceNotEffective, AutoCondField::IsControlled, AutoCondField::IsProcRequired, AutoCondField::IsPatientInstructionPresent].contains(&f) {
            let w = if f == AutoCondField::InsuranceNotEffective {
                "At any point in time this rule is triggered, the current date and time will be compared to the effective date range of the current patient's primary insurance.  If it does not fall within the range then the action for this automation will be triggered."
            } else {
                "This automation field will only work when using the RxCreate trigger."
            };
            return (pick, label, Some(w), false, false);
        }
        if f == AutoCondField::ClaimContainsProcCode {
            return (pick, label, Some("This automation field will only work when using the CreateClaim or OpenClaim trigger."), false, true);
        }
        (pick, label, None, true, true)
    }
}

impl Session {
    fn proc_code_exists(&mut self, code: &str) -> Result<bool> {
        // ProcedureCodes.IsValidCode: the cache's dictionary, by exact code.
        Ok(self.db.rows("SELECT ProcCode FROM procedurecode WHERE ProcCode = ?", (code.to_string(),))?.iter().any(|r| r[0].as_str() == code))
    }

    /// Setup > Automation: needs Setup.
    pub fn automation_open(&mut self) -> Result<Vec<AutoRow>> {
        self.require(EnumPermType::Setup)?;
        self.automation_rows()
    }

    /// FormAutomation.FillGrid.
    pub fn automation_rows(&mut self) -> Result<Vec<AutoRow>> {
        let list = self.db.select::<Automation>("", ())?;
        let defs = self.db.select::<Def>("WHERE Category = ?", (DefCat::CommLogTypes.0,))?;
        let sheets = self.db.select::<SheetDef>("", ())?;
        let mut rows = vec![];
        for a in list {
            let trigger = if a.autotrigger == EnumAutomationTrigger::ProcedureComplete { a.proc_codes.clone() } else { trigger_name(a.autotrigger) };
            let detail = match a.auto_action {
                AutomationAction::CreateCommlog => {
                    format!("{}.  {}", defs.iter().find(|d| d.def_num == a.comm_type).map_or("", |d| d.item_name.as_str()), a.message_content)
                }
                AutomationAction::PrintPatientLetter | AutomationAction::PrintReferralLetter => {
                    sheets.iter().find(|d| d.sheet_def_num == a.sheet_def_num).map_or(String::new(), |d| d.description.clone())
                }
                AutomationAction::ChangePatStatus => pat_status_description(a.pat_status).to_string(),
                _ => String::new(),
            };
            rows.push(AutoRow { automation_num: a.automation_num, cells: [a.description.clone(), trigger, action_name(a.auto_action), detail] });
        }
        Ok(rows)
    }

    /// FormAutomation's Add: a blank automation inserted at once (so conditions can be attached), opened as new.
    pub fn automation_add(&mut self) -> Result<AutoEdit> {
        let mut a = Automation::default();
        self.db.insert(&mut a)?;
        self.automation_edit_with(a, true)
    }

    /// The automation window for a row.
    pub fn automation_edit(&mut self, automation_num: i64) -> Result<AutoEdit> {
        let Some(a) = self.db.select_one::<Automation>(automation_num)? else { return fail("The automation no longer exists.") };
        self.automation_edit_with(a, false)
    }

    fn automation_edit_with(&mut self, a: Automation, is_new: bool) -> Result<AutoEdit> {
        let comm_defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::CommLogTypes.0,))?;
        let mut appt_types = vec![AppointmentType { appointment_type_name: "none".into(), ..Default::default() }];
        appt_types.extend(self.db.select::<AppointmentType>("ORDER BY ItemOrder", ())?.into_iter().filter(|t| !t.is_hidden || t.appointment_type_num == a.appointment_type_num));
        // OrderBy(AppointmentTypeNum>0).ThenBy(ItemOrder), stable.
        appt_types.sort_by_key(|t| (t.appointment_type_num > 0, t.item_order));
        let sheet_defs = self.db.select::<SheetDef>("ORDER BY Description, SheetDefNum", ())?;
        let conds = self.automation_conds(a.automation_num)?;
        let mut e = AutoEdit {
            description: a.description.clone(),
            trigger: a.autotrigger.0 as usize,
            proc_codes: a.proc_codes.clone(),
            message: a.message_content.clone(),
            saved: a,
            is_new,
            actions: vec![],
            action: None,
            objects: vec![],
            object: None,
            object_label: String::new(),
            show_object: false,
            show_message: false,
            show_codes: false,
            conds,
            comm_defs,
            appt_types,
            sheet_defs,
        };
        let t = e.trigger;
        e.set_trigger(t);
        Ok(e)
    }

    /// AutomationConditions.GetListByAutomationNum.
    pub fn automation_conds(&mut self, automation_num: i64) -> Result<Vec<AutomationCondition>> {
        Ok(self.db.select::<AutomationCondition>("WHERE AutomationNum = ?", (automation_num,))?)
    }

    /// The condition grid's rows: field, comparison, text.
    pub fn automation_cond_rows(e: &AutoEdit) -> Vec<[String; 3]> {
        e.conds.iter().map(|c| [field_name(c.compare_field), comparison_name(c.comparison), c.compare_string.clone()]).collect()
    }

    /// FormAutomationEdit's Save.
    pub fn automation_save(&mut self, e: &AutoEdit) -> Result<()> {
        if e.description.is_empty() {
            return fail("Description not allowed to be blank.");
        }
        let Some(action_i) = e.action else { return fail("Action not allowed to be blank.") };
        let mut a = e.saved.clone();
        a.description = e.description.clone();
        a.autotrigger = EnumAutomationTrigger(e.trigger as i64);
        a.proc_codes = String::new();
        if a.autotrigger == EnumAutomationTrigger::ProcedureComplete || a.autotrigger == EnumAutomationTrigger::ProcSchedule {
            if e.proc_codes.contains(' ') {
                return fail("Procedure codes cannot contain any spaces.");
            }
            if e.proc_codes.is_empty() {
                return fail("Please enter valid procedure code(s) first.");
            }
            let mut invalid = vec![];
            for c in e.proc_codes.split(',') {
                if !self.proc_code_exists(c)? {
                    invalid.push(c.to_string());
                }
            }
            if !invalid.is_empty() {
                return fail(format!("The following procedure code(s) are not valid: {}", invalid.join(", ")));
            }
            a.proc_codes = e.proc_codes.clone();
        }
        a.auto_action = e.actions[action_i];
        a.sheet_def_num = 0;
        a.comm_type = 0;
        a.message_content = String::new();
        a.apt_status = ApptStatus::None;
        a.appointment_type_num = 0;
        let obj = e.object.and_then(|i| e.objects.get(i)).map(|o| o.1);
        match a.auto_action {
            AutomationAction::CreateCommlog => {
                let Some(k) = obj else { return fail("A commlog type must be selected.") };
                a.comm_type = k;
                a.message_content = e.message.clone();
            }
            AutomationAction::PopUp | AutomationAction::PopUpThenDisable10Min => {
                if e.message.trim().is_empty() {
                    return fail("The message cannot be blank.");
                }
                a.message_content = e.message.clone();
            }
            AutomationAction::PrintPatientLetter
            | AutomationAction::PrintReferralLetter
            | AutomationAction::ShowExamSheet
            | AutomationAction::ShowConsentForm
            | AutomationAction::PrintRxInstruction => {
                let Some(k) = obj else { return fail("A sheet definition must be selected.") };
                a.sheet_def_num = k;
            }
            AutomationAction::SetApptType => {
                let Some(k) = obj else { return fail("An appointment type must be selected.") };
                a.appointment_type_num = k;
            }
            // 24.3 checks the action combo here, so a status left unpicked saves as the enum's default (Patient).
            AutomationAction::ChangePatStatus => a.pat_status = PatientStatus(obj.unwrap_or(0)),
            _ => {}
        }
        let old = self.db.select_one::<Automation>(a.automation_num)?.unwrap_or_else(|| e.saved.clone());
        self.db.update(&a, &old)?;
        Ok(())
    }

    /// Delete (an existing automation) and Cancel/Delete of a new one (FormClosing): its conditions, then the row.
    pub fn automation_delete(&mut self, automation_num: i64) -> Result<()> {
        self.db.execute("DELETE FROM automationcondition WHERE AutomationNum = ?", (automation_num,))?;
        self.db.execute("DELETE FROM automation WHERE AutomationNum = ?", (automation_num,))?;
        Ok(())
    }

    /// FormAutomation closing: the Automation signal when anything was edited, then the menu's Setup entry.
    pub fn automation_close(&mut self, changed: bool) -> Result<()> {
        if changed {
            crate::setup_misc::signal(self, InvalidType::Automation)?;
        }
        crate::setup_misc::setup_log(self, "Automation")
    }

    /// The condition window for a new condition (Load with IsNew).
    pub fn automation_cond_new(automation_num: i64) -> CondEdit {
        CondEdit { cond: AutomationCondition { automation_num, ..Default::default() }, is_new: true, field: 0, comparison: 0, text: String::new() }
    }

    /// The condition window for a grid row.
    pub fn automation_cond_open(c: &AutomationCondition) -> CondEdit {
        let f = c.compare_field;
        let hidden = [AutoCondField::InsuranceNotEffective, AutoCondField::IsControlled, AutoCondField::IsProcRequired, AutoCondField::IsPatientInstructionPresent].contains(&f);
        let comparison = if hidden { 0 } else { (c.comparison.0 as usize).min(COMPARISONS.len() - 1) };
        CondEdit { cond: c.clone(), is_new: false, field: (f.0 as usize).min(FIELDS.len() - 1), comparison, text: c.compare_string.clone() }
    }

    /// FormAutomationConditionEdit's Save.
    pub fn automation_cond_save(&mut self, e: &CondEdit) -> Result<()> {
        let f = e.field_enum();
        let mut c = e.cond.clone();
        if [AutoCondField::InsuranceNotEffective, AutoCondField::IsProcRequired, AutoCondField::IsControlled, AutoCondField::IsPatientInstructionPresent].contains(&f) {
            c.compare_string = String::new();
            c.comparison = AutoCondComparison::None;
        } else if f == AutoCondField::ClaimContainsProcCode {
            if e.text.contains(' ') {
                return fail("Procedure codes cannot contain any spaces.");
            }
            if e.text.trim().is_empty() {
                return fail("Please enter a valid procedure code first.");
            }
            if !self.proc_code_exists(&e.text)? {
                return fail("Procedure code is not valid");
            }
            c.compare_string = e.text.clone();
            c.comparison = AutoCondComparison::None;
        } else {
            if e.text.trim().is_empty() {
                return fail("Text not allowed to be blank.");
            }
            // ReasonableLogic.
            let cmp = AutoCondComparison(e.comparison as i64);
            let reasonable = if f != AutoCondField::Age {
                cmp != AutoCondComparison::GreaterThan && cmp != AutoCondComparison::LessThan
            } else {
                e.text.trim_matches(|ch: char| ch == ' ').parse::<i32>().is_ok() && !e.text.trim().is_empty()
            };
            if !reasonable {
                return fail("Comparison does not make sense with chosen field.");
            }
            if f == AutoCondField::Gender && !matches!(e.text.to_lowercase().as_str(), "m" | "f") {
                return fail("Allowed gender values are M or F.");
            }
            c.compare_string = e.text.clone();
            c.comparison = cmp;
        }
        c.compare_field = f;
        if e.is_new {
            self.db.insert(&mut c)?;
        } else {
            let old = self.db.select_one::<AutomationCondition>(c.automation_condition_num)?.unwrap_or_else(|| e.cond.clone());
            self.db.update(&c, &old)?;
        }
        Ok(())
    }

    /// The condition window's Delete (after "Delete this condition?").
    pub fn automation_cond_delete(&mut self, automation_condition_num: i64) -> Result<()> {
        self.db.execute("DELETE FROM automationcondition WHERE AutomationConditionNum = ?", (automation_condition_num,))?;
        Ok(())
    }

    /// The billing types the condition window's pick button offers (FormDefinitionPicker without hidden ones).
    pub fn automation_billing_types(&mut self) -> Result<Vec<String>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?.into_iter().map(|d| d.item_name).collect())
    }

    /// Automations.Trigger: runs every automation for the trigger whose codes and conditions match, in the table's order.
    /// What needs a window is queued (take_pending). True when an automation happened.
    pub fn automation_trigger(&mut self, trigger: EnumAutomationTrigger, codes: Option<&[String]>, pat_num: i64, apt_num: i64, obj: &TriggerObj) -> Result<bool> {
        if pat_num == 0 {
            return Ok(false);
        }
        // Automations.GetDeepCopy: the whole table in the database's order, then the trigger's ones.
        let list = self.db.select::<Automation>("", ())?;
        let mut happened = false;
        for a in list.into_iter().filter(|a| a.autotrigger == trigger) {
            if trigger == EnumAutomationTrigger::ProcedureComplete || trigger == EnumAutomationTrigger::ProcSchedule {
                let Some(codes) = codes.filter(|c| !c.is_empty()) else { continue };
                let wanted: Vec<&str> = a.proc_codes.split(',').collect();
                if codes.iter().all(|c| !wanted.contains(&c.as_str())) {
                    continue;
                }
            }
            let conds = self.automation_conds(a.automation_num)?;
            if !conds.is_empty() && !self.automation_conditions_met(&conds, pat_num, obj)? {
                continue;
            }
            match a.auto_action {
                AutomationAction::CreateCommlog => {
                    let c = Commlog {
                        pat_num,
                        comm_date_time: chrono::Local::now().naive_local().with_nanosecond_zero(),
                        comm_type: a.comm_type,
                        note: a.message_content.clone(),
                        mode: CommItemMode::None,
                        user_num: self.user.user_num,
                        ..Default::default()
                    };
                    push(AutoUi::Commlog(c));
                    happened = true;
                }
                AutomationAction::PopUp => {
                    push(AutoUi::Message(a.message_content.clone()));
                    happened = true;
                }
                AutomationAction::PopUpThenDisable10Min => {
                    let now = chrono::Local::now().naive_local();
                    let mut guard = BLOCKED.lock().unwrap_or_else(|e| e.into_inner());
                    let map = guard.get_or_insert_with(HashMap::new);
                    let pats = map.entry(a.automation_num).or_default();
                    if pats.contains_key(&pat_num) {
                        continue;
                    }
                    pats.insert(pat_num, now + chrono::TimeDelta::minutes(10));
                    drop(guard);
                    push(AutoUi::Message(a.message_content.clone()));
                    happened = true;
                }
                AutomationAction::PrintPatientLetter | AutomationAction::ShowExamSheet | AutomationAction::ShowConsentForm => {
                    match self.automation_sheet(a.sheet_def_num, pat_num, vec![], true) {
                        Ok(f) => push(AutoUi::Sheet(Box::new(f))),
                        // 24.3 stops with an exception here.
                        Err(e) if e.0.starts_with("Parameter not found") => return Err(e),
                        Err(e) => push(AutoUi::Message(e.0)),
                    }
                    happened = true;
                }
                AutomationAction::PrintReferralLetter => {
                    let referral = self
                        .db
                        .rows("SELECT ReferralNum FROM refattach WHERE refattach.PatNum = ? AND refattach.RefType = 1 ORDER BY ItemOrder LIMIT 1", (pat_num,))?
                        .first()
                        .map_or(0, |r| r[0].as_i64());
                    if referral == 0 {
                        push(AutoUi::Message("This patient has no referral source entered.".into()));
                        happened = true;
                        continue;
                    }
                    let uses_procs = self
                        .db
                        .rows(
                            "SELECT COUNT(*) FROM sheetfielddef WHERE SheetDefNum = ? AND ((FieldType = 13 AND FieldName = 'ReferralLetterProceduresCompleted') OR (FieldType = 14 AND FieldName = 'toothChart'))",
                            (a.sheet_def_num,),
                        )?
                        .first()
                        .map_or(0, |r| r[0].as_i64())
                        > 0;
                    if uses_procs {
                        push(AutoUi::Message("Referral letters with today's completed procedures or the tooth chart are not built yet in this program.".into()));
                    } else {
                        match self.automation_sheet(a.sheet_def_num, pat_num, vec![("ReferralNum".into(), referral.to_string())], true) {
                            Ok(f) => push(AutoUi::Sheet(Box::new(f))),
                            Err(e) if e.0.starts_with("Parameter not found") => return Err(e),
                            Err(e) => push(AutoUi::Message(e.0)),
                        }
                    }
                    happened = true;
                }
                AutomationAction::SetApptASAP => {
                    let Some(old) = self.db.select_one::<Appointment>(apt_num)? else {
                        push(AutoUi::Message("Invalid appointment for automation.".into()));
                        happened = true;
                        continue;
                    };
                    let mut n = old.clone();
                    n.priority = ApptPriority::ASAP;
                    self.automation_appt_update(&n, &old)?;
                }
                AutomationAction::SetApptType => {
                    let Some(old) = self.db.select_one::<Appointment>(apt_num)? else {
                        push(AutoUi::Message("Invalid appointment for automation.".into()));
                        happened = true;
                        continue;
                    };
                    let mut n = old.clone();
                    n.appointment_type_num = a.appointment_type_num;
                    if let Some(t) = self.db.select_one::<AppointmentType>(n.appointment_type_num)? {
                        if !t.code_str.trim().is_empty() || t.pattern.is_empty() {
                            push(AutoUi::Message("Setting an appointment type that has procedure codes or no time pattern (automation) is not built yet in this program.".into()));
                            continue;
                        }
                        n.color_override = t.appointment_type_color;
                        n.pattern = t.pattern.clone();
                    }
                    self.automation_appt_update(&n, &old)?;
                }
                AutomationAction::PatRestrictApptSchedTrue | AutomationAction::PatRestrictApptSchedFalse => {
                    let on = a.auto_action == AutomationAction::PatRestrictApptSchedTrue;
                    if !self.has_permission(EnumPermType::PatientApptRestrict)? {
                        let text = if on {
                            "Attempt to restrict patient scheduling was blocked due to lack of user permission."
                        } else {
                            "Attempt to allow patient scheduling was blocked due to lack of user permission."
                        };
                        security_log::write(&mut self.db, &self.user.clone(), EnumPermType::PatientApptRestrict, pat_num, text, 0)?;
                        continue;
                    }
                    let restricted = |s: &mut Session| -> Result<bool> {
                        Ok(!s.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (pat_num, PatRestrict::ApptSchedule.0))?.is_empty())
                    };
                    let before = restricted(self)?;
                    if on {
                        if !before {
                            self.db.insert(&mut PatRestriction { pat_num, pat_restrict_type: PatRestrict::ApptSchedule, ..Default::default() })?;
                        }
                    } else {
                        self.db.execute("DELETE FROM patrestriction WHERE PatNum = ? AND PatRestrictType = ?", (pat_num, PatRestrict::ApptSchedule.0))?;
                    }
                    let after = restricted(self)?;
                    if before != after {
                        let tf = |b: bool| if b { "True" } else { "False" };
                        let text = format!("Patient restriction type changed from {} to {}", tf(before), tf(after));
                        security_log::write(&mut self.db, &self.user.clone(), EnumPermType::PatientApptRestrict, pat_num, &text, 0)?;
                    }
                    happened = true;
                }
                AutomationAction::PrintRxInstruction => {
                    let TriggerObj::Rx(rxs) = obj else { continue };
                    for rx in rxs.iter().filter(|r| !r.patient_instruction.trim().is_empty()) {
                        match self.automation_sheet(a.sheet_def_num, pat_num, vec![("RxNum".into(), rx.rx_num.to_string())], false) {
                            Ok(f) => push(AutoUi::Sheet(Box::new(f))),
                            Err(e) if e.0.starts_with("Parameter not found") => return Err(e),
                            Err(e) => push(AutoUi::Message(e.0)),
                        }
                        happened = true;
                    }
                }
                AutomationAction::ChangePatStatus => {
                    let Some(old) = self.db.select_one::<Patient>(pat_num)? else { continue };
                    let status = a.pat_status;
                    if old.pat_status != status && old.pat_status == PatientStatus::Archived && self.was_patient_merged(pat_num)? {
                        push(AutoUi::Message("Not allowed to change the status of a merged patient.".into()));
                        continue;
                    }
                    if status == PatientStatus::Deceased && old.pat_status != PatientStatus::Deceased {
                        let future = self.future_sched_appts(pat_num)?;
                        if !future.is_empty() {
                            let dates: Vec<String> = future.iter().take(10).map(|x| x.apt_date_time.format("%-m/%-d/%Y %-I:%M:%S %p").to_string()).collect::<Vec<_>>();
                            let mut list = dates.join("\r\n");
                            if future.len() > 10 {
                                list += "(...)";
                            }
                            let text = format!(
                                "This patient has scheduled appointments in the future:\r\n{list}\r\nWould you like to delete them and set the patient to Deceased?"
                            );
                            push(AutoUi::Deceased { pat_num, status, text, appts: future.iter().map(|x| x.apt_num).collect() });
                            happened = true;
                            continue;
                        }
                    }
                    self.automation_set_status(pat_num, status)?;
                    happened = true;
                }
                _ => {}
            }
        }
        Ok(happened)
    }

    /// The Deceased question answered Yes: the future appointments deleted (Appointments.Delete with signals), then the
    /// status changed as ChangePatStatus does.
    pub fn automation_deceased_yes(&mut self, pat_num: i64, status: PatientStatus, appts: &[i64]) -> Result<()> {
        for n in appts {
            if let Some(a) = self.db.select_one::<Appointment>(*n)? {
                self.delete_appt_with_signal(&a)?;
            }
        }
        self.automation_set_status(pat_num, status)
    }

    /// ChangePatStatus's update: recalls (UpdateRecalls), the patient row, and the entry when something changed.
    fn automation_set_status(&mut self, pat_num: i64, status: PatientStatus) -> Result<()> {
        let Some(old) = self.db.select_one::<Patient>(pat_num)? else { return Ok(()) };
        let mut n = old.clone();
        n.pat_status = status;
        self.update_recalls_from(&n, &old, "ChangePatStatus automation")?;
        if self.db.update(&n, &old)? {
            let text = format!(
                "Patient status changed from {} to {} through ChangePatStatus automation.",
                pat_status_description(old.pat_status),
                pat_status_description(status)
            );
            security_log::write(&mut self.db, &self.user.clone(), EnumPermType::PatientEdit, pat_num, &text, 0)?;
        }
        Ok(())
    }

    /// A sheet for the patient from a sheet definition, filled (SheetUtil.CreateSheet, FillFields, CalculateHeights).
    /// `set_pat`: 24.3 sets the PatNum parameter too (every action but the Rx instructions).
    fn automation_sheet(&mut self, sheet_def_num: i64, pat_num: i64, params: Vec<(String, String)>, set_pat: bool) -> Result<Filled> {
        let Some(sheet) = self.sheet_load(sheet_def_num)? else { return fail("The sheet definition no longer exists.") };
        // SheetParameter.SetParameter: a parameter the sheet's type doesn't have is an error.
        let allowed = sheet_type_params(sheet.def.sheet_type);
        let names = set_pat.then_some("PatNum").into_iter().chain(params.iter().map(|(n, _)| n.as_str()));
        for n in names {
            if !allowed.contains(&n) {
                return fail(format!("Parameter not found: {n}"));
            }
        }
        self.sheet_create_params(&PickDef { sheet }, pat_num, params, 0)
    }

    /// Appointments.Update for the automation's changes: the row, the appointment signals (Signalods.SetInvalidAppt),
    /// the history entry and callback alerts.
    pub(crate) fn automation_appt_update(&mut self, n: &Appointment, old: &Appointment) -> Result<()> {
        let changed = self.db.update(n, old)?;
        if changed {
            self.set_invalid_appt(n, old)?;
            self.history_entry_for(n.apt_num, HistAppointmentAction::Changed)?;
        }
        let declined: i64 = self.db.pref("ApptEConfirmStatusDeclined")?.and_then(|x| x.parse().ok()).unwrap_or(0);
        if (old.confirmed == declined && n.confirmed != declined) || n.apt_status != ApptStatus::Scheduled {
            self.delete_callback_alerts(n.apt_num)?;
        }
        Ok(())
    }

    /// Signalods.SetInvalidAppt: the appointment signals for the new and the old appointment within the refresh range.
    pub(crate) fn set_invalid_appt(&mut self, n: &Appointment, old: &Appointment) -> Result<()> {
        {
            let days: i64 = self.db.pref("ApptAutoRefreshRange")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            let today = chrono::Local::now().date_naive();
            let in_range = |a: &Appointment| {
                days == -1 || (a.apt_date_time >= today.and_hms_opt(0, 0, 0).unwrap() && a.apt_date_time <= (today + chrono::TimeDelta::days(days)).and_hms_opt(0, 0, 0).unwrap())
            };
            let mut sigs: Vec<(chrono::NaiveDateTime, i64, &str)> = vec![];
            if in_range(n) {
                sigs.push((n.apt_date_time, n.prov_num, "Provider"));
                if n.prov_hyg > 0 {
                    sigs.push((n.apt_date_time, n.prov_hyg, "Provider"));
                }
                if n.op > 0 {
                    sigs.push((n.apt_date_time, n.op, "Operatory"));
                }
                sigs.push((n.apt_date_time, n.pat_num, "PatNum"));
            }
            if in_range(old) {
                let other_day = old.apt_date_time.date() != n.apt_date_time.date();
                if old.prov_num > 0 && (other_day || old.prov_num != n.prov_num) {
                    sigs.push((old.apt_date_time, old.prov_num, "Provider"));
                }
                if old.prov_hyg > 0 && (other_day || old.prov_hyg != n.prov_hyg) {
                    sigs.push((old.apt_date_time, old.prov_hyg, "Provider"));
                }
                if old.op > 0 && (other_day || old.op != n.op) {
                    sigs.push((old.apt_date_time, old.op, "Operatory"));
                }
                if other_day {
                    sigs.push((old.apt_date_time, old.pat_num, "PatNum"));
                }
            }
            for (d, k, t) in sigs {
                self.db.insert(&mut Signalod { date_viewing: d.date(), i_type: InvalidType::Appointment, f_key: k, f_key_type: t.into(), ..Default::default() })?;
            }
        }
        Ok(())
    }

    /// CheckAutomationConditions: every condition must hold.
    fn automation_conditions_met(&mut self, conds: &[AutomationCondition], pat_num: i64, obj: &TriggerObj) -> Result<bool> {
        for c in conds {
            let s = c.compare_string.as_str();
            let low = s.to_lowercase();
            let cmp = c.comparison;
            let text_match = |name: &str| match cmp {
                AutoCondComparison::Equals => name == s,
                AutoCondComparison::Contains => name.to_lowercase().contains(&low),
                _ => false,
            };
            let ok = match c.compare_field {
                AutoCondField::NeedsSheet => {
                    let sheets = self.db.rows("SELECT Description FROM sheet WHERE PatNum = ? AND DATE(DateTimeSheet) = CURDATE() AND IsDeleted = 0", (pat_num,))?;
                    // The sheet is needed when none of today's sheets matches.
                    !sheets.iter().any(|r| text_match(&r[0].as_str()))
                }
                AutoCondField::Problem => {
                    let names = self.db.rows("SELECT diseasedef.DiseaseName FROM disease LEFT JOIN diseasedef ON diseasedef.DiseaseDefNum = disease.DiseaseDefNum WHERE disease.PatNum = ? AND disease.ProbStatus = 0", (pat_num,))?;
                    names.iter().any(|r| text_match(&r[0].as_str()))
                }
                AutoCondField::Medication => {
                    let names = self.db.rows("SELECT medication.MedName FROM medication, medicationpat WHERE medication.MedicationNum = medicationpat.MedicationNum AND medicationpat.PatNum = ?", (pat_num,))?;
                    names.iter().any(|r| text_match(&r[0].as_str()))
                }
                AutoCondField::Allergy => {
                    let names = self.db.rows("SELECT allergydef.Description FROM allergydef INNER JOIN allergy ON allergy.AllergyDefNum = allergydef.AllergyDefNum WHERE allergy.PatNum = ? AND allergy.StatusIsActive != 0", (pat_num,))?;
                    names.iter().any(|r| text_match(&r[0].as_str()))
                }
                AutoCondField::Age => {
                    let Some(p) = self.db.select_one::<Patient>(pat_num)? else { return Ok(false) };
                    let age = date_to_age_now(p.birthdate);
                    match s.parse::<i32>() {
                        Err(_) => false,
                        Ok(t) => match cmp {
                            AutoCondComparison::Equals => age == t,
                            AutoCondComparison::Contains => age.to_string().contains(s),
                            AutoCondComparison::GreaterThan => age > t,
                            AutoCondComparison::LessThan => age < t,
                            _ => false,
                        },
                    }
                }
                AutoCondField::Gender => {
                    let Some(p) = self.db.select_one::<Patient>(pat_num)? else { return Ok(false) };
                    let g = ["m", "f", "u", "o"].get(p.gender.0 as usize).copied().unwrap_or("").to_string();
                    match cmp {
                        AutoCondComparison::Equals => g == low,
                        AutoCondComparison::Contains => g.contains(&low),
                        _ => false,
                    }
                }
                AutoCondField::Labresult => {
                    let names = self.db.rows("SELECT TestName FROM labresult WHERE LabPanelNum IN (SELECT LabPanelNum FROM labpanel WHERE PatNum = ?)", (pat_num,))?;
                    names.iter().any(|r| text_match(&r[0].as_str()))
                }
                AutoCondField::InsuranceNotEffective => {
                    let sub = self
                        .db
                        .rows("SELECT inssub.DateEffective, inssub.DateTerm FROM patplan INNER JOIN inssub ON inssub.InsSubNum = patplan.InsSubNum WHERE patplan.PatNum = ? AND patplan.Ordinal = 1", (pat_num,))?;
                    match sub.first() {
                        None => false,
                        Some(r) => {
                            let today = chrono::Local::now().date_naive();
                            // A blank term date is 0001-01-01, so 24.3 counts such a plan as not effective.
                            !(today >= r[0].as_date() && today <= r[1].as_date())
                        }
                    }
                }
                AutoCondField::BillingType => {
                    let name = self
                        .db
                        .rows("SELECT d.ItemName FROM patient p INNER JOIN definition d ON d.DefNum = p.BillingType AND d.Category = ? WHERE p.PatNum = ?", (DefCat::BillingTypes.0, pat_num))?;
                    match name.first() {
                        None => false,
                        Some(r) => {
                            let n = r[0].as_str().to_lowercase();
                            match cmp {
                                AutoCondComparison::Equals => n == low,
                                AutoCondComparison::Contains => n.contains(&low),
                                _ => false,
                            }
                        }
                    }
                }
                AutoCondField::IsProcRequired => matches!(obj, TriggerObj::Rx(r) if r.iter().any(|x| x.is_proc_required)),
                AutoCondField::IsControlled => matches!(obj, TriggerObj::Rx(r) if r.iter().any(|x| x.is_controlled)),
                AutoCondField::IsPatientInstructionPresent => matches!(obj, TriggerObj::Rx(r) if r.iter().any(|x| !x.patient_instruction.trim().is_empty())),
                AutoCondField::PlanNum => {
                    let plans = self.db.rows("SELECT inssub.PlanNum FROM patplan INNER JOIN inssub ON inssub.InsSubNum = patplan.InsSubNum WHERE patplan.PatNum = ?", (pat_num,))?;
                    match cmp {
                        AutoCondComparison::Equals => plans.iter().any(|r| r[0].as_i64().to_string() == low),
                        AutoCondComparison::Contains => plans.iter().any(|r| r[0].as_i64().to_string().contains(&low)),
                        _ => false,
                    }
                }
                AutoCondField::ClaimContainsProcCode => match obj {
                    TriggerObj::ClaimProcs(cps) if !cps.is_empty() => {
                        let nums: Vec<String> = cps.iter().map(|c| c.proc_num.to_string()).collect();
                        let codes = self.db.rows(
                            &format!("SELECT procedurecode.ProcCode FROM procedurelog INNER JOIN procedurecode ON procedurecode.CodeNum = procedurelog.CodeNum WHERE procedurelog.ProcNum IN ({})", nums.join(",")),
                            (),
                        )?;
                        codes.iter().any(|r| r[0].as_str() == s)
                    }
                    _ => false,
                },
                _ => true,
            };
            if !ok {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The procedure codes of procedures (ProcedureCodes.GetStringProcCode for each).
    pub(crate) fn automation_codes_of(&mut self, code_nums: &[i64]) -> Result<Vec<String>> {
        let mut out = vec![];
        for n in code_nums {
            out.push(self.db.select_one::<cd_model::ProcedureCode>(*n)?.map(|c| c.proc_code).unwrap_or_default());
        }
        Ok(out)
    }
}

/// SheetParameter.GetForType: the parameters each sheet type takes.
fn sheet_type_params(t: SheetTypeEnum) -> &'static [&'static str] {
    match t {
        SheetTypeEnum::LabelPatient | SheetTypeEnum::MedicalHistory | SheetTypeEnum::ExamSheet => &["PatNum"],
        SheetTypeEnum::LabelCarrier => &["CarrierNum"],
        SheetTypeEnum::LabelReferral => &["ReferralNum"],
        SheetTypeEnum::ReferralSlip => &["PatNum", "ReferralNum"],
        SheetTypeEnum::LabelAppointment | SheetTypeEnum::RoutingSlip => &["AptNum"],
        SheetTypeEnum::RxInstruction | SheetTypeEnum::Rx => &["RxNum"],
        SheetTypeEnum::Consent | SheetTypeEnum::PatientForm => &["PatNum", "ListProcNums"],
        SheetTypeEnum::PatientLetter => &["PatNum", "AptNum", "ListProcNums"],
        SheetTypeEnum::ReferralLetter => &["PatNum", "ReferralNum", "CompletedProcs", "toothChartImg", "AptNum", "ListProcNums"],
        SheetTypeEnum::LabSlip => &["PatNum", "LabCaseNum"],
        _ => &[],
    }
}

/// Patients.DateToAge, by the computer's date.
fn date_to_age_now(birth: chrono::NaiveDate) -> i32 {
    use chrono::Datelike;
    if birth.year() < 1880 {
        return 0;
    }
    let now = chrono::Local::now().date_naive();
    if birth.month() < now.month() || (birth.month() == now.month() && birth.day() <= now.day()) {
        return now.year() - birth.year();
    }
    now.year() - birth.year() - 1
}

trait NoNanos {
    fn with_nanosecond_zero(self) -> Self;
}

impl NoNanos for chrono::NaiveDateTime {
    fn with_nanosecond_zero(self) -> Self {
        use chrono::Timelike;
        self.with_nanosecond(0).unwrap_or(self)
    }
}
