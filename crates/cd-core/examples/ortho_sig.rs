//! Ortho chart signatures for comparing with 24.3 (SigRef.exe rows): prints "ortho" lines (the stored signature our
//! save makes for some cells and points) and "orthokey" lines (what is signed, with and without the patient's name).
//! `ortho_sig db PATNUM` prints the "ortho" lines for a patient's signed rows in cdtest (the points read back from
//! the stored signature).
use cd_core::ortho_chart::sig::{key_data, sig_string};
use cd_core::signatures::{fill_key_string, sign_key_string};
use cd_model::OrthoChart;
use chrono::NaiveDateTime;

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n").replace('\t', "\\t")
}

fn cells_text(cs: &[OrthoChart]) -> String {
    cs.iter().map(|c| format!("{}={}", esc(&c.field_name), esc(&c.field_value))).collect::<Vec<_>>().join("~")
}

fn chart(name: &str, value: &str, dt: NaiveDateTime) -> OrthoChart {
    OrthoChart { field_name: name.into(), field_value: value.into(), date_service: dt.date(), ..Default::default() }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "db" {
        let mut db = cd_db::Db::connect(&cd_db::Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
        let pat: i64 = args[2].parse().unwrap();
        let sig_col = db.select::<cd_model::DisplayField>("WHERE Category = 8 AND InternalName = 'Signature'", ()).unwrap().first().map(|f| f.description.clone()).unwrap_or_default();
        for r in db.select::<cd_model::OrthoChartRow>("WHERE PatNum = ? ORDER BY OrthoChartRowNum", (pat,)).unwrap() {
            let sig = sig_string(&r.signature).to_string();
            if sig.is_empty() {
                continue;
            }
            let cs: Vec<OrthoChart> = db.select::<OrthoChart>("WHERE OrthoChartRowNum = ? ORDER BY OrthoChartNum", (r.ortho_chart_row_num,)).unwrap().into_iter().filter(|c| !c.field_value.is_empty() && c.field_name != sig_col).collect();
            let refs: Vec<&OrthoChart> = cs.iter().collect();
            let shown = fill_key_string(&key_data(None, &refs, r.date_time_service), &sig);
            println!("ortho\t{}\t{}\t{}\t{}", r.date_time_service.format("%Y-%m-%d %H:%M:%S"), cells_text(&cs), shown.points, sig);
        }
        return;
    }
    if args.len() == 3 && args[1] == "flow" {
        // The window's steps through our code: open the chart, click today's row's... (sign it), type a cell into the
        // first row (which clears its signature), save. The fixture is made and removed by the compare script.
        let settings = cd_db::Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
        let mut s = cd_core::auth::log_on(cd_core::open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
        let pat: i64 = args[2].parse().unwrap();
        let mut w = s.ortho_chart_open(pat, 0).unwrap();
        let v = s.ortho_view(&mut w).unwrap();
        // Row 1 (the second saved row): a new signature, drawn after the box was cleared.
        let gr = 1;
        let i = v.row_of[gr];
        s.ortho_sig_clear(&mut w, i).unwrap();
        s.ortho_sig_save(&mut w, &v, i, "15,15;25,30;35,12;0,0;50,50;55,58;0,0", true).unwrap();
        // Row 0 keeps its signature when its cells don't change (the box re-saves the same points).
        let d0 = s.ortho_sig_display(&w, v.row_of[0]).unwrap();
        println!("row0 {} {}", d0.cell, d0.user_text);
        s.ortho_sig_save(&mut w, &v, v.row_of[0], &d0.shown.points, true).unwrap();
        // Row 2: a cell typed, then the cleared box saves (CellLeave), so its signature goes.
        let c = v.cols.iter().position(|c| c.internal != "Signature").unwrap() + 1;
        assert!(s.ortho_set_cell(&mut w, &v, 2, c, "changed").unwrap().is_none());
        let v2 = s.ortho_view(&mut w).unwrap();
        s.ortho_sig_save(&mut w, &v2, v2.row_of[2], "", true).unwrap();
        s.ortho_save(&mut w).unwrap();
        return;
    }
    let d = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap();
    let cases: Vec<(NaiveDateTime, Vec<(&str, &str)>, &str)> = vec![
        (d("2026-12-10 00:00:00"), vec![("Wire", "0.016 NiTi"), ("Brackets", "upper"), ("arch", "U")], "10,10;20,25;30,12;0,0"),
        (d("2026-12-10 14:05:09"), vec![("Notes", "line one\r\nline two"), ("Elastics", "Class II")], "5,5;6,7.5;0,0;40,40;41,44;0,0"),
        (d("2026-01-02 00:00:00"), vec![("zeta", "1"), ("Alpha", "2"), ("alpha2", "3"), ("Beta", "é accent")], "1,1;2,2;0,0"),
        (d("2026-12-10 00:00:00"), vec![], "3.5,4;8,9;0,0"),
        (d("2025-07-04 09:00:00"), vec![("Wire", "steel"), ("wire", "lower case name")], "12.3,45.6;78.9,10;0,0"),
    ];
    for (dt, cells, points) in &cases {
        let cs: Vec<OrthoChart> = cells.iter().map(|(n, v)| chart(n, v, *dt)).collect();
        let refs: Vec<&OrthoChart> = cs.iter().collect();
        let key = key_data(None, &refs, *dt);
        let sig = sign_key_string(&key, points);
        println!("ortho\t{}\t{}\t{}\t{}", dt.format("%Y-%m-%d %H:%M:%S"), cells_text(&cs), points, sig);
        let with = key_data(Some(("Ann", "Zzosig")), &refs, *dt);
        println!("orthokey\t{}\t{}\tAnn\tZzosig\t{}\t{}", dt.format("%Y-%m-%d %H:%M:%S"), cells_text(&cs), esc(&key), esc(&with));
        // Our reading back of our own signature.
        assert_eq!(fill_key_string(&key, &sig).points, *points);
    }
}
