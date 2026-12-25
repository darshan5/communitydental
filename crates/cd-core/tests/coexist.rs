//! Sharing a database with 24.3: rows written here keep the columns 24.3 reads. Run against a database with 24.3's
//! own schema with CD_TEST_DB (for example cd243); against cdtest it checks the same round trip under the fork's names.
use cd_db::{Db, Settings};
use cd_model::*;

fn db() -> Db {
    Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap()
}

#[test]
fn task_category_round_trips_in_the_databases_column() {
    let mut db = db();
    let col = db.db_column("task", "Category").expect("task has a category column");
    let mut t = Task { descript: "coexist check".into(), category: 4242, ..Default::default() };
    let num = db.insert(&mut t).unwrap();
    let stored = db.rows(&format!("SELECT {col} FROM task WHERE TaskNum = ?"), (num,)).unwrap()[0][0].as_i64();
    let back = db.select_one::<Task>(num).unwrap().unwrap();
    let mut changed = back.clone();
    changed.category = 4343;
    db.update(&changed, &back).unwrap();
    let updated = db.rows(&format!("SELECT {col} FROM task WHERE TaskNum = ?"), (num,)).unwrap()[0][0].as_i64();
    db.execute("DELETE FROM task WHERE TaskNum = ?", (num,)).unwrap();
    assert_eq!((stored, back.category, updated), (4242, 4242, 4343));
}

#[test]
fn model_insert_leaves_out_columns_the_database_lacks() {
    // eclipboardsheetdef.SheetDefNumsConsidered exists only in the newer layout; on 24.3's schema the insert skips it.
    let mut db = db();
    let has = db.has_column("eclipboardsheetdef", "SheetDefNumsConsidered");
    let mut e = EClipboardSheetDef { sheet_def_num: 987654, sheet_def_nums_considered: "1,2".into(), ..Default::default() };
    let num = db.insert(&mut e).unwrap();
    let back = db.select_one::<EClipboardSheetDef>(num).unwrap().unwrap();
    db.execute("DELETE FROM eclipboardsheetdef WHERE EClipboardSheetDefNum = ?", (num,)).unwrap();
    assert_eq!(back.sheet_def_num, 987654);
    assert_eq!(back.sheet_def_nums_considered, if has { "1,2" } else { "" });
}
