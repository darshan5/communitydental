//! The income transfer logic, printed as TransferRef prints 24.3's (scripts/oracle/TransferRef.cs). Read-only.
//!   income_transfer rig <patNum> <yyyy-MM-dd>    the manager's account entries, then the rigorous transfer's splits
//!   income_transfer fifo <patNum> <yyyy-MM-dd>   the FIFO transfer's splits
//!   income_transfer claim <patNum> <procNums>    the splits a received claim's transfer would insert (today)
//!   income_transfer runrig|runfifo <patNum>      WRITES: the manager's Transfer / FIFO button as of today
use cd_core::income_transfer::{Ae, AeKind, TransferData};
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;
use chrono::NaiveDate;

fn f2(x: f64) -> String {
    let s = format!("{:.2}", x);
    if s == "-0.00" {
        "0.00".into()
    } else {
        s
    }
}

fn entries(list: &[Ae]) {
    for e in list {
        let k = match e.kind {
            AeKind::Proc { .. } => "P",
            AeKind::Adj { .. } => "A",
            AeKind::Faux { .. } => "F",
            AeKind::Split { .. } => "S",
        };
        println!(
            "E|{k}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            e.pri_key,
            e.pat_num,
            e.prov_num,
            e.clinic_num,
            e.proc_num,
            e.adj_num,
            e.pay_plan_num,
            e.pay_plan_charge_num,
            e.debit_type.0,
            e.unearned_type,
            e.date.format("%Y-%m-%d"),
            f2(e.amount_end),
            f2(e.income_amt)
        );
    }
}

fn splits(d: &TransferData, ok: bool) {
    println!("OK|{}|{}", if ok { 1 } else { 0 }, if d.has_invalid_splits { 1 } else { 0 });
    for s in &d.splits {
        println!(
            "S|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            s.pat_num,
            s.prov_num,
            s.clinic_num,
            s.proc_num,
            s.adj_num,
            s.pay_plan_num,
            s.pay_plan_charge_num,
            s.pay_plan_debit_type.0,
            s.unearned_type,
            f2(s.split_amt),
            s.date_pay.format("%Y-%m-%d")
        );
    }
    for l in d.errors.split("\r\n").filter(|l| !l.is_empty()) {
        println!("ERR|{l}");
    }
    for l in d.warnings.split("\r\n").filter(|l| !l.is_empty()) {
        println!("WARN|{l}");
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pat: i64 = a[1].parse().unwrap();
    match a[0].as_str() {
        "rig" => {
            let as_of = NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap();
            let fam = s.family_of(pat).unwrap();
            let list = s.transfer_entries(pat, &fam, Some(as_of), true).unwrap();
            entries(&list);
            let (ok, d) = s.income_transfer_create(list, as_of, pat).unwrap();
            splits(&d, ok);
        }
        "fifo" => {
            let as_of = NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap();
            let d = s.income_transfer_fifo(pat, as_of, Some(as_of)).unwrap();
            splits(&d, true);
        }
        "claim" => {
            let procs: Vec<i64> = a[2].split(',').map(|x| x.parse().unwrap()).collect();
            let fam = s.family_of(pat).unwrap();
            let list = s.transfer_entries(pat, &fam, None, true).unwrap();
            let list: Vec<Ae> = list.into_iter().filter(|e| matches!(e.kind, AeKind::Proc { .. }) && procs.contains(&e.proc_num)).collect();
            let today = s.today();
            let (ok, d) = s.income_transfer_create(list, today, pat).unwrap();
            splits(&d, ok);
        }
        "wintxfr" | "winsave" => {
            let pay_num: i64 = a[2].parse().unwrap();
            let mut f = s.open_payment(pay_num, pat).unwrap();
            assert!(f.transfer, "a transfer payment");
            let fam = f.family.clone();
            let entries = s.transfer_entries_window(pat, &fam, pay_num, &[]).unwrap();
            let today = s.today();
            let (ok, d) = s.income_transfer_create(entries, today, pat).unwrap();
            splits(&d, ok);
            if !ok {
                return;
            }
            let msgs = s.payment_transfer(&mut f).unwrap();
            for m in msgs {
                eprintln!("MSG|{}", m.replace("\r\n", " "));
            }
            for (_, cells) in s.payment_transfer_rows(&f, false).unwrap() {
                println!("R|{}", cells.join("|"));
            }
            if a[0] == "winsave" {
                let inp = cd_core::payment::PayInput { date: cd_core::format::short_date(f.payment.pay_date), amount: "0.00".into(), check_num: f.payment.check_num.clone(), bank_branch: f.payment.bank_branch.clone(), note: f.payment.pay_note.clone(), pay_type: None };
                let mut answered = vec![];
                loop {
                    match s.payment_save(&mut f, &inp, &answered).unwrap() {
                        cd_core::payment::PaySave::Saved => break,
                        cd_core::payment::PaySave::Ask(q) => answered.push(q),
                    }
                }
                println!("SAVED");
            }
        }
        "payastotal" => {
            let fam = s.family_of(pat).unwrap();
            let ins = s.transfer_claims_pay_as_total(pat, &fam, "Automatic transfer of claims pay as total from income transfer.").unwrap();
            println!("INS|{}", ins);
        }
        "runrig" | "runfifo" => {
            let mut m = s.transfer_manager_open(pat).unwrap();
            let msgs = s.transfer_manager_run(&mut m, a[0] == "runrig").unwrap();
            for l in msgs {
                println!("MSG|{}", l.replace("\r\n", " "));
            }
        }
        _ => panic!("unknown mode"),
    }
}
