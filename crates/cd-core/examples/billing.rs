//! Billing on cdtest, step by step as the reference program's billing mode: opt|name=value;..., list|Y/N|0/1|from|to,
//! stmt|nums|name=value;..., stmtdel|nums, unsent.
use cd_core::billing::{modes, FilingChoice};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let kvs = |spec: &str| -> Vec<(String, String)> {
            if spec.is_empty() {
                return vec![];
            }
            spec.split(';').map(|kv| {
                let (k, v) = kv.split_once('=').unwrap();
                (k.to_string(), v.replace('~', "\r\n"))
            }).collect()
        };
        let yn = |v: &str| v == "Y";
        let idx = |v: &str| v.trim_start_matches("idx:").trim_start_matches("sel:").split(',').map(|x| x.parse::<usize>().unwrap()).collect::<Vec<_>>();
        match f[0] {
            "opt" => {
                let (mut o, lists) = s.billing_options_open().unwrap();
                for (k, v) in kvs(f[1]) {
                    match k.as_str() {
                        "textLastStatement" => o.last_statement = v,
                        "checkIncludeChanged" => o.include_changed = yn(&v),
                        "listBillType" => {
                            let i = idx(&v);
                            o.bill_types = if i.contains(&0) { vec![] } else { i.iter().map(|x| lists.bill_types[x - 1].def_num).collect() };
                        }
                        "comboInsFilingCodes" => {
                            let i = idx(&v);
                            o.filing_codes = if i.contains(&0) { FilingChoice::None } else if i.contains(&1) { FilingChoice::All } else { FilingChoice::Some(i.iter().map(|x| lists.filing_codes[x - 2].0).collect()) };
                        }
                        "comboAge" => o.age = idx(&v)[0],
                        "checkBadAddress" => o.bad_address = yn(&v),
                        "checkExcludeInactive" => o.exclude_inactive = yn(&v),
                        "checkShowNegative" => o.show_negative = yn(&v),
                        "checkExcludeInsPending" => o.exclude_ins_pending = yn(&v),
                        "textDaysInsPendingExclude" => o.days_ins_pending = v,
                        "checkExcludeIfProcs" => o.exclude_if_procs = yn(&v),
                        "textExcludeLessThan" => o.exclude_less_than = v,
                        "checkIgnoreInPerson" => o.ignore_in_person = yn(&v),
                        "checkBoxBillShowTransSinceZero" => o.show_since_zero = yn(&v),
                        "textDateStart" => o.date_start = v,
                        "textDateEnd" => o.date_end = v,
                        "checkIntermingled" => o.intermingled = yn(&v),
                        "checkSinglePatient" => o.single_patient = yn(&v),
                        "textNote" => o.note = v,
                        x => panic!("unknown box {x}"),
                    }
                }
                match s.billing_create(&o) {
                    Ok(n) => println!("CREATED {n}"),
                    Err(e) => println!("ERROR {e}"),
                }
            }
            "list" => {
                for r in s.billing_list(f[1] == "Y", f[2] == "1", f[3], f[4]).unwrap() {
                    println!("{}", r.cells.join("|"));
                }
            }
            "stmt" | "stmtdel" => {
                let nums: Vec<i64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
                let mut e = s.statement_open(&nums, false).unwrap();
                if f[0] == "stmtdel" {
                    s.statement_delete(&e).unwrap();
                    println!("DELETED");
                    continue;
                }
                let tri = |v: &str| if v == "?" { None } else { Some(v == "Y") };
                for (k, v) in kvs(f.get(2).copied().unwrap_or("")) {
                    match k.as_str() {
                        "textDate" => e.date = v,
                        "checkIsSent" => e.is_sent = tri(&v),
                        "listMode" => e.mode = Some(modes()[idx(&v)[0]]),
                        "checkHidePayment" => e.hide_payment = tri(&v),
                        "checkSinglePatient" => e.single_patient = tri(&v),
                        "checkIntermingled" => e.intermingled = tri(&v),
                        "checkIsReceipt" => e.is_receipt = tri(&v),
                        "textDateStart" => e.date_start = v,
                        "textDateEnd" => e.date_end = v,
                        "textNote" => e.note = v,
                        "textNoteBold" => e.note_bold = v,
                        "checkBoxBillShowTransSinceZero" => e.show_since_zero = yn(&v),
                        x => panic!("unknown box {x}"),
                    }
                }
                match s.statement_save(&mut e) {
                    Ok(()) => println!("SAVED True"),
                    Err(err) => println!("ERROR {err}"),
                }
            }
            "unsent" => {
                let rows = s.billing_list(false, false, "", "").unwrap();
                println!("UNSENT DELETED {}", s.billing_delete_unsent(&rows).unwrap());
            }
            x => println!("unknown step {x}"),
        }
    }
}
