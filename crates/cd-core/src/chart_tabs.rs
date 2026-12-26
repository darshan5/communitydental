//! The Chart module's other tabs: Missing Teeth, Movements, Primary (ToothInitials), Planned Appts
//! (ChartModules.GetPlannedApt with FillPlanned and its buttons) and Show (the chart views and the date range).
use crate::{fail, Result, Session};
use cd_model::*;

/// What the Missing Teeth, Movements and Primary buttons say with no tooth selected.
pub const SELECT_TEETH: &str = "Please select teeth first.";

/// One row of ChartModules.GetPlannedApt.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedRow {
    pub apt_num: i64,
    pub minutes: String,
    pub note: String,
    pub proc_descript: String,
    pub item_order: i64,
    /// The linked appointment's status ("" with none), as the table keeps it.
    pub apt_status: String,
    pub sched_apt_num: i64,
    pub date_sched: String,
    pub color_text: i32,
    pub color_back: i32,
}

/// One row of gridPlanned as FillPlanned shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedGridRow {
    /// Index into the planned rows.
    pub index: usize,
    pub cells: [String; 5],
    pub color_text: i32,
    pub color_back: i32,
    pub apt_num: i64,
}

/// The Pin button's questions, asked in order (Cancel on any stops), and the appointments for the pinboard.
#[derive(Debug, PartialEq)]
pub struct PlannedPin {
    pub questions: Vec<String>,
    pub apt_nums: Vec<i64>,
}

fn white() -> i32 {
    0xFFFF_FFFFu32 as i32
}
fn black() -> i32 {
    0xFF00_0000u32 as i32
}

/// ValidDouble.IsValid for the Movements boxes (blank is fine).
fn movement_value(text: &str) -> std::result::Result<Option<f32>, ()> {
    let t = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let v: f64 = t.parse().map_err(|_| ())?;
    if !(-100000000.0..=100000000.0).contains(&v) {
        return Err(());
    }
    Ok(Some(v as f32))
}

impl Session {
    /// ToothInitials.ClearValue.
    pub fn tooth_initial_clear(&mut self, pat_num: i64, tooth: &str, t: ToothInitialType) -> Result<()> {
        self.db.execute("DELETE FROM toothinitial WHERE PatNum = ? AND ToothNum = ? AND InitialType = ?", (pat_num, tooth, t.0))?;
        Ok(())
    }

    /// ToothInitials.ClearAllValuesForType.
    pub fn tooth_initial_clear_all(&mut self, pat_num: i64, t: ToothInitialType) -> Result<()> {
        self.db.execute("DELETE FROM toothinitial WHERE PatNum = ? AND InitialType = ?", (pat_num, t.0))?;
        Ok(())
    }

    /// ToothInitials.SetValueQuick: no row for a movement of 0.
    pub fn tooth_initial_set_quick(&mut self, pat_num: i64, tooth: &str, t: ToothInitialType, movement: f32) -> Result<()> {
        if movement == 0.0 && (3..=8).contains(&t.0) {
            return Ok(());
        }
        self.db.insert(&mut ToothInitial { pat_num, tooth_num: tooth.to_string(), initial_type: t, movement, ..Default::default() })?;
        Ok(())
    }

    /// ToothInitials.SetValue: cleared, then set.
    pub fn tooth_initial_set(&mut self, pat_num: i64, tooth: &str, t: ToothInitialType, movement: f32) -> Result<()> {
        self.tooth_initial_clear(pat_num, tooth, t)?;
        self.tooth_initial_set_quick(pat_num, tooth, t, movement)
    }

    /// The patient's tooth initials as the module loads them (by key).
    pub fn tooth_initials(&mut self, pat_num: i64) -> Result<Vec<ToothInitial>> {
        Ok(self.db.select::<ToothInitial>("WHERE PatNum = ? ORDER BY ToothInitialNum", (pat_num,))?)
    }

    /// ToothInitials.AddMovement, against the list loaded before the button's loop.
    fn tooth_initial_add_movement(&mut self, list: &[ToothInitial], pat_num: i64, tooth: &str, t: ToothInitialType, amt: f32) -> Result<()> {
        if amt == 0.0 {
            return Ok(());
        }
        let Some(old) = list.iter().find(|x| x.tooth_num == tooth && x.initial_type == t).cloned() else {
            self.db.insert(&mut ToothInitial { pat_num, tooth_num: tooth.to_string(), initial_type: t, movement: amt, ..Default::default() })?;
            return Ok(());
        };
        let mut n = old.clone();
        n.movement += amt;
        if n.movement == 0.0 {
            return self.tooth_initial_clear(pat_num, tooth, t);
        }
        self.db.update(&n, &old)?;
        Ok(())
    }

    /// The Missing Teeth tab's Missing, Not Missing and Hidden buttons, and the Primary tab's Primary button.
    pub fn chart_teeth_button(&mut self, pat_num: i64, teeth: &[String], button: &str) -> Result<()> {
        if teeth.is_empty() {
            return fail(SELECT_TEETH);
        }
        for t in teeth {
            match button {
                "Missing" => self.tooth_initial_set(pat_num, t, ToothInitialType::Missing, 0.0)?,
                "Not Missing" => self.tooth_initial_clear(pat_num, t, ToothInitialType::Missing)?,
                "Hidden" => self.tooth_initial_set(pat_num, t, ToothInitialType::Hidden, 0.0)?,
                "Primary" => self.tooth_initial_set(pat_num, t, ToothInitialType::Primary, 0.0)?,
                // butPerm: a primary tooth clears its permanent tooth's row.
                "Perm" => {
                    let id = if crate::tooth_chart::is_primary(t) { crate::tooth_chart::pri_to_perm(t) } else { t.clone() };
                    self.tooth_initial_clear(pat_num, &id, ToothInitialType::Primary)?
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Edentulous, All Primary, All Perm and Mixed Dent.
    pub fn chart_all_teeth_button(&mut self, pat_num: i64, button: &str) -> Result<()> {
        match button {
            "Edentulous" => {
                self.tooth_initial_clear_all(pat_num, ToothInitialType::Missing)?;
                for i in 1..=32 {
                    self.tooth_initial_set_quick(pat_num, &i.to_string(), ToothInitialType::Missing, 0.0)?;
                }
            }
            "All Perm" => self.tooth_initial_clear_all(pat_num, ToothInitialType::Primary)?,
            "All Primary" => {
                self.tooth_initial_clear_all(pat_num, ToothInitialType::Primary)?;
                for i in 1..=32 {
                    self.tooth_initial_set_quick(pat_num, &i.to_string(), ToothInitialType::Primary, 0.0)?;
                }
            }
            "Mixed Dent" => {
                self.tooth_initial_clear_all(pat_num, ToothInitialType::Primary)?;
                for t in ["1", "2", "4", "5", "6", "11", "12", "13", "15", "16", "17", "18", "20", "21", "22", "27", "28", "29", "31", "32"] {
                    self.tooth_initial_set_quick(pat_num, t, ToothInitialType::Primary, 0.0)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// ToothInitials.GetHiddenTeeth: the hidden teeth, in the list's order (valid tooth numbers, no supernumeraries).
    pub fn chart_hidden_teeth(&mut self, pat_num: i64) -> Result<Vec<String>> {
        // ToothInitials.GetPatientData sends no ORDER BY: the server's order, as 24.3 gets it.
        let list: Vec<ToothInitial> = self.db.query_text(&format!("SELECT * FROM toothinitial WHERE PatNum = {pat_num}"))?;
        Ok(list
            .into_iter()
            .filter(|t| t.initial_type == ToothInitialType::Hidden && is_valid_db(&t.tooth_num) && !is_super_num(&t.tooth_num))
            .map(|t| t.tooth_num)
            .collect())
    }

    /// Unhide, with the tooth picked from the hidden list.
    pub fn chart_unhide(&mut self, pat_num: i64, tooth: Option<&str>) -> Result<()> {
        let Some(t) = tooth else { return fail("Please select an item from the list first.") };
        self.tooth_initial_clear(pat_num, t, ToothInitialType::Hidden)
    }

    /// The Movements tab's Apply: shift M/O/B, rotate and tip M/B, each when its box isn't blank.
    pub fn chart_apply_movements(&mut self, pat_num: i64, teeth: &[String], boxes: &[String; 6]) -> Result<()> {
        let mut vals = [None; 6];
        for (i, b) in boxes.iter().enumerate() {
            match movement_value(b) {
                Ok(v) => vals[i] = v,
                Err(()) => return fail("Please fix errors first."),
            }
        }
        let types = [ToothInitialType::ShiftM, ToothInitialType::ShiftO, ToothInitialType::ShiftB, ToothInitialType::Rotate, ToothInitialType::TipM, ToothInitialType::TipB];
        for t in teeth {
            for (i, ty) in types.iter().enumerate() {
                if let Some(v) = vals[i] {
                    self.tooth_initial_set(pat_num, t, *ty, v)?;
                }
            }
        }
        Ok(())
    }

    /// Clear Selected Teeth (no tooth: nothing) and Clear All (after its question).
    pub fn chart_clear_movements(&mut self, pat_num: i64, teeth: Option<&[String]>) -> Result<()> {
        let types = [ToothInitialType::Rotate, ToothInitialType::ShiftB, ToothInitialType::ShiftM, ToothInitialType::ShiftO, ToothInitialType::TipB, ToothInitialType::TipM];
        match teeth {
            None => {
                for t in types {
                    self.tooth_initial_clear_all(pat_num, t)?;
                }
            }
            Some(teeth) => {
                for tooth in teeth {
                    for t in types {
                        self.tooth_initial_clear(pat_num, tooth, t)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The Movements tab's arrow buttons: 2 for shifts, 20 for rotation, 10 for tipping, plus or minus.
    pub fn chart_nudge_movement(&mut self, pat_num: i64, teeth: &[String], t: ToothInitialType, amt: f32) -> Result<()> {
        if teeth.is_empty() {
            return fail(SELECT_TEETH);
        }
        let list = self.tooth_initials(pat_num)?;
        for tooth in teeth {
            self.tooth_initial_add_movement(&list, pat_num, tooth, t, amt)?;
        }
        Ok(())
    }

    /// ChartModules.GetPlannedApt, with its ItemOrderPlanned repair.
    pub fn chart_planned(&mut self, pat_num: i64) -> Result<Vec<PlannedRow>> {
        let raw = self.db.rows_text(&format!(
            "SELECT appointment.AptNum,ItemOrderPlanned,COUNT(DISTINCT procedurelog.ProcNum) someAreComplete FROM appointment \
             LEFT JOIN procedurelog ON procedurelog.PlannedAptNum=appointment.AptNum AND procedurelog.ProcStatus=2 AND procedurelog.PatNum = appointment.PatNum \
             WHERE appointment.AptStatus=6 AND appointment.PatNum={pat_num} GROUP BY appointment.AptNum ORDER BY ItemOrderPlanned"
        ))?;
        let linked = self.db.select::<Appointment>("WHERE PatNum = ? AND NextAptNum != 0 ORDER BY AptStatus", (pat_num,))?;
        let colors = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ProgNoteColors.0,))?;
        let color = |i: usize| colors.get(i).map_or(0, |d| d.item_color);
        let planned_nums: Vec<i64> = self.db.rows_text(&format!("SELECT AptNum FROM appointment WHERE PatNum={pat_num} AND AptStatus=6"))?.iter().map(|r| r[0].as_i64()).collect();
        // Procedures.GetProcsMultApts (deleted procedures included).
        let procs: Vec<Procedure> = if planned_nums.is_empty() {
            vec![]
        } else {
            let w = planned_nums.iter().map(|n| format!(" (AptNum={n} OR PlannedAptNum={n})")).collect::<Vec<_>>().join(" OR");
            self.db.query(&format!("SELECT * FROM procedurelog WHERE{w}"), ())?
        };
        let today = self.today();
        let mut out = vec![];
        let mut item_order = 1i64;
        for r in &raw {
            let apt_num = r[0].as_i64();
            // rawApt: the patient's appointments (planned ones always there).
            let Some(apt) = self.db.select_one::<Appointment>(apt_num)? else { continue };
            if r[1].as_i64() != item_order {
                self.db.execute("UPDATE appointment SET ItemOrderPlanned = ? WHERE AptNum = ?", (item_order, apt_num))?;
            }
            let link = linked.iter().find(|x| x.next_apt_num == apt_num);
            let date_sched = link.map(|l| l.apt_date_time);
            let mine: Vec<&Procedure> = procs.iter().filter(|p| p.planned_apt_num == apt_num || p.apt_num == apt_num).collect();
            let done = mine.iter().any(|p| p.proc_status == ProcStat::C);
            let not_done = mine.iter().any(|p| p.proc_status != ProcStat::C);
            // GetProcDescriptPlanned.
            let d = apt.proc_descript.clone();
            let ds = date_sched.map(|d| d.date());
            let proc_descript = if link.is_some_and(|l| l.apt_status == ApptStatus::Complete) || (done && !not_done) {
                format!("(Completed) {d}")
            } else if ds.unwrap_or(chrono::NaiveDate::MIN) == today {
                format!("(Today's) {d}")
            } else if done && not_done {
                format!("(Some Procs Complete) {d}")
            } else {
                d
            };
            // The colors: aptStatus is never set in 24.3's loop, so only the date decides.
            let (back, text) = match ds {
                Some(dd) if chrono::Datelike::year(&dd) > 1 && dd < today => (color(11), color(10)),
                Some(dd) if dd == today => (color(9), color(8)),
                Some(dd) if dd > today => (color(13), color(12)),
                _ => (white(), black()),
            };
            out.push(PlannedRow {
                apt_num,
                minutes: (apt.pattern.chars().count() * 5).to_string(),
                note: apt.note.clone(),
                proc_descript,
                item_order,
                apt_status: link.map_or(String::new(), |l| l.apt_status.0.to_string()),
                sched_apt_num: link.map_or(0, |l| l.apt_num),
                date_sched: date_sched.map_or(String::new(), |d| crate::format::short_date(d.date())),
                color_text: text,
                color_back: back,
            });
            item_order += 1;
        }
        Ok(out)
    }

    /// FillPlanned: the rows shown (completed ones only with Show Completed), from the patient's procedures.
    pub fn chart_planned_grid(&mut self, pat_num: i64, rows: &[PlannedRow], show_completed: bool) -> Result<Vec<PlannedGridRow>> {
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != ? ORDER BY ProcDate", (pat_num, ProcStat::D.0))?;
        let mut out = vec![];
        for (i, r) in rows.iter().enumerate() {
            let mine: Vec<&Procedure> = procs.iter().filter(|p| p.planned_apt_num == r.apt_num || p.apt_num == r.apt_num).collect();
            let (mut done, mut not_done) = (false, false);
            if !procs.is_empty() {
                done = mine.iter().any(|p| p.proc_status == ProcStat::C);
                not_done = mine.iter().any(|p| p.proc_status != ProcStat::C);
            }
            if r.apt_status == "2" && !show_completed {
                continue;
            }
            if done && !not_done && !show_completed {
                continue;
            }
            let status: i64 = r.apt_status.parse().unwrap_or(0);
            let sched = match status {
                3 => "Unsched".to_string(),
                5 => "Broken".to_string(),
                _ => r.date_sched.clone(),
            };
            out.push(PlannedGridRow {
                index: i,
                cells: [(out.len() + 1).to_string(), r.minutes.clone(), r.proc_descript.clone(), r.note.clone(), sched],
                color_text: r.color_text,
                color_back: r.color_back,
                apt_num: r.apt_num,
            });
        }
        Ok(out)
    }

    /// Up and Down (moveItemOrderHelper, then saveChangesToDBHelper): the selected row takes the order of the row
    /// above or below it on the grid, the rows between move by one, and each planned appointment is updated.
    /// The grid index to select afterwards.
    pub fn chart_planned_move(&mut self, pat_num: i64, rows: &[PlannedRow], grid: &[PlannedGridRow], selected: &[usize], up: bool) -> Result<Option<usize>> {
        if selected.is_empty() {
            return fail("Please select an item first.");
        }
        if selected.len() > 1 {
            return fail("Please only select one item first.");
        }
        let idx = selected[0];
        if (up && idx == 0) || (!up && idx + 1 >= grid.len()) {
            return Ok(None);
        }
        let sel = &rows[grid[idx].index];
        let other = &rows[grid[if up { idx - 1 } else { idx + 1 }].index];
        let (old_order, new_order) = (sel.item_order, other.item_order);
        let mut orders: Vec<(i64, i64)> = rows.iter().map(|r| (r.apt_num, r.item_order)).collect();
        if old_order > new_order {
            for o in orders.iter_mut() {
                if o.0 == sel.apt_num {
                    o.1 = new_order;
                } else if o.1 >= new_order && o.1 < old_order {
                    o.1 += 1;
                }
            }
        } else {
            for o in orders.iter_mut().rev() {
                if o.0 == sel.apt_num {
                    o.1 = new_order;
                } else if o.1 <= new_order && o.1 > old_order {
                    o.1 -= 1;
                }
            }
        }
        // saveChangesToDBHelper: Appointments.Update for each planned appointment still in the database.
        let in_db: Vec<i64> = self.db.select::<Appointment>("WHERE PatNum = ? AND AptStatus = ?", (pat_num, ApptStatus::Planned.0))?.iter().map(|a| a.apt_num).collect();
        for (apt, order) in orders {
            if !in_db.contains(&apt) {
                continue;
            }
            let Some(old) = self.db.select_one::<Appointment>(apt)? else { continue };
            let mut n = old.clone();
            n.item_order_planned = order as i32;
            self.automation_appt_update(&n, &old)?;
        }
        Ok(Some(if up { idx - 1 } else { idx + 1 }))
    }

    /// Delete (butClear) after its question: Appointments.Delete with its signal, for each one selected.
    pub fn chart_planned_delete(&mut self, apt_nums: &[i64]) -> Result<()> {
        for n in apt_nums {
            let Some(a) = self.db.select_one::<Appointment>(*n)? else { continue };
            self.remove_appt(&a)?;
            self.set_invalid_appt(&a, &a)?;
        }
        Ok(())
    }

    /// Pin: the checks, the questions for scheduled or completed appointments, and what goes to the pinboard.
    pub fn chart_planned_pin(&mut self, pat: &Patient, rows: &[PlannedRow], grid: &[PlannedGridRow], selected: &[usize]) -> Result<PlannedPin> {
        self.require(EnumPermType::AppointmentMove)?;
        if selected.is_empty() {
            return fail("Please select an item first");
        }
        if matches!(pat.pat_status, PatientStatus::Archived | PatientStatus::Deceased) {
            let s = if pat.pat_status == PatientStatus::Archived { "archived" } else { "deceased" };
            return fail(format!("Appointments cannot be scheduled for {s} patients."));
        }
        let mut pin = PlannedPin { questions: vec![], apt_nums: vec![] };
        for i in selected {
            let r = &rows[grid[*i].index];
            // Procedures.GetProcsForSingle(aptNum, true): the planned appointment's procedures.
            let done = self.db.select::<Procedure>("WHERE PlannedAptNum = ? AND ProcStatus = ?", (r.apt_num, ProcStat::C.0))?;
            if !done.is_empty() {
                return fail("Not allowed to send a planned appointment to the pinboard if completed procedures are attached. Edit the planned appointment first.");
            }
            match r.apt_status.parse::<i64>().unwrap_or(0) {
                2 => {
                    pin.questions.push("You are about to move an already completed appointment.  Continue?".into());
                    pin.apt_nums.push(r.sched_apt_num);
                }
                1 => {
                    pin.questions.push("You are about to move an appointment already on the schedule.  Continue?".into());
                    pin.apt_nums.push(r.sched_apt_num);
                }
                3 | 5 => pin.apt_nums.push(r.sched_apt_num),
                _ => pin.apt_nums.push(r.apt_num),
            }
        }
        Ok(pin)
    }

    /// The Done box (checkDone_Click): checked deletes every planned appointment (asked first when there are any),
    /// and sets PlannedIsDone; unchecked clears it.
    pub fn chart_planned_done(&mut self, pat_num: i64, done: bool) -> Result<()> {
        let Some(old) = self.db.select_one::<Patient>(pat_num)? else { return Ok(()) };
        if done {
            let all: Vec<i64> = self.chart_planned(pat_num)?.iter().map(|r| r.apt_num).collect();
            self.chart_planned_delete(&all)?;
        }
        let mut n = old.clone();
        n.planned_is_done = done;
        self.db.update(&n, &old)?;
        Ok(())
    }

    /// ChartViews.GetDeepCopy with SyncChartViewItemOrders: the views by ItemOrder, renumbered when needed.
    pub fn chart_views(&mut self) -> Result<Vec<ChartView>> {
        let mut views = self.db.select::<ChartView>("ORDER BY ItemOrder", ())?;
        let mut changed = false;
        for (i, v) in views.iter_mut().enumerate() {
            if v.item_order == i as i32 {
                continue;
            }
            let old = v.clone();
            v.item_order = i as i32;
            changed |= self.db.update(&*v, &old)?;
        }
        if changed {
            crate::setup_misc::signal(self, InvalidType::DisplayFields)?;
        }
        Ok(views)
    }

    /// Up and Down on the chart views (SwapChartViews): the two swap places and are both updated.
    pub fn chart_view_swap(&mut self, views: &mut [ChartView], new_idx: i64, old_idx: usize) -> Result<bool> {
        self.require(EnumPermType::ChartViewsEdit)?;
        if new_idx < 0 || new_idx as usize >= views.len() {
            return Ok(false);
        }
        let n = new_idx as usize;
        views.swap(n, old_idx);
        for i in [n, old_idx] {
            let Some(old) = self.db.select_one::<ChartView>(views[i].chart_view_num)? else { continue };
            views[i].item_order = i as i32;
            self.db.update(&views[i], &old)?;
        }
        Ok(true)
    }

    /// FormChartView's Save: the view (new ones last) and its columns (DisplayFields.SaveListForChartView).
    pub fn chart_view_save(&mut self, view: &mut ChartView, is_new: bool, fields: &[DisplayField]) -> Result<()> {
        if view.description.trim().is_empty() {
            return fail("View description cannot be blank.");
        }
        if is_new {
            self.db.insert(view)?;
        } else if let Some(old) = self.db.select_one::<ChartView>(view.chart_view_num)? {
            self.db.update(&*view, &old)?;
        }
        self.db.execute("DELETE FROM displayfield WHERE ChartViewNum = ?", (view.chart_view_num,))?;
        for (i, f) in fields.iter().enumerate() {
            let mut f = DisplayField { display_field_num: 0, item_order: i as i32, chart_view_num: view.chart_view_num, ..f.clone() };
            self.db.insert(&mut f)?;
        }
        crate::setup_misc::signal(self, InvalidType::DisplayFields)?;
        Ok(())
    }

    /// FormChartView's Delete after its question.
    pub fn chart_view_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM chartview WHERE ChartViewNum = ?", (num,))?;
        self.db.execute("DELETE FROM displayfield WHERE ChartViewNum = ?", (num,))?;
        Ok(())
    }

    /// DisplayFields.GetForChartView: the view's columns, or the defaults.
    pub fn chart_view_fields(&mut self, num: i64) -> Result<Vec<DisplayField>> {
        let f = self.db.select::<DisplayField>("WHERE ChartViewNum = ? AND Category = 0 ORDER BY ItemOrder", (num,))?;
        if !f.is_empty() {
            return Ok(f);
        }
        let ctx = self.display_fields_ctx()?;
        Ok(crate::setup_display::default_list(DisplayFieldCategory::None, &ctx))
    }

    /// DisplayFields.GetAllAvailableList(None), less the ones showing.
    pub fn chart_view_available(&mut self, showing: &[DisplayField]) -> Result<Vec<DisplayField>> {
        let ctx = self.display_fields_ctx()?;
        Ok(crate::setup_display::available_list(DisplayFieldCategory::None, &ctx).into_iter().filter(|a| !showing.iter().any(|s| s.internal_name == a.internal_name)).collect())
    }

    /// The progress notes' columns for a view.
    pub fn prog_columns_for(&mut self, view: Option<i64>) -> Result<Vec<crate::prog_notes::ProgColumn>> {
        let Some(v) = view else { return self.prog_columns() };
        let fields = self.chart_view_fields(v)?;
        Ok(fields
            .into_iter()
            .map(|f| crate::prog_notes::ProgColumn { title: if f.description.is_empty() { f.internal_name.clone() } else { f.description.clone() }, internal: f.internal_name, width: f.column_width as f32 })
            .collect())
    }
}

/// The Show checkboxes a chart view sets (FillProgNotes when the view isn't changed), with SetDateRange.
pub fn show_for_view(v: &ChartView, today: chrono::NaiveDate) -> crate::prog_notes::ProgShow {
    use chrono::Datelike;
    let o = |f: ChartViewObjs| v.object_types.0 & f.0 == f.0;
    let p = |f: ChartViewProcStat| v.proc_statuses.0 & f.0 == f.0;
    let (date_start, date_end) = match v.dates_showing.0 {
        1 => (Some(today), Some(today)),
        2 => (Some(today - chrono::TimeDelta::days(1)), Some(today - chrono::TimeDelta::days(1))),
        3 => (chrono::NaiveDate::from_ymd_opt(today.year(), 1, 1), chrono::NaiveDate::from_ymd_opt(today.year(), 12, 31)),
        4 => (chrono::NaiveDate::from_ymd_opt(today.year() - 1, 1, 1), chrono::NaiveDate::from_ymd_opt(today.year() - 1, 12, 31)),
        _ => (None, None),
    };
    crate::prog_notes::ProgShow {
        tp: p(ChartViewProcStat::TP),
        completed: p(ChartViewProcStat::C),
        existing: p(ChartViewProcStat::EC),
        referred: p(ChartViewProcStat::R),
        conditions: p(ChartViewProcStat::Cn),
        appointments: o(ChartViewObjs::Appointments),
        commlog: o(ChartViewObjs::CommLog),
        commlog_auto: true,
        family: o(ChartViewObjs::CommLogFamily),
        lab_cases: o(ChartViewObjs::LabCases),
        notes: v.show_proc_notes,
        rx: o(ChartViewObjs::Rx),
        tasks: o(ChartViewObjs::Tasks),
        email: o(ChartViewObjs::Email),
        sheets: o(ChartViewObjs::Sheets),
        date_start,
        date_end,
    }
}

/// butChartViewAdd: a new view from the Show checkboxes (TP charting on).
pub fn view_from_show(s: &crate::prog_notes::ProgShow, teeth_only: bool, audit: bool) -> ChartView {
    let mut objs = 0;
    for (on, f) in [(s.appointments, 1), (s.commlog, 2), (s.family, 4), (s.tasks, 8), (s.email, 16), (s.lab_cases, 32), (s.rx, 64), (s.sheets, 128)] {
        if on {
            objs += f;
        }
    }
    let mut stat = 0;
    for (on, f) in [(s.tp, 1), (s.completed, 2), (s.existing, 4), (s.referred, 16), (s.conditions, 64)] {
        if on {
            stat += f;
        }
    }
    ChartView {
        item_order: i32::MAX,
        object_types: ChartViewObjs(objs),
        proc_statuses: ChartViewProcStat(stat),
        is_tp_charting: true,
        selected_teeth_only: teeth_only,
        show_proc_notes: s.notes,
        is_audit: audit,
        ..Default::default()
    }
}

/// FillDateRange: the date range box's text.
pub fn date_range_text(start: Option<chrono::NaiveDate>, end: Option<chrono::NaiveDate>) -> String {
    use chrono::Datelike;
    let mut t = String::new();
    if let Some(s) = start.filter(|d| d.year() > 1880) {
        t += &crate::format::short_date(s);
    }
    if let Some(e) = end.filter(|d| d.year() > 1880) {
        if start != end {
            if !t.is_empty() {
                t += "-";
            }
            t += &crate::format::short_date(e);
        }
    }
    if t.is_empty() {
        "All Dates".into()
    } else {
        t
    }
}

/// Tooth.IsValidDB: 1-32, A-T, and the supernumeraries 51-82 and AS-TS.
fn is_valid_db(t: &str) -> bool {
    if let Ok(n) = t.parse::<i32>() {
        return (1..=32).contains(&n) || (51..=82).contains(&n);
    }
    let b = t.as_bytes();
    match b.len() {
        1 => (b'A'..=b'T').contains(&b[0]),
        2 => (b'A'..=b'T').contains(&b[0]) && b[1] == b'S',
        _ => false,
    }
}

/// Tooth.IsSuperNum.
fn is_super_num(t: &str) -> bool {
    if let Ok(n) = t.parse::<i32>() {
        return (51..=82).contains(&n);
    }
    t.len() == 2 && t.ends_with('S')
}

impl Session {
    /// The progress notes printed (pd2_PrintPage, or pd2_PrintPageDay for the hospital day report): the heading, the
    /// grid's columns and the rows shown (each note under its row), and the signature line unless hospitals are hidden.
    pub fn prog_notes_print_doc(
        &mut self,
        pat: &Patient,
        columns: &[crate::prog_notes::ProgColumn],
        rows: &[crate::prog_notes::ProgRow],
        show: &crate::prog_notes::ProgShow,
        day: bool,
    ) -> Result<crate::sheets_print::Doc> {
        use crate::grid_print::{ColAlign, GridPrint};
        let today = crate::format::short_date(self.db.now()?.date());
        let title_h = crate::grid_print::print_height("Arial", 13.0, true, 1);
        let sub = crate::grid_print::print_height("Arial", 10.0, true, 1);
        let mut g = GridPrint { center_x: Some(425), ..Default::default() };
        let name = crate::format::name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i);
        if !day {
            g.headings.push(("Chart Progress Notes".into(), 13.0, true));
            g.steps.push(title_h);
            g.right_texts.push((0, today));
            let mut n = name.clone();
            if !pat.chart_number.is_empty() {
                n += &format!(" - {}", pat.chart_number);
            }
            g.headings.push((n, 10.0, true));
            g.steps.push(30);
            g.right_texts.push((1, "Page 1 / 1".into()));
            g.gap = 0;
        } else {
            g.headings.push(("Chart Progress Notes".into(), 13.0, true));
            g.steps.push(title_h);
            let mut practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
            if crate::clinics::enabled(&mut self.db)? {
                for r in rows.iter().filter(|r| r.proc_num != 0) {
                    let c = self.db.select_one::<Procedure>(r.proc_num)?.map_or(0, |p| p.clinic_num);
                    if c != 0 {
                        practice = self.db.select_one::<Clinic>(c)?.map_or(practice.clone(), |c| c.description);
                        break;
                    }
                }
            }
            for t in [practice, name, format!("Birthdate: {}", crate::format::short_date_raw(pat.birthdate)), format!("Printed: {today}")] {
                g.headings.push((t, 10.0, true));
                g.steps.push(sub);
            }
            g.headings.push((format!("Ward: {}", pat.ward), 10.0, true));
            g.steps.push(20);
            g.gap = 0;
        }
        g.columns = columns.iter().map(|c| (c.title.clone(), c.width as i32, if c.internal == "Amount" { ColAlign::Right } else { ColAlign::Left })).collect();
        for r in rows {
            g.rows.push(columns.iter().map(|c| r.cell(&c.internal)).collect());
            let note = r.grid_note(show);
            if !note.is_empty() {
                let mut line = vec![String::new(); columns.len()];
                if let Some(i) = columns.iter().position(|c| c.internal == "Description").or(if columns.len() > 2 { Some(2) } else { None }) {
                    line[i] = note;
                }
                g.rows.push(line);
            }
        }
        if self.db.pref("EasyHideHospitals")?.as_deref() != Some("1") {
            g.total_line = Some(("Signature_________________________________________________________    Date_________________________".into(), 0));
        }
        Ok(g.doc())
    }
}

/// menuItemPrintDay's Show settings: completed procedures and their notes only, on the selected row's date.
pub fn day_print_show(date: chrono::NaiveDate) -> crate::prog_notes::ProgShow {
    crate::prog_notes::ProgShow {
        tp: false,
        completed: true,
        existing: false,
        referred: false,
        conditions: false,
        appointments: false,
        commlog: false,
        commlog_auto: true,
        family: true,
        lab_cases: false,
        notes: true,
        rx: false,
        tasks: false,
        email: false,
        sheets: false,
        date_start: Some(date),
        date_end: Some(date),
    }
}
