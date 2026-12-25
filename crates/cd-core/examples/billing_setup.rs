//! The billing setup windows, mode for mode with the reference program SetupBillRef (same output):
//!   billing_setup dungrid <cur> <spec> | dunedit <num|new:clinic> <spec> save|delete | dundup <num>
//!   billing_setup defaults <cur> <limited Y/N> <spec> | emaillist | emaildefault <row> <notify Y/N>
//!   billing_setup emailsave <interval> <disclaimer Y/N> | emailedit <num|new> <spec> save|delete
use cd_core::{auth, open, Session};
use cd_db::Settings;

fn session() -> Session {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap()
}

fn spec(s: &str) -> Vec<(String, String)> {
    if s.is_empty() {
        return vec![];
    }
    s.split(';').map(|kv| {
        let (k, v) = kv.split_once('=').unwrap();
        (k.to_string(), v.replace('~', "\r\n"))
    }).collect()
}

fn sel(v: &str) -> Vec<usize> {
    v.strip_prefix("sel:").unwrap_or("").split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect()
}

fn idx(v: &str) -> usize {
    v.strip_prefix("idx:").unwrap().parse().unwrap()
}

fn y(v: &str) -> bool {
    v == "Y"
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut s = session();
    match a[0].as_str() {
        "dungrid" => {
            cd_core::clinics::set_current_raw(a[1].parse().unwrap());
            let mut v = s.dunning_setup_open().unwrap();
            for (k, val) in spec(a.get(2).map_or("", |x| x.as_str())) {
                match k.as_str() {
                    "listBill" => v.f_bill = sel(&val),
                    "radioAny" if y(&val) => v.f_age = 0,
                    "radio30" if y(&val) => v.f_age = 1,
                    "radio60" if y(&val) => v.f_age = 2,
                    "radio90" if y(&val) => v.f_age = 3,
                    "radioU" if y(&val) => v.f_ins = 0,
                    "radioY" if y(&val) => v.f_ins = 1,
                    "radioN" if y(&val) => v.f_ins = 2,
                    "textAdv" => v.f_adv = val,
                    _ => {}
                }
            }
            for (_, r) in v.rows() {
                println!("R|{}", r.join("|").replace("\r\n", "~"));
            }
        }
        "dunedit" => {
            let v = s.dunning_setup_open().unwrap();
            let mut e = if let Some(c) = a[1].strip_prefix("new:") {
                let d = cd_model::Dunning { clinic_num: c.parse().unwrap(), ..Default::default() };
                let mut e = s.dunning_edit_open(&v, &d);
                e.is_new = true;
                e
            } else {
                let d = v.all.iter().find(|d| d.dunning_num == a[1].parse::<i64>().unwrap()).unwrap().clone();
                s.dunning_edit_open(&v, &d)
            };
            for (k, val) in spec(&a[2]) {
                match k.as_str() {
                    "listBillType" => e.bill_type = sel(&val).first().copied().unwrap_or(0),
                    "radioAny" if y(&val) => e.age = 0,
                    "radio30" if y(&val) => e.age = 1,
                    "radio60" if y(&val) => e.age = 2,
                    "radio90" if y(&val) => e.age = 3,
                    "radioU" if y(&val) => e.ins = 0,
                    "radioY" if y(&val) => e.ins = 1,
                    "radioN" if y(&val) => e.ins = 2,
                    "textDaysInAdvance" => e.days = val,
                    "textDunMessage" => e.message = val,
                    "textMessageBold" => e.bold = val,
                    "textEmailSubject" => e.email_subject = val,
                    "textEmailBody" => e.email_body = val,
                    "checkSuperFamily" => e.super_family = y(&val),
                    _ => panic!("unknown key {k}"),
                }
            }
            let r = if a[3] == "save" { s.dunning_edit_save(&v, &e) } else { s.dunning_edit_delete(&e) };
            match r {
                Ok(()) => println!("RESULT {}", if a[3] == "delete" && e.is_new { "Cancel" } else { "OK" }),
                Err(m) => println!("MSG {}", m.0),
            }
        }
        "dundup" => {
            let mut v = s.dunning_setup_open().unwrap();
            let d = v.all.iter().find(|d| d.dunning_num == a[1].parse::<i64>().unwrap()).cloned();
            s.dunning_duplicate(&mut v, d.as_ref()).unwrap();
            println!("NEW");
        }
        "defaults" => {
            cd_core::clinics::set_current_raw(a[1].parse().unwrap());
            let mut v = s.billing_defaults_open(y(&a[2])).unwrap();
            for (k, val) in spec(a.get(3).map_or("", |x| x.as_str())) {
                match k.as_str() {
                    "textDays" => v.days = val,
                    "checkIntermingled" => v.intermingled = y(&val),
                    "checkSinglePatient" => v.single_patient = y(&val),
                    "textNote" => v.note = val,
                    "checkCreatePDF" => v.create_pdf = y(&val),
                    "checkBoxBillShowTransSinceZero" => v.show_trans_since_zero = y(&val),
                    "checkIncludeAdjust" => v.include_adjust = y(&val),
                    "checkIncludeClinicNum" => v.include_clinic_num = y(&val),
                    "listElectBilling" => v.elect = idx(&val),
                    "textStatementURL" => v.paths[v.elect] = val,
                    "textVendorId" => v.vendor_id = val,
                    "textVendorPMScode" => v.vendor_pms = val,
                    "checkMC" => v.mc = y(&val),
                    "checkV" => v.v = y(&val),
                    "checkD" => v.d = y(&val),
                    "checkAmEx" => v.amex = y(&val),
                    "textBillingEmailSubject" => v.email_subject = val,
                    "textBillingEmailBody" => v.email_body = val,
                    "checkBillingEmailIncludeAutograph" => v.email_autograph = y(&val),
                    "textInvoiceNote" => v.invoice_note = val,
                    "listModesToText" => v.modes_to_text = sel(&val).into_iter().map(|x| x as i64).collect(),
                    "textSmsTemplate" => v.sms_template = val,
                    "textClientAcctNumber" => v.acct = val,
                    "textUserName" => v.user_name = val,
                    "comboPracticeAddr" => v.practice_addr = idx(&val),
                    "comboRemitAddr" => v.remit_addr = idx(&val),
                    _ => panic!("unknown key {k}"),
                }
            }
            match s.billing_defaults_save(&mut v) {
                Ok(()) => println!("RESULT OK"),
                Err(m) => println!("MSG {}", m.0),
            }
        }
        "emaillist" => {
            let v = s.email_addresses_open().unwrap();
            for (_, r) in &v.rows {
                println!("R|{}", r.join("|"));
            }
            println!("INTERVAL {}", v.inbox_interval);
        }
        "emaildefault" => {
            let mut v = s.email_addresses_open().unwrap();
            if let Err(m) = s.email_set_default(&mut v, Some(a[1].parse().unwrap()), y(&a[2])) {
                println!("MSG {}", m.0);
            }
            for (_, r) in &v.rows {
                println!("R|{}", r.join("|"));
            }
        }
        "emailsave" => {
            let mut v = s.email_addresses_open().unwrap();
            v.inbox_interval = a[1].clone();
            v.disclaimer = y(&a[2]);
            match s.email_addresses_save(&v) {
                Ok(()) => println!("SAVED"),
                Err(m) => println!("MSG {}", m.0),
            }
        }
        "emailedit" => {
            let addr = if a[1] == "new" { None } else { s.db.select_one::<cd_model::EmailAddress>(a[1].parse::<i64>().unwrap()).unwrap() };
            let mut e = s.email_address_edit_open(addr.as_ref()).unwrap();
            println!("PASSWORD {}", e.password);
            for (k, val) in spec(&a[2]) {
                match k.as_str() {
                    "textSMTPserver" => e.smtp = val,
                    "textUsername" => e.username = val,
                    "textPassword" => e.password = val,
                    "textPort" => e.port = val,
                    "checkSSL" => e.ssl = y(&val),
                    "textSender" => e.sender = val,
                    "textSMTPserverIncoming" => e.pop3 = val,
                    "textPortIncoming" => e.port_in = val,
                    _ => panic!("unknown key {k}"),
                }
            }
            if a[3] == "save" {
                match s.email_address_edit_save(&mut e) {
                    Ok(()) => println!("RESULT OK"),
                    Err(m) => println!("MSG {}", m.0),
                }
            } else {
                match s.email_address_delete_check(&e) {
                    Ok(true) => {
                        s.email_address_delete(&e).unwrap();
                        println!("DELETED");
                    }
                    Ok(false) => println!("RESULT Cancel"),
                    Err(m) => println!("MSG {}", m.0),
                }
            }
        }
        m => panic!("unknown mode {m}"),
    }
}
