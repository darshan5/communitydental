//! Setup > Definitions (FormDefinitions, FormDefEdit, FormDefEditBlockout, FormDefEditImages; DefL's category rules).
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// DefCat values and their descriptions (the [Description] attributes).
pub const CAT_DESCRIPTIONS: &[(i64, &str)] = &[
    (0, "Account Colors"),
    (1, "Adj Types"),
    (2, "Appt Confirmed"),
    (3, "Appt Procs Quick Add"),
    (4, "Billing Types"),
    (5, "NotUsed"),
    (6, "NotUsed"),
    (7, "NotUsed"),
    (8, "NotUsed"),
    (9, "NotUsed"),
    (10, "Payment Types"),
    (11, "Proc Code Categories"),
    (12, "Prog Notes Colors"),
    (13, "Recall/Unsched Status"),
    (14, "NotUsed"),
    (15, "NotUsed"),
    (16, "Diagnosis Types"),
    (17, "Appointment Colors"),
    (18, "Image Categories"),
    (19, "NotUsed"),
    (20, "Treat' Plan Priorities"),
    (21, "Misc Colors"),
    (22, "Chart Graphic Colors"),
    (23, "Contact Categories"),
    (24, "Letter Merge Cats"),
    (25, "Blockout Types"),
    (26, "Proc Button Categories"),
    (27, "Commlog Types"),
    (28, "Supply Categories"),
    (29, "PaySplit Unearned Types"),
    (30, "Prognosis"),
    (31, "Claim Custom Tracking"),
    (32, "Insurance Payment Types"),
    (33, "Task Priorities"),
    (34, "Fee Colors"),
    (35, "Provider Specialties"),
    (36, "Claim Payment Tracking"),
    (37, "Account Procs Quick Add"),
    (38, "Insurance Verification Status"),
    (39, "Regions"),
    (40, "Claim Payment Groups"),
    (41, "Auto Note Categories"),
    (42, "Web Sched New Pat Appt Types"),
    (43, "Claim Error Code"),
    (44, "Clinic Specialties"),
    (45, "Job Priorities HqOnly"),
    (46, "Carrier Group Names"),
    (47, "Payment Plan Categories"),
    (48, "Auto Deposit Account"),
    (49, "Insurance Filing Code Group"),
    (50, "Time Card Adj Types"),
    (51, "Web Sched Existing Appt Types"),
    (52, "Certification Categories"),
    (53, "eClipboard Images"),
    (54, "Task Categories HqOnly"),
    (55, "Operatory Types"),
];

pub fn cat_description(c: DefCat) -> &'static str {
    CAT_DESCRIPTIONS.iter().find(|x| x.0 == c.0).map_or("", |x| x.1)
}

/// DefCatOptions: what the window allows for a category.
#[derive(Clone, Debug)]
pub struct CatOptions {
    pub cat: DefCat,
    pub can_edit_name: bool,
    pub enable_value: bool,
    pub enable_color: bool,
    pub help_text: String,
    pub can_delete: bool,
    pub can_hide: bool,
    pub value_text: String,
    pub is_value_def_num: bool,
    pub show_item_order_in_value: bool,
    pub show_no_color: bool,
}

/// DefL.GetOptionsForDefCats for one category (US culture, not a medical practice).
pub fn cat_options(cat: DefCat) -> CatOptions {
    let mut o = CatOptions { cat, can_edit_name: true, enable_value: false, enable_color: false, help_text: String::new(), can_delete: false, can_hide: true, value_text: String::new(), is_value_def_num: false, show_item_order_in_value: false, show_no_color: false };
    let s = |t: &str| t.to_string();
    match cat.0 {
        0 => { o.can_edit_name = false; o.enable_color = true; o.help_text = s("Changes the color of text for different types of entries in Account Module"); }
        37 => { o.can_delete = true; o.enable_value = true; o.value_text = s("Procedure Codes"); o.help_text = s("Account Proc Quick Add items.  Each entry can be a series of procedure codes separated by commas (e.g. D0180,D1101,D8220).  Used in the account module to quickly charge patients for items."); }
        1 => { o.enable_value = true; o.value_text = s("+, -, or dp"); o.help_text = s("Plus increases the patient balance.  Minus decreases it.  Dp means discount plan.  Not allowed to change value after creating new type since changes affect all patient accounts."); }
        17 => { o.can_edit_name = false; o.enable_color = true; o.help_text = s("Changes colors of background in Appointments Module, and colors for completed appointments."); }
        2 => { o.enable_color = true; o.enable_value = true; o.value_text = s("Abbrev"); o.help_text = s("Color shows on each appointment if Appointment View is set to show ConfirmedColor."); }
        3 => { o.enable_value = true; o.value_text = s("ADA Code(s)"); o.help_text = s("These are the procedures that you can quickly add to the treatment plan from within the appointment editing window. Multiple procedures may be separated by commas with no spaces. They generally will not require a tooth number, but a single tooth number is allowed. Example: D1111#8. These definitions may be freely edited without affecting any patient records."); }
        48 => { o.can_delete = true; o.can_hide = true; o.enable_value = true; o.value_text = s("Account Number"); }
        41 => { o.can_delete = true; o.can_hide = false; o.enable_value = true; o.is_value_def_num = true; o.value_text = s("Parent Category"); o.help_text = s("Each category can have a parent so that categories can be nested. Leave the Parent Category blank for categories at the root level. The order set here will only affect the order within the assigned Parent Category."); }
        4 => { o.enable_value = true; o.value_text = s("E, C, or CE"); o.help_text = s("E=Email bill, C=Collection, CE=Collection Excluded.  It is recommended to use as few billing types as possible.  They can be useful when running reports to separate delinquent accounts, but can cause 'forgotten accounts' if used without good office procedures. Changes affect all patients."); }
        25 => { o.enable_color = true; o.help_text = s("Blockout types are used in the appointments module."); o.enable_value = true; o.value_text = s("Flags"); }
        52 => { o.help_text = s("Categories for employee certifications."); }
        22 => { o.can_edit_name = false; o.enable_color = true; o.help_text = s("These colors will be used on the graphical tooth chart to draw restorations."); }
        31 => { o.can_delete = true; o.enable_value = true; o.value_text = s("Days Suppressed"); o.help_text = s("Some offices may set up claim tracking statuses such as 'review', 'hold', 'riskmanage', etc.\r\nSet the value of 'Days Suppressed' to the number of days the claim will be suppressed from the Outstanding Claims Report when the status is changed to the selected status."); }
        43 => { o.can_delete = true; o.can_hide = false; o.enable_value = true; o.value_text = s("Description"); o.help_text = s("Used to track error codes when entering claim custom statuses."); }
        36 => { o.value_text = s("Value"); o.help_text = s("EOB adjudication method codes to be used for insurance payments.  Last entry cannot be hidden."); }
        40 => { o.value_text = s("Value"); o.help_text = s("Used to group claim payments in the daily payments report."); }
        44 => { o.can_hide = true; o.can_delete = false; o.help_text = s("You can add as many specialties as you want.  Changes affect all current records."); }
        27 => { o.enable_value = true; o.enable_color = true; o.show_no_color = true; o.value_text = s("Usage"); o.help_text = format!("Changes affect all current commlog entries.  Optionally set Usage to one of the following: {}. Only one of each. This helps automate new entries.", COMM_ITEM_TYPES.join(", ")); }
        23 => { o.help_text = s("You can add as many categories as you want.  Changes affect all current contact records."); }
        16 => { o.enable_value = true; o.value_text = s("1 or 2 letter abbreviation"); o.help_text = s("The diagnosis list is shown when entering a procedure.  Ones that are less used should go lower on the list.  The abbreviation is shown in the progress notes.  BE VERY CAREFUL.  Changes affect all patients."); }
        34 => { o.can_edit_name = false; o.can_hide = false; o.enable_color = true; o.help_text = s("These are the colors associated to fee types."); }
        18 => { o.value_text = s("Usage"); o.help_text = s("These are the categories that will be available in the image and chart modules.  If you hide a category, images in that category will be hidden, so only hide a category if you are certain it has never been used.  Multiple categories can be set to show in the Chart module, but only one category should be set for patient pictures, statements, and tooth charts. Selecting multiple categories for treatment plans will save the treatment plan in each category. Affects all patient records."); }
        32 => { o.can_delete = true; o.can_hide = true; o.enable_value = true; o.value_text = s("N=Not selected for deposit"); o.help_text = s("These are claim payment types for insurance payments attached to claims."); }
        38 => { o.value_text = s("Usage"); o.help_text = s("These are statuses for the insurance verification list."); }
        24 => { o.help_text = s("Categories for Letter Merge.  You can safely make any changes you want."); }
        21 => { o.can_edit_name = false; o.enable_color = true; o.show_no_color = true; }
        55 => { o.can_delete = true; o.can_hide = true; o.help_text = s("Types for the Operatory. This value is not normally used."); }
        10 => { o.enable_value = true; o.value_text = s("N=Not selected for deposit"); o.help_text = s("Types of payments that patients might make. Any changes will affect all patients."); }
        47 => { o.help_text = s("Assign payment plans to different categories"); }
        29 => { o.value_text = s("Do Not Show on Account"); o.help_text = s("Typically used when a payment is posted to an account with a credit or no balance. Any changes will affect all patients."); o.enable_value = true; }
        26 => { o.help_text = s("These are similar to the procedure code categories, but are only used for organizing and grouping the procedure buttons in the Chart module."); }
        11 => { o.help_text = s("These are the categories for organizing procedure codes. They do not have to follow ADA categories.  There is no relationship to insurance categories which are setup in the Ins Categories section.  Does not affect any patient records."); }
        12 => { o.can_edit_name = false; o.enable_color = true; o.help_text = s("Changes color of text for different types of entries in the Chart Module Progress Notes."); }
        35 => { o.help_text = s("Provider specialties cannot be deleted.  Changes to provider specialties could affect e-claims."); }
        13 => { o.enable_value = true; o.value_text = s("Abbreviation"); o.help_text = s("Recall/Unsched Status.  Abbreviation must be 7 characters or less.  Changes affect all patients."); }
        39 => { o.can_hide = false; o.help_text = s("The region identifying the clinic it is assigned to."); }
        28 => { o.can_delete = true; o.can_hide = false; o.help_text = s("The categories for inventory supplies."); }
        33 => { o.enable_color = true; o.enable_value = true; o.value_text = s("D = Default, R = Reminder"); o.help_text = s("Priorities available for selection within the task edit window.  Task lists are sorted using the order of these priorities.  They can have any description and color.  At least one priority should be Default (D).  If more than one priority is flagged as the default, the last default in the list will be used.  If no default is set, the last priority will be used.  Use (R) to indicate the initial reminder task priority to use when creating reminder tasks.  Changes affect all tasks where the definition is used."); }
        20 => { o.enable_color = true; o.enable_value = true; o.show_item_order_in_value = true; o.value_text = s("Internal Priority"); o.help_text = s("Displayed order should match order of priority of treatment.  They are used in Treatment Plan and Chart modules. They can be simple numbers or descriptive abbreviations 7 letters or less.  Changes affect all procedures where the definition is used.  'Internal Priority' does not show, but is used for list order and for automated selection of which procedures are next in a planned appointment."); }
        51 => { o.can_delete = true; o.can_hide = false; o.value_text = s("Appointment Type"); o.help_text = s("Appointment types to be displayed in the Web Sched Existing Patient web application.  These are selectable by patients and will be saved to the appointment note."); }
        42 => { o.can_delete = true; o.can_hide = false; o.value_text = s("Appointment Type"); o.help_text = s("Appointment types to be displayed in the Web Sched New Pat Appt web application.  These are selectable for the new patients and will be saved to the appointment note."); }
        46 => { o.can_hide = true; o.help_text = s("These are group names for Carriers."); }
        50 => { o.can_edit_name = true; o.can_hide = true; o.help_text = s("These are PTO Adjustments Types used for tracking on employee time cards and ADP export."); }
        _ => {}
    }
    o
}

/// Commlogs.GetCommItemTypes' short descriptions (the Usage values a commlog type may have).
pub const COMM_ITEM_TYPES: [&str; 7] = ["APPT", "FIN", "RECALL", "MISC", "TEXT", "REACT", "FHIR"];

/// The categories the window lists (not NotUsed, not HqOnly, not eClipboard Images), by description.
pub fn categories() -> Vec<CatOptions> {
    let mut v: Vec<(i64, &str)> = CAT_DESCRIPTIONS.iter().copied().filter(|(n, d)| *d != "NotUsed" && !d.contains("HqOnly") && *n != 53).collect();
    // OrderBy(description) with the culture comparer: case and apostrophes do not count first.
    v.sort_by(|a, b| {
        let k = |s: &str| s.chars().filter(|c| *c != '\'').collect::<String>().to_lowercase();
        k(a.1).cmp(&k(b.1))
    });
    v.into_iter().map(|(n, _)| cat_options(DefCat(n))).collect()
}

/// DefL.GetItemDescForImages.
pub fn image_usage_text(v: &str) -> String {
    let names = [('X', "ChartModule"), ('M', "Thumbnails"), ('F', "PatientForm"), ('P', "PatientPic"), ('S', "Statement"), ('T', "ToothChart"), ('R', "TreatPlans"), ('L', "PatientPortal"), ('A', "PayPlans"), ('C', "ClaimAttachments"), ('B', "LabCases"), ('U', "AutoSaveForms"), ('Y', "TaskAttachments"), ('N', "ClaimResponses")];
    names.iter().filter(|(c, _)| v.contains(*c)).map(|x| x.1).collect::<Vec<_>>().join(", ")
}

/// A grid row: the definition and its cells (Name, value column, color, Hide).
#[derive(Clone, Debug)]
pub struct DefRow {
    pub def: Def,
    pub cells: [String; 4],
    pub color: Option<i32>,
}

impl Session {
    /// Setup > Definitions: DefEdit permission.
    pub fn defs_open(&mut self) -> Result<()> {
        self.require(EnumPermType::DefEdit)
    }

    /// The window was closed: 24.3's "Definitions" entry.
    pub fn defs_closed_log(&mut self) -> Result<()> {
        self.defs_closed_log_text("Definitions")
    }

    /// The closing entry with the caller's text (Supply Inventory's Categories writes "Definitions.").
    pub fn defs_closed_log_text(&mut self, text: &str) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::DefEdit, 0, text, 0)
    }

    /// The category's definitions in order, as DefL.FillGridDefs shows them.
    pub fn defs_rows(&mut self, o: &CatOptions) -> Result<Vec<DefRow>> {
        let list = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (o.cat.0,))?;
        let mut out = vec![];
        for d in &list {
            if d.item_value == "ODHQ" {
                continue;
            }
            let mut d = d.clone();
            if d.category.0 == 0 && d.item_name == "Received Pre-Auth" {
                d.is_hidden = true;
            }
            let value = match o.cat.0 {
                18 => image_usage_text(&d.item_value),
                41 => list.iter().find(|x| x.def_num.to_string() == d.item_value).map_or(d.item_value.clone(), |x| x.item_name.clone()),
                42 | 51 => {
                    let r = self.db.rows("SELECT a.AppointmentTypeName FROM deflink l JOIN appointmenttype a ON a.AppointmentTypeNum=l.FKey WHERE l.DefNum=? AND l.LinkType=1 LIMIT 1", (d.def_num,))?;
                    r.first().map_or(String::new(), |x| x[0].as_str())
                }
                _ if o.show_item_order_in_value => d.item_order.to_string(),
                _ => d.item_value.clone(),
            };
            out.push(DefRow { cells: [d.item_name.clone(), value, String::new(), if d.is_hidden { "X".into() } else { String::new() }], color: o.enable_color.then_some(d.item_color), def: d });
        }
        Ok(out)
    }

    fn def_log(&mut self, what: &str, d: &Def) -> Result<()> {
        let text = format!("Definition {what}: {} with category: {}", d.item_name, cat_description(d.category));
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::DefEdit, 0, &text, 0)
    }

    /// DefL.Update.
    pub fn def_update(&mut self, d: &Def) -> Result<()> {
        self.def_log("edited", d)?;
        let old = self.db.select_one::<Def>(d.def_num)?.unwrap_or_default();
        self.db.update(d, &old)?;
        Ok(())
    }

    /// DefL.Insert.
    pub fn def_insert(&mut self, d: &mut Def) -> Result<()> {
        self.def_log("created", d)?;
        self.db.insert(d)?;
        Ok(())
    }

    /// Add: a new definition at the end of the category (InsurancePaymentType starts with "N").
    pub fn def_new(&mut self, cat: DefCat) -> Result<Def> {
        let r = self.db.rows("SELECT COUNT(*), IFNULL(MAX(ItemOrder),0) FROM definition WHERE Category=?", (cat.0,))?;
        let order = if r[0][0].as_i64() > 0 { r[0][1].as_i64() as i32 + 1 } else { 0 };
        Ok(Def { category: cat, item_order: order, item_value: if cat.0 == 32 { "N".into() } else { String::new() }, ..Default::default() })
    }

    /// Defs.IsDefinitionInUse.
    pub fn def_in_use(&mut self, d: &Def) -> Result<bool> {
        let p = |s: &mut Session, n: &str| -> Result<i64> { Ok(s.db.pref(n)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
        let mut q: Vec<String> = vec![];
        let n = d.def_num;
        let any_pref = |s: &mut Session, names: &[&str]| -> Result<bool> {
            for x in names {
                if p(s, x)? == n {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        match d.category.0 {
            1 => {
                if any_pref(self, &["BrokenAppointmentAdjustmentType", "TreatPlanDiscountAdjustmentType", "BillingChargeAdjustmentType", "FinanceChargeAdjustmentType", "LateChargeAdjustmentType", "SalesTaxAdjustmentType", "RefundAdjustmentType"])? {
                    return Ok(true);
                }
                q.push(format!("SELECT COUNT(*) FROM adjustment WHERE AdjType={n}"));
            }
            2 => {
                if any_pref(self, &["AppointmentTimeArrivedTrigger", "AppointmentTimeSeatedTrigger", "AppointmentTimeDismissedTrigger", "WebSchedNewPatConfirmStatus", "WebSchedRecallConfirmStatus", "ApptEConfirmStatusSent", "ApptEConfirmStatusAccepted", "ApptEConfirmStatusDeclined", "ApptEConfirmStatusSendFailed"])? {
                    return Ok(true);
                }
                q.push(format!("SELECT COUNT(*) FROM appointment WHERE Confirmed={n}"));
            }
            41 => q.push(format!("SELECT COUNT(*) FROM autonote WHERE Category={n}")),
            4 => {
                let clinic = !self.db.rows("SELECT 1 FROM clinicpref WHERE PrefName='PracticeDefaultBillType' AND ValueString=?", (n.to_string(),))?.is_empty();
                if clinic || p(self, "PracticeDefaultBillType")? == n {
                    return Ok(true);
                }
            }
            23 => q.push(format!("SELECT COUNT(*) FROM contact WHERE Category={n}")),
            16 => q.push(format!("SELECT COUNT(*) FROM procedurelog WHERE Dx={n}")),
            18 => {
                q.push(format!("SELECT COUNT(*) FROM document WHERE DocCategory={n}"));
                q.push(format!("SELECT COUNT(*) FROM sheetfielddef WHERE FieldType={} AND FieldName={n}", SheetFieldType::PatImage.0));
                q.push(format!("SELECT COUNT(*) FROM mountdef WHERE DefaultCat={n}"));
                if n != 0 && n == p(self, "TaskAttachmentCategory")? {
                    return Ok(true);
                }
            }
            10 => {
                if any_pref(self, &["RecurringChargesPayTypeCC", "AccountingCashPaymentType"])? || self.def_payment_type_in_use(d)? {
                    return Ok(true);
                }
                q.push(format!("SELECT COUNT(*) FROM payment WHERE PayType={n}"));
            }
            32 => {
                if any_pref(self, &["EraChkPaymentType", "EraAchPaymentType", "EraFwtPaymentType", "EraDefaultPaymentType"])? {
                    return Ok(true);
                }
                q.push(format!("SELECT COUNT(*) FROM claimpayment WHERE PayType={n}"));
            }
            29 => {
                if any_pref(self, &["TpUnearnedType"])? {
                    return Ok(true);
                }
                q.push(format!("SELECT COUNT(*) FROM paysplit WHERE UnearnedType={n}"));
            }
            30 => q.push(format!("SELECT COUNT(*) FROM procedurelog WHERE Prognosis={n}")),
            13 => {
                if any_pref(self, &["RecallStatusMailed", "RecallStatusTexted", "RecallStatusEmailed", "RecallStatusEmailedTexted"])? {
                    return Ok(true);
                }
                q.push(format!("SELECT COUNT(*) FROM appointment WHERE UnschedStatus={n}"));
                q.push(format!("SELECT COUNT(*) FROM recall WHERE RecallStatus={n}"));
            }
            33 => q.push(format!("SELECT COUNT(*) FROM task WHERE PriorityDefNum={n}")),
            20 => q.push(format!("SELECT COUNT(*) FROM procedurelog WHERE Priority={n}")),
            27 => q.push(format!("SELECT COUNT(*) FROM commlog WHERE CommType={n}")),
            _ => {}
        }
        for c in q {
            if self.db.rows(&c, ())?[0][0].as_i64() != 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Defs.IsPaymentTypeInUse: a default payment type of a payment program.
    fn def_payment_type_in_use(&mut self, d: &Def) -> Result<bool> {
        if d.category.0 != 10 {
            return Ok(false);
        }
        let r = self.db.rows(
            "SELECT 1 FROM programproperty WHERE PropertyDesc IN ('PaymentType','PaySimple Payment Type CC','PaySimple Payment Type ACH','EdgeExpressPaymentType') AND PropertyValue=? LIMIT 1",
            (d.def_num.to_string(),),
        )?;
        Ok(!r.is_empty())
    }

    /// DefL.CanHideDef. `Ok(None)`: allowed; `Ok(Some(question))`: allowed after OK; Err: refused with the message.
    pub fn def_can_hide(&mut self, d: &Def, o: &CatOptions) -> Result<Vec<String>> {
        if d.is_hidden {
            return Ok(vec![]);
        }
        if !o.can_hide || !o.can_edit_name {
            return fail("Definitions of this category cannot be hidden.");
        }
        let unhidden = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0", (o.cat.0,))?;
        if need_one_unhidden(d.category) && unhidden.len() == 1 {
            return fail("You cannot hide the last definition in this category.");
        }
        let count = |s: &mut Session, sql: String| -> Result<i64> { Ok(s.db.rows(&sql, ())?[0][0].as_i64()) };
        if d.category.0 == 35 {
            if count(self, format!("SELECT COUNT(*) FROM provider WHERE Specialty={}", d.def_num))? != 0 {
                return fail("You cannot hide a specialty if it is in use by a provider.");
            }
            if count(self, format!("SELECT COUNT(*) FROM referral WHERE Specialty={}", d.def_num))? != 0 {
                return fail("You cannot hide a specialty if it is in use by a referral source.");
            }
        }
        let mut asks = vec![];
        if self.def_in_use(d)? {
            let p = |s: &mut Session, n: &str| -> Result<i64> { Ok(s.db.pref(n)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
            let mut pref_hit = false;
            for name in [
                "BrokenAppointmentAdjustmentType", "AppointmentTimeArrivedTrigger", "AppointmentTimeSeatedTrigger", "AppointmentTimeDismissedTrigger", "TreatPlanDiscountAdjustmentType",
                "BillingChargeAdjustmentType", "FinanceChargeAdjustmentType", "LateChargeAdjustmentType", "PrepaymentUnearnedType", "SalesTaxAdjustmentType", "RecurringChargesPayTypeCC",
                "EraChkPaymentType", "EraAchPaymentType", "EraFwtPaymentType", "EraDefaultPaymentType",
            ] {
                if p(self, name)? == d.def_num {
                    pref_hit = true;
                }
            }
            let mut recall_hit = false;
            for name in ["RecallStatusMailed", "RecallStatusTexted", "RecallStatusEmailed", "RecallStatusEmailedTexted"] {
                if p(self, name)? == d.def_num {
                    recall_hit = true;
                }
            }
            let clinic_bill = !self.db.rows("SELECT 1 FROM clinicpref WHERE PrefName='PracticeDefaultBillType' AND ValueString=?", (d.def_num.to_string(),))?.is_empty();
            if pref_hit {
                return fail("You cannot hide a definition if it is in use within Preferences.");
            } else if recall_hit {
                return fail("You cannot hide a definition that is used as a status in the Setup Recall window.");
            } else if d.def_num == p(self, "WebSchedNewPatConfirmStatus")? {
                return fail("You cannot hide a definition that is used as an appointment confirmation status in Web Sched New Pat Appt.");
            } else if d.def_num == p(self, "WebSchedRecallConfirmStatus")? {
                return fail("You cannot hide a definition that is used as an appointment confirmation status in Web Sched Recall Appt.");
            } else if d.def_num == p(self, "PracticeDefaultBillType")? {
                return fail("You cannot hide a billing type when it is selected as the practice default billing type.");
            } else if clinic_bill {
                return fail("You cannot hide a billing type when it is selected as a clinic's default billing type.");
            } else if self.def_payment_type_in_use(d)? {
                return fail("You cannot hide a payment type when it is the default payment type for PayConnect, PaySimple, EdgeExpress, or XCharge.");
            } else {
                asks.push("Warning: This definition is currently in use within the program.".to_string());
            }
        }
        if d.category.0 == 29 && unhidden.iter().filter(|x| x.item_value.is_empty()).count() == 1 && d.item_value.is_empty() {
            return fail("Must have at least one definition that shows in Account");
        }
        if o.cat.0 == 4 && self.billing_type_in_use(d.def_num)? {
            asks.push("Warning: Billing type is currently in use by patients, insurance plans, or preferences.".to_string());
        }
        Ok(asks)
    }

    /// Patients.IsBillingTypeInUse.
    fn billing_type_in_use(&mut self, n: i64) -> Result<bool> {
        if self.db.rows(&format!("SELECT COUNT(*) FROM patient WHERE BillingType={n} AND PatStatus!=4"), ())?[0][0].as_i64() != 0 {
            return Ok(true);
        }
        if self.db.rows(&format!("SELECT COUNT(*) FROM insplan WHERE BillingType={n}"), ())?[0][0].as_i64() != 0 {
            return Ok(true);
        }
        for name in [
            "TransworldPaidInFullBillingType", "ApptEConfirmStatusSent", "ApptEConfirmStatusAccepted", "ApptEConfirmStatusDeclined", "ApptEConfirmStatusSendFailed", "ApptConfirmExcludeEConfirm",
            "ApptConfirmExcludeERemind", "ApptConfirmExcludeESend", "ApptConfirmExcludeEThankYou", "ApptConfirmExcludeNewPatThankYou", "BrokenAppointmentAdjustmentType", "ConfirmStatusEmailed",
            "ConfirmStatusTextMessaged", "PrepaymentUnearnedType", "SalesTaxAdjustmentType",
        ] {
            let v = self.db.pref(name)?.unwrap_or_default();
            if v.split(',').filter_map(|x| x.trim().parse::<i64>().ok()).any(|x| x > 0 && x == n) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Hide (after the questions DefL.CanHideDef asks were answered OK).
    pub fn def_hide(&mut self, d: &Def) -> Result<()> {
        let mut h = d.clone();
        h.is_hidden = true;
        self.def_log("hidden", &h)?;
        let old = self.db.select_one::<Def>(d.def_num)?.unwrap_or_default();
        self.db.update(&h, &old)?;
        Ok(())
    }

    /// Up / Down: the item orders of two rows swapped.
    pub fn def_swap(&mut self, a: &Def, b: &Def) -> Result<()> {
        let (mut x, mut y) = (a.clone(), b.clone());
        std::mem::swap(&mut x.item_order, &mut y.item_order);
        self.def_update(&x)?;
        self.def_update(&y)
    }

    /// Alphabetize (after OK): ordered by name.
    pub fn defs_alphabetize(&mut self, cat: DefCat) -> Result<()> {
        let mut list = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (cat.0,))?;
        list.sort_by(|a, b| {
            let k = |s: &str| s.to_lowercase();
            k(&a.item_name).cmp(&k(&b.item_name))
        });
        for (i, d) in list.iter_mut().enumerate() {
            d.item_order = i as i32;
            let dd = d.clone();
            self.def_update(&dd)?;
        }
        Ok(())
    }

    /// FormDefinitions_Closing: every category's item orders made 0,1,2..., then the Defs signal if anything changed.
    pub fn defs_close(&mut self, changed: bool) -> Result<()> {
        let all = self.db.select::<Def>("ORDER BY Category,ItemOrder", ())?;
        let mut fixes = vec![];
        let mut last = -1;
        let mut i = 0;
        for d in all {
            if d.category.0 != last {
                last = d.category.0;
                i = 0;
            }
            if d.item_order != i {
                let mut n = d.clone();
                n.item_order = i;
                fixes.push(n);
            }
            i += 1;
        }
        for d in &fixes {
            self.def_update(d)?;
        }
        if changed || !fixes.is_empty() {
            let mut sig = Signalod { i_type: InvalidType::Defs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// FormDefEdit's Save: the checks, then the definition saved. `hide_ok` answers the CanHideDef questions.
    pub fn def_edit_save(&mut self, e: &mut DefEdit, hide_asked_ok: bool) -> Result<Vec<String>> {
        if e.hidden && !e.is_new && !e.def.is_hidden && !hide_asked_ok {
            let asks = self.def_can_hide(&e.def, &e.opts)?;
            if !asks.is_empty() {
                return Ok(asks);
            }
        }
        if e.name.is_empty() {
            return fail("Name required.");
        }
        let v = e.value.clone();
        match e.def.category.0 {
            37 | 3 => self.validate_codes(&v, e.def.category.0 == 3)?,
            1 => {
                if v != "+" && v != "-" && v != "dp" {
                    return fail("Valid values are +, -, or dp.");
                }
            }
            4 => {
                if !["", "e", "c", "ce"].contains(&v.to_lowercase().as_str()) {
                    return fail("Valid values are blank, E, C, or CE.");
                }
            }
            31 => {
                if !v.parse::<i32>().is_ok_and(|n| n >= 0) {
                    return fail("Days Suppressed must be a valid non-negative number.");
                }
            }
            27 => {
                if !v.is_empty() && !COMM_ITEM_TYPES.contains(&v.as_str()) {
                    return fail(format!("Valid values are: {}", COMM_ITEM_TYPES.join(", ")));
                }
            }
            32 => {
                if !v.is_empty() && v != "N" {
                    return fail("Valid values are blank or N.");
                }
            }
            29 => {
                if !["", "x"].contains(&v.to_lowercase().as_str()) {
                    return fail("Valid values are blank or 'X'");
                }
                let tp = self.db.pref("TpUnearnedType")?.unwrap_or_default();
                if e.def.def_num.to_string() == tp && e.hidden {
                    let list = self.db.select::<Def>("WHERE Category = 29 ORDER BY ItemOrder", ())?;
                    let mut cand: Vec<&Def> = list.iter().filter(|x| !x.is_hidden && x.def_num != e.def.def_num && x.item_value.to_lowercase().contains('x')).collect();
                    if cand.is_empty() {
                        cand = list.iter().filter(|x| !x.is_hidden && x.def_num != e.def.def_num).collect();
                    }
                    if let Some(c) = cand.first() {
                        self.db.execute("UPDATE preference SET ValueString=? WHERE PrefName='TpUnearnedType'", (c.def_num.to_string(),))?;
                    }
                }
            }
            13 => {
                if v.chars().count() > 7 {
                    return fail("Maximum length is 7.");
                }
            }
            20 => {
                if v.chars().count() > 7 {
                    return fail("Maximum length of abbreviation is 7.");
                }
            }
            18 => {
                // FormDefEdit's ImageCats rule (only reached when the images editor is not used).
                let up = v.to_uppercase().replace(',', "");
                e.value = if up.chars().all(|c| "XPS".contains(c)) { up } else { String::new() };
            }
            _ => {}
        }
        e.def.item_name = e.name.clone();
        e.def.item_value = e.selected_value.clone();
        if e.opts.enable_value && !e.opts.is_value_def_num {
            e.def.item_value = e.value.clone();
        }
        if e.opts.enable_color {
            // 24.3 saves the color button's BackColor; an empty color reads back as the window's background.
            e.def.item_color = if e.no_color { 0 } else if e.color == 0 { WINDOW_BACK } else { e.color };
        }
        e.def.is_hidden = e.hidden;
        if e.is_new {
            let mut d = e.def.clone();
            self.def_insert(&mut d)?;
            e.def = d;
        } else {
            let d = e.def.clone();
            self.def_update(&d)?;
        }
        if e.def.category.0 == 2 {
            self.def_confirm_prefs(&e.def, e.was_num)?;
        }
        Ok(vec![])
    }

    /// FormDefEdit for a confirmation status: the "include" boxes as Load set them (the window has no way to change them
    /// here yet), written back as UpdateAutoCommExcludes / UpdateByod do, then the Prefs signal.
    fn def_confirm_prefs(&mut self, d: &Def, loaded_num: i64) -> Result<()> {
        let p = |s: &mut Session, n: &str| -> Result<i64> { Ok(s.db.pref(n)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0)) };
        let list = |s: &mut Session, n: &str| -> Result<Vec<i64>> { Ok(s.db.pref(n)?.unwrap_or_default().split(',').map(|x| x.trim().parse::<i64>().unwrap_or(0)).collect()) };
        let arrived = p(self, "AppointmentTimeArrivedTrigger")?;
        let dismissed = p(self, "AppointmentTimeDismissedTrigger")?;
        let seated = p(self, "AppointmentTimeSeatedTrigger")?;
        let triggered = loaded_num != 0 && [arrived, dismissed, seated].contains(&loaded_num);
        // Load: the include boxes from the lists (by the number the window opened with).
        let names = [
            "ApptConfirmExcludeESend", "ApptConfirmExcludeEConfirm", "ApptConfirmExcludeERemind", "ApptConfirmExcludeEThankYou", "ApptConfirmExcludeArrivalSend", "ApptConfirmExcludeArrivalResponse",
            "ApptConfirmExcludeEclipboard", "ApptConfirmExcludeGeneralMessage",
        ];
        let mut include: Vec<bool> = vec![];
        for (i, n) in names.iter().enumerate() {
            let mut l = list(self, n)?;
            // Load takes 0 out of all but the arrival response and eClipboard lists.
            if ![5, 6].contains(&i) {
                l.retain(|x| *x != 0);
            }
            include.push(!l.contains(&loaded_num));
        }
        let byod_list = list(self, "ApptConfirmByodEnabled")?;
        let mut byod = byod_list.contains(&loaded_num);
        if triggered {
            for (i, v) in include.iter_mut().enumerate() {
                if i < 7 || loaded_num != dismissed {
                    *v = false;
                }
            }
        }
        if loaded_num == arrived && loaded_num != 0 {
            byod = true;
        }
        let write = |s: &mut Session, n: &str, inc: bool| -> Result<()> {
            let mut l = list(s, n)?;
            if inc {
                l.retain(|x| *x != d.def_num);
            } else {
                l.push(d.def_num);
            }
            l.retain(|x| *x != 0);
            l.sort();
            l.dedup();
            let v = l.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            s.db.execute("UPDATE preference SET ValueString=? WHERE PrefName=?", (v, n.to_string()))?;
            Ok(())
        };
        write(self, "ApptConfirmExcludeESend", include[0])?;
        write(self, "ApptConfirmExcludeEConfirm", include[1])?;
        write(self, "ApptConfirmExcludeERemind", include[2])?;
        write(self, "ApptConfirmExcludeEThankYou", include[3])?;
        write(self, "ApptConfirmExcludeNewPatThankYou", include[3])?;
        write(self, "ApptConfirmExcludeArrivalSend", include[4])?;
        write(self, "ApptConfirmExcludeArrivalResponse", include[5])?;
        write(self, "ApptConfirmExcludeEclipboard", include[6])?;
        write(self, "ApptConfirmExcludeGeneralMessage", include[7])?;
        write(self, "ApptConfirmByodEnabled", !byod)?;
        let mut sig = Signalod { i_type: InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// ProcedureCodes.ValidateProcedureCodeEntry.
    fn validate_codes(&mut self, text: &str, allow_tooth: bool) -> Result<()> {
        let parts: Vec<&str> = text.split(',').collect();
        for p in parts {
            let (code, tooth) = if allow_tooth {
                let s: Vec<&str> = p.split('#').collect();
                if s.len() > 2 {
                    return fail("Definition contains multiple tooth numbers. Only 1 default tooth number per procedure code is allowed.");
                }
                if s.len() == 2 && !crate::chart_entry::is_valid_tooth(s[1]) {
                    return fail(format!("Definition contains invalid tooth number: {}", s[1]));
                }
                (s[0], s.get(1).copied())
            } else {
                (p, None)
            };
            let mut found = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (code.to_string(),))?;
            if found.is_empty() {
                found = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (code.trim().to_string(),))?;
                if found.is_empty() {
                    return fail(format!("Definition contains invalid procedure code: {code}"));
                }
            }
            if tooth.is_some() && found[0].treat_area != TreatmentArea::Tooth {
                return fail("Definition contains treatment area mismatch. If adding a tooth number, the treatment area for the procedure code must be tooth.");
            }
        }
        Ok(())
    }

    /// FormDefEdit's Delete (for categories that allow it, after the AutoNote question if asked).
    pub fn def_delete(&mut self, e: &DefEdit) -> Result<()> {
        let d = &e.def;
        let count_cat = self.db.rows("SELECT COUNT(*) FROM definition WHERE Category=?", (d.category.0,))?[0][0].as_i64();
        if [31, 32, 28].contains(&d.category.0) && count_cat == 1 {
            return fail("Cannot delete the last definition from this category.");
        }
        let n = d.def_num;
        let mut checks: Vec<String> = vec![];
        match d.category.0 {
            31 => {
                checks.push(format!("SELECT COUNT(*) FROM securitylog WHERE DefNum={n}"));
                checks.push(format!("SELECT COUNT(*) FROM claim WHERE CustomTracking={n}"));
            }
            43 => checks.push(format!("SELECT COUNT(*) FROM claimtracking WHERE TrackingErrorDefNum={n}")),
            32 => checks.push(format!("SELECT COUNT(*) FROM claimpayment WHERE PayType={n}")),
            28 => checks.push(format!("SELECT COUNT(*) FROM supply WHERE Category={n}")),
            37 => {}
            41 => {
                self.db.execute(&format!("UPDATE autonote SET Category=0 WHERE Category={n}"), ())?;
                let kids = self.db.select::<Def>("WHERE Category = 41 AND ItemValue = ?", (n.to_string(),))?;
                for k in kids {
                    let mut c = k.clone();
                    c.item_value = String::new();
                    self.def_update(&c)?;
                }
                checks.push(format!("SELECT COUNT(*) FROM autonote WHERE Category={n}"));
            }
            42 | 51 => {
                if count_cat <= 1 {
                    return fail("NOT Allowed to delete the last def of this type.");
                }
            }
            _ => return fail("NOT Allowed to delete this type of def."),
        }
        for c in checks {
            if self.db.rows(&c, ())?[0][0].as_i64() != 0 {
                return fail("Def is in use.  Not allowed to delete.");
            }
        }
        self.db.execute("DELETE FROM definition WHERE DefNum=?", (n,))?;
        self.db.execute("UPDATE definition SET ItemOrder=ItemOrder-1 WHERE Category=? AND ItemOrder > ?", (d.category.0, d.item_order))?;
        if d.category.0 == 41 {
            let mut sig = Signalod { i_type: InvalidType::AutoNotes, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// Whether the AutoNote delete question must be asked first.
    pub fn def_delete_needs_question(&mut self, e: &DefEdit) -> Result<bool> {
        Ok(e.def.category.0 == 41 && self.db.rows("SELECT COUNT(*) FROM autonote WHERE Category=?", (e.def.def_num,))?[0][0].as_i64() != 0)
    }

    /// FormDefEdit_Load.
    pub fn def_edit_open(&mut self, d: Def, o: &CatOptions, is_new: bool) -> Result<DefEdit> {
        let parent_name = if o.is_value_def_num {
            let n: i64 = d.item_value.trim().parse().unwrap_or(0);
            if n > 0 { self.db.select_one::<Def>(n)?.map(|x| x.item_name).unwrap_or_default() } else { String::new() }
        } else {
            String::new()
        };
        let value = if o.is_value_def_num { parent_name } else if o.show_item_order_in_value { d.item_order.to_string() } else { d.item_value.clone() };
        let mut value_label = o.value_text.clone();
        let mut value_visible = o.enable_value;
        if d.category.0 == 1 && !is_new {
            value_label = "Not allowed to change type after an adjustment is created.".into();
            value_visible = false;
        }
        if d.category.0 == 4 {
            value_label = "E=Email bill, C=Collection, CE=Collection Excluded".into();
        }
        if d.category.0 == 29 {
            value_label = "X=Do Not Show in Account or on Reports".into();
        }
        if o.is_value_def_num {
            value_label = "Parent Category: use the ... button to choose a parent.".into();
        }
        let hidden_locked = !o.can_edit_name && (!d.is_hidden || (d.category.0 == 0 && d.item_name == "Received Pre-Auth"));
        Ok(DefEdit {
            name: d.item_name.clone(),
            value,
            selected_value: d.item_value.clone(),
            color: d.item_color,
            no_color: o.show_no_color && d.item_color == 0,
            hidden: d.is_hidden,
            value_label,
            value_visible,
            hidden_locked,
            was_num: d.def_num,
            opts: o.clone(),
            is_new,
            def: d,
        })
    }

    /// The parents an auto note category may have (FormDefinitionPicker): the category's other definitions.
    pub fn def_parent_choices(&mut self, d: &Def) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (d.category.0,))?.into_iter().filter(|x| x.def_num != d.def_num).collect())
    }

    /// FormDefEditBlockout's OK.
    pub fn def_blockout_save(&mut self, d: &mut Def, is_new: bool, name: &str, dont_copy: bool, no_schedule: bool, hidden: bool, color: i32) -> Result<()> {
        if name.is_empty() {
            return fail("Name required.");
        }
        d.item_name = name.into();
        let mut v = vec![];
        if dont_copy {
            v.push("DC");
        }
        if no_schedule {
            v.push("NS");
        }
        d.item_value = v.join(",");
        d.is_hidden = hidden;
        d.item_color = color;
        if is_new { self.def_insert(d) } else { self.def_update(d) }
    }

    /// FormDefEditImages' Save. `flags` are the usage letters chosen. Returns a question to ask first (the task
    /// attachment category, Yes/No; or the in-use warning, OK/Cancel) unless `answered`.
    pub fn def_image_save(&mut self, d: &mut Def, is_new: bool, name: &str, flags: &str, hidden: bool, answered: bool) -> Result<Option<String>> {
        let task_cat: i64 = self.db.pref("TaskAttachmentCategory")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        if !answered {
            if task_cat != 0 && d.def_num == task_cat && !flags.contains('Y') {
                return Ok(Some("This image category is currently being used to store task attachments. You will have to select a new image category in Setup->Tasks to continue using task attachments. Continue?".into()));
            }
            if hidden && self.def_in_use(d)? {
                return Ok(Some("Warning: This definition is currently in use within the program.".into()));
            }
        } else if task_cat != 0 && d.def_num == task_cat && !flags.contains('Y') {
            self.db.execute("UPDATE preference SET ValueString='0' WHERE PrefName='TaskAttachmentCategory'", ())?;
        }
        if name.is_empty() {
            return fail("Name required.");
        }
        d.item_name = name.into();
        let order = "XMFLPSTRACBUYN";
        d.item_value = order.chars().filter(|c| flags.contains(*c)).collect();
        d.is_hidden = hidden;
        if is_new { self.def_insert(d)? } else { self.def_update(d)? }
        Ok(None)
    }
}

/// The image usage letters that only one... can't be combined: checking one clears the others (FormDefEditImages).
pub const IMAGE_EXCLUSIVE: &str = "PSTRACBUYN";

/// FormODBase's background color, which a color button showing "no color" reports as its BackColor.
pub const WINDOW_BACK: i32 = -197122;

/// Defs.NeedOneUnhidden.
pub fn need_one_unhidden(c: DefCat) -> bool {
    [1, 2, 3, 4, 25, 31, 40, 36, 27, 23, 16, 18, 49, 24, 10, 29, 26, 11, 30, 35, 13, 33, 20].contains(&c.0)
}

/// FormDefEdit's fields.
#[derive(Clone, Debug)]
pub struct DefEdit {
    pub def: Def,
    pub opts: CatOptions,
    pub is_new: bool,
    pub name: String,
    pub value: String,
    /// ItemValue kept when the value is chosen with ... (parent category) or not editable.
    pub selected_value: String,
    pub color: i32,
    pub no_color: bool,
    pub hidden: bool,
    pub value_label: String,
    pub value_visible: bool,
    pub hidden_locked: bool,
    /// The definition's number when the window opened (0 for a new one).
    pub was_num: i64,
}
