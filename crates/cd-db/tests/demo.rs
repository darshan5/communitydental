//! Needs `cdtest`, a throwaway copy of the demo database, on 127.0.0.1:3306.
use cd_db::{Db, Settings};
use cd_model::*;

fn db() -> Db {
    Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

macro_rules! read_all {
    ($($t:ident),* $(,)?) => {
        fn read_every_table(db: &mut Db) -> (usize, usize, Vec<String>, Vec<String>) {
            let (mut tables, mut rows) = (0, 0);
            let (mut absent, mut unknown) = (vec![], vec![]);
            $(
                if db.has_table(<$t as table::Table>::NAME) {
                    tables += 1;
                    rows += db.select::<$t>("LIMIT 2000", ()).unwrap_or_else(|e| panic!("{}: {e}", stringify!($t))).len();
                    let known: Vec<String> = <$t as table::Table>::COLS.iter().map(|c| c.name.to_lowercase()).collect();
                    for c in db.columns(<$t as table::Table>::NAME).unwrap() {
                        if !known.contains(c) { unknown.push(format!("{}.{c}", <$t as table::Table>::NAME)); }
                    }
                } else { absent.push(<$t as table::Table>::NAME.to_string()); }
            )*
            (tables, rows, absent, unknown)
        }
    };
}
for_each_table!(read_all);

#[test]
fn every_table_reads() {
    let mut db = db();
    let (tables, rows, absent, mut unknown) = read_every_table(&mut db);
    unknown.sort();
    println!("{tables} tables read, {rows} rows; {} model tables not in this database; columns the model lacks: {unknown:?}", absent.len());
    assert!(tables > 400, "{tables}");
}

#[test]
fn values_are_right() {
    let mut db = db();
    let p = db.select_one::<Patient>(21).unwrap().unwrap();
    assert_eq!((p.l_name.as_str(), p.f_name.as_str(), p.birthdate.to_string().as_str()), ("Zarren", "Bob", "1951-06-09"));
    let procs = db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus = ?", (21, ProcStat::TP.0)).unwrap();
    assert!(procs.iter().any(|x| x.proc_fee == 1500.0));
}

#[test]
fn insert_update_round_trip() {
    let mut db = db();
    let mut c = Commlog { pat_num: 21, comm_date_time: db.now().unwrap(), note: "cd-db test\nsecond line".into(), user_num: 1, mode: CommItemMode::Phone, ..Default::default() };
    let key = db.insert(&mut c).unwrap();
    let read = db.select_one::<Commlog>(key).unwrap().unwrap();
    assert_eq!(read.note, "cd-db test\r\nsecond line");
    assert_eq!((read.mode, read.comm_date_time, read.pat_num), (CommItemMode::Phone, c.comm_date_time, 21));
    assert!(read.date_t_entry > table::MIN_DATETIME, "NOW() on insert");
    assert_eq!(read.date_time_end, table::MIN_DATETIME);
    let mut changed = read.clone();
    changed.note = "changed".into();
    assert!(db.update(&changed, &read).unwrap());
    assert!(!db.update(&changed, &changed.clone()).unwrap());
    assert_eq!(db.select_one::<Commlog>(key).unwrap().unwrap().note, "changed");
}

#[test]
fn security_hash_left_alone() {
    // Rows with a SecurityHash column are written like any other; an existing hash is never changed.
    let mut db = db();
    let old = db.select_one::<Patient>(21).unwrap().unwrap();
    let mut new = old.clone();
    new.hm_phone = "(625)879-0000".into();
    assert!(db.update(&new, &old).unwrap());
    let read = db.select_one::<Patient>(21).unwrap().unwrap();
    assert_eq!((read.hm_phone.as_str(), read.security_hash.as_str()), ("(625)879-0000", old.security_hash.as_str()));
    assert!(db.update(&old, &read).unwrap(), "put the phone back");
    let mut appt = Appointment { pat_num: 21, apt_status: ApptStatus::Scheduled, pattern: "//XX//".into(), ..Default::default() };
    let num = db.insert(&mut appt).unwrap();
    assert_eq!(db.select_one::<Appointment>(num).unwrap().unwrap().security_hash, "");
    assert_eq!(db.execute("DELETE FROM appointment WHERE AptNum = ?", (num,)).unwrap(), 1);
}
