//! Clinic rules shared by the Manage windows (billing, send claims, emails, recall list, batch insurance, deposits,
//! payments): kept apart from clinics.rs (the clinic setup and the current clinic).
use crate::Result;
use cd_db::Db;

/// PrefC.HasClinicsEnabled.
pub fn on(db: &mut Db) -> Result<bool> {
    Ok(db.pref("EasyNoClinics")?.as_deref() == Some("0"))
}

/// ControlAccount's new payment (and FormPayment's IsNew default): 0 without clinics; with clinics by
/// PaymentClinicSetting: PatientDefaultClinic (1) the patient's clinic, SelectedExceptHQ (2) the selected clinic or the
/// patient's at headquarters, otherwise (0) the selected clinic.
pub fn new_payment_clinic(db: &mut Db, pat_clinic: i64) -> Result<i64> {
    if !on(db)? {
        return Ok(0);
    }
    let selected = crate::clinics::current();
    Ok(match db.pref("PaymentClinicSetting")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) {
        1 => pat_clinic,
        2 => {
            if selected == 0 {
                pat_clinic
            } else {
                selected
            }
        }
        _ => selected,
    })
}
