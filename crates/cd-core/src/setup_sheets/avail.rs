//! Generated from 24.3's SheetFieldsAvailable, SheetFieldsAvailable.GetRadio, EnumStaticTextField and the sheet type
//! attributes (the reference program's `avail` dump). Field names each sheet type offers, by kind.

use cd_model::SheetTypeEnum;

/// SheetFieldsAvailable.GetList(sheetType, Out/In/Check): the field names, in its order.
pub fn fields(t: SheetTypeEnum, kind: Kind) -> &'static [&'static str] {
    match (t.0, kind) {
        (0, Kind::Out) => &["nameFL", "nameLF", "address", "cityStateZip", "ChartNumber", "PatNum", "dateTime.Today", "birthdate", "priProvName"],
        (1, Kind::Out) => &["CarrierName", "address", "cityStateZip"],
        (2, Kind::Out) => &["nameFL", "address", "cityStateZip"],
        (3, Kind::Out) => &["referral.nameFL", "referral.address", "referral.cityStateZip", "referral.phone", "referral.phone2", "patient.nameFL", "dateTime.Today", "patient.WkPhone", "patient.HmPhone", "patient.WirelessPhone", "patient.address", "patient.cityStateZip", "patient.provider"],
        (3, Kind::In) => &["notes"],
        (3, Kind::Check) => &["misc"],
        (4, Kind::Out) => &["nameFL", "nameLF", "weekdayDateTime", "length"],
        (5, Kind::Out) => &["prov.nameFL", "clinic.address", "clinic.cityStateZip", "clinic.phone", "RxDate", "RxDateMonthSpelled", "prov.dEANum", "pat.nameFL", "pat.Birthdate", "pat.HmPhone", "pat.address", "pat.cityStateZip", "Drug", "Disp", "Sig", "Refills", "prov.stateRxID", "prov.StateLicense", "prov.NationalProvID", "ProcCode", "DaysOfSupply"],
        (5, Kind::In) => &["notes"],
        (6, Kind::Out) => &["dateTime.Today", "patient.nameFL"],
        (6, Kind::In) => &["toothNum", "misc"],
        (6, Kind::Check) => &["misc"],
        (7, Kind::Out) => &["PracticeTitle", "PracticeAddress", "practiceCityStateZip", "patient.nameFL", "patient.address", "patient.cityStateZip", "today.DayDate", "patient.salutation", "patient.priProvNameFL"],
        (8, Kind::Out) => &["PracticeTitle", "PracticeAddress", "PracticePhoneNumber", "practiceCityStateZip", "referral.phone", "referral.phone2", "referral.nameFL", "referral.nameL", "referral.address", "referral.cityStateZip", "today.DayDate", "patient.nameFL", "referral.salutation", "patient.priProvNameFL", "patient.Birthdate"],
        (8, Kind::Check) => &["misc"],
        (9, Kind::In) => &["Address", "Address2", "Birthdate", "City", "Email", "FName", "HmPhone", "ICEName", "ICEPhone", "ins1CarrierName", "ins1CarrierPhone", "ins1EmployerName", "ins1GroupName", "ins1GroupNum", "ins1SubscriberID", "ins1SubscriberNameF", "ins2CarrierName", "ins2CarrierPhone", "ins2EmployerName", "ins2GroupName", "ins2GroupNum", "ins2SubscriberID", "ins2SubscriberNameF", "LName", "MiddleI", "misc", "Preferred", "referredFrom", "SSN", "State", "StateNoValidation", "WkPhone", "WirelessPhone", "wirelessCarrier", "Zip"],
        (9, Kind::Check) => &["addressAndHmPhoneIsSameEntireFamily", "Gender", "ins1Relat", "ins2Relat", "misc", "Position", "PreferConfirmMethod", "PreferContactMethod", "PreferRecallMethod", "StudentStatus"],
        (10, Kind::Out) => &["appt.timeDate", "appt.length", "appt.providers", "appt.procedures", "appt.Note", "appt.estPatientPortion", "otherFamilyMembers", "labName", "dateLabSent", "dateLabReceived", "referral.FLName", "referral.LName", "referral.address", "referral.cityStateZip"],
        (11, Kind::In) => &["Birthdate", "FName", "LName", "misc", "ICEName", "ICEPhone", "inputMed1", "inputMed2", "inputMed3", "inputMed4", "inputMed5", "inputMed6", "inputMed7", "inputMed8", "inputMed9", "inputMed10", "inputMed11", "inputMed12", "inputMed13", "inputMed14", "inputMed15", "inputMed16", "inputMed17", "inputMed18", "inputMed19", "inputMed20"],
        (11, Kind::Check) => &["allergy", "problem", "misc", "checkMed1", "checkMed2", "checkMed3", "checkMed4", "checkMed5", "checkMed6", "checkMed7", "checkMed8", "checkMed9", "checkMed10", "checkMed11", "checkMed12", "checkMed13", "checkMed14", "checkMed15", "checkMed16", "checkMed17", "checkMed18", "checkMed19", "checkMed20"],
        (12, Kind::Out) => &["lab.Description", "lab.Phone", "lab.Notes", "lab.WirelessPhone", "lab.Address", "lab.CityStZip", "lab.Email", "appt.DateTime", "labcase.DateTimeDue", "labcase.DateTimeCreated", "prov.nameFormal", "prov.stateLicence", "labcase.LabCaseNum"],
        (12, Kind::In) => &["notes", "labcase.Instructions", "misc"],
        (12, Kind::Check) => &["misc"],
        (13, Kind::Out) => &["patient.priProvNameFL", "sheet.DateTimeSheet"],
        (13, Kind::In) => &["Birthdate", "FName", "LName", "MiddleI", "misc", "Preferred"],
        (13, Kind::Check) => &["Gender", "misc", "Race"],
        (14, Kind::Out) => &["cashSumTotal", "checkNumber01", "checkNumber02", "checkNumber03", "checkNumber04", "checkNumber05", "checkNumber06", "checkNumber07", "checkNumber08", "checkNumber09", "checkNumber10", "checkNumber11", "checkNumber12", "checkNumber13", "checkNumber14", "checkNumber15", "checkNumber16", "checkNumber17", "checkNumber18", "deposit.BankAccountInfo", "deposit.DateDeposit", "depositList", "depositTotal", "depositItemCount", "depositItem01", "depositItem02", "depositItem03", "depositItem04", "depositItem05", "depositItem06", "depositItem07", "depositItem08", "depositItem09", "depositItem10", "depositItem11", "depositItem12", "depositItem13", "depositItem14", "depositItem15", "depositItem16", "depositItem17", "depositItem18"],
        (15, Kind::Out) => &["accountNumber", "statement.NoteBold", "statement.Note", "futureAppointments", "totalLabel", "totalValue", "insEstLabel", "insEstValue", "balanceLabel", "balanceValue", "amountDueValue", "invoicePaymentLabel", "invoicePaymentValue", "invoiceTotalLabel", "invoiceTotalValue", "invoicePayPlanLabel", "invoicePayPlanValue", "payPlanAmtDueValue", "statementReceiptInvoice", "returnAddress", "billingAddress", "statement.DateSent", "statementIsCopy", "statementIsTaxReceipt", "providerLegend", "statementURL", "statementShortURL", "StatementNum"],
        (16, Kind::Out) => &["medlab.ClinicalInfo", "medlab.dateEntered", "medlab.DateTimeCollected", "medlab.DateTimeReported", "medlab.NoteLab", "medlab.obsTests", "medlab.ProvID", "medlab.provNameLF", "medlab.ProvNPI", "medlab.PatAccountNum", "medlab.PatAge", "medlab.PatFasting", "medlab.PatIDAlt", "medlab.PatIDLab", "medlab.SpecimenID", "medlab.SpecimenIDAlt", "medlab.TotalVolume", "medLabFacilityAddr", "medLabFacilityDir", "patient.addrCityStZip", "patient.Birthdate", "patient.FName", "patient.Gender", "patient.HmPhone", "patient.MiddleI", "patient.LName", "patient.PatNum", "patient.SSN", "practiceAddrCityStZip", "PracticePh", "PracticeTitle"],
        (17, Kind::Out) => &["Heading", "defaultHeading", "Note", "tpPatPortionEst", "SignatureText", "SignaturePracticeText", "DateTSigned", "DateTPracticeSigned"],
        (18, Kind::Out) => &["Description", "DateScreenGroup", "ProvName", "PlaceOfService", "County", "GradeSchool"],
        (18, Kind::In) => &["Birthdate", "FName", "LName", "MiddleI", "Preferred", "GradeLevel", "Race/Ethnicity", "Urgency", "Comments", "misc"],
        (18, Kind::Check) => &["HasCaries", "EarlyChildCaries", "CariesExperience", "ExistingSealants", "NeedsSealants", "MissingAllTeeth", "Gender", "misc"],
        (19, Kind::Out) => &["PracticeTitle", "dateToday", "nameLF", "guarantor", "Principal", "DateOfAgreement", "APR", "totalFinanceCharge", "totalCostOfLoan", "Note", "ccNumberMaskedWithExp", "TermsAndConditions"],
        (20, Kind::Out) => &["prov.nameFL", "prov.nameFL2", "prov.nameFL3", "prov.nameFL4", "prov.nameFL5", "prov.nameFL6", "clinic.address", "clinic.address2", "clinic.address3", "clinic.address4", "clinic.address5", "clinic.address6", "clinic.cityStateZip", "clinic.cityStateZip2", "clinic.cityStateZip3", "clinic.cityStateZip4", "clinic.cityStateZip5", "clinic.cityStateZip6", "clinic.phone", "clinic.phone2", "clinic.phone3", "clinic.phone4", "clinic.phone5", "clinic.phone6", "prov.stateRxID", "prov.stateRxID2", "prov.stateRxID3", "prov.stateRxID4", "prov.stateRxID5", "prov.stateRxID6", "prov.StateLicense", "prov.StateLicense2", "prov.StateLicense3", "prov.StateLicense4", "prov.StateLicense5", "prov.StateLicense6", "prov.NationalProvID", "prov.NationalProvID2", "prov.NationalProvID3", "prov.NationalProvID4", "prov.NationalProvID5", "prov.NationalProvID6", "prov.dEANum", "prov.dEANum2", "prov.dEANum3", "prov.dEANum4", "prov.dEANum5", "prov.dEANum6", "RxDate", "RxDate2", "RxDate3", "RxDate4", "RxDate5", "RxDate6", "RxDateMonthSpelled", "RxDateMonthSpelled2", "RxDateMonthSpelled3", "RxDateMonthSpelled4", "RxDateMonthSpelled5", "RxDateMonthSpelled6", "pat.nameFL", "pat.nameFL2", "pat.nameFL3", "pat.nameFL4", "pat.nameFL5", "pat.nameFL6", "pat.Birthdate", "pat.Birthdate2", "pat.Birthdate3", "pat.Birthdate4", "pat.Birthdate5", "pat.Birthdate6", "pat.HmPhone", "pat.HmPhone2", "pat.HmPhone3", "pat.HmPhone4", "pat.HmPhone5", "pat.HmPhone6", "pat.address", "pat.address2", "pat.address3", "pat.address4", "pat.address5", "pat.address6", "pat.cityStateZip", "pat.cityStateZip2", "pat.cityStateZip3", "pat.cityStateZip4", "pat.cityStateZip5", "pat.cityStateZip6", "Drug", "Drug2", "Drug3", "Drug4", "Drug5", "Drug6", "Disp", "Disp2", "Disp3", "Disp4", "Disp5", "Disp6", "Sig", "Sig2", "Sig3", "Sig4", "Sig5", "Sig6", "Refills", "Refills2", "Refills3", "Refills4", "Refills5", "Refills6", "ProcCode", "ProcCode2", "ProcCode3", "ProcCode4", "ProcCode5", "ProcCode6", "DaysOfSupply", "DaysOfSupply2", "DaysOfSupply3", "DaysOfSupply4", "DaysOfSupply5", "DaysOfSupply6"],
        (20, Kind::In) => &["notes"],
        (21, Kind::Out) => &["PayerName", "PayerID", "PayerAddress", "PayerCity", "PayerState", "PayerZip", "PayerContactInfo", "PayeeName", "PayeeId", "TransHandlingDesc", "PaymentMethod", "AcctNumEndingIn", "Check#", "DateEffective", "InsPaid"],
        (22, Kind::Out) => &["Subscriber", "Patient", "ClaimIdentifier", "PayorControlNum", "Status", "DateService", "ClaimFee", "InsPaid", "PatientResponsibility", "DatePayerReceived", "ClaimIndexNum"],
        (23, Kind::Out) => &["today.DayDate", "rxpat.Drug", "rxpat.Sig", "rxpat.PatientInstruction", "rxpat.Disp", "rxpat.Refills", "rx.DaysOfSupply", "rx.RxDate", "rx.RxDateMonthSpelled", "patient.NameFL", "patient.Salutation", "patient.Address", "patient.CityStateZip", "patient.HmPhone", "patient.Birthdate", "patient.PriProvNameFL", "prov.NameFL", "prov.StateRxID", "prov.StateLicense", "prov.DEANum", "prov.NationalProvID", "clinic.Address", "clinic.CityStateZip", "clinic.Phone", "practice.Title", "practice.Address", "practice.CityStateZip", "practice.Phone"],
        _ => &[],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Out,
    In,
    Check,
}

/// SheetFieldsAvailable.GetRadio: the radio button values of a check box field (empty for a plain check box).
pub fn radio(field: &str) -> &'static [&'static str] {
    match field {
        "Gender" => &["Male", "Female", "Unknown", "Other"],
        "Position" => &["Single", "Married", "Child", "Widowed", "Divorced"],
        "PreferConfirmMethod" => &["None", "DoNotCall", "HmPhone", "WkPhone", "WirelessPh", "Email", "SeeNotes", "Mail", "TextMessage"],
        "PreferContactMethod" => &["None", "DoNotCall", "HmPhone", "WkPhone", "WirelessPh", "Email", "SeeNotes", "Mail", "TextMessage"],
        "PreferRecallMethod" => &["None", "DoNotCall", "HmPhone", "WkPhone", "WirelessPh", "Email", "SeeNotes", "Mail", "TextMessage"],
        "Race" => &["Unknown", "Multiracial", "HispanicLatino", "AfricanAmerican", "White", "HawaiiOrPacIsland", "AmericanIndian", "Asian", "Other", "Aboriginal", "BlackHispanic"],
        "StudentStatus" => &["Nonstudent", "Parttime", "Fulltime"],
        "ins1Relat" => &["Self", "Spouse", "Child", "Employee", "HandicapDep", "SignifOther", "InjuredPlaintiff", "LifePartner", "Dependent"],
        "ins2Relat" => &["Self", "Spouse", "Child", "Employee", "HandicapDep", "SignifOther", "InjuredPlaintiff", "LifePartner", "Dependent"],
        _ => &[],
    }
}

/// EnumStaticTextField in order: (name, description, obsolete).
pub const STATIC_FIELDS: &[(&str, &str, bool)] = &[
    ("activeAllergies", "activeAllergies", false),
    ("activeProblems", "activeProblems", false),
    ("address", "address", false),
    ("age", "age", false),
    ("apptsAllFuture", "apptsAllFuture", false),
    ("apptDateMonthSpelled", "apptDateMonthSpelled", false),
    ("apptModNote", "apptModNote", false),
    ("apptProcs", "apptProcs", false),
    ("apptProvNameFormal", "apptProvNameFormal", false),
    ("balTotal", "balTotal", false),
    ("bal_0_30", "bal_0_30", false),
    ("bal_31_60", "bal_31_60", false),
    ("bal_61_90", "bal_61_90", false),
    ("balOver90", "balOver90", false),
    ("balInsEst", "balInsEst", false),
    ("balTotalMinusInsEst", "balTotalMinusInsEst", false),
    ("BillingType", "BillingType", false),
    ("Birthdate", "Birthdate", false),
    ("carrierName", "carrierName", false),
    ("carrier2Name", "carrier2Name", false),
    ("carrierAddress", "carrierAddress", false),
    ("carrier2Address", "carrier2Address", false),
    ("carrierCityStZip", "carrierCityStZip", false),
    ("carrier2CityStZip", "carrier2CityStZip", false),
    ("ChartNumber", "ChartNumber", false),
    ("cityStateZip", "cityStateZip", false),
    ("clinicDescription", "clinicDescription", true),
    ("clinicAddress", "clinicAddress", true),
    ("clinicCityStZip", "clinicCityStZip", true),
    ("clinicPhone", "clinicPhone", true),
    ("clinicPatDescription", "clinicPatDescription", false),
    ("clinicPatAddress", "clinicPatAddress", false),
    ("clinicPatCityStZip", "clinicPatCityStZip", false),
    ("clinicPatPhone", "clinicPatPhone", false),
    ("clinicCurDescription", "clinicCurDescription", false),
    ("clinicCurAddress", "clinicCurAddress", false),
    ("clinicCurCityStZip", "clinicCurCityStZip", false),
    ("clinicCurPhone", "clinicCurPhone", false),
    ("currentMedications", "currentMedications", false),
    ("DateFirstVisit", "DateFirstVisit", false),
    ("dateLastAppt", "dateLastAppt", false),
    ("dateLastBW", "dateLastBW", false),
    ("dateLastExam", "dateLastExam", false),
    ("dateLastPanoFMX", "dateLastPanoFMX", false),
    ("dateLastPerio", "dateLastPerio", false),
    ("dateLastProphy", "dateLastProphy", false),
    ("dateLastSrp", "dateLastSrp", false),
    ("dateOfLastSavedTP", "dateOfLastSavedTP", false),
    ("dateRecallDue", "dateRecallDue", false),
    ("dateTimeLastAppt", "dateTimeLastAppt", false),
    ("dateTodayLong", "dateTodayLong", false),
    ("dateToday", "dateToday", false),
    ("dueForBWYN", "dueForBWYN", false),
    ("dueForPanoYN", "dueForPanoYN", false),
    ("Email", "Email", false),
    ("famFinNote", "famFinNote", false),
    ("famFinUrgNote", "famFinUrgNote", false),
    ("famPopups", "famPopups", false),
    ("famRecallDue", "famRecallDue", false),
    ("gender", "gender", false),
    ("genderHeShe", "genderHeShe", false),
    ("genderheshe", "genderheshe", false),
    ("genderHimHer", "genderHimHer", false),
    ("genderhimher", "genderhimher", false),
    ("genderHimselfHerself", "genderHimselfHerself", false),
    ("genderhimselfherself", "genderhimselfherself", false),
    ("genderHisHer", "genderHisHer", false),
    ("genderhisher", "genderhisher", false),
    ("genderHisHers", "genderHisHers", false),
    ("genderhishers", "genderhishers", false),
    ("guarantorHmPhone", "guarantorHmPhone", false),
    ("guarantorNameF", "guarantorNameF", false),
    ("guarantorNameFL", "guarantorNameFL", false),
    ("guarantorNameL", "guarantorNameL", false),
    ("guarantorNamePref", "guarantorNamePref", false),
    ("guarantorNameLF", "guarantorNameLF", false),
    ("guarantorWirelessPhone", "guarantorWirelessPhone", false),
    ("guarantorWkPhone", "guarantorWkPhone", false),
    ("HmPhone", "HmPhone", false),
    ("insAnnualMax", "insAnnualMax", false),
    ("insDeductible", "insDeductible", false),
    ("insDeductibleUsed", "insDeductibleUsed", false),
    ("insEmployer", "insEmployer", false),
    ("insFeeSchedule", "insFeeSchedule", false),
    ("insFreqBW", "insFreqBW", false),
    ("insFreqExams", "insFreqExams", false),
    ("insFreqPanoFMX", "insFreqPanoFMX", false),
    ("insPending", "insPending", false),
    ("insPercentages", "insPercentages", false),
    ("insPlanGroupName", "insPlanGroupName", false),
    ("insPlanGroupNumber", "insPlanGroupNumber", false),
    ("insPlanNote", "insPlanNote", false),
    ("insRemaining", "insRemaining", false),
    ("insSubBirthDate", "insSubBirthDate", false),
    ("insSubNote", "insSubNote", false),
    ("insType", "insType", false),
    ("insUsed", "insUsed", false),
    ("ins2AnnualMax", "ins2AnnualMax", false),
    ("ins2Deductible", "ins2Deductible", false),
    ("ins2DeductibleUsed", "ins2DeductibleUsed", false),
    ("ins2Employer", "ins2Employer", false),
    ("ins2FreqBW", "ins2FreqBW", false),
    ("ins2FreqExams", "ins2FreqExams", false),
    ("ins2FreqPanoFMX", "ins2FreqPanoFMX", false),
    ("ins2Pending", "ins2Pending", false),
    ("ins2Percentages", "ins2Percentages", false),
    ("ins2PlanGroupName", "ins2PlanGroupName", false),
    ("ins2PlanGroupNumber", "ins2PlanGroupNumber", false),
    ("ins2Remaining", "ins2Remaining", false),
    ("ins2Used", "ins2Used", false),
    ("medicalSummary", "medicalSummary", false),
    ("MedUrgNote", "MedUrgNote", false),
    ("nameF", "nameF", false),
    ("nameFL", "nameFL", false),
    ("nameFLFormal", "nameFLFormal", false),
    ("nameL", "nameL", false),
    ("nameLF", "nameLF", false),
    ("nameMI", "nameMI", false),
    ("namePref", "namePref", false),
    ("namePreferredOrFirst", "namePreferredOrFirst", false),
    ("nextSchedApptDate", "nextSchedApptDate", false),
    ("nextSchedApptDateT", "nextSchedApptDateT", false),
    ("nextSchedApptsFam", "nextSchedApptsFam", false),
    ("patientPortalCredentials", "patientPortalCredentials", false),
    ("PatNum", "PatNum", false),
    ("plannedAppointmentInfo", "plannedAppointmentInfo", false),
    ("practiceTitle", "practiceTitle", false),
    ("premedicateYN", "premedicateYN", false),
    ("priProvNameFormal", "priProvNameFormal", false),
    ("recallInterval", "recallInterval", false),
    ("recallScheduledYN", "recallScheduledYN", false),
    ("referredFrom", "referredFrom", false),
    ("referredTo", "referredTo", false),
    ("salutation", "salutation", false),
    ("serviceNote", "serviceNote", false),
    ("siteDescription", "siteDescription", false),
    ("SSN", "SSN", false),
    ("subscriberID", "subscriberID", false),
    ("subscriberNameFL", "subscriberNameFL", false),
    ("subscriber2NameFL", "subscriber2NameFL", false),
    ("timeNow", "timeNow", false),
    ("tpResponsPartyAddress", "tpResponsPartyAddress", false),
    ("tpResponsPartyCityStZip", "tpResponsPartyCityStZip", false),
    ("tpResponsPartyNameFL", "tpResponsPartyNameFL", false),
    ("treatmentNote", "treatmentNote", false),
    ("treatmentPlanProcs", "treatmentPlanProcs", false),
    ("treatmentPlanProcsPriority", "treatmentPlanProcsPriority", false),
    ("WirelessPhone", "WirelessPhone", false),
    ("WkPhone", "WkPhone", false),
];

/// Per sheet type (by value): (description, can auto save, mobile allowed, single page).
pub const TYPE_INFO: &[(&str, bool, bool, bool)] = &[
    ("LabelPatient", false, false, true), // LabelPatient
    ("LabelCarrier", false, false, true), // LabelCarrier
    ("LabelReferral", false, false, true), // LabelReferral
    ("ReferralSlip", true, false, false), // ReferralSlip
    ("LabelAppointment", false, false, true), // LabelAppointment
    ("Rx", true, false, true), // Rx
    ("Consent", true, true, false), // Consent
    ("PatientLetter", true, false, false), // PatientLetter
    ("ReferralLetter", true, false, false), // ReferralLetter
    ("PatientForm", true, true, false), // PatientForm
    ("RoutingSlip", false, false, false), // RoutingSlip
    ("MedicalHistory", true, true, false), // MedicalHistory
    ("LabSlip", true, false, false), // LabSlip
    ("ExamSheet", true, true, false), // ExamSheet
    ("DepositSlip", false, false, true), // DepositSlip
    ("Statement", false, false, false), // Statement
    ("MedLabResults", false, false, false), // MedLabResults
    ("TreatmentPlan", false, false, false), // TreatmentPlan
    ("Screening", true, false, false), // Screening
    ("PaymentPlan", true, false, false), // PaymentPlan
    ("RxMulti", false, false, false), // RxMulti
    ("ERA", false, false, false), // ERA
    ("ERAGridHeader", false, false, false), // ERAGridHeader
    ("RxInstruction", false, false, false), // RxInstruction
    ("Deprecated(PatientDashboardLayout)", false, false, false), // PatientDashboard
    ("Patient Dashboard", false, false, true), // PatientDashboardWidget
    ("ChartModule", false, false, false), // ChartModule
    ("None", false, false, false), // None
];

/// The Sheet Def window's type list (all but None, MedLabResults and the dashboards), by description.
pub const TYPE_LIST: &[SheetTypeEnum] = &[SheetTypeEnum::ChartModule, SheetTypeEnum::Consent, SheetTypeEnum::DepositSlip, SheetTypeEnum::ERA, SheetTypeEnum::ERAGridHeader, SheetTypeEnum::ExamSheet, SheetTypeEnum::LabelAppointment, SheetTypeEnum::LabelCarrier, SheetTypeEnum::LabelPatient, SheetTypeEnum::LabelReferral, SheetTypeEnum::LabSlip, SheetTypeEnum::MedicalHistory, SheetTypeEnum::PatientForm, SheetTypeEnum::PatientLetter, SheetTypeEnum::PaymentPlan, SheetTypeEnum::ReferralLetter, SheetTypeEnum::ReferralSlip, SheetTypeEnum::RoutingSlip, SheetTypeEnum::Rx, SheetTypeEnum::RxInstruction, SheetTypeEnum::RxMulti, SheetTypeEnum::Screening, SheetTypeEnum::Statement, SheetTypeEnum::TreatmentPlan];

/// SheetDefs.GetVisibleButtons, as field type names.
pub fn buttons(t: SheetTypeEnum) -> &'static [&'static str] {
    match t.0 {
        0 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage"],
        1 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage"],
        2 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage"],
        3 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox"],
        4 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage"],
        5 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox"],
        6 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox", "Grid", "MobileHeader"],
        7 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox", "Grid"],
        8 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox", "Special", "Grid"],
        9 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox", "Grid", "MobileHeader"],
        10 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage"],
        11 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox", "MobileHeader"],
        12 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox"],
        13 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox", "MobileHeader"],
        14 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox"],
        15 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "Grid"],
        16 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox", "Grid"],
        17 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "SigBox", "SigBoxPractice", "Special", "Grid"],
        18 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox", "ScreenChart"],
        19 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox", "Grid"],
        20 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox"],
        21 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "Grid"],
        22 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle"],
        23 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox"],
        24 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox"],
        25 => &["StaticText", "PatImage", "Grid", "Special", "Line", "Rectangle"],
        26 => &["Grid", "Special"],
        27 => &["OutputText", "InputField", "StaticText", "Image", "Line", "Rectangle", "CheckBox", "PatImage", "ComboBox", "SigBox"],
        _ => &[],
    }
}
