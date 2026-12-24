//! Supply inventory on cdtest (to compare with the reference program); same steps as its supply mode.
use cd_core::supplies::{OrderFields, SupplyFilter};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let all = SupplyFilter::default();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let r: Result<(), cd_core::Error> = (|| {
            let (list, _) = s.supplies_list(&all)?;
            let by = |d: &str| list.iter().find(|x| x.descript == d).cloned();
            match f[0] {
                "add" => {
                    let sup = s.suppliers()?.into_iter().find(|x| x.name == f[1]).unwrap().supplier_num;
                    let sel = if f[5] == "-" { None } else { by(f[5]) };
                    let (mut sp, mut fl) = s.supply_new(Some(sup), sel.as_ref(), Some(99601))?;
                    fl.descript = f[2].into();
                    fl.price = f[3].into();
                    fl.order_qty = f[4].into();
                    s.supply_save(&mut sp, &fl)
                }
                "move" => {
                    let sel: Vec<usize> = f[1].split(',').map(|d| list.iter().position(|x| x.descript == d).unwrap()).collect();
                    s.supply_move(&all, &list, &sel, f[2] == "up")
                }
                "qtyorders" => s.supply_create_orders(&list, true).map(|n| println!("orders {n}")),
                "place" => {
                    let sup = s.suppliers()?.into_iter().find(|x| x.name == f[1]).unwrap().supplier_num;
                    let mut o = s.supply_orders(sup, true)?.into_iter().map(|x| x.0).find(|x| chrono::Datelike::year(&x.date_placed) > 2200).unwrap();
                    let mut fl: OrderFields = s.supply_order_fields(&mut o);
                    fl.amount_total = f[2].into();
                    fl.shipping = f[3].into();
                    fl.date_received = if f[4] == "-" { String::new() } else { f[4].into() };
                    match s.supply_order_save(&mut o, &fl, None)? {
                        Some(_) => s.supply_order_save(&mut o, &fl, Some(f[5] == "Y")).map(|_| ()),
                        None => Ok(()),
                    }
                }
                _ => s.supply_delete(&by(f[1]).unwrap()),
            }
        })();
        match r {
            Ok(()) => println!("ok {a}"),
            Err(e) => println!("err {a}: {}", e.0),
        }
    }
}
