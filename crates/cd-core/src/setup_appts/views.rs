//! Setup > Appointments > Appointment Views (FormApptViews / FormApptViewEdit / FrmApptViewItemEdit): the views of
//! clinic 0 with their item orders renumbered as 24.3 does on open, the time increment, Add (a view saved at once and
//! deleted again on Cancel), Up/Down, and the view window (operatories, providers, the three element lists with the
//! available elements, appointment fields and patient fields, each element's color and alignment, stacking, waiting
//! room name format, rows per increment, minimum op width, scroll start, the "only scheduled providers" filter).
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::TimeDelta;

/// EnumApptViewElement's descriptions, in enum order (None left out, as 24.3 never offers it).
pub const ELEMENTS: [&str; 45] = [
    "Address", "AddrNote", "Age", "ASAP", "ASAP[A]", "AssistantAbbr", "Birthdate", "ChartNumAndName", "ChartNumber", "ConfirmedColor", "CreditType", "DiscountPlan",
    "EstPatientPortion", "Guardians", "HasDiscount[D]", "HasFamilyBalance[$]", "HasIns[I]", "HmPhone", "InsToSend[!]", "Insurance", "InsuranceColor", "IsLate[L]", "Lab",
    "LateColor", "MedOrPremed[+]", "MedUrgNote", "NetProduction", "Note", "PatientName", "PatientNameF", "PatientNamePref", "PatNum", "PatNumAndName", "PatientWard",
    "PremedFlag", "Procs", "ProcsColored", "Production", "Prophy/PerioPastDue[P]", "Provider", "RecallPastDue[R]", "TimeAskedToArrive", "VerifyIns[V]", "WirelessPhone",
    "WkPhone",
];
const ELEMENT_COUNT: usize = ELEMENTS.len();

/// The elements shown as a background color rather than text color (DoSetBackgroundColor).
pub fn is_background(desc: &str) -> bool {
    ["MedOrPremed[+]", "HasIns[I]", "InsToSend[!]", "RecallPastDue[R]", "Prophy/PerioPastDue[P]", "LateColor"].contains(&desc)
}

pub const WAITING_RM: [&str; 3] = ["Last, First", "First, Last Initial", "First"];
pub const STACK: [&str; 2] = ["Vertical", "Horizontal"];
pub const ALIGN: [&str; 3] = ["Main", "UR", "LR"];

const BLACK: i32 = 0xFF000000u32 as i32;
const WHITE: i32 = 0xFFFFFFFFu32 as i32;

/// The views list (FormApptViews).
#[derive(Clone, Debug, Default)]
pub struct ViewsSetup {
    pub views: Vec<ApptView>,
    /// 5, 10 or 15.
    pub increment: i32,
    increment_old: i32,
    pub changed: bool,
    /// Clinics on: the clinic picker (Headquarters and the user's clinics); the list shows the picked clinic's views.
    pub clinics_on: bool,
    pub clinic_choices: Vec<(i64, String)>,
    pub clinic_sel: i64,
}

impl ViewsSetup {
    /// The list: F1- to F12- before the first twelve.
    pub fn rows(&self) -> Vec<String> {
        self.views.iter().enumerate().map(|(i, v)| if i < 12 { format!("F{}-{}", i + 1, v.description) } else { v.description.clone() }).collect()
    }
}

/// Which element list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Area {
    Main,
    Ur,
    Lr,
}

/// Where an element to add comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Element(usize),
    ApptField(usize),
    PatField(usize),
}

/// The view window (FormApptViewEdit).
#[derive(Clone, Debug, Default)]
pub struct ViewEdit {
    pub view: ApptView,
    pub is_new: bool,
    pub description: String,
    pub rows_per_incr: String,
    pub width_op_minimum: String,
    pub scroll_time: String,
    pub dynamic_scroll: bool,
    pub bubbles_disabled: bool,
    pub only_sched_provs: bool,
    pub only_sched_prov_days: bool,
    pub before_time: String,
    pub after_time: String,
    pub ops: Vec<(i64, String)>,
    pub ops_sel: Vec<bool>,
    pub provs: Vec<(i64, String)>,
    pub provs_sel: Vec<bool>,
    pub waiting_rm: i64,
    pub stack_ur: i64,
    pub stack_lr: i64,
    /// The elements shown, in their order across the three lists (24.3's _listApptViewItemsDisplayedAll).
    pub items: Vec<ApptViewItem>,
    mobile: Vec<ApptViewItem>,
    appt_fields: Vec<ApptFieldDef>,
    pat_fields: Vec<PatFieldDef>,
    hidden_appt_fields: Vec<i64>,
    /// Clinics on: the view's clinic box (Unassigned and the user's clinics) and its pick; the operatories offered
    /// follow it (FillOperatories), picked from the view's saved operatories.
    pub clinics_on: bool,
    pub clinic_choices: Vec<(i64, String)>,
    pub clinic_num: i64,
    all_ops: Vec<(i64, String, i64)>,
    saved_ops: Vec<i64>,
}

/// TimeSpan.ToStringHmm: 8:00, 13:30.
fn hmm(t: TimeDelta) -> String {
    let m = t.num_minutes();
    format!("{}:{:02}", m / 60, m % 60)
}

/// DateTime.ToShortTimeString of a time: 8:00 AM.
fn short_time(t: TimeDelta) -> String {
    let m = t.num_minutes();
    let (h, mm) = (m / 60, m % 60);
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    format!("{h12}:{mm:02} {}", if h < 12 { "AM" } else { "PM" })
}

/// DateTime.Parse of a typed time (8, 8:00, 8:00 AM, 14:30, 2:30pm); the time of day.
pub fn parse_time(text: &str) -> Option<TimeDelta> {
    let t = text.trim().to_uppercase();
    let (body, ampm) = if let Some(b) = t.strip_suffix("AM") {
        (b.trim().to_string(), Some(false))
    } else if let Some(b) = t.strip_suffix("PM") {
        (b.trim().to_string(), Some(true))
    } else {
        (t.clone(), None)
    };
    let parts: Vec<&str> = body.split(':').collect();
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let mut h: i64 = parts[0].parse().ok()?;
    let m: i64 = parts.get(1).map_or(Ok(0), |p| p.parse()).ok()?;
    let s: i64 = parts.get(2).map_or(Ok(0), |p| p.parse()).ok()?;
    if parts.len() == 1 && ampm.is_none() {
        return None;
    }
    if m > 59 || s > 59 {
        return None;
    }
    match ampm {
        Some(pm) => {
            if !(1..=12).contains(&h) {
                return None;
            }
            h %= 12;
            if pm {
                h += 12;
            }
        }
        None if h > 23 => return None,
        None => {}
    }
    Some(TimeDelta::seconds(h * 3600 + m * 60 + s))
}

impl ViewEdit {
    fn area(&self, a: Area) -> Vec<usize> {
        let want = match a {
            Area::Main => ApptViewAlignment::Main,
            Area::Ur => ApptViewAlignment::UR,
            Area::Lr => ApptViewAlignment::LR,
        };
        (0..self.items.len()).filter(|i| self.items[*i].element_alignment == want).collect()
    }

    fn appt_field_name(&self, num: i64, mark_hidden: bool) -> String {
        let name = self.appt_fields.iter().find(|f| f.appt_field_def_num == num).map(|f| f.field_name.clone()).unwrap_or_default();
        if mark_hidden && self.hidden_appt_fields.contains(&num) {
            format!("{name} (Hidden)")
        } else {
            name
        }
    }

    fn label(&self, it: &ApptViewItem, a: Area) -> String {
        if it.appt_field_def_num > 0 {
            // The lower right list doesn't mark hidden fields in 24.3.
            self.appt_field_name(it.appt_field_def_num, a != Area::Lr)
        } else if it.pat_field_def_num > 0 {
            self.pat_fields.iter().find(|f| f.pat_field_def_num == it.pat_field_def_num).map(|f| f.field_name.clone()).unwrap_or_default()
        } else {
            it.element_desc.clone()
        }
    }

    /// An element list: its text, color and whether the color is the background.
    pub fn rows(&self, a: Area) -> Vec<(String, i32, bool)> {
        self.area(a).iter().map(|i| {
            let it = &self.items[*i];
            (self.label(it, a), it.element_color, is_background(&it.element_desc))
        }).collect()
    }

    /// The elements not shown yet (gridAvailable), the appointment fields and the patient fields not shown.
    pub fn available(&self) -> (Vec<(usize, String)>, Vec<(usize, String)>, Vec<(usize, String)>) {
        let shown = |d: &str| self.items.iter().any(|x| x.appt_field_def_num == 0 && x.pat_field_def_num == 0 && x.element_desc == d);
        let el = (0..ELEMENT_COUNT).filter(|i| !shown(ELEMENTS[*i])).map(|i| (i, ELEMENTS[i].to_string())).collect();
        let af = self.appt_fields.iter().enumerate().filter(|(_, f)| !self.items.iter().any(|x| x.appt_field_def_num == f.appt_field_def_num)).map(|(i, f)| (i, self.appt_field_name(f.appt_field_def_num, true))).collect();
        let pf = self.pat_fields.iter().enumerate().filter(|(_, f)| !self.items.iter().any(|x| x.pat_field_def_num == f.pat_field_def_num)).map(|(i, f)| (i, f.field_name.clone())).collect();
        (el, af, pf)
    }

    /// The right arrow: the element inserted before the selected main row, or added at the end. Returns its main row.
    pub fn add(&mut self, src: Source, main_sel: Option<usize>) -> Option<usize> {
        let mut it = ApptViewItem { element_color: BLACK, element_alignment: ApptViewAlignment::Main, ..Default::default() };
        match src {
            Source::Element(i) => {
                let d = ELEMENTS.get(i).filter(|_| i < ELEMENT_COUNT)?;
                it.element_desc = d.to_string();
                if is_background(d) {
                    it.element_color = WHITE;
                }
            }
            Source::ApptField(i) => it.appt_field_def_num = self.appt_fields.get(i)?.appt_field_def_num,
            Source::PatField(i) => it.pat_field_def_num = self.pat_fields.get(i)?.pat_field_def_num,
        }
        let main = self.area(Area::Main);
        match main_sel.and_then(|s| main.get(s)) {
            Some(&at) => self.items.insert(at, it),
            None => self.items.push(it),
        }
        let pos = match main_sel.and_then(|s| main.get(s)) {
            Some(&at) => at,
            None => self.items.len() - 1,
        };
        self.area(Area::Main).iter().position(|x| *x == pos)
    }

    /// The left arrow: the selected element taken out.
    pub fn remove(&mut self, a: Area, row: usize) {
        if let Some(&i) = self.area(a).get(row) {
            self.items.remove(i);
        }
    }

    /// Up / Down within one list. Returns the new row.
    pub fn move_row(&mut self, a: Area, row: usize, up: bool) -> Option<usize> {
        let list = self.area(a);
        if (up && row == 0) || (!up && row + 1 >= list.len()) || row >= list.len() {
            return None;
        }
        let new = if up { row - 1 } else { row + 1 };
        // 24.3 looks up the neighbour's index before taking the element out, then inserts there.
        let new_all = list[new];
        let it = self.items.remove(list[row]);
        self.items.insert(new_all.min(self.items.len()), it);
        Some(new)
    }

    /// FrmApptViewItemEdit's Save: the color (when picked) and the alignment. Returns its warning for ProcsColored
    /// outside Main, which 24.3 shows before saving anyway.
    pub fn edit_item(&mut self, a: Area, row: usize, color: Option<i32>, align: usize) -> Option<&'static str> {
        let i = *self.area(a).get(row)?;
        let desc = if self.items[i].appt_field_def_num > 0 { self.appt_field_name(self.items[i].appt_field_def_num, false) } else { self.items[i].element_desc.clone() };
        if let Some(c) = color {
            self.items[i].element_color = c;
        }
        let warn = (align != 0 && desc == "ProcsColored").then_some("ProcsColored is not intended to be used outside of Main and will not display in the upper or lower right.");
        self.items[i].element_alignment = ApptViewAlignment(align as i64);
        warn
    }
}

impl Session {
    fn views_list(&mut self, clinic: i64) -> Result<Vec<ApptView>> {
        Ok(self.db.select::<ApptView>("WHERE ClinicNum = ? ORDER BY ClinicNum,ItemOrder", (clinic,))?)
    }

    /// FormApptViews_Load / FillViewList: item orders renumbered 0, 1, 2... (a change counts as a change of views).
    pub fn views_setup_open(&mut self) -> Result<ViewsSetup> {
        self.require(EnumPermType::Setup)?;
        let inc: i32 = self.db.pref("AppointmentTimeIncrement")?.and_then(|s| s.trim().parse().ok()).unwrap_or(15);
        let increment = if inc == 5 || inc == 10 { inc } else { 15 };
        let mut v = ViewsSetup { increment, increment_old: inc, ..Default::default() };
        v.clinics_on = crate::clinics::enabled(&mut self.db)?;
        if v.clinics_on {
            let user = self.user.clone();
            let (choices, _) = crate::clinics_setup::picker(&mut self.db, &user, false, true, "Headquarters")?;
            v.clinic_choices = choices;
            // FormApptViews_Load: the current clinic.
            v.clinic_sel = crate::clinics::current();
        }
        self.views_fill(&mut v)?;
        Ok(v)
    }

    pub fn views_fill(&mut self, v: &mut ViewsSetup) -> Result<()> {
        let clinic = if v.clinics_on { v.clinic_sel } else { 0 };
        let mut list = self.views_list(clinic)?;
        for (i, x) in list.iter_mut().enumerate() {
            if x.item_order != i as i32 {
                let old = x.clone();
                x.item_order = i as i32;
                self.db.update(&*x, &old)?;
                v.changed = true;
            }
        }
        v.views = list;
        Ok(())
    }

    /// Up / Down: the two views swap item orders. Returns the moved view's new row.
    pub fn views_move(&mut self, v: &mut ViewsSetup, sel: Option<usize>, up: bool) -> Result<Option<usize>> {
        let Some(i) = sel else { return fail("Please select a category first.") };
        if (up && i == 0) || (!up && i + 1 >= v.views.len()) {
            return Ok(Some(i));
        }
        let j = if up { i - 1 } else { i + 1 };
        let mut a = v.views[j].clone();
        let old = a.clone();
        a.item_order = i as i32;
        self.db.update(&a, &old)?;
        let mut b = v.views[i].clone();
        let old = b.clone();
        b.item_order = j as i32;
        self.db.update(&b, &old)?;
        v.changed = true;
        self.views_fill(v)?;
        Ok(v.views.iter().position(|x| x.appt_view_num == b.appt_view_num))
    }

    /// Add: the view saved at once (8:00 scroll start, one row per increment) and opened.
    pub fn view_add(&mut self, v: &ViewsSetup) -> Result<ViewEdit> {
        let mut view = ApptView {
            item_order: v.views.last().map_or(0, |x| x.item_order + 1),
            appt_time_scroll_start: TimeDelta::hours(8),
            rows_per_incr: 1,
            ..Default::default()
        };
        self.db.insert(&mut view)?;
        self.view_edit_load(view, true, v.clinic_sel)
    }

    pub fn view_open(&mut self, v: &ViewsSetup, i: usize) -> Result<ViewEdit> {
        let view = v.views.get(i).cloned().ok_or_else(|| crate::Error("Please select a view.".into()))?;
        self.view_edit_load(view, false, v.clinic_sel)
    }

    /// The view window's clinic box changed: the operatories it offers refilled (FillOperatories).
    pub fn view_clinic_changed(e: &mut ViewEdit) {
        let c = e.clinic_num;
        let on = e.clinics_on;
        let shown: Vec<&(i64, String, i64)> = e.all_ops.iter().filter(|o| !on || c == 0 || o.2 == c).collect();
        e.ops = shown.iter().map(|o| (o.0, o.1.clone())).collect();
        e.ops_sel = shown.iter().map(|o| e.saved_ops.contains(&o.0)).collect();
    }

    /// FormApptViewEdit_Load.
    fn view_edit_load(&mut self, view: ApptView, is_new: bool, clinic_initial: i64) -> Result<ViewEdit> {
        // 24.3's cache: every item "ORDER BY ElementOrder" over the text protocol, where ties keep the order MySQL
        // returns them in; the view's items are taken from it in that order.
        let order: Vec<i64> = self.db.rows_text("SELECT * from apptviewitem ORDER BY ElementOrder")?.iter().map(|r| r[0].as_i64()).collect();
        let mut all = self.db.select::<ApptViewItem>("WHERE ApptViewNum = ?", (view.appt_view_num,))?;
        all.sort_by_key(|x| order.iter().position(|n| *n == x.appt_view_item_num).unwrap_or(usize::MAX));
        let items_main: Vec<ApptViewItem> = all.iter().filter(|x| !x.is_mobile).cloned().collect();
        let mobile = all.iter().filter(|x| x.is_mobile).cloned().collect();
        let ops: Vec<Operatory> = self.db.select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let schools_hidden = self.db.pref("EasyHideDentalSchools")?.as_deref() != Some("0");
        let provs: Vec<Provider> = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let bubbles_pref = self.db.pref("AppointmentBubblesDisabled")?.as_deref() == Some("1");
        let hidden_appt_fields = self.db.select::<FieldDefLink>("WHERE FieldDefType = ?", (FieldDefTypes::Appointment.0,))?.into_iter().map(|l| l.field_def_num).collect();
        let e = ViewEdit {
            description: view.description.clone(),
            rows_per_incr: if view.rows_per_incr == 0 { "1".into() } else { view.rows_per_incr.to_string() },
            width_op_minimum: view.width_op_minimum.to_string(),
            scroll_time: hmm(view.appt_time_scroll_start),
            dynamic_scroll: view.is_scroll_start_dynamic,
            bubbles_disabled: if is_new { bubbles_pref } else { view.is_appt_bubbles_disabled },
            only_sched_provs: view.only_scheduled_provs,
            only_sched_prov_days: view.only_scheduled_prov_days,
            before_time: if view.only_sched_before_time > TimeDelta::zero() { short_time(view.only_sched_before_time) } else { String::new() },
            after_time: if view.only_sched_after_time > TimeDelta::zero() { short_time(view.only_sched_after_time) } else { String::new() },
            ops_sel: vec![],
            ops: vec![],
            all_ops: ops.iter().map(|o| (o.operatory_num, o.op_name.clone(), o.clinic_num)).collect(),
            saved_ops: items_main.iter().filter(|x| x.op_num != 0).map(|x| x.op_num).collect(),
            clinics_on: false,
            clinic_choices: vec![],
            clinic_num: 0,
            provs_sel: provs.iter().map(|p| items_main.iter().any(|x| x.prov_num == p.prov_num)).collect(),
            provs: provs
                .iter()
                .map(|p| {
                    let d = if schools_hidden { format!("{}- {}, {}", p.abbr, p.l_name, p.f_name) } else { format!("{}- {}, {}", p.prov_num, p.l_name, p.f_name) };
                    (p.prov_num, d)
                })
                .collect(),
            waiting_rm: view.waiting_rm_name.0,
            stack_ur: view.stack_behav_ur.0,
            stack_lr: view.stack_behav_lr.0,
            items: items_main.into_iter().filter(|x| x.op_num == 0 && x.prov_num == 0).collect(),
            mobile,
            appt_fields: self.db.select::<ApptFieldDef>("ORDER BY ItemOrder", ())?,
            pat_fields: self.db.select::<PatFieldDef>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?,
            hidden_appt_fields,
            view,
            is_new,
        };
        let mut e = e;
        e.clinics_on = crate::clinics::enabled(&mut self.db)?;
        if e.clinics_on {
            let user = self.user.clone();
            e.clinic_choices = crate::clinics_setup::picker(&mut self.db, &user, false, true, "Unassigned")?.0;
            e.clinic_num = clinic_initial;
        }
        Self::view_clinic_changed(&mut e);
        Ok(e)
    }

    /// The rows-per-increment box's check (when it loses focus in 24.3).
    pub fn view_rows_valid(e: &ViewEdit) -> Result<()> {
        match e.rows_per_incr.trim().parse::<i64>() {
            Ok(n) if (1..=3).contains(&n) => Ok(()),
            _ => fail("Must be a number between 1 and 3."),
        }
    }

    /// Save: 24.3's checks, then the view's items written again from scratch and the view saved.
    pub fn view_save(&mut self, v: &mut ViewsSetup, e: &mut ViewEdit) -> Result<()> {
        Self::view_rows_valid(e)?;
        if !e.provs_sel.iter().any(|x| *x) {
            return fail("At least one provider must be selected.");
        }
        if !e.ops_sel.iter().any(|x| *x) {
            return fail("At least one operatory must be selected.");
        }
        if e.description.is_empty() {
            return fail("A description must be entered.");
        }
        let width: i32 = match e.width_op_minimum.trim().parse::<i32>() {
            Ok(n) if (0..=2000).contains(&n) => n,
            _ => return fail("Invalid Minimum Op width."),
        };
        if e.area(Area::Main).is_empty() {
            return fail("At least one row type must be displayed.");
        }
        let mut before = TimeDelta::zero();
        if e.only_sched_provs && !e.before_time.is_empty() {
            before = parse_time(&e.before_time).ok_or_else(|| crate::Error("Time before invalid.".into()))?;
        }
        let mut after = TimeDelta::zero();
        if e.only_sched_provs && !e.after_time.is_empty() {
            after = parse_time(&e.after_time).ok_or_else(|| crate::Error("Time after invalid.".into()))?;
        }
        let scroll = if e.scroll_time.is_empty() { TimeDelta::hours(8) } else { parse_time(&e.scroll_time).ok_or_else(|| crate::Error("Scroll start time invalid.".into()))? };
        let num = e.view.appt_view_num;
        self.db.execute("DELETE from apptviewitem WHERE ApptViewNum = ? AND !apptviewitem.IsMobile", (num,))?;
        self.db.execute("DELETE from apptviewitem WHERE ApptViewNum = ? AND apptviewitem.IsMobile", (num,))?;
        // MobileAppDevices.IsClinicSignedUpForMobileWeb(the view's clinic).
        let mclinic = if e.clinics_on { e.clinic_num } else { 0 };
        let mobile_clinic = self.db.pref("MobileWebClinicsSignedUp")?.unwrap_or_default().split(',').filter(|x| !x.is_empty()).any(|x| x.trim() == mclinic.to_string());
        let has_mobile = !e.mobile.is_empty();
        for (i, (op, _)) in e.ops.iter().enumerate() {
            if e.ops_sel[i] {
                let mut it = ApptViewItem { appt_view_num: num, op_num: *op, ..Default::default() };
                self.db.insert(&mut it)?;
                if mobile_clinic && has_mobile {
                    let mut m = ApptViewItem { appt_view_num: num, op_num: *op, is_mobile: true, ..Default::default() };
                    self.db.insert(&mut m)?;
                }
            }
        }
        for (i, (p, _)) in e.provs.iter().enumerate() {
            if e.provs_sel[i] {
                let mut it = ApptViewItem { appt_view_num: num, prov_num: *p, ..Default::default() };
                self.db.insert(&mut it)?;
                if mobile_clinic && has_mobile {
                    let mut m = ApptViewItem { appt_view_num: num, prov_num: *p, is_mobile: true, ..Default::default() };
                    self.db.insert(&mut m)?;
                }
            }
        }
        for a in [Area::Main, Area::Ur, Area::Lr] {
            for (order, i) in e.area(a).into_iter().enumerate() {
                let mut it = e.items[i].clone();
                it.appt_view_item_num = 0;
                it.appt_view_num = num;
                it.element_order = order as u8;
                it.is_mobile = false;
                self.db.insert(&mut it)?;
            }
        }
        if mobile_clinic {
            for (order, m) in e.mobile.iter().enumerate() {
                if m.prov_num == 0 && m.op_num == 0 {
                    let mut it = m.clone();
                    it.appt_view_item_num = 0;
                    it.appt_view_num = num;
                    it.element_order = order as u8;
                    it.is_mobile = true;
                    self.db.insert(&mut it)?;
                }
            }
        }
        let old = self.db.select_one::<ApptView>(num)?.unwrap_or_default();
        let mut view = e.view.clone();
        view.item_order = old.item_order;
        view.stack_behav_ur = ApptViewStackBehavior(e.stack_ur);
        view.stack_behav_lr = ApptViewStackBehavior(e.stack_lr);
        view.waiting_rm_name = EnumWaitingRmName(e.waiting_rm);
        view.description = e.description.clone();
        view.rows_per_incr = e.rows_per_incr.trim().parse::<u8>().unwrap_or(1);
        view.width_op_minimum = width;
        view.appt_time_scroll_start = scroll;
        view.is_scroll_start_dynamic = e.dynamic_scroll;
        view.is_appt_bubbles_disabled = e.bubbles_disabled;
        view.only_scheduled_provs = e.only_sched_provs;
        view.only_scheduled_prov_days = e.only_sched_prov_days;
        view.only_sched_before_time = before;
        view.only_sched_after_time = after;
        let clinic_old = view.clinic_num;
        view.clinic_num = if e.clinics_on { e.clinic_num } else { 0 };
        // Moved to another clinic while it is this computer's view: the computer's and the user's choice cleared.
        if view.clinic_num != clinic_old {
            let comp = std::env::var("COMPUTERNAME").unwrap_or_default();
            if let Some(cp) = self.db.select::<ComputerPref>("WHERE ComputerName = ?", (comp,))?.into_iter().next() {
                if cp.appt_view_num == view.appt_view_num {
                    let mut n = cp.clone();
                    n.appt_view_num = 0;
                    self.db.update(&n, &cp)?;
                    let user = self.user.user_num;
                    match self.db.select::<UserodApptView>("WHERE UserNum = ? AND ClinicNum = ?", (user, clinic_old))?.into_iter().next() {
                        None => {
                            let mut u = UserodApptView { user_num: user, clinic_num: clinic_old, appt_view_num: 0, ..Default::default() };
                            self.db.insert(&mut u)?;
                        }
                        Some(o) if o.appt_view_num != 0 => {
                            let mut n = o.clone();
                            n.appt_view_num = 0;
                            self.db.update(&n, &o)?;
                        }
                        _ => {}
                    }
                }
            }
        }
        self.db.update(&view, &old)?;
        e.view = view;
        e.is_new = false;
        v.changed = true;
        self.views_fill(v)
    }

    /// Delete (after "Delete this view?"), or Cancel on a new view: its items and the view.
    pub fn view_delete(&mut self, v: &mut ViewsSetup, e: &ViewEdit) -> Result<()> {
        let num = e.view.appt_view_num;
        self.db.execute("DELETE from apptviewitem WHERE ApptViewNum = ? AND !apptviewitem.IsMobile", (num,))?;
        self.db.execute("DELETE from apptviewitem WHERE ApptViewNum = ? AND apptviewitem.IsMobile", (num,))?;
        self.db.execute("DELETE FROM apptview WHERE ApptViewNum = ?", (num,))?;
        if !e.is_new {
            v.changed = true;
        }
        self.views_fill(v)
    }

    /// Closing the list: the time increment saved when it changed (Prefs signal), and the Views signal after any change.
    pub fn views_setup_close(&mut self, v: &ViewsSetup) -> Result<()> {
        if v.increment != v.increment_old {
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'AppointmentTimeIncrement'", (v.increment.to_string(),))?;
            let mut sig = Signalod { i_type: InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        if v.changed {
            let mut sig = Signalod { i_type: InvalidType::Views, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }
}
