//! Prints the Chart (`chart`) or Account (`acct`) patient information grid for every patient by PatNum (or the
//! PatNums given), in the format of scripts/oracle/PtInfoRef.cs, to compare with 24.3. Reads only: the session is made
//! without logging on.
use cd_core::grid::Grid;
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn hex(c: Option<u32>) -> String {
    c.map_or("-".into(), |c| format!("#{c:06x}"))
}

fn dump(g: &Grid) {
    for r in &g.rows {
        let cells: Vec<String> = r
            .cells
            .iter()
            .map(|c| {
                let mut s = c.text.replace("\r\n", "\\n");
                if c.bold {
                    s += "*b";
                }
                if let Some(col) = c.color {
                    s += &format!("#{col:06x}");
                }
                s
            })
            .collect();
        println!("{}|{}|{}|{}", r.tag, hex(r.back_color), hex(r.text_color), cells.join("\t"));
    }
}

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    let user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.select::<UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    s.user = user;
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map_or("chart", |x| x.as_str()).to_string();
    let nums: Vec<i64> = if args.len() > 2 {
        args[2..].iter().map(|x| x.parse().unwrap()).collect()
    } else {
        s.db.select::<Patient>("ORDER BY PatNum", ()).unwrap().iter().map(|p| p.pat_num).collect()
    };
    for n in nums {
        if mode == "chart" {
            let rows = s.prog_notes(n, &cd_core::prog_notes::ProgShow::default().filters()).unwrap();
            let g = s.chart_pt_info(n, &rows).unwrap();
            println!("## {n}");
            dump(&g);
        } else {
            match s.account_pt_info(n).unwrap() {
                None => println!("## {n} hidden"),
                Some(g) => {
                    println!("## {n}");
                    dump(&g);
                }
            }
        }
    }
}
