//! The email inbox on cdtest, as the reference program's email mode: grid, tab|0/1, addr|i, hidden|Y/N, failed|Y/N,
//! src|m,..|a,.., read|nums, unread|nums, chpat|nums|pat, showin|nums|Y|N|Y|N, delete|nums, search|body|email|pat|attach|from|to,
//! clear, open|num.
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut v = match s.inbox_open() {
        Ok(v) => v,
        Err(e) => {
            println!("MSG {e}");
            return;
        }
    };
    let nums = |t: &str| t.split(',').filter(|x| !x.is_empty()).map(|x| x.parse::<i64>().unwrap()).collect::<Vec<_>>();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        // Only rows shown can be selected.
        let shown: Vec<i64> = if v.sent_tab { v.sent_rows() } else { v.inbox_rows() }.iter().map(|r| r.email_message_num).collect();
        let idx = nums;
        let nums = |t: &str| nums(t).into_iter().filter(|n| shown.contains(n)).collect::<Vec<_>>();
        let r: Result<(), cd_core::Error> = (|| {
            match f[0] {
                "grid" => {
                    for (title, rows) in [if v.sent_tab { ("SENT", v.sent_rows()) } else { ("INBOX", v.inbox_rows()) }] {
                        println!("{title}");
                        for r in rows {
                            println!("{}{} | {}", if r.bold { "B " } else { "  " }, r.email_message_num, r.cells.join(" | "));
                        }
                    }
                }
                "tab" => v.sent_tab = f[1] == "1",
                "addr" => s.inbox_set_address(&mut v, f[1].parse().unwrap())?,
                "hidden" => v.show_hidden = f[1] == "Y",
                "failed" => v.show_failed = f[1] == "Y",
                "src" => {
                    let (m, a) = (idx(f[1]), idx(f[2]));
                    for (i, x) in v.manual_sources.iter_mut().enumerate() {
                        x.1 = m.contains(&(i as i64));
                    }
                    for (i, x) in v.automated_sources.iter_mut().enumerate() {
                        x.1 = a.contains(&(i as i64));
                    }
                }
                "read" | "unread" => s.inbox_mark(&mut v, &nums(f[1]), f[0] == "read")?,
                "chpat" => println!("MSG {}", s.inbox_change_patient(&mut v, &nums(f[1]), f[2].parse().unwrap())?),
                "showin" => {
                    let showing: Vec<bool> = f[2..6].iter().map(|x| *x == "Y").collect();
                    s.inbox_set_show_in(&mut v, &nums(f[1]), &showing)?;
                }
                "delete" => s.inbox_delete(&mut v, &nums(f[1]))?,
                "search" => {
                    v.search_body = f[1].into();
                    v.search_email = f[2].into();
                    v.search_pat = f[3].parse().unwrap();
                    v.search_attach = f[4] == "Y";
                    v.date_from = f[5].into();
                    v.date_to = f[6].into();
                    s.inbox_search_start(&mut v)?;
                }
                "clear" => s.inbox_search_clear(&mut v),
                "debug" => {
                    for a in &v.addresses {
                        println!("ADDR {} {}", a.label, a.address.sender_address);
                    }
                    println!("idx {} inbox {} sent {} from {} to {}", v.address_index, v.inbox.len(), v.sent.len(), v.date_from, v.date_to);
                }
                "open" => {
                    for n in nums(f[1]) {
                        s.inbox_open_message(&mut v, n)?;
                    }
                }
                x => panic!("{x}"),
            }
            Ok(())
        })();
        if let Err(e) = r {
            println!("MSG {e}");
        }
    }
}
