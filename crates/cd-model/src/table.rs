use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};

/// "No date", which is stored as 0001-01-01.
pub const MIN_DATE: NaiveDate = NaiveDate::from_ymd_opt(1, 1, 1).unwrap();
pub const MIN_DATETIME: NaiveDateTime = NaiveDateTime::new(MIN_DATE, NaiveTime::MIN);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnInsert {
    Value,
    /// The database's NOW().
    Now,
    /// Left to the database (timestamps).
    Skip,
}

#[derive(Clone, Copy, Debug)]
pub struct Col {
    pub name: &'static str,
    pub on_insert: OnInsert,
    pub update: bool,
    /// Long text typed by staff, cleaned the way POut.StringNote does.
    pub note: bool,
}

/// A column's value, in the types the original program uses.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    I64(i64),
    I32(i32),
    U8(u8),
    F64(f64),
    F32(f32),
    Bool(bool),
    Str(String),
    DateTime(NaiveDateTime),
    Date(NaiveDate),
    Time(TimeDelta),
}

/// Reading is as forgiving as the original PIn: a column stored in another type is converted, and what
/// cannot be converted is that type's empty value.
impl Val {
    pub fn as_i64(&self) -> i64 {
        match self {
            Val::I64(x) => *x,
            Val::I32(x) => *x as i64,
            Val::U8(x) => *x as i64,
            Val::F64(x) => *x as i64,
            Val::F32(x) => *x as i64,
            Val::Bool(x) => *x as i64,
            Val::Str(s) => s.trim().parse().unwrap_or(0),
            _ => 0,
        }
    }
    pub fn as_i32(&self) -> i32 {
        self.as_i64() as i32
    }
    pub fn as_u8(&self) -> u8 {
        self.as_i64() as u8
    }
    pub fn as_bool(&self) -> bool {
        self.as_i64() != 0
    }
    pub fn as_f64(&self) -> f64 {
        match self {
            Val::F64(x) => *x,
            Val::F32(x) => *x as f64,
            Val::Str(s) => s.trim().parse().unwrap_or(0.0),
            _ => self.as_i64() as f64,
        }
    }
    pub fn as_f32(&self) -> f32 {
        match self {
            Val::F32(x) => *x,
            _ => self.as_f64() as f32,
        }
    }
    pub fn as_str(&self) -> String {
        match self {
            Val::Str(s) => s.clone(),
            Val::I64(x) => x.to_string(),
            Val::I32(x) => x.to_string(),
            Val::U8(x) => x.to_string(),
            Val::F64(x) => x.to_string(),
            Val::F32(x) => x.to_string(),
            Val::Bool(x) => (*x as u8).to_string(),
            Val::DateTime(x) => x.to_string(),
            Val::Date(x) => x.to_string(),
            Val::Time(x) => x.num_seconds().to_string(),
        }
    }
    pub fn as_date_time(&self) -> NaiveDateTime {
        match self {
            Val::DateTime(x) => *x,
            Val::Date(x) => x.and_time(NaiveTime::MIN),
            _ => MIN_DATETIME,
        }
    }
    pub fn as_date(&self) -> NaiveDate {
        self.as_date_time().date()
    }
    pub fn as_time(&self) -> TimeDelta {
        match self {
            Val::Time(x) => *x,
            Val::DateTime(x) => x.time() - NaiveTime::MIN,
            _ => TimeDelta::zero(),
        }
    }
}

pub trait Table: Default + Clone {
    const NAME: &'static str;
    /// Index of the primary key in COLS.
    const PK: usize;
    const COLS: &'static [Col];
    fn get(&self, i: usize) -> Val;
    fn set(&mut self, i: usize, v: &Val);
}
