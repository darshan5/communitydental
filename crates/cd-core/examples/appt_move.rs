//! Moves or resizes appointments on cdtest as the book does (to compare with the reference program):
//! appt_move apptmove apt:op:yyyyMMddHHmm:answers... (answers Y/N: change provider, change length, arrive early,
//! reset confirmation) | appt_move apptresize apt:minutes...
use cd_core::appt_move::{MoveAnswers, MoveQuestion, MoveStep};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("mode");
    for a in args {
        let f: Vec<&str> = a.split(':').collect();
        let num: i64 = f[0].parse().unwrap();
        if mode == "apptresize" {
            match s.appt_resize(num, f[1].parse().unwrap()) {
                Ok(()) => println!("resized {num}"),
                Err(e) => println!("refused {a}: {}", e.0),
            }
            continue;
        }
        let at = chrono::NaiveDateTime::parse_from_str(f[2], "%Y%m%d%H%M").unwrap();
        let ans: Vec<bool> = f[3].chars().map(|c| c == 'Y').collect();
        let mut answers = MoveAnswers::default();
        loop {
            let step = if mode == "pinmove" { s.appt_from_pinboard(num, f[1].parse().unwrap(), at, &answers) } else { s.appt_move(num, f[1].parse().unwrap(), at, &answers) };
            match step {
                Ok(MoveStep::Done) => {
                    println!("moved {num}");
                    break;
                }
                Ok(MoveStep::Stopped) => {
                    println!("stopped {num}");
                    break;
                }
                Ok(MoveStep::Ask(q)) => {
                    let yes = match q {
                        MoveQuestion::ChangeProvider => ans[0],
                        MoveQuestion::ChangeLength => ans[1],
                        MoveQuestion::ArriveEarly(_) => ans[2],
                        MoveQuestion::ResetConfirmation => ans[3],
                        _ => true,
                    };
                    println!("asked {num}: {}", q.text().replace("\r\n", " / "));
                    answers.answer(&q, yes);
                }
                Err(e) => {
                    println!("refused {a}: {}", e.0);
                    break;
                }
            }
        }
    }
}
