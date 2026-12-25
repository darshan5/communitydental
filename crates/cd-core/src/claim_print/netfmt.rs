//! .NET's custom date and decimal formats, as claim form items give them (FormatString).
use chrono::{Datelike, NaiveDate};

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// DateTime.ToShortDateString (en-US): M/d/yyyy.
pub fn short(d: NaiveDate) -> String {
    format!("{}/{}/{:04}", d.month(), d.day(), d.year())
}

/// DateTime.ToString(format) for a date at midnight (en-US): a one-letter format is a standard one, anything else is
/// read as a custom format (d, dd, ddd, dddd, M, MM, MMM, MMMM, y, yy, yyy, yyyy, the time parts as zero, quotes and
/// backslashes for literal text).
pub fn date(d: NaiveDate, fmt: &str) -> String {
    if fmt.is_empty() {
        return format!("{} 12:00:00 AM", short(d));
    }
    if fmt.chars().count() == 1 {
        return match fmt {
            "d" => short(d),
            "D" => format!("{}, {} {}, {:04}", DAYS[d.weekday().num_days_from_monday() as usize], MONTHS[d.month0() as usize], d.day(), d.year()),
            "M" | "m" => format!("{} {}", MONTHS[d.month0() as usize], d.day()),
            "Y" | "y" => format!("{} {:04}", MONTHS[d.month0() as usize], d.year()),
            "s" => format!("{:04}-{:02}-{:02}T00:00:00", d.year(), d.month(), d.day()),
            "u" => format!("{:04}-{:02}-{:02} 00:00:00Z", d.year(), d.month(), d.day()),
            "t" => "12:00 AM".into(),
            "T" => "12:00:00 AM".into(),
            "f" => format!("{}, {} {}, {:04} 12:00 AM", DAYS[d.weekday().num_days_from_monday() as usize], MONTHS[d.month0() as usize], d.day(), d.year()),
            "g" => format!("{} 12:00 AM", short(d)),
            "G" => format!("{} 12:00:00 AM", short(d)),
            // Other letters throw a FormatException in .NET; the claim form would not print.
            _ => short(d),
        };
    }
    let c: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let run = c[i..].iter().take_while(|x| **x == ch).count();
        match ch {
            'd' => {
                out += &match run {
                    1 => d.day().to_string(),
                    2 => format!("{:02}", d.day()),
                    3 => DAYS[d.weekday().num_days_from_monday() as usize][..3].to_string(),
                    _ => DAYS[d.weekday().num_days_from_monday() as usize].to_string(),
                };
                i += run;
            }
            'M' => {
                out += &match run {
                    1 => d.month().to_string(),
                    2 => format!("{:02}", d.month()),
                    3 => MONTHS[d.month0() as usize][..3].to_string(),
                    _ => MONTHS[d.month0() as usize].to_string(),
                };
                i += run;
            }
            'y' => {
                let y = d.year();
                out += &match run {
                    1 => (y % 100).to_string(),
                    2 => format!("{:02}", y % 100),
                    n => format!("{:0width$}", y, width = n),
                };
                i += run;
            }
            'h' => {
                out += if run == 1 { "12" } else { "12" };
                i += run;
            }
            'H' | 'm' | 's' => {
                out += if run == 1 { "0" } else { "00" };
                i += run;
            }
            'f' | 'F' => {
                if ch == 'f' {
                    out += &"0".repeat(run);
                }
                i += run;
            }
            't' => {
                out += if run == 1 { "A" } else { "AM" };
                i += run;
            }
            'z' | 'K' | 'g' => {
                i += run;
            }
            '/' => {
                out.push('/');
                i += 1;
            }
            ':' => {
                out.push(':');
                i += 1;
            }
            '\'' | '"' => {
                let mut j = i + 1;
                while j < c.len() && c[j] != ch {
                    out.push(c[j]);
                    j += 1;
                }
                i = j + 1;
            }
            '\\' => {
                if i + 1 < c.len() {
                    out.push(c[i + 1]);
                }
                i += 2;
            }
            '%' => {
                i += 1;
            }
            _ => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

fn round_away(x: f64, places: usize) -> f64 {
    let p = 10f64.powi(places as i32);
    let y = (x.abs() * p + 1e-9).round() / p;
    if x < 0.0 { -y } else { y }
}

/// ((decimal)x).ToString(format) for the formats claim forms use: F (two places), Fn, N/Nn (grouped), C, and custom
/// patterns made of 0, #, comma and a point.
pub fn decimal(x: f64, fmt: &str) -> String {
    let first = fmt.chars().next().unwrap_or('F');
    let places = |default: usize| fmt[1..].parse::<usize>().unwrap_or(default);
    match first {
        'F' | 'f' if fmt.len() == 1 || fmt[1..].chars().all(|c| c.is_ascii_digit()) => format!("{:.*}", places(2), round_away(x, places(2))),
        'N' | 'n' if fmt.len() == 1 || fmt[1..].chars().all(|c| c.is_ascii_digit()) => group(x, places(2), true),
        'C' | 'c' if fmt.len() == 1 || fmt[1..].chars().all(|c| c.is_ascii_digit()) => {
            let body = group(x.abs(), places(2), true);
            if round_away(x, places(2)) < 0.0 { format!("(${body})") } else { format!("${body}") }
        }
        _ => custom(x, fmt),
    }
}

fn group(x: f64, places: usize, commas: bool) -> String {
    let text = format!("{:.*}", places, round_away(x.abs(), places));
    let (whole, frac) = text.split_once('.').unwrap_or((text.as_str(), ""));
    let mut g = String::new();
    for (i, c) in whole.chars().enumerate() {
        if commas && i > 0 && (whole.len() - i) % 3 == 0 {
            g.push(',');
        }
        g.push(c);
    }
    let body = if frac.is_empty() { g } else { format!("{g}.{frac}") };
    if x < 0.0 && round_away(x, places) != 0.0 { format!("-{body}") } else { body }
}

/// A custom numeric pattern: digits after the point from its 0s and #s, grouping when it has a comma before the point,
/// at least as many whole digits as its 0s before the point; other characters kept as written.
fn custom(x: f64, fmt: &str) -> String {
    let (int_part, frac_part) = fmt.split_once('.').unwrap_or((fmt, ""));
    let min_frac = frac_part.chars().filter(|c| *c == '0').count();
    let max_frac = frac_part.chars().filter(|c| *c == '0' || *c == '#').count();
    let commas = int_part.contains(',');
    let min_int = int_part.chars().filter(|c| *c == '0').count();
    let r = round_away(x, max_frac);
    let mut text = format!("{:.*}", max_frac, r.abs());
    if max_frac > min_frac {
        while text.contains('.') && text.ends_with('0') && text.split('.').nth(1).map_or(0, str::len) > min_frac {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    let (whole, frac) = text.split_once('.').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((text.clone(), String::new()));
    let mut whole = if whole == "0" && min_int == 0 { String::new() } else { whole };
    while whole.len() < min_int {
        whole.insert(0, '0');
    }
    if commas {
        let mut g = String::new();
        for (i, c) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i) % 3 == 0 {
                g.push(',');
            }
            g.push(c);
        }
        whole = g;
    }
    let prefix: String = int_part.chars().take_while(|c| !matches!(c, '0' | '#' | ',')).collect();
    let suffix: String = frac_part.chars().skip_while(|c| matches!(c, '0' | '#')).collect();
    let body = if frac.is_empty() { whole } else { format!("{whole}.{frac}") };
    let neg = r < 0.0;
    format!("{}{}{}{}", if neg { "-" } else { "" }, prefix, body, suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_amounts() {
        let d = NaiveDate::from_ymd_opt(2026, 3, 7).unwrap();
        assert_eq!(date(d, "MM/dd/yyyy"), "03/07/2026");
        assert_eq!(date(d, "MM    dd     yy"), "03    07     26");
        assert_eq!(date(d, "MM dd yy"), "03 07 26");
        assert_eq!(short(cd_model::table::MIN_DATE), "1/1/0001");
        assert_eq!(date(cd_model::table::MIN_DATE, "MM/dd/yy"), "01/01/01");
        assert_eq!(decimal(1234.5, "F"), "1234.50");
        assert_eq!(decimal(1234.5, "N"), "1,234.50");
        assert_eq!(decimal(0.005, "F"), "0.01");
        assert_eq!(decimal(12.3, "0.00"), "12.30");
    }
}
