//! The insurance Blue Book on cdtest, to compare with the reference program BlueBookRef.exe (same modes):
//! bluebook sync claimNum,claimNum,... | est pat procNum,procNum,...
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::*;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "sync" => {
            let nums: Vec<i64> = args[1].split(',').map(|x| x.parse().unwrap()).collect();
            s.blue_book_sync(&nums).unwrap();
        }
        "est" => {
            let pat: i64 = args[1].parse().unwrap();
            let data = s.ins_data(pat).unwrap();
            for n in args[2].split(',') {
                let proc = s.db.select_one::<Procedure>(n.parse().unwrap()).unwrap().unwrap();
                let mut cps = s.db.select::<ClaimProc>("WHERE PatNum = ? ORDER BY LineNumber", (pat,)).unwrap();
                s.compute_estimates(&proc, &mut cps, true, &data, None, true).unwrap();
            }
        }
        "rules" => {
            // "feature|method|useplan|ucr|share|swapUpRow|editRow:limitType:limitValue", as BlueBookRef's rules mode.
            let f: Vec<&str> = args[1].split('|').collect();
            let mut w = s.blue_book_rules_open().unwrap();
            w.feature = f[0].parse().unwrap();
            w.feature_changed();
            w.method = f[1].parse().unwrap();
            w.use_plan_num = f[2] == "1";
            w.ucr_percent = f[3].into();
            let up: usize = f[5].parse().unwrap();
            if up > 0 {
                w.move_rule(Some(up), true).unwrap();
            }
            if !f[6].is_empty() {
                let e: Vec<&str> = f[6].split(':').collect();
                let i: usize = e[0].parse().unwrap();
                let mut ed = w.edit_open(i).unwrap();
                ed.limit_type = e[1].parse().unwrap();
                ed.limit_type_changed();
                if ed.limit_type != 0 {
                    ed.limit_value = e[2].into();
                }
                w.edit_save(i, &ed).unwrap();
            }
            let share = Some(f[4] == "Y");
            let before: Vec<String> = s.db.rows("SELECT ValueString FROM preference WHERE PrefName IN ('InsBlueBookAnonShareEnable','InsBlueBookUsePlanNumOverride','InsBlueBookAllowedFeeMethod','AllowedFeeSchedsAutomate','InsBlueBookUcrFeePercent') ORDER BY PrefName", ()).unwrap().iter().map(|r| r[0].as_str()).collect();
            let r = s.blue_book_rules_save(&mut w, None, share).unwrap();
            let after: Vec<String> = s.db.rows("SELECT ValueString FROM preference WHERE PrefName IN ('InsBlueBookAnonShareEnable','InsBlueBookUsePlanNumOverride','InsBlueBookAllowedFeeMethod','AllowedFeeSchedsAutomate','InsBlueBookUcrFeePercent') ORDER BY PrefName", ()).unwrap().iter().map(|r| r[0].as_str()).collect();
            assert!(matches!(r, cd_core::bluebook::RulesSaved::Done(None)), "{r:?}");
            println!("changed {}", if before != after { "True" } else { "False" });
        }
        m => panic!("unknown mode {m}"),
    }
}
