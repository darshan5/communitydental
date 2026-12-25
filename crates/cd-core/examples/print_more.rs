//! The Rust side of PrintMoreRef: `rprecall <sel1|-> <sel2|-> <recalls|->` prints the Recall report's SQL, `fit
//! <text>...` the label font size (MapPanel.FitTextOld) and the measured width.
use cd_core::recall_print::{fit_text_old_size, rp_recall_sql, RP_RECALL_FIELDS1, RP_RECALL_FIELDS2};

fn idx(s: &str, n: usize) -> Vec<bool> {
    let mut v = vec![false; n];
    if s != "-" {
        for i in s.split(',') {
            v[i.parse::<usize>().unwrap()] = true;
        }
    }
    v
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a[1].as_str() {
        "rprecall" => {
            let nums: Vec<i64> = if a[4] == "-" { vec![] } else { a[4].split(',').map(|x| x.parse().unwrap()).collect() };
            println!("{}", rp_recall_sql(&idx(&a[2], RP_RECALL_FIELDS1.len()), &idx(&a[3], RP_RECALL_FIELDS2.len()), &nums).unwrap_or_default());
        }
        "fit" => {
            for t in &a[2..] {
                let text = t.replace("\\n", "\r\n");
                let size = fit_text_old_size(&text, 11.0, 275.0);
                let s = format!("{:.3}", size);
                let s = s.trim_end_matches('0').trim_end_matches('.');
                println!("{s}");
            }
        }
        _ => {}
    }
}
