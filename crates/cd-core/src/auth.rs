//! Logging on (Userods.CheckUserAndPassword, Authentication).
use crate::{fail, security_log, Result, Session};
use base64::{engine::general_purpose::STANDARD, Engine};
use cd_db::Db;
use cd_model::{table::MIN_DATETIME, EnumPermType, UserGroupAttach, Userod};
use chrono::{Datelike, NaiveDateTime, TimeDelta};
use sha3::Digest;

const MAX_ATTEMPTS: u8 = 5;

pub fn user_names(db: &mut Db) -> Result<Vec<String>> {
    let users = db.select::<Userod>("WHERE IsHidden = 0 AND UserNumCEMT = 0 ORDER BY UserName", ())?;
    Ok(users.into_iter().map(|u| u.user_name).collect())
}

pub fn log_on(mut db: Db, name: &str, password: &str) -> std::result::Result<Session, (Db, crate::Error)> {
    match check(&mut db, name, password) {
        Ok((user, groups)) => {
            let mut s = Session { db, user, groups, today_override: None };
            // Clinics.LoadClinicNumForUser: the clinic this workstation starts in.
            if let Err(e) = s.clinic_load_for_user() {
                return Err((s.db, e));
            }
            Ok(s)
        }
        Err(e) => Err((db, e)),
    }
}

/// Userods.CheckUserAndPassword, as FormLogOn's simple switch uses it (Change User in a task): the user and password
/// checked with the failed-attempt count kept, and no log-on entry.
pub fn check_user_password(db: &mut Db, name: &str, password: &str) -> Result<Userod> {
    let found = db.select::<Userod>("WHERE UserName = ? AND IsHidden = 0", (name,))?;
    let Some(old) = found.into_iter().find(|u| u.user_name.to_lowercase() == name.to_lowercase()) else {
        return fail("Invalid username or password.");
    };
    let now = db.now()?;
    if is_locked_out(&old, now) {
        return fail("Account has been locked due to failed log in attempts.\nCall your security admin to unlock your account or wait at least 5 minutes.");
    }
    let valid = check_password(&old.password, password);
    let mut user = old.clone();
    apply_attempt(&mut user, valid, now);
    db.update(&user, &old)?;
    if !valid {
        return fail("Invalid username or password.");
    }
    Ok(user)
}

fn check(db: &mut Db, name: &str, password: &str) -> Result<(Userod, Vec<i64>)> {
    let found = db.select::<Userod>("WHERE UserName = ? AND IsHidden = 0", (name,))?;
    let Some(old) = found.into_iter().find(|u| u.user_name.to_lowercase() == name.to_lowercase()) else {
        return fail("Invalid username or password.");
    };
    let now = db.now()?;
    if is_locked_out(&old, now) {
        return fail("Account has been locked due to failed log in attempts.\nCall your security admin to unlock your account or wait at least 5 minutes.");
    }
    let valid = check_password(&old.password, password);
    let mut user = old.clone();
    apply_attempt(&mut user, valid, now);
    db.update(&user, &old)?;
    if !valid {
        return fail("Invalid username or password.");
    }
    // Rules this program cannot apply yet must stop the user, not be ignored.
    if user.is_password_reset_required {
        return fail("You have to change your password. Log on to your main dental program once to do that.");
    }
    let groups: Vec<i64> =
        db.select::<UserGroupAttach>("WHERE UserNum = ?", (user.user_num,))?.into_iter().map(|x| x.user_group_num).collect();
    security_log::write(db, &user, EnumPermType::UserLogOnOff, 0, &format!("User: {} has logged on.", user.user_name), 0)?;
    Ok((user, groups))
}

impl Session {
    pub fn log_off(mut self) -> Result<Db> {
        self.clinic_log_off()?;
        let text = format!("User: {} has logged off.", self.user.user_name);
        security_log::write(&mut self.db, &self.user, EnumPermType::UserLogOnOff, 0, &text, 0)?;
        Ok(self.db)
    }
}

fn is_locked_out(user: &Userod, now: NaiveDateTime) -> bool {
    user.date_t_fail.year() > 1880 && now - user.date_t_fail < TimeDelta::minutes(5) && user.failed_attempts >= MAX_ATTEMPTS
}

fn apply_attempt(user: &mut Userod, valid: bool, now: NaiveDateTime) {
    if user.date_t_fail.year() > 1880 && now - user.date_t_fail > TimeDelta::minutes(5) {
        user.failed_attempts = 0;
        user.date_t_fail = MIN_DATETIME;
    }
    if !valid {
        user.date_t_fail = now;
        user.failed_attempts = user.failed_attempts.saturating_add(1);
    }
}

/// Authentication.CheckPassword: whether `typed` is the stored password.
pub(crate) fn password_matches(stored: &str, typed: &str) -> bool {
    check_password(stored, typed)
}

/// `stored` is "HashType$Salt$Hash", or an older bare MD5, or empty for no password.
fn check_password(stored: &str, typed: &str) -> bool {
    if stored.is_empty() {
        return typed.is_empty();
    }
    let parts: Vec<&str> = stored.split('$').collect();
    let (kind, salt, hash) = match parts[..] {
        ["None" | "0", salt, hash] => ("None", salt, hash),
        ["MD5" | "1", salt, hash] => ("MD5", salt, hash),
        ["MD5_ECW" | "2", salt, hash] => ("MD5_ECW", salt, hash),
        ["SHA3_512" | "3", salt, hash] => ("SHA3_512", salt, hash),
        _ if stored.len() == 24 && stored.ends_with("==") && !stored.contains('$') => ("MD5", "", stored),
        // Anything else would be a password in plain text; no version writes those.
        _ => return false,
    };
    let computed = match kind {
        "None" => return typed.is_empty(),
        _ if typed.is_empty() => String::new(),
        "MD5" => STANDARD.encode(md5::Md5::digest(utf16(&format!("{salt}{typed}")))),
        "SHA3_512" => STANDARD.encode(sha3::Sha3_512::digest(utf16(&format!("{salt}{typed}")))),
        _ => return false,
    };
    computed.len() == hash.len() && computed.bytes().zip(hash.bytes()).fold(0, |a, (x, y)| a | (x ^ y)) == 0
}

/// .NET's Encoding.Unicode.
pub(crate) fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passwords() {
        assert!(check_password("", ""));
        assert!(!check_password("", "x"));
        let sha = format!("SHA3_512$salt${}", STANDARD.encode(sha3::Sha3_512::digest(utf16("saltPass1"))));
        assert!(check_password(&sha, "Pass1"));
        assert!(!check_password(&sha, "pass1"));
        assert!(!check_password(&sha, ""));
        assert!(!check_password("plain", "plain"));
    }
    #[test]
    fn lock_out() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let mut u = Userod::default();
        for _ in 0..5 {
            assert!(!is_locked_out(&u, now));
            apply_attempt(&mut u, false, now);
        }
        assert!(is_locked_out(&u, now + TimeDelta::minutes(4)));
        assert!(!is_locked_out(&u, now + TimeDelta::minutes(6)));
        apply_attempt(&mut u, true, now + TimeDelta::minutes(6));
        assert_eq!((u.failed_attempts, u.date_t_fail), (0, MIN_DATETIME));
    }
}
