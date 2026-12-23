//! The adjustment window's rules on cdtest, printed or saved as the reference program's modes do:
//! adjust procselect pat:calc... | adjinfo proc:adj:cur... | adjnew pat:proc:defNum:amount:note... |
//! adjedit adj:defNum:amount:prov... | adjdel adj...
use cd_core::account_entries::CreditCalc;
use cd_core::adjust::{AdjInput, AdjQuestion, AdjSave};
use cd_core::format::short_date;
use cd_core::{auth, open, Session};
use cd_db::Settings;

fn save(s: &mut Session, v: &cd_core::adjust::AdjustView, def_num: i64, amount: f64, prov: i64, note: &str) -> cd_core::Result<()> {
    let proc_date = if v.adj.proc_num != 0 { short_date(s.db.select_one::<cd_model::Procedure>(v.adj.proc_num)?.unwrap().proc_date) } else { v.proc_date.clone() };
    let inp = AdjInput {
        adj_date: v.adj_date.clone(),
        proc_date,
        amount: format!("{amount:.2}"),
        sel_pos: v.pos.iter().position(|d| d.def_num == def_num),
        sel_neg: v.neg.iter().position(|d| d.def_num == def_num),
        prov_num: prov,
        clinic_num: v.adj.clinic_num,
        note: note.into(),
        proc_num: v.adj.proc_num,
    };
    let mut answered = vec![];
    loop {
        match s.adjust_save(v, &inp, &answered)? {
            AdjSave::Saved => return Ok(()),
            AdjSave::Ask(q) => answered.push(q),
        }
        let _: Option<AdjQuestion> = None;
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("mode");
    for a in args {
        let f: Vec<&str> = a.split(':').collect();
        let r: cd_core::Result<()> = (|| {
            match mode.as_str() {
                "procselect" => {
                    let calc = [CreditCalc::IncludeAll, CreditCalc::AllocatedOnly, CreditCalc::ExcludeAll][f[1].parse::<usize>().unwrap()];
                    let p = s.proc_picker(f[0].parse().unwrap(), Some(calc))?;
                    for r in p.rows {
                        println!("{}|{}|{}", a, r.proc.proc_num, r.cells.join("|"));
                    }
                }
                "adjinfo" => {
                    let i = s.adjust_proc_info(f[0].parse().unwrap(), f[1].parse().unwrap(), f[2].parse().unwrap())?;
                    println!("{}:{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}", f[0], f[1], i.proc_date, i.prov, i.tooth, i.descript, i.fee, i.writeoff, i.ins_paid, i.ins_est, i.adj, i.pat_paid, i.adj_cur, i.remaining);
                }
                "adjnew" => {
                    let proc: i64 = f[1].parse().unwrap();
                    let adj = s.new_adjustment(f[0].parse().unwrap(), if proc == 0 { &[] } else { std::slice::from_ref(&proc) })?;
                    let p = adj.pat_num;
                    let v = s.adjust_open(adj, true, p)?;
                    let prov = v.adj.prov_num;
                    save(&mut s, &v, f[2].parse().unwrap(), f[3].parse().unwrap(), prov, f[4])?;
                }
                "adjedit" => {
                    let adj = s.db.select_one::<cd_model::Adjustment>(f[0].parse().unwrap())?.unwrap();
                    let note = adj.adj_note.clone();
                    let p = adj.pat_num;
                    let v = s.adjust_open(adj, false, p)?;
                    save(&mut s, &v, f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap(), &note)?;
                }
                "adjdel" => {
                    let adj = s.db.select_one::<cd_model::Adjustment>(f[0].parse().unwrap())?.unwrap();
                    let p = adj.pat_num;
                    let v = s.adjust_open(adj, false, p)?;
                    s.adjust_delete(&v)?;
                }
                _ => panic!("unknown mode"),
            }
            Ok(())
        })();
        if let Err(e) = r {
            println!("refused {a}: {}", e.0);
        }
    }
}
