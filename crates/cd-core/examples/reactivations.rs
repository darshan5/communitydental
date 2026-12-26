//! The Recall list's Reactivations tab and the commlog window on cdtest, as RecallRef.exe:
//! reactgrid|from|to|group|dnc|exclInactive|prov|clinic|site|billing|sort|show, reactedit|patNum|reactNum|statusIndex|dnc|note[|del],
//! reactstatus|pat:reactNum,...|statusDefNum, reactcomm|patnums, commsave|patNum|type|mode|sent|date text|note|points (a new commlog
//! through the full window; prints its CommlogNum), commedit|commlogNum|mode|note|points, commdel|commlogNum, commparse|text.
use cd_core::{auth, open};
use cd_db::Settings;

fn save_draft(s: &mut cd_core::Session, d: &mut cd_core::recall_list::CommlogDraft) {
    // FrmCommItem for the first patient (saved as it opens), then CommCreate's copies.
    let mut e = s.comm_edit_open(d.commlog.clone(), true).unwrap();
    d.commlog = s.comm_edit_save(&mut e, None).unwrap();
    s.react_commlog_copies(d).unwrap();
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut v = s.react_open().unwrap();
    for a in std::env::args().skip(1) {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "reactgrid" => {
                let fl = &mut v.filter;
                fl.date_from = f[1].into();
                fl.date_to = f[2].into();
                fl.group_families = f[3] == "Y";
                fl.show_do_not_contact = f[4] == "Y";
                fl.exclude_inactive = f[5] == "Y";
                fl.prov_num = f[6].parse().unwrap();
                fl.clinic = f[7].parse::<i64>().ok().filter(|c| *c >= 0);
                fl.site_num = f[8].parse().unwrap();
                fl.billing_type = f[9].parse().unwrap();
                fl.sort = f[10].parse().unwrap();
                fl.show = f[11].parse().unwrap();
                if let Err(e) = s.react_fill(&mut v) {
                    println!("MSG {e}");
                    continue;
                }
                println!("REACT");
                for r in &v.rows {
                    println!(
                        "{} r{} g{} s{} n{} d{} | {}",
                        r.pat_num,
                        r.reactivation_num,
                        r.guarantor,
                        r.status,
                        r.num_reminders,
                        r.do_not_contact as i32,
                        r.cells.join(" | ").replace("\r\n", "~")
                    );
                }
            }
            "reactedit" => {
                let pat: i64 = f[1].parse().unwrap();
                let mut e = s.react_edit_open(pat, f[2].parse().unwrap()).unwrap();
                println!("LAST {} | NAME {}", e.date_last_contacted, e.pat_name);
                if f.get(6) == Some(&"del") {
                    s.react_edit_delete(&e).unwrap();
                    println!("RESULT Abort");
                    continue;
                }
                e.status = f[3].parse().unwrap();
                e.do_not_contact = f[4] == "Y";
                e.note = f[5].into();
                let r = s.react_edit_save(&mut e).unwrap();
                println!("RESULT {}", match r {
                    cd_core::reactivations::ReactSaved::Saved => "OK",
                    cd_core::reactivations::ReactSaved::StatusChanged => "Yes",
                    cd_core::reactivations::ReactSaved::Deleted => "Abort",
                });
                if r == cd_core::reactivations::ReactSaved::StatusChanged {
                    let mut d = s.react_commlog(&v, &[pat], true, e.reactivation.reactivation_status).unwrap();
                    println!("NOTE {}", d.commlog.note);
                    save_draft(&mut s, &mut d);
                }
            }
            "reactstatus" => {
                let st: i64 = f[2].parse().unwrap();
                v.set_status = v.statuses.iter().position(|d| d.def_num == st).map_or(0, |i| i + 1);
                // The rows as the grid would hold them.
                v.rows = f[1]
                    .split(',')
                    .map(|one| {
                        let (p, r) = one.split_once(':').unwrap();
                        cd_core::reactivations::ReactRow { pat_num: p.parse().unwrap(), reactivation_num: r.parse().unwrap(), ..Default::default() }
                    })
                    .collect();
                let idx: Vec<usize> = (0..v.rows.len()).collect();
                let mut d = s.react_set_status(&v, &idx).unwrap();
                println!("NOTE {}", d.commlog.note);
                save_draft(&mut s, &mut d);
            }
            "reactcomm" => {
                let pats: Vec<i64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
                v.rows = pats.iter().map(|p| cd_core::reactivations::ReactRow { pat_num: *p, ..Default::default() }).collect();
                let mut d = s.react_commlog(&v, &pats, false, 0).unwrap();
                save_draft(&mut s, &mut d);
            }
            "commsave" => {
                let c = cd_model::Commlog {
                    pat_num: f[1].parse().unwrap(),
                    comm_date_time: chrono::Local::now().naive_local(),
                    user_num: s.user.user_num,
                    ..Default::default()
                };
                let mut e = s.comm_edit_open(c, true).unwrap();
                let ty: i64 = f[2].parse().unwrap();
                e.type_idx = e.types.iter().position(|d| d.def_num == ty);
                e.mode = f[3].parse().unwrap();
                e.sent = f[4].parse().unwrap();
                e.date_text = f[5].into();
                e.note = f[6].replace('~', "\r\n");
                let points = f.get(7).copied().filter(|p| !p.is_empty());
                if points.is_some() {
                    s.comm_edit_signed(&mut e);
                }
                match s.comm_edit_save(&mut e, points) {
                    Ok(c) => println!("SAVED {}", c.commlog_num),
                    Err(err) => println!("MSG {}", err.0.replace("\r\n", "~")),
                }
            }
            "commedit" => {
                let c = s.db.select_one::<cd_model::Commlog>(f[1].parse().unwrap()).unwrap().unwrap();
                let mut e = s.comm_edit_open(c, false).unwrap();
                println!("SHOWN {} invalid={} date={} type={:?}", e.sig.points, e.sig.invalid, e.date_text, e.type_idx);
                e.mode = f[2].parse().unwrap();
                e.note = f[3].into();
                // A change clears the signature (an empty box saves "").
                let points = f.get(4).copied().unwrap_or("");
                if !points.is_empty() {
                    s.comm_edit_signed(&mut e);
                }
                s.comm_edit_save(&mut e, Some(points)).unwrap();
                println!("SAVED {}", e.commlog.commlog_num);
            }
            "commdel" => {
                let c = s.db.select_one::<cd_model::Commlog>(f[1].parse().unwrap()).unwrap().unwrap();
                let e = s.comm_edit_open(c, false).unwrap();
                match s.comm_edit_delete(&e) {
                    Ok(()) => println!("DELETED"),
                    Err(err) => println!("MSG {}", err.0),
                }
            }
            "commparse" => {
                let mut e = cd_core::commlog_edit::CommEdit { is_new: true, date_text: f[1].into(), ..Default::default() };
                // Only the date check and parse (no insert): an unsaved copy.
                let t = e.date_text.split_whitespace().collect::<Vec<_>>().join(" ");
                match cd_core::format::parse_date_time(&t) {
                    Some(d) if !e.date_text.trim().is_empty() => println!("OK {}", d.format("%Y-%m-%d %H:%M:%S")),
                    _ => println!("ERR {}", if e.date_text.trim().is_empty() { "Date / Time is required~" } else { "Date / Time is invalid~" }),
                }
                e.note.clear();
            }
            _ => println!("? {a}"),
        }
    }
}
