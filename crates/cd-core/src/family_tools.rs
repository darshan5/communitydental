//! The Family module's toolbar (ControlFamily in 24.3): Add, Delete, Set Guarantor and Move for family members, and
//! the Super Family buttons. The windows ask the questions; these run what 24.3 runs after each answer.
use crate::patient_add::PatientEdit;
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// What Delete does after its dependency check (ToolButDelete_Click).
#[derive(Clone, Debug, PartialEq)]
pub enum DeleteStart {
    /// "You cannot delete this patient without first deleting the following data:" and the list, or the guarantor refusal.
    Refuse(String),
    /// "Delete Patient?" (OK/Cancel), then [`Session::family_delete`].
    Ask,
}

/// What Move does first (ToolButMove_Click).
#[derive(Clone, Debug, PartialEq)]
pub enum MoveStart {
    Refuse(String),
    /// The guarantor (alone, or with only merged-away members): MovePats' questions, then a patient to move to.
    Guarantor { with_merged: bool },
    /// Another family member: the questions, then a new family or an existing one.
    Member,
}

pub const MOVE_GUAR_Q: &str = "Moving the guarantor will cause two families to be combined.  The financial notes for both families will be combined and may need to be edited.  The address notes will also be combined and may need to be edited. Do you wish to continue?";
pub const MOVE_SELECT_Q: &str = "Select the family to move this patient to from the list that will come up next.";
pub const MOVE_MEMBER_Q: &str = "Preparing to move family member. Financial notes will not be transferred. Popups will be copied. Proceed to next step?";
pub const MOVE_NEW_FAMILY_Q: &str = "Create new family instead of moving to an existing family?";
pub const SUPER_MERGE_Q: &str = "You are about to move the head of another super family.  Would you like to move all members of that super family to this super family?\r\n\r\nYes - All members of the selected super family will be moved to this super family.\r\n\r\nNo - The selected patient's current super family will be disbanded and only the selected patient's family will be added to this super family.\r\n\r\nCancel - Do nothing.";

/// Add on a super family (ToolButAddSuper_Click) after the patient is picked.
#[derive(Clone, Debug, PartialEq)]
pub enum SuperAddStart {
    Refuse(String),
    /// SUPER_MERGE_Q (Yes/No/Cancel), then [`Session::family_super_add`] with the answer.
    Ask,
    /// No question: added.
    Done,
}

impl Session {
    fn ft_pat(&mut self, pat_num: i64) -> Result<Patient> {
        match self.db.select_one::<Patient>(pat_num)? {
            Some(p) => Ok(p),
            None => fail("Patient not found."),
        }
    }

    /// Patients.GetFamily: the family's rows (deleted ones too), guarantor first, then by birthdate.
    fn ft_family(&mut self, guarantor: i64) -> Result<Vec<Patient>> {
        self.db.query_text(&format!(
            "SELECT f.* FROM patient f WHERE f.Guarantor={guarantor} ORDER BY CASE WHEN f.Guarantor != f.PatNum THEN 1 ELSE 0 END, f.Birthdate"
        ))
        .map_err(Into::into)
    }

    /// Patients.Update: the changed columns, and the phone number table when phones changed.
    fn ft_update(&mut self, p: &Patient, old: &Patient) -> Result<()> {
        self.db.update(p, old)?;
        if (p.hm_phone != old.hm_phone || p.wk_phone != old.wk_phone || p.wireless_phone != old.wireless_phone) && self.pa_on("PatientPhoneUsePhonenumberTable")? {
            self.phone_sync_pats(std::slice::from_ref(p))?;
        }
        Ok(())
    }

    fn ft_log(&mut self, perm: EnumPermType, pat_num: i64, text: &str) -> Result<()> {
        security_log::write(&mut self.db, &self.user, perm, pat_num, text, 0)
    }

    // -----------------------------------------------------------------------------------------------------------
    // Add

    /// ToolButAdd_Click up to FormPatientEdit: the new row (status Deleted, no guarantor yet) with the current
    /// patient's address, phones and providers, its entry and customer reference, then the edit window as new.
    pub fn family_add_start(&mut self, cur_pat: i64) -> Result<PatientEdit> {
        self.require(EnumPermType::PatientEdit)?;
        let cur = self.ft_pat(cur_pat)?;
        let mut p = Patient {
            l_name: cur.l_name.clone(),
            pat_status: PatientStatus::Deleted,
            gender: PatientGender::Unknown,
            address: cur.address.clone(),
            address2: cur.address2.clone(),
            city: cur.city.clone(),
            state: cur.state.clone(),
            zip: cur.zip.clone(),
            hm_phone: cur.hm_phone.clone(),
            wireless_phone: cur.wireless_phone.clone(),
            wk_phone: cur.wk_phone.clone(),
            email: cur.email.clone(),
            txt_msg_ok: cur.txt_msg_ok,
            short_code_opt_in: cur.short_code_opt_in,
            credit_type: cur.credit_type.clone(),
            sec_prov: cur.sec_prov,
            fee_sched: cur.fee_sched,
            billing_type: cur.billing_type,
            addr_note: cur.addr_note.clone(),
            clinic_num: cur.clinic_num,
            sec_user_num_entry: self.user.user_num,
            ..Default::default()
        };
        if !self.pa_on("PriProvDefaultToSelectProv")? {
            p.pri_prov = cur.pri_prov;
        }
        self.db.insert(&mut p)?;
        if self.pa_on("PatientPhoneUsePhonenumberTable")? {
            self.phone_sync_pats(std::slice::from_ref(&p))?;
        }
        self.ft_log(EnumPermType::PatientCreate, p.pat_num, "Created from Family Module Add button.")?;
        self.db.insert(&mut CustReference { pat_num: p.pat_num, ..Default::default() })?;
        self.patient_edit_open(p.pat_num, true)
    }

    /// After OK in the edit window: the new member joins the family (and its super family when the guarantor is in one).
    pub fn family_add_finish(&mut self, new_pat: i64, cur_pat: i64) -> Result<()> {
        let cur = self.ft_pat(cur_pat)?;
        let p = self.ft_pat(new_pat)?;
        let mut n = p.clone();
        n.guarantor = cur.guarantor;
        if self.db.select_one::<Patient>(n.guarantor)?.is_some_and(|g| g.super_family != 0) {
            n.super_family = cur.super_family;
        }
        self.ft_update(&n, &p)
    }

    // -----------------------------------------------------------------------------------------------------------
    // Delete

    /// ToolButDelete_Click's permission and dependency check, and the guarantor's refusal.
    pub fn family_delete_start(&mut self, pat_num: i64) -> Result<DeleteStart> {
        self.require(EnumPermType::PatientEdit)?;
        let pat = self.ft_pat(pat_num)?;
        let count = |s: &mut Session, sql: &str| -> Result<i64> { Ok(s.db.rows(sql, (pat_num,))?[0][0].as_i64()) };
        let has_procs = count(self, &format!("SELECT COUNT(*) FROM procedurelog WHERE PatNum=? AND ProcStatus != {}", ProcStat::D.0))? > 0;
        let has_appt = count(self, &format!("SELECT COUNT(*) FROM appointment WHERE PatNum = ? AND NOT (AptDateTime < '1880-01-01' AND AptStatus={})", ApptStatus::UnschedList.0))? > 0;
        let has_claims = count(self, "SELECT COUNT(*) FROM claim WHERE PatNum = ?")? > 0;
        let has_adj = count(self, "SELECT COUNT(*) FROM adjustment WHERE PatNum = ?")? > 0;
        let has_pay = count(self, "SELECT COUNT(*) FROM paysplit WHERE PatNum = ?")? > 0;
        let has_claim_procs = count(self, "SELECT COUNT(*) FROM claimproc WHERE PatNum = ?")? > 0;
        let has_comm = count(self, "SELECT COUNT(*) FROM commlog WHERE PatNum = ?")? > 0;
        let has_pay_plans = self.db.rows("SELECT COUNT(*) FROM payplan WHERE PatNum = ? OR Guarantor = ?", (pat_num, pat_num))?[0][0].as_i64() > 0;
        let has_ins = count(self, "SELECT COUNT(*) FROM patplan WHERE PatNum = ?")? > 0 || count(self, "SELECT COUNT(*) FROM inssub WHERE Subscriber = ?")? > 0;
        let has_meds = count(self, "SELECT COUNT(*) FROM medicationpat WHERE PatNum = ?")? > 0;
        let is_super_head = pat.pat_num == pat.super_family;
        let has_ref = count(self, "SELECT COUNT(*) FROM refattach WHERE PatNum = ?")? > 0;
        let has_sheets = count(self, "SELECT COUNT(*) FROM sheet WHERE IsDeleted=0 AND PatNum = ?")? > 0;
        let has_repeat = count(self, "SELECT COUNT(*) FROM repeatcharge WHERE PatNum = ?")? > 0;
        let has_cc = count(self, "SELECT COUNT(*) FROM creditcard WHERE PatNum = ?")? > 0;
        // RegistrationKeys.GetForPatient looks at the whole family.
        let has_reg_key = self.db.rows("SELECT COUNT(*) FROM registrationkey WHERE PatNum IN (SELECT PatNum FROM patient WHERE Guarantor = ?)", (pat.guarantor,))?[0][0].as_i64() > 0;
        let has_perio = count(self, "SELECT COUNT(perioExamNum) FROM perioexam WHERE PatNum = ?")? > 0;
        let has_clones = self.clone_pat_nums_all(pat_num)?.len() > 1;
        let has_discount = self.db.rows("SELECT DiscountPlanNum FROM discountplansub WHERE PatNum = ?", (pat_num,))?.first().is_some_and(|r| r[0].as_i64() > 0);
        let has_allergies = count(self, "SELECT COUNT(*) FROM allergy WHERE PatNum = ?")? > 0;
        let has_problems = count(self, "SELECT COUNT(*) FROM disease WHERE PatNum = ?")? > 0;
        let items = [
            (has_procs, "Procedures"),
            (has_appt, "Appointments"),
            (has_claims, "Claims"),
            (has_adj, "Adjustments"),
            (has_pay, "Payments"),
            (has_claim_procs, "Procedures attached to claims"),
            (has_comm, "Commlog entries"),
            (has_pay_plans, "Payment plans"),
            (has_ins, "Insurance plans"),
            (has_ref, "Referrals"),
            (has_meds, "Medications"),
            (is_super_head, "Attached Super Family"),
            (has_sheets, "Sheets"),
            (has_repeat, "Repeating Charges"),
            (has_cc, "Credit Cards"),
            (has_reg_key, "Registration Keys"),
            (has_perio, "Perio Chart"),
            (has_clones, "Attached Clones"),
            (has_discount, "Discount Plan"),
            (has_allergies, "Allergies"),
            (has_problems, "Problems"),
        ];
        if items.iter().any(|i| i.0) {
            let mut msg = "You cannot delete this patient without first deleting the following data:\r".to_string();
            for (_, name) in items.iter().filter(|i| i.0) {
                msg += name;
                msg += "\r";
            }
            return Ok(DeleteStart::Refuse(msg));
        }
        if pat.pat_num == pat.guarantor && self.ft_family(pat.guarantor)?.len() > 1 {
            return Ok(DeleteStart::Refuse(
                "You cannot delete the guarantor if there are other family members. You would have to make a different family member the guarantor first.".into(),
            ));
        }
        Ok(DeleteStart::Ask)
    }

    /// After OK to "Delete Patient?": the row marked Deleted (out of its family and super family, its family popups
    /// to the guarantor), its recalls disabled, the entry. Gives the patient to select next (none for a lone
    /// guarantor, else the guarantor).
    pub fn family_delete(&mut self, pat_num: i64) -> Result<Option<i64>> {
        let old = self.ft_pat(pat_num)?;
        let mut p = old.clone();
        let was_guarantor = p.pat_num == p.guarantor;
        p.pat_status = PatientStatus::Deleted;
        p.chart_number = String::new();
        p.clinic_num = 0;
        p.fee_sched = 0;
        self.popups_move_for_delete_pat(&p)?;
        if !was_guarantor {
            p.guarantor = p.pat_num;
        }
        p.super_family = 0;
        self.ft_update(&p, &old)?;
        for r in self.db.select::<Recall>("WHERE PatNum = ?", (pat_num,))? {
            self.db.execute("UPDATE recall SET IsDisabled=1, DateDue='0001-01-01' WHERE RecallNum=?", (r.recall_num,))?;
        }
        self.ft_log(EnumPermType::PatientEdit, old.pat_num, "Patient deleted")?;
        Ok(if was_guarantor { None } else { Some(old.guarantor) })
    }

    /// Popups.MoveForDeletePat.
    fn popups_move_for_delete_pat(&mut self, p: &Patient) -> Result<()> {
        if p.pat_num == p.guarantor {
            self.db.execute(
                &format!("UPDATE popup SET PatNum = {} WHERE PopupLevel = {} AND PatNum = {}", p.super_family, EnumPopupLevel::SuperFamily.0, p.pat_num),
                (),
            )?;
        } else {
            self.db.execute(
                &format!(
                    "UPDATE popup SET PatNum = {} WHERE (PopupLevel = {} OR PopupLevel = {}) AND PatNum = {}",
                    p.guarantor,
                    EnumPopupLevel::Family.0,
                    EnumPopupLevel::SuperFamily.0,
                    p.pat_num
                ),
                (),
            )?;
        }
        Ok(())
    }

    // -----------------------------------------------------------------------------------------------------------
    // Set Guarantor

    /// ToolButGuarantor_Click's refusal: None when "Make the selected patient the guarantor?" should be asked.
    pub fn family_set_guarantor_check(&mut self, pat_num: i64) -> Result<Option<String>> {
        let p = self.ft_pat(pat_num)?;
        Ok((p.pat_num == p.guarantor).then(|| "Patient is already the guarantor.  Please select a different family member.".to_string()))
    }

    /// After OK: the super family moves with the guarantor, then Patients.ChangeGuarantorToCur.
    pub fn family_set_guarantor(&mut self, pat_num: i64) -> Result<()> {
        let cur = self.ft_pat(pat_num)?;
        if cur.super_family == cur.guarantor {
            self.move_super_family(cur.super_family, cur.pat_num)?;
        }
        let fam = self.ft_family(cur.guarantor)?;
        // Move the family's urgent financial note to the new guarantor.
        let mut p = cur.clone();
        p.fam_fin_urg_note = fam[0].fam_fin_urg_note.clone();
        self.ft_update(&p, &cur)?;
        let g_old = fam[0].clone();
        let mut g = g_old.clone();
        g.fam_fin_urg_note = String::new();
        self.ft_update(&g, &g_old)?;
        // The family financial note.
        let rows = self.db.rows_text(&format!("SELECT FamFinancial FROM patientnote WHERE PatNum = {}", cur.guarantor))?;
        if rows.len() == 1 {
            self.db.execute("UPDATE patientnote SET FamFinancial = ? WHERE PatNum = ?", (rows[0][0].as_str().to_string(), cur.pat_num))?;
        }
        self.db.execute("UPDATE patientnote SET FamFinancial = '' WHERE PatNum = ?", (cur.guarantor,))?;
        for m in self.db.select::<Patient>("WHERE Guarantor = ?", (cur.guarantor,))? {
            let mut n = m.clone();
            n.guarantor = cur.pat_num;
            self.ft_update(&n, &m)?;
        }
        Ok(())
    }

    /// Patients.MoveSuperFamily.
    fn move_super_family(&mut self, old: i64, new: i64) -> Result<()> {
        if old == 0 {
            return Ok(());
        }
        self.db.execute(&format!("UPDATE patient SET SuperFamily={new} WHERE SuperFamily={old}"), ())?;
        Ok(())
    }

    // -----------------------------------------------------------------------------------------------------------
    // Move

    /// ToolButMove_Click's first checks.
    pub fn family_move_start(&mut self, pat_num: i64) -> Result<MoveStart> {
        let p = self.ft_pat(pat_num)?;
        if p.pat_num != p.guarantor {
            return Ok(MoveStart::Member);
        }
        if p.super_family == p.guarantor && self.super_family_member_count(p.super_family)? > 1 {
            return Ok(MoveStart::Refuse(
                "You cannot move the head of a super family. If you wish to move the super family head, you must first remove all other super family members.".into(),
            ));
        }
        let fam = self.ft_family(p.guarantor)?;
        if fam.len() == 1 {
            return Ok(MoveStart::Guarantor { with_merged: false });
        }
        for m in fam.iter().filter(|m| m.pat_num != p.pat_num) {
            let links = self.db.select::<PatientLink>("WHERE (PatNumFrom = ? OR PatNumTo = ?) AND LinkType = ?", (m.pat_num, m.pat_num, PatientLinkType::Merge.0))?;
            if links.is_empty() || !links.iter().any(|l| l.pat_num_from == m.pat_num) {
                return Ok(MoveStart::Refuse("You cannot move the guarantor.  If you wish to move the guarantor, you must make another family member the guarantor first.".into()));
            }
        }
        Ok(MoveStart::Guarantor { with_merged: true })
    }

    /// FamilyModules.GetLoadData's SuperFamilyMembers: the super family's patients that aren't deleted.
    fn super_family_member_count(&mut self, super_family: i64) -> Result<usize> {
        if super_family == 0 {
            return Ok(0);
        }
        Ok(self.db.rows(&format!("SELECT COUNT(*) FROM patient WHERE SuperFamily={super_family} AND PatStatus!={}", PatientStatus::Deleted.0), ())?[0][0].as_i64() as usize)
    }

    /// MovePats after the patient picked: the merged-away members silently, then the guarantor into the picked
    /// patient's family, then Patients.CombineGuarantors.
    pub fn family_move_guarantor(&mut self, pat_num: i64, with_merged: bool, target: i64) -> Result<()> {
        let old = self.ft_pat(pat_num)?;
        let into = self.ft_pat(target)?;
        if with_merged {
            for m in self.ft_family(old.guarantor)? {
                if m.pat_num == old.pat_num {
                    continue;
                }
                let mut n = m.clone();
                n.guarantor = into.guarantor;
                n.super_family = into.super_family;
                self.ft_update(&n, &m)?;
            }
        }
        if old.super_family != into.super_family && old.super_family != 0 {
            self.popups_copy_for_moving_super_family(&old, into.super_family)?;
        }
        let mut p = old.clone();
        p.guarantor = into.guarantor;
        p.super_family = into.super_family;
        self.ft_update(&p, &old)?;
        self.combine_guarantors(&p, &old)
    }

    /// Patients.CombineGuarantors. `pat` is the moved patient as the window holds it, `pat_old` before the move (the
    /// copy the urgent note is cleared against).
    fn combine_guarantors(&mut self, pat: &Patient, _pat_old: &Patient) -> Result<()> {
        let fam = self.ft_family(pat.guarantor)?;
        let guar_note = fam.first().map(|g| g.fam_fin_urg_note.clone()).unwrap_or_default();
        for m in self.db.select::<Patient>("WHERE Guarantor = ?", (pat.guarantor,))? {
            let mut n = m.clone();
            n.fam_fin_urg_note = format!("{}{}", guar_note, pat.fam_fin_urg_note);
            self.ft_update(&n, &m)?;
        }
        let mut cleared = pat.clone();
        cleared.fam_fin_urg_note = String::new();
        self.ft_update(&cleared, pat)?;
        self.patient_note_rows(pat.pat_num, pat.guarantor)?;
        let guar_fin = self.db.rows_text(&format!("SELECT FamFinancial FROM patientnote WHERE PatNum = {}", pat.guarantor))?.first().map(|r| r[0].as_str().to_string()).unwrap_or_default();
        let cur_fin = self.db.rows_text(&format!("SELECT famfinancial FROM patientnote WHERE patnum ='{}'", pat.pat_num))?.first().map(|r| r[0].as_str().to_string()).unwrap_or_default();
        self.db.execute("UPDATE patientnote SET famfinancial = ? WHERE patnum = ?", (format!("{guar_fin}{cur_fin}"), pat.guarantor))?;
        self.db.execute("UPDATE patientnote SET famfinancial = '' WHERE patnum = ?", (pat.pat_num,))?;
        Ok(())
    }

    /// "Create new family": the family popups copied, the patient made its own guarantor (staying in the super
    /// family), the entry.
    pub fn family_move_new_family(&mut self, pat_num: i64) -> Result<()> {
        let old = self.ft_pat(pat_num)?;
        self.popups_copy_for_moving_family_member(&old)?;
        let mut p = old.clone();
        p.guarantor = p.pat_num;
        self.ft_update(&p, &old)?;
        self.ft_log(EnumPermType::PatientEdit, p.pat_num, "Patient moved to new family.")
    }

    /// Moving to an existing family after the patient picked. False when the picked patient is already in the family.
    pub fn family_move_existing(&mut self, pat_num: i64, target: i64) -> Result<bool> {
        let old = self.ft_pat(pat_num)?;
        let into = self.ft_pat(target)?;
        if into.guarantor == old.guarantor {
            return Ok(false);
        }
        self.popups_copy_for_moving_family_member(&old)?;
        if old.super_family != into.super_family && old.super_family != 0 {
            self.popups_copy_for_moving_super_family(&old, into.super_family)?;
        }
        let mut p = old.clone();
        p.guarantor = into.guarantor;
        p.super_family = into.super_family;
        self.ft_update(&p, &old)?;
        self.ft_log(
            EnumPermType::PatientEdit,
            p.pat_num,
            &format!("Patient moved from family of '{}' to existing family of '{}'", old.guarantor, p.guarantor),
        )?;
        Ok(true)
    }

    /// Popups.CopyForMovingFamilyMember.
    fn popups_copy_for_moving_family_member(&mut self, p: &Patient) -> Result<()> {
        let fam_popups: Vec<Popup> = self.db.query_text(&format!(
            "SELECT * FROM popup WHERE PopupLevel = {} AND PatNum IN (SELECT PatNum FROM patient WHERE Guarantor = {})AND PopupNumArchive = 0 ",
            EnumPopupLevel::Family.0,
            p.guarantor
        ))?;
        for orig in fam_popups {
            let mut cur = orig.clone();
            cur.pat_num = if cur.pat_num == p.pat_num { p.guarantor } else { p.pat_num };
            let new_pk = self.popup_insert_keep_date(&mut cur)?;
            for a in self.popup_archives(orig.popup_num)? {
                let mut arch = a.clone();
                arch.pat_num = if arch.pat_num == p.pat_num { p.guarantor } else { p.pat_num };
                arch.popup_num_archive = new_pk;
                self.popup_insert_keep_date(&mut arch)?;
            }
        }
        Ok(())
    }

    /// Popups.CopyForMovingSuperFamily (with 24.3's update of the original's level when leaving for no super family).
    fn popups_copy_for_moving_super_family(&mut self, p: &Patient, new_super_family: i64) -> Result<()> {
        let sf_popups: Vec<Popup> = self.db.query_text(&format!(
            "SELECT * FROM popup WHERE PopupLevel = {} AND PatNum IN (SELECT PatNum FROM patient WHERE SuperFamily = {})AND PopupNumArchive = 0 ",
            EnumPopupLevel::SuperFamily.0,
            p.super_family
        ))?;
        for orig in sf_popups {
            let mut cur = orig.clone();
            if cur.pat_num == p.pat_num {
                cur.pat_num = p.super_family;
                if new_super_family == 0 {
                    self.db.execute(&format!("UPDATE popup SET PopupLevel = {} WHERE PopupNum = {}", EnumPopupLevel::Family.0, cur.popup_num), ())?;
                }
            } else {
                cur.pat_num = p.pat_num;
                if new_super_family == 0 {
                    cur.popup_level = EnumPopupLevel::Family;
                }
            }
            let new_pk = self.popup_insert_keep_date(&mut cur)?;
            for a in self.popup_archives(orig.popup_num)? {
                let mut arch = a.clone();
                arch.popup_num_archive = new_pk;
                self.popup_insert_keep_date(&mut arch)?;
            }
        }
        Ok(())
    }

    /// Popups.Insert then EditPopupDate: the copy keeps the original's entry time.
    fn popup_insert_keep_date(&mut self, p: &mut Popup) -> Result<i64> {
        let date = p.date_time_entry;
        p.popup_num = 0;
        let pk = self.db.insert(p)?;
        self.db.execute("UPDATE popup SET DateTimeEntry = ? WHERE PopupNum = ?", (date.format("%Y-%m-%d %H:%M:%S").to_string(), pk))?;
        Ok(pk)
    }

    /// Popups.GetArchivesForPopup.
    fn popup_archives(&mut self, popup_num: i64) -> Result<Vec<Popup>> {
        self.db.query_text(&format!("SELECT * FROM popup WHERE PopupNumArchive = {popup_num} ORDER BY DateTimeEntry")).map_err(Into::into)
    }

    // -----------------------------------------------------------------------------------------------------------
    // Super family

    /// Add with the patient not in a super family: the family becomes its own super family. The entry names the
    /// window's patient's super family as it was (0), as 24.3 writes it.
    pub fn family_super_add_self(&mut self, pat_num: i64) -> Result<bool> {
        let p = self.ft_pat(pat_num)?;
        if p.super_family != 0 {
            return Ok(false);
        }
        self.assign_to_super_family(p.guarantor, p.guarantor)?;
        self.ft_log(
            EnumPermType::PatientEdit,
            p.pat_num,
            &format!("Patient added to superfamily. Previous superfamily guarantor PatNum:0, and current superfamily guarantor PatNum:{}.", p.super_family),
        )?;
        Ok(true)
    }

    /// Add with a patient picked for another family: the refusal, or whether the merge question is needed.
    pub fn family_super_add_check(&mut self, pat_num: i64, picked: i64) -> Result<SuperAddStart> {
        let p = self.ft_pat(pat_num)?;
        let sel = self.ft_pat(picked)?;
        if sel.super_family == p.super_family {
            return Ok(SuperAddStart::Refuse("That patient is already part of this superfamily.".into()));
        }
        if sel.super_family == sel.guarantor && self.super_family_members(sel.super_family)?.iter().any(|m| m.guarantor != m.super_family) {
            return Ok(SuperAddStart::Ask);
        }
        self.family_super_add(pat_num, picked, None)?;
        Ok(SuperAddStart::Done)
    }

    fn super_family_members(&mut self, super_family: i64) -> Result<Vec<Patient>> {
        if super_family == 0 {
            return Ok(vec![]);
        }
        self.db.query_text(&format!("SELECT * FROM patient WHERE SuperFamily={super_family} AND patient.PatStatus!={}", PatientStatus::Deleted.0)).map_err(Into::into)
    }

    /// The rest of ToolButAddSuper_Click. `answer`: None when no question was asked, else Yes (true, merge the two
    /// super families) or No (false, disband the other first).
    pub fn family_super_add(&mut self, pat_num: i64, picked: i64, answer: Option<bool>) -> Result<()> {
        let p = self.ft_pat(pat_num)?;
        let sel = self.ft_pat(picked)?;
        let previous = sel.super_family;
        if answer == Some(true) {
            self.move_super_family(sel.super_family, p.super_family)?;
            return Ok(());
        }
        if answer == Some(false) {
            let nums: Vec<i64> = if previous > 0 {
                self.db.rows_text(&format!("SELECT PatNum FROM patient WHERE SuperFamily IN ({previous})"))?.iter().map(|r| r[0].as_i64()).collect()
            } else {
                vec![]
            };
            for n in nums {
                if n == sel.pat_num {
                    continue;
                }
                self.ft_log(EnumPermType::PatientEdit, n, &format!("Patient removed from superfamily. Previous superfamily guarantor PatNum:{previous}. Superfamily Disbanded."))?;
            }
            self.disband_super_family(sel.super_family)?;
        }
        self.assign_to_super_family(sel.guarantor, p.super_family)?;
        self.ft_log(
            EnumPermType::PatientEdit,
            sel.pat_num,
            &format!("Patient added to superfamily. Previous superfamily guarantor PatNum:{previous} and current superfamily guarantor PatNum:{}.", p.super_family),
        )
    }

    /// Patients.AssignToSuperfamily.
    fn assign_to_super_family(&mut self, guarantor: i64, super_family: i64) -> Result<()> {
        self.db.execute(&format!("UPDATE patient SET SuperFamily={super_family}, HasSuperBilling=1 WHERE Guarantor={guarantor}"), ())?;
        Ok(())
    }

    /// Patients.DisbandSuperFamily.
    fn disband_super_family(&mut self, super_family: i64) -> Result<()> {
        if super_family == 0 {
            return Ok(());
        }
        self.db.execute(&format!("UPDATE patient SET SuperFamily=0 WHERE SuperFamily={super_family}"), ())?;
        Ok(())
    }

    /// Remove (ToolButRemoveSuper_Click): the refusal for the head, None when not in a super family (nothing
    /// happens), else the whole family out with its popups and entries.
    pub fn family_super_remove(&mut self, pat_num: i64) -> Result<Option<String>> {
        let p = self.ft_pat(pat_num)?;
        let previous = p.super_family;
        if p.super_family == p.guarantor {
            return Ok(Some("You cannot delete the head of a super family.".into()));
        }
        if p.super_family == 0 {
            return Ok(None);
        }
        for m in self.ft_family(p.guarantor)? {
            let mut n = m.clone();
            self.popups_copy_for_moving_super_family(&n, 0)?;
            n.super_family = 0;
            self.ft_update(&n, &m)?;
            self.ft_log(EnumPermType::PatientEdit, n.pat_num, &format!("Patient removed from superfamily. Previous superfamily guarantor PatNum:{previous}."))?;
        }
        Ok(None)
    }

    /// Disband's permission and question text (None: nothing to do).
    pub fn family_super_disband_question(&mut self, pat_num: i64) -> Result<Option<String>> {
        self.require(EnumPermType::SuperFamilyDisband)?;
        let p = self.ft_pat(pat_num)?;
        if p.super_family == 0 {
            return Ok(None);
        }
        let head = self.ft_pat(p.super_family)?;
        Ok(Some(format!("Would you like to disband and remove all members in the super family of {}?", crate::format::patient_fl(&head))))
    }

    /// After OK: super family popups to the family level, an entry per member, the disband, and its entry.
    pub fn family_super_disband(&mut self, pat_num: i64) -> Result<()> {
        let p = self.ft_pat(pat_num)?;
        self.db.execute(
            &format!(
                "UPDATE popup SET PopupLevel = {} WHERE PopupLevel = {} AND PatNum IN (SELECT PatNum FROM patient WHERE SuperFamily={}) AND PopupNumArchive = 0",
                EnumPopupLevel::Family.0,
                EnumPopupLevel::SuperFamily.0,
                p.super_family
            ),
            (),
        )?;
        let nums: Vec<i64> = if p.super_family > 0 {
            self.db.rows_text(&format!("SELECT PatNum FROM patient WHERE SuperFamily IN ({})", p.super_family))?.iter().map(|r| r[0].as_i64()).collect()
        } else {
            vec![]
        };
        for n in nums {
            self.ft_log(EnumPermType::PatientEdit, n, &format!("Patient removed from superfamily. Previous superfamily guarantor PatNum:{}. Superfamily Disbanded.", p.super_family))?;
        }
        self.disband_super_family(p.super_family)?;
        self.ft_log(EnumPermType::SuperFamilyDisband, p.pat_num, &format!("The super family for {} was disbanded.", crate::format::patient_fl(&p)))
    }

    /// FillGridSuperFam: shown with super families on and the patient in one. Each family's guarantor (the head first,
    /// inactive families last, then SuperFamSortStrategy) with the family's other names under it, the Stmt column and
    /// any patient field columns; the patient's family selected.
    pub fn family_super_grid(&mut self, pat_num: i64) -> Result<Option<(crate::grid::Grid, Option<usize>)>> {
        let p = self.ft_pat(pat_num)?;
        if p.super_family == 0 || !self.pa_on("ShowFeatureSuperfamilies")? {
            return Ok(None);
        }
        let mut fields: Vec<(String, String, String, i32)> = self
            .db
            .select::<DisplayField>("WHERE Category = ? ORDER BY ItemOrder", (DisplayFieldCategory::SuperFamilyGridCols.0,))?
            .into_iter()
            .map(|f| (f.internal_name, f.description, f.description_override, f.column_width))
            .collect();
        if fields.is_empty() {
            fields = vec![("Name".into(), String::new(), String::new(), 280), ("Stmt".into(), String::new(), String::new(), 50)];
        }
        let cols: Vec<(String, f32)> = fields
            .iter()
            .map(|(internal, desc, over, w)| {
                let name = if !over.trim().is_empty() { over.clone() } else if !desc.trim().is_empty() { desc.clone() } else { internal.clone() };
                (name, *w as f32)
            })
            .collect();
        let col_refs: Vec<(&str, f32)> = cols.iter().map(|(n, w)| (n.as_str(), *w)).collect();
        let mut grid = crate::grid::Grid::new("Super Family", &col_refs);
        let sort: i64 = self.pa_pref("SuperFamSortStrategy")?.trim().parse().unwrap_or(0);
        let mut guars: Vec<Patient> = self.db.query_text(&format!(
            "SELECT DISTINCT * FROM patient WHERE SuperFamily={} AND PatStatus!={} AND PatNum=Guarantor",
            p.super_family,
            PatientStatus::Deleted.0
        ))?;
        let mut members = self.super_family_members(p.super_family)?;
        let cmp = |a: &Patient, b: &Patient| -> std::cmp::Ordering {
            use std::cmp::Ordering::*;
            if a.pat_num == b.pat_num {
                return Equal;
            }
            if a.pat_num == a.super_family {
                return Less;
            }
            if b.pat_num == b.super_family {
                return Greater;
            }
            if a.pat_status != b.pat_status {
                if a.pat_status == PatientStatus::Inactive {
                    return Greater;
                }
                if b.pat_status == PatientStatus::Inactive {
                    return Less;
                }
            }
            match sort {
                0 => crate::format::patient_lf(a).cmp(&crate::format::patient_lf(b)),
                1 => crate::format::patient_lf(b).cmp(&crate::format::patient_lf(a)),
                3 => b.pat_num.cmp(&a.pat_num),
                _ => a.pat_num.cmp(&b.pat_num),
            }
        };
        guars.sort_by(cmp);
        members.sort_by(cmp);
        let member_nums: Vec<i64> = members.iter().map(|m| m.pat_num).collect();
        let mut fields_by_pat: Vec<PatField> = vec![];
        if !member_nums.is_empty() {
            fields_by_pat = self.db.query_text(&format!(
                "SELECT * FROM patfield WHERE PatNum IN ({})",
                member_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")
            ))?;
        }
        let defs = self.db.select::<PatFieldDef>("", ())?;
        let mut selected = None;
        for (i, g) in guars.iter().enumerate() {
            let mut cells = vec![];
            for (j, (internal, desc, _, _)) in fields.iter().enumerate() {
                let mut cell = crate::grid::Cell::default();
                match internal.as_str() {
                    "Name" => {
                        let mut text = crate::format::patient_lf(g);
                        for m in members.iter().filter(|m| m.guarantor == g.guarantor && m.pat_num != g.pat_num) {
                            if self.was_patient_merged(m.pat_num)? {
                                continue;
                            }
                            let name = crate::format::patient_lf(m);
                            let shown: String = if name.chars().count() > 40 { format!("{}...", name.chars().take(40).collect::<String>()) } else { name };
                            text += &format!("\r\n   {shown}");
                        }
                        cell.text = text;
                        if i == 0 {
                            cell.bold = true;
                            cell.color = Some(crate::grid::colors::ORANGE_RED);
                        }
                    }
                    "Stmt" => cell.text = if g.has_super_billing { "X".into() } else { String::new() },
                    "" => {
                        if let Some(f) = fields_by_pat.iter().find(|f| f.pat_num == g.pat_num && &f.field_name == desc) {
                            let def = defs.iter().find(|d| d.field_name == f.field_name);
                            let mut text = f.field_value.clone();
                            if let Some(d) = def {
                                if d.field_type == PatFieldType::PickList {
                                    let items = self.db.select::<PatFieldPickItem>("WHERE PatFieldDefNum = ?", (d.pat_field_def_num,))?;
                                    if let Some(it) = items.iter().find(|x| x.name == f.field_value).filter(|x| !x.abbreviation.trim().is_empty()) {
                                        text = it.abbreviation.clone();
                                    }
                                } else if d.field_type == PatFieldType::Checkbox {
                                    text = if f.field_value == "1" { "X".into() } else { String::new() };
                                } else if d.field_type == PatFieldType::Currency {
                                    if let Ok(v) = text.trim().parse::<f64>() {
                                        text = crate::format::currency(v);
                                    }
                                }
                            }
                            cell.text = text;
                        }
                    }
                    _ => {}
                }
                let _ = j;
                cells.push(cell);
            }
            let row = grid.add(cells);
            row.key = g.pat_num;
            if selected.is_none() && g.pat_num == p.guarantor {
                selected = Some(i);
            }
        }
        Ok(Some((grid, selected)))
    }

    /// Whether the toolbar shows the Super Family buttons (ShowFeatureSuperfamilies).
    pub fn family_super_shown(&mut self) -> Result<bool> {
        self.pa_on("ShowFeatureSuperfamilies")
    }
}
