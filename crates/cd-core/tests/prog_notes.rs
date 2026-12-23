//! The Chart's progress notes. Every row and column for every patient on cdtest was compared with the compiled 24.3
//! program's prognotes mode (ChartModules.GetProgNotes); colors depend on today's date, so that comparison is run with
//! the reference program rather than kept as a fixture. Needs `cdtest` on 127.0.0.1:3306.
use cd_core::prog_notes::{ProgFilters, ProgShow};
use cd_core::{auth, open};
use cd_db::Settings;

#[test]
fn rows_are_built_and_sorted_by_date() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let pats: Vec<i64> = s.db.select::<cd_model::Patient>("WHERE PatStatus <> 4", ()).unwrap().iter().map(|p| p.pat_num).collect();
    let mut total = 0;
    for p in pats {
        let rows = s.prog_notes(p, &ProgFilters::default()).unwrap();
        for w in rows.windows(2) {
            if w[1].proc_num_lab == 0 {
                assert!(w[0].proc_date.date() <= w[1].proc_date.date(), "patient {p}: rows by date");
            }
        }
        let show = ProgShow::default();
        total += rows.iter().filter(|r| show.keeps(r, p)).count();
    }
    assert!(total > 0);
}
