//! Ortho chart signatures (FormOrthoChart with its SignatureBoxWrapper in the OrthoChart mode).
//!
//! A row's signature is stored in orthochartrow.Signature as "0:" + the signature (OrthoSignature.ToString; the first
//! character says whether a Topaz pad signed it). What it signs (OrthoCharts.GetKeyDataForSignatureHash): the service
//! date as yyyyMMdd (or the whole DateTime.ToString() when it has a time), then each filled cell's field name and value,
//! in field name order, leaving out the Signature column itself. The box hashes that text to the 16-character key
//! (OrthoCharts.GetHashStringForSignature) and encrypts the drawn points with it, as treatment plans do. Rows signed
//! before 24.3 dropped the patient's name from the key are checked a second time with the first and last name in front.
use super::OrthoChartWin;
use crate::signatures::{fill_key_string, sign_key_string, SigShown};
use crate::{fail, Result, Session};
use cd_model::{OrthoChart, Userod};
use chrono::NaiveDateTime;

/// OrthoSignature.GetSigString: the signature after the "0:" or "1:" in front ("" for anything shorter than 3).
pub fn sig_string(db: &str) -> &str {
    if db.chars().count() < 3 {
        return "";
    }
    db.char_indices().nth(2).map_or("", |(i, _)| &db[i..])
}

/// OrthoSignature's IsTopaz: 24.3 compares the first character with the number 1 (not '1'), so only a stored
/// character 1 counts.
pub fn is_topaz(db: &str) -> bool {
    db.chars().count() >= 3 && db.starts_with('\u{1}')
}

/// OrthoCharts.GetKeyDataForSignatureHash.
pub fn key_data(pat_name: Option<(&str, &str)>, charts: &[&OrthoChart], date_service: NaiveDateTime) -> String {
    let mut k = String::new();
    if let Some((f, l)) = pat_name {
        k += f;
        k += l;
    }
    if date_service.time() == chrono::NaiveTime::MIN {
        k += &date_service.format("%Y%m%d").to_string();
    } else {
        k += &crate::format::date_time(date_service);
    }
    // OrderBy(x => x.FieldName): a stable sort with the culture comparison.
    let mut idx: Vec<usize> = (0..charts.len()).collect();
    idx.sort_by(|&a, &b| crate::format::compare_codes(&charts[a].field_name, &charts[b].field_name).then(a.cmp(&b)));
    for i in idx {
        k += &charts[i].field_name;
        k += &charts[i].field_value;
    }
    k
}

/// LogOrthoChartsUsedForSigHash's text.
fn charts_log(charts: &[&OrthoChart], validating: bool, for_pat_num: bool) -> String {
    let vals: Vec<String> = charts.iter().map(|c| format!("FieldName={} FieldValue={}", c.field_name, c.field_value)).collect();
    let tf = |b: bool| if b { "True" } else { "False" };
    format!("OrthoCharts used for sig has.  OrthoCharts Count: {} values: {}\r\nIsValidating: {} IsForPatNum: {}", charts.len(), vals.join(","), tf(validating), tf(for_pat_num))
}

/// What DisplaySignature shows for a row.
#[derive(Clone, Debug, Default)]
pub struct OrthoSigShow {
    /// The Signature column: "", "Signed" or "Invalid".
    pub cell: String,
    /// The row's color: pale green when valid, pale pink when invalid, none when unsigned.
    pub back: Option<u32>,
    /// What the box shows.
    pub shown: SigShown,
    /// textUser: this window's user, or for a valid signature the user who signed the row.
    pub user_text: String,
}

impl Session {
    /// The Signature display field's Description ("" when there is none): the cells of that name are left out of what
    /// is signed.
    fn ortho_sig_col(w: &OrthoChartWin) -> String {
        w.fields.iter().find(|f| f.internal_name == "Signature").map(|f| f.description.clone()).unwrap_or_default()
    }

    /// Userods.CanUserSignNote: with NotesProviderSignatureOnly on, only providers sign.
    pub fn ortho_can_sign(&mut self, user: &Userod) -> Result<bool> {
        Ok(!(self.pref_is("NotesProviderSignatureOnly", "1")? && user.prov_num == 0))
    }

    /// DisplaySignature for a row (an index into `w.rows`).
    pub fn ortho_sig_display(&mut self, w: &OrthoChartWin, i: usize) -> Result<OrthoSigShow> {
        let r = &w.rows[i];
        let mut out = OrthoSigShow { user_text: w.user.user_name.clone(), ..Default::default() };
        let sig = sig_string(&r.row.signature);
        if sig.is_empty() {
            return Ok(out);
        }
        let col = Self::ortho_sig_col(w);
        let dt = r.row.date_time_service;
        let charts: Vec<&OrthoChart> = r.charts.iter().filter(|c| !c.field_value.is_empty() && c.field_name != col).collect();
        let u = w.user.user_num;
        self.ortho_log(w, &charts_log(&charts, true, false), u)?;
        // A Topaz signature can't be read without the pad's library: it shows as not valid.
        let mut shown = if is_topaz(&r.row.signature) { SigShown { points: String::new(), invalid: true } } else { fill_key_string(&key_data(None, &charts, dt), sig) };
        if shown.invalid && !is_topaz(&r.row.signature) {
            // Signed when the patient's name was part of the key (only the cells dated on the service date).
            let charts: Vec<&OrthoChart> = r.charts.iter().filter(|c| c.date_service.and_hms_opt(0, 0, 0) == Some(dt) && !c.field_value.is_empty() && c.field_name != col).collect();
            self.ortho_log(w, &charts_log(&charts, true, true), u)?;
            shown = fill_key_string(&key_data(Some((&w.pat.f_name, &w.pat.l_name)), &charts, dt), sig);
        }
        let row = r.row.clone();
        if shown.invalid {
            self.ortho_log_row(w, "DisplaySignature(), invalid red", &row, 0)?;
            out.cell = "Invalid".into();
            out.back = Some(0xFFDCDC);
        } else {
            self.ortho_log_row(w, "DisplaySignature(), valid green", &row, 0)?;
            out.cell = "Signed".into();
            out.back = Some(0xDCFFE1);
            out.user_text = self.db.select_one::<Userod>(r.row.user_num)?.map(|u| u.user_name).unwrap_or_default();
        }
        out.shown = shown;
        Ok(out)
    }

    /// SaveSignatureToDict for a row: after Change User the row takes the locked user; then, when the row may be edited
    /// and the box was signed or cleared since it was shown, the drawn points are signed under the row's cells and
    /// stored when they differ, with this window's user.
    pub fn ortho_sig_save(&mut self, w: &mut OrthoChartWin, v: &super::OView, i: usize, points: &str, sig_changed: bool) -> Result<()> {
        if !w.show_sig_box {
            return Ok(());
        }
        let u = w.user.user_num;
        let row = w.rows[i].row.clone();
        self.ortho_log_row(w, "SaveSignatureToDict()", &row, u)?;
        if w.changed_user {
            w.rows[i].row.user_num = w.user_num_locked;
            w.changed_user = false;
        }
        let dt = w.rows[i].row.date_time_service;
        if !self.ortho_can_edit_row(w, dt, v)? {
            return Ok(());
        }
        if !sig_changed {
            return Ok(());
        }
        let col = Self::ortho_sig_col(w);
        let key = {
            let charts: Vec<&OrthoChart> = w.rows[i].charts.iter().filter(|c| c.field_name != col && !c.field_value.is_empty()).collect();
            let t = charts_log(&charts, false, false);
            (key_data(None, &charts, dt), t)
        };
        let (key, t) = key;
        self.ortho_log(w, &t, u)?;
        let sig = sign_key_string(&key, points);
        if sig_string(&w.rows[i].row.signature) != sig {
            w.has_changed = true;
            w.rows[i].row.signature = format!("0:{sig}");
            w.rows[i].row.user_num = u;
        }
        Ok(())
    }

    /// ClearSignature for a row.
    pub fn ortho_sig_clear(&mut self, w: &mut OrthoChartWin, i: usize) -> Result<()> {
        let u = w.user.user_num;
        let row = w.rows[i].row.clone();
        self.ortho_log_row(w, "ClearSignature()", &row, u)?;
        if !sig_string(&w.rows[i].row.signature).is_empty() {
            w.has_changed = true;
        }
        w.rows[i].row.signature = String::new();
        Ok(())
    }

    /// butChangeUser_Click: 24.3's simple-switch log-on, then the row's signature is cleared for the new user to sign.
    /// A different user takes the lock in this window (the database lock becomes -5, "changed locally").
    pub fn ortho_change_user(&mut self, w: &mut OrthoChartWin, v: &super::OView, grid_row: Option<usize>, name: &str, password: &str) -> Result<()> {
        let Some(gr) = grid_row else { return fail("Please select a ortho chart first.") };
        let i = v.row_of[gr];
        let dt = w.rows[i].row.date_time_service;
        if !self.ortho_can_edit_row(w, dt, v)? {
            return fail("You need either Ortho Chart Edit (full) or Ortho Chart Edit (same user, signed) to edit this ortho chart.");
        }
        let user = crate::auth::check_user_password(&mut self.db, name, password)?;
        let old = w.user.user_num;
        w.user = user;
        let new = w.user.user_num;
        self.ortho_sig_clear(w, i)?;
        if new == old {
            w.changed_user = true;
            return Ok(());
        }
        self.ortho_lock_set(w.pat.pat_num, -5)?;
        w.user_num_locked = new;
        w.locked_label = format!("Locked by: {}", w.user.user_name);
        w.locked_by_me = true;
        w.changed_user = true;
        Ok(())
    }
}
