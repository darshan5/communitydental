//! The replacement fields window (FrmMessageReplacements) in its default list: type, field, description. Fields of a type
//! the caller doesn't support show in red and can't be picked.

/// The fields, in 24.3's order: (type, field, description).
pub const FIELDS: &[(&str, &str, &str)] = &[
    ("Mount", "[MountProv]", "Provider of the mount, First Last Suffix."),
    ("Mount", "[SubscriberID]", "Subscriber ID on the patient's primary insurance."),
    ("Office", "[OfficeName]", "The practice or clinic name."),
    ("Office", "[OfficePhone]", "The practice or clinic phone number in standard format."),
    ("Patient", "[FName]", "The patient's first name."),
    ("Patient", "[LName]", "The patient's last name."),
    ("Patient", "[PatientMiddleInitial]", "The patient's middle initial."),
    ("Patient", "[LNameLetter]", "The first letter of the patient's last name, capitalized."),
    ("Patient", "[NameF]", "The patient's first name.  Same as FName."),
    ("Patient", "[NameFL]", "The patient's first name, a space, then the patient's last name."),
    ("Patient", "[NamePreferredOrFirst]", "The patient's preferred name. This will default to their first name if no preferred name exists."),
    ("Patient", "[PatientTitle]", "The patient's title."),
    ("Patient", "[PatNum]", "The patient's account number."),
    ("Patient", "[ChartNumber]", "The patient's chart number."),
    ("Patient", "[WirelessPhone]", "The patient's wireless phone number."),
    ("Patient", "[HmPhone]", "The patient's home phone number."),
    ("Patient", "[WkPhone]", "The patient's work phone number."),
    ("Patient", "[Birthdate]", "The patient's birthdate. The format is culture-sensitive."),
    ("Patient", "[Birthdate_yyyyMMdd]", "The patient's birthdate in the format yyyyMMdd."),
    ("Patient", "[SSN]", "The patient's social security number."),
    ("Patient", "[Address]", "The patient's address."),
    ("Patient", "[Address2]", "The patient's address2."),
    ("Patient", "[City]", "The patient's city."),
    ("Patient", "[State]", "The patient's state."),
    ("Patient", "[Zip]", "The patient's zip code."),
    ("Patient", "[ReferredFromProvNameFL]", "The first and last name of the provider that referred the patient."),
    ("Patient", "[MonthlyCardsOnFile]", "Masked list of the patient's monthly credit cards on file."),
    ("Patient", "[PatientPreferredName]", "The patient's preferred name."),
    ("Patient", "[PatientGenderMF]", "The patient's gender in the format M-Male and F-Female."),
    ("Patient", "[PrimaryProviderNameFLSuffix]", "The patient's primary provider's Name. (ex: Jordan Sparks, DMD)"),
    ("Patient", "[GuarantorPatNum]", "The patient's guarantor's PatNum."),
    ("Patient", "[GuarantorNameF]", "The patient's guarantor's first name."),
    ("Patient", "[GuarantorNameL]", "The patient's guarantor's last name."),
    ("Patient", "[GuarantorMiddleInitial]", "The patient's guarantor's middle initial."),
    ("Patient", "[GuarantorTitle]", "The patient's guarantor's title."),
    ("Patient", "[GuarantorHmPhone]", "The patient's guarantor's home phone number."),
    ("Patient", "[GuarantorWkPhone]", "The patient's guarantor's work phone number."),
    ("Patient", "[GuarantorAddress]", "The patient's guarantor's address."),
    ("Patient", "[GuarantorAddress2]", "The patient's guarantor's address2."),
    ("Patient", "[GuarantorCity]", "The patient's guarantor's city."),
    ("Patient", "[GuarantorState]", "The patient's guarantor's state."),
    ("Patient", "[GuarantorZip]", "The patient's guarantor's zip code."),
    ("Family", "[FamilyList]", "List of the patient's family members, one per line."),
    ("Appointment", "[ApptDate]", "The appointment date."),
    ("Appointment", "[ApptTime]", "The appointment time."),
    ("Appointment", "[ApptDayOfWeek]", "The day of the week the appointment falls on."),
    ("Appointment", "[ApptProcsList]", "The procedures attached to the appointment, one per line, including procedure date and layman's term."),
    ("Appointment", "[date]", "The appointment date.  Synonym of ApptDate."),
    ("Appointment", "[time]", "The appointment time.  Synonym of ApptTime."),
    ("Recall", "[DueDate]", "Max selected recall date for the patient."),
    ("Recall", "[URL]", "The link where a patient can go to schedule a recall from the web."),
    ("User", "[UserNameF]", "The first name of the person who is currently logged in."),
    ("User", "[UserNameL]", "The last name of the person who is currently logged in."),
    ("User", "[UserNameFL]", "The first name, a space, then the last name of the person who is currently logged in."),
    ("Office", "[OfficePhone]", "The practice or clinic phone number in standard format."),
    ("Office", "[OfficeFax]", "The practice or clinic fax number in standard format."),
    ("Office", "[OfficeName]", "The practice or clinic name."),
    ("Office", "[OfficeAddress]", "The practice or clinic address."),
    ("PaymentPlan", "[APR]", "Annual Percentage Rate."),
    ("PaymentPlan", "[PaymentAmt]", "The amount of each payment plan charge."),
    ("PaymentPlan", "[ChargeFrequency]", "The frequency of charges being issued."),
    ("PaymentPlan", "[NumOfPayments]", "Total number of payments in an Old Payment Plan. Displays 0 for Payment Plans, formerly Dynamic Payment Plans."),
    ("Misc", "[CurrentMonth]", "The text description of the current month (ex December)."),
    ("Misc", "[ClinicNumCur]", "The currently selected clinic number or 0 if clinics are disabled"),
    ("Referral", "[ReferredFromProvInitialReferralNum]", "The 'ReferralNum' of the initial (oldest) 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvInitialNameF]", "The first name of the initial (oldest) 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvInitialNameL]", "The last name of the initial (oldest) 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvInitialPhone]", "The 'telephone' of the initial (oldest) 'Referred From' provider that is marked as 'Is Doctor'"),
    ("Referral", "[ReferredFromProvInitialAddress]", "The 'Address' of the initial (oldest) 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvInitialAddress2]", "The 'Address2' of the initial (oldest) 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvInitialCity]", "The city of the initial (oldest) 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvInitialState]", "The state of the initial (oldest) 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvInitialZip]", "The zipcode of the initial (oldest) 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvMostRecentReferralNum]", "The 'ReferralNum' of the most recent 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvMostRecentNameF]", "The first name of the most recent 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvMostRecentNameL]", "The last name of the most recent 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvMostRecentPhone]", "The 'Telephone' of the most recent 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvMostRecentAddress]", "The 'Address' of the most recent 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvMostRecentAddress2]", "The 'Address2' of the most recent 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvMostRecentCity]", "The city of the most recent 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvMostRecentState]", "The state of the most recent 'Referred From' provider that is marked as 'Is Doctor'."),
    ("Referral", "[ReferredFromProvMostRecentZip]", "The zipcode of the most recent 'Referred From' provider that is marked as 'Is Doctor'."),
];

/// Patients.ListPHIFields: fields that are protected health information.
pub const PHI_FIELDS: &[&str] = &["[LName]", "[NameFL]", "[NameLF]", "[WirelessPhone]", "[HmPhone]", "[WkPhone]", "[Birthdate]", "[Birthdate_yyyyMMdd]", "[SSN]", "[Address]", "[Address2]", "[City]", "[Zip]"];

/// Patients.IsFieldPHI (case ignored).
pub fn is_phi(field: &str) -> bool {
    PHI_FIELDS.iter().any(|f| f.eq_ignore_ascii_case(field))
}

/// Pressing OK on a row, or double-clicking it (PressOK): the field to insert, or 24.3's message.
pub fn pick(row: Option<usize>, supported: &[&str], allow_phi: bool) -> Result<&'static str, &'static str> {
    let Some(i) = row else { return Err("Please select a field.") };
    let (t, f, _) = FIELDS[i];
    if !supported.contains(&t) {
        return Err("The selected field is not supported for this method of communication.");
    }
    if !allow_phi && is_phi(f) {
        return Err("The selected field is considered Protected Health Information and this method of communication does not allow PHI.");
    }
    Ok(f)
}
