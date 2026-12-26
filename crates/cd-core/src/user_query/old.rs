//! 24.3's older query window (FormQuery), which the Referrals - Raw and Patient Notes reports still use: its
//! human-readable table (FormQuery.MakeReadable), which differs in places from the User Query window's grid.
use super::*;

/// The old window's table: the column captions and each row's text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OldGrid {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Columns MakeReadable right-aligns (money).
    pub right: Vec<bool>,
}

/// The names of three patient enums, for the report builders' pick lists (value = position).
pub fn patient_status_names() -> Vec<&'static str> {
    PATIENT_STATUS.iter().map(|x| x.1).collect()
}
pub fn patient_gender_names() -> Vec<&'static str> {
    PATIENT_GENDER.iter().map(|x| x.1).collect()
}
pub fn patient_position_names() -> Vec<&'static str> {
    PATIENT_POSITION.iter().map(|x| x.1).collect()
}
pub fn referral_type_names() -> Vec<&'static str> {
    REFERRAL_TYPE.iter().map(|x| x.1).collect()
}

/// PIn.Long with exceptions: None where Convert.ToInt64 throws (the cell then keeps the text it had).
fn plong(s: &str) -> Option<i64> {
    if s.is_empty() {
        return Some(0);
    }
    let t = net_trim(s);
    t.strip_prefix('+').unwrap_or(t).parse().ok()
}

/// PIn.Date: MinValue when blank or unreadable.
fn pdate(s: &str, today: NaiveDate) -> NaiveDateTime {
    net_parse_date_time(s, today).unwrap_or_else(min_dt)
}

/// DateTime.ToString("t"): h:mm tt.
fn net_short_time(d: NaiveDateTime) -> String {
    let (pm, h12) = d.hour12();
    format!("{}:{:02} {}", h12, d.minute(), if pm { "PM" } else { "AM" })
}

/// PIn.Double(...).ToString("F").
fn money(s: &str) -> String {
    net_fixed(net_parse_double(s).unwrap_or(0.0), 2, false)
}

impl Session {
    /// ReportSimpleGrid.SubmitQuery (Reports.GetTable): the query as it is, no checks; an error reads as FormQuery
    /// shows it.
    pub fn old_query_run(&mut self, sql: &str) -> Result<QueryResult> {
        let t = self.db.table_text(sql).map_err(|e| Error(format!("Invalid Query: {}", db_message(&e))))?;
        Ok(QueryResult::from_table(&t))
    }

    /// FormQuery.FillForm: the table as it shows (human-readable or raw), and the UserQuery log entry with the
    /// window's query text at that moment (blank on the fill SubmitQuery makes before the reports set the text).
    pub fn old_query_fill(&mut self, r: &QueryResult, lk: &mut Lookups, human: bool, query: &str, log_text: &str) -> Result<OldGrid> {
        let g = if human { self.old_make_readable(r, lk, query)? } else { OldGrid { columns: r.columns.clone(), rows: r.rows.clone(), right: vec![false; r.columns.len()] } };
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::UserQuery, 0, log_text, 0)?;
        Ok(g)
    }

    /// FormQuery.MakeReadable. A conversion that throws leaves the cell as it came (its try/catch).
    pub fn old_make_readable(&mut self, r: &QueryResult, lk: &mut Lookups, query: &str) -> Result<OldGrid> {
        self.old_make_readable_ext(r, lk, query, true)
    }

    /// FormQuery.MakeReadable with doConvertPatNum (false: patient number columns are left as numbers).
    pub fn old_make_readable_ext(&mut self, r: &QueryResult, lk: &mut Lookups, query: &str, convert_patnum: bool) -> Result<OldGrid> {
        let today = lk.today;
        let mut right = vec![false; r.columns.len()];
        let mut rows = r.rows.clone();
        for (j, caption) in r.columns.iter().enumerate() {
            let col = caption.to_lowercase();
            for row in rows.iter_mut() {
                let s = row[j].clone();
                let out: Option<String> = if caption.starts_with('$') {
                    right[j] = true;
                    Some(money(&s))
                } else if col.starts_with("date") {
                    let d = pdate(&s, today);
                    Some(if d.year() < 1880 { String::new() } else { net_short_date(d) })
                } else {
                    match col.as_str() {
                        "isprosthesis" | "ispreventive" | "ishidden" | "isrecall" | "usedefaultfee" | "usedefaultcov" | "isdiscount" | "removetooth" | "setrecall" | "nobillins"
                        | "isprosth" | "ishygiene" | "issecondary" | "orpribool" | "orsecbool" | "issplit" | "ispreauth" | "isortho" | "releaseinfo" | "assignben" | "enabled"
                        | "issystem" | "usingtin" | "sigonfile" | "notperson" => {
                            let b = !(s.is_empty() || s == "0" || s.to_lowercase() == "false");
                            Some(if b { "True" } else { "False" }.to_string())
                        }
                        "adjdate" | "baldate" | "dateservice" | "datesent" | "datereceived" | "priordate" | "date" | "dateviewing" | "datecreated" | "dateeffective" | "dateterm"
                        | "paydate" | "procdate" | "rxdate" | "birthdate" | "monthyear" | "accidentdate" | "orthodate" | "checkdate" | "screendate" | "datedue" | "dateduecalc"
                        | "datefirstvisit" | "mydate" => Some(net_short_date(pdate(&s, today))),
                        "birthdateforage" => Some(crate::format::age_string(pdate(&s, today).date(), NaiveDate::from_ymd_opt(1, 1, 1).unwrap(), today)),
                        "aptdatetime" | "nextschedappt" | "starttime" | "stoptime" => {
                            let d = pdate(&s, today);
                            Some(format!("{}   {}", net_short_time(d), net_short_date(d)))
                        }
                        "adjevent" | "adjreg" | "adjotime" | "breaktime" | "temptotaltime" | "tempreghrs" | "tempovertime" => {
                            let t = if s.is_empty() { Some(0) } else { net_parse_time_span(&s) };
                            t.map(|t| {
                                if lk.time_decimal {
                                    net_fixed(t as f64 / 36_000_000_000.0, 2, true)
                                } else {
                                    let neg = t < 0;
                                    let a = t.unsigned_abs() / 10_000_000;
                                    let (h, m, sec) = (a / 3600, a / 60 % 60, a % 60);
                                    let sign = if neg { "-" } else { "" };
                                    if lk.time_seconds {
                                        format!("{sign}{h}:{m:02}:{sec:02}")
                                    } else {
                                        format!("{sign}{h}:{m:02}")
                                    }
                                }
                            })
                        }
                        x if RIGHT.contains(&x) => {
                            right[j] = true;
                            Some(money(&s))
                        }
                        "toothnum" => Some(if s.is_empty() { String::new() } else { crate::tooth_chart::display_graphic(&s, lk.nomenclature) }),
                        "adjtype" => plong(&s).map(|n| lk.def_name(1, n)),
                        "confirmed" => plong(&s).map(|n| lk.def_value_last(2, n)),
                        "dx" => plong(&s).map(|n| lk.def_name(16, n)),
                        "discounttype" => plong(&s).map(|n| lk.def_name(15, n)),
                        "doccategory" => plong(&s).map(|n| lk.def_name(18, n)),
                        "op" => plong(&s).map(|n| lk.ops.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap_or_default()),
                        "paytype" => plong(&s).map(|n| lk.def_name(10, n)),
                        "proccat" => plong(&s).map(|n| lk.def_name(11, n)),
                        "unschedstatus" | "recallstatus" => plong(&s).map(|n| lk.def_name(13, n)),
                        "billingtype" => plong(&s).map(|n| lk.def_name(4, n)),
                        x if PAT_COLS.contains(&x) && !convert_patnum => None,
                        x if PAT_COLS.contains(&x) => {
                            if lk.patients.is_none() {
                                let rows = self.db.rows_text("SELECT patnum,lname,fname,middlei,preferred FROM patient")?;
                                lk.patients = Some(
                                    rows.iter()
                                        .map(|x| (x[0].as_str().parse().unwrap_or(0), name_lf_net(Some(&x[1].as_str()), Some(&x[2].as_str()), Some(&x[4].as_str()), Some(&x[3].as_str()))))
                                        .collect(),
                                );
                            }
                            // A patient not in the list shows blank (Patients.GetLim finds none).
                            plong(&s).map(|n| lk.patients.as_ref().unwrap().get(&n).cloned().unwrap_or_default())
                        }
                        "plannum" | "priplannum" | "secplannum" => plong(&s).map(|n| lk.plan_carrier.get(&n).cloned().unwrap_or_default()),
                        "referralnum" => plong(&s).map(|n| match lk.referrals.get(&n) {
                            Some((l, f, m)) => format!("{l}, {f} {m}"),
                            None => String::new(),
                        }),
                        "aptstatus" => plong(&s).map(|n| enum_name(APPT_STATUS, n)),
                        "category" => plong(&s).map(|n| {
                            if query.to_lowercase().contains("displayfield") {
                                enum_name(DISPLAY_FIELD_CATEGORY, n)
                            } else {
                                enum_name(DEF_CAT, n)
                            }
                        }),
                        "renewmonth" => plong(&s).map(|n| enum_name(MONTH, n)),
                        "patstatus" => plong(&s).map(|n| enum_name(PATIENT_STATUS, n)),
                        "gender" => plong(&s).map(|n| enum_name(PATIENT_GENDER, n)),
                        "position" => plong(&s).map(|n| enum_name(PATIENT_POSITION, n)),
                        "deductwaivprev" | "flocovered" | "misstoothexcl" | "procstatus" => plong(&s).map(|n| enum_name(PROC_STAT, n)),
                        "majorwait" | "hascaries" | "needssealants" | "cariesexperience" | "earlychildcaries" | "existingsealants" | "missingallteeth" | "employrelated" => {
                            plong(&s).map(|n| enum_name(Y_N, n))
                        }
                        "prirelationship" | "secrelationship" => plong(&s).map(|n| enum_name(RELAT, n)),
                        "treatarea" => plong(&s).map(|n| enum_name(TREATMENT_AREA, n)),
                        "specialty" => plong(&s).map(|n| lk.def_name(35, n)),
                        "placeservice" => plong(&s).map(|n| enum_name(PLACE_OF_SERVICE, n)),
                        "schedtype" => plong(&s).map(|n| enum_name(SCHEDULE_TYPE, n)),
                        "dayofweek" => plong(&s).map(|n| enum_name(DAY_OF_WEEK, n)),
                        "gradelevel" => plong(&s).map(|n| enum_name(PATIENT_GRADE, n)),
                        "urgency" => plong(&s).map(|n| enum_name(TREATMENT_URGENCY, n)),
                        "reftype" => plong(&s).filter(|n| *n >= i32::MIN as i64 && *n <= i32::MAX as i64).map(|n| enum_name(REFERRAL_TYPE, n)),
                        "provnum" | "provhyg" | "priprov" | "secprov" | "provtreat" | "provbill" => plong(&s).map(|n| lk.providers.get(&n).cloned().unwrap_or_default()),
                        "covcatnum" => plong(&s).map(|n| lk.cov_cats.iter().filter(|x| x.0 == n).last().map(|x| x.1.clone()).unwrap_or_default()),
                        "addtime" => Some(if s != "0" { format!("{s}0") } else { s.clone() }),
                        "feesched" | "feeschednum" => plong(&s).map(|n| lk.fee_scheds.get(&n).cloned().unwrap_or_default()),
                        _ => None,
                    }
                };
                if let Some(o) = out {
                    row[j] = o;
                }
            }
        }
        Ok(OldGrid { columns: r.columns.clone(), rows, right })
    }
}
