//! Smaller Setup windows: Patient Field Defs, Questionnaire, Computers, Claim Forms and Pay Plan Templates.
pub mod claimform_fields;
pub mod claimforms;
pub mod clearinghouses;
pub mod links;
pub mod patfields;

use crate::setup_prefs::{parse_double, valid_num};
use crate::{fail, security_log, Result, Session};
use cd_model::{
    ClaimForm, ClaimFormItem, Computer, DynamicPayPlanTPOptions, EnumPermType, InvalidType, PayPlanFrequency, PayPlanTemplate, QuestionDef, QuestionType,
};

pub(crate) fn signal(s: &mut Session, t: InvalidType) -> Result<()> {
    crate::setup_provs::signal(s, t)
}

/// A menu item's "Setup" log entry.
pub(crate) fn setup_log(s: &mut Session, text: &str) -> Result<()> {
    let user = s.user.clone();
    security_log::write(&mut s.db, &user, EnumPermType::Setup, 0, text, 0)
}

/// Prefs.Update*: writes the value when it differs; true when written.
pub(crate) fn pref_update(s: &mut Session, name: &str, value: &str) -> Result<bool> {
    if s.db.pref(name)?.as_deref() == Some(value) {
        return Ok(false);
    }
    s.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value.to_string(), name.to_string()))?;
    Ok(true)
}

// ---------- Questionnaire (FormQuestionDefs) ----------

pub fn question_type_text(t: QuestionType) -> &'static str {
    t.name()
}

#[derive(Clone, Debug, Default)]
pub struct QuestionEdit {
    pub def: QuestionDef,
    pub is_new: bool,
    pub quest_type: QuestionType,
    pub text: String,
}

impl Session {
    pub fn question_defs_open(&mut self) -> Result<Vec<QuestionDef>> {
        self.require(EnumPermType::Setup)?;
        self.question_defs()
    }

    pub fn question_defs(&mut self) -> Result<Vec<QuestionDef>> {
        Ok(self.db.select::<QuestionDef>("ORDER BY ItemOrder", ())?)
    }

    pub fn question_def_edit(&self, list: &[QuestionDef], row: Option<usize>) -> QuestionEdit {
        match row.and_then(|r| list.get(r)) {
            Some(d) => QuestionEdit { def: d.clone(), is_new: false, quest_type: d.quest_type, text: d.description.clone() },
            None => QuestionEdit { def: QuestionDef { item_order: list.len() as i32, ..Default::default() }, is_new: true, ..Default::default() },
        }
    }

    pub fn question_def_save(&mut self, e: &mut QuestionEdit) -> Result<()> {
        let before = e.def.clone();
        e.def.quest_type = e.quest_type;
        e.def.description = e.text.clone();
        if e.is_new {
            self.db.insert(&mut e.def)?;
        } else {
            self.db.update(&e.def, &before)?;
        }
        Ok(())
    }

    /// Delete (no question in 24.3). Ok(false) for a new one: closed as Cancel.
    pub fn question_def_delete(&mut self, e: &QuestionEdit) -> Result<bool> {
        if e.is_new {
            return Ok(false);
        }
        self.db.execute("DELETE FROM questiondef WHERE QuestionDefNum = ?", (e.def.question_def_num,))?;
        Ok(true)
    }

    /// QuestionDefs.MoveUp/MoveDown, with their quirk: the neighbour takes the selected row's order and the selected
    /// row takes its own order plus or minus one. Gives the row to select.
    pub fn question_defs_move(&mut self, list: &[QuestionDef], sel: Option<usize>, up: bool) -> Result<usize> {
        let Some(i) = sel else { return fail("Please select an item first.") };
        if up && i == 0 {
            return Ok(0);
        }
        if !up && i + 1 == list.len() {
            return Ok(i);
        }
        if i >= list.len() {
            return fail("Invalid selection.");
        }
        let j = if up { i - 1 } else { i + 1 };
        let order = list[i].item_order;
        let mut n = list[j].clone();
        n.item_order = order;
        self.db.update(&n, &list[j])?;
        let mut m = list[i].clone();
        m.item_order = if up { order - 1 } else { order + 1 };
        self.db.update(&m, &list[i])?;
        Ok(j)
    }

    pub fn question_defs_close(&mut self) -> Result<()> {
        setup_log(self, "Questionnaire")
    }
}

// ---------- Computers (FormComputers) ----------

#[derive(Clone, Debug, Default)]
pub struct ComputersWindow {
    pub computers: Vec<Computer>,
    pub server: String,
    pub service: String,
    pub service_comment: String,
    pub version: String,
    pub this_computer: String,
    pub can_graphics: bool,
    pub changed: bool,
}

impl Session {
    pub fn computers_open(&mut self) -> Result<ComputersWindow> {
        self.require(EnumPermType::Setup)?;
        let can_graphics = self.has_permission(EnumPermType::GraphicsEdit)?;
        let mut w = ComputersWindow { can_graphics, ..Default::default() };
        self.computers_fill(&mut w)?;
        Ok(w)
    }

    pub fn computers_fill(&mut self, w: &mut ComputersWindow) -> Result<()> {
        w.computers = self.db.select::<Computer>("ORDER BY CompName", ())?;
        let var = |s: &mut Session, name: &str| -> Result<String> {
            Ok(s.db.rows(&format!("SHOW VARIABLES WHERE Variable_name='{name}'"), ())?.first().map(|r| r[1].as_str()).unwrap_or_else(|| "Not Found".into()))
        };
        w.service = var(self, "socket")?;
        w.service_comment = var(self, "version_comment")?;
        w.version = self.db.rows("SELECT @@version", ())?.first().map(|r| r[0].as_str()).unwrap_or_default();
        w.server = self.db.rows("SELECT @@hostname", ())?.first().map(|r| r[0].as_str()).unwrap_or_default();
        w.this_computer = std::env::var("COMPUTERNAME").unwrap_or_default().to_uppercase();
        Ok(())
    }

    /// Delete: the computer and its printer settings.
    pub fn computers_delete(&mut self, w: &mut ComputersWindow, sel: Option<usize>) -> Result<()> {
        let Some(c) = sel.and_then(|i| w.computers.get(i)).cloned() else { return Ok(()) };
        self.db.execute("DELETE FROM printer WHERE ComputerNum = ?", (c.computer_num,))?;
        self.db.execute("DELETE FROM computer WHERE ComputerNum = ?", (c.computer_num,))?;
        w.changed = true;
        self.computers_fill(w)
    }

    /// Set Simple Graphics (the button needs GraphicsEdit). Gives 24.3's "Done.".
    pub fn computers_simple_graphics(&mut self, w: &ComputersWindow, sel: Option<usize>) -> Result<String> {
        let Some(c) = sel.and_then(|i| w.computers.get(i)).cloned() else { return fail("You must select a computer name first.") };
        self.db.execute("UPDATE computerpref SET GraphicsSimple=1 WHERE ComputerName = ?", (c.comp_name.clone(),))?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::GraphicsEdit, 0, &format!("Set the graphics for computer {} to simple", c.comp_name), 0)?;
        Ok("Done.".into())
    }

    /// Reset Zoom (24.3 checks no permission here).
    pub fn computers_reset_zoom(&mut self, w: &ComputersWindow, sel: Option<usize>) -> Result<String> {
        let Some(c) = sel.and_then(|i| w.computers.get(i)).cloned() else { return fail("You must select a computer name first.") };
        self.db.execute("UPDATE computerpref SET Zoom=0 WHERE ComputerName = ?", (c.comp_name.clone(),))?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::GraphicsEdit, 0, &format!("Reset zoom for computer {} to 0.", c.comp_name), 0)?;
        Ok("Done.".into())
    }

    pub fn computers_close(&mut self, w: &ComputersWindow) -> Result<()> {
        if w.changed {
            signal(self, InvalidType::Computers)?;
        }
        setup_log(self, "Computers")
    }
}

// ---------- Claim Forms (FormClaimForms, the custom list) ----------

#[derive(Clone, Debug, Default)]
pub struct ClaimFormsWindow {
    pub forms: Vec<ClaimForm>,
    pub default_num: i64,
    pub changed: bool,
}

impl ClaimFormsWindow {
    /// The grid: description, Default, Hidden.
    pub fn rows(&self) -> Vec<[String; 3]> {
        self.forms
            .iter()
            .map(|f| {
                [f.description.clone(), if f.claim_form_num == self.default_num { "X" } else { "" }.into(), if f.is_hidden { "X" } else { "" }.into()]
            })
            .collect()
    }
    /// The Reassign box's texts.
    pub fn combo_texts(&self) -> Vec<String> {
        self.forms
            .iter()
            .map(|f| {
                let mut d = f.description.clone();
                if f.claim_form_num == self.default_num {
                    d += " (default)";
                }
                if f.is_hidden {
                    d += " (hidden)";
                }
                d
            })
            .collect()
    }
}

impl Session {
    /// The menu item: refused when the A to Z folder isn't used, then the Setup permission.
    pub fn claim_forms_open(&mut self) -> Result<ClaimFormsWindow> {
        let used: i64 = self.db.pref("AtoZfolderUsed")?.and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        if used == 0 {
            return fail("Claim Forms feature is unavailable when data path A to Z folder is disabled.");
        }
        self.require(EnumPermType::Setup)?;
        let mut w = ClaimFormsWindow::default();
        self.claim_forms_fill(&mut w)?;
        Ok(w)
    }

    pub fn claim_forms_fill(&mut self, w: &mut ClaimFormsWindow) -> Result<()> {
        w.forms = self.db.select::<ClaimForm>("", ())?;
        w.default_num = self.db.pref("DefaultClaimForm")?.map(|v| crate::setup_prefs::pin_long(&v)).unwrap_or(0);
        Ok(())
    }

    /// Duplicate: the form and its items (in 24.3's cache order) as a new form.
    pub fn claim_forms_duplicate(&mut self, w: &mut ClaimFormsWindow, sel: Option<usize>) -> Result<()> {
        let Some(f) = sel.and_then(|i| w.forms.get(i)).cloned() else { return fail("Please select a Custom Claim Form first.") };
        let items = self.db.select::<ClaimFormItem>("WHERE ClaimFormNum = ? ORDER BY ImageFileName DESC", (f.claim_form_num,))?;
        let mut n = f.clone();
        self.db.insert(&mut n)?;
        for mut it in items {
            it.claim_form_num = n.claim_form_num;
            self.db.insert(&mut it)?;
        }
        w.changed = true;
        self.claim_forms_fill(w)
    }

    /// Delete's selection check, before the question ("Delete custom claim form?").
    pub fn claim_forms_delete_check(&self, w: &ClaimFormsWindow, sel: Option<usize>) -> Result<()> {
        if sel.and_then(|i| w.forms.get(i)).is_none() {
            return fail("Please select a Custom Claim Form first.");
        }
        Ok(())
    }

    /// Delete after the question: refused when a plan uses the form.
    pub fn claim_forms_delete(&mut self, w: &mut ClaimFormsWindow, sel: Option<usize>) -> Result<()> {
        let Some(f) = sel.and_then(|i| w.forms.get(i)).cloned() else { return Ok(()) };
        if !self.db.rows("SELECT PlanNum FROM insplan WHERE ClaimFormNum = ? LIMIT 1", (f.claim_form_num,))?.is_empty() {
            return fail("Claim form is already in use.");
        }
        self.db.execute("DELETE FROM claimform WHERE ClaimFormNum = ?", (f.claim_form_num,))?;
        self.db.execute("DELETE FROM claimformitem WHERE ClaimFormNum = ?", (f.claim_form_num,))?;
        w.changed = true;
        self.claim_forms_fill(w)
    }

    /// Set Default: the preference, with the Prefs signal when it changed.
    pub fn claim_forms_set_default(&mut self, w: &mut ClaimFormsWindow, sel: Option<usize>) -> Result<()> {
        let Some(f) = sel.and_then(|i| w.forms.get(i)).cloned() else { return fail("Please select a claimform from the list first.") };
        if pref_update(self, "DefaultClaimForm", &f.claim_form_num.to_string())? {
            signal(self, InvalidType::Prefs)?;
        }
        self.claim_forms_fill(w)
    }

    /// Reassign every plan using the selected form to the form chosen below; gives "N plans changed.".
    pub fn claim_forms_reassign(&mut self, w: &ClaimFormsWindow, sel: Option<usize>, to: Option<usize>) -> Result<String> {
        let Some(from) = sel.and_then(|i| w.forms.get(i)) else { return fail("Please select a claimform from the list at the left first.") };
        let Some(to) = to.and_then(|i| w.forms.get(i)) else { return fail("Please select a claimform from the list below.") };
        let n = self.db.execute("UPDATE insplan SET ClaimFormNum = ? WHERE ClaimFormNum = ?", (to.claim_form_num, from.claim_form_num))?;
        Ok(format!("{n} plans changed."))
    }

    pub fn claim_forms_close(&mut self, w: &ClaimFormsWindow) -> Result<()> {
        if w.changed {
            signal(self, InvalidType::ClaimForms)?;
        }
        setup_log(self, "Claim Forms")
    }
}

// ---------- Pay Plan Templates (FormPayPlanTemplates, FormPayPlanTemplateEdit) ----------

/// .NET's "f" format (two decimals).
fn f2(x: f64) -> String {
    format!("{:.2}", x)
}

/// The list's rows: name, APR, interest delay, payment amount, number of payments, down payment, frequency, TP option.
pub fn template_rows(list: &[PayPlanTemplate], show_hidden: bool) -> Vec<(usize, [String; 8])> {
    list.iter()
        .enumerate()
        .filter(|(_, t)| show_hidden || !t.is_hidden)
        .map(|(i, t)| {
            let (amt, count) = if t.pay_amt == 0.0 { (String::new(), t.number_of_payments.to_string()) } else { (f2(t.pay_amt), String::new()) };
            (
                i,
                [
                    t.pay_plan_template_name.clone(),
                    crate::setup_prefs::g15(t.apr),
                    t.interest_delay.to_string(),
                    amt,
                    count,
                    f2(t.down_payment),
                    t.charge_frequency.name().into(),
                    t.dynamic_pay_plan_tp_option.name().into(),
                ],
            )
        })
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct TemplateEdit {
    pub t: PayPlanTemplate,
    pub is_new: bool,
    pub name: String,
    pub apr: String,
    pub interest_delay: String,
    pub period_payment: String,
    pub payment_count: String,
    pub down_payment: String,
    pub frequency: PayPlanFrequency,
    pub tp_option: DynamicPayPlanTPOptions,
    pub hidden: bool,
}

impl TemplateEdit {
    pub fn new(t: Option<PayPlanTemplate>) -> TemplateEdit {
        let is_new = t.is_none();
        let t = t.unwrap_or(PayPlanTemplate { charge_frequency: PayPlanFrequency::Monthly, ..Default::default() });
        let mut e = TemplateEdit { name: t.pay_plan_template_name.clone(), hidden: t.is_hidden, is_new, ..Default::default() };
        e.set_apr(crate::setup_prefs::g15(t.apr));
        e.interest_delay = t.interest_delay.to_string();
        e.period_payment = f2(t.pay_amt);
        if t.number_of_payments > 0 {
            e.set_payment_count(t.number_of_payments.to_string());
            e.period_payment.clear();
        }
        e.down_payment = f2(t.down_payment);
        e.frequency = if (0..=4).contains(&t.charge_frequency.0) { t.charge_frequency } else { PayPlanFrequency::Monthly };
        e.tp_option = if t.dynamic_pay_plan_tp_option == DynamicPayPlanTPOptions::TreatAsComplete {
            DynamicPayPlanTPOptions::TreatAsComplete
        } else {
            DynamicPayPlanTPOptions::AwaitComplete
        };
        e.t = t;
        e
    }

    fn apr_zero(&self) -> bool {
        parse_double(&self.apr).unwrap_or(0.0).abs() < 1e-7
    }

    /// The APR box changed: a zero APR clears and hides the interest delay.
    pub fn set_apr(&mut self, v: String) {
        self.apr = v;
        if self.apr_zero() {
            self.interest_delay.clear();
        }
    }

    pub fn interest_visible(&self) -> bool {
        !self.apr_zero()
    }

    /// The payment count box changed: a count above zero clears the payment amount.
    pub fn set_payment_count(&mut self, v: String) {
        self.payment_count = v;
        if parse_double(&self.payment_count).unwrap_or(0.0) > 0.0 {
            self.period_payment.clear();
        }
    }

    fn valid_double(text: &str, min: f64, max: f64) -> bool {
        if text.is_empty() {
            return min == 0.01 || !(0.0 < min || 0.0 > max);
        }
        matches!(parse_double(text), Some(v) if v <= max && v >= min)
    }

    /// ValidateTemplate's message lines; empty when the template can be saved.
    pub fn errors(&self) -> String {
        let mut s = String::new();
        let max = 100000000.0;
        if !Self::valid_double(&self.down_payment, 0.0, max)
            || !Self::valid_double(&self.apr, 0.0, max)
            || !Self::valid_double(&self.interest_delay, 0.0, max)
            || !Self::valid_double(&self.period_payment, 0.01, max)
            || !valid_num(&self.payment_count, 1, 255, false)
        {
            s += "Please fix data entry errors first.\r\n";
        }
        if self.name.is_empty() {
            s += "Please enter a name first.\r\n";
        }
        if self.payment_count.trim().is_empty() && self.period_payment.trim().is_empty() {
            s += "Please add values to either Payment Amount or Number of Payments.\r\n";
        }
        if !self.payment_count.trim().is_empty() && !self.period_payment.trim().is_empty() {
            s += "You can not have values for both Payment Amount and Number of Payments.\r\n";
        }
        s
    }
}

impl Session {
    pub fn pay_plan_templates_open(&mut self) -> Result<Vec<PayPlanTemplate>> {
        self.require(EnumPermType::Setup)?;
        self.pay_plan_templates()
    }

    pub fn pay_plan_templates(&mut self) -> Result<Vec<PayPlanTemplate>> {
        Ok(self.db.select::<PayPlanTemplate>("", ())?)
    }

    pub fn pay_plan_template_save(&mut self, e: &mut TemplateEdit) -> Result<()> {
        let errors = e.errors();
        if !errors.is_empty() {
            return fail(errors.trim_end().to_string());
        }
        let before = e.t.clone();
        e.t.pay_plan_template_name = e.name.clone();
        e.t.apr = parse_double(&e.apr).unwrap_or(0.0);
        e.t.interest_delay = e.interest_delay.trim().parse().unwrap_or(0);
        e.t.pay_amt = parse_double(&e.period_payment).unwrap_or(0.0);
        e.t.number_of_payments = e.payment_count.trim().parse().unwrap_or(0);
        e.t.charge_frequency = e.frequency;
        e.t.down_payment = parse_double(&e.down_payment).unwrap_or(0.0);
        e.t.dynamic_pay_plan_tp_option = e.tp_option;
        e.t.is_hidden = e.hidden;
        if e.is_new {
            self.db.insert(&mut e.t)?;
        } else {
            self.db.update(&e.t, &before)?;
        }
        Ok(())
    }

    pub fn pay_plan_templates_close(&mut self) -> Result<()> {
        setup_log(self, "Pay Plan Templates")
    }
}
