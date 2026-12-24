//! Account - General (UserControlAccountGeneral).
use super::{pin_date_t, pout_date_t, stop, PrefsWindow, Saver};
use crate::{fail, Result, Session};
use cd_model::*;

/// The Account - General page.
#[derive(Clone, Debug, Default)]
pub struct AccountGeneral {
    pub balances_dont_subtract_ins: bool,
    pub show_payment_nums: bool,
    pub show_family_comm: bool,
    pub commlog_auto_save: bool,
    pub invoice_show_writeoffs: bool,
    pub allow_future_trans: bool,
    pub allow_future_payments: bool,
    pub allow_future_debits: bool,
    /// When the running aging started (DateTime.ToString()), blank when none.
    pub aging_begin: String,
    /// Automated aging run time (ToShortTimeString), blank to disable.
    pub aging_time: String,
    /// The box was typed in since its last Validating event.
    pub aging_dirty: bool,
}

const AGING_MSG: &str = "Automated Aging Run Time must be blank or a valid time of day.";

/// TextAgingServiceTimeDue_Validating: blank or a valid time becomes the shared preference (a time typed alone is on
/// today's date, as DateTime.TryParse gives it); otherwise 24.3's message and no change.
pub fn aging_time_validating(w: &mut PrefsWindow) -> Option<&'static str> {
    w.acct.aging_dirty = false;
    let t = w.acct.aging_time.trim();
    if t.is_empty() {
        w.synced.insert("AgingServiceTimeDue".into(), String::new());
        return None;
    }
    match super::parse_time_text(t, w.today) {
        Some(d) => {
            w.synced.insert("AgingServiceTimeDue".into(), pout_date_t(d));
            None
        }
        None => Some(AGING_MSG),
    }
}

impl Session {
    pub(super) fn prefs_fill_account(&mut self, w: &mut PrefsWindow) -> Result<()> {
        let b = |n: &str| w.bool(n);
        let a = AccountGeneral {
            balances_dont_subtract_ins: b("BalancesDontSubtractIns"),
            show_payment_nums: b("AccountShowPaymentNums"),
            show_family_comm: b("ShowAccountFamilyCommEntries"),
            commlog_auto_save: b("CommLogAutoSave"),
            invoice_show_writeoffs: b("InvoicePaymentsGridShowNetProd"),
            allow_future_trans: b("FutureTransDatesAllowed"),
            allow_future_payments: b("AllowFutureInsPayments"),
            allow_future_debits: b("AccountAllowFutureDebits"),
            aging_begin: pin_date_t(w.raw("AgingBeginDateTime")).map(crate::format::date_time).unwrap_or_default(),
            aging_time: pin_date_t(w.sync_raw("AgingServiceTimeDue")).map(crate::format::short_time).unwrap_or_default(),
            aging_dirty: false,
        };
        w.acct = a;
        Ok(())
    }

    /// The Clear button by the aging start: needs SecurityAdmin and a start to clear (24.3 does nothing otherwise:
    /// Ok(false)); after the question it clears the preference at once with the Prefs signal.
    pub fn prefs_clear_aging_begin_allowed(&mut self, w: &PrefsWindow) -> Result<bool> {
        self.require(EnumPermType::SecurityAdmin)?;
        Ok(pin_date_t(w.raw("AgingBeginDateTime")).is_some())
    }

    pub fn prefs_clear_aging_begin(&mut self, w: &mut PrefsWindow) -> Result<()> {
        if !self.prefs_clear_aging_begin_allowed(w)? {
            return fail("");
        }
        w.acct.aging_begin.clear();
        let mut cache = std::mem::take(&mut w.cache);
        let r = Saver { s: self, cache: &mut cache }.string("AgingBeginDateTime", "");
        w.cache = cache;
        r?;
        self.prefs_signal_type(InvalidType::Prefs)
    }
}

/// The question before clearing.
pub const CLEAR_AGING_QUESTION: &str = "This will override the lock on the famaging table, potentially allowing a second connection to start the aging calculations which could cause both calculations to fail.  If this happens, this flag will need to be cleared again and aging started by a single connection.\r\nAre you sure you want to clear this value?";

/// "Show family commlog entries by default" clicked.
pub const RESTART_NOTICE: &str = "You will need to restart the program for the change to take effect.";

/// SaveAccountGeneral.
pub(super) fn save_general(sv: &mut Saver, a: &AccountGeneral, today: chrono::NaiveDate) -> Result<bool> {
    if !a.aging_time.trim().is_empty() && super::parse_time_text(&a.aging_time, today).is_none() {
        return stop(AGING_MSG);
    }
    let mut c = false;
    c |= sv.bool("BalancesDontSubtractIns", a.balances_dont_subtract_ins)?;
    c |= sv.bool("ShowAccountFamilyCommEntries", a.show_family_comm)?;
    c |= sv.bool("CommLogAutoSave", a.commlog_auto_save)?;
    c |= sv.bool("AccountShowPaymentNums", a.show_payment_nums)?;
    c |= sv.bool("InvoicePaymentsGridShowNetProd", a.invoice_show_writeoffs)?;
    c |= sv.bool("FutureTransDatesAllowed", a.allow_future_trans)?;
    c |= sv.bool("AllowFutureInsPayments", a.allow_future_payments)?;
    c |= sv.bool("AccountAllowFutureDebits", a.allow_future_debits)?;
    Ok(c)
}
