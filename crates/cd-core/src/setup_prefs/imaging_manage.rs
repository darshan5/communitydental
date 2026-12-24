//! Imaging - General, Manage - General, Billing Statements, Ortho, Server Connections - General and Experimental
//! (UserControlImagingGeneral, ManageGeneral, ManageBillingStatements, Ortho, ServerConnections, ExperimentalPrefs).
use super::main_misc::NumBox;
use super::{g15, parse_double, pin_bool, pin_long, stop, KeyPick, PrefsWindow, Saver};
use crate::{Result, Session};
use cd_model::*;

/// EraAutomationMode without UseGlobal (that one is only for a carrier's override).
pub const ERA_AUTOMATION: &[(i64, &str)] = &[(1, "Review All"), (2, "Semi-automatic"), (3, "Fully-automatic")];
/// AccountingSoftware. The first is this program's own accounting.
pub const ACCOUNTING_SOFTWARE: &[(i64, &str)] = &[(0, "This program"), (1, "QuickBooks"), (2, "QuickBooks Online")];
/// EnumEraAutoPostWriteOff.
pub const ERA_WRITEOFF: &[(i64, &str)] = &[(0, "Primary from ERA"), (1, "Always"), (2, "Primary from Plan")];
pub const DAYS_OF_WEEK: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
pub const ACCOUNT_NUMBERS: [&str; 2] = ["PatNum", "ChartNumber"];

/// A list of enum values (UI.ComboBox with AddListEnum / SetSelectedEnum / GetSelected): a stored value the list
/// doesn't hold selects nothing, and nothing selected gives 0 (default(T)).
#[derive(Clone, Debug, Default)]
pub struct EnumPick {
    pub items: Vec<(i64, String)>,
    pub sel: Option<usize>,
}

impl EnumPick {
    pub fn new(items: &[(i64, &str)], v: i64) -> Self {
        let items: Vec<(i64, String)> = items.iter().map(|(k, t)| (*k, t.to_string())).collect();
        let sel = items.iter().position(|c| c.0 == v);
        EnumPick { items, sel }
    }

    pub fn get(&self) -> i64 {
        self.sel.map_or(0, |i| self.items[i].0)
    }

    pub fn text(&self) -> String {
        self.sel.map_or(String::new(), |i| self.items[i].1.clone())
    }
}

/// A 24.3 three-state box for a YN preference: None is the middle (unknown) state.
pub type Tri = Option<bool>;

/// PrefC.GetYNCheckState.
pub fn yn_state(raw: &str) -> Tri {
    match pin_long(raw) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// Prefs.UpdateYN(CheckState).
fn yn_value(t: Tri) -> i64 {
    match t {
        Some(true) => 1,
        Some(false) => 2,
        None => 0,
    }
}

/// A ValidDouble box: blank is zero; otherwise a number within the range.
#[derive(Clone, Debug, Default)]
pub struct DoubleBox {
    pub text: String,
    pub min: f64,
    pub max: f64,
}

impl DoubleBox {
    pub fn is_valid(&self) -> bool {
        if self.text.is_empty() {
            return !(0.0 < self.min || 0.0 > self.max);
        }
        matches!(parse_double(&self.text), Some(v) if v <= self.max && v >= self.min)
    }

    pub fn error(&self) -> String {
        if self.is_valid() {
            return String::new();
        }
        match parse_double(&self.text) {
            _ if self.text.is_empty() => "Zero or blank is not allowed.".into(),
            None => "Must be a number. No letters or symbols allowed".into(),
            Some(v) if v > self.max => format!("Number must be less than or equal to {}", g15(self.max)),
            Some(_) => format!("Number must be greater than or equal to {}", g15(self.min)),
        }
    }

    fn value(&self) -> f64 {
        if self.text.is_empty() { 0.0 } else { parse_double(&self.text).unwrap_or(0.0) }
    }
}

/// float.ToString() in .NET Framework, en-US: 7 significant digits.
pub fn g7(x: f32) -> String {
    super::gn(x as f64, 7)
}

/// The Imaging - General page.
#[derive(Clone, Debug, Default)]
pub struct ImagingGeneral {
    pub import_folder: String,
    pub auto_import_folder: String,
    pub pdf_launch_window: bool,
    pub uses_old_2020: bool,
    pub image_category: i64,
    pub image_category_text: String,
    pub video_category: i64,
    pub video_category_text: String,
    pub units: String,
    pub scale: DoubleBox,
    pub decimals: NumBox,
    pub order_descending: bool,
    /// The old interface preference changed on Save: 24.3 closes the program.
    pub do_swap: bool,
}

/// The Manage - General page.
#[derive(Clone, Debug, Default)]
pub struct ManageGeneral {
    pub claims_received_days: NumBox,
    /// -1 when nothing is selected.
    pub overtime_first_day: i64,
    pub adp_includes_name: bool,
    pub claims_send_validate: bool,
    pub schedule_select_all: bool,
    pub allow_break: bool,
    pub era_allow_total: bool,
    pub claim_payment_batch_only: bool,
    pub era_one_claim_per_page: bool,
    pub era_wo_perc_copay: bool,
    pub show_auto_deposit: bool,
    pub era_automation: EnumPick,
    pub deposit_software: EnumPick,
    pub rx_hide_no_dea: bool,
    pub invoice_attachments_in_db: bool,
    pub era_writeoff: EnumPick,
    pub time_card_local: bool,
    pub era_chk: KeyPick,
    pub era_ach: KeyPick,
    pub era_fwt: KeyPick,
    pub era_default: KeyPick,
    pub carc_codes: String,
}

/// The Billing Statements page.
#[derive(Clone, Debug, Default)]
pub struct ManageBilling {
    pub return_address: bool,
    pub show_notes: bool,
    pub show_adj_notes: bool,
    pub proc_breakdown: bool,
    /// 0 PatNum, 1 ChartNumber.
    pub use_chart_num: i64,
    pub alphabetically: bool,
    pub alphabetically_visible: bool,
    pub calc_due_date: NumBox,
    pub bill_in_advance: NumBox,
    /// BillingElectBatchMax (shared).
    pub batch_max: NumBox,
    pub intermingle: bool,
}

/// The Ortho page.
#[derive(Clone, Debug, Default)]
pub struct Ortho {
    pub show_in_chart: bool,
    pub enabled: bool,
    pub case_info_in_chart: bool,
    pub claim_mark_as_ortho: bool,
    pub claim_use_date_placement: bool,
    pub debond_sets_months: bool,
    pub months_treat: NumBox,
    pub appt_show_ortho_chart: bool,
    pub auto_proc: i64,
    pub auto_proc_text: String,
    pub consolidate_ins_pay: bool,
    /// The placement procedures (CodeNum, code shown).
    pub placement: Vec<(i64, String)>,
    pub banding_codes: String,
    pub visit_codes: String,
    pub debond_codes: String,
    pub chart_logging: bool,
}

/// The Server Connections - General page: the read-only server.
#[derive(Clone, Debug, Default)]
pub struct ServerConnections {
    pub use_read_only: bool,
    pub direct: bool,
    pub server: String,
    pub database: String,
    pub user: String,
    pub uri: String,
    pub ssl_ca: String,
    /// The settings changed in a save (the Changed flag, kept across saves of one window).
    pub changed: bool,
}

/// The Experimental page.
#[derive(Clone, Debug, Default)]
pub struct Experimental {
    pub aging_proc_lifo: Tri,
}

/// MountDefs.GetScale / GetDecimals / GetScaleUnits.
fn scale_parts(v: &str) -> (f32, i32, String) {
    let parts: Vec<&str> = v.split(' ').collect();
    let scale = parts.first().filter(|s| !s.is_empty()).map(|s| parse_double(s).unwrap_or(0.0) as f32).unwrap_or(0.0);
    let decimals = parts.get(1).map(|s| if s.is_empty() { 0 } else { s.trim().parse().unwrap_or(0) }).unwrap_or(0);
    let units = if parts.len() == 3 { parts[2].to_string() } else { String::new() };
    (scale, decimals, units)
}

impl Session {
    pub(super) fn prefs_fill_imaging_manage(&mut self, w: &mut PrefsWindow) -> Result<()> {
        let pw = w.clone();
        let b = |n: &str| pw.bool(n);
        // Imaging
        let (scale, decimals, units) = scale_parts(pw.raw("ImagingDefaultScaleValue"));
        let mut dec = NumBox::new(0, 20, true);
        dec.set(decimals);
        let image_category = pw.long("ImageCategoryDefault");
        let video_category = pw.long("VideoImageCategoryDefault");
        w.imaging = ImagingGeneral {
            import_folder: pw.raw("DefaultImageImportFolder").into(),
            auto_import_folder: pw.raw("AutoImportFolder").into(),
            pdf_launch_window: b("PdfLaunchWindow"),
            uses_old_2020: b("ImagesModuleUsesOld2020"),
            image_category,
            image_category_text: self.prefs_def_cat_name(DefCat::ImageCats, image_category)?,
            video_category,
            video_category_text: self.prefs_def_cat_name(DefCat::ImageCats, video_category)?,
            units,
            // Value=float: the float widened to a double, then double.ToString().
            scale: DoubleBox { text: g15(scale as f64), min: -100000000.0, max: 100000000.0 },
            decimals: dec,
            order_descending: b("ImagingOrderDescending"),
            do_swap: false,
        };
        // Manage - General
        let zero_days = pw.long("ClaimPaymentNoShowZeroDate");
        let mut days = NumBox::new(1, 50000, false);
        if zero_days >= 0 {
            days.text = (zero_days + 1).to_string();
        }
        let pay_types: Vec<super::Choice> =
            std::iter::once((0, "None".to_string())).chain(self.prefs_def_rows(DefCat::InsurancePaymentType, true)?.into_iter().map(|d| (d.0, d.1))).collect();
        let mut m = ManageGeneral {
            claims_received_days: days,
            overtime_first_day: super::sel(pw.long("TimeCardOvertimeFirstDayOfWeek"), 7),
            adp_includes_name: b("TimeCardADPExportIncludesName"),
            claims_send_validate: b("ClaimsSendWindowValidatesOnLoad"),
            schedule_select_all: b("ScheduleProvEmpSelectAll"),
            allow_break: b("ClockEventAllowBreak"),
            era_allow_total: b("EraAllowTotalPayments"),
            claim_payment_batch_only: b("ClaimPaymentBatchOnly"),
            era_one_claim_per_page: b("EraPrintOneClaimPerPage"),
            era_wo_perc_copay: b("EraIncludeWOPercCoPay"),
            show_auto_deposit: b("ShowAutoDeposit"),
            era_automation: EnumPick::new(ERA_AUTOMATION, pw.long("EraAutomationBehavior")),
            deposit_software: EnumPick::new(ACCOUNTING_SOFTWARE, pw.long("AccountingSoftware")),
            rx_hide_no_dea: b("RxHideProvsWithoutDEA"),
            invoice_attachments_in_db: b("AccountingInvoiceAttachmentsSaveInDatabase"),
            era_writeoff: EnumPick::new(ERA_WRITEOFF, pw.long("EraAutoPostWriteOff")),
            time_card_local: b("LocalTimeOverridesServerTime"),
            era_chk: KeyPick::new(pay_types.clone()),
            era_ach: KeyPick::new(pay_types.clone()),
            era_fwt: KeyPick::new(pay_types.clone()),
            era_default: KeyPick::new(pay_types),
            carc_codes: pw.raw("EraNoAutoProcessCarcCodes").into(),
        };
        self.prefs_set_def(&mut m.era_chk, pw.long("EraChkPaymentType"))?;
        self.prefs_set_def(&mut m.era_ach, pw.long("EraAchPaymentType"))?;
        self.prefs_set_def(&mut m.era_fwt, pw.long("EraFwtPaymentType"))?;
        self.prefs_set_def(&mut m.era_default, pw.long("EraDefaultPaymentType"))?;
        w.manage = m;
        // Billing Statements
        let mut due = NumBox::new(0, 255, false);
        if pw.long("StatementsCalcDueDate") != -1 {
            due.text = pw.long("StatementsCalcDueDate").to_string();
        }
        let mut advance = NumBox::new(0, 255, true);
        advance.text = pw.long("PayPlansBillInAdvanceDays").to_string();
        let mut batch = NumBox::new(0, 255, true);
        batch.set(pin_long(pw.sync_raw("BillingElectBatchMax")) as i32);
        w.billing = ManageBilling {
            return_address: b("StatementShowReturnAddress"),
            show_notes: b("StatementShowNotes"),
            show_adj_notes: b("StatementShowAdjNotes"),
            proc_breakdown: b("StatementShowProcBreakdown"),
            use_chart_num: if b("StatementAccountsUseChartNumber") { 1 } else { 0 },
            alphabetically: b("PrintStatementsAlphabetically"),
            alphabetically_visible: pw.clinics,
            calc_due_date: due,
            bill_in_advance: advance,
            batch_max: batch,
            intermingle: b("IntermingleFamilyDefault"),
        };
        // Ortho
        let mut months = NumBox::new(0, 255, false);
        months.text = (pw.long("OrthoDefaultMonthsTreat") as u8).to_string();
        let auto_proc = pw.long("OrthoAutoProcCodeNum");
        let mut placement = vec![];
        let list = pw.raw("OrthoPlacementProcsList").to_string();
        if !list.is_empty() {
            for n in list.split(',') {
                let num = pin_long(n);
                placement.push((num, self.prefs_proc_code(num)?));
            }
        }
        w.ortho = Ortho {
            show_in_chart: b("OrthoShowInChart"),
            enabled: b("OrthoEnabled"),
            case_info_in_chart: b("OrthoCaseInfoInOrthoChart"),
            claim_mark_as_ortho: b("OrthoClaimMarkAsOrtho"),
            claim_use_date_placement: b("OrthoClaimUseDatePlacement"),
            debond_sets_months: b("OrthoDebondProcCompletedSetsMonthsTreat"),
            months_treat: months,
            appt_show_ortho_chart: b("ApptModuleShowOrthoChartItem"),
            auto_proc,
            auto_proc_text: self.prefs_proc_code(auto_proc)?,
            consolidate_ins_pay: b("OrthoInsPayConsolidated"),
            placement,
            banding_codes: pw.raw("OrthoBandingCodes").into(),
            visit_codes: pw.raw("OrthoVisitCodes").into(),
            debond_codes: pw.raw("OrthoDebondCodes").into(),
            chart_logging: b("OrthoChartLoggingOn"),
        };
        // Server Connections
        let uri = pw.raw("ReadOnlyServerURI").to_string();
        w.servers = ServerConnections {
            use_read_only: !pw.raw("ReadOnlyServerCompName").is_empty() || !uri.is_empty(),
            direct: uri.is_empty(),
            server: pw.raw("ReadOnlyServerCompName").into(),
            database: pw.raw("ReadOnlyServerDbName").into(),
            user: pw.raw("ReadOnlyServerMySqlUser").into(),
            uri,
            ssl_ca: pw.raw("ReadOnlyServerSslCa").into(),
            changed: false,
        };
        w.experimental = Experimental { aging_proc_lifo: yn_state(pw.raw("AgingProcLifo")) };
        Ok(())
    }

    /// Defs.GetName(cat, num): blank for 0 or a definition the category doesn't hold.
    pub(crate) fn prefs_def_cat_name(&mut self, cat: DefCat, num: i64) -> Result<String> {
        if num == 0 {
            return Ok(String::new());
        }
        Ok(self.db.select::<Def>("WHERE Category = ? AND DefNum = ?", (cat.0, num))?.into_iter().next().map(|d| d.item_name).unwrap_or_default())
    }

    /// ProcedureCodes.GetStringProcCode / GetProcCode(..).ProcCode: blank for 0 or a missing code.
    pub(crate) fn prefs_proc_code(&mut self, num: i64) -> Result<String> {
        if num == 0 {
            return Ok(String::new());
        }
        Ok(self.db.select_one::<ProcedureCode>(num)?.map(|c| c.proc_code).unwrap_or_default())
    }

    /// The image category pickers' rows: every image category (DefNum, name, value, hidden).
    pub fn prefs_image_cat_rows(&mut self) -> Result<Vec<super::account2::DefRow>> {
        self.prefs_def_rows(DefCat::ImageCats, false)
    }

    /// A procedure code picked for the ortho auto procedure.
    pub fn prefs_ortho_auto_proc(&mut self, w: &mut PrefsWindow, code_num: i64) -> Result<()> {
        w.ortho.auto_proc = code_num;
        w.ortho.auto_proc_text = self.prefs_proc_code(code_num)?;
        Ok(())
    }

    /// A procedure code added to the placement procedures.
    pub fn prefs_ortho_add_placement(&mut self, w: &mut PrefsWindow, code_num: i64) -> Result<()> {
        let code = self.prefs_proc_code(code_num)?;
        w.ortho.placement.push((code_num, code));
        Ok(())
    }
}

/// Delete in the placement list: each selected row's code comes out once (List.Remove of its CodeNum; a missing
/// code's row is CodeNum 0).
pub fn ortho_delete_placement(o: &mut Ortho, selected: &[usize]) {
    let nums: Vec<i64> = selected.iter().filter_map(|i| o.placement.get(*i)).map(|p| if p.1.is_empty() { 0 } else { p.0 }).collect();
    for n in nums {
        if let Some(i) = o.placement.iter().position(|p| p.0 == n) {
            o.placement.remove(i);
        }
    }
}

pub const ORTHO_DELETE_QUESTION: &str = "Are you sure you want to delete the selected items?";
pub const ORTHO_SELECT_FIRST: &str = "Select an item to delete.";
pub const IMAGING_SWAP_NOTICE: &str = "The entire program will need to close to reset imaging. All other instances connected to this database should be manually closed before changing this setting.";
pub const QBO_NOT_ENABLED: &str = "QuickBooks Online must be enabled in Program Links before it can be selected as your Deposit Software.";
pub const PAT_CLONE_RESTART: &str = "You will need to restart the program for this change to take effect.";

/// "Use old Imaging module interface" clicked: the notice when it differs from the preference.
pub fn imaging_old_clicked(w: &PrefsWindow) -> Option<&'static str> {
    (w.bool("ImagesModuleUsesOld2020") != w.imaging.uses_old_2020).then_some(IMAGING_SWAP_NOTICE)
}

/// The deposit software picked: QuickBooks Online needs its program link enabled, else the list goes back to the
/// preference with a notice.
impl Session {
    pub fn prefs_deposit_software_picked(&mut self, w: &mut PrefsWindow, index: usize) -> Result<Option<&'static str>> {
        w.manage.deposit_software.sel = Some(index);
        if w.manage.deposit_software.get() == 2 {
            let on = self.db.rows("SELECT Enabled FROM program WHERE ProgName = 'QuickBooksOnline'", ())?.first().map(|r| r[0].as_i64() != 0).unwrap_or(false);
            if !on {
                let v = w.long("AccountingSoftware");
                // SetSelected(int): the index of the stored value.
                w.manage.deposit_software.sel = usize::try_from(v).ok().filter(|i| *i < w.manage.deposit_software.items.len());
                return Ok(Some(QBO_NOT_ENABLED));
            }
        }
        Ok(None)
    }
}

/// Leaving the statements-per-batch box (textBillingElectBatchMax_Validating), on either page that has it.
pub fn batch_max_validating(w: &mut PrefsWindow, b: NumBox) -> Option<&'static str> {
    if !b.is_valid() {
        return Some("Please fix data entry errors first.");
    }
    w.synced.insert("BillingElectBatchMax".into(), b.value().to_string());
    super::fill_synced3(w);
    None
}

/// The Patient Clone box on Ortho clicked.
pub fn ortho_pat_clone_clicked(w: &mut PrefsWindow, on: bool) {
    w.set_sync_bool("ShowFeaturePatientClone", on);
    super::fill_synced3(w);
}

/// SaveImagingGeneral.
pub(super) fn save_imaging(sv: &mut Saver, m: &mut ImagingGeneral) -> Result<bool> {
    if !m.scale.is_valid() || !m.decimals.is_valid() {
        return stop("Please fix data entry errors first.");
    }
    let mut c = false;
    c |= sv.string("DefaultImageImportFolder", &m.import_folder)?;
    c |= sv.string("AutoImportFolder", &m.auto_import_folder)?;
    c |= sv.bool("PdfLaunchWindow", m.pdf_launch_window)?;
    c |= sv.long("ImageCategoryDefault", m.image_category)?;
    c |= sv.long("VideoImageCategoryDefault", m.video_category)?;
    let mut v = format!("{} {}", g7(m.scale.value() as f32), m.decimals.value());
    if !m.units.is_empty() {
        v += &format!(" {}", m.units);
    }
    c |= sv.string("ImagingDefaultScaleValue", &v)?;
    c |= sv.bool("ImagingOrderDescending", m.order_descending)?;
    if sv.bool("ImagesModuleUsesOld2020", m.uses_old_2020)? {
        c = true;
        m.do_swap = true;
    }
    Ok(c)
}

/// SaveManageGeneral.
pub(super) fn save_manage(sv: &mut Saver, m: &ManageGeneral) -> Result<bool> {
    if !m.claims_received_days.is_valid() {
        return stop("Show claims received after days must be a positive integer (max 50,000) or blank.");
    }
    let mut c = false;
    c |= sv.long("TimeCardOvertimeFirstDayOfWeek", m.overtime_first_day)?;
    c |= sv.bool("TimeCardADPExportIncludesName", m.adp_includes_name)?;
    c |= sv.bool("ClaimsSendWindowValidatesOnLoad", m.claims_send_validate)?;
    c |= sv.bool("ScheduleProvEmpSelectAll", m.schedule_select_all)?;
    c |= sv.bool("ClockEventAllowBreak", m.allow_break)?;
    c |= sv.bool("EraAllowTotalPayments", m.era_allow_total)?;
    let days = if m.claims_received_days.text.is_empty() { -1 } else { m.claims_received_days.value() as i64 - 1 };
    c |= sv.long("ClaimPaymentNoShowZeroDate", days)?;
    c |= sv.bool("ClaimPaymentBatchOnly", m.claim_payment_batch_only)?;
    c |= sv.bool("EraPrintOneClaimPerPage", m.era_one_claim_per_page)?;
    c |= sv.bool("EraIncludeWOPercCoPay", m.era_wo_perc_copay)?;
    c |= sv.bool("ShowAutoDeposit", m.show_auto_deposit)?;
    c |= sv.long("EraAutomationBehavior", m.era_automation.get())?;
    c |= sv.long("AccountingSoftware", m.deposit_software.get())?;
    c |= sv.bool("RxHideProvsWithoutDEA", m.rx_hide_no_dea)?;
    c |= sv.bool("AccountingInvoiceAttachmentsSaveInDatabase", m.invoice_attachments_in_db)?;
    c |= sv.long("EraChkPaymentType", m.era_chk.get())?;
    c |= sv.long("EraAchPaymentType", m.era_ach.get())?;
    c |= sv.long("EraFwtPaymentType", m.era_fwt.get())?;
    c |= sv.long("EraDefaultPaymentType", m.era_default.get())?;
    c |= sv.long("EraAutoPostWriteOff", m.era_writeoff.get())?;
    c |= sv.bool("LocalTimeOverridesServerTime", m.time_card_local)?;
    c |= sv.string("EraNoAutoProcessCarcCodes", &m.carc_codes)?;
    Ok(c)
}

/// SaveManageBillingStatements.
pub(super) fn save_billing(sv: &mut Saver, m: &ManageBilling) -> Result<bool> {
    if !m.calc_due_date.is_valid() | !m.bill_in_advance.is_valid() | !m.batch_max.is_valid() {
        return stop("Please fix data entry errors first.");
    }
    let mut c = false;
    c |= sv.bool("StatementShowReturnAddress", m.return_address)?;
    c |= sv.bool("StatementShowNotes", m.show_notes)?;
    c |= sv.bool("StatementShowAdjNotes", m.show_adj_notes)?;
    c |= sv.bool("StatementShowProcBreakdown", m.proc_breakdown)?;
    c |= sv.bool("StatementAccountsUseChartNumber", m.use_chart_num == 1)?;
    c |= sv.long("PayPlansBillInAdvanceDays", pin_long(&m.bill_in_advance.text))?;
    c |= sv.bool("IntermingleFamilyDefault", m.intermingle)?;
    c |= sv.bool("PrintStatementsAlphabetically", m.alphabetically)?;
    let due = if m.calc_due_date.text.is_empty() { -1 } else { pin_long(&m.calc_due_date.text) };
    c |= sv.long("StatementsCalcDueDate", due)?;
    Ok(c)
}

/// SaveOrtho. The Patient Clone notice (when the shared preference differs from the box) is the second value.
pub(super) fn save_ortho(sv: &mut Saver, o: &Ortho, pat_clone: bool) -> Result<(bool, bool)> {
    if !o.months_treat.is_valid() {
        return stop("Default months treatment must be between 0 and 255 months.");
    }
    let notice = pin_bool(&sv.cur("ShowFeaturePatientClone")) != pat_clone;
    let mut c = false;
    c |= sv.bool("OrthoShowInChart", o.show_in_chart)?;
    c |= sv.bool("OrthoEnabled", o.enabled)?;
    c |= sv.bool("OrthoCaseInfoInOrthoChart", o.case_info_in_chart)?;
    c |= sv.bool("OrthoClaimMarkAsOrtho", o.claim_mark_as_ortho)?;
    c |= sv.bool("OrthoClaimUseDatePlacement", o.claim_use_date_placement)?;
    c |= sv.bool("OrthoDebondProcCompletedSetsMonthsTreat", o.debond_sets_months)?;
    c |= sv.long("OrthoDefaultMonthsTreat", pin_long(&o.months_treat.text) as u8 as i64)?;
    c |= sv.bool("ApptModuleShowOrthoChartItem", o.appt_show_ortho_chart)?;
    c |= sv.long("OrthoAutoProcCodeNum", o.auto_proc)?;
    c |= sv.bool("OrthoInsPayConsolidated", o.consolidate_ins_pay)?;
    let list = o.placement.iter().map(|p| p.0.to_string()).collect::<Vec<_>>().join(",");
    c |= sv.string("OrthoPlacementProcsList", &list)?;
    c |= sv.string("OrthoBandingCodes", &o.banding_codes)?;
    c |= sv.string("OrthoVisitCodes", &o.visit_codes)?;
    c |= sv.string("OrthoDebondCodes", &o.debond_codes)?;
    c |= sv.bool("OrthoChartLoggingOn", o.chart_logging)?;
    Ok((c, notice))
}

/// SaveServerConnections. The password is kept as stored: its encryption is not built here, so the direct
/// connection's password hash is written back unchanged.
pub(super) fn save_servers(sv: &mut Saver, m: &mut ServerConnections) -> Result<bool> {
    let mut c = false;
    let hash = sv.cur("ReadOnlyServerMySqlPassHash");
    let (server, db, user, pass, uri, ssl) = if !m.use_read_only {
        ("", "", "", "", "", "")
    } else if m.direct {
        (m.server.as_str(), m.database.as_str(), m.user.as_str(), hash.as_str(), "", m.ssl_ca.as_str())
    } else {
        ("", "", "", "", m.uri.as_str(), "")
    };
    c |= sv.string("ReadOnlyServerCompName", server)?;
    c |= sv.string("ReadOnlyServerDbName", db)?;
    c |= sv.string("ReadOnlyServerMySqlUser", user)?;
    c |= sv.string("ReadOnlyServerMySqlPassHash", pass)?;
    if m.use_read_only && !m.direct {
        // The middle tier branch writes the certificate before the address.
        c |= sv.string("ReadOnlyServerSslCa", ssl)?;
        c |= sv.string("ReadOnlyServerURI", uri)?;
    } else {
        c |= sv.string("ReadOnlyServerURI", uri)?;
        c |= sv.string("ReadOnlyServerSslCa", ssl)?;
    }
    m.changed |= c;
    Ok(c)
}

/// SaveExperimentalPrefs.
pub(super) fn save_experimental(sv: &mut Saver, m: &Experimental) -> Result<bool> {
    sv.long("AgingProcLifo", yn_value(m.aging_proc_lifo))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_value_round_trip() {
        assert_eq!(scale_parts("0 0"), (0.0, 0, String::new()));
        assert_eq!(scale_parts("12.5 2 mm"), (12.5, 2, "mm".into()));
        // Units with a space are lost on opening, as in 24.3.
        assert_eq!(scale_parts("1 2 a b").2, "");
        assert_eq!(g7(0.1), "0.1");
        assert_eq!(g15(0.1f32 as f64), "0.100000001490116");
        assert_eq!(g7(12345678.0), "1.234568E+07");
    }

    #[test]
    fn yn_states() {
        assert_eq!(yn_state("1"), Some(true));
        assert_eq!(yn_state("2"), Some(false));
        assert_eq!(yn_state("0"), None);
        assert_eq!(yn_state("7"), None);
        assert_eq!(yn_value(None), 0);
    }
}
