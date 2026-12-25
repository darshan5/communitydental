//! The Print buttons of the supply, equipment, accounting register and schedule windows: each window's own heading
//! over its grid, printed as GridOD.PrintPage prints it (crate::grid_print), with the titles 24.3 logs.
use crate::grid_print::{ColAlign, GridPrint};
use crate::sheets_print::Doc;
use chrono::NaiveDate;

fn cols(c: &[(&str, i32)]) -> Vec<(String, i32, ColAlign)> {
    c.iter().map(|(h, w)| (h.to_string(), *w, ColAlign::Left)).collect()
}

fn sub_gap(gap: i32) -> i32 {
    // The windows add a fixed amount under the sub-heading instead of its height.
    gap - crate::sheets_fill::measure::font_height("Arial", 10.0, true)
}

/// FormSupplyInventory.pd_PrintPage: "Supplies Needed", 20 pixels, then the grid ("Supplies needed list printed").
pub fn supplies_needed_doc(columns: &[(&str, i32)], rows: Vec<Vec<String>>) -> Doc {
    GridPrint { headings: vec![("Supplies Needed".into(), 13.0, true)], gap: 20, columns: cols(columns), rows, ..Default::default() }.doc()
}

/// FormSupplyOrders.pd2_PrintPage: "Supply Order" with the order number, date and the supplier's name, phone and
/// note, centered on x = 425, at margins of 50, 50, 40, 30.
pub fn supply_order_doc(order_num: i64, date_placed: NaiveDate, supplier: (&str, &str, &str), columns: &[(&str, i32)], rows: Vec<Vec<String>>) -> Doc {
    let date = crate::format::short_date_raw(date_placed);
    GridPrint {
        headings: vec![
            ("Supply Order".into(), 13.0, true),
            (format!("Order Number: {order_num}"), 10.0, true),
            (format!("Date: {date}"), 10.0, true),
            (supplier.0.to_string(), 10.0, true),
            (supplier.1.to_string(), 10.0, true),
            (supplier.2.to_string(), 10.0, true),
        ],
        gap: 15,
        columns: cols(columns),
        rows,
        margins: Some((50, 40, 50, 30)),
        center_x: Some(425),
        ..Default::default()
    }
    .doc()
}

/// FormSupplyOrders' log title: "Supplies order from {date} printed".
pub fn supply_order_title(date_placed: NaiveDate) -> String {
    format!("Supplies order from {} printed", crate::format::short_date_raw(date_placed))
}

/// FormEquipment.pd_PrintPage (landscape): "Equipment List - Purchased|Sold|All" and the date range (blank ends as
/// 1/2/0001 and 12/31/9999).
pub fn equipment_doc(mode: i32, from: &str, to: &str, columns: &[(&str, i32)], rows: Vec<Vec<String>>) -> Doc {
    let kind = match mode {
        0 => "Purchased",
        1 => "Sold",
        _ => "All",
    };
    let start = if from.trim().is_empty() { "1/2/0001".to_string() } else { crate::format::parse_short_date(from).map(crate::format::short_date_raw).unwrap_or_else(|| from.to_string()) };
    let end = if to.trim().is_empty() { "12/31/9999".to_string() } else { crate::format::parse_short_date(to).map(crate::format::short_date_raw).unwrap_or_else(|| to.to_string()) };
    GridPrint {
        headings: vec![(format!("Equipment List - {kind}"), 13.0, true), (format!("{start} to {end}"), 10.0, true)],
        gap: sub_gap(20),
        columns: cols(columns),
        rows,
        landscape: true,
        ..Default::default()
    }
    .doc()
}

/// FormJournal.pd2_PrintPage: "{account} ({type})" and today's date, landscape when the grid is wider than 800.
pub fn register_doc(account: &str, acct_type: &str, today: NaiveDate, columns: &[(&str, i32)], rows: Vec<Vec<String>>) -> Doc {
    let total: i32 = columns.iter().map(|c| c.1).sum();
    GridPrint {
        headings: vec![(format!("{account} ({acct_type})"), 13.0, true), (crate::format::short_date_raw(today), 10.0, true)],
        gap: sub_gap(20),
        columns: cols(columns),
        rows,
        landscape: total > 800,
        ..Default::default()
    }
    .doc()
}

/// FormJournal's log title.
pub fn register_title(account: &str) -> String {
    format!("Accounting transaction history for {account} printed")
}

/// FormReconcileEdit.CreatePrintDocument: RECONCILE, the account in capitals, the practice and its phone, today,
/// the reconcile date and the two balances over the grid (MigraDoc in 24.3; drawn here as the other grids).
#[allow(clippy::too_many_arguments)]
pub fn reconcile_doc(
    account: &str,
    practice: &str,
    phone: &str,
    today: NaiveDate,
    date: NaiveDate,
    start: f64,
    end: f64,
    columns: &[(&str, i32)],
    rows: Vec<Vec<String>>,
) -> Doc {
    let mut phone = phone.to_string();
    if phone.chars().count() == 10 {
        phone = crate::setup_provs::phone_reformat(&phone);
    }
    let n = |x: f64| crate::report_daily::num_fmt(x, 2);
    GridPrint {
        headings: vec![
            ("RECONCILE".into(), 9.0, true),
            (account.to_uppercase(), 9.0, true),
            (practice.to_string(), 9.0, false),
            (phone, 9.0, false),
            (crate::format::short_date_raw(today), 9.0, false),
            (format!("Reconcile Date: {}", crate::format::short_date_raw(date)), 9.0, false),
            (format!("Starting Balance: {}", n(start)), 9.0, false),
            (format!("Ending Balance: {}", n(end)), 9.0, false),
        ],
        gap: 10,
        columns: cols(columns),
        rows,
        ..Default::default()
    }
    .doc()
}

/// FormSchedule.pd_PrintPage: "Schedule", 25 pixels, then the grid ("Staff schedule printed").
pub fn schedule_doc(columns: &[(&str, i32)], rows: Vec<Vec<String>>) -> Doc {
    GridPrint {
        headings: vec![("Schedule".into(), 13.0, true)],
        gap: 25 - crate::sheets_fill::measure::font_height("Arial", 13.0, true),
        columns: cols(columns),
        rows,
        ..Default::default()
    }
    .doc()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn titles_and_pages() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        assert_eq!(supply_order_title(d), "Supplies order from 12/3/2026 printed");
        assert_eq!(register_title("Checking"), "Accounting transaction history for Checking printed");
        let doc = equipment_doc(2, "", "", &[("Description", 150), ("Cost", 80)], vec![vec!["Chair".into(), "10.00".into()]]);
        assert_eq!(doc.pages.len(), 1);
        let wide: Vec<(&str, i32)> = vec![("A", 500), ("B", 400)];
        assert!(register_doc("Checking", "Asset", d, &wide, vec![]).pages[0].width > register_doc("Checking", "Asset", d, &[("A", 100)], vec![]).pages[0].width);
    }
}

/// FormClaimsSend.pd2_PrintPage (the history's Print List): "Claim History", the date range, 20 pixels, then the
/// history grid widened to 1035 (its dynamic Note column takes the rest), landscape in a 50, 40, 1035 x 800 box.
/// Logged "Claim history list printed".
pub fn claim_history_doc(from: &str, to: &str, rows: Vec<Vec<String>>) -> Doc {
    let fixed = [("Patient Name", 130), ("Carrier Name", 170), ("Clearinghouse", 90), ("Date", 70), ("Type", 100), ("AckCode", 100), ("User", 130)];
    let used: i32 = fixed.iter().map(|c| c.1).sum();
    let mut columns: Vec<(String, i32, ColAlign)> =
        fixed.iter().map(|(h, w)| (h.to_string(), *w, if matches!(*h, "Date" | "AckCode") { ColAlign::Center } else { ColAlign::Left })).collect();
    columns.push(("Note".into(), 1035 - used, ColAlign::Left));
    let date = |t: &str| if t.trim().is_empty() { "1/1/0001".to_string() } else { t.trim().to_string() };
    GridPrint {
        headings: vec![("Claim History".into(), 13.0, true), (format!("{} to {}", date(from), date(to)), 10.0, true)],
        gap: sub_gap(20),
        columns,
        rows,
        landscape: true,
        margins: Some((50, 40, 1100 - 50 - 1035, 850 - 40 - 800)),
        ..Default::default()
    }
    .doc()
}
