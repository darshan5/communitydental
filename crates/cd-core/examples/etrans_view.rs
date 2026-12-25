//! The electronic transaction windows on cdtest, with the same modes and output as the reference program
//! EtransRef.exe: x277 <file>, etrans <etransNum>, esave <etransNum> <note> <ackNote|->, eprinted <etransNum> <note>,
//! track <claimNum> <statusIdx> <errIdx> <note> <trackingNum|0>.
use cd_core::etrans_view::{view_277, TrackSave};
use cd_core::x277::X277;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a[0] == "x277" {
        let text = std::fs::read_to_string(&a[1]).unwrap();
        let x = match X277::parse(&text) {
            Ok(x) => x,
            Err(e) => {
                println!("INVALID Claim Status Response not valid.  An error occurred while loading: | {}", e.replace("\r\n", " | "));
                return;
            }
        };
        // FillHeader comes before FillGrid, which throws on a bad claim.
        println!("TITLE Claim Status Response From {} {}", x.info_source_type(), x.info_source_name());
        println!("DATES {} {}", cd_core::format::short_date_raw(x.receipt_date()), cd_core::format::short_date_raw(x.process_date()));
        match view_277(&x, text) {
            Ok(v) => {
                println!("COLS {}", v.columns.join("|"));
                for r in &v.rows {
                    println!("ROW {}", r.join("|"));
                }
                println!("TOTALS {} {} {} {}", v.quantity_accepted, v.quantity_rejected, v.amount_accepted, v.amount_rejected);
            }
            Err(e) => println!("ERROR {}", e.replace("\r\n", " | ")),
        }
        return;
    }
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let r = (|| -> Result<(), String> {
        match a[0].as_str() {
            "etrans" => {
                let v = s.etrans_view_open(a[1].parse().unwrap()).map_err(|e| e.0)?;
                println!("MSG {}", v.message_text.replace("\r\n", "\\n"));
                println!("BOXES {}|{}|{}|{}|{}|{}", v.date_time_trans, v.claim_num, v.batch_number, v.trans_set_num, v.ack_code, v.note);
                match &v.ack {
                    Some(_) => println!("ACK {}|{}|{}", v.ack_message.replace("\r\n", "\\n"), v.ack_date_time, v.ack_note),
                    None => println!("NOACK"),
                }
            }
            "esave" => {
                let mut v = s.etrans_view_open(a[1].parse().unwrap()).map_err(|e| e.0)?;
                v.note = a[2].clone();
                if a[3] != "-" {
                    v.ack_note = a[3].clone();
                }
                s.etrans_view_save(&v).map_err(|e| e.0)?;
                println!("SAVED");
            }
            "eprinted" => {
                let mut v = s.etrans_view_open(a[1].parse().unwrap()).map_err(|e| e.0)?;
                v.note = a[2].clone();
                s.etrans_view_printed(&v).map_err(|e| e.0)?;
                println!("SAVED");
            }
            "track" => {
                let claim: i64 = a[1].parse().unwrap();
                let tn: i64 = a[5].parse().unwrap();
                let existing = if tn == 0 { None } else { s.claim_track_rows(claim).map_err(|e| e.0)?.into_iter().map(|r| r.tracking).find(|t| t.claim_tracking_num == tn) };
                let mut v = s.claim_track_open(vec![claim], "", existing).map_err(|e| e.0)?;
                println!("STATUSES {}", v.statuses.iter().map(|x| x.0.to_string()).collect::<Vec<_>>().join(","));
                println!("ERRORS {}", v.errors.iter().map(|x| x.0.to_string()).collect::<Vec<_>>().join(","));
                let si: i64 = a[2].parse().unwrap();
                v.status = if si < 0 { None } else { Some(si as usize) };
                v.error = a[3].parse().unwrap();
                v.note = a[4].clone();
                match s.claim_track_save(&mut v, false) {
                    Err(e) => println!("MSG {}", e.0),
                    Ok((TrackSave::AskNone, _)) => {
                        println!("ASK none");
                        let (_, saved) = s.claim_track_save(&mut v, true).map_err(|e| e.0)?;
                        println!("SAVED err={}", saved[0].tracking_error_def_num);
                    }
                    Ok((TrackSave::Saved, saved)) => println!("SAVED err={}", saved[0].tracking_error_def_num),
                }
            }
            _ => return Err("Unknown mode.".into()),
        }
        Ok(())
    })();
    if let Err(e) = r {
        println!("ERROR {}", e.replace("\r\n", " | "));
    }
}
