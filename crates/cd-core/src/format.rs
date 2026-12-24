//! Text as the original program shows it, in its US English form (the en-US culture).
use cd_model::table::MIN_DATE;
use chrono::{Datelike, NaiveDate, NaiveDateTime};

/// ToShortDateString: 1/5/2026. Blank for "no date", as most windows show it.
pub fn short_date(d: NaiveDate) -> String {
    if d.year() < 1880 {
        return String::new();
    }
    d.format("%-m/%-d/%Y").to_string()
}

/// DateTime.ToShortDateString() as it is, so the empty date shows as 1/1/0001 (in log entries).
pub fn short_date_raw(d: NaiveDate) -> String {
    d.format("%-m/%-d/%Y").to_string()
}

/// Reads a short date as typed: 12/23/2026, 12-23-2026 or 12/23/26.
pub fn parse_short_date(text: &str) -> Option<NaiveDate> {
    let t = text.trim().replace('-', "/");
    let parts: Vec<&str> = t.split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let (m, d, mut y): (u32, u32, i32) = (parts[0].parse().ok()?, parts[1].parse().ok()?, parts[2].parse().ok()?);
    if parts[2].len() <= 2 {
        y += 2000;
    }
    NaiveDate::from_ymd_opt(y, m, d)
}

/// A date as the database or a preference keeps it (PIn.Date): 2026-12-23, with or without a time, or a short date.
pub fn parse_db_date(text: &str) -> Option<NaiveDate> {
    let t = text.trim();
    NaiveDate::parse_from_str(t, "%Y-%m-%d")
        .ok()
        .or_else(|| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S").ok().map(|d| d.date()))
        .or_else(|| parse_short_date(t.split(' ').next().unwrap_or("")))
}

/// ToShortTimeString: 5:31 PM.
pub fn short_time(t: NaiveDateTime) -> String {
    t.format("%-I:%M %p").to_string()
}

/// DateTime.ToString() in en-US: "12/23/2026 6:32:16 PM".
pub fn date_time(t: NaiveDateTime) -> String {
    format!("{} {}", t.format("%-m/%-d/%Y"), t.format("%-I:%M:%S %p"))
}

/// DateTime.Parse in en-US for what people type: a date (M/D/YYYY or YYYY-MM-DD) optionally followed by a time
/// (h:mm, h:mm:ss, with or without AM/PM). A date alone is midnight.
pub fn parse_date_time(text: &str) -> Option<NaiveDateTime> {
    let t = text.trim();
    let (d, rest) = match t.split_once(' ') {
        Some((d, r)) => (d, r.trim()),
        None => (t, ""),
    };
    let date = parse_short_date(d).or_else(|| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())?;
    if rest.is_empty() {
        return date.and_hms_opt(0, 0, 0);
    }
    let up = rest.to_uppercase();
    let (clock, ampm) = if let Some(c) = up.strip_suffix("PM") {
        (c.trim().to_string(), Some(true))
    } else if let Some(c) = up.strip_suffix("AM") {
        (c.trim().to_string(), Some(false))
    } else {
        (up.clone(), None)
    };
    let parts: Vec<&str> = clock.split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut h: u32 = parts[0].trim().parse().ok()?;
    let m: u32 = parts.get(1).map_or(Some(0), |x| x.trim().parse().ok())?;
    let sec: u32 = parts.get(2).map_or(Some(0), |x| x.trim().parse().ok())?;
    if parts.len() == 1 && ampm.is_none() {
        return None;
    }
    match ampm {
        Some(pm) => {
            if h == 0 || h > 12 {
                return None;
            }
            if h == 12 {
                h = 0;
            }
            if pm {
                h += 12;
            }
        }
        None => {}
    }
    date.and_hms_opt(h, m, sec)
}

/// ToString("c"): $1,234.56, negative ($1,234.56).
pub fn currency(x: f64) -> String {
    money(x, 2)
}

/// ToString("c0"): $1,235.
pub fn currency0(x: f64) -> String {
    money(x, 0)
}

fn money(x: f64, decimals: usize) -> String {
    let text = format!("{:.*}", decimals, round_half_away(x.abs(), decimals));
    let (whole, frac) = text.split_once('.').map_or((text.as_str(), ""), |(w, f)| (w, f));
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let body = if frac.is_empty() { format!("${grouped}") } else { format!("${grouped}.{frac}") };
    let is_zero = body.trim_start_matches('$').chars().all(|c| matches!(c, '0' | ',' | '.'));
    if x < 0.0 && !is_zero { format!("({body})") } else { body }
}

/// .NET's formatting rounds halves away from zero.
fn round_half_away(x: f64, decimals: usize) -> f64 {
    let p = 10f64.powi(decimals as i32);
    (x * p + 1e-9).round() / p
}

/// Patients.GetNameLF: Last, 'Preferred' First M.
pub fn name_lf(last: &str, first: &str, preferred: &str, middle: &str) -> String {
    let mut s = last.to_string();
    if !first.is_empty() || !middle.is_empty() || !preferred.is_empty() {
        s.push(',');
    }
    if !preferred.is_empty() {
        s += &format!(" '{preferred}'");
    }
    for part in [first, middle] {
        if !part.is_empty() {
            space(&mut s);
            s += part;
        }
    }
    s
}

/// Patients.GetNameFL: First 'Preferred' M Last.
pub fn name_fl(last: &str, first: &str, preferred: &str, middle: &str) -> String {
    let mut s = first.to_string();
    if !preferred.trim().is_empty() {
        space(&mut s);
        s += &format!("'{preferred}'");
    }
    if !middle.trim().is_empty() {
        space(&mut s);
        s += middle;
    }
    space(&mut s);
    s + last
}

/// Patients.GetNameFirst: First 'Preferred'.
pub fn name_first(first: &str, preferred: &str) -> String {
    if preferred.is_empty() { first.to_string() } else { format!("{first} '{preferred}'") }
}

fn space(s: &mut String) {
    if !s.is_empty() && !s.ends_with(' ') {
        s.push(' ');
    }
}

pub fn patient_lf(p: &cd_model::Patient) -> String {
    name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)
}
pub fn patient_fl(p: &cd_model::Patient) -> String {
    name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)
}

/// PatientLogic.DateToAgeString: "34", or "4y 3m" under 18. Measured at `until` when it is set (a date of death).
pub fn age_string(birth: NaiveDate, until: NaiveDate, today: NaiveDate) -> String {
    if birth.year() < 1880 {
        return String::new();
    }
    let date = if until.year() < 1880 { today } else { until };
    if date < birth {
        return String::new();
    }
    let (bm, bd, m, d) = (birth.month() as i32, birth.day(), date.month() as i32, date.day());
    let dy = date.year() - birth.year();
    let (years, months) = if bm < m {
        (dy, if bd <= d { m - bm } else { m - bm - 1 })
    } else if bm == m {
        if bd <= d { (dy, 0) } else { (dy - 1, 11) }
    } else {
        (dy - 1, if bd <= d { 12 - (bm - m) } else { 12 - (bm - m) - 1 })
    };
    if years < 18 { format!("{years}y {months}m") } else { years.to_string() }
}

/// A recall interval packs days, weeks, months and years into one byte each. Text like 1y3m1w1d.
pub fn interval(packed: i32) -> String {
    let b = packed as u32;
    let mut s = String::new();
    for (value, unit) in [(b >> 24 & 255, "y"), (b >> 16 & 255, "m"), (b >> 8 & 255, "w"), (b & 255, "d")] {
        if value > 0 {
            s += &format!("{value}{unit}");
        }
    }
    s
}

/// Adds an interval to a date, years first, as DateTime + Interval does.
pub fn add_interval(d: NaiveDate, packed: i32) -> NaiveDate {
    let b = packed as u32;
    let months = (b >> 24 & 255) * 12 + (b >> 16 & 255);
    let d = d.checked_add_months(chrono::Months::new(months)).unwrap_or(d);
    d + chrono::TimeDelta::days(((b >> 8 & 255) * 7 + (b & 255)) as i64)
}

pub fn is_min(d: NaiveDate) -> bool {
    d.year() < 1880 || d == MIN_DATE
}

/// Patients.SSNFormatHelper: masked to the last four, and as 123-45-6789 for nine digits.
pub fn ssn(ssn: &str, mask: bool) -> String {
    if ssn.chars().count() <= 4 {
        return ssn.to_string();
    }
    let chars: Vec<char> = ssn.chars().collect();
    let mut s: String = if mask {
        let keep: String = chars[chars.len() - 4..].iter().collect();
        format!("{}{keep}", "x".repeat(chars.len() - 4))
    } else {
        ssn.to_string()
    };
    if s.chars().count() == 9 && ssn.chars().all(|c| c.is_ascii_digit()) {
        s = format!("{}-{}-{}", &s[0..3], &s[3..5], &s[5..9]);
    }
    s
}

/// Patients.DOBFormatHelper.
pub fn birthdate(d: NaiveDate, mask: bool) -> String {
    let s = short_date(d);
    if mask { s.chars().map(|c| if c.is_ascii_digit() { 'x' } else { c }).collect() } else { s }
}

/// Names of the ISO 639-2 language codes stored in patient.Language.
pub fn language(code: &str) -> String {
    const NAMES: &[(&str, &str)] = &[
        ("eng", "English"), ("spa", "Spanish"), ("fra", "French"), ("fre", "French"), ("deu", "German"), ("ger", "German"),
        ("ita", "Italian"), ("por", "Portuguese"), ("rus", "Russian"), ("zho", "Chinese"), ("chi", "Chinese"), ("jpn", "Japanese"),
        ("kor", "Korean"), ("vie", "Vietnamese"), ("ara", "Arabic"), ("hin", "Hindi"), ("tgl", "Tagalog"), ("fil", "Filipino"),
        ("pol", "Polish"), ("ukr", "Ukrainian"), ("fas", "Persian"), ("per", "Persian"), ("heb", "Hebrew"), ("nld", "Dutch"),
        ("dut", "Dutch"), ("swe", "Swedish"), ("nor", "Norwegian"), ("dan", "Danish"), ("fin", "Finnish"), ("ell", "Greek"),
        ("gre", "Greek"), ("tur", "Turkish"), ("hmn", "Hmong"), ("som", "Somali"), ("amh", "Amharic"), ("hat", "Haitian"),
        ("urd", "Urdu"), ("ben", "Bangla"), ("pan", "Punjabi"), ("guj", "Gujarati"), ("tam", "Tamil"), ("tel", "Telugu"),
        ("khm", "Khmer"), ("lao", "Lao"), ("tha", "Thai"), ("ind", "Indonesian"), ("msa", "Malay"), ("may", "Malay"),
        ("ron", "Romanian"), ("rum", "Romanian"), ("hun", "Hungarian"), ("ces", "Czech"), ("cze", "Czech"), ("srp", "Serbian"),
        ("hrv", "Croatian"), ("bos", "Bosnian"), ("bul", "Bulgarian"), ("alb", "Albanian"), ("sqi", "Albanian"), ("arm", "Armenian"),
        ("hye", "Armenian"), ("nav", "Navajo"), ("yid", "Yiddish"), ("swa", "Kiswahili"), ("yor", "Yoruba"), ("ibo", "Igbo"),
    ];
    NAMES.iter().find(|(c, _)| c.eq_ignore_ascii_case(code)).map_or_else(|| code.to_string(), |(_, n)| n.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    #[test]
    fn texts() {
        assert_eq!(short_date(d(2026, 1, 5)), "1/5/2026");
        assert_eq!(currency(1234.5), "$1,234.50");
        assert_eq!(currency(-5.0), "($5.00)");
        assert_eq!(currency0(1500.0), "$1,500");
        assert_eq!(currency0(1234567.5), "$1,234,568");
        assert_eq!(name_lf("Zarren", "Bob", "", ""), "Zarren, Bob");
        assert_eq!(name_lf("Doe", "Jane", "JJ", "Q"), "Doe, 'JJ' Jane Q");
        assert_eq!(name_fl("Doe", "Jane", "JJ", "Q"), "Jane 'JJ' Q Doe");
        assert_eq!(interval(393216), "6m");
        assert_eq!(add_interval(d(2009, 4, 30), 393216), d(2009, 10, 30));
        assert_eq!(ssn("123456789", true), "xxx-xx-6789");
        assert_eq!(ssn("123456789", false), "123-45-6789");
        assert_eq!(birthdate(d(1951, 6, 9), true), "x/x/xxxx");
        assert_eq!(language("eng"), "English");
    }
    #[test]
    fn ages() {
        let today = d(2026, 12, 22);
        assert_eq!(age_string(d(1951, 6, 9), MIN_DATE, today), "75");
        assert_eq!(age_string(d(2020, 12, 23), MIN_DATE, today), "5y 11m");
        assert_eq!(age_string(d(2020, 12, 22), MIN_DATE, today), "6y 0m");
        assert_eq!(age_string(d(2010, 1, 1), d(2015, 3, 1), today), "5y 2m");
        assert_eq!(age_string(MIN_DATE, MIN_DATE, today), "");
    }
}

/// Math.Round((decimal)value, 2): the double first becomes a decimal of 15 significant digits, then rounds half to even.
pub fn round_money(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        // Never -0: decimal has no negative zero.
        return value + 0.0;
    }
    // 15 significant digits, as the conversion to decimal keeps.
    let s = format!("{:.14e}", value.abs());
    let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: i128 = mantissa.replace('.', "").parse().unwrap_or(0); // 15 digits, value = digits * 10^(exp-14)
    // Cents = digits * 10^(exp-14+2).
    let shift = exp - 14 + 2;
    let cents = if shift >= 0 {
        digits * 10i128.pow(shift as u32)
    } else if shift < -30 {
        0
    } else {
        let div = 10i128.pow((-shift) as u32);
        let (q, r) = (digits / div, digits % div);
        let twice = r * 2;
        if twice > div || (twice == div && q % 2 == 1) { q + 1 } else { q }
    };
    let out = cents as f64 / 100.0;
    (if value < 0.0 { -out } else { out }) + 0.0
}

/// C#'s String.Compare for procedure codes (culture-aware): letters compare without case first.
pub fn compare_codes(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}
