//! Setup > Security on cdtest, as the reference program SetupSecRef: steps (one per argument), as there.
use cd_core::{auth, open};
use cd_db::Settings;

fn kv(spec: &str) -> Vec<(String, String)> {
    spec.split(';').filter(|x| !x.is_empty()).map(|x| {
        let (k, v) = x.split_once('=').unwrap();
        (k.to_string(), v.to_string())
    }).collect()
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut v = s.security_open().unwrap();
    for a in std::env::args().skip(1) {
        let f: Vec<&str> = a.split('|').collect();
        s.security_refresh(&mut v).unwrap();
        let r: cd_core::Result<()> = (|| {
            match f[0] {
                "tree" => {
                    let groups: Vec<i64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
                    println!("TREE");
                    for t in v.tree(&groups) {
                        println!("{}|{}|{}", t.depth, t.status, t.text);
                    }
                }
                "click" => {
                    let g: i64 = f[1].parse().unwrap();
                    let p: i64 = f[2].parse().unwrap();
                    let row = v.tree(&[g]).into_iter().find(|t| t.perm == p).unwrap();
                    let out = s.security_perm_click(&mut v, g, &row)?;
                    if out != cd_core::setup_security::PermClick::Done {
                        println!("OPENS {out:?}");
                    }
                }
                "setall" => s.security_set_all(&mut v, f[1].parse().unwrap())?,
                "setnone" => s.security_set_none(&mut v, f[1].parse().unwrap())?,
                "dates" => {
                    let g: i64 = f[1].parse().unwrap();
                    let p: i64 = f[2].parse().unwrap();
                    let gp = s.security_perm_for_dates(g, p)?.unwrap_or(cd_model::GroupPermission { user_group_num: g, perm_type: cd_model::EnumPermType(p), ..Default::default() });
                    // The window alone (the tree's follow-ups for a new ProcExistingEdit are separate in 24.3).
                    s.security_perm_dates(&mut v, gp, f[3], f[4])?;
                }
                "adj" => {
                    let chosen: Vec<i64> = f[2].split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                    s.security_adj_types_save(&mut v, f[1].parse().unwrap(), &chosen)?;
                }
                "grpsave" => {
                    let n: i64 = f[1].parse().unwrap();
                    let mut g = if n == 0 { cd_model::UserGroup::default() } else { v.groups.iter().find(|x| x.user_group_num == n).cloned().unwrap() };
                    g.description = f[2].to_string();
                    s.security_group_save(&mut v, &mut g, n == 0)?;
                }
                "grpdel" => {
                    let g = v.groups.iter().find(|x| x.user_group_num == f[1].parse::<i64>().unwrap()).cloned().unwrap();
                    s.security_group_delete(&mut v, &g)?;
                }
                "users" => {
                    v.filter = f[1].parse().unwrap();
                    v.group_filter = f[2].parse().ok();
                    v.search = f[3].to_string();
                    v.show_hidden = f[4] == "Y";
                    println!("USERS");
                    for (_, r) in v.user_rows() {
                        println!("{}", r.join(" | "));
                    }
                }
                "usersave" => {
                    let n: i64 = f[1].parse().unwrap();
                    let mut e = s.security_user_open(if n == 0 { None } else { Some(n) })?;
                    for (k, val) in kv(f.get(2).copied().unwrap_or("")) {
                        match k.as_str() {
                            "name" => e.user.user_name = val,
                            "hid" => e.user.is_hidden = val == "Y",
                            "reset" => e.user.is_password_reset_required = val == "Y",
                            "logoff" => e.logoff = val,
                            "badge" => e.user.badge_id = val,
                            "groups" => e.selected_groups = val.split(',').map(|x| e.groups[x.parse::<usize>().unwrap()].user_group_num).collect(),
                            "emp" => e.emp_index = val.parse().unwrap(),
                            "prov" => e.prov_index = val.parse().unwrap(),
                            "alerts" => {
                                e.alert_selected = vec![false; e.alert_cats.len()];
                                for x in val.split(',').filter(|x| !x.is_empty()) {
                                    e.alert_selected[x.parse::<usize>().unwrap()] = true;
                                }
                            }
                            "pw" => s.security_password_set(&mut e, &val)?,
                            _ => panic!("{k}"),
                        }
                    }
                    s.security_user_save(&mut e)?;
                    println!("SAVED OK");
                }
                "global" => {
                    let mut g = s.global_security_open()?;
                    for (k, val) in kv(f.get(1).copied().unwrap_or("")) {
                        let y = val == "Y";
                        match k.as_str() {
                            "checkAllowLogoffOverride" => g.allow_override = y,
                            "checkPasswordsMustBeStrong" => g.must_be_strong = y,
                            "checkPasswordsStrongIncludeSpecial" => g.include_special = y,
                            "checkPasswordForceWeakToStrong" => g.weak_to_strong = y,
                            "checkTimecardSecurityEnabled" => g.timecard_security = y,
                            "checkCannotEditPastPayPeriods" => g.cant_edit_past = y,
                            "checkCannotEditOwn" => g.cant_edit_own = y,
                            "checkLogOffWindows" => g.logoff_windows = y,
                            "checkUserNameManualEntry" => g.manual_user_name = y,
                            "checkBadgeLogIn" => g.badge_password = y,
                            "checkDisableBackupReminder" => g.disable_backup_reminder = y,
                            "minutes" => g.logoff_minutes = val,
                            "group" => g.default_group = val.parse::<i64>().ok().filter(|x| *x >= 0).map(|x| x as usize),
                            _ => panic!("{k}"),
                        }
                    }
                    s.global_security_save(&g)?;
                    println!("SAVED OK");
                }
                "lock" => s.security_lock_save(f[1], f[2], f[3] == "Y", Some(true))?,
                "checkpw" => {
                    let ok = auth::log_on(open(&settings).unwrap(), f[1], f[2]).is_ok();
                    let wrong = auth::log_on(open(&settings).unwrap(), f[1], &format!("{}x", f[2])).is_ok();
                    println!("CHECKPW {} {} wrong={}", f[1], if ok { "True" } else { "False" }, if wrong { "True" } else { "False" });
                }
                x => println!("ERR unknown step {x}"),
            }
            Ok(())
        })();
        if let Err(e) = r {
            println!("ERR {}", e.0);
        }
    }
}
