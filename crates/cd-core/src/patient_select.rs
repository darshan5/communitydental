//! The Select Patient window's grid: its columns come from the office's display fields (category PatientSelect), and
//! each cell is filled as Patients.GetPtDataTable and FrmPatientSelect.FillGrid fill it.
use crate::format::short_date;
use crate::report_lists::date_to_age;
use crate::setup_display::default_list;
use crate::{Result, Session};
use cd_model::*;
use chrono::Datelike;
use std::collections::{HashMap, HashSet};

/// One column: its heading (the description, else the internal name) and width.
#[derive(Clone, Debug, PartialEq)]
pub struct PatSelColumn {
    pub internal_name: String,
    pub heading: String,
    pub width: i32,
}

/// The columns and one row of cells per patient found, in the order given.
#[derive(Clone, Debug, Default)]
pub struct PatSelGrid {
    pub columns: Vec<PatSelColumn>,
    pub rows: Vec<Vec<String>>,
}

/// Patients.SSNFormatHelper, for the US culture: the last four always show; masked, the rest are x's; nine digits
/// get dashes.
pub fn ssn_format(ssn: &str, mask: bool) -> String {
    if ssn.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = ssn.chars().collect();
    if chars.len() <= 4 {
        return ssn.to_string();
    }
    let mut s: String = if mask { "x".repeat(chars.len() - 4) + &chars[chars.len() - 4..].iter().collect::<String>() } else { ssn.to_string() };
    if chars.len() == 9 && ssn.chars().all(|c| c.is_ascii_digit()) {
        let c: Vec<char> = s.chars().collect();
        s = format!("{}-{}-{}", c[..3].iter().collect::<String>(), c[3..5].iter().collect::<String>(), c[5..].iter().collect::<String>());
    }
    s
}

/// Patients.DOBFormatHelper: blank before 1880; masked, every digit becomes x.
pub fn dob_format(d: chrono::NaiveDate, mask: bool) -> String {
    let s = short_date(d);
    if mask {
        return s.chars().map(|c| if c.is_ascii_digit() { 'x' } else { c }).collect();
    }
    s
}

impl Session {
    /// DisplayFields.GetForCategory(PatientSelect): the saved columns, or 24.3's defaults.
    pub fn patient_select_columns(&mut self) -> Result<Vec<PatSelColumn>> {
        let rows = self.db.select::<DisplayField>("WHERE Category = ? ORDER BY ItemOrder", (DisplayFieldCategory::PatientSelect.0,))?;
        let fields = if rows.is_empty() {
            let ctx = self.display_fields_ctx()?;
            default_list(DisplayFieldCategory::PatientSelect, &ctx)
        } else {
            rows
        };
        Ok(fields
            .into_iter()
            .map(|f| PatSelColumn {
                heading: if f.description.is_empty() { f.internal_name.clone() } else { f.description.clone() },
                internal_name: f.internal_name,
                width: f.column_width as i32,
            })
            .collect())
    }

    /// The grid for the patients found: one cell per column, as 24.3 fills it. Next and last visits are looked up only
    /// when one of those columns shows (24.3's limited search), the specialty only when its column shows.
    pub fn patient_select_grid(&mut self, found: &[Patient]) -> Result<PatSelGrid> {
        let columns = self.patient_select_columns()?;
        self.patient_select_fill(columns, found)
    }

    /// Fills the given columns for the patients found.
    pub fn patient_select_fill(&mut self, columns: Vec<PatSelColumn>, found: &[Patient]) -> Result<PatSelGrid> {
        let has = |n: &str| columns.iter().any(|c| c.internal_name == n);
        let (has_specialty, has_visits) = (has("Specialty"), has("NextVisit") || has("LastVisit"));
        // DisplayFields.IsInUse(PatientSelect, "DischargeDate"): the office's list decides, whatever columns were asked for
        // (in the window they are the same list).
        let has_discharge = self.patient_select_columns()?.iter().any(|c| c.internal_name == "DischargeDate");
        let nums: Vec<String> = found.iter().map(|p| p.pat_num.to_string()).collect();
        let list = if nums.is_empty() { "0".to_string() } else { nums.join(",") };
        let ssn_masked = self.db.pref("PatientSSNMasked")?.as_deref() == Some("1");
        let dob_masked = self.db.pref("PatientDOBMasked")?.as_deref() == Some("1") || !self.has_permission(EnumPermType::PatientDOBView)?;
        let billing: HashMap<i64, String> =
            self.db.select::<Def>("WHERE Category = ?", (DefCat::BillingTypes.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let provs: HashMap<i64, String> = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let clinics: HashMap<i64, String> = self.db.select::<Clinic>("", ())?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect();
        let sites: HashMap<i64, String> = self.db.select::<Site>("", ())?.into_iter().map(|s| (s.site_num, s.description)).collect();
        let mut specialty: HashMap<i64, String> = HashMap::new();
        if has_specialty && !found.is_empty() {
            // GetPtDataTable's sub-select, one patient at a time as the query does it (first link found, no order).
            for p in found {
                let r = self.db.rows(
                    "SELECT definition.ItemName FROM definition INNER JOIN deflink ON definition.DefNum=deflink.DefNum \
                     WHERE deflink.LinkType=? AND deflink.FKey=? AND definition.Category=? LIMIT 1",
                    (DefLinkType::Patient.0, p.pat_num, DefCat::ClinicSpecialty.0),
                )?;
                if let Some(row) = r.first() {
                    specialty.insert(p.pat_num, row[0].as_str().to_string());
                }
            }
        }
        let mut visits: HashMap<i64, (String, String)> = HashMap::new();
        if has_visits && !found.is_empty() {
            let sql = format!(
                "SELECT PatNum, COALESCE(MIN(CASE WHEN AptStatus={s} AND AptDateTime>=NOW() THEN AptDateTime END),'0001-01-01 00:00:00') NextVisit, \
                 COALESCE(MAX(CASE WHEN AptStatus={c} AND AptDateTime<=NOW() THEN AptDateTime END),'0001-01-01 00:00:00') LastVisit \
                 FROM appointment WHERE AptStatus IN({s},{c}) AND PatNum IN ({list}) GROUP BY PatNum",
                s = ApptStatus::Scheduled.0,
                c = ApptStatus::Complete.0
            );
            for r in self.db.rows(&sql, ())? {
                // COALESCE of a date and a text literal comes back as text (SIn.DateT reads either).
                let d = |v: &cd_model::table::Val| {
                    let t = match v {
                        cd_model::table::Val::Str(x) => chrono::NaiveDateTime::parse_from_str(x, "%Y-%m-%d %H:%M:%S").unwrap_or(cd_model::table::MIN_DATETIME),
                        other => other.as_date_time(),
                    };
                    short_date(t.date())
                };
                visits.insert(r[0].as_i64(), (d(&r[1]), d(&r[2])));
            }
        }
        let mut discharge: HashMap<i64, String> = HashMap::new();
        if has_discharge && !found.is_empty() {
            for e in self.db.select::<EhrPatient>(&format!("WHERE PatNum IN ({list})"), ())? {
                discharge.insert(e.pat_num, short_date(e.discharge_date.date()));
            }
        }
        let today = chrono::Local::now().date_naive();
        let name = |m: &HashMap<i64, String>, n: i64| m.get(&n).cloned().unwrap_or_default();
        let mut seen = HashSet::new();
        let mut rows = vec![];
        for p in found {
            // GROUP BY PatNum: a patient shows once.
            if !seen.insert(p.pat_num) {
                continue;
            }
            let has_birth = p.birthdate.year() > 1880;
            let row = columns
                .iter()
                .map(|c| match c.internal_name.as_str() {
                    "LastName" => p.l_name.clone(),
                    "First Name" => p.f_name.clone(),
                    "MI" => p.middle_i.clone(),
                    "Pref Name" => p.preferred.clone(),
                    "Age" => if has_birth { date_to_age(p.birthdate, today).to_string() } else { String::new() },
                    "SSN" => ssn_format(&p.ssn, ssn_masked),
                    "Hm Phone" => p.hm_phone.clone(),
                    "Wk Phone" => p.wk_phone.clone(),
                    "PatNum" => p.pat_num.to_string(),
                    "ChartNum" => p.chart_number.clone(),
                    "Address" => p.address.clone(),
                    "Status" => p.pat_status.name().to_string(),
                    "Bill Type" => if p.billing_type == 0 { String::new() } else { name(&billing, p.billing_type) },
                    "City" => p.city.clone(),
                    "State" => p.state.clone(),
                    "Pri Prov" => name(&provs, p.pri_prov),
                    "Clinic" => name(&clinics, p.clinic_num),
                    "Birthdate" => dob_format(p.birthdate, dob_masked),
                    "Site" => name(&sites, p.site_num),
                    "Email" => p.email.clone(),
                    "Country" => p.country.clone(),
                    "Wireless Ph" => p.wireless_phone.clone(),
                    "Sec Prov" => name(&provs, p.sec_prov),
                    "LastVisit" => visits.get(&p.pat_num).map(|v| v.1.clone()).unwrap_or_default(),
                    "NextVisit" => visits.get(&p.pat_num).map(|v| v.0.clone()).unwrap_or_default(),
                    "Specialty" => name(&specialty, p.pat_num),
                    "Ward" => p.ward.clone(),
                    "AdmitDate" => short_date(p.admit_date),
                    "DischargeDate" => name(&discharge, p.pat_num),
                    // RegKey, OtherPhone (the vendor's own office) and Invoice Number are filled only by searches this
                    // window does not offer; the cell is blank, as 24.3's is without them.
                    "RegKey" | "OtherPhone" | "Invoice Number" => String::new(),
                    _ => String::new(),
                })
                .collect();
            rows.push(row);
        }
        Ok(PatSelGrid { columns, rows })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn ssn_and_birthdate_as_24_3_formats_them() {
        assert_eq!(ssn_format("123456789", false), "123-45-6789");
        assert_eq!(ssn_format("123456789", true), "xxx-xx-6789");
        assert_eq!(ssn_format("12345678", true), "xxxx5678");
        assert_eq!(ssn_format("1234", true), "1234");
        assert_eq!(ssn_format("12-345-6789", false), "12-345-6789");
        assert_eq!(ssn_format("", true), "");
        let d = NaiveDate::from_ymd_opt(1980, 3, 7).unwrap();
        assert_eq!(dob_format(d, false), "3/7/1980");
        assert_eq!(dob_format(d, true), "x/x/xxxx");
        assert_eq!(dob_format(NaiveDate::from_ymd_opt(1, 1, 1).unwrap(), true), "");
    }
}
