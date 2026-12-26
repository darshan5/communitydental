//! The Lists reports of Reports > Standard (FormRpInsCo, FormRpPrescriptions, FormRpDiscountPlan, FormRpBirthday,
//! FormRpProcCodes, FormRpNewPatients, FormRpActivePatients, FormRpAppointments, FormRpBrokenAppointments,
//! FormRpReferralAnalysis, FormRpHiddenPaySplits ...): each report's options, its query as 24.3 runs it, and the
//! tables as FormReportComplex shows them (QueryObject display rules: dates by their format with blanks before 1880,
//! numbers by theirs, number columns summed under the table, tables without rows left out).
use crate::format::short_date_raw;
use crate::report::{RCol, ReportOutput, ReportTable};
use crate::{fail, security_log, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};

/// A column's value type (FieldValueType) with its format string.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Str,
    Date(&'static str),
    Int,
    Num(&'static str),
    Bool,
    /// Patients.AgeToString(DateToAge(date)) as of today (blank for 0).
    Age,
}

#[derive(Clone, Debug)]
pub struct QCol {
    pub name: String,
    pub width: f32,
    pub kind: Kind,
    pub suppress: bool,
}

pub fn qc(name: &str, width: f32, kind: Kind) -> QCol {
    QCol { name: name.into(), width, kind, suppress: false }
}

/// DataRow[i].ToString() for a value read from MySQL into a DataTable.
pub fn raw(v: &Val) -> String {
    match v {
        Val::Str(s) => s.clone(),
        Val::I64(x) => x.to_string(),
        Val::I32(x) => x.to_string(),
        Val::U8(x) => x.to_string(),
        Val::Bool(b) => if *b { "True".into() } else { "False".into() },
        Val::F64(x) => dotnet_g(*x),
        Val::F32(x) => dotnet_g(*x as f64),
        Val::DateTime(t) => date_time_long(*t),
        Val::Date(d) => date_time_long(d.and_hms_opt(0, 0, 0).unwrap()),
        Val::Time(t) => {
            let s = t.num_seconds();
            format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        }
    }
}

/// double.ToString() (G15 in .NET Framework) for the values reports meet.
fn dotnet_g(x: f64) -> String {
    let s = format!("{}", x);
    if s.contains('e') { format!("{:E}", x) } else { s }
}

/// DateTime.ToString() in en-US.
fn date_time_long(t: NaiveDateTime) -> String {
    let (pm, h) = t.hour12();
    format!("{} {}:{:02}:{:02} {}", t.format("%-m/%-d/%Y"), h, t.minute(), t.second(), if pm { "PM" } else { "AM" })
}

/// x.ToString(fmt) for the number formats reports use.
pub fn fmt_num(x: f64, fmt: &str) -> String {
    match fmt {
        "c" | "C" => crate::format::currency(x),
        "" => dotnet_g(x),
        f if f.starts_with('n') || f.starts_with('N') => {
            let places: usize = f[1..].parse().unwrap_or(2);
            group(x, places)
        }
        f if f.starts_with('F') || f.starts_with('f') => {
            let places: usize = f[1..].parse().unwrap_or(2);
            format!("{:.*}", places, round_half_away(x, places))
        }
        _ => dotnet_g(x),
    }
}

fn round_half_away(x: f64, places: usize) -> f64 {
    let p = 10f64.powi(places as i32);
    let y = (x.abs() * p + 1e-9).round() / p;
    if x < 0.0 { -y } else { y }
}

/// N format: grouped thousands, negative with a minus.
fn group(x: f64, places: usize) -> String {
    let text = format!("{:.*}", places, round_half_away(x.abs(), places));
    let (whole, frac) = text.split_once('.').map_or((text.as_str(), ""), |(w, f)| (w, f));
    let mut g = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            g.push(',');
        }
        g.push(c);
    }
    let body = if frac.is_empty() { g } else { format!("{g}.{frac}") };
    let zero = body.chars().all(|c| matches!(c, '0' | ',' | '.'));
    if x < 0.0 && !zero { format!("-{body}") } else { body }
}

fn date_fmt(t: NaiveDateTime, fmt: &str) -> String {
    match fmt {
        "d" | "" => short_date_raw(t.date()),
        "MM/dd/yyyy" => t.format("%m/%d/%Y").to_string(),
        "t" => {
            let (pm, h) = t.hour12();
            format!("{}:{:02} {}", h, t.minute(), if pm { "PM" } else { "AM" })
        }
        _ => short_date_raw(t.date()),
    }
}

fn parse_raw_date(v: &Val) -> NaiveDateTime {
    match v {
        Val::Str(s) => chrono::NaiveDateTime::parse_from_str(s, "%m/%d/%Y %H:%M:%S")
            .ok()
            .or_else(|| crate::format::parse_date_time(s))
            .or_else(|| crate::format::parse_short_date(s).and_then(|d| d.and_hms_opt(0, 0, 0)))
            .or_else(|| NaiveDate::parse_from_str(s.get(..10).unwrap_or(""), "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)))
            .unwrap_or(cd_model::table::MIN_DATETIME),
        _ => v.as_date_time(),
    }
}

/// A query split by a column's value (SplitByKind.Value): one table per run of equal keys, titled with the key; the first
/// part also carries the query's own title (its Initial Group Title) when the query has one or the first key is blank.
pub fn qtables_split(title: &str, cols: &[QCol], rows: &[Vec<Val>], keys: &[String]) -> Vec<ReportTable> {
    let mut out = vec![];
    let mut i = 0;
    while i < rows.len() {
        let key = keys[i].clone();
        let mut j = i;
        while j < rows.len() && keys[j] == key {
            j += 1;
        }
        let t = if i == 0 && (!title.is_empty() || key.is_empty()) { format!("{title}\n{key}") } else { key };
        out.extend(qtable(&t, cols, &rows[i..j]));
        i = j;
    }
    out
}

/// A QueryObject's table as shown: None when it has no rows (SubmitQueries leaves those out).
pub fn qtable(title: &str, cols: &[QCol], rows: &[Vec<Val>]) -> Option<ReportTable> {
    if rows.is_empty() {
        return None;
    }
    let mut out = vec![];
    let mut prev: Vec<String> = vec![String::new(); cols.len()];
    for (i, r) in rows.iter().enumerate() {
        let mut cells = vec![];
        for (k, c) in cols.iter().enumerate() {
            let v = r.get(k).cloned().unwrap_or(Val::Str(String::new()));
            let text = raw(&v);
            if text.trim().is_empty() {
                cells.push(String::new());
                continue;
            }
            let prev_row = if i > 0 { rows[i - 1].get(k).cloned().unwrap_or(Val::Str(String::new())) } else { Val::Str(String::new()) };
            let show = |v: &Val| -> String {
                match c.kind {
                    Kind::Str => raw(v),
                    Kind::Date(f) => {
                        let t = parse_raw_date(v);
                        if t.year() > 1880 { date_fmt(t, f) } else { String::new() }
                    }
                    Kind::Int => raw(v).trim().parse::<i64>().unwrap_or(0).to_string(),
                    Kind::Num(f) => fmt_num(pin_double(&raw(v)), f),
                    Kind::Bool => if matches!(raw(v).trim(), "1" | "True" | "true") { "X".into() } else { String::new() },
                    Kind::Age => {
                        let t = parse_raw_date(v);
                        let a = date_to_age(t.date(), chrono::Local::now().date_naive());
                        if a == 0 { String::new() } else { a.to_string() }
                    }
                }
            };
            let disp = show(&v);
            let p = if i > 0 && c.suppress { show(&prev_row) } else { prev[k].clone() };
            prev[k] = p.clone();
            cells.push(if i > 0 && c.suppress && disp == p { String::new() } else { disp });
        }
        out.push(cells);
    }
    let totals = if cols.iter().any(|c| matches!(c.kind, Kind::Num(_))) {
        Some(
            cols.iter()
                .enumerate()
                .map(|(k, c)| match c.kind {
                    Kind::Num(f) => fmt_num(rows.iter().map(|r| pin_double(&raw(r.get(k).unwrap_or(&Val::Str(String::new()))))).sum(), f),
                    _ => String::new(),
                })
                .collect(),
        )
    } else {
        None
    };
    Some(ReportTable {
        title: title.into(),
        columns: cols.iter().map(|c| RCol { heading: c.name.clone(), width: c.width, right: matches!(c.kind, Kind::Num(_)) }).collect(),
        rows: out,
        totals,
    })
}

/// How a Lists window adds its report for printing: landscape, ReportName, the title's and each sub-title's name and
/// font, the columns' font, AddQuery's isCentered and AddPageNum's font (None: no page number).
pub(crate) struct ListPrint {
    pub landscape: bool,
    pub name: String,
    pub title_font: crate::report_complex::Font,
    pub subs: Vec<(String, crate::report_complex::Font)>,
    pub col_font: crate::report_complex::Font,
    pub centered: bool,
    pub page_num: Option<crate::report_complex::Font>,
}

impl ListPrint {
    /// Tahoma 17 bold title, Tahoma 10 bold sub-titles, Tahoma 9 columns, centered, a Tahoma 9 page number.
    pub fn new(name: &str, subs: &[&str]) -> ListPrint {
        use crate::report_complex::Font;
        ListPrint {
            landscape: false,
            name: name.into(),
            title_font: Font::tahoma(17.0, true),
            subs: subs.iter().map(|n| (n.to_string(), Font::tahoma(10.0, true))).collect(),
            col_font: Font::tahoma(9.0, false),
            centered: true,
            page_num: Some(Font::tahoma(9.0, false)),
        }
    }
}

/// The report's ReportComplex as its window builds it: each table a query (a split part's key as its title, the
/// first part's query title as its initial title) holding the cells as shown; `each` sets what the window sets after
/// AddColumn (alignments, string formats, group summaries), told whether the part is the last.
pub(crate) fn list_layout(out: &ReportOutput, cols: &[QCol], lp: &ListPrint, mut each: impl FnMut(&mut crate::report_complex::Query, bool)) -> crate::report_complex::Report {
    use crate::report_complex::{ColKind, Font, Query, Report};
    let mut rep = Report::new(lp.landscape);
    rep.name = lp.name.clone();
    rep.grid_lines = true;
    rep.add_title("Title", &out.title, &lp.title_font);
    for (i, st) in out.subtitles.iter().enumerate() {
        let (nm, f) = lp.subs.get(i).cloned().unwrap_or_else(|| (format!("SubTitle{i}"), Font::tahoma(10.0, true)));
        rep.add_subtitle(&nm, st, &f, 0);
    }
    let n = out.tables.len();
    for (ti, t) in out.tables.iter().enumerate() {
        let (initial, title) = match t.title.split_once('\n') {
            Some((a, b)) => (Some(a), b),
            None => (None, t.title.as_str()),
        };
        let mut q = Query::new(initial.unwrap_or(title), lp.centered);
        if let Some(i) = initial {
            q.add_initial_header(i);
            q.set_title(title);
        }
        for c in cols {
            let k = match c.kind {
                Kind::Str => ColKind::Str,
                Kind::Date(_) => ColKind::Date,
                Kind::Int => ColKind::Int,
                Kind::Num(_) => ColKind::Num,
                Kind::Bool => ColKind::Bool,
                Kind::Age => ColKind::Age,
            };
            q.add_column(&c.name, c.width.round() as i32, k, &lp.col_font);
        }
        q.rows = t.rows.clone();
        q.shown = true;
        q.last_split = ti + 1 == n;
        each(&mut q, ti + 1 == n);
        rep.add_query(q);
    }
    if let Some(f) = &lp.page_num {
        rep.add_page_num(f);
    }
    rep
}

/// PIn.Double.
pub fn pin_double(s: &str) -> f64 {
    s.trim().replace(',', "").parse().unwrap_or(0.0)
}

/// Patients.DateToAge(birth, asOf).
pub fn date_to_age(birth: NaiveDate, as_of: NaiveDate) -> i32 {
    if birth.year() < 1880 {
        return 0;
    }
    let mut age = as_of.year() - birth.year();
    if (as_of.month(), as_of.day()) < (birth.month(), birth.day()) {
        age -= 1;
    }
    age
}

fn s(x: &str) -> Val {
    Val::Str(x.to_string())
}

fn esc(x: &str) -> String {
    x.replace('\\', "\\\\").replace('\'', "\\'")
}

/// The reports this module answers for, by internal name, with the text of the entry 24.3 writes when it opens.
pub fn log_text(name: &str) -> Option<&'static str> {
    Some(match name {
        "ODActivePatients" => "Active Patients report run.",
        "ODAppointments" => "Appointments report run.",
        "ODBirthdays" => "Birthdays report run.",
        "ODBrokenAppointments" => "Broken Appointments report run.",
        "ODInsurancePlans" => "Insurance Plans report run.",
        "ODNewPatients" => "New Patients report run.",
        "ODPrescriptions" => "Rx report run.",
        "ODProcedureCodes" => "Procedure Codes - Fee Schedules report run.",
        "ODReferralAnalysis" => "Referral Analysis report run.",
        "ODDiscountPlan" => "Discount Plans report run.",
        "ODHiddenPaySplits" => "Hidden PaySplits report run.",
        _ => return None,
    })
}

impl Session {
    fn rl_practice_title(&mut self) -> Result<String> {
        Ok(self.db.pref("PracticeTitle")?.unwrap_or_default())
    }

    /// The entry OpenReportHelper writes for the report (after its window closes in 24.3).
    pub fn report_list_log(&mut self, name: &str) -> Result<()> {
        if let Some(t) = log_text(name) {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::Reports, 0, t, 0)?;
        }
        Ok(())
    }

    /// Providers.GetListReports: not hidden on reports, not deleted, in their order.
    pub fn rl_providers(&mut self) -> Result<Vec<Provider>> {
        Ok(self.db.select::<Provider>("WHERE IsHiddenReport = 0 AND ProvStatus != 2 ORDER BY ItemOrder", ())?)
    }

    /// Provider.GetLongDesc.
    pub fn rl_prov_long_desc(&mut self, p: &Provider) -> Result<String> {
        let mut r = if self.db.pref("EasyHideDentalSchools")?.as_deref() == Some("0") {
            format!("{}- {}, {}", p.prov_num, p.l_name, p.f_name)
        } else {
            format!("{}- {}, {}", p.abbr, p.l_name, p.f_name)
        };
        if p.is_hidden {
            r += " (hidden)";
        }
        Ok(r)
    }

    fn rl_today_text(&self) -> String {
        short_date_raw(self.today())
    }

    // ---------------------------------------------------------------- Insurance Plans (FormRpInsCo)
    pub fn rpt_ins_co(&mut self, carrier: &str) -> Result<ReportOutput> {
        let sql = format!(
            "SELECT carrier.CarrierName,CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),patient.FName),' '),patient.MiddleI) AS SubscriberName,carrier.Phone,\
            insplan.Groupname FROM insplan,inssub,patient,carrier WHERE inssub.Subscriber=patient.PatNum AND inssub.PlanNum=insplan.PlanNum \
            AND EXISTS (SELECT * FROM patplan WHERE patplan.InsSubNum=inssub.InsSubNum) AND carrier.CarrierNum=insplan.CarrierNum \
            AND carrier.CarrierName LIKE '{}%' ORDER BY carrier.CarrierName,patient.LName",
            esc(carrier)
        );
        let rows = self.db.rows(&sql, ())?;
        let cols = [qc("Carrier Name", 230.0, Kind::Str), qc("Subscriber Name", 175.0, Kind::Str), qc("Carrier Phone#", 175.0, Kind::Str), qc("Group Name", 165.0, Kind::Str)];
        let title = format!("Date: {}", self.rl_today_text());
        let mut out = ReportOutput { title: "Insurance Plan List".into(), subtitles: vec![self.rl_practice_title()?], ..Default::default() };
        let n = rows.len();
        out.tables.extend(qtable(&title, &cols, &rows));
        out.footer.push(format!("Total: {n}"));
        // Title Tahoma 15 bold, columns and page number Tahoma 8, "Total:" right-aligned in the report footer.
        let mut lp = ListPrint::new("Insurance Plan List", &["PracticeTitle"]);
        lp.title_font = crate::report_complex::Font::tahoma(15.0, true);
        lp.col_font = crate::report_complex::Font::tahoma(8.0, false);
        lp.page_num = Some(crate::report_complex::Font::tahoma(8.0, false));
        let mut rep = list_layout(&out, &cols, &lp, |_, _| {});
        rep.add_footer_text("Total", &format!("Total: {n}"), &crate::report_complex::Font::tahoma(8.0, false), 10, crate::report_complex::MIDDLE_RIGHT);
        out.layout = Some(rep);
        Ok(out)
    }

    // ---------------------------------------------------------------- Prescriptions
    pub fn rpt_prescriptions(&mut self, by_patient: bool, input: &str) -> Result<ReportOutput> {
        let mut sql = "SELECT CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),patient.FName),' '),patient.MiddleI),rxpat.rxdate,\
            rxpat.drug,rxpat.sig,rxpat.disp,provider.abbr FROM patient,rxpat,provider WHERE patient.patnum=rxpat.patnum AND provider.provnum=rxpat.provnum "
            .to_string();
        if by_patient {
            sql += &format!("AND patient.lname like '{}%' ORDER BY patient.lname,patient.fname,rxpat.rxdate", esc(input));
        } else {
            sql += &format!("AND rxpat.drug like '{}%' ORDER BY patient.lname,rxpat.drug,rxpat.rxdate", esc(input));
        }
        let rows = self.db.rows(&sql, ())?;
        let cols = [
            qc("Patient Name", 120.0, Kind::Str),
            qc("Date", 95.0, Kind::Date("d")),
            qc("Drug Name", 100.0, Kind::Str),
            qc("Directions", 300.0, Kind::Str),
            qc("Dispense", 100.0, Kind::Str),
            qc("Prov Name", 100.0, Kind::Str),
        ];
        let title = format!("Date: {}", self.rl_today_text());
        let mut out = ReportOutput { title: "Prescriptions".into(), subtitles: vec![self.rl_practice_title()?, if by_patient { "By Patient" } else { "By Drug" }.into()], ..Default::default() };
        out.tables.extend(qtable(&title, &cols, &rows));
        let lp = ListPrint::new("Prescriptions", &["PracticeTitle", if by_patient { "By Patient" } else { "By Drug" }]);
        out.layout = Some(list_layout(&out, &cols, &lp, |_, _| {}));
        Ok(out)
    }

    // ---------------------------------------------------------------- Discount Plans
    pub fn rpt_discount_plans(&mut self, description: &str) -> Result<ReportOutput> {
        let sql = format!(
            "SELECT discountplan.Description, feesched.Description FeeSched, definition.ItemName AdjType, discountplansub.DateEffective DateEffective, \
            discountplansub.DateTerm DateTerm, CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),patient.FName),' '),patient.MiddleI) PatientName FROM discountplan \
            INNER JOIN feesched ON feesched.FeeSchedNum=discountplan.FeeSchedNum INNER JOIN definition ON definition.DefNum=discountplan.DefNum \
            INNER JOIN discountplansub ON discountplansub.DiscountPlanNum=discountplan.DiscountPlanNum INNER JOIN patient ON patient.PatNum=discountplansub.PatNum \
            WHERE discountplan.Description LIKE '%{}%' ORDER BY discountplan.Description,patient.LName,patient.FName,patient.MiddleI",
            esc(description)
        );
        let rows = self.db.rows(&sql, ())?;
        let cols = [
            qc("Description", 190.0, Kind::Str),
            qc("FeeSched", 145.0, Kind::Str),
            qc("AdjType", 145.0, Kind::Str),
            qc("DateEffective", 75.0, Kind::Date("d")),
            qc("DateTerm", 75.0, Kind::Date("d")),
            qc("Patient", 165.0, Kind::Str),
        ];
        let title = format!("Date: {}", self.rl_today_text());
        let mut out = ReportOutput { title: "Discount Plan List".into(), subtitles: vec![self.rl_practice_title()?], ..Default::default() };
        let n = rows.len();
        out.tables.extend(qtable(&title, &cols, &rows));
        out.footer.push(format!("Total: {n}"));
        let mut lp = ListPrint::new("Discount Plan List", &["Practice Title"]);
        lp.title_font = crate::report_complex::Font::tahoma(15.0, true);
        lp.col_font = crate::report_complex::Font::tahoma(8.0, false);
        lp.page_num = Some(crate::report_complex::Font::tahoma(8.0, false));
        let mut rep = list_layout(&out, &cols, &lp, |_, _| {});
        rep.add_footer_text("Total", &format!("Total: {n}"), &crate::report_complex::Font::tahoma(8.0, false), 10, crate::report_complex::MIDDLE_RIGHT);
        out.layout = Some(rep);
        Ok(out)
    }

    // ---------------------------------------------------------------- Birthdays
    /// The default range: next month.
    pub fn rpt_birthday_defaults(&self) -> (String, String) {
        let t = self.today();
        let first = |y: i32, m: u32| NaiveDate::from_ymd_opt(y, m, 1).unwrap();
        let next = t.checked_add_months(chrono::Months::new(1)).unwrap();
        let after = t.checked_add_months(chrono::Months::new(2)).unwrap();
        (short_date_raw(first(next.year(), next.month())), short_date_raw(first(after.year(), after.month()) - chrono::Duration::days(1)))
    }

    pub fn rpt_birthdays(&mut self, from: &str, to: &str) -> Result<ReportOutput> {
        let ok = |t: &str| t.trim().is_empty() || crate::format::parse_short_date(t).is_some();
        if !ok(from) || !ok(to) {
            return fail("Please fix data entry errors first.");
        }
        if from.trim().is_empty() || to.trim().is_empty() {
            return fail("Dates can not be blank");
        }
        let (df, dt) = (crate::format::parse_short_date(from).unwrap(), crate::format::parse_short_date(to).unwrap());
        if dt < df {
            return fail("To date cannot be before From date.");
        }
        if df.checked_add_months(chrono::Months::new(12)).unwrap() <= dt {
            return fail("Date range must not exceed 1 year.");
        }
        let (mf, mt) = (df.format("%m-%d").to_string(), dt.format("%m-%d").to_string());
        let (wh, ord) = if df.year() == dt.year() {
            (format!("SUBSTRING(Birthdate,6,5) >= '{mf}' AND SUBSTRING(Birthdate,6,5) <= '{mt}' "), "MONTH(Birthdate),DAY(Birthdate)".to_string())
        } else {
            (format!("(SUBSTRING(Birthdate,6,5) >= '{mf}' OR SUBSTRING(Birthdate,6,5) <= '{mt}') "), format!("SUBSTRING(Birthdate,6,5) < '{mf}',MONTH(Birthdate),DAY(Birthdate)"))
        };
        let sql = format!("SELECT LName,FName,Preferred,Address,Address2,City,State,Zip,Birthdate FROM patient WHERE {wh} AND Birthdate > '1880-01-01' AND PatStatus=0\tORDER BY {ord}");
        let mut rows = self.db.rows(&sql, ())?;
        for r in &mut rows {
            let b = r[8].as_date();
            r.push(s(&date_to_age(b, dt).to_string()));
        }
        let cols = [
            qc("LName", 90.0, Kind::Str),
            qc("FName", 90.0, Kind::Str),
            qc("Preferred", 90.0, Kind::Str),
            qc("Address", 90.0, Kind::Str),
            qc("Address2", 90.0, Kind::Str),
            qc("City", 75.0, Kind::Str),
            qc("State", 60.0, Kind::Str),
            qc("Zip", 75.0, Kind::Str),
            qc("Birthdate", 75.0, Kind::Date("d")),
            qc("Age", 45.0, Kind::Int),
        ];
        let mut out = ReportOutput {
            title: "Birthdays".into(),
            subtitles: vec![self.rl_practice_title()?, format!("{} - {}", short_date_raw(df), short_date_raw(dt))],
            ..Default::default()
        };
        out.tables.extend(qtable("", &cols, &rows));
        let lp = ListPrint::new("Birthdays", &["PracTitle", "Date"]);
        out.layout = Some(list_layout(&out, &cols, &lp, |_, _| {}));
        Ok(out)
    }

    // ---------------------------------------------------------------- Procedure Codes - Fee Schedules
    /// The lists: fee schedules (not hidden), clinics ("Default" only without clinics), providers ("Default" first).
    pub fn rpt_proc_codes_lists(&mut self) -> Result<(Vec<FeeSched>, Vec<Provider>)> {
        Ok((self.db.select::<FeeSched>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?, self.rl_providers()?))
    }

    /// `prov`: 0 for Default.
    pub fn rpt_proc_codes(&mut self, sched: &FeeSched, prov: Option<&Provider>, by_category: bool, blanks: bool) -> Result<ReportOutput> {
        let fees = self.db.rows(
            &format!(
                "SELECT procedurecode.ProcCode,fee.Amount,procedurecode.Descript,procedurecode.AbbrDesc FROM procedurecode,fee WHERE procedurecode.CodeNum=fee.CodeNum \
                AND fee.FeeSched='{}' AND fee.ClinicNum='0' AND fee.ProvNum='{}' ORDER BY procedurecode.ProcCode",
                sched.fee_sched_num,
                prov.map_or(0, |p| p.prov_num)
            ),
            (),
        )?;
        let mut codes = self.db.select::<ProcedureCode>("ORDER BY ProcCode", ())?;
        let cats = self.db.select::<Def>("WHERE Category = ?", (DefCat::ProcCodeCats.0,))?;
        if by_category {
            // ProcedureCodes.GetProcList with the short (visible) categories: codes of hidden or missing categories are left out;
            // then ordered by the category number and code.
            let visible: Vec<i64> = cats.iter().filter(|d| !d.is_hidden).map(|d| d.def_num).collect();
            codes.retain(|c| visible.contains(&c.proc_cat));
            codes.sort_by(|a, b| a.proc_cat.cmp(&b.proc_cat).then_with(|| crate::format::compare_codes(&a.proc_code, &b.proc_code)));
        }
        let mut rows = vec![];
        for c in &codes {
            let mut row: Vec<Val> = vec![];
            if by_category {
                row.push(s(&cats.iter().find(|d| d.def_num == c.proc_cat).map(|d| d.item_name.clone()).unwrap_or_default()));
            }
            row.extend([s(&c.proc_code), s(&c.descript), s(&c.abbr_desc), s("")]);
            let mut found = false;
            if let Some(f) = fees.iter().find(|f| f[0].as_str() == c.proc_code) {
                found = true;
                let amt = f[1].as_f64();
                let last = row.len() - 1;
                if amt == -1.0 {
                    found = false;
                } else {
                    row[last] = s(&group(amt, 2));
                }
            }
            if found || blanks {
                rows.push(row);
            }
        }
        let mut cols = vec![];
        if by_category {
            cols.push(QCol { suppress: true, ..qc("Category", 100.0, Kind::Str) });
        }
        cols.extend([qc("Code", 100.0, Kind::Str), qc("Desc", 600.0, Kind::Str), qc("Abbr", 100.0, Kind::Str), qc("Fee", 100.0, Kind::Str)]);
        let mut out = ReportOutput {
            title: "Procedure Codes - Fee Schedules".into(),
            subtitles: vec![sched.description.clone(), "Default".into(), prov.map_or("Default".to_string(), |p| p.abbr.clone()), self.rl_today_text()],
            ..Default::default()
        };
        out.tables.extend(qtable("", &cols, &rows));
        // ReportComplex(true, true): landscape; the Fee cells MiddleRight with StringFormat "C".
        let mut lp = ListPrint::new("Procedure Codes - Fee Schedules", &["Fee Schedule", "Clinic", "Provider", "Date"]);
        lp.landscape = true;
        out.layout = Some(list_layout(&out, &cols, &lp, |q, _| {
            q.set_detail_align("Fee", crate::report_complex::MIDDLE_RIGHT);
            q.set_detail_format("Fee", "C");
        }));
        Ok(out)
    }

    // ---------------------------------------------------------------- New Patients
    /// `provs`: None for all; else the indexes into the report providers.
    pub fn rpt_new_patients(&mut self, from: &str, to: &str, provs: Option<&[usize]>, address: bool, exclude_no_prod: bool) -> Result<ReportOutput> {
        let ok = |t: &str| t.trim().is_empty() || crate::format::parse_short_date(t).is_some();
        if !ok(from) || !ok(to) {
            return fail("Please fix data entry errors first.");
        }
        if provs.is_some_and(|p| p.is_empty()) {
            return fail("At least one provider must be selected.");
        }
        let df = crate::format::parse_short_date(from).unwrap_or(cd_model::table::MIN_DATE);
        let dt = crate::format::parse_short_date(to).unwrap_or(cd_model::table::MIN_DATE);
        if dt < df {
            return fail("To date cannot be before From date.");
        }
        let list = self.rl_providers()?;
        let (nums, subtitle): (Vec<i64>, String) = match provs {
            None => (list.iter().map(|p| p.prov_num).collect(), if list.is_empty() { String::new() } else { "All Providers".into() }),
            Some(ix) => (ix.iter().map(|i| list[*i].prov_num).collect(), ix.iter().map(|i| list[*i].abbr.clone()).collect::<Vec<_>>().join(", ")),
        };
        let miss: Vec<String> = self.db.rows("SELECT CodeNum FROM procedurecode WHERE ProcCode IN ('D9986','D9987')", ())?.iter().map(|r| r[0].as_i64().to_string()).collect();
        let addr = ",patient.Preferred,patient.Address,patient.Address2,patient.City,patient.State,patient.Zip ";
        let prov_where = format!(" AND patient.PriProv IN({}) ", nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
        let d = |x: NaiveDate| x.format("'%Y-%m-%d'").to_string();
        let sql = format!(
            "SELECT @pos:=@pos+1 patCount, result.* FROM ( SELECT dateFirstProc, patient.LName, patient.FName, CONCAT(referral.LName,IF(referral.FName='','',', '),referral.FName) refname, \
            (SELECT SUM(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)) FROM procedurelog WHERE table1.PatNum=procedurelog.PatNum AND procedurelog.ProcStatus=2) $HowMuch \
            {a} FROM ( SELECT PatNum, (SELECT MIN(pl2.ProcDate) FROM procedurelog pl2 WHERE pl2.ProcStatus = 2 AND pl2.PatNum = procedurelog.PatNum AND !FIND_IN_SET(pl2.CodeNum, '{m}')) dateFirstProc \
            FROM procedurelog WHERE ProcStatus=2 AND procedurelog.ProcDate BETWEEN DATE({f}) AND DATE({t}) GROUP BY PatNum ) table1 INNER JOIN patient ON table1.PatNum=patient.PatNum \
            LEFT JOIN refattach ON patient.PatNum=refattach.PatNum AND refattach.RefType=1 AND refattach.ItemOrder=(SELECT MIN(ra.ItemOrder) FROM refattach ra WHERE ra.PatNum=refattach.PatNum AND ra.RefType=1) \
            LEFT JOIN referral ON referral.ReferralNum=refattach.ReferralNum WHERE DATE(table1.dateFirstProc) BETWEEN DATE({f}) AND DATE({t}) {p} \
            GROUP BY patient.LName,patient.FName,patient.PatNum,CONCAT(referral.LName,IF(referral.FName='','',','),referral.FName){a} ORDER BY dateFirstProc,patient.LName,patient.FName ) result {h}",
            a = if address { addr } else { "" },
            m = miss.join(","),
            f = d(df),
            t = d(dt),
            p = if provs.is_some() { prov_where.as_str() } else { "" },
            h = if exclude_no_prod { "HAVING $HowMuch > 0" } else { "" },
        );
        self.db.execute("SET @pos=0", ())?;
        let rows = self.db.rows(&sql, ())?;
        let mut cols = vec![
            qc("#", 40.0, Kind::Str),
            qc("Date", 90.0, Kind::Date("d")),
            qc("Last Name", 120.0, Kind::Str),
            qc("First Name", 120.0, Kind::Str),
            qc("Referral", 140.0, Kind::Str),
            qc("Production Fee", 90.0, Kind::Num("n")),
        ];
        if address {
            cols.extend([qc("Pref'd", 90.0, Kind::Str), qc("Address", 100.0, Kind::Str), qc("Add2", 80.0, Kind::Str), qc("City", 100.0, Kind::Str), qc("ST", 30.0, Kind::Str), qc("Zip", 55.0, Kind::Str)]);
        }
        let title = format!("Date: {}", self.rl_today_text());
        let mut out = ReportOutput {
            title: "New Patients".into(),
            subtitles: vec![self.rl_practice_title()?, subtitle, format!("{} - {}", short_date_raw(df), short_date_raw(dt))],
            ..Default::default()
        };
        out.tables.extend(qtable(&title, &cols, &rows));
        let mut lp = ListPrint::new("New Patients", &["Practice Title", "Providers", "Dates of Report"]);
        lp.landscape = address;
        out.layout = Some(list_layout(&out, &cols, &lp, |_, _| {}));
        Ok(out)
    }

    // ---------------------------------------------------------------- Active Patients
    /// The lists: billing types (not hidden), report providers, patient statuses but Deleted.
    pub fn rpt_active_lists(&mut self) -> Result<(Vec<Def>, Vec<Provider>)> {
        Ok((self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?, self.rl_providers()?))
    }

    /// None in a list means its "All" box is checked.
    pub fn rpt_active_patients(&mut self, start: NaiveDate, end: NaiveDate, provs: Option<&[usize]>, billing: Option<&[usize]>, statuses: Option<&[i64]>, clinics: &crate::clinics_reports::ClinicPick) -> Result<ReportOutput> {
        if billing.is_some_and(|b| b.is_empty()) {
            return fail("At least one Billing Type must be selected.");
        }
        if statuses.is_some_and(|b| b.is_empty()) {
            return fail("At least one Patient Status must be selected.");
        }
        if provs.is_some_and(|b| b.is_empty()) {
            return fail("At least one Provider must be selected.");
        }
        if clinics.enabled && !clinics.all && clinics.sel.is_empty() {
            return fail("At least one Clinic must be selected.");
        }
        let user = self.user.clone();
        let clinic_nums = clinics.nums(&mut self.db, &user)?;
        let (types, plist) = self.rpt_active_lists()?;
        let all_status: Vec<i64> = (0..=6).filter(|x| *x != 4).collect();
        let st: Vec<i64> = statuses.map(|s| s.to_vec()).unwrap_or(all_status);
        let prov_nums: Vec<i64> = match provs {
            None => plist.iter().map(|p| p.prov_num).collect(),
            Some(ix) => ix.iter().map(|i| plist[*i].prov_num).collect(),
        };
        let bt: Vec<i64> = match billing {
            None => types.iter().map(|d| d.def_num).collect(),
            Some(ix) => ix.iter().map(|i| types[*i].def_num).collect(),
        };
        let j = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut sql = format!(
            "SELECT patient.PatNum,patient.LName,patient.FName,patient.MiddleI,patient.Preferred,carrier.CarrierName,patient.BillingType,patient.PriProv,patient.SecProv,\
            patient.HmPhone,patient.WkPhone,patient.WirelessPhone,patient.Address,patient.Address2,patient.City,patient.State,patient.Zip,patient.ClinicNum,provider.Abbr \
            FROM procedurelog INNER JOIN patient ON patient.PatNum=procedurelog.PatNum AND PatStatus IN ({}) LEFT JOIN patplan ON patplan.PatNum=patient.PatNum AND patplan.Ordinal=1 \
            LEFT JOIN inssub ON inssub.InsSubNum=patplan.InsSubNum LEFT JOIN insplan ON insplan.PlanNum=inssub.PlanNum LEFT JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum \
            LEFT JOIN provider ON provider.ProvNum=patient.PriProv WHERE procedurelog.ProcStatus=2 AND procedurelog.ProcDate BETWEEN {} AND {}",
            j(&st),
            start.format("'%Y-%m-%d 00:00:00'"),
            end.format("'%Y-%m-%d 00:00:00'")
        );
        if provs.is_some() {
            sql += &format!(" AND (patient.PriProv IN({p}) OR patient.SecProv IN({p})) ", p = j(&prov_nums));
        }
        if !clinic_nums.is_empty() {
            sql += &format!("AND patient.ClinicNum IN({}) ", j(&clinic_nums));
        }
        sql += &format!("AND patient.BillingType IN({}) GROUP BY patient.PatNum", j(&bt));
        sql += if clinics.enabled { " ORDER BY patient.ClinicNum,provider.Abbr,patient.LName,patient.FName" } else { " ORDER BY provider.Abbr,patient.LName,patient.FName" };
        let raw_rows = self.db.rows_text(&sql)?;
        // Clinics.GetDesc, "Unassigned" when blank: the value the report splits on.
        let descs: std::collections::HashMap<i64, String> = if clinics.enabled {
            self.db.rows("SELECT ClinicNum, Description FROM clinic", ())?.iter().map(|r| (r[0].as_i64(), r[1].as_str())).collect()
        } else {
            Default::default()
        };
        let keys: Vec<String> = raw_rows
            .iter()
            .map(|r| {
                let d = descs.get(&r[17].as_i64()).cloned().unwrap_or_default();
                if d.is_empty() { "Unassigned".to_string() } else { d }
            })
            .collect();
        let all_provs = self.db.select::<Provider>("", ())?;
        let rows: Vec<Vec<Val>> = raw_rows
            .iter()
            .map(|r| {
                let abbr = |n: i64| all_provs.iter().find(|p| p.prov_num == n).map(|p| p.abbr.clone()).unwrap_or_default();
                vec![
                    s(&crate::format::name_lf(&r[1].as_str(), &r[2].as_str(), &r[4].as_str(), &r[3].as_str())),
                    s(&abbr(r[7].as_i64())),
                    r[12].clone(),
                    r[13].clone(),
                    r[14].clone(),
                    r[15].clone(),
                    r[16].clone(),
                    r[5].clone(),
                ]
            })
            .collect();
        let sub_provs = match provs {
            None => "All Providers".to_string(),
            Some(ix) => ix.iter().map(|i| plist[*i].abbr.clone()).collect::<Vec<_>>().join(", "),
        };
        let sub_bill = match billing {
            None => "All Billing Types".to_string(),
            Some(ix) => ix.iter().map(|i| types[*i].item_value.clone()).collect::<Vec<_>>().join(", "),
        };
        let names = ["Patient", "NonPatient", "Inactive", "Archived", "Deleted", "Deceased", "Prospective"];
        let sub_st = match statuses {
            None => "All Patient Statuses".to_string(),
            Some(v) => v.iter().map(|x| names[*x as usize]).collect::<Vec<_>>().join(", "),
        };
        let cols = [
            qc("Name", 150.0, Kind::Str),
            qc("Provider", 80.0, Kind::Str),
            qc("Address", 150.0, Kind::Str),
            qc("Address2", 90.0, Kind::Str),
            qc("City", 100.0, Kind::Str),
            qc("State", 40.0, Kind::Str),
            qc("Zip", 70.0, Kind::Str),
            qc("Carrier", 120.0, Kind::Str),
        ];
        let mut subtitles = vec![format!("{} - {}", short_date_raw(start), short_date_raw(end)), sub_provs];
        if clinics.enabled {
            subtitles.push(clinics.subtitle("All Clinics"));
        }
        subtitles.extend([sub_bill, sub_st]);
        let mut out = ReportOutput { title: "Active Patients".into(), subtitles, ..Default::default() };
        let n = rows.len();
        if clinics.enabled {
            out.tables.extend(qtables_split("", &cols, &rows, &keys));
        } else {
            out.tables.extend(qtable("", &cols, &rows));
        }
        if n > 0 {
            out.footer.push(format!("Patient Count: {n}"));
        }
        let mut names = vec!["Date", "Providers"];
        if clinics.enabled {
            names.push("Clinics");
        }
        names.extend(["Billing", "Patient Status"]);
        let lp = ListPrint::new("Active Patients", &names);
        let bold8 = crate::report_complex::Font::tahoma(8.0, true);
        out.layout = Some(list_layout(&out, &cols, &lp, |q, _| q.add_group_summary("Patient Count:", "Carrier", "Name", &n.to_string(), &bold8, 0, 0)));
        Ok(out)
    }
}

/// The Broken Appointments report's basis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrokenBy {
    /// By ADA code: 1 Missed (D9986), 2 Cancelled (D9987), 3 Both.
    Procs(i64),
    Adjustments,
    AptStatus,
}

impl Session {
    // ---------------------------------------------------------------- Appointments
    /// `provs`: None for all. `created`: sort and filter by date created instead of appointment date.
    pub fn rpt_appointments(&mut self, from: &str, to: &str, provs: Option<&[usize]>, created: bool, show_notes: bool, ws: [bool; 4], clinics: &crate::clinics_reports::ClinicPick) -> Result<ReportOutput> {
        let ok = |t: &str| t.trim().is_empty() || crate::format::parse_short_date(t).is_some();
        if !ok(from) || !ok(to) {
            return fail("Please fix data entry errors first.");
        }
        if from.is_empty() || to.is_empty() {
            return fail("From and To dates are required.");
        }
        let (df, dt) = (crate::format::parse_short_date(from).unwrap(), crate::format::parse_short_date(to).unwrap());
        if dt < df {
            return fail("To date cannot be before From date.");
        }
        if provs.is_some_and(|p| p.is_empty()) {
            return fail("You must select at least one provider.");
        }
        if clinics.enabled && !clinics.all && clinics.sel.is_empty() {
            return fail("You must select at least one clinic.");
        }
        let user = self.user.clone();
        let clinic_nums = clinics.sel_nums(&mut self.db, &user)?;
        let plist = self.rl_providers()?;
        let nums: Vec<i64> = match provs {
            None => plist.iter().map(|p| p.prov_num).collect(),
            Some(ix) => ix.iter().map(|i| plist[*i].prov_num).collect(),
        };
        let mut excl = vec![6, 3];
        if !show_notes {
            excl.extend([4, 7]);
        }
        let j = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut w = format!(" appointment.AptStatus NOT IN ({}) AND ", j(&excl));
        if !nums.is_empty() {
            w += &format!(" (appointment.ProvNum IN({p}) OR appointment.ProvHyg IN({p})) AND ", p = j(&nums));
        }
        if clinics.enabled && !clinic_nums.is_empty() {
            w += &format!(" appointment.ClinicNum IN({}) AND ", j(&clinic_nums));
        }
        // Web Sched appointments: eservicelog since 21.1, the security log before.
        let mut join = String::new();
        let (sources, types): (Vec<i64>, Vec<i64>) = {
            let (mut a, mut b) = (vec![], vec![]);
            // [recall, new pat, asap, existing pat] as the form's boxes.
            if ws[1] {
                a.push(LogSources::WebSchedNewPatAppt.0);
                b.push(eServiceType::WSNewPat.0);
            }
            if ws[0] {
                a.push(LogSources::WebSched.0);
                b.push(eServiceType::WSRecall.0);
            }
            if ws[2] {
                a.push(LogSources::WebSchedASAP.0);
                b.push(eServiceType::WSAsap.0);
            }
            if ws[3] {
                a.push(LogSources::WebSchedExistingPatient.0);
                b.push(eServiceType::WSExistingPat.0);
            }
            (a, b)
        };
        let v21 = self.date_for_version(21, 1)?;
        if df <= v21 {
            if !sources.is_empty() {
                join = format!(" INNER JOIN securitylog ON appointment.AptNum=securitylog.FKey AND securitylog.PermType={} AND securitylog.LogSource IN ({}) ", EnumPermType::AppointmentCreate.0, j(&sources));
            }
        } else if !types.is_empty() {
            join = format!(" INNER JOIN eservicelog ON appointment.AptNum=eservicelog.FKey AND eservicelog.EserviceAction={} AND eservicelog.EServiceType IN ({}) ", eServiceAction::WSAppointmentScheduledFromServer.0, j(&types));
        }
        let mut sql = "SELECT ".to_string();
        if created {
            sql += "appointment.SecDateTEntry,";
        }
        sql += &format!(
            "appointment.AptDateTime, patient.PatNum, TRIM(CONCAT(CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),CASE WHEN LENGTH(patient.Preferred) > 0 THEN CONCAT(CONCAT('(',patient.Preferred),') ') ELSE '' END),patient.FName), ' '),patient.MiddleI)) PatName,             patient.Birthdate, appointment.AptDateTime, LENGTH(appointment.Pattern)*5 AptLength, appointment.ProcDescript, patient.HmPhone, patient.WkPhone, patient.WirelessPhone,             COALESCE(clinic.Description,'Unassigned') ClinicDesc, appointment.SecDateTEntry AS 'DateTimeCreated', appointment.Confirmed, appointment.Note, appointment.AptNum             FROM appointment INNER JOIN patient ON appointment.PatNum=patient.PatNum {join} LEFT JOIN clinic ON appointment.ClinicNum=clinic.ClinicNum WHERE {w}"
        );
        if created {
            sql += &format!(" appointment.SecDateTEntry>={} AND appointment.SecDateTEntry<={} ORDER BY appointment.ClinicNum,appointment.SecDateTEntry,PatName", df.format("'%Y-%m-%d 00:00:00'"), dt.format("'%Y-%m-%d 23:59:59'"));
        } else {
            sql += &format!(" appointment.AptDateTime BETWEEN {} AND {} ORDER BY appointment.ClinicNum,appointment.AptDateTime,PatName", df.format("'%Y-%m-%d'"), (dt + chrono::Duration::days(1)).format("'%Y-%m-%d'"));
        }
        let rows = self.db.rows(&sql, ())?;
        // ClinicDesc, the value the report splits on with clinics on.
        let ci = if created { 11 } else { 10 };
        let keys: Vec<String> = rows.iter().map(|r| raw(&r[ci])).collect();
        let mut cols = vec![];
        if !created {
            cols.push(QCol { suppress: true, ..qc("Date", 80.0, Kind::Date("d")) });
        } else {
            cols.push(QCol { suppress: true, ..qc("DateCreated", 80.0, Kind::Date("d")) });
            cols.push(qc("AptDate", 80.0, Kind::Date("d")));
        }
        cols.extend([
            qc("PatNum", 55.0, Kind::Str),
            qc("Patient", 150.0, Kind::Str),
            qc("Age", 45.0, Kind::Age),
            qc("Time", 65.0, Kind::Date("t")),
            qc("Length", 45.0, Kind::Int),
            qc("Description", 170.0, Kind::Str),
            qc("Home Ph.", 120.0, Kind::Str),
            qc("Work Ph.", 120.0, Kind::Str),
            qc("Cell Ph.", 120.0, Kind::Str),
        ]);
        let sub_provs = match provs {
            None => "All Providers".to_string(),
            Some(ix) => ix.iter().map(|i| plist[*i].abbr.clone()).collect::<Vec<_>>().join(", "),
        };
        let mut out = ReportOutput {
            title: "Appointments".into(),
            subtitles: vec![self.rl_practice_title()?, format!("{} - {}", short_date_raw(df), short_date_raw(dt)), sub_provs],
            ..Default::default()
        };
        if clinics.enabled {
            out.tables.extend(qtables_split("", &cols, &rows, &keys));
        } else {
            out.tables.extend(qtable("", &cols, &rows));
        }
        let mut lp = ListPrint::new("Appointments", &["PracName", "Date", "Providers"]);
        lp.landscape = true;
        out.layout = Some(list_layout(&out, &cols, &lp, |q, _| {
            use crate::report_complex::{MIDDLE_CENTER, MIDDLE_RIGHT};
            q.set_detail_format("Time", "t");
            q.set_detail_align("Time", MIDDLE_RIGHT);
            q.set_header_align("Time", MIDDLE_RIGHT);
            q.set_header_align("Length", MIDDLE_CENTER);
            q.set_detail_align("Length", MIDDLE_CENTER);
        }));
        Ok(out)
    }

    /// UpdateHistories.GetDateForVersion: when the first version at or after this one was installed.
    fn date_for_version(&mut self, major: u32, minor: u32) -> Result<NaiveDate> {
        for u in self.db.select::<UpdateHistory>("", ())? {
            let mut p = u.program_version.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
            let v = (p.next().unwrap_or(0), p.next().unwrap_or(0));
            if !u.program_version.is_empty() && v >= (major, minor) {
                return Ok(u.date_time_updated.date());
            }
        }
        Ok(cd_model::table::MIN_DATE)
    }

    // ---------------------------------------------------------------- Broken Appointments
    /// The form's default basis (from BrokenApptProcedure / BrokenApptAdjustment) and the positive adjustment types.
    pub fn rpt_broken_defaults(&mut self) -> Result<(BrokenBy, i64, Vec<Def>, Option<usize>)> {
        let proc: i64 = self.db.pref("BrokenApptProcedure")?.and_then(|x| x.parse().ok()).unwrap_or(0);
        let adj = self.db.pref("BrokenApptAdjustment")?.as_deref() == Some("1");
        let types: Vec<Def> = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::AdjTypes.0,))?.into_iter().filter(|d| d.item_value == "+").collect();
        let adj_def: i64 = self.db.pref("BrokenAppointmentAdjustmentType")?.and_then(|x| x.parse().ok()).unwrap_or(0);
        let sel = types.iter().position(|d| d.def_num == adj_def);
        let by = if proc > 0 { BrokenBy::Procs(proc) } else if adj { BrokenBy::Adjustments } else { BrokenBy::AptStatus };
        Ok((by, proc, types, sel))
    }

    pub fn rpt_broken(&mut self, start: NaiveDate, end: NaiveDate, provs: Option<&[usize]>, by: BrokenBy, adj_types: &[i64], clinics: &crate::clinics_reports::ClinicPick) -> Result<ReportOutput> {
        if provs.is_some_and(|p| p.is_empty()) {
            return fail("At least one provider must be selected.");
        }
        if clinics.enabled && !clinics.all && clinics.sel.is_empty() {
            return fail("At least one clinic must be selected.");
        }
        if by == BrokenBy::Adjustments && adj_types.is_empty() {
            return fail("At least one adjustment type must be selected.");
        }
        let plist = self.rl_providers()?;
        let nums: Vec<i64> = match provs {
            None => plist.iter().map(|p| p.prov_num).collect(),
            Some(ix) => ix.iter().map(|i| plist[*i].prov_num).collect(),
        };
        let j = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let d = |x: NaiveDate| x.format("'%Y-%m-%d'").to_string();
        let ce = clinics.enabled;
        let user = self.user.clone();
        let clinic_nums = clinics.sel_nums(&mut self.db, &user)?;
        // whereClin: only when not All; the table the clinic is read from depends on the basis.
        let where_clin = |table: &str| -> String { if ce && !clinic_nums.is_empty() && !clinics.all { format!(" AND {table}.ClinicNum IN({}) ", j(&clinic_nums)) } else { String::new() } };
        let clin_col = if ce { ",COALESCE(clinic.Description,'Unassigned') ClinicDesc " } else { "" };
        let (sql, cols, summaries): (String, Vec<QCol>, Vec<(&str, usize, bool)>) = match by {
            BrokenBy::Procs(opt) => {
                let wp = if nums.is_empty() { String::new() } else { format!(" AND procedurelog.ProvNum IN ({}) ", j(&nums)) };
                let code = match opt {
                    2 => "procedurecode.ProcCode='D9987' ",
                    3 => "procedurecode.ProcCode IN ('D9986','D9987') ",
                    _ => "procedurecode.ProcCode='D9986' ",
                };
                let mut sql = format!(
                    "SELECT procedurelog.ProcDate ProcDate,provider.Abbr Provider,{}CONCAT(patient.LName,', ',patient.FName) Patient, procedurelog.ProcFee ProcFee {clin_col}FROM procedurelog                     INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum AND {code}INNER JOIN patient ON patient.PatNum=procedurelog.PatNum                     INNER JOIN provider ON provider.ProvNum=procedurelog.ProvNum {wp}{}WHERE procedurelog.ProcDate BETWEEN {} AND {} AND procedurelog.ProcStatus=2 ",
                    if opt == 3 { "procedurecode.ProcCode," } else { "" },
                    if ce { "LEFT JOIN clinic ON clinic.ClinicNum=procedurelog.ClinicNum " } else { "" },
                    d(start),
                    d(end)
                );
                sql += &if ce { format!("{} ORDER BY clinic.Description,procedurelog.ProcDate,patient.LName,patient.FName", where_clin("procedurelog")) } else { "ORDER BY procedurelog.ProcDate,patient.LName,patient.FName".to_string() };
                let mut cols = vec![qc("Date", 85.0, Kind::Date("d")), qc("Provider", 180.0, Kind::Str)];
                if opt == 3 {
                    cols.push(qc("Code", 75.0, Kind::Str));
                }
                cols.extend([qc("Patient", 220.0, Kind::Str), qc("Fee", 200.0, Kind::Num("n"))]);
                let fee = cols.len() - 1;
                (sql, cols, vec![("Total Broken Appointment Fees:", fee, true), ("Total Broken Appointments:", fee, false)])
            }
            BrokenBy::Adjustments => {
                let wp = if nums.is_empty() { String::new() } else { format!(" AND adjustment.ProvNum IN ({}) ", j(&nums)) };
                let mut sql = format!(
                    "SELECT adjustment.AdjDate AdjDate,provider.Abbr Provider,CONCAT(patient.LName,', ',patient.FName) Patient,adjustment.AdjAmt AdjAmt,adjustment.AdjNote AdjNote {clin_col}                    FROM adjustment INNER JOIN patient ON patient.PatNum=adjustment.PatNum INNER JOIN provider ON provider.ProvNum=adjustment.ProvNum {wp}{}                    WHERE adjustment.AdjDate BETWEEN {} AND {} {}",
                    if ce { "LEFT JOIN clinic ON clinic.ClinicNum=adjustment.ClinicNum " } else { "" },
                    d(start),
                    d(end),
                    if adj_types.is_empty() { String::new() } else { format!("AND adjustment.AdjType IN({}) ", j(adj_types)) }
                );
                sql += &if ce { format!("{} ORDER BY clinic.Description,adjustment.AdjDate,patient.LName,patient.FName", where_clin("adjustment")) } else { "ORDER BY adjustment.AdjDate,patient.LName,patient.FName".to_string() };
                let cols = vec![qc("Date", 85.0, Kind::Date("d")), qc("Provider", 100.0, Kind::Str), qc("Patient", 220.0, Kind::Str), qc("Amount", 80.0, Kind::Num("n")), qc("Note", 300.0, Kind::Str)];
                (sql, cols, vec![("Total Broken Appointment Adjustment Amount:", 3, true), ("Total Broken Appointments:", 3, false)])
            }
            BrokenBy::AptStatus => {
                let wp = if nums.is_empty() { String::new() } else { format!(" AND (appointment.ProvNum IN ({p}) OR appointment.ProvHyg IN ({p})) ", p = j(&nums)) };
                let mut sql = format!(
                    "SELECT DATE_FORMAT(appointment.AptDateTime,'%m/%d/%Y %H:%i:%s') AptDateTime, CONCAT(patient.LName,', ',patient.FName) Patient,doctor.Abbr Doctor,hygienist.Abbr Hygienist,                     appointment.IsHygiene IsHygieneApt {clin_col}FROM appointment INNER JOIN patient ON appointment.PatNum=patient.PatNum LEFT JOIN provider doctor ON doctor.ProvNum=appointment.ProvNum                     LEFT JOIN provider hygienist ON hygienist.ProvNum=appointment.ProvHyg {}WHERE DATE(appointment.AptDateTime) BETWEEN {} AND {} AND appointment.AptStatus=5 {wp}",
                    if ce { "LEFT JOIN clinic ON clinic.ClinicNum=appointment.ClinicNum " } else { "" },
                    d(start),
                    d(end)
                );
                sql += &if ce { format!("{} ORDER BY clinic.Description,appointment.AptDateTime,patient.LName,patient.FName", where_clin("appointment")) } else { "                    ORDER BY appointment.AptDateTime,patient.LName,patient.FName ".to_string() };
                let cols = vec![qc("AptDate", 85.0, Kind::Date("d")), qc("Patient", 220.0, Kind::Str), qc("Doctor", 165.0, Kind::Str), qc("Hygienist", 165.0, Kind::Str), qc("IsHyg", 50.0, Kind::Bool)];
                (sql, cols, vec![("Total Broken Appointments:", 0, false)])
            }
        };
        let rows = self.db.rows(&sql, ())?;
        let desc = match by {
            BrokenBy::Procs(2) => "By ADA Code D9987".to_string(),
            BrokenBy::Procs(3) => "By ADA Code D9986 or D9987".to_string(),
            BrokenBy::Procs(_) => "By ADA Code D9986".to_string(),
            BrokenBy::Adjustments => "By Broken Appointment Adjustment".to_string(),
            BrokenBy::AptStatus => "By Appointment Status".to_string(),
        };
        let sub_provs = match provs {
            None => "All Providers".to_string(),
            Some(ix) => ix.iter().map(|i| plist[*i].abbr.clone()).collect::<Vec<_>>().join(", "),
        };
        let mut out = ReportOutput { title: "Broken Appointments".into(), subtitles: vec![desc, sub_provs, if ce { clinics.subtitle("All Clinics") } else { String::new() }], ..Default::default() };
        let title = format!("Date: {}", self.rl_today_text());
        let tables = if ce {
            let ci = rows.first().map_or(0, |r| r.len() - 1);
            let keys: Vec<String> = rows.iter().map(|r| raw(&r[ci])).collect();
            qtables_split(&title, &cols, &rows, &keys)
        } else {
            qtable(&title, &cols, &rows).into_iter().collect()
        };
        let mut sums = vec![];
        if !tables.is_empty() {
            out.tables.extend(tables);
            // The group summaries: the column's values summed (currency) or counted.
            for (label, col, sum) in summaries {
                let v = if sum { crate::format::currency(rows.iter().map(|r| pin_double(&raw(&r[col]))).sum()) } else { rows.len().to_string() };
                out.footer.push(format!("{label} {v}"));
                sums.push((label, v));
            }
        }
        // Tahoma 17 bold title, Tahoma 11 bold sub-titles, Tahoma 10 columns and page number, the summaries Tahoma 10
        // bold 10 lower, under the last column (IsHyg is centered).
        use crate::report_complex::Font;
        let mut lp = ListPrint::new("Broken Appointments", &["Report Description", "Providers", "Clinics"]);
        lp.subs = lp.subs.into_iter().map(|(n, _)| (n, Font::tahoma(11.0, true))).collect();
        lp.col_font = Font::tahoma(10.0, false);
        lp.page_num = Some(Font::tahoma(10.0, false));
        let (last, field) = match by {
            BrokenBy::Procs(_) => ("Fee", "ProcFee"),
            BrokenBy::Adjustments => ("Amount", "AdjAmt"),
            BrokenBy::AptStatus => ("IsHyg", "AptDateTime"),
        };
        let bold = Font::tahoma(10.0, true);
        out.layout = Some(list_layout(&out, &cols, &lp, |q, _| {
            if last == "IsHyg" {
                q.set_detail_align("IsHyg", crate::report_complex::MIDDLE_CENTER);
            }
            for (label, v) in &sums {
                q.add_group_summary(label, last, field, v, &bold, 0, 10);
            }
        }));
        Ok(out)
    }

    // ---------------------------------------------------------------- Referral Analysis
    /// `provs`: None for All.
    pub fn rpt_referral_analysis(&mut self, from: &str, to: &str, provs: Option<&[usize]>, address: bool, landscape: bool, new_pats: bool) -> Result<ReportOutput> {
        let ok = |t: &str| t.trim().is_empty() || crate::format::parse_short_date(t).is_some();
        if !ok(from) || !ok(to) {
            return fail("Please fix data entry errors first.");
        }
        if provs.is_some_and(|p| p.is_empty()) {
            return fail("At least one provider must be selected.");
        }
        let df = crate::format::parse_short_date(from).unwrap_or(cd_model::table::MIN_DATE);
        let dt = crate::format::parse_short_date(to).unwrap_or(cd_model::table::MIN_DATE);
        if dt < df {
            return fail("To date cannot be before From date.");
        }
        let plist = self.rl_providers()?;
        // "All" selects every provider, after which the subtitle is no longer "All Providers".
        let ix: Vec<usize> = match provs {
            None => (0..plist.len()).collect(),
            Some(v) => v.to_vec(),
        };
        let nums: Vec<i64> = ix.iter().map(|i| plist[*i].prov_num).collect();
        let d = |x: NaiveDate| x.format("'%Y-%m-%d'").to_string();
        let wp = if nums.is_empty() { String::new() } else { format!(" AND procedurelog.ProvNum IN({}) ", nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")) };
        let mut sql = "SELECT referral.LName,referral.FName, COUNT(DISTINCT attach.PatNum) AS HowMany, SUM(procs.HowMuch) AS '$HowMuch'".to_string();
        if address {
            sql += ",referral.Title,referral.Address,referral.Address2,referral.City,referral.ST,referral.Zip,definition.ItemName AS Specialty";
        }
        sql += " FROM referral INNER JOIN( SELECT refattach.ReferralNum, refattach.PatNum FROM refattach WHERE refattach.RefType=1 GROUP BY refattach.PatNum, refattach.ReferralNum) attach ON attach.ReferralNum = referral.ReferralNum ";
        sql += "INNER JOIN(SELECT PatNum, SUM(";
        if new_pats {
            sql += &format!("CASE WHEN procedurelog.ProcDate BETWEEN {} AND {} THEN ", d(df), d(dt));
        }
        sql += "procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits) ";
        if new_pats {
            sql += "END";
        }
        sql += &format!(") AS 'HowMuch' FROM procedurelog INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum AND ProcCode NOT IN ('D9986','D9987') WHERE ProcStatus=2 {wp}");
        if !new_pats {
            sql += &format!(" AND procedurelog.ProcDate BETWEEN {} AND {}", d(df), d(dt));
        }
        sql += "GROUP BY PatNum ";
        if new_pats {
            sql += &format!("HAVING MIN(ProcDate) BETWEEN {} AND {}", d(df), d(dt));
        }
        sql += ") procs ON procs.PatNum = attach.PatNum ";
        if address {
            sql += " LEFT JOIN definition ON referral.Specialty=definition.DefNum";
        }
        sql += " GROUP BY referral.ReferralNum ORDER BY HowMany Desc";
        let rows = self.db.rows(&sql, ())?;
        let mut cols = vec![qc("Last Name", 100.0, Kind::Str), qc("First Name", 100.0, Kind::Str), qc("Count", 40.0, Kind::Int), qc("Production", 75.0, Kind::Num("n"))];
        if address {
            cols.push(qc("Title", 40.0, Kind::Str));
            if landscape {
                cols.extend([qc("Address", 160.0, Kind::Str), qc("Add2", 140.0, Kind::Str), qc("City", 90.0, Kind::Str)]);
            } else {
                cols.extend([qc("Address", 140.0, Kind::Str), qc("Add2", 80.0, Kind::Str), qc("City", 70.0, Kind::Str)]);
            }
            cols.push(qc("State", 40.0, Kind::Str));
            cols.push(qc("Zip", 70.0, Kind::Str));
            cols.push(qc("Specialty", if landscape { 90.0 } else { 60.0 }, Kind::Str));
        }
        let sub = if ix.len() == 1 { format!("Prov: {}", self.rl_prov_long_desc(&plist[ix[0]].clone())?) } else { ix.iter().map(|i| plist[*i].abbr.clone()).collect::<Vec<_>>().join(", ") };
        let mut out = ReportOutput {
            title: "Referral Analysis".into(),
            subtitles: vec![self.rl_practice_title()?, format!("{} - {}", short_date_raw(df), short_date_raw(dt)), sub],
            ..Default::default()
        };
        let title = format!("Date: {}", self.rl_today_text());
        out.tables.extend(qtable(&title, &cols, &rows));
        let mut lp = ListPrint::new("Referral Analysis", &["PracticeTitle", "Date SubTitle", "Provider SubTitle"]);
        lp.landscape = landscape;
        out.layout = Some(list_layout(&out, &cols, &lp, |q, _| q.set_detail_align("Production", crate::report_complex::MIDDLE_RIGHT)));
        Ok(out)
    }

    // ---------------------------------------------------------------- Hidden Payment Splits
    /// The lists: providers ("No Provider" first) and the hidden unearned types.
    pub fn rpt_hidden_lists(&mut self) -> Result<(Vec<Provider>, Vec<Def>)> {
        let mut p = vec![Provider { prov_num: 0, abbr: "No Provider".into(), ..Default::default() }];
        p.extend(self.rl_providers()?);
        let t = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::PaySplitUnearnedType.0,))?.into_iter().filter(|d| !d.item_value.is_empty()).collect();
        Ok((p, t))
    }

    pub fn rpt_hidden_splits(&mut self, from: NaiveDate, to: NaiveDate, provs: Option<&[usize]>, types: Option<&[usize]>, clinics: &crate::clinics_reports::ClinicPick) -> Result<ReportOutput> {
        if provs.is_some_and(|p| p.is_empty()) {
            return fail("At least one provider must be selected.");
        }
        if types.is_some_and(|p| p.is_empty()) {
            return fail("At least one unearned type must be selected.");
        }
        if clinics.enabled && !clinics.all && clinics.sel.is_empty() {
            return fail("At least one clinic must be selected.");
        }
        let ce = clinics.enabled;
        let clinic_nums = clinics.row_nums();
        let (plist, tlist) = self.rpt_hidden_lists()?;
        let (pn, sp): (Vec<i64>, String) = match provs {
            None => (plist.iter().map(|p| p.prov_num).collect(), "All Providers".into()),
            Some(ix) => (ix.iter().map(|i| plist[*i].prov_num).collect(), ix.iter().map(|i| plist[*i].abbr.clone()).collect::<Vec<_>>().join(", ")),
        };
        let (tn, st): (Vec<i64>, String) = match types {
            None => (tlist.iter().map(|d| d.def_num).collect(), "All Hidden Unearned".into()),
            Some(ix) => (ix.iter().map(|i| tlist[*i].def_num).collect(), ix.iter().map(|i| tlist[*i].item_name.clone()).collect::<Vec<_>>().join(", ")),
        };
        let j = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut sql = format!(
            "SELECT paysplit.DatePay, CONCAT(patient.LName,', ',patient.FName),COALESCE(provider.Abbr,'') Abbr,{}COALESCE(procedurecode.ProcCode,'') ProcCode,             COALESCE(procedurecode.Descript,'') Descript,paysplit.SplitAmt FROM paysplit INNER JOIN definition ON definition.DefNum=paysplit.UnearnedType AND definition.ItemValue!=''             INNER JOIN patient ON patient.PatNum=paysplit.PatNum LEFT JOIN procedurelog ON procedurelog.ProcNum=paysplit.ProcNum LEFT JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum             LEFT JOIN provider ON provider.ProvNum=paysplit.ProvNum LEFT JOIN clinic ON clinic.ClinicNum=paysplit.ClinicNum WHERE paysplit.ProvNum IN ({}) ",
            if ce { "IF(clinic.IsHidden=0,clinic.Abbr,CONCAT(clinic.Abbr,'(hidden)'))," } else { "" },
            j(&pn)
        );
        if !tn.is_empty() {
            sql += &format!("AND paysplit.UnearnedType IN ({}) ", j(&tn));
        }
        sql += &format!("AND paysplit.DatePay>={} AND paysplit.DatePay<={} ", from.format("'%Y-%m-%d 00:00:00'"), to.format("'%Y-%m-%d 23:59:59'"));
        if !clinic_nums.is_empty() {
            sql += &format!("AND paysplit.ClinicNum IN ({}) ", j(&clinic_nums));
        }
        sql += "ORDER BY paysplit.DatePay,patient.LName,patient.FName";
        // Db.GetTable reads it over the text protocol; rows tied on the order come back in that order.
        let rows = self.db.rows_text(&sql)?;
        let mut cols = vec![qc("Date", 90.0, Kind::Date("d")), qc("Patient", 140.0, Kind::Str), qc("Provider", 90.0, Kind::Str)];
        if ce {
            cols.push(qc("Clinic", 50.0, Kind::Str));
        }
        cols.extend([qc("Code", 65.0, Kind::Str), qc("Description", 220.0, Kind::Str), qc("Amount", 80.0, Kind::Num("n"))]);
        let mut subtitles = vec![self.rl_practice_title()?, sp, st];
        if ce {
            subtitles.push(clinics.subtitle("All Clinics (includes hidden)"));
        }
        let mut out = ReportOutput { title: "Hidden Payment Splits".into(), subtitles, ..Default::default() };
        out.tables.extend(qtable("Hidden PaySplits", &cols, &rows));
        let lp = ListPrint::new("Hidden Payment Splits", &["PracTitle", "Providers", "UnearnedTypes", "Clinics"]);
        out.layout = Some(list_layout(&out, &cols, &lp, |_, _| {}));
        Ok(out)
    }
}

/// Patient statuses offered (all but Deleted), with their enum values.
pub const PATIENT_STATUSES: [(i64, &str); 6] = [(0, "Patient"), (1, "NonPatient"), (2, "Inactive"), (3, "Archived"), (5, "Deceased"), (6, "Prospective")];
