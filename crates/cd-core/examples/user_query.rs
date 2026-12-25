//! The User Query window and favorites, mode for mode as D:\Code\test\opendental\scripts\oracle\QueryRef.cs (cdtest
//! only), with the same output.
//!   run <sqlfile> <raw|human> <0|1> <admin|nocmd> | allowed <sqlfile> <admin|nocmd> | vars <sqlfile>
//!   setvar <sqlfile> <row> <valuefile> | favs <admin|nocmd> <searchfile>
//!   favsave <new|num> <descfile> <filename|-> <released> <prompt> <raw> <sqlfile> | favrel <num> | favdel <num>
use cd_core::user_query::{self, FillOptions};
use cd_core::{auth, open};
use cd_db::Settings;

fn txt(p: &str) -> String {
    std::fs::read_to_string(p).unwrap()
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let user = |s: &mut cd_core::Session, who: &str| {
        if who == "nocmd" {
            s.user = cd_model::Userod { user_num: 99999, user_name: "Zzquery".into(), ..Default::default() };
            s.groups = vec![];
        }
    };
    match a[0].as_str() {
        "run" => {
            user(&mut s, &a[4]);
            let sql = txt(&a[1]);
            match s.user_query_run(&sql, false) {
                Err(e) => println!("ERR {}", e.0),
                Ok(r) => {
                    let mut lk = s.user_query_lookups().unwrap();
                    let o = FillOptions { raw: a[2] == "raw", numbered: a[3] == "1", align: Default::default(), display_field_category: sql.to_lowercase().contains("displayfield") };
                    let g = s.user_query_fill(&r, &mut lk, &o, &sql).unwrap();
                    println!("Row Count: {}", g.row_count);
                    let al = |a: user_query::Align| match a {
                        user_query::Align::Right => "R",
                        user_query::Align::Center => "C",
                        user_query::Align::Left => "L",
                    };
                    println!("COLS {}", g.columns.iter().map(|c| format!("{}:{}", c.heading, al(c.align))).collect::<Vec<_>>().join("|"));
                    for r in &g.rows {
                        let tag = r.pat_num.as_ref().map(|p| format!("\t#{p}")).unwrap_or_default();
                        println!("ROW {}{}", r.cells.join("\t"), tag);
                    }
                }
            }
        }
        "allowed" => {
            user(&mut s, &a[2]);
            let sql = txt(&a[1]);
            let cmd = match user_query::is_command_sql(&sql) {
                Ok(x) => if x { "True" } else { "False" }.to_string(),
                Err(()) => "EXC".into(),
            };
            let allowed = match s.user_query_allowed(&sql) {
                Ok(x) => if x { "True" } else { "False" }.to_string(),
                Err(e) => format!("ERR {}", e.0),
            };
            println!("command {cmd}");
            println!("allowed {allowed}");
        }
        "vars" => {
            for v in user_query::query_vars(&txt(&a[1])) {
                println!("VAR {}\t{}\t{}", v.variable, v.value, v.stmt.replace('\r', "\\r").replace('\n', "\\n"));
            }
        }
        "setvar" => {
            let q = txt(&a[1]);
            let vars = user_query::query_vars(&q);
            let v = &vars[a[2].parse::<usize>().unwrap()];
            match user_query::query_var_set(&q, v, &txt(&a[3])) {
                Err(m) => println!("MSG {m}"),
                Ok(None) => println!("SAME"),
                Ok(Some((text, nv))) => {
                    println!("STMT {}", nv.stmt.replace('\r', "\\r").replace('\n', "\\n"));
                    println!("VALUE {}", nv.value);
                    println!("TEXT {}", text.replace('\r', "\\r").replace('\n', "\\n"));
                }
            }
        }
        "favs" => {
            user(&mut s, &a[1]);
            let admin = s.user_query_admin().unwrap();
            let all = s.user_queries().unwrap();
            println!("COLS {}", if admin { "Query|Released" } else { "Query" });
            for q in user_query::favorites_rows(&all, &txt(&a[2]), admin) {
                let rel = if admin { format!("\t{}", if q.is_released { "X" } else { "" }) } else { String::new() };
                println!("ROW {}{}\tprompt={}", q.description, rel, user_query::parse_set_statements(&q.query_text).len());
            }
        }
        "favsave" => {
            let is_new = a[1] == "new";
            let mut q = if is_new { cd_model::UserQuery::default() } else { s.user_queries().unwrap().into_iter().find(|x| x.query_num.to_string() == a[1]).unwrap() };
            q.description = txt(&a[2]);
            q.query_text = txt(&a[7]);
            q.file_name = if a[3] == "-" { String::new() } else { a[3].clone() };
            q.is_released = a[4] == "1";
            q.is_prompt_setup = a[5] == "1";
            q.default_format_raw = a[6] == "1";
            match s.user_query_save(&mut q, is_new) {
                Err(e) => println!("MSG {}", e.0),
                Ok(()) => println!("saved {}", if is_new { "new".to_string() } else { q.query_num.to_string() }),
            }
        }
        "favrel" | "favdel" => {
            let mut q = s.user_queries().unwrap().into_iter().find(|x| x.query_num.to_string() == a[1]).unwrap();
            if a[0] == "favrel" {
                s.user_query_toggle_released(&mut q).unwrap();
            } else {
                s.user_query_delete(&q).unwrap();
            }
            println!("ok");
        }
        _ => std::process::exit(2),
    }
}
