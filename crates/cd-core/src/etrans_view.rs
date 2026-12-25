//! The electronic transaction windows: a sent claim or report with its acknowledgement (FormEtransEdit: the texts,
//! notes, Save and Print), a 277 claim status report (FormEtrans277Edit), a claim's custom tracking history and the
//! tracking status window (FormClaimCustomTrackingUpdate, from the claim window and the ERA window's right-click).
use crate::sheets_print::{Doc, Op, Page, TextRun};
use crate::x277::X277;
use crate::{fail, Result, Session};
use cd_model::*;
use rust_decimal::Decimal;

/// FormEtransEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct EtransView {
    pub etrans: Etrans,
    pub message_text: String,
    pub date_time_trans: String,
    pub claim_num: String,
    pub batch_number: String,
    pub trans_set_num: String,
    pub ack_code: String,
    pub note: String,
    /// The acknowledgement, when the etrans has one (the group is hidden otherwise).
    pub ack: Option<Etrans>,
    pub ack_message: String,
    pub ack_date_time: String,
    pub ack_note: String,
}

/// DateTime.ToString() in en-US: 1/5/2026 3:04:05 PM.
fn dt(t: chrono::NaiveDateTime) -> String {
    t.format("%-m/%-d/%Y %-I:%M:%S %p").to_string()
}

/// TextBox.Lines: the text split at CR LF, CR or LF.
pub fn text_lines(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push(std::mem::take(&mut cur));
            }
            '\n' => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// A 277's window: its title, header boxes, grid and totals.
#[derive(Clone, Debug, Default)]
pub struct View277 {
    pub title: String,
    pub receipt_date: String,
    pub process_date: String,
    /// Column headings (the service date range splits into From and To when any claim has an end date).
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub quantity_accepted: String,
    pub quantity_rejected: String,
    pub amount_accepted: String,
    pub amount_rejected: String,
    pub raw: String,
}

/// A claim's custom tracking history row (FormClaimEdit's status history grid).
#[derive(Clone, Debug, Default)]
pub struct TrackRow {
    pub tracking: ClaimTracking,
    /// Date, Description, Log Note, ErrorCode, User.
    pub cells: Vec<String>,
}

/// FormClaimCustomTrackingUpdate.
#[derive(Clone, Debug, Default)]
pub struct TrackView {
    /// Claim numbers the status is set on (one, except from the outstanding claims report).
    pub claims: Vec<i64>,
    /// Status choices: (DefNum, name), "None" (0) first unless ClaimTrackingStatusExcludesNone.
    pub statuses: Vec<(i64, String)>,
    /// The status chosen (None: no choice, as when an old entry's 'None' is not offered).
    pub status: Option<usize>,
    /// Error codes: (DefNum, name, description), "None" first; disabled when there are no codes.
    pub errors: Vec<(i64, String, String)>,
    pub error: usize,
    pub errors_enabled: bool,
    pub note: String,
    /// The entry being edited (FormClaimEdit's double-click), else a new one.
    pub existing: Option<ClaimTracking>,
}

/// Save's question.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackSave {
    /// Setting the status to none disables filtering in the Outstanding Claims Report: OK or Cancel.
    AskNone,
    Saved,
}

pub const TRACK_NONE_QUESTION: &str =
    "Setting the status to none will disable filtering in the Outstanding Claims Report.  Do you wish to set the status of this claim to none?";

impl Session {
    /// Add Tracking Status's claim: an e-claim's identifier set from a claim picked by hand (ClaimSelectionHelper),
    /// then Etrans835Attaches.CreateForClaim. Returns the ERA claim's remarks for the tracking note.
    pub fn era_track_attach(&mut self, v: &mut crate::x835::EraView, i: usize, claim_num: i64, needed: bool, set_identifier: bool) -> Result<String> {
        let tracking = v.era.claims[i].claim_tracking_number.clone();
        if set_identifier && !tracking.is_empty() && tracking != "0" {
            self.db.execute("UPDATE claim SET ClaimIdentifier=? WHERE ClaimNum=?", (tracking, claim_num))?;
        }
        self.era_attach(v, i, claim_num, needed)?;
        Ok(v.era.claims[i].get_remarks())
    }

    /// FormEtransEdit_Load.
    pub fn etrans_view_open(&mut self, etrans_num: i64) -> Result<EtransView> {
        let Some(e) = self.db.select_one::<Etrans>(etrans_num)? else { return fail("The transaction was not found.") };
        let text = |s: &mut Session, n: i64| -> Result<String> {
            Ok(s.db.select_one::<EtransMessageText>(n)?.map(|m| m.message_text).unwrap_or_default())
        };
        let mut v = EtransView {
            message_text: text(self, e.etrans_message_text_num)?,
            date_time_trans: dt(e.date_time_trans),
            claim_num: e.claim_num.to_string(),
            batch_number: e.batch_number.to_string(),
            trans_set_num: e.trans_set_num.to_string(),
            ack_code: e.ack_code.clone(),
            note: e.note.clone(),
            ..Default::default()
        };
        if e.ack_etrans_num > 0 {
            if let Some(a) = self.db.select_one::<Etrans>(e.ack_etrans_num)? {
                v.ack_message = text(self, a.etrans_message_text_num)?;
                v.ack_date_time = dt(a.date_time_trans);
                v.ack_note = a.note.clone();
                v.ack = Some(a);
            }
        }
        v.etrans = e;
        Ok(v)
    }

    /// butSave_Click: the note, and the acknowledgement's note.
    pub fn etrans_view_save(&mut self, v: &EtransView) -> Result<()> {
        let old = v.etrans.clone();
        let mut e = old.clone();
        e.note = v.note.clone();
        self.db.update(&e, &old)?;
        if let Some(a) = &v.ack {
            let mut n = a.clone();
            n.note = v.ack_note.clone();
            self.db.update(&n, a)?;
        }
        Ok(())
    }

    /// After a good print: the note becomes "Printed" followed by the note box, saved (the ack's note is not).
    pub fn etrans_view_printed(&mut self, v: &EtransView) -> Result<()> {
        let old = v.etrans.clone();
        let mut e = old.clone();
        e.note = format!("Printed{}", v.note);
        self.db.update(&e, &old)?;
        Ok(())
    }

    /// FormEtrans277Edit_Load: the report read (24.3's message when it can't be), header and grid.
    pub fn etrans_277_open(&mut self, etrans_num: i64) -> Result<View277> {
        let Some(e) = self.db.select_one::<Etrans>(etrans_num)? else { return fail("The transaction was not found.") };
        let raw = self.db.select_one::<EtransMessageText>(e.etrans_message_text_num)?.map(|m| m.message_text).unwrap_or_default();
        let x = match X277::parse(&raw) {
            Ok(x) => x,
            Err(m) => return fail(format!("Claim Status Response not valid.  An error occurred while loading: \r\n{m}")),
        };
        view_277(&x, raw).map_err(crate::Error)
    }

    /// ClaimTrackings.RefreshForClaim(StatusHistory), newest first, with the grid's cells.
    pub fn claim_track_rows(&mut self, claim_num: i64) -> Result<Vec<TrackRow>> {
        let mut list = self.db.select::<ClaimTracking>("WHERE TrackingType = 'StatusHistory' AND ClaimNum = ? ORDER BY DateTimeEntry DESC", (claim_num,))?;
        // OrderByDescending is stable over the query's order.
        list.sort_by(|a, b| b.date_time_entry.cmp(&a.date_time_entry));
        let defs = self.db.select::<Def>("WHERE Category IN (?, ?)", (DefCat::ClaimCustomTracking.0, DefCat::ClaimErrorCode.0))?;
        let name = |cat: DefCat, n: i64| defs.iter().find(|d| d.category == cat && d.def_num == n).map_or(String::new(), |d| d.item_name.clone());
        let users = self.db.select::<Userod>("", ())?;
        Ok(list
            .into_iter()
            .map(|t| {
                let when = format!("{} {}", crate::format::short_date_raw(t.date_time_entry.date()), t.date_time_entry.format("%-I:%M %p"));
                let user = users.iter().find(|u| u.user_num == t.user_num).map_or(String::new(), |u| u.user_name.clone());
                let cells = vec![when, name(DefCat::ClaimCustomTracking, t.tracking_def_num), t.note.clone(), name(DefCat::ClaimErrorCode, t.tracking_error_def_num), user];
                TrackRow { tracking: t, cells }
            })
            .collect())
    }

    /// FormClaimCustomTrackingUpdate_Load for a new status (with the note to start from) or an entry to edit.
    pub fn claim_track_open(&mut self, claims: Vec<i64>, note: &str, existing: Option<ClaimTracking>) -> Result<TrackView> {
        let excludes_none = self.db.pref("ClaimTrackingStatusExcludesNone")?.as_deref() == Some("1");
        let mut statuses: Vec<(i64, String)> = vec![];
        if !excludes_none {
            statuses.push((0, "None".into()));
        }
        for d in self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ClaimCustomTracking.0,))? {
            statuses.push((d.def_num, d.item_name));
        }
        let mut v = TrackView { claims, statuses, note: note.to_string(), ..Default::default() };
        if let Some(t) = &existing {
            v.status = v.statuses.iter().position(|s| s.0 == t.tracking_def_num);
            v.note = t.note.clone();
        }
        // The combo starts with nothing chosen for a new status (24.3's SelectedIndex -1).
        v.errors.push((0, "None".into(), String::new()));
        let codes = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ClaimErrorCode.0,))?;
        v.errors_enabled = !codes.is_empty();
        for (i, d) in codes.into_iter().enumerate() {
            if existing.as_ref().is_some_and(|t| t.tracking_error_def_num == d.def_num) {
                v.error = i + 1;
            }
            v.errors.push((d.def_num, d.item_name, d.item_value));
        }
        v.existing = existing;
        Ok(v)
    }

    /// SetTextErrorDesc: the chosen error code's description (blank for None or when disabled).
    pub fn claim_track_error_desc(v: &TrackView) -> String {
        if !v.errors_enabled {
            return String::new();
        }
        v.errors.get(v.error).map_or(String::new(), |e| e.2.clone())
    }

    /// butSave_Click: 24.3's checks and question, then each claim's custom tracking and its tracking entry (inserted,
    /// or the edited one updated). Returns the entries saved.
    pub fn claim_track_save(&mut self, v: &mut TrackView, none_ok: bool) -> Result<(TrackSave, Vec<ClaimTracking>)> {
        let Some(si) = v.status else { return fail("You must specify a Custom Track Status.") };
        // 24.3's error code check never stops the save: its "None" item is a definition, so a selection always exists.
        let def = v.statuses[si].0;
        if def == 0 && !none_ok {
            return Ok((TrackSave::AskNone, vec![]));
        }
        let error_def = v.errors.get(v.error).map_or(0, |e| e.0);
        let mut saved = vec![];
        for (k, &claim_num) in v.claims.clone().iter().enumerate() {
            if let Some(old) = self.db.select_one::<Claim>(claim_num)? {
                let mut c = old.clone();
                c.custom_tracking = def;
                self.db.update(&c, &old)?;
            }
            let mut t = match (k, &v.existing) {
                (0, Some(t)) => t.clone(),
                _ => ClaimTracking { claim_num, tracking_type: "StatusHistory".into(), ..Default::default() },
            };
            let before = t.clone();
            t.note = v.note.clone();
            t.tracking_def_num = def;
            t.tracking_error_def_num = error_def;
            t.user_num = self.user.user_num;
            if t.claim_tracking_num == 0 {
                self.db.insert(&mut t)?;
            } else {
                self.db.update(&t, &before)?;
            }
            saved.push(t);
        }
        Ok((TrackSave::Saved, saved))
    }
}

/// FillHeader and FillGrid.
pub fn view_277(x: &X277, raw: String) -> std::result::Result<View277, String> {
    let ids = x.tracking_numbers()?;
    let mut infos = vec![];
    for id in &ids {
        infos.push(x.claim_info(id)?);
    }
    let range = infos.iter().any(|i| !i[7].is_empty());
    let mut columns: Vec<String> = if range { vec!["ServDateFrom".into(), "ServDateTo".into()] } else { vec!["ServiceDate".into()] };
    columns.extend(["Amount", "Status", "Reason", "LName", "FName", "ClaimIdentifier", "PayorControlNum"].map(String::from));
    let (mut na, mut nr) = (0, 0);
    let (mut aa, mut ar) = (Decimal::ZERO, Decimal::ZERO);
    let mut rows = vec![];
    for (id, info) in ids.iter().zip(&infos) {
        let mut row = vec![info[6].clone()];
        if range {
            row.push(info[7].clone());
        }
        let amount = crate::x835::pin_decimal(&info[9]);
        let status = match info[3].as_str() {
            "A" => {
                na += 1;
                aa += amount;
                "Accepted"
            }
            "R" => {
                nr += 1;
                ar += amount;
                "Rejected"
            }
            _ => "",
        };
        row.push(crate::x835::f2(amount));
        row.push(status.into());
        row.push(info[8].clone());
        row.push(info[0].clone());
        row.push(info[1].clone());
        row.push(id.clone());
        row.push(info[4].clone());
        rows.push(row);
    }
    Ok(View277 {
        title: format!("Claim Status Response From {} {}", x.info_source_type(), x.info_source_name()),
        receipt_date: crate::format::short_date_raw(x.receipt_date()),
        process_date: crate::format::short_date_raw(x.process_date()),
        columns,
        rows,
        quantity_accepted: na.to_string(),
        quantity_rejected: nr.to_string(),
        amount_accepted: crate::x835::f2(aa),
        amount_rejected: crate::x835::f2(ar),
        raw,
    })
}

/// pd2_PrintPage: the message text's lines in a 9 point monospace font inside margins of 75, 75, 50 and 100 on a
/// letter page, each line wrapping to the width, a new page after a line ending in a form feed.
pub fn etrans_print_doc(message: &str) -> Doc {
    let font = "Courier New";
    let size = 9.0;
    let (left, top, width, bottom) = (75.0f32, 50.0f32, 850.0f32 - 150.0, 1100.0f32 - 100.0);
    let lh = crate::sheets_fill::measure::line_height(font, size, false);
    let lines = text_lines(message);
    let mut pages = vec![];
    let mut k = 0usize;
    loop {
        let mut ops = vec![];
        let mut y = top;
        while y < bottom && k < lines.len() {
            let text = &lines[k];
            let lens = crate::sheets_fill::measure::line_lengths(text, font, size, false, width);
            let chars: Vec<char> = text.chars().collect();
            let mut at = 0usize;
            for n in lens.iter().copied() {
                let part: String = chars[at.min(chars.len())..(at + n).min(chars.len())].iter().collect();
                at += n;
                ops.push(Op::Text(TextRun {
                    x: crate::sheets_print::p(left),
                    y: crate::sheets_print::p(y) + crate::sheets_fill::measure::ascent(font, false) * size,
                    size,
                    font: font.into(),
                    bold: false,
                    color: Default::default(),
                    text: part.trim_end_matches(['\u{c}']).to_string(),
                    clip: None,
                    advances: None,
                }));
                y += lh;
            }
            if lens.is_empty() {
                y += lh;
            }
            k += 1;
            if text.ends_with('\u{c}') {
                break;
            }
        }
        pages.push(Page { width: crate::sheets_print::p(850.0), height: crate::sheets_print::p(1100.0), ops });
        if k >= lines.len() {
            break;
        }
    }
    Doc { pages }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_split_as_a_text_box_splits_them() {
        assert_eq!(text_lines("a\r\nb\nc\rd"), vec!["a", "b", "c", "d"]);
        assert_eq!(text_lines("x~\r\n"), vec!["x~", ""]);
    }

    #[test]
    fn a_form_feed_starts_a_new_page() {
        let d = etrans_print_doc("one\u{c}\r\ntwo");
        assert_eq!(d.pages.len(), 2);
    }
}
