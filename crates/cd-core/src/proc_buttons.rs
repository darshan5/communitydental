//! The Chart module's procedure buttons and quick buttons (ControlChart.ProcButtonClicked in 24.3). A click charts its
//! codes, then its auto codes, for each selected tooth. A procedure that needs the Edit Procedure window pauses the
//! run until the window closes, as 24.3's loop does, so later procedures see what the earlier ones charted.
use crate::chart_entry::{arches_of, claim_surf, maxillary, quads_of, surf_to_db, AutoQuestion, EnterTx};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::NaiveDate;


/// 24.3 charts these from one procedure object, so _listProceduresCharted holds it once per insert, all with the last
/// procedure's number: the multi-visit groups see only that one.
fn same_object(r: &mut ButtonRun, before: usize) {
    if let Some(&last) = r.charted_procs.last() {
        for n in r.charted_procs.iter_mut().skip(before) {
            *n = last;
        }
    }
}

/// The panel: categories with their buttons, and the quick buttons.
#[derive(Clone, Debug, Default)]
pub struct ButtonPanel {
    pub categories: Vec<Def>,
    pub buttons: Vec<ProcButton>,
    pub quick: Vec<ProcButtonQuick>,
}

/// A click in progress.
#[derive(Clone, Debug)]
pub struct ButtonRun {
    pub tx: EnterTx,
    codes: Vec<i64>,
    autos: Vec<i64>,
    quick_surf: Option<String>,
    is_quick: bool,
    periapical_six: bool,
    phase: u8,
    i: usize,
    n: usize,
    quad_count: usize,
    date_tp: NaiveDate,
    pat_num: i64,
    /// Messages 24.3 shows along the way (hidden categories), for the end.
    pub messages: Vec<String>,
    /// The codes of the procedures charted (listProcCodes), for the ProcedureComplete automation at the end.
    charted: Vec<i64>,
    /// A multi-visit button, and the procedures it charted (_listProceduresCharted), for its groups at the end.
    multi: bool,
    pub charted_procs: Vec<i64>,
    /// How many of the run's No answers have opened Edit Procedure (ProcEditRequireAutoCodes).
    no_seen: usize,
}

/// What the run needs next.
#[derive(Clone, Debug)]
pub enum RunStep {
    /// Chart this one hidden and open Edit Procedure for it (`chart_pending`), then call `button_run_next` again.
    Window(Procedure),
    /// ProcEditRequireAutoCodes: the procedure just charted got a No to its auto code question; open it in Edit
    /// Procedure (OK keeps it, Cancel deletes it with `chart_auto_no_cancel`), then call `button_run_next` again.
    EditNo(i64),
    Done,
}

impl Session {
    pub fn proc_button_panel(&mut self) -> Result<ButtonPanel> {
        Ok(ButtonPanel {
            categories: self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ProcButtonCats.0,))?,
            buttons: self.db.select::<ProcButton>("ORDER BY ItemOrder", ())?,
            quick: self.db.select::<ProcButtonQuick>("ORDER BY YPos, ItemOrder", ())?,
        })
    }

    /// The start of ProcButtonClicked: the checks, the first visit date, and the run to step through.
    pub fn proc_button_start(&mut self, pat_num: i64, button: Option<i64>, quick: Option<i64>, tx: &EnterTx) -> Result<ButtonRun> {
        let date_tp = if tx.date.trim().is_empty() { self.today() } else { crate::format::parse_short_date(&tx.date).unwrap_or(self.today()) };
        if tx.status == ProcStat::C {
            if self.db.pref("AllowSettingProcsComplete")?.as_deref() != Some("1") {
                return fail("Set the procedure complete by setting the appointment complete. If you want to be able to set procedures complete, you must turn on that option in Setup | Preferences | Chart - Procedures.");
            }
            self.require_dated(EnumPermType::ProcComplCreate, date_tp, 0, -1.0)?;
        }
        let (codes, autos, quick_surf, is_quick, multi) = match (button, quick) {
            (_, Some(q)) => {
                let Some(qb) = self.db.select_one::<ProcButtonQuick>(q)? else { return fail("Quick button not found.") };
                let code = self.db.select::<ProcedureCode>("WHERE ProcCode = ?", (qb.code_value.clone(),))?.pop();
                let Some(code) = code else { return fail(format!("Procedure code does not exist in database : {}", qb.code_value)) };
                (vec![code.code_num], vec![], Some(qb.surf.clone()), true, false)
            }
            (Some(b), None) => {
                let Some(pb) = self.db.select_one::<ProcButton>(b)? else { return fail("Procedure button not found.") };
                let items = self.db.select::<ProcButtonItem>("WHERE ProcButtonNum = ? ORDER BY ItemOrder", (b,))?;
                let codes: Vec<i64> = items.iter().filter(|x| x.code_num > 0).map(|x| x.code_num).collect();
                let autos: Vec<i64> = items.iter().filter(|x| x.auto_code_num > 0).map(|x| x.auto_code_num).collect();
                for a in &autos {
                    let Some(ac) = self.db.select_one::<AutoCode>(*a)? else {
                        return fail(format!("The procedure button '{}' contains an invalid AutoCode.\r\nRun ProcButtonItemsDeleteWithInvalidAutoCode in the Database Maintenance Tool and try again.", pb.description));
                    };
                    if self.db.select::<AutoCodeItem>("WHERE AutoCodeNum = ?", (*a,))?.is_empty() {
                        return fail(format!("The following AutoCode has no associated Procedure Codes: \r\n{}\r\nAutoCode must be setup correctly before it can be used with a Quick Proc Button.", ac.description));
                    }
                }
                (codes, autos, None, false, pb.is_multi_visit)
            }
            _ => return fail("No button."),
        };
        // What the procedures would need that is not ported, before anything is written.
        let first = codes.first().copied().unwrap_or(0);
        let code = self.db.select_one::<ProcedureCode>(first)?.unwrap_or_default();
        self.refuse_chart_entry(pat_num, &code, tx)?;
        for c in codes.iter() {
            let pc = self.db.select_one::<ProcedureCode>(*c)?.unwrap_or_default();
            // An arch code without teeth takes CodeMapping's arch (a CDT code is refused before anything is written).
            if pc.treat_area == TreatmentArea::Arch && tx.teeth.is_empty() {
                Session::arch_surface_from_code(&pc)?;
            }
        }
        if !autos.is_empty() && tx.teeth.is_empty() {
            for a in &autos {
                let items = self.db.select::<AutoCodeItem>("WHERE AutoCodeNum = ?", (*a,))?;
                for it in items {
                    let pc = self.db.select_one::<ProcedureCode>(it.code_num)?.unwrap_or_default();
                    if pc.treat_area == TreatmentArea::Arch {
                        Session::arch_surface_from_code(&pc)?;
                    }
                }
            }
        }
        // SetDateFirstVisit when any code is not a broken-appointment code.
        let mut any = false;
        for c in &codes {
            let pc = self.db.select_one::<ProcedureCode>(*c)?.unwrap_or_default();
            if pc.proc_code != "D9986" && pc.proc_code != "D9987" {
                any = true;
            }
        }
        if any && tx.auto_answers.is_some() {
            let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
            if chrono::Datelike::year(&pat.date_first_visit) <= 1880 {
                let done = self.db.rows(
                    "SELECT COUNT(*) from procedurelog INNER JOIN procedurecode on procedurecode.CodeNum = procedurelog.CodeNum AND procedurecode.ProcCode NOT IN ('D9986','D9987') WHERE PatNum = ? AND ProcStatus = '2'",
                    (pat_num,),
                )?;
                if done.first().map_or(0, |r| r[0].as_i64()) == 0 {
                    self.db.execute("UPDATE patient SET DateFirstVisit = ? WHERE PatNum = ?", (self.today().format("%Y-%m-%d").to_string(), pat_num))?;
                }
            }
        }
        // Six periapicals: the mouth first, then teeth 8, 14, 19, 24 and 30, whatever was selected.
        let mut tx = tx.clone();
        let mut periapical_six = false;
        if codes.len() == 6 {
            let mut abbr = String::new();
            for c in &codes {
                abbr += &self.db.select_one::<ProcedureCode>(*c)?.unwrap_or_default().abbr_desc;
            }
            if abbr == "PAPA+PA+PA+PA+PA+" {
                periapical_six = true;
                tx.teeth.clear();
            }
        }
        Ok(ButtonRun { tx, codes, autos, quick_surf, is_quick, periapical_six, phase: 0, i: 0, n: 0, quad_count: 0, date_tp, pat_num, messages: vec![], charted: vec![], multi, charted_procs: vec![], no_seen: 0 })
    }

    /// The multi-visit groups at the end of a multi-visit button (ProcMultiVisits.CreateGroup): the procedures charted
    /// that still exist (not deleted); one group when the button has auto codes, else one per selected tooth (teeth
    /// outside a range; with none selected, per tooth charted), and one for the procedures without a tooth.
    fn multi_visit_groups(&mut self, r: &mut ButtonRun) -> Result<()> {
        r.multi = false;
        let nums: Vec<i64> = r.charted_procs.iter().copied().filter(|n| *n != 0).collect();
        if nums.is_empty() {
            return Ok(());
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let procs: Vec<Procedure> = self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({list})"), ())?.into_iter().filter(|p| p.proc_status != ProcStat::D).collect();
        if !r.autos.is_empty() {
            return self.create_multi_visit_group(&procs);
        }
        for t in r.tx.teeth.clone() {
            let group: Vec<Procedure> = procs.iter().filter(|p| p.tooth_num == t && p.tooth_range.is_empty()).cloned().collect();
            self.create_multi_visit_group(&group)?;
        }
        if r.tx.teeth.is_empty() {
            let with_teeth: Vec<&Procedure> = procs.iter().filter(|p| !p.tooth_num.is_empty() && p.tooth_range.is_empty()).collect();
            let mut distinct: Vec<String> = vec![];
            for p in &with_teeth {
                if !distinct.contains(&p.tooth_num) {
                    distinct.push(p.tooth_num.clone());
                }
            }
            for t in distinct {
                let group: Vec<Procedure> = with_teeth.iter().filter(|p| p.tooth_num == t).map(|p| (*p).clone()).collect();
                self.create_multi_visit_group(&group)?;
            }
        }
        let ranged: Vec<Procedure> = procs.iter().filter(|p| p.tooth_num.is_empty()).cloned().collect();
        self.create_multi_visit_group(&ranged)
    }

    /// ProcMultiVisits.CreateGroup: rows for two or more procedures (the first row's number is the group's), in process
    /// when some are treatment planned and some complete; their unsent claims become In Process; the signal.
    pub(crate) fn create_multi_visit_group(&mut self, procs: &[Procedure]) -> Result<()> {
        if procs.len() < 2 {
            return Ok(());
        }
        let in_process = procs.iter().any(|p| matches!(p.proc_status, ProcStat::TP | ProcStat::TPi)) && procs.iter().any(|p| p.proc_status == ProcStat::C);
        let mut group = 0;
        for (i, p) in procs.iter().enumerate() {
            let mut m = ProcMultiVisit { proc_num: p.proc_num, proc_status: p.proc_status, pat_num: p.pat_num, is_in_process: in_process, group_proc_multi_visit_num: group, ..Default::default() };
            self.db.insert(&mut m)?;
            if i == 0 {
                group = m.proc_multi_visit_num;
                let old = m.clone();
                m.group_proc_multi_visit_num = group;
                self.db.update(&m, &old)?;
            }
            let claims: Vec<i64> = self.db.select::<ClaimProc>("WHERE ProcNum = ?", (p.proc_num,))?.iter().map(|c| c.claim_num).filter(|n| *n != 0).collect();
            for cn in claims {
                if let Some(c) = self.db.select_one::<Claim>(cn)? {
                    if matches!(c.claim_status.as_str(), "U" | "W" | "H") {
                        let mut n = c.clone();
                        n.claim_status = "I".into();
                        self.db.update(&n, &c)?;
                    }
                }
            }
        }
        crate::setup_misc::signal(self, InvalidType::ProcMultiVisits)
    }

    /// A first pass of the button that writes nothing: the auto code questions of the procedures charted without the
    /// Edit Procedure window (those with the window ask when it opens, through `chart_pending_question`).
    pub fn proc_button_questions(&mut self, pat_num: i64, button: Option<i64>, quick: Option<i64>, tx: &EnterTx) -> Result<Vec<AutoQuestion>> {
        let dry = EnterTx { auto_answers: None, auto_asked: Default::default(), auto_used: Default::default(), auto_no: Default::default(), resume_quick: 0, resume_added: vec![], quick_seen: Default::default(), paused: Default::default(), ..tx.clone() };
        let mut r = self.proc_button_start(pat_num, button, quick, &dry)?;
        while let RunStep::Window(_) = self.button_run_next(&mut r)? {}
        self.auto_questions_checked(&r.tx)
    }

    /// The loop, up to the next procedure that needs the window, or the end.
    pub fn button_run_next(&mut self, r: &mut ButtonRun) -> Result<RunStep> {
        loop {
            // ShowFormAutoCodeLessIntrusive: a No with ProcEditRequireAutoCodes opens Edit Procedure before the next one.
            let nos = r.tx.auto_no.borrow().len();
            if nos > r.no_seen {
                let num = r.tx.auto_no.borrow()[r.no_seen];
                r.no_seen += 1;
                if self.db.pref("ProcEditRequireAutoCodes")?.as_deref() == Some("1") {
                    return Ok(RunStep::EditNo(num));
                }
                continue;
            }
            let list_len = if r.phase == 0 { r.codes.len() } else { r.autos.len() };
            if r.i >= list_len {
                if r.phase == 0 {
                    r.phase = 1;
                    r.i = 0;
                    r.n = 0;
                    continue;
                }
                // ProcButtonClicked's end: a multi-visit button's groups, then the ProcedureComplete automation.
                if r.phase == 1 && r.multi && r.tx.auto_answers.is_some() {
                    self.multi_visit_groups(r)?;
                }
                if r.tx.status == ProcStat::C && r.phase == 1 && r.tx.auto_answers.is_some() {
                    r.phase = 2;
                    let codes = self.automation_codes_of(&r.charted)?;
                    self.automation_trigger(cd_model::EnumAutomationTrigger::ProcedureComplete, Some(&codes), r.pat_num, 0, &crate::automation::TriggerObj::None)?;
                }
                return Ok(RunStep::Done);
            }
            let teeth = r.tx.teeth.clone();
            let loops = teeth.len().max(1);
            if r.n >= loops {
                r.i += 1;
                r.n = 0;
                continue;
            }
            let (i, n) = (r.i, r.n);
            r.n += 1;
            let step = if r.phase == 0 { self.code_iteration(r, i, n, &teeth)? } else { self.auto_iteration(r, i, n, &teeth)? };
            if let Some(p) = step {
                return Ok(RunStep::Window(p));
            }
        }
    }

    fn quick(&mut self, r: &mut ButtonRun, p: Procedure, additional: bool) -> Result<()> {
        let date_tp = r.date_tp;
        // The run's own entry, so the auto code questions and answers carry from one procedure to the next.
        let tx = std::mem::take(&mut r.tx);
        let code_num = p.code_num;
        let res = self.add_quick_as(r.pat_num, p, &tx, date_tp, additional);
        r.tx = tx;
        match res {
            Ok(nums) => {
                r.charted_procs.extend(nums);
                r.charted.push(code_num);
                Ok(())
            }
            Err(e) if e.0.starts_with("Cannot add procedure because it is in a hidden category") => {
                r.messages.push(e.0);
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// A window step, unless the code is in a hidden category (24.3 says so and goes on).
    fn window(&mut self, r: &mut ButtonRun, p: Procedure) -> Result<Option<Procedure>> {
        let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
        if self.db.select_one::<Def>(code.proc_cat)?.is_some_and(|d| d.is_hidden) {
            r.messages.push(format!("Cannot add procedure because it is in a hidden category: {}", code.proc_code));
            return Ok(None);
        }
        r.charted.push(p.code_num);
        Ok(Some(p))
    }

    /// One pass of the first loop (the button's codes).
    fn code_iteration(&mut self, r: &mut ButtonRun, i: usize, n: usize, teeth: &[String]) -> Result<Option<Procedure>> {
        let code = self.db.select_one::<ProcedureCode>(r.codes[i])?.unwrap_or_default();
        let mut p = Procedure { code_num: code.code_num, ..Default::default() };
        let mut area = code.treat_area;
        if r.periapical_six {
            p.tooth_num = ["", "8", "14", "19", "24", "30"][i].to_string();
            area = if i == 0 { TreatmentArea::Mouth } else { TreatmentArea::Tooth };
        }
        if matches!(area, TreatmentArea::None | TreatmentArea::Arch | TreatmentArea::Mouth | TreatmentArea::Quad | TreatmentArea::Sextant | TreatmentArea::ToothRange) && n > 0 {
            return Ok(None);
        }
        if code.area_also_tooth_range {
            if teeth.is_empty() {
                return self.window(r, p);
            }
            // AddArchProcsWithToothRange / AddQuadProcsWithToothRange.
            for (surf, range) in crate::chart_entry::area_tooth_ranges(area, teeth) {
                let mut c = p.clone();
                c.surf = surf;
                c.tooth_range = range;
                self.quick(r, c, false)?;
            }
            return Ok(None);
        }
        match area {
            TreatmentArea::Quad => {
                if teeth.is_empty() {
                    p.surf = ["UR", "UL", "LL", "LR"][r.quad_count % 4].to_string();
                    r.quad_count += 1;
                    if let Some(qs) = r.quick_surf.clone().filter(|s| !s.trim().is_empty()) {
                        p.surf = surf_to_db(&qs, &p.tooth_num);
                    }
                    self.quick(r, p, false)?;
                } else {
                    for q in quads_of(teeth) {
                        let mut c = p.clone();
                        c.surf = q;
                        self.quick(r, c, false)?;
                    }
                }
                Ok(None)
            }
            TreatmentArea::Surf => {
                let mut valid = true;
                if teeth.is_empty() {
                    valid = false;
                } else {
                    p.tooth_num = teeth[n].clone();
                }
                if r.tx.surf.is_empty() && !r.is_quick {
                    valid = false;
                } else if r.is_quick && r.quick_surf.as_deref() == Some("") {
                    valid = false;
                } else {
                    p.surf = surf_to_db(&r.tx.surf, &p.tooth_num);
                    if let Some(qs) = r.quick_surf.clone().filter(|s| !s.trim().is_empty()) {
                        p.surf = surf_to_db(&qs, &p.tooth_num);
                        if p.surf.trim().is_empty() {
                            valid = false;
                        }
                    }
                }
                if valid {
                    self.quick(r, p, false)?;
                    Ok(None)
                } else {
                    self.window(r, p)
                }
            }
            TreatmentArea::Tooth => {
                if r.periapical_six {
                    self.quick(r, p, false)?;
                    Ok(None)
                } else if teeth.is_empty() {
                    self.window(r, p)
                } else {
                    p.tooth_num = teeth[n].clone();
                    self.quick(r, p, false)?;
                    Ok(None)
                }
            }
            TreatmentArea::ToothRange => {
                if teeth.is_empty() {
                    self.window(r, p)
                } else {
                    p.tooth_range = teeth.join(",");
                    self.quick(r, p, false)?;
                    Ok(None)
                }
            }
            TreatmentArea::Arch => {
                if teeth.is_empty() {
                    let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                    p.surf = Session::arch_surface_from_code(&code)?;
                    return self.window(r, p);
                }
                for a in arches_of(teeth) {
                    let mut c = p.clone();
                    c.surf = a;
                    self.quick(r, c, false)?;
                }
                Ok(None)
            }
            TreatmentArea::Sextant => self.window(r, p),
            _ => {
                self.quick(r, p, false)?;
                Ok(None)
            }
        }
    }

    /// One pass of the second loop (the button's auto codes).
    fn auto_iteration(&mut self, r: &mut ButtonRun, i: usize, n: usize, teeth: &[String]) -> Result<Option<Procedure>> {
        let tooth = if teeth.is_empty() { String::new() } else { teeth[n].clone() };
        let surf = claim_surf(&r.tx.surf, &tooth);
        let additional = n > 0;
        let will_be_missing = self.will_be_missing(&tooth, r.pat_num)?;
        let auto = r.autos[i];
        let code_num = self.auto_code_num_for(auto, &tooth, &surf, additional, r.pat_num, will_be_missing)?;
        let code = self.db.select_one::<ProcedureCode>(code_num)?.unwrap_or_default();
        let mut p = Procedure { code_num, ..Default::default() };
        let area = code.treat_area;
        if matches!(area, TreatmentArea::None | TreatmentArea::Arch | TreatmentArea::Mouth | TreatmentArea::Quad | TreatmentArea::Sextant | TreatmentArea::ToothRange) && n > 0 {
            return Ok(None);
        }
        match area {
            TreatmentArea::Quad => {
                if tooth.is_empty() {
                    // 24.3 never sets the fourth quadrant here (its switch has a case 4 instead of 3).
                    p.surf = match r.quad_count % 4 {
                        0 => "UR",
                        1 => "UL",
                        2 => "LL",
                        _ => "",
                    }
                    .to_string();
                    r.quad_count += 1;
                    self.quick(r, p, additional)?;
                } else {
                    for q in quads_of(teeth) {
                        let mut c = p.clone();
                        c.surf = q;
                        self.quick(r, c, additional)?;
                    }
                }
                Ok(None)
            }
            TreatmentArea::Surf => {
                let mut valid = true;
                if teeth.is_empty() {
                    valid = false;
                } else {
                    p.tooth_num = teeth[n].clone();
                }
                if r.tx.surf.is_empty() {
                    valid = false;
                } else {
                    p.surf = surf_to_db(&r.tx.surf, &p.tooth_num);
                }
                if valid {
                    self.quick(r, p, additional)?;
                    Ok(None)
                } else {
                    self.window(r, p)
                }
            }
            TreatmentArea::Tooth => {
                if teeth.is_empty() {
                    self.window(r, p)
                } else {
                    p.tooth_num = teeth[n].clone();
                    self.quick(r, p, additional)?;
                    Ok(None)
                }
            }
            TreatmentArea::ToothRange => {
                if teeth.is_empty() {
                    return self.window(r, p);
                }
                if teeth.iter().all(|t| maxillary(t)) || teeth.iter().all(|t| !maxillary(t)) {
                    p.tooth_range = teeth.join(",");
                    self.quick(r, p, additional)?;
                } else {
                    let max: Vec<String> = teeth.iter().filter(|t| maxillary(t)).cloned().collect();
                    let man: Vec<String> = teeth.iter().filter(|t| !maxillary(t)).cloned().collect();
                    let before = r.charted_procs.len();
                    for list in [max, man] {
                        let mut c = p.clone();
                        c.tooth_range = list.join(",");
                        c.code_num = self.auto_code_num_for(auto, &list[0], "", additional, r.pat_num, will_be_missing)?;
                        self.quick(r, c, additional)?;
                    }
                    same_object(r, before);
                }
                Ok(None)
            }
            TreatmentArea::Arch => {
                if teeth.is_empty() {
                    let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                    p.surf = Session::arch_surface_from_code(&code)?;
                    return self.window(r, p);
                }
                let before = r.charted_procs.len();
                for a in arches_of(teeth) {
                    let mut c = p.clone();
                    let t = if a == "L" { "32" } else { "1" };
                    c.surf = a;
                    c.code_num = self.auto_code_num_for(auto, t, "", additional, r.pat_num, will_be_missing)?;
                    self.quick(r, c, additional)?;
                }
                same_object(r, before);
                Ok(None)
            }
            TreatmentArea::Sextant => self.window(r, p),
            _ => {
                self.quick(r, p, additional)?;
                Ok(None)
            }
        }
    }
}
