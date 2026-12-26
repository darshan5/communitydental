//! The claims leftovers on cdtest, printed as scripts/oracle/ClaimsMoreRef.cs prints 24.3's, mode for mode:
//!   checks <claimNum>                the claim window's insurance payments grid (read-only)
//!   eobimport <cpn> <path>           an EOB scan imported to the check (writes one eobattach row)
//!   eobdelete <eobAttachNum>         that row deleted
//!   attachedit <cpn> <claim> <count> the batch window's attach after a claim window's OK (writes)
//!   label <claimNum> ...             the carrier labels' fields (read-only)
//!   tooth <nom> <tooth> ...          Tooth.Display in a numbering (read-only)
//!   checksave <cpn> <clinic> <depAmt> the check window's Save in Edit mode with a clinic and the deposit amount box (writes)
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() {
        "checks" => {
            for r in s.claim_checks(a[1].parse().unwrap()).unwrap() {
                println!("{}|{}", r.claim_payment_num, r.cells.join("|"));
            }
        }
        "eobimport" => {
            let e = s.eob_import(a[1].parse().unwrap(), &a[2]).unwrap();
            println!("{}", e.eob_attach_num);
        }
        "eobdelete" => {
            let e = s.db.select_one::<EobAttach>(a[1].parse::<i64>().unwrap()).unwrap().unwrap();
            s.eob_delete(&e).unwrap();
            println!("deleted");
        }
        "attachedit" => {
            let cp = s.db.select_one::<ClaimPayment>(a[1].parse::<i64>().unwrap()).unwrap().unwrap();
            match s.batch_attach_after_edit(&cp, a[2].parse().unwrap(), a[3].parse().unwrap()) {
                Ok(()) => println!("attached"),
                Err(e) => println!("message: {}", e.0),
            }
        }
        "label" => {
            let nums: Vec<i64> = a[1..].iter().map(|x| x.parse().unwrap()).collect();
            for f in s.carrier_label_sheets(&nums).unwrap() {
                println!("sheet {}", f.sheet.description);
                for fld in &f.fields {
                    println!("{}=[{}]", fld.field_name, fld.field_value.replace("\r\n", "\\n"));
                }
            }
        }
        "tooth" => {
            let nom: i64 = a[1].parse().unwrap();
            for t in &a[2..] {
                println!("{}=[{}]", t, cd_core::tooth_chart::display(t, nom));
            }
        }
        "checksave" => {
            let mut c = s.check_open(a[1].parse().unwrap(), cd_core::claims::CheckMode::Edit).unwrap();
            let mut f = s.check_fields(&c);
            f.clinic_num = a[2].parse().unwrap();
            f.deposit_amount = a[3].clone();
            match s.check_save(&mut c, &f, true) {
                Ok(q) => println!("saved {:?}", q),
                Err(e) => println!("message: {}", e.0),
            }
        }
        m => panic!("unknown mode {m}"),
    }
}
