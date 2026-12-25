//! Reports > User Query (FormUserQuery) and its favorites (FormQueryFavorites, FormQueryEdit, FormQueryParser,
//! UserQueries): the SQL check that refuses commands to users without the permission (Db.IsSqlAllowed), the query run
//! as a data adapter fills a table (values as .NET writes them), the grid with its human-readable translations,
//! totals and row numbers, export, printing, and the saved queries with their SET-statement prompts.
use crate::{fail, security_log, Error, Result, Session};
use cd_db::{TextColumn, TextTable};
use cd_model::{
    Carrier, CovCat, Def, DefCat as MDefCat, EnumPermType, FeeSched, InsPlan, InvalidType, Operatory, Provider, Referral, Signalod, UserOdFkeyType,
    UserOdPref, UserQuery,
};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use regex::Regex;
use std::collections::HashMap;

/// The older query window the Referrals - Raw and Patient Notes reports use.
pub mod old;

// ---------------------------------------------------------------------------------------------------------------
// SQL text: UserQueries.SplitQuery, RemoveSQLComments, ParseSetStatements, GetListQuerySetStmtObjs.

/// UserQueries.SplitQuery: splits on the given characters, except inside quotes, parentheses and CASE/IF/CONCAT.
pub fn split_query(q: &str, include_delims: bool, splits: &[char]) -> Vec<String> {
    let mut out = vec![];
    let mut total = String::new();
    let mut quote: Option<char> = None;
    let mut stack: Vec<&'static str> = vec![];
    // (strTotal + c).ToLower().EndsWith(x), looking only at the last few characters.
    let ends = |total: &str, c: char, x: &str| -> bool {
        let tail: String = total.chars().rev().take(x.chars().count()).collect::<Vec<_>>().into_iter().rev().collect();
        let s = (tail + &c.to_string()).to_lowercase();
        s.ends_with(x)
    };
    for c in q.chars() {
        if let Some(qc) = quote {
            if c == qc {
                quote = None;
            }
            total.push(c);
        } else if !stack.is_empty() {
            if ends(&total, c, "case") {
                stack.push("end");
            } else if ends(&total, c, "(") {
                stack.push(")");
            } else if ends(&total, c, stack.last().unwrap()) {
                stack.pop();
            }
            if c == '\'' || c == '"' {
                quote = Some(c);
            }
            if quote.is_none() && stack.is_empty() && splits.contains(&c) {
                if include_delims {
                    total.push(c);
                }
                out.push(std::mem::take(&mut total));
            } else {
                total.push(c);
            }
        } else if ends(&total, c, "case") {
            stack.push("end");
            total.push(c);
        } else if ends(&total, c, "(") {
            stack.push(")");
            total.push(c);
        } else if splits.contains(&c) {
            if include_delims {
                total.push(c);
            }
            out.push(std::mem::take(&mut total));
        } else {
            if c == '\'' || c == '"' {
                quote = Some(c);
            }
            total.push(c);
        }
    }
    out.push(total);
    out
}

/// UserQueries.RemoveSQLComments: /* */ blocks and -- to the end of the line.
pub fn remove_sql_comments(q: &str) -> String {
    let block = Regex::new(r"/\*([^*]|[\r\n]|(\*+([^*/]|[\r\n])))*\*+/").unwrap();
    let line = Regex::new(r"--[^\n]*").unwrap();
    let s = block.replace_all(q, "");
    line.replace_all(&s, "").into_owned()
}

/// UserQueries.ParseSetStatements: the SET statements of the whole query.
pub fn parse_set_statements(q: &str) -> Vec<String> {
    let q = remove_sql_comments(q);
    let mut out: Vec<String> = vec![];
    for s in split_query(&q, true, &[';']) {
        out.extend(s.split(';').filter(|x| !x.is_empty()).map(|x| x.to_string()));
    }
    out.into_iter().map(|x| net_trim(&x).to_string()).filter(|x| !x.is_empty() && x.to_lowercase().starts_with("set ")).collect()
}

/// A SET statement's variable (QuerySetStmtObject).
#[derive(Clone, Debug, PartialEq)]
pub struct SetVar {
    pub variable: String,
    pub value: String,
    pub stmt: String,
}

/// UserQueries.GetListQuerySetStmtObjs: the variables one SET statement assigns (not @_ ones).
pub fn set_vars(stmt: &str) -> Vec<SetVar> {
    let re = Regex::new(r"(?i)\s*set\s+").unwrap();
    split_query(stmt, false, &[','])
        .into_iter()
        .map(|x| net_trim(&re.replace_all(&x, "")).to_string())
        .filter(|x| !x.trim().is_empty() && x.starts_with('@') && !x.starts_with("@_"))
        .map(|x| {
            let (var, val) = match x.split_once('=') {
                Some((a, b)) => (a.to_string(), b.to_string()),
                None => (x.clone(), x.clone()),
            };
            SetVar { variable: var, value: val, stmt: stmt.to_string() }
        })
        .collect()
}

/// The query variables window's rows: every variable of every SET statement.
pub fn query_vars(q: &str) -> Vec<SetVar> {
    parse_set_statements(q).iter().flat_map(|s| set_vars(s)).collect()
}

/// Regex.Escape.
fn net_escape(s: &str) -> String {
    regex::escape(s)
}

/// A replacement as .NET's Regex.Replace reads it ($$ for $, $0 or $& for the match; the pattern has no groups).
fn net_replacement(rep: &str, matched: &str) -> String {
    let mut out = String::new();
    let mut it = rep.chars().peekable();
    while let Some(c) = it.next() {
        if c == '$' {
            match it.peek() {
                Some('$') => {
                    it.next();
                    out.push('$');
                }
                Some('0') | Some('&') => {
                    it.next();
                    out += matched;
                }
                _ => out.push('$'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn net_regex_replace(re: &Regex, input: &str, rep: &str, count: usize) -> String {
    let mut out = String::new();
    let mut last = 0;
    for (n, m) in re.find_iter(input).enumerate() {
        if count > 0 && n >= count {
            break;
        }
        out += &input[last..m.start()];
        out += &net_replacement(rep, m.as_str());
        last = m.end();
    }
    out += &input[last..];
    out
}

/// FormQueryParser.gridMain_CellLeave: a variable's value typed in the grid. Gives the new query text and the row's
/// new statement and value, or the message when the value has a semicolon. None when nothing changed.
pub fn query_var_set(query: &str, v: &SetVar, value: &str) -> std::result::Result<Option<(String, SetVar)>, String> {
    if split_query(value, true, &[';']).len() > 1 {
        return Err("You may not include semicolons in the value text. Please remove all semicolons.".into());
    }
    if v.value == value {
        return Ok(None);
    }
    let has_quotes = |s: &str| (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\''));
    let new_val = if has_quotes(&v.value) { format!("'{}'", net_trim(value).trim_matches('"').trim_matches('\'')) } else { value.to_string() };
    let re = Regex::new(&format!(r"{}\s*=\S*?[;|,]*{}", net_escape(&v.variable), net_escape(&v.value))).unwrap();
    let rep = format!("{}={}", v.variable, new_val);
    let stmt = net_regex_replace(&re, &v.stmt, &rep, 0);
    let text = net_regex_replace(&re, query, &rep, 1);
    Ok(Some((text, SetVar { variable: v.variable.clone(), value: new_val, stmt })))
}

/// String.Trim: .NET's white space.
fn net_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace())
}

// ---------------------------------------------------------------------------------------------------------------
// Db.IsSqlAllowed.

/// Db.IsCommandSql: whether the script has a statement other than SELECT and SET, or one that changes a table that
/// isn't a temporary one (TEMP... or TMP...). Err when the check itself fails (mid-query comments).
pub fn is_command_sql(sql: &str) -> std::result::Result<bool, ()> {
    let trimmed = net_trim(sql);
    let mut exprs = split_query(&remove_sql_comments(trimmed).to_uppercase(), false, &[';']);
    for e in exprs.iter_mut() {
        loop {
            let t = net_trim(e);
            if t.starts_with("/*") {
                // Remove(0, IndexOf("*/")+3) on the untrimmed text.
                let u = e.clone();
                let i = u.find("*/").map(|x| x as i64).unwrap_or(-1) + 3;
                if i < 0 || i as usize > u.len() || !u.is_char_boundary(i as usize) {
                    return Err(());
                }
                *e = net_trim(&u[i as usize..]).to_string();
            } else if t.starts_with('#') || t.starts_with("--") {
                let s = e.clone();
                match s.find('\n') {
                    Some(i) => *e = net_trim(&s[i..]).to_string(),
                    None => *e = String::new(),
                }
            } else {
                break;
            }
        }
        let t = net_trim(e).to_string();
        if t.trim().is_empty() {
            continue;
        }
        let nontemp = |kw: &str| -> std::result::Result<bool, ()> { has_non_temp_table(kw, e) };
        if t.starts_with("SELECT") || t.starts_with("SET") {
            continue;
        } else if t.starts_with("UPDATE") {
            if nontemp("UPDATE")? {
                return Ok(true);
            }
        } else if t.starts_with("ALTER") || t.starts_with("RENAME") || t.starts_with("TRUNCATE") {
            if nontemp("TABLE")? {
                return Ok(true);
            }
        } else if t.starts_with("CREATE") {
            let a = t.find("INDEX");
            let b = t.find("TABLE");
            let kw = match (a, b) {
                (None, None) => "",
                (Some(_), None) => "INDEX",
                (None, Some(_)) => "TABLE",
                (Some(a), Some(b)) => {
                    if a.min(b) == a {
                        "INDEX"
                    } else {
                        "TABLE"
                    }
                }
            };
            if !kw.is_empty() && nontemp(kw)? {
                return Ok(true);
            }
        } else if t.starts_with("DROP") {
            let a = t.find("TABLE");
            let b = t.find("IF EXISTS");
            let kw = match (a, b) {
                (None, None) => "",
                (_, None) => "TABLE",
                _ => "IF EXISTS",
            };
            if !kw.is_empty() && nontemp(kw)? {
                return Ok(true);
            }
        } else if t.starts_with("DELETE") {
            if nontemp("DELETE")? {
                return Ok(true);
            }
        } else if t.starts_with("INSERT") {
            if nontemp("INTO")? {
                return Ok(true);
            }
        } else {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Db.HasNonTempTable.
fn has_non_temp_table(kw: &str, command: &str) -> std::result::Result<bool, ()> {
    // IndexOf of a missing keyword is -1: everything from position len-1 is kept.
    let start = match command.find(kw) {
        Some(i) => i + kw.len(),
        None => kw.len().saturating_sub(1),
    };
    if start > command.len() || !command.is_char_boundary(start) {
        return Err(());
    }
    let rest = net_trim(&command[start..]);
    let re = Regex::new(r"^([^\s,\(\)]+(\s+[^\s,\(\)]+)?(\s*,\s*[^\s,\(\)]+(\s+[^\s,\(\)]+)?)*)").unwrap();
    let Some(m) = re.captures(rest) else { return Err(()) };
    for name in m.get(1).map_or("", |x| x.as_str()).split(',') {
        let table = net_trim(name).split(' ').next().unwrap_or("");
        if !table.starts_with("TEMP") && !table.starts_with("TMP") {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Session {
    /// Db.IsSqlAllowed: the replication check, then commands only with CommandQuery (with its log entry).
    pub fn user_query_allowed(&mut self, sql: &str) -> Result<bool> {
        let random = self.db.pref("RandomPrimaryKeys")?.as_deref() == Some("1");
        let inc = self.db.rows_text("SHOW VARIABLES LIKE 'auto_increment_increment'")?;
        let inc: i64 = inc.first().and_then(|r| r.get(1)).map(|v| v.as_str().parse().unwrap_or(-1)).unwrap_or(-1);
        if random || !(inc == 1 || inc == -1) {
            let unsafe_sql = ["CREATE[\\s]+TABLE", "CREATE[\\s]+TEMPORARY[\\s]+TABLE", "DROP[\\s]+TABLE"].iter().any(|p| Regex::new(&format!("(?is).*{p}.*")).unwrap().is_match(sql));
            if unsafe_sql {
                let server = self.db.pref("ReplicationUserQueryServer")?.unwrap_or_default();
                if server.is_empty() || server == "0" {
                    return fail("This query contains unsafe syntax that can crash replication.  There is currently no computer set that is allowed to run these types of queries.  This can be set in the replication setup window.");
                }
                return fail("This query contains unsafe syntax that can crash replication.  Only computers connected to the report server are allowed to run these queries.  The current report server can be found in the replication setup window.");
            }
        }
        let is_command = match is_command_sql(sql) {
            Ok(x) => x,
            Err(()) => return fail("Validation failed. Please remove mid-query comments and try again."),
        };
        if is_command && !self.has_permission(EnumPermType::CommandQuery)? {
            return Ok(false);
        }
        if is_command {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::CommandQuery, 0, "Command query run.", 0)?;
        }
        Ok(true)
    }

    /// FormUserQuery.UserHasStackTracePref: the first query a user runs adds their QueryMonitorHasStackTraces
    /// preference ("0") and sends the UserOdPrefs signal.
    fn user_query_stack_pref(&mut self) -> Result<()> {
        let user = self.user.user_num;
        let found = self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (user, UserOdFkeyType::QueryMonitorHasStackTraces.0))?;
        if found.is_empty() {
            let mut p = UserOdPref { user_num: user, fkey_type: UserOdFkeyType::QueryMonitorHasStackTraces, value_string: "0".into(), ..Default::default() };
            self.db.insert(&mut p)?;
            let mut sig = Signalod { i_type: InvalidType::UserOdPrefs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }

    /// FormUserQuery.ExecuteQuery: runs the query (checked unless `validated`) and gives its columns and values as
    /// the data adapter's table holds them. Errors read as 24.3 shows them ("Invalid query: ...").
    pub fn user_query_run(&mut self, sql: &str, validated: bool) -> Result<QueryResult> {
        self.user_query_stack_pref()?;
        if !validated {
            let allowed = match self.user_query_allowed(sql) {
                Ok(x) => x,
                Err(e) => return Err(Error(format!("Invalid query: {}", e.0))),
            };
            if !allowed {
                return fail("Invalid query: Error: Command is either not safe or user does not have permission.");
            }
        }
        let t = self.db.table_text(sql).map_err(|e| Error(format!("Invalid query: {}", db_message(&e))))?;
        Ok(QueryResult::from_table(&t))
    }

    /// The caches FormUserQuery fills on load for the human-readable translations.
    pub fn user_query_lookups(&mut self) -> Result<Lookups> {
        let defs = self.db.select::<Def>("ORDER BY Category, ItemOrder", ())?;
        let plans = self.db.select::<InsPlan>("", ())?;
        let carriers: HashMap<i64, String> = self.db.select::<Carrier>("", ())?.into_iter().map(|c| (c.carrier_num, c.carrier_name)).collect();
        let plan_carrier = plans.iter().filter_map(|p| carriers.get(&p.carrier_num).map(|c| (p.plan_num, c.clone()))).collect();
        let pref = |s: &mut Session, n: &str| s.db.pref(n).ok().flatten().unwrap_or_default();
        let nomen: i64 = pref(self, "UseInternationalToothNumbers").parse().unwrap_or(0);
        let time_seconds = pref(self, "TimeCardShowSeconds") == "1";
        let time_decimal = pref(self, "TimeCardsUseDecimalInsteadOfColon") == "1";
        Ok(Lookups {
            defs,
            plan_carrier,
            providers: self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect(),
            ops: self.db.select::<Operatory>("ORDER BY ItemOrder", ())?.into_iter().map(|o| (o.operatory_num, o.abbrev)).collect(),
            fee_scheds: self.db.select::<FeeSched>("", ())?.into_iter().map(|f| (f.fee_sched_num, if f.is_hidden { format!("{} (hidden)", f.description) } else { f.description })).collect(),
            cov_cats: self.db.select::<CovCat>("", ())?.into_iter().map(|c| (c.cov_cat_num, c.description)).collect(),
            referrals: self.db.select::<Referral>("", ())?.into_iter().map(|r| (r.referral_num, (r.l_name, r.f_name, r.m_name))).collect(),
            patients: None,
            nomenclature: nomen,
            time_seconds,
            time_decimal,
            today: self.today(),
        })
    }

    /// FormUserQuery.FillForm: the grid, and the UserQuery log entry with the query's text (written on every fill).
    pub fn user_query_fill(&mut self, r: &QueryResult, lk: &mut Lookups, opts: &FillOptions, query_text: &str) -> Result<QueryGrid> {
        if lk.patients.is_none() && !opts.raw && r.columns.iter().any(|c| PAT_COLS.contains(&c.to_lowercase().as_str())) {
            let rows = self.db.rows_text("SELECT patnum,lname,fname,middlei,preferred FROM patient")?;
            lk.patients = Some(rows.iter().map(|x| (x[0].as_str().parse().unwrap_or(0), name_lf_net(Some(&x[1].as_str()), Some(&x[2].as_str()), Some(&x[4].as_str()), Some(&x[3].as_str())))).collect());
        }
        let g = fill_grid(r, lk, opts);
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::UserQuery, 0, query_text, 0)?;
        Ok(g)
    }

    /// The menu: Reports > User Query (UserQuery needed). With UserQueryAdmin the window opens (and "User query form
    /// accessed." is logged); without it, the favorites open first. Gives whether the user is a query admin.
    pub fn user_query_menu(&mut self) -> Result<bool> {
        self.require(EnumPermType::UserQuery)?;
        let admin = self.has_permission(EnumPermType::UserQueryAdmin)?;
        if admin {
            self.user_query_accessed()?;
        }
        Ok(admin)
    }

    /// The "User query form accessed." entry (ExecuteQueryFavorite and the menu).
    pub fn user_query_accessed(&mut self) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::UserQuery, 0, "User query form accessed.", 0)
    }

    /// Reports > Query Favorites (UserQuery needed).
    pub fn user_query_favorites_menu(&mut self) -> Result<()> {
        self.require(EnumPermType::UserQuery)
    }

    pub fn user_query_admin(&mut self) -> Result<bool> {
        self.has_permission(EnumPermType::UserQueryAdmin)
    }

    /// UserQueries cache: every saved query by description.
    pub fn user_queries(&mut self) -> Result<Vec<UserQuery>> {
        let rows = self.db.rows_text("SELECT QueryNum FROM userquery ORDER BY description")?;
        let all = self.db.select::<UserQuery>("", ())?;
        Ok(rows.iter().filter_map(|r| all.iter().find(|q| q.query_num.to_string() == r[0].as_str()).cloned()).collect())
    }

    /// FormQueryEdit.butSave_Click.
    pub fn user_query_save(&mut self, q: &mut UserQuery, is_new: bool) -> Result<()> {
        if q.description.is_empty() {
            return fail("Please enter a title first.");
        }
        if is_new {
            self.db.insert(q)?;
        } else if let Some(old) = self.db.select_one::<UserQuery>(q.query_num)? {
            self.db.update(q, &old)?;
        }
        self.user_query_signal()
    }

    /// FormQueryFavorites: the Released column clicked.
    pub fn user_query_toggle_released(&mut self, q: &mut UserQuery) -> Result<()> {
        let old = q.clone();
        q.is_released = !q.is_released;
        self.db.update(q, &old)?;
        self.user_query_signal()
    }

    /// FormQueryFavorites.butDelete_Click (after "Delete Item?").
    pub fn user_query_delete(&mut self, q: &UserQuery) -> Result<()> {
        self.db.execute(&format!("DELETE from userquery WHERE querynum = '{}'", q.query_num), ())?;
        self.user_query_signal()
    }

    fn user_query_signal(&mut self) -> Result<()> {
        let mut sig = Signalod { i_type: InvalidType::UserQueries, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// The "... printed" entry of the user query's printout (PrinterL with the audit description).
    pub fn user_query_print_log(&mut self, title: &str) -> Result<()> {
        let text = format!("{} printed", if title.is_empty() { "User Query" } else { title });
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Printing, 0, &text, 0)
    }
}

fn db_message(e: &cd_db::DbError) -> String {
    // The server's own message (MySqlException.Message), without the crate's "ERROR 1064 (42000): " prefix.
    let s = e.to_string();
    let s = s.strip_prefix("Database error: ").unwrap_or(&s).to_string();
    let s = match s.strip_prefix("MySqlError { ").and_then(|x| x.strip_suffix(" }")) {
        Some(x) => x.to_string(),
        None => s,
    };
    match (s.starts_with("ERROR "), s.find("): ")) {
        (true, Some(i)) => s[i + 3..].to_string(),
        _ => s,
    }
}

/// FormQueryFavorites.FillGrid's rows: queries holding every search word in their text or description; only
/// released ones for users without UserQueryAdmin.
pub fn favorites_rows<'a>(all: &'a [UserQuery], search: &str, admin: bool) -> Vec<&'a UserQuery> {
    let terms: Vec<String> = Regex::new(r"\W").unwrap().split(search).map(|t| t.to_lowercase()).collect();
    all.iter()
        .filter(|q| terms.iter().all(|t| q.query_text.to_lowercase().contains(t.as_str()) || q.description.to_lowercase().contains(t.as_str())))
        .filter(|q| admin || q.is_released)
        .collect()
}

/// Whether a favorite asks for its SET values before it runs (IsPromptSetup and at least one SET statement).
pub fn needs_prompt(q: &UserQuery) -> bool {
    q.is_prompt_setup && !parse_set_statements(&q.query_text).is_empty()
}

// ---------------------------------------------------------------------------------------------------------------
// The query's table, as the data adapter fills it (MySqlConnector with Treat Tiny As Boolean=false and Convert Zero
// Datetime=true), each value then turned into text by PIn.ByteArray (byte arrays one char per byte, else ToString).

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl QueryResult {
    pub fn from_table(t: &TextTable) -> QueryResult {
        let mut columns: Vec<String> = vec![];
        for c in &t.columns {
            // DataColumnCollection names are unique, case ignored: a repeated name gets 1, 2, ...
            let mut name = c.name.clone();
            if columns.iter().any(|x| x.eq_ignore_ascii_case(&name)) {
                let mut n = 1;
                while columns.iter().any(|x| x.eq_ignore_ascii_case(&format!("{}{n}", c.name))) {
                    n += 1;
                }
                name = format!("{}{n}", c.name);
            }
            columns.push(name);
        }
        let rows = t.rows.iter().map(|r| r.iter().zip(&t.columns).map(|(v, c)| net_value(c, v.as_deref())).collect()).collect();
        QueryResult { columns, rows }
    }
}

/// One value as .NET writes it.
pub fn net_value(c: &TextColumn, v: Option<&[u8]>) -> String {
    let Some(b) = v else { return String::new() };
    let text = || String::from_utf8_lossy(b).into_owned();
    match c.type_code {
        // FLOAT, DOUBLE
        4 => text().trim().parse::<f32>().map(|x| net_g(x as f64, 7)).unwrap_or_else(|_| text()),
        5 => text().trim().parse::<f64>().map(|x| net_g(x, 15)).unwrap_or_else(|_| text()),
        // TIMESTAMP, DATE, DATETIME, NEWDATE
        7 | 10 | 12 | 14 => net_date_time(parse_mysql_dt(&text())),
        // TIME
        11 => net_time_span(&text()),
        // YEAR
        13 => text().trim().parse::<i64>().map(|x| x.to_string()).unwrap_or_else(|_| text()),
        // BIT
        16 => b.iter().fold(0u64, |a, x| (a << 8) | *x as u64).to_string(),
        // BLOBs, strings, GEOMETRY: binary data is a byte array (one char per byte).
        15 | 249..=255 if c.binary => b.iter().map(|x| *x as char).collect(),
        _ => text(),
    }
}

fn parse_mysql_dt(s: &str) -> NaiveDateTime {
    let s = s.trim();
    let date = s.get(..10).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let Some(d) = date else { return min_dt() };
    let t = s.get(11..).and_then(|t| NaiveTime::parse_from_str(t, "%H:%M:%S%.f").ok()).unwrap_or(NaiveTime::MIN);
    d.and_time(t)
}

fn min_dt() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(1, 1, 1).unwrap().and_time(NaiveTime::MIN)
}

/// DateTime.ToString() in en-US: M/d/yyyy h:mm:ss tt.
pub fn net_date_time(d: NaiveDateTime) -> String {
    let (pm, h12) = d.hour12();
    format!("{}/{}/{} {}:{:02}:{:02} {}", d.month(), d.day(), format!("{:04}", d.year()), h12, d.minute(), d.second(), if pm { "PM" } else { "AM" })
}

/// DateTime.ToString("d"): M/d/yyyy.
fn net_short_date(d: NaiveDateTime) -> String {
    format!("{}/{}/{:04}", d.month(), d.day(), d.year())
}

/// DateTime.ToString("g"): M/d/yyyy h:mm tt.
fn net_general(d: NaiveDateTime) -> String {
    let (pm, h12) = d.hour12();
    format!("{}/{}/{:04} {}:{:02} {}", d.month(), d.day(), d.year(), h12, d.minute(), if pm { "PM" } else { "AM" })
}

/// A MySQL TIME as TimeSpan.ToString(): [-][d.]hh:mm:ss[.fffffff].
fn net_time_span(s: &str) -> String {
    let s = s.trim();
    let (neg, body) = match s.strip_prefix('-') {
        Some(x) => (true, x),
        None => (false, s),
    };
    let (main, frac) = match body.split_once('.') {
        Some((a, b)) => (a, b),
        None => (body, ""),
    };
    let p: Vec<i64> = main.split(':').map(|x| x.parse().unwrap_or(0)).collect();
    let (h, m, sec) = (p.first().copied().unwrap_or(0), p.get(1).copied().unwrap_or(0), p.get(2).copied().unwrap_or(0));
    let ticks_frac: i64 = if frac.is_empty() { 0 } else { format!("{:0<7}", &frac[..frac.len().min(7)]).parse().unwrap_or(0) };
    let total = ((h * 3600 + m * 60 + sec) * 10_000_000) + ticks_frac;
    format_time_span(if neg { -total } else { total })
}

fn format_time_span(ticks: i64) -> String {
    let neg = ticks < 0;
    let t = ticks.unsigned_abs();
    let frac = t % 10_000_000;
    let secs = t / 10_000_000;
    let (d, h, m, s) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60, secs % 60);
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if d > 0 {
        out += &format!("{d}.");
    }
    out += &format!("{h:02}:{m:02}:{s:02}");
    if frac > 0 {
        out += &format!(".{frac:07}");
    }
    out
}

/// The 15 (or other) significant digits .NET Framework formats a double from: digits and the decimal exponent.
fn sig_digits(x: f64, prec: usize) -> (bool, String, i32) {
    if x == 0.0 {
        return (x.is_sign_negative(), "0".repeat(prec), 0);
    }
    let s = format!("{:.*e}", prec - 1, x.abs());
    let (mant, exp) = s.split_once('e').unwrap();
    (x < 0.0, mant.replace('.', ""), exp.parse().unwrap())
}

/// Double.ToString() / ToString("G"): `prec` significant digits, scientific below 1E-05 or from 1E+prec.
pub fn net_g(x: f64, prec: usize) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if x == 0.0 {
        return "0".into();
    }
    let (neg, digits, exp) = sig_digits(x, prec);
    let digits = digits.trim_end_matches('0').to_string();
    let digits = if digits.is_empty() { "0".to_string() } else { digits };
    let sign = if neg { "-" } else { "" };
    if exp > -5 && exp < prec as i32 {
        if exp >= 0 {
            let e = exp as usize;
            let int: String = if digits.len() > e + 1 { digits[..e + 1].to_string() } else { format!("{:0<w$}", digits, w = e + 1) };
            let frac = if digits.len() > e + 1 { &digits[e + 1..] } else { "" };
            if frac.is_empty() {
                format!("{sign}{int}")
            } else {
                format!("{sign}{int}.{frac}")
            }
        } else {
            format!("{sign}0.{}{}", "0".repeat((-exp - 1) as usize), digits)
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let m = if rest.is_empty() { first.to_string() } else { format!("{first}.{rest}") };
        format!("{sign}{m}E{}{:02}", if exp < 0 { "-" } else { "+" }, exp.abs())
    }
}

/// ToString("F2") / ("N2"): the double's 15 digits rounded half away from zero to two decimals.
pub fn net_fixed(x: f64, decimals: usize, group: bool) -> String {
    let (neg, digits, exp) = sig_digits(x, 15);
    // The decimal digits as an integer part and a fraction.
    let mut all: Vec<u8> = digits.bytes().map(|b| b - b'0').collect();
    let point = exp + 1; // digits before the point
    let (mut int, mut frac): (Vec<u8>, Vec<u8>) = if point <= 0 {
        (vec![0], std::iter::repeat_n(0, (-point) as usize).chain(all.drain(..)).collect())
    } else if point as usize >= all.len() {
        let mut i = all.clone();
        i.extend(std::iter::repeat_n(0, point as usize - all.len()));
        (i, vec![])
    } else {
        let f = all.split_off(point as usize);
        (all, f)
    };
    frac.resize(frac.len().max(decimals + 1), 0);
    let round_up = frac[decimals] >= 5;
    frac.truncate(decimals);
    if round_up {
        let mut carry = true;
        for d in frac.iter_mut().rev().chain(int.iter_mut().rev()) {
            if !carry {
                break;
            }
            if *d == 9 {
                *d = 0;
            } else {
                *d += 1;
                carry = false;
            }
        }
        if carry {
            int.insert(0, 1);
        }
    }
    while int.len() > 1 && int[0] == 0 {
        int.remove(0);
    }
    let mut int_s: String = int.iter().map(|d| (b'0' + d) as char).collect();
    if group {
        let mut g = String::new();
        for (i, c) in int_s.chars().enumerate() {
            if i > 0 && (int_s.len() - i) % 3 == 0 {
                g.push(',');
            }
            g.push(c);
        }
        int_s = g;
    }
    let frac_s: String = frac.iter().map(|d| (b'0' + d) as char).collect();
    let zero = int.iter().all(|d| *d == 0) && frac.iter().all(|d| *d == 0);
    let sign = if neg && !zero { "-" } else { "" };
    if decimals == 0 {
        format!("{sign}{int_s}")
    } else {
        format!("{sign}{int_s}.{frac_s}")
    }
}

/// Convert.ToDouble in en-US (PIn.Double gives 0 when it can't read it).
fn net_parse_double(s: &str) -> Option<f64> {
    let t = net_trim(s);
    if t.is_empty() {
        return None;
    }
    let cleaned: String = t.chars().filter(|c| *c != ',').collect();
    // Thousands separators only before the point.
    if t.contains(',') && t.find(',').unwrap() > t.find('.').unwrap_or(usize::MAX) {
        return None;
    }
    let ok = Regex::new(r"^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$").unwrap();
    if !ok.is_match(&cleaned) {
        return None;
    }
    cleaned.parse().ok()
}

/// DateTime.Parse in en-US, for the shapes a query gives: .NET's own ToString(), M/d/yyyy with or without a time,
/// and yyyy-MM-dd with or without one. None where Parse throws.
pub fn net_parse_date_time(s: &str, today: NaiveDate) -> Option<NaiveDateTime> {
    let t = net_trim(s);
    if t.is_empty() {
        return None;
    }
    let date_part_re = Regex::new(r"^(\d{1,2})/(\d{1,2})/(\d{1,4})(?:\s+(.*))?$").unwrap();
    let iso_re = Regex::new(r"^(\d{4})-(\d{1,2})-(\d{1,2})(?:[T\s]+(.*))?$").unwrap();
    let time_re = Regex::new(r"(?i)^(\d{1,2})(?::(\d{1,2}))?(?::(\d{1,2})(?:\.(\d+))?)?\s*(AM|PM|A|P)?$").unwrap();
    let parse_time = |x: Option<&str>| -> Option<NaiveTime> {
        let Some(x) = x.map(net_trim).filter(|x| !x.is_empty()) else { return Some(NaiveTime::MIN) };
        let c = time_re.captures(x)?;
        let mut h: u32 = c.get(1)?.as_str().parse().ok()?;
        let has_min = c.get(2).is_some();
        let ampm = c.get(5).map(|m| m.as_str().to_uppercase());
        if !has_min && ampm.is_none() {
            return None;
        }
        let m: u32 = c.get(2).map_or(Some(0), |v| v.as_str().parse().ok())?;
        let sec: u32 = c.get(3).map_or(Some(0), |v| v.as_str().parse().ok())?;
        if let Some(ap) = ampm {
            if h > 12 {
                return None;
            }
            if ap.starts_with('P') && h < 12 {
                h += 12;
            } else if ap.starts_with('A') && h == 12 {
                h = 0;
            }
        }
        let nanos = c.get(4).map_or(0, |f| format!("{:0<9}", &f.as_str()[..f.as_str().len().min(9)]).parse().unwrap_or(0));
        NaiveTime::from_hms_nano_opt(h, m, sec, nanos)
    };
    if let Some(c) = date_part_re.captures(t) {
        let mo: u32 = c[1].parse().ok()?;
        let d: u32 = c[2].parse().ok()?;
        let ys = &c[3];
        let mut y: i32 = ys.parse().ok()?;
        if ys.len() <= 2 {
            y += if y < 30 { 2000 } else { 1900 };
        }
        let date = NaiveDate::from_ymd_opt(y, mo, d)?;
        return Some(date.and_time(parse_time(c.get(4).map(|m| m.as_str()))?));
    }
    if let Some(c) = iso_re.captures(t) {
        let date = NaiveDate::from_ymd_opt(c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?)?;
        return Some(date.and_time(parse_time(c.get(4).map(|m| m.as_str()))?));
    }
    // A time alone is today at that time.
    if time_re.is_match(t) {
        return Some(today.and_time(parse_time(Some(t))?));
    }
    None
}

/// TimeSpan.Parse ([-][d.]hh:mm[:ss[.f]] or whole days); PIn.Time gives zero when it can't read it.
fn net_parse_time_span(s: &str) -> Option<i64> {
    let t = net_trim(s);
    let (neg, body) = match t.strip_prefix('-') {
        Some(x) => (true, x),
        None => (false, t),
    };
    let re = Regex::new(r"^(?:(\d+)\.)?(\d{1,2}):(\d{1,2})(?::(\d{1,2})(?:\.(\d{1,7}))?)?$").unwrap();
    let ticks = if let Some(c) = re.captures(body) {
        let d: i64 = c.get(1).map_or(0, |x| x.as_str().parse().unwrap_or(0));
        let h: i64 = c[2].parse().ok()?;
        let m: i64 = c[3].parse().ok()?;
        let sec: i64 = c.get(4).map_or(0, |x| x.as_str().parse().unwrap_or(0));
        if h > 23 || m > 59 || sec > 59 {
            return None;
        }
        let f: i64 = c.get(5).map_or(0, |x| format!("{:0<7}", x.as_str()).parse().unwrap_or(0));
        ((d * 86400 + h * 3600 + m * 60 + sec) * 10_000_000) + f
    } else if let Ok(d) = body.parse::<i64>() {
        d * 86400 * 10_000_000
    } else {
        return None;
    };
    Some(if neg { -ticks } else { ticks })
}

/// Patients.GetNameLF, with 24.3's handling of a missing name (null parts, as a new Patient has).
fn name_lf_net(l: Option<&str>, f: Option<&str>, p: Option<&str>, m: Option<&str>) -> String {
    let ne = |x: Option<&str>| x != Some("");
    let mut s = l.unwrap_or("").to_string();
    if ne(f) || ne(m) || ne(p) {
        s.push(',');
    }
    if ne(p) {
        s += &format!(" '{}'", p.unwrap_or(""));
    }
    for part in [f, m] {
        if ne(part) {
            if !s.is_empty() {
                s.push(' ');
            }
            s += part.unwrap_or("");
        }
    }
    s
}

// ---------------------------------------------------------------------------------------------------------------
// The grid: FormUserQuery.FillGrid and ReplaceColumnString.

/// What the human-readable translations look up (loaded once per window, as 24.3's static caches).
#[derive(Clone, Debug, Default)]
pub struct Lookups {
    defs: Vec<Def>,
    plan_carrier: HashMap<i64, String>,
    providers: HashMap<i64, String>,
    ops: Vec<(i64, String)>,
    fee_scheds: HashMap<i64, String>,
    cov_cats: Vec<(i64, String)>,
    referrals: HashMap<i64, (String, String, String)>,
    patients: Option<HashMap<i64, String>>,
    nomenclature: i64,
    time_seconds: bool,
    time_decimal: bool,
    today: NaiveDate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Left,
    Right,
    Center,
}

#[derive(Clone, Debug, Default)]
pub struct FillOptions {
    pub raw: bool,
    pub numbered: bool,
    /// Column Alignment: the alignment of columns that aren't right-aligned by name.
    pub align: Align,
    /// The query mentions "displayfield": a column named Category is a display field category, not a definition one.
    pub display_field_category: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridColumn {
    pub heading: String,
    pub align: Align,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridRow {
    pub cells: Vec<String>,
    /// The raw PatNum of the row, for Go To Patient.
    pub pat_num: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueryGrid {
    pub columns: Vec<GridColumn>,
    pub rows: Vec<GridRow>,
    /// "Row Count: n" (the totals row isn't counted).
    pub row_count: usize,
    pub has_pat_num: bool,
}

const PAT_COLS: [&str; 6] = ["patnum", "guarantor", "pripatnum", "secpatnum", "subscriber", "withpat"];
const RIGHT: [&str; 26] = [
    "adjamt", "monthbalance", "claimfee", "inspayest", "inspayamt", "dedapplied", "amount", "payamt", "splitamt", "balance", "procfee", "overridepri", "overridesec", "priestim",
    "secestim", "procfees", "claimpays", "insest", "paysplits", "adjustments", "bal_0_30", "bal_31_60", "bal_61_90", "balover90", "baltotal", "inswoest",
];

fn fill_grid(r: &QueryResult, lk: &mut Lookups, o: &FillOptions) -> QueryGrid {
    let mut totals: Vec<Option<f64>> = vec![None; r.columns.len()];
    let mut rows = vec![];
    for (n, raw) in r.rows.iter().enumerate() {
        let mut cells = vec![];
        if o.numbered {
            cells.push((n + 1).to_string());
        }
        let mut pat = None;
        for (c, value) in raw.iter().enumerate() {
            let name = &r.columns[c];
            let shown = if o.raw { value.clone() } else { replace_column(name, value, lk, o).unwrap_or_else(|| value.clone()) };
            if name.eq_ignore_ascii_case("patnum") {
                pat = Some(value.clone());
            }
            if name.starts_with('$') {
                let t = totals[c].get_or_insert(0.0);
                if let Some(x) = net_parse_double(&shown) {
                    *t += x;
                }
            }
            cells.push(shown);
        }
        rows.push(GridRow { cells, pat_num: pat });
    }
    if totals.iter().any(|t| t.is_some()) {
        let mut cells = vec![];
        if o.numbered {
            cells.push(String::new());
        }
        for t in &totals {
            cells.push(t.map(|x| net_fixed(x, 2, false)).unwrap_or_default());
        }
        rows.push(GridRow { cells, pat_num: None });
    }
    let mut columns = vec![];
    if o.numbered {
        columns.push(GridColumn { heading: "#".into(), align: o.align });
    }
    for name in &r.columns {
        let right = name.starts_with('$') || RIGHT.contains(&name.to_lowercase().as_str()) || name.chars().all(|c| c.is_ascii_digit());
        columns.push(GridColumn { heading: name.clone(), align: if right { Align::Right } else { o.align } });
    }
    QueryGrid { columns, rows, row_count: r.rows.len(), has_pat_num: r.columns.iter().any(|c| c.eq_ignore_ascii_case("patnum")) }
}

/// PIn.Long: None where Convert.ToInt64 throws (the cell then shows as it came).
fn net_long(s: &str) -> Option<i64> {
    if s.is_empty() {
        return Some(0);
    }
    let t = net_trim(s);
    let t = t.strip_prefix('+').unwrap_or(t);
    t.parse().ok()
}

fn enum_name(table: &[(i64, &str)], v: i64) -> String {
    table.iter().find(|x| x.0 == v).map(|x| x.1.to_string()).unwrap_or_else(|| v.to_string())
}

impl Lookups {
    fn def_name(&self, cat: i64, num: i64) -> String {
        if num == 0 {
            return String::new();
        }
        self.defs.iter().find(|d| d.category == MDefCat(cat) && d.def_num == num).map(|d| d.item_name.clone()).unwrap_or_default()
    }
    fn def_value_last(&self, cat: i64, num: i64) -> String {
        self.defs.iter().filter(|d| d.category == MDefCat(cat) && d.def_num == num).last().map(|d| d.item_value.clone()).unwrap_or_default()
    }
}

/// ReplaceColumnString: the human-readable cell. None where 24.3 hits a format error (the raw value is shown).
fn replace_column(column: &str, s: &str, lk: &mut Lookups, o: &FillOptions) -> Option<String> {
    let col = column.to_lowercase();
    if col.starts_with('$') {
        return Some(net_fixed(net_parse_double(s).unwrap_or(0.0), 2, false));
    }
    let today = lk.today;
    let pdate = |x: &str| net_parse_date_time(x, today).unwrap_or_else(min_dt);
    if col.starts_with("date") {
        if s.is_empty() || s == "0001-01-01" || s == "0" {
            return Some(String::new());
        }
        let d = pdate(s);
        return Some(if d.year() == 1 { String::new() } else { net_short_date(d) });
    }
    let long = || net_long(s);
    let out = match col.as_str() {
        "isprosthesis" | "ispreventive" | "ishidden" | "isrecall" | "usedefaultfee" | "usedefaultcov" | "isdiscount" | "removetooth" | "setrecall" | "nobillins" | "isprosth"
        | "ishygiene" | "issecondary" | "orpribool" | "orsecbool" | "issplit" | "ispreauth" | "isortho" | "releaseinfo" | "assignben" | "enabled" | "issystem" | "usingtin"
        | "sigonfile" | "notperson" => {
            let b = !(s.is_empty() || s == "0" || s.to_lowercase() == "false");
            if b { "True" } else { "False" }.to_string()
        }
        "adjdate" | "baldate" | "priordate" | "paydate" | "procdate" | "rxdate" | "birthdate" | "monthyear" | "accidentdate" | "orthodate" | "checkdate" | "screendate" | "mydate" => {
            net_short_date(pdate(s))
        }
        "birthdateforage" => crate::format::age_string(pdate(s).date(), NaiveDate::from_ymd_opt(1, 1, 1).unwrap(), today),
        "aptdatetime" | "nextschedappt" | "starttime" | "stoptime" => {
            if s.is_empty() || s.starts_with("0001-01-01") || s == "0" {
                String::new()
            } else {
                net_general(net_parse_date_time(s, today)?)
            }
        }
        "adjevent" | "adjreg" | "adjotime" | "breaktime" | "temptotaltime" | "tempreghrs" | "tempovertime" => {
            let t = if s.is_empty() { 0 } else { net_parse_time_span(s).unwrap_or(0) };
            if lk.time_decimal {
                net_fixed(t as f64 / 36_000_000_000.0, 2, true)
            } else if t == 0 {
                String::new()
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
        }
        x if RIGHT.contains(&x) => net_fixed(net_parse_double(s).unwrap_or(0.0), 2, false),
        "toothnum" => {
            if s.is_empty() {
                String::new()
            } else {
                crate::tooth_chart::display_graphic(s, lk.nomenclature)
            }
        }
        "adjtype" => lk.def_name(1, long()?),
        "confirmed" => lk.def_value_last(2, long()?),
        "dx" => lk.def_name(16, long()?),
        "discounttype" => lk.def_name(15, long()?),
        "doccategory" => lk.def_name(18, long()?),
        "op" => {
            let n = long()?;
            lk.ops.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap_or_default()
        }
        "paytype" => lk.def_name(10, long()?),
        "proccat" => lk.def_name(11, long()?),
        "unschedstatus" | "recallstatus" => lk.def_name(13, long()?),
        "billingtype" => lk.def_name(4, long()?),
        x if PAT_COLS.contains(&x) => {
            let n = long()?;
            let dict = lk.patients.get_or_insert_with(HashMap::new);
            dict.entry(n).or_insert_with(|| name_lf_net(None, None, None, None)).clone()
        }
        "plannum" | "priplannum" | "secplannum" => lk.plan_carrier.get(&long()?).cloned().unwrap_or_default(),
        "referralnum" => {
            let n = long()?;
            match lk.referrals.get(&n) {
                Some((l, f, m)) if n != 0 => format!("{l}, {f} {m}"),
                _ => s.to_string(),
            }
        }
        "aptstatus" => enum_name(APPT_STATUS, long()?),
        "category" => {
            if o.display_field_category {
                enum_name(DISPLAY_FIELD_CATEGORY, long()?)
            } else {
                enum_name(DEF_CAT, long()?)
            }
        }
        "renewmonth" => enum_name(MONTH, long()?),
        "patstatus" => enum_name(PATIENT_STATUS, long()?),
        "gender" => enum_name(PATIENT_GENDER, long()?),
        "position" => enum_name(PATIENT_POSITION, long()?),
        "deductwaivprev" | "flocovered" | "misstoothexcl" | "procstatus" => enum_name(PROC_STAT, long()?),
        "majorwait" | "hascaries" | "needssealants" | "cariesexperience" | "earlychildcaries" | "existingsealants" | "missingallteeth" | "employrelated" => enum_name(Y_N, long()?),
        "prirelationship" | "secrelationship" => enum_name(RELAT, long()?),
        "treatarea" => enum_name(TREATMENT_AREA, long()?),
        "specialty" => lk.def_name(35, long()?),
        "placeservice" => enum_name(PLACE_OF_SERVICE, long()?),
        "schedtype" => enum_name(SCHEDULE_TYPE, long()?),
        "dayofweek" => enum_name(DAY_OF_WEEK, long()?),
        "gradelevel" => enum_name(PATIENT_GRADE, long()?),
        "urgency" => enum_name(TREATMENT_URGENCY, long()?),
        "reftype" => {
            let n = long()?;
            if n > i32::MAX as i64 || n < i32::MIN as i64 {
                return None;
            }
            enum_name(REFERRAL_TYPE, n)
        }
        "provnum" | "provhyg" | "priprov" | "secprov" | "provtreat" | "provbill" => lk.providers.get(&long()?).cloned().unwrap_or_default(),
        "covcatnum" => {
            let n = long()?;
            lk.cov_cats.iter().filter(|x| x.0 == n).last().map(|x| x.1.clone()).unwrap_or_default()
        }
        "addtime" => {
            if s != "0" {
                format!("{s}0")
            } else {
                s.to_string()
            }
        }
        "feesched" | "feeschednum" => lk.fee_scheds.get(&long()?).cloned().unwrap_or_default(),
        _ => s.to_string(),
    };
    Some(out)
}

/// FormUserQuery.ExportQuery's file: the headings (a leading - or = gets a space), then each row with line breaks,
/// tabs and double quotes taken out, a comma-separated cell with a comma in quotes; CRLF after every line.
pub fn export_text(g: &QueryGrid, delimiter: &str) -> String {
    let mut out = String::new();
    let heads: Vec<String> = g.columns.iter().map(|c| if c.heading.starts_with('-') || c.heading.starts_with('=') { format!(" {}", c.heading) } else { c.heading.clone() }).collect();
    out += &heads.join(delimiter);
    out += "\r\n";
    for r in &g.rows {
        let cells: Vec<String> = (0..g.columns.len())
            .map(|j| {
                let c = r.cells.get(j).cloned().unwrap_or_default().replace(['\r', '\n', '\t', '"'], "");
                if delimiter == "," && c.contains(',') {
                    format!("\"{c}\"")
                } else {
                    c
                }
            })
            .collect();
        out += &cells.join(delimiter);
        out += "\r\n";
    }
    out
}

/// The export's suggested file name: the favorite's file name, else the title, else "UserQuery".
pub fn export_file_name(file_name: &str, title: &str) -> String {
    if !file_name.is_empty() {
        file_name.to_string()
    } else if title.is_empty() {
        "UserQuery".into()
    } else {
        title.to_string()
    }
}

/// The printout: the title (Arial 13 bold) and "Run On:" date (Arial 10 bold) centred on the first page, then the
/// grid's rows across as many pages as they need, at the default margins (25, 25, 40, 40 hundredths of an inch).
pub fn print_doc(g: &QueryGrid, title: &str, today: NaiveDate, landscape: bool) -> crate::sheets_print::Doc {
    use crate::sheets_print::{Doc, Op, Page, TextRun};
    let (w, h) = if landscape { (792.0, 612.0) } else { (612.0, 792.0) };
    let (left, top, right, bottom) = (18.0, 28.8, w - 18.0, h - 28.8);
    let font = 6.75f32; // the grid's 9 pixel font, in points
    let row_h = 11.0f32;
    let char_w = font * 0.55;
    // Column widths from the longest text, at most 400 pixels (300 points), scaled down to fit the page.
    let mut widths: Vec<f32> = g.columns.iter().map(|c| c.heading.chars().count() as f32 * char_w + 7.5).collect();
    for r in &g.rows {
        for (i, c) in r.cells.iter().enumerate() {
            if let Some(wi) = widths.get_mut(i) {
                *wi = wi.max(c.chars().count() as f32 * char_w + 7.5).min(300.0);
            }
        }
    }
    let total: f32 = widths.iter().sum();
    let scale = if total > right - left { (right - left) / total } else { 1.0 };
    let widths: Vec<f32> = widths.iter().map(|x| x * scale).collect();
    let text = |x: f32, y: f32, size: f32, bold: bool, s: &str| {
        Op::Text(TextRun { x, y, size, font: "Arial".into(), bold, color: [0, 0, 0], text: s.into(), clip: None, advances: None })
    };
    let mut pages = vec![];
    let mut ops = vec![];
    let mut y = top;
    let center = (left + right) / 2.0;
    let est = |s: &str, size: f32| s.chars().count() as f32 * size * 0.55;
    ops.push(text(center - est(title, 9.75) / 2.0, y, 9.75, true, title));
    y += 15.0;
    let run_on = format!("Run On: {}/{}/{}", today.month(), today.day(), today.year());
    ops.push(text(center - est(&run_on, 7.5) / 2.0, y, 7.5, true, &run_on));
    y += 15.0;
    let header = |ops: &mut Vec<Op>, y: f32| {
        let mut x = left;
        for (i, c) in g.columns.iter().enumerate() {
            ops.push(Op::Fill { x, y, w: widths[i], h: row_h, color: [223, 234, 245], outline: None });
            ops.push(Op::Rect { x, y, w: widths[i], h: row_h, width: 0.5, color: [120, 120, 120] });
            ops.push(text(x + 2.0, y + 1.5, font, true, &c.heading));
            x += widths[i];
        }
    };
    header(&mut ops, y);
    y += row_h;
    for r in &g.rows {
        if y + row_h > bottom {
            pages.push(Page { width: w, height: h, ops: std::mem::take(&mut ops) });
            y = top;
            header(&mut ops, y);
            y += row_h;
        }
        let mut x = left;
        for (i, c) in g.columns.iter().enumerate() {
            let cell = r.cells.get(i).cloned().unwrap_or_default();
            let max_chars = ((widths[i] - 4.0) / char_w).max(1.0) as usize;
            let shown: String = cell.chars().take(max_chars).collect();
            let tx = match c.align {
                Align::Right => x + widths[i] - 2.0 - est(&shown, font),
                Align::Center => x + (widths[i] - est(&shown, font)) / 2.0,
                Align::Left => x + 2.0,
            };
            ops.push(text(tx, y + 1.5, font, false, &shown));
            ops.push(Op::Line { x1: x, y1: y + row_h, x2: x + widths[i], y2: y + row_h, width: 0.25, color: [180, 180, 180] });
            x += widths[i];
        }
        y += row_h;
    }
    pages.push(Page { width: w, height: h, ops });
    Doc { pages }
}

// 24.3's enum names (the model follows a newer program's numbering for some of these).
const DAY_OF_WEEK: &[(i64, &str)] = &[(0, "Sunday"), (1, "Monday"), (2, "Tuesday"), (3, "Wednesday"), (4, "Thursday"), (5, "Friday"), (6, "Saturday")];
include!("user_query/enums.rs");
