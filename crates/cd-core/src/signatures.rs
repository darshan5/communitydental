//! What the signature boxes outside sheets sign (24.3's SignatureBoxWrapper with its own SignatureBox, not a Topaz
//! pad): the key text each window builds, and reading a stored signature back the way FillSignature does.
//!
//! Two modes, as in 24.3:
//! - default (procedure notes, group notes, appended notes, payment plans): the AES key is the MD5 of the key text;
//! - key string (treatment plans): the key text is first hashed to 16 characters with GetHashStringForSignature,
//!   and those characters are the AES key themselves.
//!
//! The drawn points are stored as `sig::points_text` writes them, encrypted with `sig::encrypt` or
//! `sig::encrypt_key_string`.
use crate::format::short_date_raw;
use crate::sheets_fill::sig;
use chrono::NaiveDate;

/// Procedures.GetSignatureKeyData: the note (or the note as typed) and the note's user, with "\r\n" as "\n".
pub fn proc_note_key(note: &str, user_num: i64) -> String {
    format!("{note}{user_num}").replace("\r\n", "\n")
}

/// FormProcGroup.GetSignatureKey (and FormProcNoteAppend's for a group note): the procedure and completion dates as
/// short dates, the user, the note and the group's item numbers in order, with "\r\n" as "\n".
pub fn group_note_key(proc_date: NaiveDate, date_entry_c: NaiveDate, user_num: i64, note: &str, item_nums: &[i64]) -> String {
    let mut k = format!("{}{}{}{}", short_date_raw(proc_date), short_date_raw(date_entry_c), user_num, note);
    for n in item_nums {
        k += &n.to_string();
    }
    k.replace("\r\n", "\n")
}

/// TreatPlans.GetKeyDataForSignatureHash: the plan's note, its date as yyyyMMdd, the typed patient and practice
/// names, then each saved line's description and patient amount (two decimals), in ItemOrder.
pub fn tp_key(note: &str, date_tp: NaiveDate, sig_text: &str, sig_practice_text: &str, lines: &[(String, f64)]) -> String {
    let mut k = format!("{note}{}{sig_text}{sig_practice_text}", date_tp.format("%Y%m%d"));
    for (descript, pat_amt) in lines {
        k += descript;
        k += &format!("{pat_amt:.2}");
    }
    k
}

/// PayPlans.GetKeyDataForSignature: APR, number of payments, payment amount (two decimals), the charge frequency's
/// description, the patient's and guarantor's first-or-preferred-and-last names, hashed to 16 characters.
pub fn pay_plan_key(apr: f64, number_of_payments: i32, pay_amt: f64, frequency: i64, pat_name: &str, guar_name: &str) -> String {
    let freq = match frequency {
        0 => "Weekly",
        1 => "Every Other Week",
        2 => "Specific Day of Month",
        3 => "Monthly",
        4 => "Quarterly",
        _ => "",
    };
    sig::hash_string(&format!("{}{number_of_payments}{pay_amt:.2}{freq}{pat_name}{guar_name}", crate::report_daily::dotnet_double(apr)))
}

/// Patients.GetNameFirstOrPrefL: the preferred name (else the first name), a space, the last name.
pub fn name_first_or_pref_l(l_name: &str, f_name: &str, preferred: &str) -> String {
    let mut s = if preferred.is_empty() { f_name.to_string() } else { preferred.to_string() };
    if !s.is_empty() {
        s.push(' ');
    }
    s + l_name
}

/// Procedures.AutoNotePromptRegex, \[Prompt:"[a-zA-Z_0-9 ]+"\]: the note still has an auto note prompt.
pub fn has_auto_note_prompt(note: &str) -> bool {
    let mut rest = note;
    while let Some(i) = rest.find("[Prompt:\"") {
        let after = &rest[i + 9..];
        let n = after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == ' ').count();
        if n > 0 && after[n..].starts_with("\"]") {
            return true;
        }
        rest = &rest[i + 1..];
    }
    false
}

/// A stored signature as the box shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SigShown {
    /// The drawn points ("" when none).
    pub points: String,
    /// "Invalid Signature": something it signed has changed (or it can't be read).
    pub invalid: bool,
}

/// FillSignature in the default mode: the key text with "\r\n" as "\n", then as it is, then with every newline as
/// "\r\n" (24.3's three tries for notes saved through different text boxes).
pub fn fill_default(key: &str, signature: &str) -> SigShown {
    if signature.is_empty() {
        return SigShown::default();
    }
    let tries = [key.replace("\r\n", "\n"), key.to_string(), key.replace("\r\n", "\n").replace('\n', "\r\n")];
    for k in tries {
        if let Some(p) = sig::decrypt(&k, signature) {
            return SigShown { points: p, invalid: false };
        }
    }
    SigShown { points: String::new(), invalid: true }
}

/// FillSignature in the treatment plan mode: the same three tries, each hashed to the 16-character key first.
pub fn fill_key_string(key: &str, signature: &str) -> SigShown {
    if signature.is_empty() {
        return SigShown::default();
    }
    let tries = [key.replace("\r\n", "\n"), key.to_string(), key.replace("\r\n", "\n").replace('\n', "\r\n")];
    for k in tries {
        if let Some(p) = sig::decrypt_key_string(&sig::hash_string(&k), signature) {
            return SigShown { points: p, invalid: false };
        }
    }
    SigShown { points: String::new(), invalid: true }
}

/// GetSignature in the default mode: the points encrypted under the key text ("" for a blank box).
pub fn sign_default(key: &str, points: &str) -> String {
    sig::encrypt(key, points)
}

/// GetSignature in the treatment plan mode (FormTPsign passes the already hashed key, GetKeyDataForSignatureSaving).
pub fn sign_key_string(key: &str, points: &str) -> String {
    sig::encrypt_key_string(&sig::hash_string(key), points)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_detects_changes() {
        let k = proc_note_key("Note line\r\nsecond", 7);
        assert_eq!(k, "Note line\nsecond7");
        let s = sign_default(&k, "1,2;3,4;0,0");
        assert_eq!(fill_default(&k, &s), SigShown { points: "1,2;3,4;0,0".into(), invalid: false });
        assert!(fill_default(&proc_note_key("Note line\nchanged", 7), &s).invalid);
        let t = tp_key("n", NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(), "Ann", "", &[("D1110 Cleaning".into(), 12.5)]);
        assert_eq!(t, "n20261201AnnD1110 Cleaning12.50");
        let ts = sign_key_string(&t, "5,5;0,0");
        assert!(!ts.is_empty());
        assert_eq!(fill_key_string(&t, &ts).points, "5,5;0,0");
        assert_eq!(sig::hash_string("x").len(), 16);
        assert_eq!(sign_default("k", ""), "");
        assert!(has_auto_note_prompt("x [Prompt:\"Tooth num\"] y"));
        assert!(!has_auto_note_prompt("x [Prompt:\"\"] [Prompt:\"a-b\"] [[Old]]"));
    }
}

impl crate::Session {
    /// A payment plan's signature as its window shows it (FillSignature with PayPlans.GetKeyDataForSignature): None
    /// when unsigned.
    pub fn pay_plan_sig_shown(&mut self, plan: &cd_model::PayPlan) -> crate::Result<Option<SigShown>> {
        if plan.signature.is_empty() {
            return Ok(None);
        }
        let name = |s: &mut crate::Session, n: i64| -> crate::Result<String> {
            Ok(s.db.select_one::<cd_model::Patient>(n)?.map(|p| name_first_or_pref_l(&p.l_name, &p.f_name, &p.preferred)).unwrap_or_default())
        };
        let (pat, guar) = (name(self, plan.pat_num)?, name(self, plan.guarantor)?);
        let key = pay_plan_key(plan.apr, plan.number_of_payments, plan.pay_amt, plan.charge_frequency.0 as i64, &pat, &guar);
        Ok(Some(fill_default(&key, &plan.signature)))
    }
}
