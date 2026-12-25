//! The patient's referrals window (FrmReferralsPatient) with the attachment window (FrmRefAttachEdit), the referral
//! picker (FrmReferralSelect), the referral window (FrmReferralEdit) and its referral commlogs (FrmCommReferral).
use crate::format::{short_date, short_time};
use crate::grid::{cells, Grid};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// Referral.GetNameFL: First Middle Last, Title.
pub fn referral_name_fl(r: &Referral) -> String {
    let mut s = String::new();
    if !r.f_name.is_empty() {
        s += &format!("{} ", r.f_name);
    }
    if !r.m_name.is_empty() {
        s += &format!("{} ", r.m_name);
    }
    s += &r.l_name;
    if !r.title.is_empty() {
        s += &format!(", {}", r.title);
    }
    s
}

/// The three referral types as the windows list them (To, From, then the office's name for the other kind).
pub fn ref_type_names(other: &str) -> [String; 3] {
    ["To".into(), "From".into(), other.into()]
}

pub const REF_TO_STATUS: [&str; 6] = ["None", "Declined", "Scheduled", "Consulted", "InTreatment", "Complete"];

/// FrmReferralsPatient.
#[derive(Clone, Debug, Default)]
pub struct ReferralsWindow {
    pub pat_num: i64,
    /// RefAttaches.RefreshFiltered: the patient's attachments to existing referrals, by ItemOrder.
    pub attaches: Vec<RefAttach>,
    /// The rows (each row's key is its RefAttachNum); attachments whose referral can't be read have no row.
    pub grid: Grid,
    /// "Could not retrieve referral..." when a row was left out.
    pub warning: Option<String>,
}

/// FrmRefAttachEdit.
#[derive(Clone, Debug, Default)]
pub struct AttachEdit {
    pub cur: RefAttach,
    pub old: RefAttach,
    pub is_new: bool,
    pub name: String,
    pub is_patient: bool,
    pub referral_note: String,
    pub types: [String; 3],
    pub ref_type: usize,
    pub date: String,
    pub order: String,
    pub status: usize,
    pub note: String,
    pub transition: bool,
    pub proc_text: String,
    pub date_complete: String,
    /// The providers listed (short list), and the one chosen (None: no provider).
    pub provs: Vec<Provider>,
    pub prov: Option<i64>,
    /// The referral slips made for this patient and referral (sheet number, date shown).
    pub slips: Vec<(i64, String)>,
}

/// FrmReferralSelect's filters.
#[derive(Clone, Debug)]
pub struct SelectFilter {
    pub hidden: bool,
    pub patients: bool,
    pub doctors: bool,
    pub other: bool,
    pub preferred: bool,
    pub search: String,
}

/// FrmReferralSelect.
#[derive(Clone, Debug)]
pub struct ReferralSelect {
    pub filter: SelectFilter,
    pub list: Vec<Referral>,
    pub grid: Grid,
    pub count_text: String,
}

/// FrmReferralEdit.
#[derive(Clone, Debug, Default)]
pub struct ReferralEdit {
    pub cur: Referral,
    pub is_new: bool,
    pub is_patient: bool,
    pub read_only_title: bool,
    pub title: String,
    /// The specialties (None first, as key 0).
    pub specialties: Vec<(i64, String)>,
    /// Index into specialties (None for no selection, which only a patient referral has).
    pub specialty: Option<usize>,
    pub phone1: String,
    pub phone2: String,
    pub phone3: String,
    /// Patients referred to and from (with counts), and how many.
    pub pats_to: Vec<String>,
    pub pats_from: Vec<String>,
    /// Referral slips: Default, then the custom referral slip definitions (number, description).
    pub slips: Vec<(i64, String)>,
    pub slip: usize,
    /// Commlogs made before a new referral is saved.
    pub new_comms: Vec<Commlog>,
    pub show_hidden_comms: bool,
}

/// FrmCommReferral.
#[derive(Clone, Debug, Default)]
pub struct CommEdit {
    pub cur: Commlog,
    pub old: Commlog,
    pub is_new: bool,
    pub user: String,
    pub created: String,
    pub anchored: bool,
    pub hidden: bool,
}

pub const COMM_MODES: [&str; 6] = ["None", "Email", "Mail", "Phone", "InPerson", "Text"];
pub const COMM_SENT: [&str; 3] = ["Neither", "Sent", "Received"];

impl Session {
    /// The office's name for the third referral type (the Referrals display field's description, else "Referral").
    fn referral_other_name(&mut self) -> Result<String> {
        // DisplayFields.GetForCategory: the saved fields, else the defaults (whose Referrals field has no description).
        let ctx = self.display_fields_ctx()?;
        let d = self.display_fields_for(DisplayFieldCategory::PatientInformation, &ctx)?;
        Ok(d.iter().find(|x| x.internal_name == "Referrals").map(|x| x.description.clone()).filter(|x| !x.trim().is_empty()).unwrap_or_else(|| "Referral".into()))
    }

    /// Referrals.GetNameFL(referralNum).
    pub fn referral_name(&mut self, referral_num: i64) -> Result<String> {
        if referral_num == 0 {
            return Ok(String::new());
        }
        Ok(self.db.select_one::<Referral>(referral_num)?.map(|r| referral_name_fl(&r)).unwrap_or_default())
    }

    fn proc_text(&mut self, proc_num: i64) -> Result<String> {
        let Some(p) = self.db.select_one::<Procedure>(proc_num)? else { return Ok(String::new()) };
        let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
        Ok(format!("{} {}", self.tooth_and_surf_pub(&code, &p.surf, &p.tooth_num)?, code.abbr_desc))
    }

    /// FrmReferralsPatient's Load and FillGrid.
    pub fn referrals_open(&mut self, pat_num: i64) -> Result<ReferralsWindow> {
        let mut w = ReferralsWindow { pat_num, ..Default::default() };
        self.referrals_fill(&mut w)?;
        Ok(w)
    }

    pub fn referrals_fill(&mut self, w: &mut ReferralsWindow) -> Result<()> {
        w.attaches = self.db.select::<RefAttach>(
            "WHERE PatNum = ? AND ReferralNum IN (SELECT ReferralNum FROM referral) ORDER BY ItemOrder",
            (w.pat_num,),
        )?;
        let names = ref_type_names(&self.referral_other_name()?);
        let mut g = Grid::new("", &[("Referral Type", 85.0), ("Name", 120.0), ("Date", 65.0), ("Status", 70.0), ("Proc", 120.0), ("Note", 170.0), ("Email", 190.0)]);
        let mut invalid = false;
        for a in w.attaches.clone() {
            let Some(r) = self.db.select_one::<Referral>(a.referral_num)? else {
                invalid = true;
                continue;
            };
            let proc = if a.proc_num == 0 { String::new() } else { self.proc_text(a.proc_num)? };
            let row = g.add(cells([
                names.get(a.ref_type.0 as usize).cloned().unwrap_or_default(),
                referral_name_fl(&r),
                short_date(a.ref_date),
                REF_TO_STATUS.get(a.ref_to_status.0 as usize).copied().unwrap_or("").to_string(),
                proc,
                a.note.clone(),
                r.e_mail.clone(),
            ]));
            row.key = a.ref_attach_num;
        }
        w.grid = g;
        w.warning = invalid.then(|| "Could not retrieve referral. Please run Database Maintenance or call support.".to_string());
        Ok(())
    }

    /// Add From / Add To / Add (custom): the new attachment for the picked referral, logged.
    pub fn referral_attach(&mut self, w: &mut ReferralsWindow, referral: &Referral, kind: ReferralType) -> Result<i64> {
        self.require(EnumPermType::RefAttachAdd)?;
        let order = w.attaches.iter().map(|x| x.item_order + 1).max().unwrap_or(0);
        let mut a = RefAttach {
            referral_num: referral.referral_num,
            pat_num: w.pat_num,
            ref_type: kind,
            ref_date: self.today(),
            is_transition_of_care: kind != ReferralType::RefCustom && referral.is_doctor,
            item_order: order,
            ..Default::default()
        };
        if kind == ReferralType::RefTo {
            // An educated guess at who is referring: the user's provider, the last appointment's, else the patient's.
            let last: i64 = self
                .db
                .rows(
                    "SELECT ProvNum FROM appointment WHERE AptStatus IN (2,1) AND AptDateTime <= ? AND PatNum = ? ORDER BY AptDateTime DESC LIMIT 1",
                    (chrono::Local::now().naive_local().format("%Y-%m-%d %H:%M:%S").to_string(), w.pat_num),
                )?
                .first()
                .map(|r| r[0].as_i64())
                .unwrap_or(0);
            a.prov_num = if self.user.prov_num != 0 {
                self.user.prov_num
            } else if last != 0 {
                last
            } else {
                self.patient_prov_num(w.pat_num)?
            };
        }
        self.db.insert(&mut a)?;
        let name = referral_name_fl(referral);
        let text = match kind {
            ReferralType::RefFrom => format!("Referred From {name}"),
            ReferralType::RefTo => format!("Referred To {name}"),
            _ => format!("Referred (custom) {name}"),
        };
        security_log::write(&mut self.db, &self.user, EnumPermType::RefAttachAdd, w.pat_num, &text, 0)?;
        self.referrals_fill(w)?;
        Ok(a.ref_attach_num)
    }

    /// Patients.GetProvNum: the patient's primary provider, else the practice default.
    fn patient_prov_num(&mut self, pat_num: i64) -> Result<i64> {
        let p = self.db.select_one::<Patient>(pat_num)?.map(|p| p.pri_prov).unwrap_or(0);
        if p != 0 {
            return Ok(p);
        }
        Ok(self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    /// Up (true) or Down: swaps the selected row's ItemOrder with its neighbour's in the grid. Gives the new row.
    pub fn referral_move(&mut self, w: &mut ReferralsWindow, row: usize, up: bool) -> Result<usize> {
        if up && row == 0 || !up && row + 1 >= w.grid.rows.len() {
            return Ok(row);
        }
        let dest = if up { row - 1 } else { row + 1 };
        let find = |w: &ReferralsWindow, i: usize| w.attaches.iter().position(|a| a.ref_attach_num == w.grid.rows[i].key).unwrap();
        let (si, di) = (find(w, row), find(w, dest));
        let (src_old, dst_old) = (w.attaches[si].clone(), w.attaches[di].clone());
        let src_order = src_old.item_order;
        let mut src = src_old.clone();
        src.item_order = dst_old.item_order;
        self.db.update(&src, &src_old)?;
        let mut dst = dst_old.clone();
        dst.item_order = src_order;
        self.db.update(&dst, &dst_old)?;
        w.attaches[si] = src;
        w.attaches[di] = dst;
        w.grid.rows.swap(row, dest);
        Ok(dest)
    }

    /// FrmRefAttachEdit's Load.
    pub fn ref_attach_open(&mut self, ref_attach_num: i64) -> Result<Option<AttachEdit>> {
        let Some(a) = self.db.select_one::<RefAttach>(ref_attach_num)? else { return Ok(None) };
        let mut e = AttachEdit { cur: a.clone(), old: a, types: ref_type_names(&self.referral_other_name()?), ..Default::default() };
        self.ref_attach_fill(&mut e)?;
        e.provs = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        e.prov = (e.cur.prov_num > 0).then_some(e.cur.prov_num);
        self.ref_attach_slips(&mut e)?;
        Ok(Some(e))
    }

    /// FillData.
    fn ref_attach_fill(&mut self, e: &mut AttachEdit) -> Result<()> {
        let Some(r) = self.db.select_one::<Referral>(e.cur.referral_num)? else { return Ok(()) };
        e.name = referral_name_fl(&r);
        e.is_patient = r.pat_num > 0;
        e.referral_note = r.note.clone();
        e.ref_type = e.cur.ref_type.0 as usize;
        e.date = short_date(e.cur.ref_date);
        e.order = e.cur.item_order.to_string();
        e.status = e.cur.ref_to_status.0 as usize;
        e.note = e.cur.note.clone();
        e.transition = e.cur.is_transition_of_care;
        e.proc_text = if e.cur.proc_num != 0 { self.proc_text(e.cur.proc_num)? } else { String::new() };
        e.date_complete = short_date(e.cur.date_proc_complete);
        Ok(())
    }

    /// Sheets.GetReferralSlips.
    fn ref_attach_slips(&mut self, e: &mut AttachEdit) -> Result<()> {
        let list = self.db.select::<Sheet>(
            "WHERE PatNum = ? AND SheetType = ? AND EXISTS(SELECT * FROM sheetfield f WHERE f.SheetNum = sheet.SheetNum AND f.FieldType = ? AND f.FieldName = 'ReferralNum' AND f.FieldValue = ?) AND IsDeleted = 0 ORDER BY DateTimeSheet",
            (e.cur.pat_num, SheetTypeEnum::ReferralSlip.0, SheetFieldType::Parameter.0, e.cur.referral_num.to_string()),
        )?;
        e.slips = list.iter().map(|s| (s.sheet_num, short_date(s.date_time_sheet.date()))).collect();
        Ok(())
    }

    /// Change (referral): the attachment points at another referral, logged when it differs (saved with the window).
    pub fn ref_attach_change(&mut self, e: &mut AttachEdit, referral_num: i64) -> Result<()> {
        self.require(EnumPermType::RefAttachAdd)?;
        let before = e.cur.referral_num;
        e.cur.referral_num = referral_num;
        if before != referral_num {
            let text = format!("Referral attachment changed from: '{}' to: '{}'", self.referral_name(before)?, self.referral_name(referral_num)?);
            security_log::write(&mut self.db, &self.user, EnumPermType::RefAttachAdd, e.cur.pat_num, &text, 0)?;
        }
        self.ref_attach_fill(e)
    }

    /// After the referral window (Edit Referral): the window's values are kept (DataToCur), the referral's shown again.
    pub fn ref_attach_after_referral_edit(&mut self, e: &mut AttachEdit) -> Result<()> {
        self.ref_attach_to_cur(e)?;
        self.ref_attach_fill(e)
    }

    pub fn ref_attach_slips_refresh(&mut self, e: &mut AttachEdit) -> Result<()> {
        self.ref_attach_slips(e)
    }

    /// DataToCur.
    fn ref_attach_to_cur(&mut self, e: &mut AttachEdit) -> Result<()> {
        let date = parse_date_box(&e.date)?;
        let done = parse_date_box(&e.date_complete)?;
        let (Some(date), Some(done)) = (date, done) else { return fail("Please fix data entry errors first.") };
        e.cur.ref_type = ReferralType(e.ref_type as i64);
        e.cur.prov_num = -1;
        if e.ref_type == 0 {
            e.cur.prov_num = e.prov.unwrap_or(0);
        }
        e.cur.ref_date = date;
        e.cur.ref_to_status = ReferralToStatus(e.status as i64);
        e.cur.note = e.note.clone();
        e.cur.is_transition_of_care = e.transition;
        e.cur.date_proc_complete = done;
        Ok(())
    }

    /// The EHR warning Save asks about first (None when there's nothing to warn about).
    pub fn ref_attach_ehr_warning(&mut self, e: &AttachEdit) -> Result<Option<String>> {
        if e.ref_type != 0 || self.db.pref("ShowFeatureEhr")?.as_deref() != Some("1") {
            return Ok(None);
        }
        let mut w = String::new();
        if e.prov.is_none() {
            w += "Selected patient referral does not have a referring provider set.";
        }
        if !e.transition {
            if !w.is_empty() {
                w += "\r\n";
            }
            w += "Selected patient referral is not flagged as a transition of care.";
        }
        if w.is_empty() {
            return Ok(None);
        }
        Ok(Some(w + "\r\nIt will not meet the EHR summary of care requirements.  Continue anyway?"))
    }

    /// Save.
    pub fn ref_attach_save(&mut self, e: &mut AttachEdit) -> Result<()> {
        self.ref_attach_to_cur(e)?;
        if e.is_new {
            self.db.insert(&mut e.cur)?;
        } else {
            self.db.update(&e.cur, &e.old)?;
        }
        Ok(())
    }

    /// Detach (after its question): logged, then RefAttaches.Delete (the later ones move up).
    pub fn ref_attach_detach(&mut self, e: &AttachEdit) -> Result<()> {
        self.require(EnumPermType::RefAttachDelete)?;
        let text = format!("Referral attachment deleted for {}", self.referral_name(e.cur.referral_num)?);
        security_log::write(&mut self.db, &self.user, EnumPermType::RefAttachDelete, e.cur.pat_num, &text, 0)?;
        self.db.execute("UPDATE refattach SET ItemOrder=ItemOrder-1 WHERE PatNum=? AND ItemOrder > ?", (e.cur.pat_num, e.cur.item_order))?;
        self.db.execute("DELETE FROM refattach WHERE RefAttachNum = ?", (e.cur.ref_attach_num,))?;
        Ok(())
    }

    /// FrmReferralSelect's Load (in selection mode, everyone shown).
    pub fn referral_select_open(&mut self) -> Result<ReferralSelect> {
        let preferred = self.db.pref("ShowPreferedReferrals")?.as_deref() == Some("1");
        let filter = SelectFilter { hidden: false, patients: true, doctors: true, other: true, preferred, search: String::new() };
        let mut s = ReferralSelect { filter, list: vec![], grid: Grid::default(), count_text: String::new() };
        self.referral_select_fill(&mut s)?;
        Ok(s)
    }

    /// FillTable.
    pub fn referral_select_fill(&mut self, s: &mut ReferralSelect) -> Result<()> {
        // The cache: SELECT * FROM referral ORDER BY LName (over the text protocol, as 24.3 reads it).
        let mut list: Vec<Referral> = self.db.select::<Referral>("ORDER BY LName", ())?;
        // Ties keep the server's order, as the cache does.
        let f = &s.filter;
        if !f.hidden {
            list.retain(|x| !x.is_hidden);
        }
        if !f.patients {
            list.retain(|x| x.pat_num <= 0);
        }
        if !f.doctors {
            list.retain(|x| !x.is_doctor);
        }
        if !f.other {
            list.retain(|x| !(x.pat_num == 0 && !x.is_doctor));
        }
        if f.preferred {
            list.retain(|x| x.is_preferred);
        }
        if !f.search.trim().is_empty() {
            let tokens: Vec<String> = f.search.to_lowercase().split(' ').filter(|t| !t.is_empty()).map(String::from).collect();
            list.retain(|x| !tokens.iter().any(|t| !x.f_name.to_lowercase().contains(t) && !x.l_name.to_lowercase().contains(t) && !x.business_name.to_lowercase().contains(t)));
        }
        let specs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ProviderSpecialties.0,))?;
        let mut g = Grid::new("", &[("LastName", 150.0), ("FirstName", 80.0), ("MI", 30.0), ("Title", 70.0), ("Specialty", 70.0), ("Patient", 45.0), ("Business Name", 150.0), ("Note", 0.0)]);
        for (i, r) in list.iter().enumerate() {
            let spec = if r.is_doctor { specs.iter().find(|d| d.def_num == r.specialty).map(|d| d.item_name.clone()).unwrap_or_default() } else { String::new() };
            let mi: String = r.m_name.chars().take(1).collect::<String>().to_uppercase();
            let row = g.add(cells([r.l_name.clone(), r.f_name.clone(), mi, r.title.clone(), spec, if r.pat_num > 0 { "X".into() } else { String::new() }, r.business_name.clone(), r.note.clone()]));
            row.key = r.referral_num;
            if r.is_hidden {
                row.text_color = Some(0x808080);
            }
            if i >= 499 {
                break;
            }
        }
        s.count_text = format!("{} results found", g.rows.len());
        s.grid = g;
        s.list = list;
        Ok(())
    }

    /// Add in the picker, after "Is the referral source an existing patient?": the referral window for a new
    /// referral, or the patient's existing referral.
    pub fn referral_new(&mut self, pat_num: Option<i64>) -> Result<ReferralEdit> {
        self.require(EnumPermType::ReferralAdd)?;
        let mut r = Referral::default();
        let mut is_new = true;
        if let Some(p) = pat_num {
            r.pat_num = p;
            if let Some(found) = self.db.select::<Referral>("WHERE PatNum = ? ORDER BY LName", (p,))?.into_iter().next() {
                r = found;
                is_new = false;
            }
        }
        self.referral_edit_load(r, is_new)
    }

    /// The referral window for an existing referral.
    pub fn referral_edit_open(&mut self, referral_num: i64) -> Result<Option<ReferralEdit>> {
        let Some(r) = self.db.select_one::<Referral>(referral_num)? else { return Ok(None) };
        Ok(Some(self.referral_edit_load(r, false)?))
    }

    /// FrmReferralEdit's Load.
    fn referral_edit_load(&mut self, mut r: Referral, is_new: bool) -> Result<ReferralEdit> {
        let is_patient = r.pat_num > 0;
        let mut specialties = vec![(0, "None".to_string())];
        for d in self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ProviderSpecialties.0,))? {
            specialties.push((d.def_num, d.item_name));
        }
        let mut title = if is_new { "Add Referral".to_string() } else { "Edit Referral".to_string() };
        let mut specialty = None;
        if is_patient {
            if is_new {
                let p = self.db.select_one::<Patient>(r.pat_num)?.unwrap_or_default();
                r.address = p.address.clone();
                r.address2 = p.address2.clone();
                r.city = p.city.clone();
                r.e_mail = p.email.clone();
                r.f_name = p.f_name.clone();
                r.l_name = p.l_name.clone();
                r.m_name = p.middle_i.clone();
                r.ssn = p.ssn.clone();
                r.telephone = exact_ten(&p.hm_phone);
                r.phone2 = if p.wk_phone.is_empty() { p.wireless_phone.clone() } else { p.wk_phone.clone() };
                r.st = p.state.clone();
                r.zip = p.zip.clone();
            }
        } else {
            if is_new {
                r = Referral::default();
            }
            // SetSelectedKey: a missing specialty shows None.
            specialty = Some(specialties.iter().position(|(k, _)| *k == r.specialty).unwrap_or(0));
        }
        let (mut phone1, mut phone2, mut phone3) = (String::new(), String::new(), String::new());
        if r.telephone.chars().count() == 10 {
            let c: Vec<char> = r.telephone.chars().collect();
            phone1 = c[0..3].iter().collect();
            phone2 = c[3..6].iter().collect();
            phone3 = c[6..].iter().collect();
        }
        let pats = |s: &mut Session, t: ReferralType| -> Result<Vec<String>> {
            let rows = s.db.rows_text(&format!(
                "SELECT CONCAT(CONCAT(patient.LName,', '),patient.FName) FROM patient,refattach,referral WHERE patient.PatNum=refattach.PatNum AND refattach.ReferralNum=referral.ReferralNum AND refattach.RefType={} AND referral.ReferralNum={}",
                t.0, r.referral_num
            ))?;
            let all: Vec<String> = rows.iter().map(|x| x[0].as_str()).collect();
            let mut unique: Vec<String> = vec![];
            for n in &all {
                if !unique.contains(n) {
                    unique.push(n.clone());
                }
            }
            Ok(unique
                .iter()
                .map(|n| {
                    let c = all.iter().filter(|x| *x == n).count();
                    if c == 1 {
                        n.clone()
                    } else {
                        format!("{n} ({c})")
                    }
                })
                .collect())
        };
        let pats_to = pats(self, ReferralType::RefTo)?;
        let pats_from = pats(self, ReferralType::RefFrom)?;
        let mut slips = vec![(0, "Default".to_string())];
        let mut slip = 0;
        for d in self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (SheetTypeEnum::ReferralSlip.0,))? {
            if r.slip == d.sheet_def_num {
                slip = slips.len();
            }
            slips.push((d.sheet_def_num, d.description));
        }
        let read_only_title = !is_new && !self.has_permission(EnumPermType::ReferralEdit)?;
        if read_only_title {
            title += " - Read Only";
        }
        Ok(ReferralEdit { cur: r, is_new, is_patient, read_only_title, title, specialties, specialty, phone1, phone2, phone3, pats_to, pats_from, slips, slip, ..Default::default() })
    }

    /// The commlog grid: anchored ones first, each list by date; hidden ones only when shown. (commlog, anchored)
    pub fn referral_comms(&mut self, e: &ReferralEdit) -> Result<Vec<(Commlog, bool)>> {
        let list = if e.is_new {
            e.new_comms.clone()
        } else if e.cur.referral_num == 0 {
            vec![]
        } else {
            self.db.select::<Commlog>("WHERE ReferralNum = ? ORDER BY CommDateTime", (e.cur.referral_num,))?
        };
        let (anchored, rest): (Vec<Commlog>, Vec<Commlog>) = list.into_iter().partition(|c| c.comm_referral_behavior == EnumCommReferralBehavior::TopAnchored);
        let mut v: Vec<(Commlog, bool)> = anchored.into_iter().map(|c| (c, true)).collect();
        v.extend(rest.into_iter().filter(|c| e.show_hidden_comms || c.comm_referral_behavior != EnumCommReferralBehavior::Hidden).map(|c| (c, false)));
        Ok(v)
    }

    /// The commlog grid's rows (Date, Hidden, Description).
    pub fn referral_comm_rows(&mut self, e: &ReferralEdit) -> Result<Vec<Vec<String>>> {
        Ok(self
            .referral_comms(e)?
            .iter()
            .map(|(c, _)| {
                vec![
                    crate::format::short_date_raw(c.comm_date_time.date()),
                    if c.comm_referral_behavior == EnumCommReferralBehavior::Hidden { "X".into() } else { String::new() },
                    c.note.clone(),
                ]
            })
            .collect())
    }

    /// Save's checks and save. Some(question) when a new referral's name is taken ("Add anyway?" — answer with
    /// `add_anyway`).
    pub fn referral_save(&mut self, e: &mut ReferralEdit, add_anyway: bool) -> Result<Option<&'static str>> {
        if !e.is_new {
            self.require(EnumPermType::ReferralEdit)?;
        }
        let phone = format!("{}{}{}", e.phone1, e.phone2, e.phone3);
        let n = phone.chars().count();
        if n > 0 && n < 10 {
            return fail("Invalid phone");
        }
        if e.cur.l_name.is_empty() {
            return fail("Please enter a last name.");
        }
        if e.specialty.is_none() && !e.is_patient {
            return fail("Please select a specialty.");
        }
        if e.cur.is_trusted_direct {
            return fail("Trusting e-mail addresses for Direct messaging is not built yet in this program. Uncheck E-mail Trust for Direct.");
        }
        e.cur.telephone = phone;
        e.cur.slip = e.slips.get(e.slip).map(|x| x.0).unwrap_or(0);
        if !e.is_patient {
            e.cur.specialty = e.specialty.and_then(|i| e.specialties.get(i)).map(|x| x.0).unwrap_or(0);
        }
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        if e.is_new {
            let key = format!("{}{}", e.cur.l_name, e.cur.f_name);
            let taken = self.db.select::<Referral>("", ())?.iter().any(|x| format!("{}{}", x.l_name, x.f_name) == key);
            if taken && !add_anyway {
                return Ok(Some("Referral of same name exists. Add anyway?"));
            }
            let text = format!("Referral '{}, {}' created", e.cur.l_name, e.cur.f_name);
            security_log::write(&mut self.db, &self.user, EnumPermType::ReferralAdd, e.cur.pat_num, &text, 0)?;
            self.db.insert(&mut e.cur)?;
            let mut sig = Signalod { i_type: InvalidType::Referral, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
            for c in e.new_comms.iter_mut() {
                let old = c.clone();
                c.referral_num = e.cur.referral_num;
                self.db.update(c, &old)?;
            }
        } else {
            let text = format!("Referral '{}, {}' edited", e.cur.l_name, e.cur.f_name);
            security_log::write(&mut self.db, &self.user, EnumPermType::ReferralEdit, e.cur.pat_num, &text, 0)?;
            let old = self.db.select_one::<Referral>(e.cur.referral_num)?.unwrap_or_default();
            self.db.update(&e.cur, &old)?;
            if !clinics_on {
                // The clinic picker holds "none" without clinics: the referral's clinic links are cleared.
                self.db.execute("DELETE FROM referralcliniclink WHERE ReferralNum = ?", (e.cur.referral_num,))?;
            }
        }
        Ok(None)
    }

    /// Cancel or Delete on a new referral: its commlogs go.
    pub fn referral_cancel(&mut self, e: &ReferralEdit) -> Result<()> {
        if e.is_new {
            for c in &e.new_comms {
                self.db.execute("DELETE FROM commlog WHERE CommlogNum = ?", (c.commlog_num,))?;
            }
        }
        Ok(())
    }

    /// Delete (after its question, for an existing referral).
    pub fn referral_delete(&mut self, e: &ReferralEdit) -> Result<()> {
        self.require(EnumPermType::ReferralEdit)?;
        let n = e.cur.referral_num;
        let one = |s: &mut Session, sql: &str| -> Result<bool> { Ok(!s.db.rows(sql, (n,))?.is_empty()) };
        if one(self, "SELECT 1 FROM refattach WHERE ReferralNum = ? LIMIT 1")? {
            return fail("Cannot delete Referral because it is attached to patients");
        }
        if one(self, "SELECT 1 FROM claim WHERE ReferringProv = ? LIMIT 1")? {
            return fail("Cannot delete Referral because it is attached to claims");
        }
        if one(self, "SELECT 1 FROM procedurelog WHERE OrderingReferralNum = ? LIMIT 1")? {
            return fail("Cannot delete Referral because it is attached to procedures");
        }
        self.db.execute("DELETE FROM referral WHERE ReferralNum = ?", (n,))?;
        self.db.execute("DELETE FROM commlog WHERE ReferralNum = ?", (n,))?;
        let text = format!("Referral '{}, {}' deleted", e.cur.l_name, e.cur.f_name);
        security_log::write(&mut self.db, &self.user, EnumPermType::ReferralEdit, e.cur.pat_num, &text, 0)
    }

    /// FrmCommReferral for a new commlog (Add in the referral window).
    pub fn referral_comm_new(&mut self, e: &ReferralEdit) -> Result<CommEdit> {
        let c = Commlog { comm_date_time: chrono::Local::now().naive_local().with_nanosecond_zero(), comm_type: 0, user_num: self.user.user_num, referral_num: e.cur.referral_num, ..Default::default() };
        self.referral_comm_load(c, true)
    }

    pub fn referral_comm_open(&mut self, c: Commlog) -> Result<CommEdit> {
        self.referral_comm_load(c, false)
    }

    fn referral_comm_load(&mut self, c: Commlog, is_new: bool) -> Result<CommEdit> {
        let user = self.db.select_one::<Userod>(c.user_num)?.map(|u| u.user_name).unwrap_or_default();
        let created = if chrono::Datelike::year(&c.date_t_entry) > 1880 { format!("{}  {}", crate::format::short_date_raw(c.date_t_entry.date()), short_time(c.date_t_entry)) } else { String::new() };
        let anchored = c.comm_referral_behavior == EnumCommReferralBehavior::TopAnchored;
        let hidden = c.comm_referral_behavior == EnumCommReferralBehavior::Hidden;
        Ok(CommEdit { old: c.clone(), cur: c, is_new, user, created, anchored, hidden })
    }

    /// Save: nothing when the note is empty (false); else the commlog is written.
    pub fn referral_comm_save(&mut self, c: &mut CommEdit) -> Result<bool> {
        if c.cur.note.is_empty() {
            return Ok(false);
        }
        c.cur.comm_referral_behavior = EnumCommReferralBehavior::None;
        if c.anchored {
            c.cur.comm_referral_behavior = EnumCommReferralBehavior::TopAnchored;
        }
        if c.hidden {
            c.cur.comm_referral_behavior = EnumCommReferralBehavior::Hidden;
        }
        if c.is_new {
            self.db.insert(&mut c.cur)?;
            if let Some(saved) = self.db.select_one::<Commlog>(c.cur.commlog_num)? {
                c.cur = saved;
            }
        } else {
            self.db.update(&c.cur, &c.old)?;
        }
        Ok(true)
    }
}

/// TelephoneNumbers.FormatNumbersExactTen: the first ten digits (a leading 1 skipped), else blank.
fn exact_ten(p: &str) -> String {
    let mut v = String::new();
    for c in p.chars() {
        if c.is_numeric() {
            if !(v.is_empty() && c == '1') {
                v.push(c);
            }
        }
        if v.chars().count() == 10 {
            return v;
        }
    }
    String::new()
}

/// A ValidDate box: blank is no date; otherwise it has to read as a date.
fn parse_date_box(text: &str) -> Result<Option<NaiveDate>> {
    if text.trim().is_empty() {
        return Ok(Some(cd_model::table::MIN_DATE));
    }
    Ok(crate::format::parse_short_date(text))
}

trait NoNanos {
    fn with_nanosecond_zero(self) -> Self;
}
impl NoNanos for chrono::NaiveDateTime {
    fn with_nanosecond_zero(self) -> Self {
        chrono::Timelike::with_nanosecond(&self, 0).unwrap_or(self)
    }
}
