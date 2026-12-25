//! The same cases as the reference SigRef.exe, through this program's signature code: key texts and stored strings.
//! No database. Run: cargo run -p cd-core --example signatures
use cd_core::sheets_fill::sig;
use cd_core::signatures::*;
use chrono::NaiveDate;

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02X}")).collect()
}

fn main() {
    let xy: [f32; 14] = [12.34, 40.06, 13.05, 41.95, 20.0, 44.5, 0.0, 0.0, 30.25, 10.75, 31.5, 12.0, 0.0, 0.0];
    let points = xy.chunks(2).map(|p| format!("{},{}", sig::num(p[0]), sig::num(p[1]))).collect::<Vec<_>>().join(";");
    println!("points {points}");
    for f in [1.25f32, 3.05, 10.0, 0.04, 7.95, 2.45, -0.04, 199.96] {
        println!("num {}", sig::num(f));
    }
    let pk = proc_note_key("Exam done.\r\nNext visit in 6 months.", 1);
    println!("prockey {}", hex(&pk));
    println!("procsig {}", sign_default(&pk, &points));
    println!("prockey2 {}", hex(&proc_note_key("Typed note\nline two", 1)));
    let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
    let gk = group_note_key(d(12, 1), d(12, 2), 3, "Group\r\nnote", &[5, 9, 12]);
    println!("groupkey {}", hex(&gk));
    println!("groupsig {}", sign_default(&gk, &points));
    let tk = tp_key("Plan note", d(11, 30), "Ann Smith", "", &[("D1110 Prophylaxis - adult".into(), 45.5), ("D2391 Resin 1s".into(), 120.0)]);
    println!("tpkey {}", hex(&tk));
    println!("tphash {}", hex(&sig::hash_string(&tk)));
    println!("tpsig {}", sign_key_string(&tk, &points));
    let pat = name_first_or_pref_l("Smith", "Ann", "");
    let guar = name_first_or_pref_l("Smith", "Robert", "Bob");
    for apr in [0.0, 5.5, 12.25] {
        let raw = format!("{}12{:.2}Monthly{pat}{guar}", cd_core::report_daily::dotnet_double(apr), 100.0);
        println!("ppraw {}", hex(&raw));
        let ph = pay_plan_key(apr, 12, 100.0, 3, &pat, &guar);
        println!("pphash {}", hex(&ph));
        println!("ppsig {}", sign_default(&ph, &points));
    }
    for f in 0..5 {
        // The frequency text pay_plan_key uses, shown through its hash input.
        let names = ["Weekly", "Every Other Week", "Specific Day of Month", "Monthly", "Quarterly"];
        println!("freq {}", names[f]);
    }
}
