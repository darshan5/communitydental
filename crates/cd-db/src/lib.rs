//! Reads and writes the practice's tables. Never changes the schema.
//!
//! The model follows the newest schema (26.2). A column the connected database lacks is left out of every
//! statement and has its empty value when read, so older databases, back to 24.3, work unchanged.
mod text;
pub use text::{clean_note, scrub};

use cd_model::table::{OnInsert, Table, Val, MIN_DATETIME};
use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeDelta, Timelike};
use mysql::prelude::Queryable;
use mysql::{Conn, OptsBuilder, Params, Row, Value};
use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Debug)]
pub enum DbError {
    Sql(mysql::Error),
    NoSuchTable(&'static str),
}
impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            DbError::Sql(e) => write!(f, "Database error: {e}"),
            DbError::NoSuchTable(t) => write!(f, "This database has no table '{t}'."),
        }
    }
}
impl std::error::Error for DbError {}
impl From<mysql::Error> for DbError {
    fn from(e: mysql::Error) -> Self {
        DbError::Sql(e)
    }
}
pub type Result<T> = std::result::Result<T, DbError>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// As in FreeDentalConfig.xml: "server" or "server:port".
    pub server: String,
    pub database: String,
    pub user: String,
    pub password: String,
}

pub struct Db {
    opts: OptsBuilder,
    conn: Conn,
    columns: HashMap<String, HashSet<String>>,
    random_keys: Option<(i64, i64)>,
}

impl Db {
    pub fn connect(s: &Settings) -> Result<Db> {
        let (host, port) = match s.server.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().unwrap_or(3306)),
            None => (s.server.as_str(), 3306),
        };
        let opts = OptsBuilder::new()
            .ip_or_hostname(Some(host))
            .tcp_port(port)
            .db_name(Some(test_database(&s.database)))
            .user(Some(&s.user))
            .pass(Some(&s.password))
            .prefer_socket(false)
            .tcp_connect_timeout(Some(std::time::Duration::from_secs(10)));
        let mut conn = Conn::new(opts.clone())?;
        let mut columns: HashMap<String, HashSet<String>> = HashMap::new();
        let rows: Vec<(String, String)> =
            conn.query("SELECT TABLE_NAME, COLUMN_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE()")?;
        for (t, c) in rows {
            columns.entry(t.to_lowercase()).or_default().insert(c.to_lowercase());
        }
        let mut db = Db { opts, conn, columns, random_keys: None };
        if db.columns.contains_key("preference") && db.pref("RandomPrimaryKeys")?.as_deref() == Some("1") {
            db.random_keys = Some(db.key_range()?);
        }
        Ok(db)
    }

    /// Connects again when the server or the network dropped the connection. Call before each action of the user: a
    /// statement that failed half-way is never repeated by itself.
    pub fn ensure_connected(&mut self) -> Result<()> {
        if self.conn.ping().is_err() {
            self.conn = Conn::new(self.opts.clone())?;
        }
        Ok(())
    }

    pub fn has_table(&self, name: &str) -> bool {
        self.columns.contains_key(name)
    }
    pub fn has_column(&self, table: &str, column: &str) -> bool {
        self.columns.get(table).is_some_and(|c| c.contains(&column.to_lowercase()))
    }
    pub fn columns(&self, table: &str) -> Option<&HashSet<String>> {
        self.columns.get(table)
    }

    /// The database's name for a model column: the model's name, or the 24.3 name of a column the model knows by
    /// another name, when the database has that one instead (so a database shared with 24.3 keeps its values).
    pub fn db_column<'a>(&self, table: &str, column: &'a str) -> Option<&'a str> {
        if self.has_column(table, column) {
            return Some(column);
        }
        COLUMN_ALIASES
            .iter()
            .find(|(t, m, d)| *t == table && m.eq_ignore_ascii_case(column) && self.has_column(table, d))
            .map(|(_, _, d)| *d)
    }

    pub fn pref(&mut self, name: &str) -> Result<Option<String>> {
        Ok(self.conn.exec_first("SELECT ValueString FROM preference WHERE PrefName = ?", (name,))?)
    }
    /// The database's clock, used for everything that is recorded.
    pub fn now(&mut self) -> Result<NaiveDateTime> {
        let row: Option<Row> = self.conn.exec_first("SELECT NOW()", ())?;
        Ok(row.map_or(MIN_DATETIME, |r| from_sql(r.as_ref(0)).as_date_time()))
    }

    /// Runs a statement that returns no rows and gives the number of rows it changed. For maintenance, deletes and the
    /// import/export tools.
    pub fn execute(&mut self, sql: &str, params: impl Into<Params>) -> Result<u64> {
        self.conn.exec_drop(sql, params.into())?;
        Ok(self.conn.affected_rows())
    }

    /// Runs a statement and gives the rows it matched, as the original program's connector counts them (found rows):
    /// an UPDATE that leaves a matched row as it was still counts it.
    pub fn execute_matched(&mut self, sql: &str) -> Result<u64> {
        self.conn.exec_drop(sql, ())?;
        let info = self.conn.info_str();
        if let Some(rest) = info.strip_prefix("Rows matched: ") {
            if let Some(n) = rest.split_whitespace().next().and_then(|n| n.parse().ok()) {
                return Ok(n);
            }
        }
        Ok(self.conn.affected_rows())
    }

    /// Rows of one table. `rest` is what follows "FROM table".
    pub fn select<T: Table>(&mut self, rest: &str, params: impl Into<Params>) -> Result<Vec<T>> {
        self.query(&format!("SELECT {0}.* FROM {0} {rest}", T::NAME), params)
    }
    pub fn select_one<T: Table>(&mut self, key: i64) -> Result<Option<T>> {
        Ok(self.select::<T>(&format!("WHERE {} = ?", T::COLS[T::PK].name), (key,))?.pop())
    }
    /// Any query whose columns are those of T.
    pub fn query<T: Table>(&mut self, sql: &str, params: impl Into<Params>) -> Result<Vec<T>> {
        // Prepared statements return typed values; plain ones return everything as text.
        let rows: Vec<Row> = self.conn.exec(sql, params.into())?;
        let Some(first) = rows.first() else { return Ok(vec![]) };
        let map: Vec<Option<usize>> = first
            .columns_ref()
            .iter()
            .map(|c| {
                let name = c.name_str();
                T::COLS.iter().position(|m| m.name.eq_ignore_ascii_case(&name)).or_else(|| {
                    // A 24.3 column the model knows by another name, when the database has no column by the model's name.
                    let (_, m, _) = COLUMN_ALIASES.iter().find(|(t, _, d)| *t == T::NAME && d.eq_ignore_ascii_case(&name))?;
                    if self.has_column(T::NAME, m) {
                        return None;
                    }
                    T::COLS.iter().position(|c| c.name.eq_ignore_ascii_case(m))
                })
            })
            .collect();
        Ok(rows
            .iter()
            .map(|row| {
                let mut item = T::default();
                for (i, target) in map.iter().enumerate() {
                    if let Some(t) = target {
                        item.set(*t, &from_sql(row.as_ref(i)));
                    }
                }
                item
            })
            .collect())
    }

    /// Rows of any query as plain values, for sums, counts and grouped dates.
    pub fn rows(&mut self, sql: &str, params: impl Into<Params>) -> Result<Vec<Vec<Val>>> {
        let rows: Vec<Row> = self.conn.exec(sql, params.into())?;
        Ok(rows.iter().map(|r| (0..r.len()).map(|i| from_sql(r.as_ref(i))).collect()).collect())
    }

    /// Any query whose columns are those of T, sent as plain text (no parameters) as 24.3 sends it, so rows that tie
    /// (or a query without ORDER BY) come back in the order 24.3 sees them.
    pub fn query_text<T: Table>(&mut self, sql: &str) -> Result<Vec<T>> {
        let rows: Vec<Row> = self.conn.query(sql)?;
        let Some(first) = rows.first() else { return Ok(vec![]) };
        let map: Vec<Option<usize>> = first.columns_ref().iter().map(|c| T::COLS.iter().position(|m| m.name.eq_ignore_ascii_case(&c.name_str()))).collect();
        // Plain-text results carry every value as text: dates are read back by their column's type.
        use mysql::consts::ColumnType as Ct;
        let dates: Vec<bool> = first.columns_ref().iter().map(|c| matches!(c.column_type(), Ct::MYSQL_TYPE_DATE | Ct::MYSQL_TYPE_DATETIME | Ct::MYSQL_TYPE_TIMESTAMP | Ct::MYSQL_TYPE_NEWDATE)).collect();
        let times: Vec<bool> = first.columns_ref().iter().map(|c| matches!(c.column_type(), Ct::MYSQL_TYPE_TIME)).collect();
        Ok(rows
            .iter()
            .map(|row| {
                let mut item = T::default();
                for (i, target) in map.iter().enumerate() {
                    if let Some(t) = target {
                        let v = from_sql(row.as_ref(i));
                        let v = match (&v, dates[i]) {
                            (Val::Str(text), true) => Val::DateTime(
                                NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f")
                                    .or_else(|_| NaiveDate::parse_from_str(text, "%Y-%m-%d").map(|d| d.and_hms_opt(0, 0, 0).unwrap()))
                                    .unwrap_or(MIN_DATETIME),
                            ),
                            (Val::Str(text), false) if times[i] => Val::Time(parse_time_text(text)),
                            _ => v,
                        };
                        item.set(*t, &v);
                    }
                }
                item
            })
            .collect())
    }

    /// Rows of a query sent as plain text (no parameters), as 24.3 sends its report queries: MySQL may return rows
    /// that tie in ORDER BY in another order over the binary (prepared) protocol.
    pub fn rows_text(&mut self, sql: &str) -> Result<Vec<Vec<Val>>> {
        let rows: Vec<Row> = self.conn.query(sql)?;
        Ok(rows.iter().map(|r| (0..r.len()).map(|i| from_sql(r.as_ref(i))).collect()).collect())
    }

    /// A user's query as plain text, as a data adapter fills a table: the first result set that has columns (SET
    /// statements before a SELECT give none), with each column's name and type and each value's raw bytes (None for
    /// NULL). Every result set is read so the connection stays usable.
    pub fn table_text(&mut self, sql: &str) -> Result<TextTable> {
        let mut out: Option<TextTable> = None;
        let mut result = self.conn.query_iter(sql)?;
        while let Some(set) = result.iter() {
            let columns: Vec<TextColumn> = set
                .columns()
                .as_ref()
                .iter()
                .map(|c| TextColumn {
                    name: c.name_str().into_owned(),
                    type_code: c.column_type() as u8,
                    binary: c.character_set() == 63,
                    unsigned: c.flags().contains(mysql::consts::ColumnFlags::UNSIGNED_FLAG),
                    length: c.column_length(),
                })
                .collect();
            let mut rows = vec![];
            for row in set {
                let row = row?;
                rows.push(
                    (0..row.len())
                        .map(|i| match row.as_ref(i) {
                            None | Some(Value::NULL) => None,
                            Some(Value::Bytes(b)) => Some(b.clone()),
                            Some(v) => Some(v.as_sql(true).trim_matches('\'').as_bytes().to_vec()),
                        })
                        .collect(),
                );
            }
            if out.is_none() && !columns.is_empty() {
                out = Some(TextTable { columns, rows });
            }
        }
        Ok(out.unwrap_or_default())
    }

    /// Inserts the row, sets its primary key and returns it.
    pub fn insert<T: Table>(&mut self, item: &mut T) -> Result<i64> {
        self.check_writable::<T>()?;
        let mut names = vec![];
        let mut marks = vec![];
        let mut values = vec![];
        if let Some(range) = self.random_keys {
            let key = self.new_key::<T>(range)?;
            item.set(T::PK, &Val::I64(key));
            names.push(T::COLS[T::PK].name);
            marks.push("?");
            values.push(Value::Int(key));
        }
        for (i, col) in T::COLS.iter().enumerate() {
            if i == T::PK || col.on_insert == OnInsert::Skip {
                continue;
            }
            let Some(name) = self.db_column(T::NAME, col.name) else { continue };
            names.push(name);
            if col.on_insert == OnInsert::Now {
                marks.push("NOW()");
            } else {
                marks.push("?");
                values.push(to_sql(money(T::NAME, col.name, item.get(i)), col.note));
            }
        }
        let sql = format!("INSERT INTO {} ({}) VALUES ({})", T::NAME, names.join(","), marks.join(","));
        self.conn.exec_drop(sql, Params::from(values))?;
        if self.random_keys.is_none() {
            item.set(T::PK, &Val::I64(self.conn.last_insert_id() as i64));
        }
        Ok(item.get(T::PK).as_i64())
    }

    /// Crud Insert(item, useExistingPK: true): the row keeps the key it carries.
    pub fn insert_keep_key<T: Table>(&mut self, item: &mut T) -> Result<i64> {
        self.check_writable::<T>()?;
        let key = item.get(T::PK).as_i64();
        let mut names = vec![T::COLS[T::PK].name];
        let mut marks = vec!["?"];
        let mut values = vec![Value::Int(key)];
        for (i, col) in T::COLS.iter().enumerate() {
            if i == T::PK || col.on_insert == OnInsert::Skip {
                continue;
            }
            let Some(name) = self.db_column(T::NAME, col.name) else { continue };
            names.push(name);
            if col.on_insert == OnInsert::Now {
                marks.push("NOW()");
            } else {
                marks.push("?");
                values.push(to_sql(money(T::NAME, col.name, item.get(i)), col.note));
            }
        }
        let sql = format!("INSERT INTO {} ({}) VALUES ({})", T::NAME, names.join(","), marks.join(","));
        self.conn.exec_drop(sql, Params::from(values))?;
        Ok(key)
    }

    /// Writes only the columns that differ from `old`, so that another workstation's change to a different
    /// column is not overwritten. Returns false when nothing changed.
    pub fn update<T: Table>(&mut self, new: &T, old: &T) -> Result<bool> {
        self.check_writable::<T>()?;
        let mut sets = vec![];
        let mut values = vec![];
        for (i, col) in T::COLS.iter().enumerate() {
            let Some(name) = self.db_column(T::NAME, col.name) else { continue };
            if col.update && new.get(i) != old.get(i) {
                sets.push(format!("{} = ?", name));
                values.push(to_sql(money(T::NAME, col.name, new.get(i)), col.note));
            }
        }
        if sets.is_empty() {
            return Ok(false);
        }
        values.push(Value::Int(old.get(T::PK).as_i64()));
        self.conn.exec_drop(format!("UPDATE {} SET {} WHERE {} = ?", T::NAME, sets.join(", "), T::COLS[T::PK].name), Params::from(values))?;
        Ok(true)
    }

    /// SecurityHash columns are neither computed nor checked: a new row gets an empty one, and an update never
    /// touches it, since it only writes the columns that changed.
    fn check_writable<T: Table>(&self) -> Result<()> {
        if !self.has_table(T::NAME) {
            return Err(DbError::NoSuchTable(T::NAME));
        }
        Ok(())
    }

    /// ReplicationServers.GetKey: random keys come from the range given to this database server, if any.
    fn key_range(&mut self) -> Result<(i64, i64)> {
        let row: Option<(i64, i64)> = if self.has_table("replicationserver") {
            self.conn.exec_first("SELECT RangeStart, RangeEnd FROM replicationserver WHERE ServerId = @@server_id AND ServerId <> 0", ())?
        } else {
            None
        };
        Ok(row.filter(|(a, b)| b - a >= 999_999).unwrap_or((10_000, i64::MAX)))
    }
    fn new_key<T: Table>(&mut self, (start, end): (i64, i64)) -> Result<i64> {
        loop {
            // RandomState is seeded by the operating system, which is random enough for a key.
            use std::hash::{BuildHasher, Hasher};
            let random = std::collections::hash_map::RandomState::new().build_hasher().finish();
            let key = start + 1 + (random % (end - start - 1) as u64) as i64;
            let used: Option<i64> =
                self.conn.exec_first(format!("SELECT COUNT(*) FROM {} WHERE {} = ?", T::NAME, T::COLS[T::PK].name), (key,))?;
            if used == Some(0) {
                return Ok(key);
            }
        }
    }
}

/// The test database: the tests and examples ask for "cdtest"; CD_TEST_DB names another copy to run them against
/// (such as one with exactly 24.3's schema). Any other database name is used as given.
fn test_database(name: &str) -> String {
    match std::env::var("CD_TEST_DB") {
        Ok(d) if name == "cdtest" && !d.is_empty() => d,
        _ => name.to_string(),
    }
}

/// Columns this program's model names differently from 24.3 (table, model name, 24.3 name).
const COLUMN_ALIASES: &[(&str, &str, &str)] = &[("task", "Category", "TriageCategory"), ("taskhist", "Category", "TriageCategory")];

/// What [`Db::table_text`] returns.
#[derive(Clone, Debug, Default)]
pub struct TextTable {
    pub columns: Vec<TextColumn>,
    pub rows: Vec<Vec<Option<Vec<u8>>>>,
}

/// A result column: its name, MySQL type code (MYSQL_TYPE_*), whether it holds binary data (charset 63), whether it is
/// unsigned, and its declared length.
#[derive(Clone, Debug, Default)]
pub struct TextColumn {
    pub name: String,
    pub type_code: u8,
    pub binary: bool,
    pub unsigned: bool,
    pub length: u32,
}

fn from_sql(value: Option<&Value>) -> Val {
    match value {
        None | Some(Value::NULL) => Val::Str(String::new()),
        Some(Value::Int(x)) => Val::I64(*x),
        Some(Value::UInt(x)) => Val::I64(*x as i64),
        Some(Value::Float(x)) => Val::F32(*x),
        Some(Value::Double(x)) => Val::F64(*x),
        Some(Value::Bytes(b)) => Val::Str(String::from_utf8_lossy(b).into_owned()),
        // 0000-00-00 and other impossible dates are "no date".
        Some(Value::Date(y, mo, d, h, mi, s, us)) => Val::DateTime(
            NaiveDate::from_ymd_opt(*y as i32, *mo as u32, *d as u32)
                .and_then(|x| x.and_hms_micro_opt(*h as u32, *mi as u32, *s as u32, *us))
                .unwrap_or(MIN_DATETIME),
        ),
        Some(Value::Time(neg, d, h, mi, s, us)) => {
            let t = TimeDelta::days(*d as i64)
                + TimeDelta::seconds(*h as i64 * 3600 + *mi as i64 * 60 + *s as i64)
                + TimeDelta::microseconds(*us as i64);
            Val::Time(if *neg { -t } else { t })
        }
    }
}

/// The other program writes every double with ToString("f") (POut.Double): two decimals, except the few columns it
/// writes with four. Doubles are written here the same way, so the stored values match.
fn money(table: &str, col: &str, value: Val) -> Val {
    match value {
        Val::F64(x) => {
            let places = match (table, col) {
                ("repeatcharge", "ChargeAmtAlt") | ("resellerservice", "Fee") | ("resellerservice", "FeeRetail") => 4,
                _ => 2,
            };
            Val::F64(dotnet_round(x, places))
        }
        v => v,
    }
}

/// double.ToString("F2") in .NET Framework: the value to 15 significant digits, then rounded half away from zero.
/// A TIME value sent as text ("[-]H:MM:SS[.ffffff]", hours past 24 allowed) as a TimeDelta.
fn parse_time_text(text: &str) -> TimeDelta {
    let (neg, body) = match text.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, text),
    };
    let mut parts = body.split(':');
    let h: i64 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let m: i64 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let sec_text = parts.next().unwrap_or("0");
    let secs: f64 = sec_text.parse().unwrap_or(0.0);
    let t = TimeDelta::seconds(h * 3600 + m * 60) + TimeDelta::microseconds((secs * 1_000_000.0).round() as i64);
    if neg {
        -t
    } else {
        t
    }
}

pub fn dotnet_round(x: f64, places: i32) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let sci = format!("{:.14e}", x.abs());
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: i128 = mant.replace('.', "").parse().unwrap_or(0);
    // x = digits * 10^(exp-14); scaled = x * 10^places = digits * 10^(exp-14+places).
    let shift = exp - 14 + places;
    let scaled: i128 = if shift >= 0 {
        if shift > 20 {
            return x;
        }
        digits * 10i128.pow(shift as u32)
    } else if -shift > 30 {
        0
    } else {
        let div = 10i128.pow((-shift) as u32);
        let (q, r) = (digits / div, digits % div);
        if r * 2 >= div { q + 1 } else { q }
    };
    let text = format!("{}{}e-{}", if x < 0.0 { "-" } else { "" }, scaled, places);
    text.parse().unwrap_or(x)
}

fn to_sql(value: Val, note: bool) -> Value {
    match value {
        Val::I64(x) => Value::Int(x),
        Val::I32(x) => Value::Int(x as i64),
        Val::U8(x) => Value::Int(x as i64),
        Val::Bool(x) => Value::Int(x as i64),
        Val::F64(x) => Value::Double(x),
        Val::F32(x) => Value::Float(x),
        Val::Str(s) => Value::Bytes(if note { clean_note(&s) } else { scrub(&s) }.into_bytes()),
        Val::Date(d) => Value::Date(d.year() as u16, d.month() as u8, d.day() as u8, 0, 0, 0, 0),
        Val::DateTime(d) => {
            Value::Date(d.year() as u16, d.month() as u8, d.day() as u8, d.hour() as u8, d.minute() as u8, d.second() as u8, 0)
        }
        Val::Time(t) => {
            let s = t.num_seconds().unsigned_abs();
            Value::Time(t < TimeDelta::zero(), (s / 86400) as u32, (s / 3600 % 24) as u8, (s / 60 % 60) as u8, (s % 60) as u8, 0)
        }
    }
}

#[cfg(test)]
mod money_tests {
    use super::dotnet_round;

    #[test]
    fn rounds_like_the_other_program() {
        assert_eq!(dotnet_round(74.58999999999999, 2), 74.59);
        assert_eq!(dotnet_round(2.675, 2), 2.68);
        assert_eq!(dotnet_round(-1.005, 2), -1.01);
        assert_eq!(dotnet_round(1.0049999, 2), 1.0);
        assert_eq!(dotnet_round(123.456789, 4), 123.4568);
        assert_eq!(dotnet_round(0.125, 2), 0.13);
        assert_eq!(dotnet_round(1e-9, 2), 0.0);
    }
}
