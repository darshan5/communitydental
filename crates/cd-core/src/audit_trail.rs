//! Tools > Audit Trail (FormAudit): the security log filtered by dates, permission, patient (with merged patients),
//! user and source, newest rows kept up to the row limit, entries whose hash does not match shown in red; Print.
use crate::format::{date_time, name_lf, short_date, short_date_raw, short_time};
use crate::grid_print::{ColAlign, GridPrint};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::Duration;
use std::cmp::Ordering;

// 24.3's EnumPermType: the permissions with an audit trail (GroupPermissions.HasAuditTrail outside the distributor),
// and every name by value.
pub(crate) const AUDIT_PERMS: &[&str] = &[
    "FamilyModule",
    "AccountModule",
    "TPModule",
    "ChartModule",
    "ImagingModule",
    "Setup",
    "RxCreate",
    "ProcComplEdit",
    "ChooseDatabase",
    "Schedules",
    "Blockouts",
    "ClaimSentEdit",
    "PaymentCreate",
    "PaymentEdit",
    "AdjustmentCreate",
    "AdjustmentEdit",
    "UserQuery",
    "Reports",
    "ProcComplCreate",
    "SecurityAdmin",
    "AppointmentCreate",
    "AppointmentMove",
    "AppointmentEdit",
    "Backup",
    "DepositSlips",
    "AccountingEdit",
    "AccountingCreate",
    "Accounting",
    "InsPayCreate",
    "InsPayEdit",
    "TreatPlanEdit",
    "ReportProdInc",
    "TimecardDeleteEntry",
    "SheetEdit",
    "CommlogEdit",
    "ImageDelete",
    "PerioEdit",
    "ProcDelete",
    "ProviderEdit",
    "ReferralAdd",
    "InsPlanChangeSubsc",
    "RefAttachAdd",
    "RefAttachDelete",
    "CarrierCreate",
    "AutoNoteQuickNoteEdit",
    "Billing",
    "ProblemDefEdit",
    "ProcFeeEdit",
    "InsPlanChangeCarrierName",
    "TaskNoteEdit",
    "Printing",
    "MedicalInfoViewed",
    "PatProblemListEdit",
    "PatMedicationListEdit",
    "PatAllergyListEdit",
    "RxEdit",
    "OrthoChartEditFull",
    "PatientFieldEdit",
    "TreatPlanDiscountEdit",
    "UserLogOnOff",
    "TaskEdit",
    "EmailSend",
    "WebMailSend",
    "InsPlanChangeAssign",
    "ImageEdit",
    "EhrMeasureEventEdit",
    "EServicesSetup",
    "FeeSchedEdit",
    "PatientMerge",
    "AppointmentCompleteEdit",
    "WebMailDelete",
    "RequiredFields",
    "ReferralMerge",
    "ProcEdit",
    "ProviderMerge",
    "MedicationMerge",
    "AccountProcsQuickAdd",
    "ClaimSend",
    "TaskListCreate",
    "PatientCreate",
    "GraphicalReportSetup",
    "PatientEdit",
    "InsPlanCreate",
    "InsPlanEdit",
    "InsPlanCreateSub",
    "InsPlanEditSub",
    "InsPlanAddPat",
    "InsPlanDropPat",
    "SplitCreatePastLockDate",
    "ProcComplEditLimited",
    "ClaimDelete",
    "InsWriteOffEdit",
    "ApptConfirmStatusEdit",
    "GraphicsRemoteEdit",
    "AuditTrail",
    "TreatPlanPresenterEdit",
    "StatementPatNumMismatch",
    "MobileWeb",
    "PatPlanCreate",
    "PatPriProvEdit",
    "ReferralEdit",
    "PatientBillingEdit",
    "ReportDaily",
    "PatientApptRestrict",
    "GraphicsEdit",
    "ClaimProcClaimAttachedProvEdit",
    "InsPlanMerge",
    "InsCarrierCombine",
    "PayPlanEdit",
    "ClaimEdit",
    "CommandQuery",
    "ReplicationSetup",
    "LogFeeEdit",
    "LogSubscriberEdit",
    "RecallEdit",
    "ProcCodeEdit",
    "AddNewUser",
    "RepeatChargeTool",
    "DiscountPlanAddDrop",
    "ProcExistingEdit",
    "CreditCardMove",
    "AgingRan",
    "DashboardWidget",
    "PatientPortalLogin",
    "TaskReminderPopup",
    "SupplementalBackup",
    "WebSchedRecallManualSend",
    "PatientSSNView",
    "PatientDOBView",
    "FamAgingTruncate",
    "DiscountPlanMerge",
    "ProcCompleteStatusEdit",
    "ProcCompleteAddAdj",
    "ProcCompleteEditMisc",
    "ProcCompleteNote",
    "ProcCompleteEdit",
    "ProtectedLeaveAdjustmentEdit",
    "TimeAdjustEdit",
    "QueryMonitor",
    "CommlogCreate",
    "CloseOtherSessions",
    "RepeatChargeCreate",
    "RepeatChargeUpdate",
    "RepeatChargeDelete",
    "FormAdded",
    "ImageExport",
    "ImageCreate",
    "EmployerCreate",
    "AllowLoginFromAnyLocation",
    "LogDoseSpotMedicationNoteEdit",
    "PayPlanChargeDateEdit",
    "DiscountPlanAdd",
    "DiscountPlanEdit",
    "AllowFeeEditWhileReceivingClaim",
    "ManageHighSecurityProgProperties",
    "CreditCardEdit",
    "Advertising",
    "TextMessageView",
    "RxMerge",
    "DefEdit",
    "UpdateInstall",
    "StatementCSV",
    "CarrierEdit",
    "ApiSubscription",
    "SecurityGlobal",
    "TaskDelete",
    "ShowFeatures",
    "PrinterSetup",
    "ProviderAdd",
    "ClinicEdit",
    "RegistrationKeyCreate",
    "RegistrationKeyEdit",
    "AppointmentDelete",
    "AppointmentCompleteDelete",
    "AppointmentTypeEdit",
    "WebChatEdit",
    "SupplyPurchases",
    "CreditCardTerminal",
    "PayPlanChargeEdit",
    "AllergyMerge",
    "BadgeIdEdit",
    "LicenseAccept",
    "EFormEdit",
    "MobileNotification",
    "SuperFamilyDisband",
];
pub(crate) const PERM_NAMES: &[&str] = &[
    "None",
    "AppointmentsModule",
    "FamilyModule",
    "AccountModule",
    "TPModule",
    "ChartModule",
    "ImagingModule",
    "ManageModule",
    "Setup",
    "RxCreate",
    "ProcComplEdit",
    "ChooseDatabase",
    "Schedules",
    "Blockouts",
    "ClaimSentEdit",
    "PaymentCreate",
    "PaymentEdit",
    "AdjustmentCreate",
    "AdjustmentEdit",
    "UserQuery",
    "StartupSingleUserOld",
    "StartupMultiUserOld",
    "Reports",
    "ProcComplCreate",
    "SecurityAdmin",
    "AppointmentCreate",
    "AppointmentMove",
    "AppointmentEdit",
    "Backup",
    "TimecardsEditAll",
    "DepositSlips",
    "AccountingEdit",
    "AccountingCreate",
    "Accounting",
    "AnesthesiaIntakeMeds",
    "AnesthesiaControlMeds",
    "InsPayCreate",
    "InsPayEdit",
    "TreatPlanEdit",
    "ReportProdInc",
    "TimecardDeleteEntry",
    "EquipmentDelete",
    "SheetEdit",
    "CommlogEdit",
    "ImageDelete",
    "PerioEdit",
    "ProcEditShowFee",
    "AdjustmentEditZero",
    "EhrEmergencyAccess",
    "ProcDelete",
    "EhrKeyAdd",
    "ProviderEdit",
    "EcwAppointmentRevise",
    "ProcedureNoteFull",
    "ReferralAdd",
    "InsPlanChangeSubsc",
    "RefAttachAdd",
    "RefAttachDelete",
    "CarrierCreate",
    "GraphicalReports",
    "AutoNoteQuickNoteEdit",
    "EquipmentSetup",
    "Billing",
    "ProblemDefEdit",
    "ProcFeeEdit",
    "InsPlanChangeCarrierName",
    "TaskNoteEdit",
    "WikiListSetup",
    "Copy",
    "Printing",
    "MedicalInfoViewed",
    "PatProblemListEdit",
    "PatMedicationListEdit",
    "PatAllergyListEdit",
    "PatFamilyHealthEdit",
    "PatientPortal",
    "RxEdit",
    "AdminDentalStudents",
    "AdminDentalInstructors",
    "OrthoChartEditFull",
    "PatientFieldEdit",
    "AdminDentalEvaluations",
    "TreatPlanDiscountEdit",
    "UserLogOnOff",
    "TaskEdit",
    "EmailSend",
    "WebMailSend",
    "UserQueryAdmin",
    "InsPlanChangeAssign",
    "ImageEdit",
    "EhrMeasureEventEdit",
    "EServicesSetup",
    "FeeSchedEdit",
    "ProviderFeeEdit",
    "PatientMerge",
    "ClaimHistoryEdit",
    "AppointmentCompleteEdit",
    "WebMailDelete",
    "RequiredFields",
    "ReferralMerge",
    "ProcEdit",
    "ProviderMerge",
    "MedicationMerge",
    "AccountProcsQuickAdd",
    "ClaimSend",
    "TaskListCreate",
    "PatientCreate",
    "GraphicalReportSetup",
    "PatientEdit",
    "InsPlanCreate",
    "InsPlanEdit",
    "InsPlanCreateSub",
    "InsPlanEditSub",
    "InsPlanAddPat",
    "InsPlanDropPat",
    "InsPlanVerifyList",
    "SplitCreatePastLockDate",
    "ProcComplEditLimited",
    "ClaimDelete",
    "InsWriteOffEdit",
    "ApptConfirmStatusEdit",
    "GraphicsRemoteEdit",
    "AuditTrail",
    "TreatPlanPresenterEdit",
    "ProviderAlphabetize",
    "ClaimProcReceivedEdit",
    "StatementPatNumMismatch",
    "MobileWeb",
    "PatPlanCreate",
    "PatPriProvEdit",
    "ReferralEdit",
    "PatientBillingEdit",
    "ReportProdIncAllProviders",
    "ReportDaily",
    "ReportDailyAllProviders",
    "PatientApptRestrict",
    "SheetDelete",
    "UpdateCustomTracking",
    "GraphicsEdit",
    "InsPlanOrthoEdit",
    "ClaimProcClaimAttachedProvEdit",
    "InsPlanMerge",
    "InsCarrierCombine",
    "PopupEdit",
    "InsPlanPickListExisting",
    "OrthoChartEditUser",
    "ProcedureNoteUser",
    "GroupNoteEditSigned",
    "WikiAdmin",
    "PayPlanEdit",
    "ClaimEdit",
    "CommandQuery",
    "ReplicationSetup",
    "PreAuthSentEdit",
    "LogFeeEdit",
    "LogSubscriberEdit",
    "RecallEdit",
    "ProcCodeEdit",
    "AddNewUser",
    "ClaimView",
    "RepeatChargeTool",
    "DiscountPlanAddDrop",
    "TreatPlanSign",
    "ProcExistingEdit",
    "UnrestrictedSearch",
    "ArchivedPatientEdit",
    "CommlogPersistent",
    "VerifyPhoneOwnership",
    "SalesTaxAdjEdit",
    "InsuranceVerification",
    "CreditCardMove",
    "AgingRan",
    "HeadmasterSetup",
    "DashboardWidget",
    "NewClaimsProcNotBilled",
    "PatientPortalLogin",
    "FAQEdit",
    "FeatureRequestEdit",
    "TaskReminderPopup",
    "SupplementalBackup",
    "WebSchedRecallManualSend",
    "PatientSSNView",
    "PatientDOBView",
    "FamAgingTruncate",
    "DiscountPlanMerge",
    "ProcCompleteStatusEdit",
    "ProcCompleteAddAdj",
    "ProcCompleteEditMisc",
    "ProcCompleteNote",
    "ProcCompleteEdit",
    "ProtectedLeaveAdjustmentEdit",
    "TimeAdjustEdit",
    "QueryMonitor",
    "CommlogCreate",
    "WebFormAccess",
    "CloseOtherSessions",
    "RepeatChargeCreate",
    "RepeatChargeUpdate",
    "RepeatChargeDelete",
    "Zoom",
    "FormAdded",
    "ImageExport",
    "ImageCreate",
    "CertificationEmployee",
    "CertificationSetup",
    "EmployerCreate",
    "AllowLoginFromAnyLocation",
    "LogDoseSpotMedicationNoteEdit",
    "PayPlanChargeDateEdit",
    "DiscountPlanAdd",
    "DiscountPlanEdit",
    "AllowFeeEditWhileReceivingClaim",
    "ManageHighSecurityProgProperties",
    "CreditCardEdit",
    "MedicationDefEdit",
    "AllergyDefEdit",
    "Advertising",
    "TextMessageView",
    "TextMessageSend",
    "RxMerge",
    "DefEdit",
    "UpdateInstall",
    "AdjustmentTypeDeny",
    "StatementCSV",
    "CarrierEdit",
    "ApiSubscription",
    "SecurityGlobal",
    "EditReadOnlyTasks",
    "TaskDelete",
    "SetupWizard",
    "ShowFeatures",
    "PrinterSetup",
    "ProviderAdd",
    "ClinicEdit",
    "ApiAccountEdit",
    "RegistrationKeyCreate",
    "RegistrationKeyEdit",
    "AppointmentDelete",
    "AppointmentCompleteDelete",
    "AppointmentTypeEdit",
    "TextingAccountEdit",
    "WebChatEdit",
    "SupplierEdit",
    "SupplyPurchases",
    "PreferenceEditBroadcastMonitor",
    "AppointmentResize",
    "CreditCardTerminal",
    "ViewAppointmentAuditTrail",
    "PayPlanChargeEdit",
    "ArchivedPatientSelect",
    "CloudCustomerEdit",
    "ChanSpy",
    "ClaimProcFeeBilledToInsEdit",
    "AllergyMerge",
    "AiChatSession",
    "BadgeIdEdit",
    "ChildDaycareEdit",
    "PerioEditCopy",
    "LicenseAccept",
    "EFormEdit",
    "EFormDelete",
    "MobileNotification",
    "ChartViewsEdit",
    "SuperFamilyDisband",
];

/// 24.3's LogSources in the order the source picker lists them (None, then by description), TextMessaging left out:
/// (value, text shown).
pub const LOG_SOURCES: &[(i64, &str)] = &[
    (0, "None"),
    (23, "API"),
    (8, "AutoConfirmations"),
    (15, "AutoLogOff"),
    (14, "BroadcastMonitor"),
    (11, "CanadaEobAutoImport"),
    (18, "CareCredit"),
    (24, "ClaimReceiveAutomatic"),
    (4, "DBM"),
    (9, "Diagnostic"),
    (22, "EmployerImport834"),
    (20, "eRx"),
    (5, "FHIR"),
    (3, "HL7"),
    (2, "InsPlanImport834"),
    (16, "Mobile App"),
    (10, "MobileWeb"),
    (13, "MainService"),
    (6, "PatientPortal"),
    (25, "PaymentPortal"),
    (21, "SignupPortal"),
    (1, "WebSched"),
    (12, "WebSchedASAP"),
    (19, "WebSchedExistingPatient"),
    (7, "WebSchedNewPatAppt"),
];

/// The culture comparison of the permission names (letters ignoring case first, lower case first on a tie).
fn culture_cmp(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}

/// The permission picker: "All" first, then the permissions with an audit trail alphabetically, TextMessageView left
/// out. Each is (text, value; 0 for All).
pub fn audit_perms() -> Vec<(String, i64)> {
    let mut names: Vec<&str> = AUDIT_PERMS.to_vec();
    crate::dotnet_sort::sort_by(&mut names, |a, b| culture_cmp(a, b));
    names.retain(|x| *x != "TextMessageView");
    let mut out = vec![("All".to_string(), 0)];
    for n in names {
        let v = PERM_NAMES.iter().position(|x| *x == n).unwrap_or(0) as i64;
        out.push((n.to_string(), v));
    }
    out
}

/// EnumPermType.ToString() in 24.3.
pub fn perm_name(v: i64) -> String {
    PERM_NAMES.get(v as usize).map_or(v.to_string(), |s| s.to_string())
}

/// The filters.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditFilter {
    pub date_from: String,
    pub date_to: String,
    pub edited_from: String,
    pub edited_to: String,
    /// 0: all.
    pub perm: i64,
    pub pat_num: i64,
    /// -1 all, 0 none, else the user.
    pub user_num: i64,
    /// -1 all.
    pub log_source: i64,
    pub rows: String,
}

/// One row of the grid.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditRow {
    pub cells: Vec<String>,
    pub red: bool,
    /// A user query's whole text, shown on double-click.
    pub full_text: Option<String>,
}

fn valid_date(s: &str) -> bool {
    s.trim().is_empty() || crate::format::parse_short_date(s).is_some()
}

impl Session {
    /// The window as it opens: the last ten days, everything, the current patient, AuditTrailEntriesDisplayed rows.
    pub fn audit_open(&mut self, cur_pat: i64) -> Result<AuditFilter> {
        let today = self.today();
        Ok(AuditFilter {
            date_from: short_date(today - Duration::days(10)),
            date_to: short_date(today),
            edited_from: String::new(),
            edited_to: String::new(),
            perm: 0,
            pat_num: cur_pat,
            user_num: -1,
            log_source: -1,
            rows: self.db.pref("AuditTrailEntriesDisplayed")?.unwrap_or_default(),
        })
    }

    /// The users picker (Userods.GetDeepCopy, after "All" and "None").
    pub fn audit_users(&mut self) -> Result<Vec<Userod>> {
        Ok(self.db.select::<Userod>("ORDER BY UserName", ())?)
    }

    /// The patient box's text (GetNameLF).
    pub fn audit_patient_text(&mut self, pat_num: i64) -> Result<String> {
        if pat_num == 0 {
            return Ok(String::new());
        }
        Ok(self.db.select_one::<Patient>(pat_num)?.map(|p| crate::format::patient_lf(&p)).unwrap_or_default())
    }

    /// Refresh's checks (the combo boxes refill without the date checks).
    pub fn audit_refresh_check(f: &AuditFilter) -> Result<()> {
        let rows_ok = f.rows.trim().parse::<i64>().is_ok_and(|v| (1..=99999).contains(&v));
        if f.date_from.trim().is_empty() || f.date_to.trim().is_empty() || !valid_date(&f.date_from) || !valid_date(&f.date_to) || !rows_ok || !valid_date(&f.edited_from) || !valid_date(&f.edited_to) {
            return fail("Please fix data entry errors first.");
        }
        Ok(())
    }

    /// FillGrid (SecurityLogs.Refresh): the rows, oldest first.
    pub fn audit_rows(&mut self, f: &AuditFilter) -> Result<Vec<AuditRow>> {
        let limit = match f.rows.trim().parse::<i64>() {
            Ok(v) if (1..=99999).contains(&v) => v,
            _ => return fail("Please fix data entry errors first."),
        };
        let d = |s: &str| crate::format::parse_short_date(s).unwrap_or(table::MIN_DATE);
        let prev_to = if f.edited_to.trim().is_empty() { self.today() } else { d(&f.edited_to) };
        let mut c = format!(
            "SELECT securitylog.*,LName,FName,Preferred,MiddleI,LogHash FROM securitylog LEFT JOIN patient ON patient.PatNum=securitylog.PatNum \
             LEFT JOIN securityloghash ON securityloghash.SecurityLogNum=securitylog.SecurityLogNum WHERE LogDateTime >= '{}' AND LogDateTime <= '{}' AND DateTPrevious >= '{}' AND DateTPrevious <= '{}'",
            d(&f.date_from).format("%Y-%m-%d"),
            (d(&f.date_to) + Duration::days(1)).format("%Y-%m-%d"),
            d(&f.edited_from).format("%Y-%m-%d"),
            (prev_to + Duration::days(1)).format("%Y-%m-%d")
        );
        if f.pat_num != 0 {
            let pats = self.audit_merged(f.pat_num)?;
            c += &format!(" AND securitylog.PatNum IN ({})", pats.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        if f.perm != 0 {
            c += &format!(" AND PermType={}", f.perm);
        }
        if f.user_num >= 0 {
            c += &format!(" AND UserNum={}", f.user_num);
        }
        if f.log_source >= 0 {
            c += &format!(" AND LogSource={}", f.log_source);
        }
        c += &format!(" ORDER BY LogDateTime DESC LIMIT {limit}");
        let rows = self.db.rows(&c, ())?;
        let users: std::collections::HashMap<i64, String> = self.db.select::<Userod>("", ())?.into_iter().map(|u| (u.user_num, u.user_name)).collect();
        let ncols = rows.first().map_or(0, |r| r.len());
        let nums: Vec<String> = rows.iter().map(|r| r[0].as_i64().to_string()).collect();
        let by_num: std::collections::HashMap<i64, SecurityLog> =
            if nums.is_empty() { Default::default() } else { self.db.select::<SecurityLog>(&format!("WHERE SecurityLogNum IN ({})", nums.join(",")), ())?.into_iter().map(|l| (l.security_log_num, l)).collect() };
        let mut logs: Vec<(SecurityLog, String, String)> = vec![];
        for r in &rows {
            let Some(log) = by_num.get(&r[0].as_i64()).cloned() else { continue };
            let name = if log.pat_num == 0 { String::new() } else { format!("{}-{}", log.pat_num, name_lf(&r[ncols - 5].as_str(), &r[ncols - 4].as_str(), &r[ncols - 3].as_str(), &r[ncols - 2].as_str())) };
            let hash = r[ncols - 1].as_str();
            logs.push((log, name, hash));
        }
        // OrderBy(LogDateTime): stable, so rows of the same time stay newest first.
        logs.sort_by(|a, b| a.0.log_date_time.cmp(&b.0.log_date_time));
        let mut out = vec![];
        for (log, name, hash) in logs {
            let perm = match log.perm_type {
                EnumPermType::ChartModule => "ChartModuleViewed".to_string(),
                EnumPermType::FamilyModule => "FamilyModuleViewed".into(),
                EnumPermType::AccountModule => "AccountModuleViewed".into(),
                EnumPermType::ImagingModule => "ImagesModuleViewed".into(),
                EnumPermType::TPModule => "TreatmentPlanModuleViewed".into(),
                p => perm_name(p.0),
            };
            let (text, full) = if log.perm_type == EnumPermType::UserQuery {
                let chars: Vec<char> = log.log_text.chars().collect();
                let t = if chars.len() > 200 { chars[..197].iter().collect::<String>() + "..." } else { log.log_text.clone() };
                (t, Some(log.log_text.clone()))
            } else {
                (log.log_text.clone(), None)
            };
            let source = if log.log_source.0 == 0 { String::new() } else { LOG_SOURCES.iter().find(|x| x.0 == log.log_source.0).map_or(log.log_source.name().to_string(), |x| if x.0 == 16 { "ODMobile".to_string() } else { x.1.to_string() }) };
            let user = users.get(&log.user_num).cloned().unwrap_or_else(|| format!("Unknown({})", log.user_num));
            let prev = if chrono::Datelike::year(&log.date_t_previous) < 1880 { String::new() } else { date_time(log.date_t_previous) };
            let red = hash != crate::security_log::hash(&log);
            out.push(AuditRow {
                cells: vec![short_date_raw(log.log_date_time.date()), short_time(log.log_date_time), name, user, perm, log.comp_name.clone(), text, source, prev],
                red,
                full_text: full,
            });
        }
        Ok(out)
    }

    /// PatientLinks.GetPatNumsLinkedToRecursive (merges).
    fn audit_merged(&mut self, pat_num: i64) -> Result<Vec<i64>> {
        let links = self.db.select::<PatientLink>("WHERE LinkType = ?", (PatientLinkType::Merge.0,))?;
        let mut out = vec![pat_num];
        let mut i = 0;
        while i < out.len() {
            let p = out[i];
            for l in &links {
                for q in [l.pat_num_from, l.pat_num_to] {
                    if (l.pat_num_from == p || l.pat_num_to == p) && !out.contains(&q) {
                        out.push(q);
                    }
                }
            }
            i += 1;
        }
        Ok(out)
    }

    /// Closing the window: its audit entry (menuItemAuditTrail_Click).
    pub fn audit_closed(&mut self) -> Result<()> {
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, EnumPermType::AuditTrail, 0, "Audit Trail", 0)
    }
}

/// The grid's columns.
pub const AUDIT_COLUMNS: &[(&str, i32)] = &[("Date", 70), ("Time", 60), ("Patient", 100), ("User", 70), ("Permission", 190), ("Computer", 70), ("Log Text", 279), ("Log Source", 140), ("Last Edit", 100)];

/// Print (landscape): "Audit Trail", "{from} to {to}", 20 pixels, then the grid ("Audit trail printed").
pub fn audit_doc(from: &str, to: &str, rows: &[AuditRow]) -> crate::sheets_print::Doc {
    let sub_h = crate::grid_print::print_height("Arial", 10.0, true, 1);
    GridPrint {
        headings: vec![("Audit Trail".into(), 13.0, true), (format!("{from} to {to}"), 10.0, true)],
        gap: 20 - sub_h,
        columns: AUDIT_COLUMNS.iter().map(|(h, w)| (h.to_string(), *w, ColAlign::Left)).collect(),
        rows: rows.iter().map(|r| r.cells.clone()).collect(),
        landscape: true,
        ..Default::default()
    }
    .doc()
}
