//! The ortho chart (FormOrthoChart): a grid of service dates by the ortho chart display fields of the chosen tab, the
//! lock that lets one workstation edit a patient's chart at a time (patientnote.UserNumOrthoLocked), adding and deleting
//! date rows, editing cells, and Save (OrthoCharts.Sync and OrthoChartRows.Sync), with the optional ortho chart log
//! (orthochartlog, when OrthoChartLoggingOn) and the security log entries 24.3 makes. The setup windows
//! (FormDisplayFieldsOrthoChart, FormDisplayFieldOrthoEdit, FormOrthoChartSetup) are in ortho_chart/setup.rs.
//!
//! Signatures (the Signature display field): signing a row, Clear Signature, Change User and the Signed / Invalid
//! column are in ortho_chart/sig.rs (24.3's open SignatureBox in its OrthoChart mode; Topaz pads are not built).
use crate::format::{date_time, short_date_raw};
use crate::grid::{cells, Grid};
use crate::{fail, security_log, Result, Session};
use cd_model::table::MIN_DATE;
use cd_model::*;
use chrono::{Local, NaiveDate, NaiveDateTime, Timelike};

pub mod setup;
pub mod more;
pub mod sig;

/// The computer name 24.3 logs (Environment.MachineName).
fn machine() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// A date row with its cells (OrthoChartRow and its ListOrthoCharts).
#[derive(Clone, Debug, Default)]
pub struct ORow {
    pub row: OrthoChartRow,
    pub charts: Vec<OrthoChart>,
    /// Added in this window (24.3's IsNew): shown even with every cell blank.
    pub is_new: bool,
}

impl ORow {
    fn is_empty(&self) -> bool {
        self.charts.is_empty() || self.charts.iter().all(|c| c.field_value.is_empty())
    }
}

/// A grid column after the date: the display field's Description is the key cells are stored under.
#[derive(Clone, Debug, Default)]
pub struct OCol {
    pub field: String,
    pub heading: String,
    pub width: i32,
    pub pick: Option<Vec<String>>,
    pub editable: bool,
    pub internal: String,
}

/// What the grid shows: the columns (the date first) and, per grid row, the index into `rows`.
#[derive(Clone, Debug, Default)]
pub struct OView {
    pub grid: Grid,
    pub cols: Vec<OCol>,
    pub row_of: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct OrthoChartWin {
    pub pat: Patient,
    pub user: Userod,
    /// The tabs that are not hidden, in ItemOrder (OrthoChartTabs.GetDeepCopy(true)).
    pub tabs: Vec<OrthoChartTab>,
    pub links: Vec<OrthoChartTabLink>,
    /// DisplayFields.GetForCategory(OrthoChart): the saved fields in ItemOrder (no defaults exist for this category).
    pub fields: Vec<DisplayField>,
    pub field_names: Vec<String>,
    pub rows: Vec<ORow>,
    pub tab: usize,
    pub read_only: bool,
    pub locked_by_me: bool,
    pub user_num_locked: i64,
    user_num_logging: i64,
    pub locked_label: String,
    pub has_changed: bool,
    pub date_from: NaiveDate,
    pub date_to: NaiveDate,
    pub show_sig_box: bool,
    /// _changedUser: Change User was used to sign; the next signature save gives the row the locked user.
    pub changed_user: bool,
    /// signatureBoxWrapper.SigChanged: set once the grid is filled with the Signature column showing (its
    /// ClearSignature) and never reset, so Save syncs and Cancel asks from then on, as in 24.3.
    pub sig_box_changed: bool,
    can_edit: Vec<(NaiveDateTime, bool)>,
    /// The patient fields shown at the ortho chart location (gridPat): name, value, def or field number.
    pub pat_fields: Grid,
    /// OrthoCaseInfoInOrthoChart: 24.3 shows the ortho case grid (not built here).
    pub show_case_info: bool,
    logging: bool,
    /// How long Take Control waits for the other workstation to save (5.5 seconds in 24.3).
    pub wait_ms: u64,
}

fn now_local() -> NaiveDateTime {
    Local::now().naive_local().with_nanosecond(0).unwrap()
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// DateTime.ToShortDateString, or the whole DateTime.ToString() when the time is not midnight.
pub fn service_text(t: NaiveDateTime) -> String {
    if t.time() == chrono::NaiveTime::MIN {
        short_date_raw(t.date())
    } else {
        date_time(t)
    }
}

/// The ortho chart field-edited and signature log entries end with the service date as yyyyMMdd
/// (OrthoCharts.GetOrthoDateFromLog reads it back for the audit trail).
pub fn date_from_log(text: &str) -> NaiveDate {
    if text.len() >= 8 && text.is_char_boundary(text.len() - 8) {
        let d = &text[text.len() - 8..];
        if let (Ok(y), Ok(m), Ok(dd)) = (d[0..4].parse::<i32>(), d[4..6].parse::<u32>(), d[6..8].parse::<u32>()) {
            if let Some(v) = NaiveDate::from_ymd_opt(y, m, dd) {
                return v;
            }
        }
    }
    let old = "Ortho chart field edited.  Field date: ";
    if let Some(rest) = text.strip_prefix(old) {
        if let Some(d) = crate::format::parse_short_date(rest.get(..10).unwrap_or(rest).trim()) {
            return d;
        }
    }
    MIN_DATE
}

impl Session {
    /// Security.IsAuthorized(perm, date, suppress): the permission and its date limit (the date part only).
    pub(crate) fn authorized_on(&mut self, perm: EnumPermType, date: NaiveDate) -> Result<bool> {
        let rows = self.permissions(perm)?;
        if rows.is_empty() {
            return Ok(false);
        }
        let limit = crate::perm::date_limit(&rows, self.db.now()?.date());
        Ok(date > limit)
    }

    fn ortho_user_name(&mut self, user_num: i64) -> Result<String> {
        Ok(self.db.select_one::<Userod>(user_num)?.map(|u| u.user_name).unwrap_or_default())
    }

    /// OrthoChartLogs.Log, when OrthoChartLoggingOn: the patient and user only.
    fn ortho_log(&mut self, w: &OrthoChartWin, text: &str, user_num: i64) -> Result<()> {
        if !w.logging {
            return Ok(());
        }
        let mut l = OrthoChartLog { log_data: text.into(), computer_name: machine(), pat_num: w.pat.pat_num, user_num, date_time_log: now_local(), ..Default::default() };
        self.db.insert(&mut l)?;
        Ok(())
    }

    /// OrthoChartLogs.Log with an ortho chart row (its user when none is given).
    fn ortho_log_row(&mut self, w: &OrthoChartWin, text: &str, r: &OrthoChartRow, user_num: i64) -> Result<()> {
        if !w.logging {
            return Ok(());
        }
        let mut l = OrthoChartLog {
            log_data: text.into(),
            computer_name: machine(),
            pat_num: r.pat_num,
            date_time_service: r.date_time_service,
            user_num: if user_num == 0 { r.user_num } else { user_num },
            prov_num: r.prov_num,
            ortho_chart_row_num: r.ortho_chart_row_num,
            date_time_log: now_local(),
            ..Default::default()
        };
        self.db.insert(&mut l)?;
        Ok(())
    }

    /// OrthoChartLogs.Log with a list of cells.
    fn ortho_log_charts(&mut self, w: &OrthoChartWin, text: &str, charts: &[OrthoChart]) -> Result<()> {
        if !w.logging {
            return Ok(());
        }
        let mut data = format!("{text}\r\nOrthoChart Values:\r\n");
        for c in charts {
            data += &format!("\tOrthoChartNum:{} - {}:{}\r\n", c.ortho_chart_num, c.field_name, c.field_value);
        }
        let mut l = OrthoChartLog { log_data: data, computer_name: machine(), pat_num: w.pat.pat_num, user_num: self.user.user_num, date_time_log: now_local(), ..Default::default() };
        self.db.insert(&mut l)?;
        Ok(())
    }

    /// OrthoChartLogs.LogDb with a row number only.
    fn ortho_log_db(&mut self, w: &OrthoChartWin, text: &str, row_num: i64) -> Result<()> {
        if !w.logging {
            return Ok(());
        }
        let mut l = OrthoChartLog { log_data: text.into(), computer_name: machine(), ortho_chart_row_num: row_num, user_num: self.user.user_num, date_time_log: now_local(), ..Default::default() };
        self.db.insert(&mut l)?;
        Ok(())
    }

    /// OrthoChartLogs.LogDb with the row.
    fn ortho_log_db_row(&mut self, w: &OrthoChartWin, text: &str, r: &OrthoChartRow) -> Result<()> {
        if !w.logging {
            return Ok(());
        }
        let mut l = OrthoChartLog {
            log_data: text.into(),
            computer_name: machine(),
            pat_num: r.pat_num,
            date_time_service: r.date_time_service,
            user_num: self.user.user_num,
            prov_num: r.prov_num,
            ortho_chart_row_num: r.ortho_chart_row_num,
            date_time_log: now_local(),
            ..Default::default()
        };
        self.db.insert(&mut l)?;
        Ok(())
    }

    fn ortho_log_refresh(&mut self, w: &OrthoChartWin) -> Result<()> {
        if !w.logging {
            return Ok(());
        }
        let rows: Vec<String> = w
            .rows
            .iter()
            .map(|r| {
                let cs: Vec<String> = r.charts.iter().map(|c| format!("FieldName={} FieldValue={}", c.field_name, c.field_value)).collect();
                format!("orthochartrownum={} sig: {}\r\n OrthoCharts Count: {} values: {}", r.row.ortho_chart_row_num, r.row.signature, r.charts.len(), cs.join(","))
            })
            .collect();
        let text = format!("Refreshed orthochartrow/orthocharts in memory. OrthoChartRows Count:{} values: {}", w.rows.len(), rows.join(","));
        let u = w.user.user_num;
        self.ortho_log(w, &text, u)
    }

    /// OrthoChartRows.GetAllForPatient (with the cells, ordered by OrthoChartNum), then sorted by service date.
    fn ortho_rows(&mut self, pat_num: i64) -> Result<Vec<ORow>> {
        let rows = self.db.select::<OrthoChartRow>("WHERE PatNum = ?", (pat_num,))?;
        let nums: Vec<String> = rows.iter().map(|r| r.ortho_chart_row_num.to_string()).collect();
        let charts = if nums.is_empty() { vec![] } else { self.db.select::<OrthoChart>(&format!("WHERE OrthoChartRowNum IN({}) ORDER BY OrthoChartNum", nums.join(",")), ())? };
        let out: Vec<ORow> = rows
            .into_iter()
            .map(|r| {
                let cs = charts.iter().filter(|c| c.ortho_chart_row_num == r.ortho_chart_row_num).cloned().collect();
                ORow { row: r, charts: cs, is_new: false }
            })
            .collect();
        // The database's order; callers sort by service date where 24.3 does.
        Ok(out)
    }

    /// PatientNotes.GetUserNumOrthoLocked: inserts the patient's note row when there is none (and reads 0).
    fn ortho_lock_get(&mut self, pat_num: i64) -> Result<i64> {
        let v = self.db.rows("SELECT UserNumOrthoLocked FROM patientnote WHERE PatNum = ?", (pat_num,))?;
        match v.first() {
            Some(r) => Ok(r[0].as_i64()),
            None => {
                self.db.execute("INSERT INTO patientnote (PatNum,SecDateTEntry) VALUES(?,NOW()) ON DUPLICATE KEY UPDATE PatNum=?", (pat_num, pat_num))?;
                Ok(0)
            }
        }
    }

    fn ortho_lock_set(&mut self, pat_num: i64, user_num: i64) -> Result<()> {
        self.db.execute("UPDATE patientnote SET UserNumOrthoLocked = ? WHERE PatNum = ?", (user_num, pat_num))?;
        Ok(())
    }

    /// FormOrthoChart_Load. `tab` is the index into the visible tabs (0 from the toolbar button).
    pub fn ortho_chart_open(&mut self, pat_num: i64, tab: usize) -> Result<OrthoChartWin> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return fail("Please select a patient.") };
        let tabs = self.db.select::<OrthoChartTab>("ORDER BY ItemOrder", ())?.into_iter().filter(|t| !t.is_hidden).collect::<Vec<_>>();
        if tabs.is_empty() {
            return fail("The ortho chart has no visible tabs.");
        }
        let logging = self.db.pref("OrthoChartLoggingOn")?.as_deref() == Some("1");
        let mut w = OrthoChartWin {
            pat,
            user: self.user.clone(),
            tabs,
            links: self.db.select::<OrthoChartTabLink>("ORDER BY ItemOrder", ())?,
            fields: vec![],
            field_names: vec![],
            rows: vec![],
            tab: 0,
            read_only: false,
            locked_by_me: false,
            user_num_locked: 0,
            user_num_logging: 0,
            locked_label: String::new(),
            has_changed: false,
            date_from: MIN_DATE,
            date_to: MIN_DATE,
            show_sig_box: false,
            changed_user: false,
            sig_box_changed: false,
            can_edit: vec![],
            pat_fields: Grid::default(),
            show_case_info: self.db.pref("OrthoCaseInfoInOrthoChart")?.as_deref() == Some("1"),
            logging,
            wait_ms: 5500,
        };
        let u = w.user.user_num;
        self.ortho_log(&w, "FormOrthoChart_Load()", u)?;
        // The permissions take dates; checked here for a date far ahead (Today + NewerDaysMax), so only whether the group has them.
        let far = today() + chrono::Duration::days(3000);
        if !self.authorized_on(EnumPermType::OrthoChartEditFull, far)? && !self.authorized_on(EnumPermType::OrthoChartEditUser, far)? {
            self.ortho_log(&w, "FormOrthoChart_Load(), security not authorized.", u)?;
            w.read_only = true;
        }
        self.ortho_lock_initial(&mut w)?;
        self.ortho_fill_fields(&mut w)?;
        w.rows = self.ortho_rows(w.pat.pat_num)?;
        self.ortho_log_refresh(&w)?;
        if w.locked_by_me {
            let t = today();
            let need = match w.rows.iter().find(|r| r.row.date_time_service.date() == t) {
                None => true,
                Some(r) => !r.charts.iter().any(|c| w.field_names.contains(&c.field_name)),
            };
            if need {
                let mut r = OrthoChartRow { pat_num: w.pat.pat_num, prov_num: w.pat.pri_prov, date_time_service: t.and_hms_opt(0, 0, 0).unwrap(), user_num: u, signature: String::new(), ..Default::default() };
                self.db.insert(&mut r)?;
                self.ortho_log_row(&w, "FormOrthoChart_Load(), orthoChartRow added", &r, 0)?;
                w.rows.push(ORow { row: r, charts: vec![], is_new: true });
            }
        }
        w.rows.sort_by_key(|r| r.row.date_time_service);
        if tab != 0 && tab < w.tabs.len() {
            w.tab = tab;
            self.ortho_log(&w, "FormOrthoChart_Load(), tab index not changed", u)?;
        } else {
            self.ortho_log(&w, "FormOrthoChart_Load(), tab index changed, so FillGrid.", u)?;
        }
        self.ortho_view(&mut w)?;
        w.pat_fields = self.ortho_pat_fields(w.pat.pat_num)?;
        self.ortho_log(&w, "End of FormOrthoChart_Load()", u)?;
        Ok(w)
    }

    /// FillLockedInitial.
    fn ortho_lock_initial(&mut self, w: &mut OrthoChartWin) -> Result<()> {
        if w.read_only {
            return Ok(());
        }
        let u = w.user.user_num;
        w.user_num_locked = self.ortho_lock_get(w.pat.pat_num)?;
        if w.user_num_locked == 0 {
            self.ortho_log(w, "FillLockedInitial(), _userNumLocked=0 indicating not locked by anyone else and I will take control.", u)?;
            w.locked_by_me = true;
            w.user_num_locked = u;
            w.locked_label = format!("Locked by: {}", self.ortho_user_name(u)?);
            self.ortho_lock_set(w.pat.pat_num, u)?;
        } else {
            let t = format!("FillLockedInitial(), _userNumLocked={} so I am locked out.", w.user_num_locked);
            self.ortho_log(w, &t, u)?;
            let n = w.user_num_locked;
            w.locked_label = format!("Locked by: {}", self.ortho_user_name(n)?);
        }
        Ok(())
    }

    /// After the setup window's OK from the chart's Setup menu: FillTabs (the same tab stays chosen when it is still
    /// shown) and FillDisplayFields; the rows are kept.
    pub fn ortho_chart_reload_setup(&mut self, w: &mut OrthoChartWin) -> Result<()> {
        let cur = w.tabs.get(w.tab).map(|t| t.ortho_chart_tab_num);
        let tabs: Vec<OrthoChartTab> = self.db.select::<OrthoChartTab>("ORDER BY ItemOrder", ())?.into_iter().filter(|t| !t.is_hidden).collect();
        if tabs.is_empty() {
            return fail("The ortho chart has no visible tabs.");
        }
        w.tab = tabs.iter().position(|t| Some(t.ortho_chart_tab_num) == cur).unwrap_or(0);
        w.tabs = tabs;
        w.links = self.db.select::<OrthoChartTabLink>("ORDER BY ItemOrder", ())?;
        self.ortho_fill_fields(w)
    }

    /// FillDisplayFields.
    fn ortho_fill_fields(&mut self, w: &mut OrthoChartWin) -> Result<()> {
        w.fields = self.db.select::<DisplayField>("WHERE Category = ? ORDER BY ItemOrder", (DisplayFieldCategory::OrthoChart.0,))?;
        w.field_names = w.fields.iter().map(|f| f.description.clone()).collect();
        Ok(())
    }

    /// The tab's display fields in tab link order (GetDisplayFieldsForCurrentTab).
    pub fn ortho_tab_fields(w: &OrthoChartWin) -> Vec<DisplayField> {
        let tab = w.tabs[w.tab].ortho_chart_tab_num;
        let mut links: Vec<&OrthoChartTabLink> = w.links.iter().filter(|l| l.ortho_chart_tab_num == tab).collect();
        links.sort_by_key(|l| l.item_order);
        links.iter().filter_map(|l| w.fields.iter().find(|f| f.display_field_num == l.display_field_num).cloned()).collect()
    }

    /// FillGrid: the columns of the tab and the rows within the date range.
    pub fn ortho_view(&mut self, w: &mut OrthoChartWin) -> Result<OView> {
        let tab = w.tabs[w.tab].clone();
        let fields = Self::ortho_tab_fields(w);
        let mut v = OView::default();
        v.grid.title = tab.tab_name.clone();
        v.grid.columns.push(crate::grid::GridColumn { heading: "Date".into(), width: 135.0 });
        for f in &fields {
            let heading = if f.description_override.is_empty() { f.description.clone() } else { f.description_override.clone() };
            let mut width = f.column_width;
            if let Some(l) = w.links.iter().find(|l| l.ortho_chart_tab_num == tab.ortho_chart_tab_num && l.display_field_num == f.display_field_num) {
                if l.column_width_override > 0 {
                    width = l.column_width_override;
                }
            }
            let pick = if f.pick_list.is_empty() { None } else { Some(f.pick_list.split("\r\n").map(String::from).collect::<Vec<_>>()) };
            let editable = pick.is_none() && f.internal_name != "Signature" && f.internal_name != "Provider";
            v.grid.columns.push(crate::grid::GridColumn { heading: heading.clone(), width: width as f32 });
            v.cols.push(OCol { field: f.description.clone(), heading, width, pick, editable, internal: f.internal_name.clone() });
        }
        w.show_sig_box = w.fields.iter().any(|f| f.internal_name == "Signature");
        let from = w.date_from;
        let to = if w.date_to == MIN_DATE { NaiveDate::MAX } else { w.date_to };
        let provs = self.db.select::<Provider>("", ())?;
        for (i, r) in w.rows.iter().enumerate() {
            let d = r.row.date_time_service.date();
            if d < from || d > to {
                continue;
            }
            if !r.charts.is_empty() && !r.charts.iter().any(|c| w.field_names.contains(&c.field_name)) {
                continue;
            }
            let mut cs = vec![service_text(r.row.date_time_service)];
            for f in &fields {
                let text = if f.internal_name == "Signature" {
                    String::new()
                } else if f.internal_name == "Provider" {
                    provs.iter().find(|p| p.prov_num == r.row.prov_num).map(|p| p.abbr.clone()).unwrap_or_default()
                } else {
                    r.charts.iter().find(|c| c.field_name == f.description).map(|c| c.field_value.clone()).unwrap_or_default()
                };
                cs.push(text);
            }
            if r.is_new || !cs[1..].iter().all(|c| c.trim().is_empty()) {
                // DisplaySignature(i, false) for every row: the Signature column says Signed or Invalid, and the row is
                // pale green or pale pink (white when unsigned).
                let (sig_text, back) = if w.show_sig_box { let d = self.ortho_sig_display(w, i)?; (d.cell, d.back) } else { (String::new(), None) };
                if let Some(k) = fields.iter().position(|f| f.internal_name == "Signature") {
                    cs[k + 1] = sig_text;
                }
                let gr = v.grid.add(cells(cs));
                gr.key = r.row.ortho_chart_row_num;
                gr.back_color = back;
                v.row_of.push(i);
            }
        }
        // FillGrid ends with signatureBoxWrapper.ClearSignature(false) when the Signature column shows.
        if w.show_sig_box {
            w.sig_box_changed = true;
        }
        // FillGrid also asks CanEditRow for every row, which fills its cache.
        let dates: Vec<NaiveDateTime> = w.rows.iter().filter(|r| r.row.date_time_service.date() >= from && r.row.date_time_service.date() <= to).map(|r| r.row.date_time_service).collect();
        for d in dates {
            self.ortho_can_edit_row(w, d, &v)?;
        }
        Ok(v)
    }

    /// CanEditRow, remembered per service date for the window's life.
    pub fn ortho_can_edit_row(&mut self, w: &mut OrthoChartWin, dt: NaiveDateTime, v: &OView) -> Result<bool> {
        if let Some((_, b)) = w.can_edit.iter().find(|(d, _)| *d == dt) {
            return Ok(*b);
        }
        let b = if self.authorized_on(EnumPermType::OrthoChartEditFull, dt.date())? {
            true
        } else if !self.authorized_on(EnumPermType::OrthoChartEditUser, dt.date())? {
            false
        } else if !w.show_sig_box {
            true
        } else {
            match v.row_of.iter().map(|&i| &w.rows[i]).find(|r| r.row.date_time_service == dt) {
                None => true,
                Some(r) if r.row.user_num == w.user.user_num => true,
                Some(r) => r.row.signature.len() < 3,
            }
        };
        w.can_edit.push((dt, b));
        Ok(b)
    }

    /// gridMain_CellLeave: stores a cell's new text when the user may edit the row; otherwise the old text stays and
    /// 24.3's message comes back (only when the text was changed).
    pub fn ortho_set_cell(&mut self, w: &mut OrthoChartWin, v: &OView, grid_row: usize, col: usize, text: &str) -> Result<Option<String>> {
        let i = v.row_of[grid_row];
        let field = v.cols[col - 1].field.clone();
        let dt = w.rows[i].row.date_time_service;
        let old = Self::ortho_value(w, i, &field);
        if self.ortho_can_edit_row(w, dt, v)? {
            if text != old {
                Self::ortho_put_value(w, i, text, &field);
                w.has_changed = true;
                let r = w.rows[i].row.clone();
                self.ortho_log_row(w, &format!("gridMain_CellLeave(), old: {old}, new:{text}"), &r, 0)?;
            }
            Ok(None)
        } else if text != old {
            Ok(Some("You need either Ortho Chart Edit (full) or Ortho Chart Edit (same user, signed) to edit this ortho chart.".into()))
        } else {
            Ok(None)
        }
    }

    /// A pick list cell: gridMain_CellSelectionCommitted marks the window changed when the row is editable, then the
    /// cell leave stores the value.
    pub fn ortho_pick_cell(&mut self, w: &mut OrthoChartWin, v: &OView, grid_row: usize, col: usize, text: &str) -> Result<Option<String>> {
        let dt = w.rows[v.row_of[grid_row]].row.date_time_service;
        if self.ortho_can_edit_row(w, dt, v)? {
            w.has_changed = true;
        }
        self.ortho_set_cell(w, v, grid_row, col, text)
    }

    /// GetValueFromList.
    pub fn ortho_value(w: &OrthoChartWin, i: usize, field: &str) -> String {
        let sig = w.fields.iter().find(|f| f.internal_name == "Signature").map(|f| f.description.clone()).unwrap_or_default();
        if field == sig {
            return w.rows[i].row.signature.clone();
        }
        w.rows[i].charts.iter().find(|c| c.field_name == field).map(|c| c.field_value.clone()).unwrap_or_default()
    }

    /// SetValueInList.
    fn ortho_put_value(w: &mut OrthoChartWin, i: usize, value: &str, field: &str) {
        let sig = w.fields.iter().find(|f| f.internal_name == "Signature").map(|f| f.description.clone()).unwrap_or_default();
        let pat_num = w.pat.pat_num;
        let r = &mut w.rows[i];
        r.row.user_num = w.user.user_num;
        if field == sig {
            r.row.signature = value.into();
            return;
        }
        match r.charts.iter_mut().find(|c| c.field_name == field) {
            Some(c) => c.field_value = value.into(),
            None => r.charts.push(OrthoChart { field_name: field.into(), field_value: value.into(), ortho_chart_row_num: r.row.ortho_chart_row_num, pat_num, ..Default::default() }),
        }
    }

    /// butAdd_Click after the Add Date window (FrmOrthoChartAddDate): a new row is inserted at once.
    pub fn ortho_add_date(&mut self, w: &mut OrthoChartWin, text: &str, prov_num: i64) -> Result<()> {
        let Some(dt) = crate::format::parse_date_time(text) else { return fail("Please fix date entry.") };
        let mut r = OrthoChartRow { pat_num: w.pat.pat_num, date_time_service: dt, prov_num, user_num: w.user.user_num, signature: String::new(), ..Default::default() };
        self.db.insert(&mut r)?;
        w.rows.push(ORow { row: r.clone(), charts: vec![], is_new: true });
        w.rows.sort_by_key(|r| r.row.date_time_service);
        let u = w.user.user_num;
        self.ortho_log(w, &format!("butAdd_click() New OrthoChartRow was added to the in memory list with OrthoChartNum: {}", r.ortho_chart_row_num), u)?;
        w.has_changed = true;
        w.date_from = MIN_DATE;
        w.date_to = MIN_DATE;
        Ok(())
    }

    /// butDelete_Click's permission check (the row's date), before 24.3's "Delete entire row?" question.
    pub fn ortho_delete_check(&mut self, w: &OrthoChartWin, v: &OView, grid_row: Option<usize>) -> Result<()> {
        let Some(g) = grid_row else { return fail("Please select an Ortho Chart row first.") };
        let d = w.rows[v.row_of[g]].row.date_time_service.date();
        if self.permissions(EnumPermType::OrthoChartEditFull)?.is_empty() {
            return fail(format!("Not authorized.\nA user with the SecurityAdmin permission must grant you access for:\n{}", EnumPermType::OrthoChartEditFull.name()));
        }
        if !self.authorized_on(EnumPermType::OrthoChartEditFull, d)? {
            return fail(format!("Not authorized for\n{}\nDate limitation", EnumPermType::OrthoChartEditFull.name()));
        }
        Ok(())
    }

    /// After Yes: the tab's cells go from the row; a row left with none goes from the list (Save then deletes it).
    pub fn ortho_delete_row(&mut self, w: &mut OrthoChartWin, v: &OView, grid_row: usize) -> Result<()> {
        let i = v.row_of[grid_row];
        let names: Vec<String> = Self::ortho_tab_fields(w).into_iter().map(|f| f.description).collect();
        let u = w.user.user_num;
        self.ortho_log(w, "butDelete_Click() we have deleted OrthoChartRows", u)?;
        w.rows[i].charts.retain(|c| !names.contains(&c.field_name));
        if w.rows[i].charts.is_empty() {
            let n = w.rows[i].row.ortho_chart_row_num;
            w.rows.retain(|r| r.row.ortho_chart_row_num != n);
        }
        w.has_changed = true;
        Ok(())
    }

    /// butSave_Click: unlocks, then saves (or only drops today's empty rows when nothing changed).
    pub fn ortho_save(&mut self, w: &mut OrthoChartWin) -> Result<()> {
        self.ortho_lock_set(w.pat.pat_num, 0)?;
        if !w.has_changed && !w.sig_box_changed {
            return self.ortho_delete_empty(w);
        }
        self.ortho_save_db(w)
    }

    /// FormClosing with Cancel (after the "Unsaved changes will be lost." question when something changed).
    pub fn ortho_cancel(&mut self, w: &mut OrthoChartWin) -> Result<()> {
        if w.read_only {
            return Ok(());
        }
        if w.locked_by_me {
            self.ortho_lock_set(w.pat.pat_num, 0)?;
            self.ortho_delete_empty(w)?;
        }
        Ok(())
    }

    /// DeleteRowsIfEmpty: today's rows with no values.
    fn ortho_delete_empty(&mut self, w: &OrthoChartWin) -> Result<()> {
        let t = today();
        for r in &w.rows {
            if r.row.date_time_service.date() != t {
                continue;
            }
            if r.is_empty() {
                self.db.execute("DELETE FROM orthochartrow WHERE OrthoChartRowNum = ?", (r.row.ortho_chart_row_num,))?;
            }
        }
        Ok(())
    }

    /// SaveToDb: OrthoCharts.Sync then OrthoChartRows.Sync.
    fn ortho_save_db(&mut self, w: &mut OrthoChartWin) -> Result<()> {
        let mut new_charts = vec![];
        let mut del_rows = vec![];
        for r in &w.rows {
            if r.is_empty() {
                del_rows.push(r.row.ortho_chart_row_num);
                continue;
            }
            new_charts.extend(r.charts.iter().cloned());
        }
        let kept: Vec<OrthoChartRow> = w.rows.iter().filter(|r| !del_rows.contains(&r.row.ortho_chart_row_num)).map(|r| r.row.clone()).collect();
        let u = w.user.user_num;
        self.ortho_log(w, "SaveToDb(), Individual Insert, Update, and Delete entries will be logged separately.", u)?;
        self.ortho_sync_charts(w, new_charts)?;
        self.ortho_sync_rows(w, kept)?;
        Ok(())
    }

    /// OrthoCharts.Sync.
    fn ortho_sync_charts(&mut self, w: &OrthoChartWin, list_new: Vec<OrthoChart>) -> Result<()> {
        let pat_num = w.pat.pat_num;
        let rows = self.db.select::<OrthoChartRow>("WHERE PatNum = ?", (pat_num,))?;
        let nums: Vec<String> = rows.iter().map(|r| r.ortho_chart_row_num.to_string()).collect();
        let mut db = if nums.is_empty() { vec![] } else { self.db.select::<OrthoChart>(&format!("WHERE OrthoChartRowNum IN({}) ORDER BY OrthoChartNum", nums.join(",")), ())? };
        self.ortho_log_charts(w, "OrthoCharts.Sync() - orthocharts after getting from the database.", &db)?;
        let names: Vec<String> = w.fields.iter().map(|f| f.description.clone()).collect();
        db.retain(|c| names.contains(&c.field_name));
        let mut new: Vec<OrthoChart> = list_new.into_iter().filter(|c| names.contains(&c.field_name)).collect();
        crate::dotnet_sort::sort_by(&mut new, |a, b| a.ortho_chart_num.cmp(&b.ortho_chart_num));
        self.ortho_log_charts(w, "OrthoCharts.Sync() - orthocharts passed into method after sorting.", &new)?;
        crate::dotnet_sort::sort_by(&mut db, |a, b| a.ortho_chart_num.cmp(&b.ortho_chart_num));
        self.ortho_log_charts(w, "OrthoCharts.Sync() - orthocharts from db after sorting.", &db)?;
        let (mut ins, mut upd_new, mut upd_db, mut del) = (vec![], vec![], vec![], vec![]);
        let (mut a, mut b) = (0, 0);
        while a < new.len() || b < db.len() {
            match (new.get(a), db.get(b)) {
                (Some(n), None) => {
                    ins.push(n.clone());
                    a += 1;
                }
                (None, Some(d)) => {
                    del.push(d.clone());
                    b += 1;
                }
                (Some(n), Some(d)) if n.ortho_chart_num < d.ortho_chart_num => {
                    ins.push(n.clone());
                    a += 1;
                }
                (Some(n), Some(d)) if n.ortho_chart_num > d.ortho_chart_num => {
                    del.push(d.clone());
                    b += 1;
                }
                (Some(n), Some(d)) => {
                    upd_new.push(n.clone());
                    upd_db.push(d.clone());
                    a += 1;
                    b += 1;
                }
                (None, None) => break,
            }
        }
        for c in ins.iter_mut() {
            if c.field_value.is_empty() {
                continue;
            }
            self.ortho_log_db(w, &format!("Sync orthochart.Insert(), FieldName:{}, FieldValue:{}", c.field_name, c.field_value), c.ortho_chart_row_num)?;
            self.db.insert(c)?;
        }
        let user = self.user.clone();
        for (n, d) in upd_new.iter().zip(upd_db.iter()) {
            if n.field_value == d.field_value {
                continue;
            }
            if !n.field_value.is_empty() {
                self.ortho_log_db(w, &format!("Sync orthochart.Update(), FieldName:{}, FieldValue:{}", n.field_name, n.field_value), n.ortho_chart_row_num)?;
                self.db.update(n, d)?;
            } else {
                self.ortho_log_db(w, &format!("Sync orthochart.Add(), FieldName:{}, FieldValue:{}", n.field_name, n.field_value), n.ortho_chart_row_num)?;
                del.push(d.clone());
            }
            let mut text = format!("Ortho chart field edited. Field name: {}\r\n", n.field_name);
            text += &format!("Old value: \"{}\"  New value: \"{}\" ", d.field_value, n.field_value);
            text += &format!("OrthoChartRowNum: \"{}\" ", n.ortho_chart_row_num);
            if let Some(r) = w.rows.iter().find(|r| r.row.ortho_chart_row_num == n.ortho_chart_row_num) {
                text += &r.row.date_time_service.format("%Y%m%d").to_string();
            }
            security_log::write(&mut self.db, &user, EnumPermType::OrthoChartEditFull, pat_num, &text, 0)?;
        }
        for d in &del {
            self.db.execute("DELETE FROM orthochart WHERE OrthoChartNum = ?", (d.ortho_chart_num,))?;
        }
        Ok(())
    }

    /// OrthoChartRows.Sync: inserts, updates (with the signature log entries) and deletes the rows not in the list.
    fn ortho_sync_rows(&mut self, w: &OrthoChartWin, mut list_new: Vec<OrthoChartRow>) -> Result<bool> {
        let mut db = self.db.select::<OrthoChartRow>("WHERE PatNum = ?", (w.pat.pat_num,))?;
        list_new.sort_by_key(|r| r.ortho_chart_row_num);
        db.sort_by_key(|r| r.ortho_chart_row_num);
        let (mut ins, mut upd_new, mut upd_db, mut del) = (vec![], vec![], vec![], vec![]);
        let (mut a, mut b) = (0, 0);
        while a < list_new.len() || b < db.len() {
            match (list_new.get(a), db.get(b)) {
                (Some(n), None) => {
                    ins.push(n.clone());
                    a += 1;
                }
                (None, Some(d)) => {
                    del.push(d.ortho_chart_row_num);
                    b += 1;
                }
                (Some(n), Some(d)) if n.ortho_chart_row_num < d.ortho_chart_row_num => {
                    ins.push(n.clone());
                    a += 1;
                }
                (Some(n), Some(d)) if n.ortho_chart_row_num > d.ortho_chart_row_num => {
                    del.push(d.ortho_chart_row_num);
                    b += 1;
                }
                (Some(n), Some(d)) => {
                    upd_new.push(n.clone());
                    upd_db.push(d.clone());
                    a += 1;
                    b += 1;
                }
                (None, None) => break,
            }
        }
        let user = self.user.clone();
        for r in ins.iter_mut() {
            if r.user_num == 0 {
                r.user_num = user.user_num;
            }
            self.ortho_log_db_row(w, "Sync orthochartrow.Insert()", r)?;
            self.db.insert(r)?;
        }
        let mut updated = 0;
        for (n, d) in upd_new.iter().zip(upd_db.iter()) {
            if self.db.update(n, d)? {
                self.ortho_log_db_row(w, "Sync orthochartrow.Update()", n)?;
                updated += 1;
                let mut text = String::new();
                if !d.signature.is_empty() && !n.signature.is_empty() {
                    text += "Signature modified. ";
                } else if !d.signature.is_empty() && n.signature.is_empty() {
                    text += "Signature deleted. ";
                }
                if !text.is_empty() {
                    text += &d.date_time_service.format("%Y%m%d").to_string();
                    security_log::write(&mut self.db, &user, EnumPermType::OrthoChartEditFull, n.pat_num, &text, 0)?;
                }
            }
        }
        if !del.is_empty() {
            let list: Vec<String> = del.iter().map(|x| x.to_string()).collect();
            self.db.execute(&format!("DELETE FROM orthochartrow WHERE OrthoChartRowNum IN ({})", list.join(",")), ())?;
        }
        Ok(updated > 0 || !ins.is_empty() || !del.is_empty())
    }

    /// buttonTakeControl_Click. A message comes back when another workstation took control in the meantime.
    pub fn ortho_take_control(&mut self, w: &mut OrthoChartWin) -> Result<Option<String>> {
        let u = w.user.user_num;
        let mut n = self.ortho_lock_get(w.pat.pat_num)?;
        if n == -5 {
            let t = format!("buttonTakeControl_Click(), userNum=-5, so we are taking control from a workstation that changed users to sign an orthochartrow. Changing userNum to {}", w.user_num_locked);
            self.ortho_log(w, &t, u)?;
            n = w.user_num_locked;
        }
        if n != w.user_num_locked {
            let t = format!("buttonTakeControl_Click(), userNum!=_userNumLocked, so someone else (usernum {n}) grabbed control in the last few seconds, so we don't want to immediately grab it.");
            self.ortho_log(w, &t, u)?;
            w.locked_label = self.ortho_user_name(n)?;
            w.user_num_locked = n;
            return Ok(Some("Another user just took control.  If you want to take control from them, try again.".into()));
        }
        if n == u {
            self.ortho_log(w, "buttonTakeControl_Click(), Current user already has lock on different workstation.", u)?;
            self.ortho_lock_set(w.pat.pat_num, -1)?;
            std::thread::sleep(std::time::Duration::from_millis(w.wait_ms));
        }
        w.locked_by_me = true;
        self.ortho_lock_set(w.pat.pat_num, u)?;
        let t = format!("buttonTakeControl_Click(), Took control from userNum {}", w.user_num_locked);
        self.ortho_log(w, &t, u)?;
        w.user_num_locked = u;
        w.locked_label = format!("Locked by: {}", self.ortho_user_name(u)?);
        std::thread::sleep(std::time::Duration::from_millis(w.wait_ms));
        w.rows = self.ortho_rows(w.pat.pat_num)?;
        w.rows.sort_by_key(|r| r.row.date_time_service);
        self.ortho_log_refresh(w)?;
        w.pat_fields = self.ortho_pat_fields(w.pat.pat_num)?;
        Ok(None)
    }

    /// timerLocked_Tick (every 4 seconds). Returns 24.3's message when another workstation took control.
    pub fn ortho_poll(&mut self, w: &mut OrthoChartWin) -> Result<Option<String>> {
        if w.read_only {
            return Ok(None);
        }
        let u = w.user.user_num;
        let n = self.ortho_lock_get(w.pat.pat_num)?;
        if n == -5 {
            if w.user_num_logging != n {
                let t = format!("timerLocked_Tick(), _userNum=-5, indicating that an instance of OD changed from '{}' to '{n}' user locally.", w.user_num_logging);
                self.ortho_log(w, &t, u)?;
                w.user_num_logging = n;
            }
            return Ok(None);
        }
        if n == w.user_num_locked {
            w.user_num_logging = n;
            return Ok(None);
        }
        if n == 0 {
            let t = format!("timerLocked_Tick(), _userNum=0, indicating that someone else just closed their ortho chart for this patient.It changed from '{}' to '{n}'", w.user_num_logging);
            self.ortho_log(w, &t, u)?;
            w.user_num_logging = n;
            w.locked_by_me = false;
            w.locked_label = "Locked by: Nobody".into();
            w.user_num_locked = 0;
            w.rows = self.ortho_rows(w.pat.pat_num)?;
            w.rows.sort_by_key(|r| r.row.date_time_service);
            self.ortho_log_refresh(w)?;
            w.pat_fields = self.ortho_pat_fields(w.pat.pat_num)?;
            return Ok(None);
        }
        let t = format!("timerLocked_Tick(), _userNum={n}, indicating that that user just took control.");
        self.ortho_log(w, &t, u)?;
        w.user_num_logging = n;
        w.locked_by_me = false;
        self.ortho_save_db(w)?;
        w.rows = self.ortho_rows(w.pat.pat_num)?;
        w.rows.sort_by_key(|r| r.row.date_time_service);
        self.ortho_log_refresh(w)?;
        w.locked_label = format!("Locked by: {}", self.ortho_user_name(n)?);
        w.user_num_locked = n;
        Ok(Some("Another user just took control.  If you had made any changes, they were saved.".into()))
    }

    /// Whether the window's controls are usable (24.3 locks them when the chart is read only or another user has it).
    pub fn ortho_unlocked(w: &OrthoChartWin) -> bool {
        !w.read_only && w.locked_by_me
    }

    /// gridPat: PatFieldL.AddPatFieldsToGrid at the ortho chart location.
    pub fn ortho_pat_fields(&mut self, pat_num: i64) -> Result<Grid> {
        let mut g = Grid::default();
        g.columns.push(crate::grid::GridColumn { heading: "Field".into(), width: 150.0 });
        g.columns.push(crate::grid::GridColumn { heading: "Value".into(), width: 200.0 });
        let defs = self.db.select::<PatFieldDef>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let fields = self.db.select::<PatField>("WHERE PatNum = ?", (pat_num,))?;
        let links = self.db.select::<FieldDefLink>("WHERE FieldDefType = ? AND FieldLocation = ?", (FieldDefTypes::Patient.0, FieldLocations::OrthoChart.0))?;
        for def in &defs {
            if links.iter().any(|l| l.field_def_num == def.pat_field_def_num) || def.field_type == PatFieldType::InCaseOfEmergency {
                continue;
            }
            let text = match fields.iter().find(|f| f.field_name == def.field_name) {
                None => String::new(),
                Some(_) if def.field_type == PatFieldType::Checkbox => "X".into(),
                Some(f) if def.field_type == PatFieldType::Currency => crate::format::currency(f.field_value.trim().parse().unwrap_or(0.0)),
                Some(f) => f.field_value.clone(),
            };
            let r = g.add(cells(vec![def.field_name.clone(), text]));
            r.tag = "PatFieldDef".into();
            r.key = def.pat_field_def_num;
        }
        if self.db.pref("DisplayRenamedPatFields")?.as_deref() == Some("1") {
            for f in fields.iter().filter(|f| !defs.iter().any(|d| d.field_name == f.field_name)) {
                let r = g.add(cells(vec![f.field_name.clone(), f.field_value.clone()]));
                r.text_color = Some(crate::grid::colors::DARK_SLATE_GRAY);
                r.tag = "PatField".into();
                r.key = f.pat_field_num;
            }
        }
        Ok(g)
    }

    /// butAudit_Click and FormAuditOrtho: the dates (grid rows first, then those of the log entries), each with its
    /// OrthoChartEditFull entries, and the patient field entries shown after them.
    pub fn ortho_audit(&mut self, w: &OrthoChartWin, v: &OView) -> Result<OrthoAudit> {
        let pats = self.merged_pats(w.pat.pat_num)?;
        let list: Vec<String> = pats.iter().map(|p| p.to_string()).collect();
        let ortho = self.db.select::<SecurityLog>(&format!("WHERE (PermType = {}) AND PatNum IN ({}) ORDER BY LogDateTime", EnumPermType::OrthoChartEditFull.0, list.join(",")), ())?;
        let tomorrow = today().succ_opt().unwrap().format("%Y-%m-%d").to_string();
        // SecurityLogs.Refresh(1/1/1, today, PatientFieldEdit, patient): through tomorrow midnight, newest first.
        let fields = self.db.select::<SecurityLog>(&format!("WHERE LogDateTime >= '0001-01-01' AND LogDateTime <= '{tomorrow}' AND DateTPrevious >= '0001-01-01' AND DateTPrevious <= '{tomorrow}' AND PatNum IN ({}) AND PermType = {} ORDER BY LogDateTime DESC", list.join(","), EnumPermType::PatientFieldEdit.0), ())?;
        // A SortedDictionary keyed by DateTime: the grid's service dates (a row with a time is its own entry), then the
        // dates read from the log entries (midnight).
        let mut dates: Vec<(NaiveDateTime, Vec<SecurityLog>)> = vec![];
        for &i in &v.row_of {
            let d = w.rows[i].row.date_time_service;
            if !dates.iter().any(|(k, _)| *k == d) {
                dates.push((d, vec![]));
            }
        }
        for l in ortho {
            let d = date_from_log(&l.log_text).and_time(chrono::NaiveTime::MIN);
            match dates.iter_mut().find(|(k, _)| *k == d) {
                Some((_, v)) => v.push(l),
                None => dates.push((d, vec![l])),
            }
        }
        dates.sort_by_key(|(k, _)| *k);
        let users = self.db.select::<Userod>("", ())?;
        Ok(OrthoAudit { dates, fields, users })
    }

    /// PatientLinks.GetPatNumsLinkedToRecursive (merges): the patient and everyone merged into it or from it.
    fn merged_pats(&mut self, pat_num: i64) -> Result<Vec<i64>> {
        let links = self.db.select::<PatientLink>("WHERE LinkType = ?", (PatientLinkType::Merge.0,))?;
        let mut out = vec![pat_num];
        let mut i = 0;
        while i < out.len() {
            let p = out[i];
            for l in &links {
                for q in [l.pat_num_from, l.pat_num_to] {
                    if (l.pat_num_from == p || l.pat_num_to == p) && !out.contains(&q) {
                        out.push(q);
                    }
                }
            }
            i += 1;
        }
        Ok(out)
    }

    /// Whether the chart toolbar shows the ortho chart button (OrthoShowInChart), and its caption (the first visible tab).
    /// The appointment menu's ortho chart item (ApptModuleShowOrthoChartItem): "Go To " and the first visible tab.
    pub fn appt_ortho_item(&mut self) -> Result<Option<String>> {
        if self.db.pref("ApptModuleShowOrthoChartItem")?.as_deref() != Some("1") {
            return Ok(None);
        }
        let first = self.db.select::<OrthoChartTab>("WHERE IsHidden = 0 ORDER BY ItemOrder LIMIT 1", ())?;
        Ok(first.into_iter().next().map(|t| format!("Go To {}", t.tab_name)))
    }

    pub fn ortho_chart_button(&mut self) -> Result<Option<(String, Vec<String>)>> {
        if self.db.pref("OrthoShowInChart")?.as_deref() != Some("1") {
            return Ok(None);
        }
        let tabs: Vec<String> = self.db.select::<OrthoChartTab>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().map(|t| t.tab_name).collect();
        let Some(first) = tabs.first().cloned() else { return Ok(None) };
        Ok(Some((first, tabs[1..].to_vec())))
    }
}

/// The audit trail window's data.
#[derive(Clone, Debug, Default)]
pub struct OrthoAudit {
    pub dates: Vec<(NaiveDateTime, Vec<SecurityLog>)>,
    pub fields: Vec<SecurityLog>,
    pub users: Vec<Userod>,
}

impl OrthoAudit {
    /// The date list (gridHist): date and entry count.
    pub fn date_grid(&self) -> Grid {
        let mut g = Grid::default();
        g.columns.push(crate::grid::GridColumn { heading: "Date".into(), width: 70.0 });
        g.columns.push(crate::grid::GridColumn { heading: "Entries".into(), width: 50.0 });
        for (d, l) in &self.dates {
            g.add(cells(vec![short_date_raw(d.date()), l.len().to_string()]));
        }
        g
    }

    /// The entries for the chosen dates (by LogDateTime), then the patient field entries.
    pub fn entries(&self, sel: &[usize]) -> Grid {
        let mut g = Grid::default();
        for (h, wd) in [("Date Time", 120.0), ("User", 70.0), ("Permission", 110.0), ("Log Text", 569.0)] {
            g.columns.push(crate::grid::GridColumn { heading: h.into(), width: wd });
        }
        let mut list: Vec<&SecurityLog> = sel.iter().filter_map(|&i| self.dates.get(i)).flat_map(|(_, l)| l.iter()).collect();
        list.sort_by_key(|l| l.log_date_time);
        let mut f: Vec<&SecurityLog> = self.fields.iter().collect();
        f.sort_by_key(|l| l.log_date_time);
        list.extend(f);
        for l in list {
            let user = self.users.iter().find(|u| u.user_num == l.user_num).map(|u| u.user_name.clone()).unwrap_or_else(|| "unknown".into());
            g.add(cells(vec![format!("{} {}", short_date_raw(l.log_date_time.date()), crate::format::short_time(l.log_date_time)), user, l.perm_type.name().to_string(), l.log_text.clone()]));
        }
        g
    }
}
