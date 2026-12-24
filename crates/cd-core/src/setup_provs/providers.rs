//! Lists > Providers (FormProviderSetup) and the provider window (FormProvEdit) with its identifiers
//! (FrmProviderIdentEdit). Dental school mode, clinics, eRx, the Web Sched picture and the patient move / user
//! creation tools are not built.
use crate::format::{parse_short_date, short_date_raw};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::Datelike;

/// The Providers list.
#[derive(Clone, Debug, Default)]
pub struct ProvList {
    pub provs: Vec<Provider>,
    /// RefreshStandard: (provider, user name, primary and secondary patient counts).
    pub rows: Vec<(i64, String, String, String)>,
    pub show_hidden: bool,
    pub show_deleted: bool,
    pub show_counts: bool,
    pub search: String,
    pub changed: bool,
    /// The grid's order after Up/Down, which swap rows on screen only (the next fill shows the table's order again).
    pub moved: Vec<i64>,
}

/// .NET's Color.Transparent.ToArgb(), which a provider saved with no appointment color gets.
pub const TRANSPARENT: i32 = 0x00FF_FFFF;

impl ProvList {
    fn prov(&self, n: i64) -> Option<&Provider> {
        self.provs.iter().find(|p| p.prov_num == n)
    }

    /// FillGrid: Abbrev, Last Name, First Name, User Name, Hidden, HideOnReports (and PriPats, SecPats). Deleted
    /// providers only with Show Deleted (red).
    pub fn grid(&self) -> Vec<(i64, Vec<String>, bool)> {
        let words: Vec<String> = self.search.to_lowercase().split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
        let mut out = vec![];
        let mut rows: Vec<&(i64, String, String, String)> = self.rows.iter().collect();
        if !self.moved.is_empty() {
            rows.sort_by_key(|r| self.moved.iter().position(|m| *m == r.0).unwrap_or(usize::MAX));
        }
        for (n, user, pri, sec) in rows {
            let Some(p) = self.prov(*n) else { continue };
            if !self.show_hidden && p.is_hidden {
                continue;
            }
            if !words.is_empty() && !words.iter().all(|w| [&p.abbr, &p.l_name, &p.f_name].iter().any(|c| c.to_lowercase().contains(w.as_str()))) {
                continue;
            }
            let deleted = p.prov_status == ProviderStatus::Deleted;
            if deleted && !self.show_deleted {
                continue;
            }
            let x = |b: bool| if b { "X".to_string() } else { String::new() };
            let mut c = vec![p.abbr.clone(), p.l_name.clone(), p.f_name.clone(), user.clone(), x(p.is_hidden), x(p.is_hidden_report)];
            if self.show_counts {
                c.push(pri.clone());
                c.push(sec.clone());
            }
            out.push((p.prov_num, c, deleted));
        }
        out
    }
}

/// The provider window.
#[derive(Clone, Debug, Default)]
pub struct ProvEdit {
    pub p: Provider,
    pub is_new: bool,
    /// The default (clinic 0) license row, and whether it existed.
    pub clinic0: ProviderClinic,
    pub clinic0_old: Option<ProviderClinic>,
    pub idents: Vec<ProviderIdent>,
    pub fee_scheds: Vec<FeeSched>,
    pub fee_index: usize,
    pub specialties: Vec<Def>,
    pub specialty_index: usize,
    /// None, then visible providers (full names).
    pub billing_provs: Vec<(i64, String)>,
    pub transparent: bool,
    pub term: String,
    pub birthdate: String,
    pub prod_goal: String,
    pub using_erx: bool,
    pub names_locked: bool,
}

/// A question the provider window asks before saving; answer by setting the matching flag in [`ProvAnswers`].
#[derive(Clone, Debug, PartialEq)]
pub enum ProvAsk {
    /// "You are about to hide the default ins billing provider. Continue?" (Yes/No).
    HideInsBilling,
    /// "This abbreviation is already in use by another provider.  Continue anyway?" (OK/Cancel).
    DuplicateAbbr,
    /// The eRx fee acknowledgement (Yes/No).
    Erx,
    /// "If there are any future hours on this provider's schedule, they will be removed..." (OK/Cancel).
    FutureSchedule,
}

#[derive(Clone, Debug, Default)]
pub struct ProvAnswers {
    pub hide_ins_billing: bool,
    pub duplicate_abbr: bool,
    pub erx: bool,
    pub future_schedule: bool,
}

pub enum ProvSave {
    Ask(ProvAsk),
    /// Saved; the outstanding claims of a provider whose term has passed, to show (empty: nothing to show).
    Done(String),
}

fn pref_num(s: &mut Session, name: &str) -> Result<i64> {
    Ok(s.db.pref(name)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

impl Session {
    fn prov_rows(&mut self, counts: bool) -> Result<Vec<(i64, String, String, String)>> {
        let mut sql = "SELECT Abbr,LName,FName,provider.IsHidden,provider.ItemOrder,provider.ProvNum,MAX(UserName) UserName,ProvStatus,IsHiddenReport ".to_string();
        if counts {
            sql += ",PatCountPri,PatCountSec ";
        }
        sql += "FROM provider LEFT JOIN userod ON userod.ProvNum=provider.ProvNum ";
        if counts {
            sql += "LEFT JOIN (SELECT PriProv, COUNT(*) PatCountPri FROM patient WHERE patient.PatStatus!=4 AND patient.PatStatus!=5 GROUP BY PriProv) patPri ON provider.ProvNum=patPri.PriProv  ";
            sql += "LEFT JOIN (SELECT SecProv,COUNT(*) PatCountSec FROM patient WHERE patient.PatStatus!=4 AND patient.PatStatus!=5 GROUP BY SecProv) patSec ON provider.ProvNum=patSec.SecProv ";
        }
        sql += "GROUP BY Abbr,LName,FName,provider.IsHidden,provider.ItemOrder,provider.ProvNum,ProvStatus,IsHiddenReport ";
        if counts {
            sql += ",PatCountPri,PatCountSec ";
        }
        sql += "ORDER BY ItemOrder";
        Ok(self
            .db
            .rows_text(&sql)?
            .into_iter()
            .map(|r| (r[5].as_i64(), r[6].as_str(), if counts { r[9].as_str() } else { String::new() }, if counts { r[10].as_str() } else { String::new() }))
            .collect())
    }

    /// RefreshTable: the rows, item orders renumbered 0, 1, 2... where they had gaps (saved, with the Providers signal).
    pub fn providers_refresh(&mut self, v: &mut ProvList) -> Result<()> {
        v.rows = self.prov_rows(v.show_counts)?;
        v.moved.clear();
        v.provs = self.db.select::<Provider>("ORDER BY ItemOrder", ())?;
        let mut changed = false;
        for (i, (n, ..)) in v.rows.clone().iter().enumerate() {
            if let Some(p) = v.provs.iter_mut().find(|p| p.prov_num == *n) {
                if p.item_order != i as i32 {
                    let old = p.clone();
                    p.item_order = i as i32;
                    self.db.update(&*p, &old)?;
                    changed = true;
                }
            }
        }
        if changed {
            crate::setup_provs::signal(self, InvalidType::Providers)?;
        }
        Ok(())
    }

    /// Lists > Providers. Dental school mode is not built.
    pub fn providers_open(&mut self) -> Result<ProvList> {
        if self.db.pref("EasyHideDentalSchools")?.as_deref() != Some("1") {
            return fail("The provider list in dental school mode is not built yet in this program.");
        }
        let mut v = ProvList { show_hidden: true, ..Default::default() };
        self.providers_refresh(&mut v)?;
        Ok(v)
    }

    /// Up / Down: the two providers swap item orders. `rows` is the grid's provider order.
    pub fn providers_move(&mut self, v: &mut ProvList, shown: &[i64], index: usize, up: bool) -> Result<Option<usize>> {
        let to = if up {
            if index == 0 {
                return Ok(Some(index));
            }
            index - 1
        } else {
            if index + 1 >= shown.len() {
                return Ok(Some(index));
            }
            index + 1
        };
        let (a, b) = (shown[index], shown[to]);
        let pa = v.prov(a).cloned().unwrap_or_default();
        let pb = v.prov(b).cloned().unwrap_or_default();
        let (mut na, mut nb) = (pa.clone(), pb.clone());
        na.item_order = pb.item_order;
        nb.item_order = pa.item_order;
        self.db.update(&na, &pa)?;
        self.db.update(&nb, &pb)?;
        for p in v.provs.iter_mut() {
            if p.prov_num == a {
                p.item_order = na.item_order;
            } else if p.prov_num == b {
                p.item_order = nb.item_order;
            }
        }
        // The grid's rows swap on screen only (the table is not read again).
        let mut order: Vec<i64> = if v.moved.is_empty() { v.rows.iter().map(|r| r.0).collect() } else { v.moved.clone() };
        let ia = order.iter().position(|x| *x == a);
        let ib = order.iter().position(|x| *x == b);
        if let (Some(ia), Some(ib)) = (ia, ib) {
            order.swap(ia, ib);
        }
        v.moved = order;
        v.changed = true;
        Ok(Some(to))
    }

    /// Alphabetize (after its question): visible people by abbreviation, then hidden or non-person providers.
    pub fn providers_alphabetize(&mut self, v: &mut ProvList) -> Result<()> {
        self.require(EnumPermType::ProviderAlphabetize)?;
        let mut all = self.db.select::<Provider>("ORDER BY ItemOrder", ())?;
        // OrderBy(IsHidden).ThenBy(IsHidden||IsNotPerson).ThenBy(GetAbbr()): stable.
        all.sort_by(|a, b| (a.is_hidden, a.is_hidden || a.is_not_person).cmp(&(b.is_hidden, b.is_hidden || b.is_not_person)).then_with(|| crate::format::compare_codes(&a.abbr, &b.abbr)));
        let mut changed = false;
        for (i, p) in all.iter_mut().enumerate() {
            if p.item_order == i as i32 {
                continue;
            }
            let old = p.clone();
            p.item_order = i as i32;
            self.db.update(&*p, &old)?;
            changed = true;
        }
        if changed {
            crate::setup_provs::signal(self, InvalidType::Providers)?;
        }
        v.provs = all;
        // FillGrid without reading the table again: the table's order, not the moved one.
        v.moved.clear();
        Ok(())
    }

    /// FormProviderSelect_Closing: the duplicate abbreviations to warn about (empty: none), then the signals.
    pub fn providers_duplicates(&mut self) -> Result<String> {
        let rows = self.db.rows_text("SELECT Abbr FROM provider WHERE ProvStatus!=1")?;
        let mut seen: Vec<String> = vec![];
        let mut dups: Vec<String> = vec![];
        for r in rows {
            let a = r[0].as_str();
            if seen.contains(&a) {
                if !dups.contains(&a) {
                    dups.push(a);
                }
            } else {
                seen.push(a);
            }
        }
        Ok(dups.join(","))
    }

    pub fn providers_close(&mut self, v: &ProvList) -> Result<()> {
        if v.changed {
            crate::setup_provs::signal(self, InvalidType::Providers)?;
            crate::setup_provs::signal(self, InvalidType::Security)?;
        }
        Ok(())
    }

    /// Add (ProviderAdd; after the first selected row, else at the end) or double-click (ProviderEdit).
    pub fn prov_edit_open(&mut self, v: &ProvList, num: Option<i64>, after: Option<i64>, shown: &[i64]) -> Result<ProvEdit> {
        let (p, is_new) = match num {
            Some(n) => {
                self.require(EnumPermType::ProviderEdit)?;
                (v.prov(n).cloned().ok_or_else(|| crate::Error("The provider was not found.".into()))?, false)
            }
            None => {
                self.require(EnumPermType::ProviderAdd)?;
                let order = match after.and_then(|a| v.prov(a)) {
                    Some(p) => p.item_order,
                    None => shown.last().and_then(|l| v.prov(*l)).map_or(0, |p| p.item_order + 1),
                };
                (Provider { item_order: order, ..Default::default() }, true)
            }
        };
        let clinic0_old = if p.prov_num == 0 { None } else { self.db.select::<ProviderClinic>("WHERE ProvNum = ? AND ClinicNum = 0", (p.prov_num,))?.pop() };
        let clinic0 = clinic0_old.clone().unwrap_or(ProviderClinic {
            prov_num: p.prov_num,
            clinic_num: 0,
            dea_num: p.dea_num.clone(),
            state_license: p.state_license.clone(),
            state_rx_id: p.state_rx_id.clone(),
            state_where_licensed: p.state_where_licensed.clone(),
            ..Default::default()
        });
        let fee_scheds = self.db.select::<FeeSched>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let fee_index = fee_scheds.iter().position(|f| f.fee_sched_num == p.fee_sched).unwrap_or(0);
        let specialties = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ProviderSpecialties.0,))?;
        let specialty_index = specialties.iter().position(|d| d.def_num == p.specialty).unwrap_or(0);
        let mut billing_provs = vec![(0, "None".to_string())];
        for q in self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())? {
            billing_provs.push((q.prov_num, crate::format::name_fl(&q.l_name, &q.f_name, "", &q.mi)));
        }
        let names_locked = !self.db.rows("SELECT 1 FROM ehrprovkey WHERE LName=? AND FName=? LIMIT 1", (p.l_name.clone(), p.f_name.clone()))?.is_empty();
        Ok(ProvEdit {
            idents: self.db.select::<ProviderIdent>("WHERE ProvNum = ?", (p.prov_num,))?,
            transparent: p.prov_color == 0,
            term: if p.date_term.year() > 1880 { short_date_raw(p.date_term) } else { String::new() },
            birthdate: if p.birthdate.year() >= 1880 { short_date_raw(p.birthdate) } else { String::new() },
            prod_goal: format!("{:.2}", p.hourly_prod_goal_amt),
            using_erx: p.is_erx_enabled != ErxEnabledStatus::Disabled,
            fee_scheds,
            fee_index,
            specialties,
            specialty_index,
            billing_provs,
            clinic0,
            clinic0_old,
            p,
            is_new,
            names_locked,
        })
    }

    /// The identifier window's Save (new or existing).
    pub fn prov_ident_save(&mut self, e: &mut ProvEdit, ident: &mut ProviderIdent) -> Result<()> {
        if ident.provider_ident_num == 0 {
            ident.prov_num = e.p.prov_num;
            self.db.insert(ident)?;
        } else if let Some(old) = self.db.select_one::<ProviderIdent>(ident.provider_ident_num)? {
            self.db.update(&*ident, &old)?;
        }
        e.idents = self.db.select::<ProviderIdent>("WHERE ProvNum = ?", (e.p.prov_num,))?;
        Ok(())
    }

    /// Delete (after "Delete the selected Provider Identifier?").
    pub fn prov_ident_delete(&mut self, e: &mut ProvEdit, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM providerident WHERE ProviderIdentNum = ?", (num,))?;
        e.idents = self.db.select::<ProviderIdent>("WHERE ProvNum = ?", (e.p.prov_num,))?;
        Ok(())
    }

    /// butSave_Click with the answers given so far.
    pub fn prov_edit_save(&mut self, v: &mut ProvList, e: &mut ProvEdit, a: &ProvAnswers) -> Result<ProvSave> {
        let term = if e.term.trim().is_empty() {
            None
        } else {
            match parse_short_date(&e.term) {
                Some(d) => Some(d),
                None => return fail("Term Date invalid."),
            }
        };
        if e.p.abbr.is_empty() {
            return fail("Abbreviation not allowed to be blank.");
        }
        if e.p.ssn.contains('-') {
            return fail("SSN/TIN not allowed to have dash.");
        }
        let orig = v.prov(e.p.prov_num).cloned().unwrap_or_default();
        if e.p.is_hidden {
            if pref_num(self, "PracticeDefaultProv")? == e.p.prov_num {
                return fail("Not allowed to hide practice default provider.");
            }
            if !self.db.rows("SELECT 1 FROM clinic WHERE DefaultProv=? LIMIT 1", (e.p.prov_num,))?.is_empty() {
                return fail("Not allowed to hide a clinic default provider.");
            }
            if pref_num(self, "InsBillingProv")? == e.p.prov_num && !a.hide_ins_billing {
                return Ok(ProvSave::Ask(ProvAsk::HideInsBilling));
            }
            if !self.db.rows("SELECT 1 FROM clinic WHERE InsBillingProv=? LIMIT 1", (e.p.prov_num,))?.is_empty() && !a.hide_ins_billing {
                return Ok(ProvSave::Ask(ProvAsk::HideInsBilling));
            }
            let views = self.db.rows_text(&format!(
                "SELECT DISTINCT apptview.Description FROM apptviewitem JOIN apptview ON apptview.ApptViewNum=apptviewitem.ApptViewNum WHERE apptviewitem.ProvNum={}",
                e.p.prov_num
            ))?;
            if !views.is_empty() {
                let mut names: Vec<String> = views.into_iter().map(|r| r[0].as_str()).collect();
                names.sort_by(|x, y| crate::format::compare_codes(x, y));
                names.dedup();
                return fail(format!(
                    "Not allowed to hide a Provider associated to an Appointment View.\r\nTo continue remove them from the following Appointment View(s):\r\n{}",
                    names.join("\r\n")
                ));
            }
        }
        if v.provs.iter().any(|x| x.prov_num != e.p.prov_num && x.abbr == e.p.abbr) && !a.duplicate_abbr {
            return Ok(ProvSave::Ask(ProvAsk::DuplicateAbbr));
        }
        if e.p.is_not_person && (!e.p.f_name.is_empty() || !e.p.mi.is_empty()) {
            return fail("When the 'Not a Person' box is checked, the provider may not have a First Name or Middle Initial entered.");
        }
        if e.p.is_hidden && !orig.is_hidden && !e.is_new || e.p.is_hidden && e.is_new {
            if !a.future_schedule {
                return Ok(ProvSave::Ask(ProvAsk::FutureSchedule));
            }
        }
        let over = e.p.prov_num_billing_override;
        if over != 0 {
            if let Some(q) = self.db.select_one::<Provider>(over)? {
                if !q.is_not_person {
                    return fail("E-claim Billing Prov Override cannot be a person.");
                }
            }
        }
        if !e.is_new && over == e.p.prov_num {
            return fail("E-claim Billing Prov Override cannot be the same provider.");
        }
        if orig.is_erx_enabled == ErxEnabledStatus::Disabled && e.using_erx && !a.erx {
            return Ok(ProvSave::Ask(ProvAsk::Erx));
        }
        let birth = if e.birthdate.is_empty() {
            cd_model::table::MIN_DATE
        } else {
            match parse_short_date(&e.birthdate) {
                Some(d) => d,
                None => return fail("Birthdate invalid."),
            }
        };
        let Ok(goal) = (if e.prod_goal.trim().is_empty() { Ok(0.0) } else { e.prod_goal.trim().parse::<f64>() }) else { return fail("Hourly production goal invalid.") };
        // Questions are past: the future schedule goes now (24.3 removes it right after its question).
        if e.p.is_hidden && (e.is_new || !orig.is_hidden) && e.p.prov_num > 0 {
            let ids: Vec<i64> = self.db.rows("SELECT ScheduleNum FROM schedule WHERE ProvNum=? AND SchedDate > NOW()", (e.p.prov_num,))?.iter().map(|r| r[0].as_i64()).collect();
            if !ids.is_empty() {
                let list = ids.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
                self.db.execute(&format!("DELETE FROM scheduleop WHERE ScheduleNum IN({list})"), ())?;
            }
            self.db.execute("DELETE FROM schedule WHERE ProvNum=? AND SchedDate > NOW()", (e.p.prov_num,))?;
        }
        let p = &mut e.p;
        p.state_license = e.clinic0.state_license.clone();
        p.state_where_licensed = e.clinic0.state_where_licensed.clone();
        p.dea_num = e.clinic0.dea_num.clone();
        p.state_rx_id = e.clinic0.state_rx_id.clone();
        if e.transparent {
            p.prov_color = TRANSPARENT;
        }
        p.is_erx_enabled = if e.using_erx { ErxEnabledStatus::Enabled } else { ErxEnabledStatus::Disabled };
        p.birthdate = birth;
        p.hourly_prod_goal_amt = goal;
        p.date_term = term.unwrap_or(cd_model::table::MIN_DATE);
        if let Some(f) = e.fee_scheds.get(e.fee_index) {
            p.fee_sched = f.fee_sched_num;
        }
        // Defs.GetByExactNameNeverZero for the specialty's name.
        if let Some(d) = e.specialties.get(e.specialty_index) {
            let all = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ProviderSpecialties.0,))?;
            p.specialty = all.iter().find(|x| x.item_name == d.item_name).map_or(d.def_num, |x| x.def_num);
        }
        let mut message = String::new();
        if e.is_new {
            self.db.insert(p)?;
            e.clinic0.prov_num = p.prov_num;
        } else {
            self.db.update(&*p, &orig)?;
            if p.date_term.year() > 1880 && p.date_term < self.db.now()?.date() {
                message = self.prov_outstanding_claims(p.prov_num, p.date_term)?;
            }
        }
        // ProviderClinics.Sync for the default row.
        match &e.clinic0_old {
            None => {
                let mut c = e.clinic0.clone();
                self.db.insert(&mut c)?;
                e.clinic0_old = Some(c);
            }
            Some(old) => {
                let mut c = e.clinic0.clone();
                c.provider_clinic_num = old.provider_clinic_num;
                self.db.update(&c, old)?;
            }
        }
        let user = self.user.clone();
        let p = e.p.clone();
        if e.is_new {
            // butAdd_Click: the log, then the others below move down.
            security_log::write(&mut self.db, &user, EnumPermType::ProviderAdd, 0, &format!("Provider: {} added.", p.abbr), 0)?;
            self.db.execute("UPDATE provider SET ItemOrder=ItemOrder+1 WHERE ProvNum!=? AND ItemOrder>=?", (p.prov_num, p.item_order))?;
        } else {
            security_log::write(&mut self.db, &user, EnumPermType::ProviderEdit, 0, &format!("Provider: {} edited.", p.abbr), p.prov_num)?;
        }
        crate::setup_provs::signal(self, InvalidType::Providers)?;
        e.is_new = false;
        v.changed = true;
        self.providers_refresh(v)?;
        Ok(ProvSave::Done(message))
    }

    /// Cancel on a new provider: its identifiers (entered under provider 0) and the provider go.
    pub fn prov_edit_cancel(&mut self, e: &ProvEdit) -> Result<()> {
        if e.is_new {
            self.db.execute("DELETE FROM providerident WHERE ProvNum = ?", (e.p.prov_num,))?;
            self.db.execute("DELETE from provider WHERE provnum = ?", (e.p.prov_num,))?;
        }
        Ok(())
    }

    /// The outstanding claims of a provider whose term date has passed (MsgBoxCopyPaste text; empty when none).
    fn prov_outstanding_claims(&mut self, prov: i64, term: chrono::NaiveDate) -> Result<String> {
        let sql = format!(
            "SELECT claim.ClaimNum,claim.PatNum,claim.ClaimStatus,claim.DateService,claim.ClaimFee,CONCAT(patient.LName,', ',patient.FName),carrier.CarrierName,clinic.Description \
            FROM claim LEFT JOIN patient ON claim.PatNum = patient.PatNum LEFT JOIN insplan ON claim.PlanNum = insplan.PlanNum \
            LEFT JOIN carrier ON insplan.CarrierNum = carrier.CarrierNum LEFT JOIN clinic ON clinic.ClinicNum = claim.ClinicNum \
            WHERE (claim.ProvBill = {prov} OR claim.ProvTreat = {prov} OR claim.ProvOrderOverride = {prov}) AND claim.ClaimStatus != 'R' \
            AND claim.DateService > '{}' GROUP BY claim.ClaimNum ORDER BY clinic.Description,patient.PatNum",
            term.format("%Y-%m-%d")
        );
        let rows = self.db.rows_text(&sql)?;
        if rows.is_empty() {
            return Ok(String::new());
        }
        let mut s = "Clinic\tPatNum\tPatient Name\tDate of Service\tClaim Status\tFee\tCarrier\r\n".to_string();
        for r in rows {
            s += &format!("{}\t{}\t{}\t{}\t", r[7].as_str(), r[1].as_i64(), r[5].as_str(), short_date_raw(r[3].as_date()));
            s += match r[2].as_str().as_str() {
                "W" => "Waiting in Queue\t",
                "H" => "Hold\t",
                "U" => "Unsent\t",
                "S" => "Sent\t",
                _ => "",
            };
            s += &format!("{}\t{}\r\n", r[4].as_f64(), r[6].as_str());
        }
        Ok(s)
    }
}
