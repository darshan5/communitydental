//! The Perio Chart on cdtest, as the reference program PerioRef: perio.exe <patNum> step step ...
//! Steps: num|n ten letter|c ctrl|n key|Left/Right/Up/Down/Back/Delete click|col|row drag|c,r;c,r three|Y/N gm|Y/N
//! adv|F/M dir|L/R show|Y/N exam|i add copy default delete skip notes|text edit|date|provIdx|note red|P/M/G/C/F/O|U/D close dump.
use cd_core::perio::{Advance, Direction, Key, PerioView, CAL, FURC, GING, MGJ, MOB, PROB};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut v = s.perio_open(args[0].parse().unwrap()).unwrap();
    for a in &args[1..] {
        let f: Vec<&str> = a.split('|').collect();
        let r: Result<(), cd_core::Error> = (|| {
            match f[0] {
                "num" => v.digit(f[1].parse().unwrap())?,
                "ten" => v.ten_down = true,
                "letter" => {
                    v.ten_down = false;
                    v.chart.letter(f[1].chars().next().unwrap());
                }
                "ctrl" => v.ctrl_digit(f[1].parse().unwrap())?,
                "key" => v.chart.key(match f[1] {
                    "Left" => Key::Left,
                    "Right" => Key::Right,
                    "Up" => Key::Up,
                    "Down" => Key::Down,
                    "Back" => Key::Back,
                    _ => Key::Delete,
                }),
                "click" => {
                    v.chart.click(f[1].parse().unwrap(), f[2].parse().unwrap());
                    v.update_fwd();
                }
                "drag" => {
                    let cells: Vec<(i32, i32)> = f[1].split(';').map(|x| {
                        let p: Vec<i32> = x.split(',').map(|n| n.parse().unwrap()).collect();
                        (p[0], p[1])
                    }).collect();
                    v.chart.drag_start();
                    for (c, r) in &cells {
                        v.chart.drag_add(*c, *r);
                    }
                    if v.chart.sel.is_empty() {
                        let (c, r) = *cells.last().unwrap();
                        v.chart.click(c, r);
                    }
                }
                "three" => v.chart.three_at_a_time = f[1] == "Y",
                "gm" => v.chart.ging_marg_plus = f[1] == "Y",
                "adv" => {
                    v.chart.advance = if f[1] == "F" { Advance::FacialsFirst } else { Advance::MaxFirst };
                    v.update_fwd();
                }
                "dir" => {
                    v.chart.direction = if f[1] == "L" { Direction::Left } else { Direction::Right };
                    v.update_fwd();
                }
                "show" => {
                    s.perio_show_current(&mut v, f[1] == "Y")?;
                }
                "exam" => {
                    s.perio_select(&mut v, f[1].parse().unwrap())?;
                }
                "add" => {
                    s.perio_add(&mut v)?;
                }
                "default" => {
                    s.perio_default(&mut v)?;
                }
                "skip" => s.perio_skip(&mut v)?,
                "copy" => {
                    s.perio_copy_check(&v)?;
                    s.perio_copy_previous(&mut v)?;
                }
                "delete" => {
                    s.perio_delete_check(&v)?;
                    s.perio_delete(&mut v)?;
                }
                "notes" => {
                    v.notes = f[1].into();
                    s.perio_notes_leave(&mut v)?;
                }
                "edit" => {
                    s.perio_exam_edit_check(&mut v)?;
                    s.perio_exam_edit_save(&mut v, f[1], f[2].parse().unwrap(), f[3])?;
                }
                "red" => {
                    let seq = match f[1] {
                        "M" => MGJ,
                        "G" => GING,
                        "C" => CAL,
                        "F" => FURC,
                        "O" => MOB,
                        _ => PROB,
                    };
                    s.perio_red_step(&mut v, seq, f[2] == "U")?;
                }
                "close" => {
                    s.perio_close(&mut v)?;
                }
                "dump" => dump(&v),
                x => panic!("{x}"),
            }
            Ok(())
        })();
        if let Err(e) = r {
            println!("MSG {e}");
        }
    }
}

fn dump(v: &PerioView) {
    let c = &v.chart;
    println!("EXAMS sel={} idx={}", c.idx_exam, c.idx_exam);
    for r in &v.exam_rows {
        println!("  {}", r.join(" | "));
    }
    let join = |x: &[i32]| x.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    println!(
        "SEL {} dir={:?} skipped={} teeth={} fwd={} edit={}",
        c.sel.iter().map(|(a, b)| format!("{a},{b}")).collect::<Vec<_>>().join(";"),
        c.direction,
        join(&c.skipped),
        join(&c.selected_teeth),
        v.fwd_label,
        if c.allow_edit { "True" } else { "False" }
    );
    println!("IDX {}", v.index_text.join(","));
    println!("CNT {}", v.count_text.join(","));
    let r = &c.red;
    println!("RED {},{},{},{},{},{}", r.prob, r.mgj, r.ging, r.cal, r.furc, r.mob);
    println!("NOTES {}", v.notes.replace("\r\n", "~"));
    for row in 0..cd_core::perio::ROWS {
        for col in 0..cd_core::perio::COLS {
            let x = &c.cells[col][row];
            if x.text.is_empty() && x.old_text.is_empty() && x.bleeding == 0 {
                continue;
            }
            println!("  {col},{row} {}|{}|{}", x.text, x.old_text, x.bleeding);
        }
    }
}
