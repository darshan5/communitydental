//! The audit trail (SecurityLogs, SecurityLogHashes).
use crate::{auth::utf16, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use cd_db::Db;
use cd_model::{table::MIN_DATETIME, EnumPermType, SecurityLog, SecurityLogHash, Userod};
use sha2::Digest;

pub fn write(db: &mut Db, user: &Userod, perm: EnumPermType, pat_num: i64, text: &str, f_key: i64) -> Result<()> {
    write_full(db, user, perm, pat_num, text, f_key, cd_model::table::MIN_DATETIME)
}

/// With the time the row was last changed before (DateTPrevious), for entries about a changed record.
pub fn write_full(db: &mut Db, user: &Userod, perm: EnumPermType, pat_num: i64, text: &str, f_key: i64, previous: chrono::NaiveDateTime) -> Result<()> {
    let mut log = SecurityLog {
        date_t_previous: previous,
        perm_type: perm,
        user_num: user.user_num,
        log_text: text.into(),
        comp_name: std::env::var("COMPUTERNAME").unwrap_or_default(),
        pat_num,
        f_key,
        ..Default::default()
    };
    let num = db.insert(&mut log)?;
    // Without its hash, the audit trail window shows the entry in red, as if someone had altered it.
    if db.has_table("securityloghash") {
        if let Some(saved) = db.select_one::<SecurityLog>(num)? {
            db.insert(&mut SecurityLogHash { security_log_num: num, log_hash: hash(&saved), ..Default::default() })?;
        }
    }
    Ok(())
}

pub fn hash(log: &SecurityLog) -> String {
    let mut s = format!("{}{}{}{}{}", log.perm_type.0, log.user_num, log.log_date_time.format("%Y-%m-%d %H:%M:%S"), log.log_text, log.pat_num);
    if log.date_t_previous != MIN_DATETIME {
        s += &log.date_t_previous.format("%Y-%m-%d %H:%M:%S").to_string();
    }
    STANDARD.encode(sha2::Sha256::digest(utf16(&s)))
}
