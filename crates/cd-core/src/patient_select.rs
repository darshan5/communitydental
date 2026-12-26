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
        self.patient_select_fill_with(columns, found, &HashMap::new(), true)
    }

    /// The grid for a search's result: the invoice numbers it found, and next and last visits only for a limited
    /// search (Get All leaves them blank, as GetPtDataTable does).
    pub fn patient_select_grid_found(&mut self, found: &PatFound, do_limit: bool) -> Result<PatSelGrid> {
        let columns = self.patient_select_columns()?;
        self.patient_select_fill_with(columns, &found.patients, &found.invoice, do_limit)
    }

    /// The given columns for a search's result (for comparisons with 24.3).
    pub fn patient_select_fill_cols(&mut self, columns: Vec<PatSelColumn>, found: &PatFound, do_limit: bool) -> Result<PatSelGrid> {
        self.patient_select_fill_with(columns, &found.patients, &found.invoice, do_limit)
    }

    fn patient_select_fill_with(&mut self, columns: Vec<PatSelColumn>, found: &[Patient], invoice: &HashMap<i64, String>, do_limit: bool) -> Result<PatSelGrid> {
        let has = |n: &str| columns.iter().any(|c| c.internal_name == n);
        let (has_specialty, has_visits) = (has("Specialty"), (has("NextVisit") || has("LastVisit")) && do_limit);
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
                    // RegKey and OtherPhone are filled only for the vendor's own office (DistributorKey).
                    "Invoice Number" => name(invoice, p.pat_num),
                    "RegKey" | "OtherPhone" => String::new(),
                    _ => String::new(),
                })
                .collect();
            rows.push(row);
        }
        Ok(PatSelGrid { columns, rows })
    }
}

/// What FrmPatientSelect searches with (PtTableSearchParams), as the boxes hold it: the text as typed; the
/// constructor's escaping and phone formatting are applied when the query is made.
#[derive(Clone, Debug, PartialEq)]
pub struct PatSearch {
    pub do_limit: bool,
    pub l_name: String,
    pub f_name: String,
    pub phone: String,
    pub address: String,
    pub hide_inactive: bool,
    pub city: String,
    pub state: String,
    pub ssn: String,
    pub pat_num: String,
    pub chart_number: String,
    pub billing_type: i64,
    pub guar_only: bool,
    pub show_archived: bool,
    /// The birthdate box's text (PIn.Date: anything that is not a date searches no birthdate).
    pub birthdate: String,
    pub site_num: i64,
    pub subscriber_id: String,
    pub email: String,
    pub country: String,
    pub reg_key: String,
    pub clinic_nums: String,
    pub invoice_number: String,
    pub initial_pat_num: i64,
    pub show_merged: bool,
    pub has_specialty: bool,
    pub has_next_last_visit: bool,
    pub page_num: i32,
}

impl Default for PatSearch {
    fn default() -> Self {
        PatSearch {
            do_limit: true,
            l_name: String::new(),
            f_name: String::new(),
            phone: String::new(),
            address: String::new(),
            hide_inactive: true,
            city: String::new(),
            state: String::new(),
            ssn: String::new(),
            pat_num: String::new(),
            chart_number: String::new(),
            billing_type: 0,
            guar_only: false,
            show_archived: false,
            birthdate: String::new(),
            site_num: 0,
            subscriber_id: String::new(),
            email: String::new(),
            country: String::new(),
            reg_key: String::new(),
            clinic_nums: String::new(),
            invoice_number: String::new(),
            initial_pat_num: 0,
            show_merged: true,
            has_specialty: false,
            has_next_last_visit: false,
            page_num: 1,
        }
    }
}

/// The patients found, in 24.3's order, with each one's invoice (statement) number when that box was used.
#[derive(Clone, Debug, Default)]
pub struct PatFound {
    pub patients: Vec<Patient>,
    pub invoice: HashMap<i64, String>,
}

/// SOut.String for MySQL: symbols and emoji become the replacement character, then quotes, backslashes and line
/// breaks are escaped.
pub fn sout(s: &str) -> String {
    let scrubbed: String = if s.trim().is_empty() {
        s.to_string()
    } else {
        s.chars()
            .map(|c| {
                let u = c as u32;
                if (0x2600..=0x27FF).contains(&u) || (0x1F000..=0x1F7FF).contains(&u) || (0x1F910..=0x1F9C0).contains(&u) {
                    '\u{FFFD}'
                } else {
                    c
                }
            })
            .collect()
    };
    let mut out = String::new();
    for c in scrubbed.chars() {
        match c {
            '\'' => out += "\\'",
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\r' => out += "\\r",
            '\n' => out += "\\n",
            '\t' => out += "\\t",
            _ => out.push(c),
        }
    }
    out
}

/// PIn.Date for the en-US culture: the date forms DateTime.Parse accepts there (month first; a two-digit year is
/// 1930-2029), else none.
pub fn pin_date(text: &str) -> Option<chrono::NaiveDate> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let year = |y: &str| -> Option<i32> {
        let n: i32 = y.parse().ok()?;
        match y.len() {
            1 | 2 => Some(if n < 30 { 2000 + n } else { 1900 + n }),
            3 | 4 => Some(n),
            _ => None,
        }
    };
    let parts: Vec<&str> = t.split(['/', '-', '.']).collect();
    if parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) {
        let n = |p: &str| p.parse::<u32>().ok();
        return match parts.len() {
            // Year first only with four digits (ISO); else month, day, year.
            3 if parts[0].len() == 4 => chrono::NaiveDate::from_ymd_opt(parts[0].parse().ok()?, n(parts[1])?, n(parts[2])?),
            3 => chrono::NaiveDate::from_ymd_opt(year(parts[2])?, n(parts[0])?, n(parts[1])?),
            2 => chrono::NaiveDate::from_ymd_opt(chrono::Local::now().year(), n(parts[0])?, n(parts[1])?),
            _ => None,
        };
    }
    for f in ["%B %d, %Y", "%b %d, %Y", "%B %d %Y", "%b %d %Y", "%d %B %Y", "%d %b %Y"] {
        if let Ok(d) = chrono::NaiveDate::parse_from_str(t, f) {
            return Some(d);
        }
    }
    None
}

/// DbHelper.LongBetween: the number itself or any longer number starting with it; text that is not a number
/// matches nothing.
fn long_between(col: &str, val: &str) -> String {
    let n: i64 = val.parse().unwrap_or(0);
    if n > 0 {
        let mut r = format!("AND ({col}={n} ");
        let max_len = i64::MAX.to_string().len();
        for i in val.len() + 1..=max_len {
            let start = format!("{val:0<i$}");
            let end = format!("{val:9<i$}");
            if end.parse::<i64>().is_err() {
                break;
            }
            r += &format!("OR {col} BETWEEN {start} AND {end} ");
        }
        r + ")"
    } else if !val.is_empty() {
        "AND FALSE ".into()
    } else {
        String::new()
    }
}

/// The preferences the query reads.
struct QueryPrefs {
    phonenum_table: bool,
    exact_phone: bool,
    exact_digits: usize,
    distributor: bool,
    fname_preferred: bool,
    omh_ny: bool,
}

impl Session {
    fn ps_pref(&mut self, name: &str) -> Result<bool> {
        Ok(self.db.pref(name)?.as_deref() == Some("1"))
    }

    /// Patients.GetPtDataTable's query, as 24.3 writes it (MySQL), for the search given.
    fn patient_search_sql(&mut self, s: &PatSearch, q: &QueryPrefs) -> (String, String, String) {
        // The constructor: SOut.String on each text, the phone formatted first, the registration key letters and digits only.
        let l_name = sout(&s.l_name);
        let f_name = sout(&s.f_name);
        let phone = sout(&crate::setup_ins::phone_auto_format(&s.phone));
        let address = sout(&s.address);
        let city = sout(&s.city);
        let state = sout(&s.state);
        let ssn = sout(&s.ssn);
        let pat_num_str = sout(&s.pat_num);
        let chart = sout(&s.chart_number);
        let sub_id = sout(&s.subscriber_id);
        let email = sout(&s.email);
        let country = sout(&s.country);
        let reg_key = sout(&s.reg_key.chars().filter(|c| c.is_alphanumeric()).collect::<String>());
        let clinic_nums = sout(&s.clinic_nums);
        let invoice = sout(&s.invoice_number);
        let birth = pin_date(&s.birthdate);
        let birth_ok = birth.is_some_and(|d| (1880..=2100).contains(&d.year()));
        // GetExactMatchSnippet.
        let mut clauses: Vec<String> = vec![];
        let mut add = |cond: bool, c: String| {
            if cond {
                clauses.push(c)
            }
        };
        add(!l_name.is_empty(), format!("(patient.LName='{l_name}')"));
        add(!f_name.is_empty(), format!("(patient.FName='{f_name}')"));
        add(
            !phone.is_empty(),
            format!(
                "(patient.WirelessPhone='{phone}' OR patient.HmPhone='{phone}' OR patient.WkPhone='{phone}'{})",
                if q.distributor { format!(" OR phonenumber.PhoneNumberVal='{phone}'") } else { String::new() }
            ),
        );
        add(!address.is_empty(), format!("(patient.Address='{address}')"));
        add(!city.is_empty(), format!("(patient.City='{city}')"));
        add(!state.is_empty(), format!("(patient.State='{state}')"));
        add(!ssn.is_empty(), format!("(patient.Ssn='{ssn}')"));
        add(!pat_num_str.is_empty(), format!("(patient.PatNum='{pat_num_str}')"));
        add(!chart.is_empty(), format!("(patient.ChartNumber='{chart}')"));
        add(!sub_id.is_empty(), format!("(inssub.SubscriberId='{sub_id}')"));
        add(!email.is_empty(), format!("(patient.Email='{email}')"));
        add(!country.is_empty(), format!("(patient.Country='{country}')"));
        add(!reg_key.is_empty() && q.distributor, format!("(registrationkey.RegKey='{reg_key}')"));
        add(birth.is_some_and(|d| d.year() >= 1880), format!("(patient.Birthdate='{}')", birth.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()));
        add(!invoice.is_empty(), format!("(statement.StatementNum='{invoice}')"));
        let exact = if clauses.is_empty() { "'0'".to_string() } else { format!("({})", clauses.join(" AND ")) };
        // The phone pattern: digits with anything but digits between them, and an optional leading 1 once there are four.
        let digits: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
        let mut regexp = String::new();
        for (i, d) in digits.chars().enumerate() {
            if i != 0 {
                regexp += "[^0-9]*";
            }
            if i == 3 {
                if digits.starts_with('1') {
                    regexp = format!("1?{}", &regexp[1..]);
                } else {
                    regexp = format!("1?[^0-9]*{regexp}");
                }
            }
            regexp.push(d);
        }
        let regexp = sout(&regexp);
        let str_address: String = address.chars().map(|c| if "\u{b0}-.,:;_\"'/\\)(#&".contains(c) || c.is_whitespace() { '%' } else { c }).collect();
        let trimmed = digits.trim_start_matches(['0', '1']).to_string();
        let use_table = q.phonenum_table && !trimmed.is_empty();
        let like_query = format!("\n\t\t\t\t\tAND phonenumber.PhoneNumberDigits LIKE '{}%'", sout(&trimmed));
        let phone_search = if use_table {
            if q.exact_phone && trimmed.len() == q.exact_digits {
                format!("\n\t\t\t\t\tAND phonenumber.PhoneNumberDigits = '{}'", sout(&trimmed))
            } else {
                like_query.clone()
            }
        } else {
            String::new()
        };
        let pct = if s.do_limit { "" } else { "%" };
        let mut c = format!(
            "SELECT DISTINCT patient.PatNum,patient.LName,patient.FName,patient.MiddleI,patient.Preferred,patient.Birthdate,patient.SSN,\n\
             \t\t\t\tpatient.HmPhone,patient.WkPhone,patient.Address,patient.Address2,patient.PatStatus,patient.BillingType,patient.ChartNumber,patient.City,patient.State,patient.Zip,\n\
             \t\t\t\tpatient.PriProv,patient.SiteNum,patient.Email,patient.Country,patient.ClinicNum,patient.SecProv,patient.WirelessPhone,patient.TxtMsgOk,patient.DateFirstVisit,patient.MedUrgNote,patient.CreditType,patient.Ward,patient.AdmitDate,\n\
             \t\t\t\t{exact} isExactMatch,"
        );
        c += &if s.has_specialty {
            format!(
                "\n\t\t\t\t(\n\t\t\t\t\tSELECT definition.ItemName FROM definition\n\t\t\t\t\tINNER JOIN deflink ON definition.DefNum=deflink.DefNum\n\t\t\t\t\tWHERE deflink.LinkType={}\n\t\t\t\t\tAND deflink.FKey=patient.PatNum\n\t\t\t\t\tAND definition.Category={}\n\t\t\t\t\tLIMIT 1\n\t\t\t\t)",
                DefLinkType::Patient.0,
                DefCat::ClinicSpecialty.0
            )
        } else {
            "''".into()
        };
        c += " Specialty,";
        if q.distributor {
            c += if phone.is_empty() { "'' OtherPhone, " } else { "GROUP_CONCAT(DISTINCT phonenumber.PhoneNumberVal) AS OtherPhone," };
            c += if reg_key.is_empty() { "'' RegKey, " } else { "registrationkey.RegKey," };
        }
        c += if invoice.is_empty() { "'' " } else { "statement." };
        c += "StatementNum\n\t\t\t\tFROM patient";
        if use_table {
            c += "\n\t\t\t\tINNER JOIN phonenumber ON phonenumber.PatNum=patient.PatNum";
        }
        if q.distributor && !phone.is_empty() && !use_table {
            c += &format!("\n\t\t\t\tLEFT JOIN phonenumber ON phonenumber.PatNum=patient.PatNum\n\t\t\t\t\tAND phonenumber.PhoneType={}\n\t\t\t\t", PhoneType::Other.0);
            if !regexp.is_empty() {
                c += &format!("\n\t\t\t\t\tAND phonenumber.PhoneNumberVal REGEXP '{regexp}'");
            }
        }
        if q.distributor && !reg_key.is_empty() {
            c += "\n\t\t\t\tLEFT JOIN registrationkey ON patient.PatNum=registrationkey.PatNum";
        }
        if !sub_id.is_empty() {
            c += "\n\t\t\t\tLEFT JOIN patplan ON patplan.PatNum=patient.PatNum\n\t\t\t\tLEFT JOIN inssub ON patplan.InsSubNum=inssub.InsSubNum";
        }
        if !invoice.is_empty() {
            c += "\n\t\t\t\tLEFT JOIN statement ON statement.PatNum=patient.PatNum AND statement.IsInvoice";
        }
        c += &format!("\n\t\t\t\tWHERE patient.PatStatus NOT IN({}", PatientStatus::Deleted.0);
        if s.hide_inactive {
            c += &format!(",{}", PatientStatus::Inactive.0);
        }
        if !s.show_archived {
            c += &format!(",{},{}", PatientStatus::Archived.0, PatientStatus::Deceased.0);
        }
        c += ")";
        if !s.show_merged {
            c += &format!(
                "\n\t\t\t\tAND patient.PatNum NOT IN (\n\t\t\t\t\tSELECT DISTINCT pl1.PatNumFrom \n\t\t\t\t\tFROM patientlink pl1\n\t\t\t\t\tLEFT JOIN patientlink pl2 ON pl2.PatNumTo=pl1.PatNumFrom\n\t\t\t\t\t\tAND\tpl2.DateTimeLink > pl1.DateTimeLink\n\t\t\t\t\t\tAND pl2.LinkType={m}\n\t\t\t\t\tWHERE pl2.PatNumTo IS NULL\n\t\t\t\t\tAND pl1.LinkType={m}\n\t\t\t\t) ",
                m = PatientLinkType::Merge.0
            );
        }
        if !l_name.is_empty() {
            c += &format!("\n\t\t\t\tAND (\n\t\t\t\t\tpatient.LName LIKE '{pct}{l_name}%'");
            if q.distributor {
                c += &format!("\n\t\t\t\t\tOR patient.Preferred LIKE '{pct}{l_name}%'");
            }
            c += "\n\t\t\t\t) ";
        }
        if !f_name.is_empty() {
            c += &format!("\n\t\t\t\tAND (\n\t\t\t\t\tpatient.FName LIKE '{f_name}%'");
            if q.distributor || q.fname_preferred {
                c += &format!("\n\t\t\t\t\tOR patient.Preferred LIKE '{f_name}%'");
            }
            c += "\n\t\t\t\t) ";
        }
        if !regexp.is_empty() && !use_table {
            c += &format!(
                "\n\t\t\t\tAND (\n\t\t\t\t\tpatient.HmPhone REGEXP '{regexp}'\n\t\t\t\t\tOR patient.WkPhone REGEXP '{regexp}'\n\t\t\t\t\tOR patient.WirelessPhone REGEXP '{regexp}'"
            );
            if q.distributor {
                c += &format!("\n\t\t\t\t\tOR phonenumber.PhoneNumberVal REGEXP '{regexp}'");
            }
            c += "\n\t\t\t\t) ";
        }
        c += &phone_search;
        if !str_address.is_empty() {
            // PrefC.IsODHQ (the vendor's own office) also searches Address2; never here.
            c += &format!("\n\t\t\t\tAND (\n\t\t\t\t\tpatient.Address LIKE '%{str_address}%'\n\t\t\t\t)");
        }
        if !city.is_empty() {
            c += &format!("\n\t\t\t\tAND patient.City LIKE '{city}%'");
        }
        if !state.is_empty() {
            c += &format!("\n\t\t\t\tAND patient.State LIKE '{state}%'");
        }
        if !ssn.is_empty() {
            c += &format!("\n\t\t\t\tAND patient.SSN LIKE '{ssn}%'");
        }
        if !chart.is_empty() {
            c += &format!("\n\t\t\t\tAND patient.ChartNumber LIKE '{chart}%'");
        }
        if !email.is_empty() {
            c += &format!("\n\t\t\t\tAND patient.Email LIKE '%{email}%'");
        }
        if !country.is_empty() {
            c += &format!("\n\t\t\t\tAND patient.Country LIKE '%{country}%'");
        }
        if !reg_key.is_empty() {
            c += &format!("\n\t\t\t\tAND registrationkey.RegKey LIKE '%{reg_key}%'");
        }
        if s.billing_type != 0 {
            c += &format!("\n\t\t\t\tAND patient.BillingType={}", s.billing_type);
        }
        if s.guar_only {
            c += "\n\t\t\t\tAND patient.PatNum=patient.Guarantor";
        }
        if s.site_num != 0 {
            c += &format!("\n\t\t\t\tAND patient.SiteNum={}", s.site_num);
        }
        if !sub_id.is_empty() {
            c += &format!("\n\t\t\t\tAND inssub.SubscriberId LIKE '{sub_id}%'");
        }
        if birth_ok {
            c += &format!("\n\t\t\t\tAND patient.Birthdate='{}'", birth.unwrap().format("%Y-%m-%d"));
        }
        if !clinic_nums.is_empty() {
            c += &format!(
                "\n\t\t\t\tAND (\n\t\t\t\t\tpatient.ClinicNum IN (0,{clinic_nums})\n\t\t\t\t\tOR EXISTS (\n\t\t\t\t\t\tSELECT 1 FROM appointment\n\t\t\t\t\t\tWHERE ClinicNum IN ({clinic_nums})\n\t\t\t\t\t\tAND patient.PatNum=appointment.PatNum\n\t\t\t\t\t)\n\t\t\t\t)"
            );
        }
        c += &format!("\n\t\t\t\t{}", long_between("patient.PatNum", &pat_num_str));
        c += &format!("\n\t\t\t\t{}", long_between("statement.StatementNum", &invoice));
        c += "GROUP BY patient.PatNum";
        if !use_table {
            let first = if s.initial_pat_num == 0 || !s.do_limit { String::new() } else { format!("patient.PatNum={} DESC,", s.initial_pat_num) };
            c += &format!("\n\t\t\t\tORDER BY {first}isExactMatch DESC,patient.LName,patient.FName");
            if s.do_limit {
                c += " LIMIT 40";
                if s.page_num > 1 {
                    c += &format!(" OFFSET {}", (s.page_num - 1) * 40);
                }
            }
        } else if s.do_limit {
            c += " LIMIT 41";
            if s.page_num > 1 {
                c += &format!(" OFFSET {}", (s.page_num - 1) * 41);
            }
        }
        (c, phone_search, like_query)
    }

    /// Patients.GetPtDataTable: the patients the search finds, in 24.3's order (40 a page when limited).
    pub fn patient_search(&mut self, s: &PatSearch) -> Result<PatFound> {
        let q = QueryPrefs {
            phonenum_table: self.ps_pref("PatientPhoneUsePhonenumberTable")?,
            exact_phone: self.ps_pref("EnterpriseExactMatchPhone")?,
            exact_digits: self.db.pref("EnterpriseExactMatchPhoneNumDigits")?.and_then(|v| v.parse().ok()).unwrap_or(0),
            distributor: self.ps_pref("DistributorKey")?,
            fname_preferred: self.ps_pref("PatientSelectUseFNameForPreferred")?,
            omh_ny: self.ps_pref("OmhNy")?,
        };
        let _ = q.omh_ny;
        let (mut sql, phone_search, like_query) = self.patient_search_sql(s, &q);
        let digits: String = crate::setup_ins::phone_auto_format(&s.phone).chars().filter(|c| c.is_ascii_digit()).collect();
        let trimmed = digits.trim_start_matches(['0', '1']).to_string();
        let use_table = q.phonenum_table && !trimmed.is_empty();
        let mut rows = self.db.rows_text(&sql)?;
        if use_table && q.exact_phone && trimmed.len() == q.exact_digits && rows.is_empty() {
            sql = sql.replace(&phone_search, &like_query);
            rows = self.db.rows_text(&sql)?;
        }
        // Columns: PatNum 0, LName 1, FName 2, ... isExactMatch 30; StatementNum last.
        let mut found: Vec<(i64, String, String, bool, String)> =
            rows.iter().map(|r| (r[0].as_i64(), r[1].as_str().to_string(), r[2].as_str().to_string(), r[30].as_str() == "1", r[r.len() - 1].as_str().to_string())).collect();
        if use_table {
            if (s.initial_pat_num > 0 && s.do_limit) || rows.len() < 41 {
                // LINQ's stable ordering with string comparisons (culture-aware in 24.3; ordinal here).
                found.sort_by(|a, b| {
                    (b.0 == s.initial_pat_num).cmp(&(a.0 == s.initial_pat_num)).then(b.3.cmp(&a.3)).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2))
                });
            } else if s.do_limit && found.len() > 40 {
                found.truncate(40);
            }
        }
        let list = if found.is_empty() { "0".to_string() } else { found.iter().map(|f| f.0.to_string()).collect::<Vec<_>>().join(",") };
        let mut by_num: HashMap<i64, Patient> = self.db.select::<Patient>(&format!("WHERE PatNum IN ({list})"), ())?.into_iter().map(|p| (p.pat_num, p)).collect();
        let mut out = PatFound::default();
        for f in &found {
            if let Some(p) = by_num.remove(&f.0) {
                out.patients.push(p);
                out.invoice.insert(f.0, f.4.clone());
            }
        }
        Ok(out)
    }
}

/// What FrmPatientSelect sets up on Load: which boxes show, the lists, the search-while-typing settings.
#[derive(Clone, Debug, Default)]
pub struct PatSelSetup {
    pub country_visible: bool,
    pub reg_key_visible: bool,
    pub refresh_enabled: bool,
    pub refresh_checked: bool,
    pub show_inactive: bool,
    pub get_all_visible: bool,
    pub site_visible: bool,
    pub sites: Vec<(i64, String)>,
    pub billing_types: Vec<(i64, String)>,
    pub clinics_enabled: bool,
    pub clinics: Vec<(i64, String, bool)>,
    pub can_add_visible: bool,
    /// PatientSelectSearchMinChars and PatientSelectSearchPauseMs (FilterControlsAndAction).
    pub min_chars: usize,
    pub pause_ms: u64,
    /// PatientSelectSearchWithEmptyParams is not No.
    pub search_empty: bool,
    pub ssn_masked: bool,
    pub dob_masked: bool,
}

impl Session {
    /// FrmPatientSelect_Load and FillSearchOption.
    pub fn patient_select_setup(&mut self) -> Result<PatSelSetup> {
        let allow_refresh = self.ps_pref("EnterpriseAllowRefreshWhileTyping")?;
        let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
        let mode = self.db.select::<ComputerPref>("WHERE ComputerName = ? LIMIT 1", (computer,))?.pop().map_or(SearchMode::Default, |c| c.pat_select_search_mode);
        let refresh_checked = match mode {
            SearchMode::Default => !self.ps_pref("PatientSelectUsesSearchButton")? && allow_refresh,
            SearchMode::RefreshWhileTyping => allow_refresh,
            _ => false,
        };
        let hide_public = self.ps_pref("EasyHidePublicHealth")?;
        let sites = if hide_public { vec![] } else { self.db.select::<Site>("ORDER BY Description", ())?.into_iter().map(|x| (x.site_num, x.description)).collect() };
        let billing_types = self
            .db
            .select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?
            .into_iter()
            .map(|d| (d.def_num, d.item_name))
            .collect();
        let clinics_enabled = crate::clinics::enabled(&mut self.db)?;
        let clinics = if clinics_enabled {
            // comboClinic's list: the user's clinics (hidden ones kept for Show Archived).
            let user = self.user.clone();
            crate::clinics::all_for_user(&mut self.db, &user)?.into_iter().map(|c| (c.clinic_num, c.abbr, c.is_hidden)).collect()
        } else {
            vec![]
        };
        // An HL7 interface that does not let this program add patients hides Add New Family.
        let hl7_blocks = self
            .db
            .rows("SELECT COUNT(*) FROM hl7def WHERE IsEnabled=1 AND InternalType<>'MedLabv2_3' AND ShowDemographics<>3", ())?
            .first()
            .is_some_and(|r| r[0].as_i64() > 0);
        let empty = self.db.pref("PatientSelectSearchWithEmptyParams")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        Ok(PatSelSetup {
            country_visible: self.ps_pref("DockPhonePanelShow")?,
            reg_key_visible: self.ps_pref("DistributorKey")?,
            refresh_enabled: allow_refresh,
            refresh_checked,
            show_inactive: self.ps_pref("PatientSelectShowInactive")?,
            get_all_visible: self.ps_pref("PatientSelectWindowShowGetAll")?,
            site_visible: !hide_public,
            sites,
            billing_types,
            clinics_enabled,
            clinics,
            can_add_visible: !hl7_blocks,
            min_chars: self.db.pref("PatientSelectSearchMinChars")?.and_then(|v| v.parse().ok()).unwrap_or(1),
            pause_ms: self.db.pref("PatientSelectSearchPauseMs")?.and_then(|v| v.parse().ok()).unwrap_or(1),
            search_empty: empty != 2,
            ssn_masked: self.ps_pref("PatientSSNMasked")?,
            dob_masked: self.ps_pref("PatientDOBMasked")?,
        })
    }

    /// checkRefresh_Click: this computer's search mode is saved (ComputerPrefs.Update).
    pub fn patient_select_save_mode(&mut self, refresh: bool) -> Result<()> {
        let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
        if let Some(old) = self.db.select::<ComputerPref>("WHERE ComputerName = ? LIMIT 1", (computer,))?.pop() {
            let mut new = old.clone();
            new.pat_select_search_mode = if refresh { SearchMode::RefreshWhileTyping } else { SearchMode::UseSearchButton };
            self.db.update(&new, &old)?;
        }
        Ok(())
    }

    /// PatSelected: with clinics on, a patient of a clinic the user is not allowed is refused unless the user may search
    /// everyone or the patient has an appointment in one of the user's clinics.
    pub fn patient_select_allowed(&mut self, pat: &Patient) -> Result<bool> {
        if !crate::clinics::enabled(&mut self.db)? {
            return Ok(true);
        }
        if self.has_permission(EnumPermType::UnrestrictedSearch)? {
            return Ok(true);
        }
        let mut mine: Vec<i64> = if self.user.clinic_is_restricted {
            self.db.select::<UserClinic>("WHERE UserNum = ?", (self.user.user_num,))?.into_iter().map(|c| c.clinic_num).collect()
        } else {
            self.db.select::<Clinic>("", ())?.into_iter().map(|c| c.clinic_num).collect()
        };
        if !self.user.clinic_is_restricted {
            mine.push(0);
        }
        if mine.contains(&pat.clinic_num) {
            return Ok(true);
        }
        let appts = self.db.select::<Appointment>("WHERE PatNum = ?", (pat.pat_num,))?;
        Ok(appts.iter().any(|a| mine.contains(&a.clinic_num)))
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

    #[test]
    fn search_text_as_24_3_reads_it() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day);
        assert_eq!(pin_date("7/4/1985"), d(1985, 7, 4));
        assert_eq!(pin_date("07-04-85"), d(1985, 7, 4));
        assert_eq!(pin_date("7/4/29"), d(2029, 7, 4));
        assert_eq!(pin_date("1985-07-04"), d(1985, 7, 4));
        assert_eq!(pin_date("bad"), None);
        assert_eq!(pin_date("13/40/1985"), None);
        assert_eq!(sout("O'B\\x"), "O\\'B\\\\x");
        assert_eq!(long_between("p", "92"), "AND (p=92 OR p BETWEEN 920 AND 929 OR p BETWEEN 9200 AND 9299 OR p BETWEEN 92000 AND 92999 OR p BETWEEN 920000 AND 929999 OR p BETWEEN 9200000 AND 9299999 OR p BETWEEN 92000000 AND 92999999 OR p BETWEEN 920000000 AND 929999999 OR p BETWEEN 9200000000 AND 9299999999 OR p BETWEEN 92000000000 AND 92999999999 OR p BETWEEN 920000000000 AND 929999999999 OR p BETWEEN 9200000000000 AND 9299999999999 OR p BETWEEN 92000000000000 AND 92999999999999 OR p BETWEEN 920000000000000 AND 929999999999999 OR p BETWEEN 9200000000000000 AND 9299999999999999 OR p BETWEEN 92000000000000000 AND 92999999999999999 OR p BETWEEN 920000000000000000 AND 929999999999999999 )");
        assert_eq!(long_between("p", "x"), "AND FALSE ");
    }
}
