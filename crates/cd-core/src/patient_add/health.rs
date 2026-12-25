//! The patient edit window's public health tab: races and ethnicities (FrmPatientRaceEthnicity, used while the EHR
//! feature is off), sexual orientation and gender identity, the responsible party (FrmFamilyMemberSelect), the site
//! picker (FrmSites in selection mode), and a patient as the referral source.
use super::PatientEdit;
use crate::referrals::ReferralEdit;
use crate::{fail, Result, Session};
use cd_model::*;

/// PatientRace.DECLINE_SPECIFY_RACE_CODE.
pub const DECLINE_RACE: &str = "ASKU-RACE";
/// PatientRace.DECLINE_SPECIFY_ETHNICITY_CODE.
pub const DECLINE_ETHNICITY: &str = "ASKU-ETHNICITY";
/// PatientRace.MULTI_RACE_CODE.
pub const MULTI_RACE: &str = "MULTI-RACE";

/// A patient's race or ethnicity as PatientRaces.GetForPatient gives it (the row with its cdcrec description).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaceRow {
    pub code: String,
    pub description: String,
    pub is_ethnicity: bool,
    pub heirarchical: String,
}

/// SexOrientation: the combo text (Description attribute, else the name) and the SNOMED code stored.
pub const SEX_ORIENTATIONS: [(&str, &str); 6] = [
    ("Gay or Lesbian", "38628009"),
    ("Straight", "20430005"),
    ("Bisexual", "42035005"),
    ("Additional orientation", "OTH"),
    ("Don't know", "UNK"),
    ("Choose not to disclose", "ASKU"),
];
/// SexOrientation.AdditionalOrientation.
pub const SEX_ORIENTATION_OTHER: usize = 3;

/// GenderId.
pub const GENDER_IDS: [(&str, &str); 7] = [
    ("Male", "446151000124109"),
    ("Female", "446141000124107"),
    ("Transgender Male/Female-to-Male", "407377005"),
    ("Transgender Female/Male-to-Female", "407376001"),
    ("Genderqueer", "446131000124102"),
    ("Additional gender category", "OTH"),
    ("Choose not to disclose", "ASKU"),
];
/// GenderId.AdditionalGenderCategory.
pub const GENDER_ID_OTHER: usize = 5;

/// The combo index whose SNOMED code is the stored one (the last match, as 24.3's load loop picks), or none.
pub fn snomed_index(list: &[(&str, &str)], stored: &str) -> Option<usize> {
    list.iter().rposition(|(_, s)| *s == stored)
}

/// PatientRaces.GetRaceDescription.
pub fn race_description(races: &[RaceRow]) -> String {
    races.iter().filter(|r| !r.is_ethnicity).map(|r| r.description.as_str()).collect::<Vec<_>>().join(", ")
}

/// PatientRaces.GetEthnicityDescription.
pub fn ethnicity_description(races: &[RaceRow]) -> String {
    races.iter().filter(|r| r.is_ethnicity).map(|r| r.description.as_str()).collect::<Vec<_>>().join(", ")
}

/// The race and ethnicity window (FrmPatientRaceEthnicity).
#[derive(Clone, Debug, Default)]
pub struct RaceWindow {
    /// All races, then 'DECLINED TO SPECIFY' (FillRaceData).
    pub race_all: Vec<Cdcrec>,
    pub eth_all: Vec<Cdcrec>,
    /// The patient's races and ethnicities as picked.
    pub race_pat: Vec<Cdcrec>,
    pub eth_pat: Vec<Cdcrec>,
    /// "Codes need to be imported" and Import show while the cdcrec table has no races or no ethnicities.
    pub need_codes: bool,
}

/// One node of the race or ethnicity tree (FillTree): the index into the list and the node's text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeNode {
    pub index: usize,
    pub text: String,
    pub children: Vec<TreeNode>,
}

fn level(c: &Cdcrec) -> usize {
    c.heirarchical_code.matches('.').count() + 1
}

/// FillTree: R1 at the top, R1.05 under it and so on; the text is the code and description, the description alone
/// for 'DECLINED TO SPECIFY'. Nodes deeper than six levels are left out, as 24.3's six node slots do.
pub fn race_tree(list: &[Cdcrec]) -> Vec<TreeNode> {
    let mut roots: Vec<TreeNode> = vec![];
    // The open path: path[k] is the node at level k+1 being filled.
    let mut path: Vec<TreeNode> = vec![];
    let close_to = |path: &mut Vec<TreeNode>, roots: &mut Vec<TreeNode>, depth: usize| {
        while path.len() > depth {
            let n = path.pop().unwrap();
            match path.last_mut() {
                Some(parent) => parent.children.push(n),
                None => roots.push(n),
            }
        }
    };
    for (i, c) in list.iter().enumerate() {
        let lv = level(c);
        if lv > 6 {
            continue;
        }
        close_to(&mut path, &mut roots, lv - 1);
        let text = if c.cdcrec_code.starts_with("ASKU") { c.description.clone() } else { format!("{} {}", c.cdcrec_code, c.description) };
        // A node whose parent level is missing hangs under the deepest open node, as 24.3's slots keep the last one.
        path.push(TreeNode { index: i, text, children: vec![] });
    }
    close_to(&mut path, &mut roots, 0);
    roots
}

/// FillGrid: the code (blank for the declined and multiracial entries) and the description.
pub fn race_grid_rows(list: &[Cdcrec]) -> Vec<[String; 2]> {
    list.iter()
        .map(|c| {
            let code = if c.cdcrec_code.starts_with("ASKU") || c.cdcrec_code == MULTI_RACE { String::new() } else { c.cdcrec_code.clone() };
            [code, c.description.clone()]
        })
        .collect()
}

impl Session {
    /// PatientRaces.GetForPatient (with 24.3's join, read as text so the rows come back in its order).
    pub fn patient_races(&mut self, pat_num: i64) -> Result<Vec<RaceRow>> {
        let sql = format!(
            "SELECT patientrace.CdcrecCode,COALESCE(cdcrec.Description,'') Description,
				(CASE WHEN cdcrec.HeirarchicalCode LIKE 'E%' THEN 1 ELSE 0 END) IsEthnicity,
				COALESCE(cdcrec.HeirarchicalCode,'') HeirarchicalCode
				FROM patientrace
				LEFT JOIN cdcrec ON cdcrec.CdcrecCode=patientrace.CdcrecCode
				WHERE PatNum={pat_num}"
        );
        let rows = self.db.rows_text(&sql)?;
        Ok(rows
            .iter()
            .map(|r| {
                let code = r[0].as_str().to_string();
                match code.as_str() {
                    DECLINE_RACE => RaceRow { code, description: "DECLINED TO SPECIFY".into(), is_ethnicity: false, heirarchical: String::new() },
                    DECLINE_ETHNICITY => RaceRow { code, description: "DECLINED TO SPECIFY".into(), is_ethnicity: true, heirarchical: String::new() },
                    MULTI_RACE => RaceRow { code, description: "MULTIRACIAL".into(), is_ethnicity: false, heirarchical: String::new() },
                    _ => RaceRow { code, description: r[1].as_str().to_string(), is_ethnicity: r[2].as_str() == "1", heirarchical: r[3].as_str().to_string() },
                }
            })
            .collect())
    }

    /// PatientRaces.Reconcile: rows no longer picked deleted, duplicates of the ones kept deleted, new ones inserted.
    pub(crate) fn patient_races_reconcile(&mut self, pat_num: i64, races: &[RaceRow]) -> Result<()> {
        if races.is_empty() {
            self.db.execute("DELETE FROM patientrace WHERE PatNum = ?", (pat_num,))?;
            return Ok(());
        }
        let db: Vec<PatientRace> = self.db.select("WHERE PatNum = ?", (pat_num,))?;
        for r in &db {
            if !races.iter().any(|x| x.code == r.cdcrec_code) {
                self.db.execute("DELETE FROM patientrace WHERE PatientRaceNum = ?", (r.patient_race_num,))?;
            }
        }
        for i in 0..db.len() {
            if !races.iter().any(|x| x.code == db[i].cdcrec_code) {
                continue;
            }
            for j in i + 1..db.len() {
                if db[i].cdcrec_code == db[j].cdcrec_code {
                    self.db.execute("DELETE FROM patientrace WHERE PatientRaceNum = ?", (db[j].patient_race_num,))?;
                }
            }
        }
        for r in races {
            if !db.iter().any(|x| x.cdcrec_code == r.code) {
                // A race picked in the window has Race NotSet (-1), as 24.3's new PatientRace() does.
                self.db.insert(&mut PatientRace { pat_num, race: PatRace(-1), cdcrec_code: r.code.clone(), ..Default::default() })?;
            }
        }
        Ok(())
    }

    /// FrmPatientRaceEthnicity's load (FillRaceData) with the races the edit window holds.
    pub fn race_window_open(&mut self, races: &[RaceRow]) -> Result<RaceWindow> {
        let all: Vec<Cdcrec> = self.db.select("", ())?;
        let mut race_all: Vec<Cdcrec> = all.iter().filter(|c| c.heirarchical_code.starts_with('R') && c.heirarchical_code != "R").cloned().collect();
        race_all.sort_by(|a, b| a.heirarchical_code.cmp(&b.heirarchical_code));
        let mut eth_all: Vec<Cdcrec> = all.iter().filter(|c| c.heirarchical_code.starts_with('E') && c.heirarchical_code != "E").cloned().collect();
        eth_all.sort_by(|a, b| a.heirarchical_code.cmp(&b.heirarchical_code));
        race_all.push(Cdcrec { description: "DECLINED TO SPECIFY".into(), cdcrec_code: DECLINE_RACE.into(), ..Default::default() });
        eth_all.push(Cdcrec { description: "DECLINED TO SPECIFY".into(), cdcrec_code: DECLINE_ETHNICITY.into(), ..Default::default() });
        let mut race_pat = vec![];
        let mut eth_pat = vec![];
        for r in races {
            if let Some(c) = race_all.iter().find(|c| c.cdcrec_code == r.code) {
                race_pat.push(c.clone());
            }
            if let Some(c) = eth_all.iter().find(|c| c.cdcrec_code == r.code) {
                eth_pat.push(c.clone());
            }
            if r.code == MULTI_RACE {
                race_pat.push(Cdcrec { description: "MULTIRACIAL".into(), cdcrec_code: MULTI_RACE.into(), ..Default::default() });
            }
        }
        let need_codes = !(race_all.len() > 1 && eth_all.len() > 1);
        Ok(RaceWindow { race_all, eth_all, race_pat, eth_pat, need_codes })
    }
}

/// butLeft (or a double-click on a tree node): the selected race and ethnicity nodes added to the grids.
pub fn race_window_add(w: &mut RaceWindow, race: Option<usize>, eth: Option<usize>) {
    if let Some(c) = race.and_then(|i| w.race_all.get(i)) {
        if !w.race_pat.iter().any(|x| x.cdcrec_code == c.cdcrec_code) {
            w.race_pat.push(c.clone());
        }
    }
    if let Some(c) = eth.and_then(|i| w.eth_all.get(i)) {
        if !w.eth_pat.iter().any(|x| x.cdcrec_code == c.cdcrec_code) {
            w.eth_pat.push(c.clone());
        }
    }
}

/// butRight: the selected grid rows removed (every row with the same code).
pub fn race_window_remove(w: &mut RaceWindow, race_rows: &[usize], eth_rows: &[usize]) {
    let codes: Vec<String> = race_rows.iter().filter_map(|&i| w.race_pat.get(i)).map(|c| c.cdcrec_code.clone()).collect();
    w.race_pat.retain(|c| !codes.contains(&c.cdcrec_code));
    let codes: Vec<String> = eth_rows.iter().filter_map(|&i| w.eth_pat.get(i)).map(|c| c.cdcrec_code.clone()).collect();
    w.eth_pat.retain(|c| !codes.contains(&c.cdcrec_code));
}

/// butSave with its three checks, then GetPatientRaces: the races and the ethnicities in one list.
pub fn race_window_save(w: &RaceWindow) -> Result<Vec<RaceRow>> {
    if w.race_pat.len() > 1 && w.race_pat.iter().any(|c| c.cdcrec_code == DECLINE_RACE) {
        return fail("Cannot select 'DECLINED TO SPECIFY' and any other race.");
    }
    if w.eth_pat.len() > 1 && w.eth_pat.iter().any(|c| c.cdcrec_code == DECLINE_ETHNICITY) {
        return fail("Cannot select 'DECLINED TO SPECIFY' and any other ethnicity.");
    }
    if w.eth_pat.len() > 1 && w.eth_pat.iter().any(|c| c.cdcrec_code == "2186-5") {
        return fail("Cannot select 'NOT HISPANIC OR LATINO' and a Hispanic or Latino ethnicity.");
    }
    let mut out: Vec<RaceRow> = vec![];
    // Union: a cdcrec in both lists (by row) once.
    for c in w.race_pat.iter().chain(w.eth_pat.iter()) {
        let row = RaceRow {
            code: c.cdcrec_code.clone(),
            description: c.description.clone(),
            is_ethnicity: c.heirarchical_code.starts_with('E') || c.cdcrec_code == DECLINE_ETHNICITY,
            heirarchical: c.heirarchical_code.clone(),
        };
        if !out.iter().any(|x| x.code == row.code && x.heirarchical == row.heirarchical && x.description == row.description) {
            out.push(row);
        }
    }
    Ok(out)
}

impl Session {
    /// The race box and the ethnicity box after the window's Save.
    pub fn patient_edit_set_races(&mut self, e: &mut PatientEdit, races: Vec<RaceRow>) {
        e.races = races;
    }

    /// The SOGI combos into the EHR row (FillFromUI): the SNOMED code of the picked item, and its note only for the
    /// "additional" items. Nothing changes while no item is picked.
    pub(crate) fn patient_edit_fill_sogi(&mut self, e: &mut PatientEdit) {
        if let Some(i) = e.sex_orientation {
            e.ehr.sexual_orientation = SEX_ORIENTATIONS[i].1.into();
            e.ehr.sexual_orientation_note = if i == SEX_ORIENTATION_OTHER { e.sex_orientation_note.clone() } else { String::new() };
        }
        if let Some(i) = e.gender_identity {
            e.ehr.gender_identity = GENDER_IDS[i].1.into();
            e.ehr.gender_identity_note = if i == GENDER_ID_OTHER { e.gender_identity_note.clone() } else { String::new() };
        }
    }

    /// The responsible party's "..." (FrmFamilyMemberSelect): the picked family member, the name shown.
    pub fn patient_edit_pick_resp_party(&mut self, e: &mut PatientEdit, pat_num: i64) -> Result<()> {
        e.pat.respons_party = pat_num;
        e.resp_party_name = if pat_num == e.pat.pat_num {
            crate::format::name_lf(&e.pat.l_name, &e.pat.f_name, &e.pat.preferred, &e.pat.middle_i)
        } else {
            self.db.select_one::<Patient>(pat_num)?.map(|r| crate::format::name_lf(&r.l_name, &r.f_name, &r.preferred, &r.middle_i)).unwrap_or_default()
        };
        Ok(())
    }

    /// The responsible party's Clear.
    pub fn patient_edit_clear_resp_party(&mut self, e: &mut PatientEdit) {
        e.pat.respons_party = 0;
        e.resp_party_name.clear();
    }

    /// The site's "..." (FrmSites in selection mode): the picked site and its description.
    pub fn patient_edit_pick_site(&mut self, e: &mut PatientEdit, site_num: i64) -> Result<()> {
        e.pat.site_num = site_num;
        e.site = self.site_description(site_num)?;
        Ok(())
    }

    /// Referred From after "Yes" to "Is the referral source an existing patient?" and a patient picked: the
    /// referral window on that patient's referral, or a new one for the patient (FrmReferralEdit).
    pub fn patient_edit_patient_referral(&mut self, pat_num: i64) -> Result<ReferralEdit> {
        self.referral_new(Some(pat_num))
    }

    /// After the referral window's Save on that path: the attachment and its entry (the rest of butReferredFrom).
    pub fn patient_edit_patient_referral_saved(&mut self, e: &mut PatientEdit, r: &ReferralEdit) -> Result<()> {
        self.patient_edit_attach_referral(e, r.cur.referral_num)
    }
}
