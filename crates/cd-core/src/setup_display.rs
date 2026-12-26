//! Setup > Display Fields (the category list, the fields window and the field window) and, in `required`, Setup >
//! Required Fields. Which columns 24.3's grids show, their order, widths and headings, are rows of displayfield; a
//! category with no rows shows its default list.
pub mod required;

use crate::{fail, security_log, Result, Session};
use cd_model::{DisplayField, DisplayFieldCategory, EnumPermType, InvalidType, OrthoChartTab, PatFieldDef, Pref};
use std::collections::HashMap;

/// What the default and available lists depend on: preferences, eCW mode and the patient field definitions.
#[derive(Clone, Debug, Default)]
pub struct FieldsCtx {
    pub distributor: bool,
    pub dock_phone: bool,
    pub hide_hospitals: bool,
    pub ehr: bool,
    pub clinics: bool,
    /// Clinics.IsMedicalPracticeOrClinic for the current clinic (headquarters: the practice preference).
    pub medical: bool,
    pub ecw_tight_or_full: bool,
    /// Visible patient field definitions, in order (SuperFamily grid columns).
    pub pat_fields: Vec<String>,
}

fn f(name: &str, width: i32, cat: DisplayFieldCategory) -> DisplayField {
    DisplayField { internal_name: name.into(), column_width: width, category: cat, ..Default::default() }
}

fn fs(cat: DisplayFieldCategory, items: &[(&str, i32)]) -> Vec<DisplayField> {
    items.iter().map(|(n, w)| f(n, *w, cat)).collect()
}

fn statement(cat: DisplayFieldCategory, items: &[(&str, &str, i32)]) -> Vec<DisplayField> {
    items
        .iter()
        .enumerate()
        .map(|(i, (n, d, w))| DisplayField { internal_name: n.to_string(), description: d.to_string(), column_width: *w, category: cat, item_order: i as i32 + 1, ..Default::default() })
        .collect()
}

fn pat_info(c: &FieldsCtx, cat: DisplayFieldCategory, all: bool) -> Vec<DisplayField> {
    let mut v = fs(cat, &[("Last", 0), ("First", 0), ("Middle", 0), ("Preferred", 0), ("Preferred Pronoun", 0), ("Title", 0), ("Salutation", 0), ("Status", 0), ("Gender", 0), ("Position", 0), ("Birthdate", 0), ("Age", 0), ("SS#", 0), ("Address", 0), ("Address2", 0), ("City", 0), ("State", 0)]);
    if c.dock_phone {
        v.push(f("Country", 0, cat));
    }
    if c.dock_phone {
        // PrefC.IsODHQ is the same preference.
        v.push(f("Tax Address", 0, cat));
    }
    v.extend(fs(cat, &[("Zip", 0), ("Hm Phone", 0), ("Wk Phone", 0), ("Wireless Ph", 0), ("E-mail", 0), ("Contact Method", 0), ("ABC0", 0)]));
    if all {
        v.push(f("Chart Num", 0, cat));
    }
    v.push(f("Billing Type", 0, cat));
    if all {
        v.extend(fs(cat, &[("Ward", 0), ("AdmitDate", 0), ("DischargeDate", 0)]));
    }
    v.extend(fs(cat, &[("Primary Provider", 0), ("Sec. Provider", 0), ("Payor Types", 0), ("Language", 0)]));
    if all {
        v.extend(fs(cat, &[("Clinic", 0), ("ResponsParty", 0)]));
    }
    v.extend(fs(cat, &[("Referrals", 0), ("Addr/Ph Note", 0), ("PatFields", 0)]));
    if all {
        v.extend(fs(cat, &[("Guardians", 0), ("Arrive Early", 0), ("Super Head", 0)]));
    }
    if c.distributor {
        v.push(f("References", 0, cat));
    }
    v.extend(fs(cat, &[("Pat Restrictions", 0), ("ICE Name", 0), ("ICE Phone", 0)]));
    v
}

fn chart_pat_info_start(c: &FieldsCtx, cat: DisplayFieldCategory) -> Vec<DisplayField> {
    let mut v = fs(cat, &[("Age", 0), ("Preferred Pronoun", 0), ("ABC0", 0), ("Billing Type", 0), ("Referred From", 0), ("Date First Visit", 0)]);
    if !c.hide_hospitals {
        v.extend(fs(cat, &[("Admit Date", 0), ("Discharge Date", 0)]));
    }
    v.extend(fs(cat, &[("Prov. (Pri, Sec)", 0), ("Pri Ins", 0), ("Sec Ins", 0), ("Payor Types", 0)]));
    if c.distributor {
        v.extend(fs(cat, &[("Registration Keys", 0), ("Ehr Provider Keys", 0), ("References", 0)]));
    }
    v
}

fn appt_edit(c: &FieldsCtx, cat: DisplayFieldCategory) -> Vec<DisplayField> {
    let mut v = fs(cat, &[("Stat", 35), ("Priority", 45)]);
    if c.medical {
        v.push(f("Code", 125, cat));
    } else {
        v.extend(fs(cat, &[("Tth", 25), ("Surf", 50), ("Code", 50)]));
    }
    v
}

fn outstanding_ins(c: &FieldsCtx, cat: DisplayFieldCategory) -> Vec<DisplayField> {
    let mut v = if c.clinics { fs(cat, &[("Carrier", 145), ("Phone", 95)]) } else { fs(cat, &[("Carrier", 200), ("Phone", 100)]) };
    v.extend(fs(cat, &[("Type", 55), ("User", 60)]));
    if c.clinics {
        v.extend(fs(cat, &[("PatName", 115), ("Clinic", 65)]));
    } else {
        v.push(f("PatName", 120, cat));
    }
    v.extend(fs(cat, &[("DateService", 75), ("DateSent", 70), ("DateSentOrig", 80), ("TrackStat", 100), ("DateStat", 70), ("Error", 50), ("Amount", 60)]));
    v
}

fn ar_unsent(c: &FieldsCtx, cat: DisplayFieldCategory) -> Vec<DisplayField> {
    let mut v = vec![f("Guarantor", if c.clinics { 140 } else { 240 }, cat)];
    if c.clinics {
        v.push(f("Clinic", 100, cat));
    }
    v.extend(fs(cat, &[("Prov", 70), ("Billing Type", 83), ("0-30 Days", 73), ("31-60 Days", 75), ("61-90 Days", 75), ("> 90 Days", 73), ("Total", 60), ("-Ins Est", 65), ("=Patient", 65), ("PayPlan Due", 80), ("Last Paid", 65), ("DateTime Suspended", 135)]));
    v
}

fn ar_sent(c: &FieldsCtx, cat: DisplayFieldCategory) -> Vec<DisplayField> {
    let mut v = vec![f("Guarantor", if c.clinics { 150 } else { 250 }, cat)];
    if c.clinics {
        v.push(f("Clinic", 100, cat));
    }
    v.extend(fs(cat, &[("Prov", 75), ("0-30 Days", 65), ("31-60 Days", 70), ("61-90 Days", 70), ("> 90 Days", 65), ("Total", 55), ("-Ins Est", 55), ("=Patient", 55), ("PayPlan Due", 80), ("Last Paid", 65), ("Demand Type", 90), ("Last Transaction", 184)]));
    v
}

fn super_family(c: &FieldsCtx, cat: DisplayFieldCategory) -> Vec<DisplayField> {
    let mut v = fs(cat, &[("Name", 280), ("Stmt", 50)]);
    for name in &c.pat_fields {
        v.push(DisplayField { description: name.clone(), ..f("", 100, DisplayFieldCategory::SuperFamilyGridCols) });
    }
    v
}

/// DisplayFields.GetDefaultList.
pub fn default_list(cat: DisplayFieldCategory, c: &FieldsCtx) -> Vec<DisplayField> {
    use DisplayFieldCategory as C;
    match cat {
        C::None => fs(cat, &[("Date", 67), ("Th", 27), ("Surf", 40), ("Dx", 28), ("Description", 218), ("Stat", 25), ("Prov", 42), ("Amount", 48), ("Proc Code", 62), ("User", 62), ("Signed", 55)]),
        C::PatientSelect => fs(cat, &[("LastName", 75), ("First Name", 75), ("Pref Name", 60), ("Age", 30), ("SSN", 70), ("Hm Phone", 90), ("Wk Phone", 90), ("PatNum", 80), ("Address", 100), ("Status", 65)]),
        C::PatientInformation => pat_info(c, cat, false),
        C::AccountModule => fs(cat, &[("Date", 65), ("Patient", 100), ("Prov", 40), ("Code", 46), ("Tth", 26), ("Description", 270), ("Charges", 60), ("Credits", 60), ("Balance", 60)]),
        C::RecallList => fs(cat, &[("Due Date", 75), ("Patient", 120), ("Age", 30), ("Type", 60), ("Interval", 50), ("#Remind", 55), ("LastRemind", 75), ("Contact", 120), ("Status", 130), ("Note", 215)]),
        C::ChartPatientInformation => {
            let mut v = chart_pat_info_start(c, cat);
            if !c.ecw_tight_or_full {
                v.extend(fs(cat, &[("Premedicate", 0), ("Problems", 0), ("Med Urgent", 0), ("Medical Summary", 0), ("Service Notes", 0), ("Medications", 0), ("Allergies", 0), ("Pat Restrictions", 0)]));
            }
            v
        }
        C::ProcedureGroupNote => fs(cat, &[("Date", 67), ("Th", 27), ("Surf", 40), ("Description", 203), ("Stat", 25), ("Prov", 42), ("Amount", 48), ("Proc Code", 62)]),
        C::TreatmentPlanModule => fs(cat, &[("Done", 50), ("Priority", 50), ("Tth", 40), ("Surf", 45), ("Code", 50), ("Sub", 28), ("Description", 202), ("Fee", 50), ("Allowed", 50), ("Pri Ins", 50), ("Sec Ins", 50), ("DPlan", 50), ("Discount", 55), ("Pat", 50)]),
        C::AppointmentBubble => fs(cat, &[("Patient Name", 0), ("Patient Picture", 0), ("Appt Day", 0), ("Appt Date", 0), ("Appt Time", 0), ("Appt Length", 0), ("Provider", 0), ("Production", 0), ("Confirmed", 0), ("ASAP", 0), ("Med Flag", 0), ("Med Note", 0), ("Lab", 0), ("Procedures", 0), ("Note", 0), ("Horizontal Line", 0), ("PatNum", 0), ("ChartNum", 0), ("Billing Type", 0), ("Age", 0), ("Home Phone", 0), ("Work Phone", 0), ("Wireless Phone", 0), ("Contact Methods", 0), ("Insurance", 0), ("Address Note", 0), ("Fam Note", 0), ("Appt Mod Note", 0)]),
        C::StatementMainGrid => statement(cat, &[("date", "Date", 75), ("patient", "Patient", 100), ("ProcCode", "Code", 45), ("tth", "Tooth", 45), ("description", "Description", 275), ("charges", "Charges", 60), ("credits", "Credits", 60), ("balance", "Balance", 60)]),
        C::FamilyRecallGrid => fs(cat, &[("Type", 90), ("Due Date", 80), ("Sched Date", 80), ("Notes", 255)]),
        C::AppointmentEdit | C::PlannedAppointmentEdit => {
            let mut v = appt_edit(c, cat);
            v.extend(fs(cat, &[("Description", 275), ("Fee", 60)]));
            v
        }
        C::OutstandingInsReport => outstanding_ins(c, cat),
        C::CEMTSearchPatients => fs(cat, &[("Conn", 167), ("PatNum", 64), ("LName", 94), ("FName", 94), ("SSN", 94), ("PatStatus", 60), ("Age", 40), ("City", 80), ("State", 40), ("Address", 167), ("Hm Phone", 94), ("Email", 190), ("ChartNum", 70), ("Country", 60)]),
        C::ArManagerUnsentGrid | C::ArManagerExcludedGrid => ar_unsent(c, cat),
        C::ArManagerSentGrid => ar_sent(c, cat),
        C::LimitedCustomStatement => fs(cat, &[("Date", 65), ("Patient", 100), ("Guarantor", 100), ("Prov", 40), ("Code", 46), ("Tth", 26), ("Description", 270), ("Charges", 60), ("Credits", 60)]),
        C::SuperFamilyGridCols => fs(cat, &[("Name", 280), ("Stmt", 50)]),
        _ => vec![],
    }
}

/// DisplayFields.GetAllAvailableList (not the ortho chart, which has its own window).
pub fn available_list(cat: DisplayFieldCategory, c: &FieldsCtx) -> Vec<DisplayField> {
    use DisplayFieldCategory as C;
    match cat {
        C::None => {
            let mut v = fs(cat, &[("Date", 67), ("Time", 40), ("Th", 27), ("Surf", 40), ("Dx", 28), ("Description", 218), ("Stat", 25), ("Prov", 42), ("Amount", 48), ("Proc Code", 62), ("User", 62), ("Signed", 55), ("Priority", 44), ("Date TP", 67), ("Date Entry", 67), ("Prognosis", 60), ("Length", 40), ("Abbr", 50), ("Locked", 50), ("HL7 Sent", 60), ("Attachment", 55)]);
            if c.clinics {
                v.extend(fs(cat, &[("ClinicDesc", 100), ("Clinic", 90)]));
            }
            v
        }
        C::PatientSelect => {
            let mut v = fs(cat, &[("LastName", 75), ("First Name", 75), ("MI", 25), ("Pref Name", 60), ("Age", 30), ("SSN", 70), ("Hm Phone", 90), ("Wk Phone", 90)]);
            if c.distributor {
                v.extend(fs(cat, &[("OtherPhone", 90), ("Country", 90), ("RegKey", 150)]));
            }
            v.extend(fs(cat, &[("PatNum", 80), ("ChartNum", 60), ("Address", 100), ("Status", 65), ("Bill Type", 90), ("City", 80), ("State", 55), ("Pri Prov", 85), ("Birthdate", 70), ("Site", 90), ("Email", 90), ("Clinic", 90), ("Wireless Ph", 90), ("Sec Prov", 85), ("LastVisit", 70), ("NextVisit", 70), ("Invoice Number", 90), ("Specialty", 90), ("Ward", 90), ("AdmitDate", 90), ("DischargeDate", 100)]));
            v
        }
        C::PatientInformation => pat_info(c, cat, true),
        C::AccountModule => {
            let mut v = fs(cat, &[("Date", 65), ("Patient", 100), ("Prov", 40), ("Code", 46), ("Tth", 26), ("Description", 270), ("Charges", 60), ("Credits", 60), ("Balance", 60), ("Signed", 60), ("Abbr", 110)]);
            if c.clinics {
                v.extend(fs(cat, &[("Clinic", 50), ("ClinicDesc", 110)]));
            }
            v
        }
        C::RecallList => fs(cat, &[("Due Date", 75), ("Patient", 120), ("Age", 30), ("Type", 60), ("Interval", 50), ("#Remind", 55), ("LastRemind", 75), ("Contact", 120), ("Status", 130), ("Note", 215), ("BillingType", 100), ("WebSched", 100), ("Carrier Name", 100)]),
        C::ChartPatientInformation => {
            let mut v = chart_pat_info_start(c, cat);
            v.extend(fs(cat, &[("Premedicate", 0), ("Problems", 0), ("Med Urgent", 0), ("Medical Summary", 0), ("Service Notes", 0), ("Medications", 0), ("Allergies", 0), ("PatFields", 0), ("Birthdate", 0), ("City", 0), ("AskToArriveEarly", 0), ("Super Head", 0), ("Patient Portal", 0), ("Broken Appts", 0)]));
            if c.ehr {
                v.push(f("Tobacco Use", 0, cat));
            }
            v.extend(fs(cat, &[("Pat Restrictions", 0), ("Specialty", 0)]));
            v
        }
        C::ProcedureGroupNote => fs(cat, &[("Date", 67), ("Th", 27), ("Surf", 40), ("Description", 218), ("Stat", 25), ("Prov", 42), ("Amount", 48), ("Proc Code", 62)]),
        C::TreatmentPlanModule => fs(cat, &[("Done", 50), ("Priority", 50), ("Tth", 40), ("Surf", 45), ("Code", 50), ("Sub", 28), ("Description", 202), ("Fee", 50), ("Allowed", 50), ("Pri Ins", 50), ("Sec Ins", 50), ("DPlan", 50), ("Discount", 55), ("Pat", 50), ("Prognosis", 60), ("Dx", 28), ("Abbr", 110), ("Tax Est", 50), ("Prov", 50), ("DateTP", 65), ("Clinic", 50), ("Appt", 35), ("Cat% UCR", 65)]),
        C::AppointmentBubble => fs(cat, &[("Patient Name", 0), ("Patient Picture", 0), ("Appt Day", 0), ("Appt Date", 0), ("Appt Time", 0), ("Appt Length", 0), ("Provider", 0), ("Production", 0), ("Net Production", 0), ("Confirmed", 0), ("ASAP", 0), ("Med Flag", 0), ("Med Note", 0), ("Lab", 0), ("Procedures", 0), ("Note", 0), ("Horizontal Line", 0), ("PatNum", 0), ("ChartNum", 0), ("Billing Type", 0), ("Age", 0), ("Home Phone", 0), ("Work Phone", 0), ("Wireless Phone", 0), ("Contact Methods", 0), ("Insurance", 0), ("Insurance Color", 0), ("Address Note", 0), ("Fam Note", 0), ("Appt Mod Note", 0), ("ReferralFrom", 0), ("ReferralTo", 0), ("Referral From With Phone", 0), ("Referral To With Phone", 0), ("Language", 0), ("Email", 0), ("Discount Plan", 0), ("Estimated Patient Portion", 0), ("CareCredit Status", 0), ("Verify Insurance", 0)]),
        C::AccountPatientInformation => fs(cat, &[("Billing Type", 0), ("PatFields", 0)]),
        C::StatementMainGrid => statement(cat, &[("date", "Date", 75), ("prov", "Prov", 60), ("patient", "Patient", 100), ("ProcCode", "Code", 45), ("tth", "Tooth", 45), ("description", "Description", 275), ("charges", "Charges", 60), ("credits", "Credits", 60), ("invoiceNum", "Invoice#", 60), ("balance", "Balance", 60)]),
        C::FamilyRecallGrid => fs(cat, &[("Type", 90), ("Due Date", 80), ("Sched Date", 80), ("Notes", 255), ("Previous Date", 90), ("Interval", 80)]),
        C::AppointmentEdit => {
            let mut v = appt_edit(c, cat);
            v.extend(fs(cat, &[("Description", 255), ("Fee", 70), ("Abbreviation", 80), ("Layman's Term", 100)]));
            v
        }
        C::PlannedAppointmentEdit => {
            let mut v = appt_edit(c, cat);
            v.extend(fs(cat, &[("Description", 275), ("Fee", 60), ("Abbreviation", 80)]));
            v
        }
        C::OutstandingInsReport => {
            let mut v = outstanding_ins(c, cat);
            v.extend(fs(cat, &[("GroupNum", 60), ("GroupName", 100), ("SubName", 120), ("SubDOB", 65), ("SubID", 65), ("PatDOB", 65)]));
            v
        }
        C::CEMTSearchPatients => fs(cat, &[("Conn", 167), ("PatNum", 64), ("LName", 94), ("FName", 94), ("SSN", 94), ("PatStatus", 60), ("Age", 40), ("City", 80), ("State", 40), ("Address", 167), ("Hm Phone", 94), ("Email", 190), ("ChartNum", 70), ("Country", 60), ("MI", 25), ("Pref Name", 60), ("Wk Phone", 94), ("Bill Type", 90), ("Pri Prov", 85), ("Birthdate", 70), ("Site", 90), ("Clinic", 90), ("Wireless Ph", 94), ("Sec Prov", 85), ("LastVisit", 70), ("NextVisit", 70)]),
        C::ArManagerUnsentGrid | C::ArManagerExcludedGrid => {
            let mut v = ar_unsent(c, cat);
            v.extend(fs(cat, &[("Last Proc", 65), ("Date Bal Began", 95), ("Days Bal Began", 95)]));
            v
        }
        C::ArManagerSentGrid => {
            let mut v = ar_sent(c, cat);
            v.extend(fs(cat, &[("Last Proc", 65), ("Date Bal Began", 95), ("Days Bal Began", 95)]));
            v
        }
        C::LimitedCustomStatement => fs(cat, &[("Date", 65), ("Patient", 100), ("Guarantor", 100), ("Prov", 40), ("Clinic", 50), ("Code", 46), ("Tth", 26), ("Description", 270), ("Charges", 60), ("Credits", 60), ("Signed", 60), ("Abbr", 110)]),
        C::SuperFamilyGridCols => super_family(c, cat),
        _ => vec![],
    }
}

/// FormDisplayFields.DisplayFieldComparer.
fn same(a: &DisplayField, b: &DisplayField) -> bool {
    let mut r = a.internal_name == b.internal_name;
    if a.internal_name.is_empty() || b.internal_name.is_empty() {
        r = r && a.description == b.description;
    }
    r
}

/// DisplayFieldCategory descriptions ([Description] attributes).
pub fn category_description(cat: DisplayFieldCategory) -> &'static str {
    use DisplayFieldCategory as C;
    match cat {
        C::PatientSelect => "Patient Select",
        C::PatientInformation => "Patient Information",
        C::AccountModule => "Account Module",
        C::RecallList => "Recall List",
        C::ChartPatientInformation => "Chart Patient Information",
        C::ProcedureGroupNote => "Procedure Group Note",
        C::TreatmentPlanModule => "Treatment Plan Module",
        C::OrthoChart => "Ortho Chart",
        C::AppointmentBubble => "Appointment Bubble",
        C::AccountPatientInformation => "Account Patient Information",
        C::StatementMainGrid => "Statement Main Grid",
        C::FamilyRecallGrid => "Family Recall Grid",
        C::AppointmentEdit => "Appointment Edit",
        C::PlannedAppointmentEdit => "Planned Appointment Edit",
        C::OutstandingInsReport => "Outstanding Ins Report",
        C::CEMTSearchPatients => "Patient Search",
        C::ArManagerSentGrid => "A/R Manager Sent Grid",
        C::ArManagerUnsentGrid => "A/R Manager Unsent Grid",
        C::ArManagerExcludedGrid => "A/R Manager Excluded Grid",
        C::LimitedCustomStatement => "Limited Custom Statement",
        C::SuperFamilyGridCols => "SuperFamily Grid Columns",
        _ => "None",
    }
}

/// The fields window (FormDisplayFields) for one category.
#[derive(Clone, Debug)]
pub struct FieldsWindow {
    pub category: DisplayFieldCategory,
    pub ctx: FieldsCtx,
    pub showing: Vec<DisplayField>,
    pub available: Vec<DisplayField>,
    pub changed: bool,
}

impl FieldsWindow {
    /// labelCategory: the enum's name.
    pub fn label(&self) -> &'static str {
        self.category.name()
    }

    /// FillGrids: the available list is every field that is not showing.
    pub fn fill(&mut self) {
        let mut avail: Vec<DisplayField> = vec![];
        for a in available_list(self.category, &self.ctx) {
            if self.showing.iter().any(|s| same(&a, s)) || avail.iter().any(|x| same(&a, x)) {
                continue;
            }
            avail.push(a);
        }
        self.available = avail;
    }

    /// The grid: FieldName, New Descript, Width.
    pub fn rows(&self) -> Vec<[String; 3]> {
        self.showing
            .iter()
            .map(|d| {
                let text = if d.description_override.trim().is_empty() { d.description.clone() } else { d.description_override.clone() };
                [d.internal_name.clone(), text, d.column_width.to_string()]
            })
            .collect()
    }

    /// The list on the right.
    pub fn available_texts(&self) -> Vec<String> {
        self.available
            .iter()
            .map(|d| {
                if self.category == DisplayFieldCategory::SuperFamilyGridCols && !d.description.trim().is_empty() {
                    format!("{}, {}", d.description, d.column_width)
                } else {
                    format!("{}, {}", d.internal_name, d.column_width)
                }
            })
            .collect()
    }

    /// Set to Default.
    pub fn set_default(&mut self) {
        self.showing = default_list(self.category, &self.ctx);
        self.fill();
        self.changed = true;
    }

    /// The left arrow: the selected available fields go to the end of the grid.
    pub fn add(&mut self, selected: &[usize]) -> Result<()> {
        if selected.is_empty() {
            return fail("Please select an item in the list on the right first.");
        }
        let mut sel = selected.to_vec();
        sel.sort_unstable();
        for i in sel {
            if let Some(d) = self.available.get(i) {
                self.showing.push(d.clone());
            }
        }
        self.changed = true;
        self.fill();
        Ok(())
    }

    /// The right arrow: the selected grid rows go back to the list.
    pub fn remove(&mut self, selected: &[usize]) -> Result<()> {
        if selected.is_empty() {
            return fail("Please select an item in the grid on the left first.");
        }
        let mut sel = selected.to_vec();
        sel.sort_unstable();
        for &i in sel.iter().rev() {
            if i < self.showing.len() {
                self.showing.remove(i);
            }
        }
        self.fill();
        self.changed = true;
        Ok(())
    }

    /// Up: the new selection, or the same when the first row is selected.
    pub fn up(&mut self, selected: &[usize]) -> Result<Vec<usize>> {
        if selected.is_empty() {
            return fail("Please select an item in the grid first.");
        }
        let mut sel = selected.to_vec();
        sel.sort_unstable();
        if sel[0] == 0 {
            return Ok(sel);
        }
        for &i in &sel {
            self.showing.swap(i - 1, i);
        }
        self.fill();
        self.changed = true;
        Ok(sel.iter().map(|i| i - 1).collect())
    }

    /// Down.
    pub fn down(&mut self, selected: &[usize]) -> Result<Vec<usize>> {
        if selected.is_empty() {
            return fail("Please select an item in the grid first.");
        }
        let mut sel = selected.to_vec();
        sel.sort_unstable();
        if *sel.last().unwrap() + 1 >= self.showing.len() {
            return Ok(sel);
        }
        for &i in sel.iter().rev() {
            self.showing.swap(i, i + 1);
        }
        self.fill();
        self.changed = true;
        Ok(sel.iter().map(|i| i + 1).collect())
    }

    /// The field window's Save (FormDisplayFieldEdit): the width must be 1 to 2000.
    pub fn edit(&mut self, row: usize, description: &str, description_override: &str, width: &str) -> Result<()> {
        let w = match width.trim().parse::<i64>() {
            Ok(w) if (1..=2000).contains(&w) => w as i32,
            _ => return fail("Please fix data entry errors first."),
        };
        let Some(d) = self.showing.get_mut(row) else { return Ok(()) };
        d.description = description.into();
        d.description_override = description_override.into();
        d.column_width = w;
        self.fill();
        self.changed = true;
        Ok(())
    }

    /// Whether the field window shows Description Override and makes Description read only: a SuperFamily patient
    /// field.
    pub fn is_pat_field(&self, row: usize) -> bool {
        self.category == DisplayFieldCategory::SuperFamilyGridCols && self.showing.get(row).is_some_and(|d| d.internal_name.is_empty())
    }

    fn duplicate_descriptions(&self) -> bool {
        let mut seen: Vec<&str> = vec![];
        for d in &self.showing {
            if d.description.is_empty() {
                continue;
            }
            if self.showing.iter().any(|x| x.internal_name == d.description) || seen.contains(&d.description.as_str()) {
                return true;
            }
            seen.push(&d.description);
        }
        false
    }
}

impl Session {
    pub fn display_fields_ctx(&mut self) -> Result<FieldsCtx> {
        let prefs: HashMap<String, String> = self.db.select::<Pref>("", ())?.into_iter().map(|p| (p.pref_name, p.value_string)).collect();
        let clinics_enabled = crate::clinics::enabled(&mut self.db)?;
        let b = |n: &str| prefs.get(n).is_some_and(|v| v == "1");
        let ecw = self
            .db
            .rows(
                "SELECT pp.PropertyValue FROM program p INNER JOIN programproperty pp ON pp.ProgramNum = p.ProgramNum \
                 WHERE p.ProgName = 'eClinicalWorks' AND p.Enabled = 1 AND pp.PropertyDesc = 'eClinicalWorksMode' ORDER BY pp.ProgramPropertyNum LIMIT 1",
                (),
            )?
            .first()
            .map(|r| r[0].as_str())
            .is_some_and(|v| v == "0" || v == "2");
        let pat_fields = self.db.select::<PatFieldDef>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().map(|p| p.field_name).collect();
        Ok(FieldsCtx {
            distributor: b("DistributorKey"),
            dock_phone: b("DockPhonePanelShow"),
            hide_hospitals: b("EasyHideHospitals"),
            ehr: b("ShowFeatureEhr"),
            clinics: clinics_enabled,
            medical: b("PracticeIsMedicalOnly"),
            ecw_tight_or_full: ecw,
            pat_fields,
        })
    }

    /// The menu item: Setup permission.
    pub fn display_fields_start(&mut self) -> Result<()> {
        self.require(EnumPermType::Setup)
    }

    /// The category list (FormDisplayFieldCategories): alphabetical by description, without None and the CEMT-only
    /// category. The ortho chart is listed under its first tab's name.
    pub fn display_field_categories(&mut self) -> Result<Vec<(DisplayFieldCategory, String)>> {
        let mut cats: Vec<DisplayFieldCategory> = (1..=21).map(DisplayFieldCategory).collect();
        cats.sort_by_key(|c| category_description(*c));
        let tab = self.db.select::<OrthoChartTab>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().next().map(|t| t.tab_name);
        Ok(cats
            .into_iter()
            .filter(|c| *c != DisplayFieldCategory::CEMTSearchPatients)
            .map(|c| {
                let text = if c == DisplayFieldCategory::OrthoChart { tab.clone().unwrap_or_default() } else { category_description(c).to_string() };
                (c, text)
            })
            .collect())
    }

    /// DisplayFields.GetForCategory: the saved rows, or the default list.
    pub fn display_fields_for(&mut self, cat: DisplayFieldCategory, ctx: &FieldsCtx) -> Result<Vec<DisplayField>> {
        let rows = self.db.select::<DisplayField>("WHERE Category = ? ORDER BY ItemOrder", (cat.0,))?;
        if rows.is_empty() {
            return Ok(default_list(cat, ctx));
        }
        Ok(rows)
    }

    /// Opens the fields window (FormDisplayFields_Load). Fields a turned-off feature hid are dropped (and the window
    /// counts as changed).
    pub fn display_fields_open(&mut self, cat: DisplayFieldCategory) -> Result<FieldsWindow> {
        let ctx = self.display_fields_ctx()?;
        let mut showing = self.display_fields_for(cat, &ctx)?;
        let mut changed = false;
        if cat == DisplayFieldCategory::ChartPatientInformation && !ctx.ehr && showing.iter().any(|x| x.internal_name == "Tobacco Use") {
            showing.retain(|x| x.internal_name != "Tobacco Use");
            changed = true;
        }
        if cat == DisplayFieldCategory::ChartPatientInformation && ctx.hide_hospitals && showing.iter().any(|x| x.internal_name == "Admit Date" || x.internal_name == "Discharge Date") {
            showing.retain(|x| x.internal_name != "Admit Date" && x.internal_name != "Discharge Date");
            changed = true;
        }
        let mut w = FieldsWindow { category: cat, ctx, showing, available: vec![], changed };
        w.fill();
        Ok(w)
    }

    /// Save: duplicate descriptions are refused; unchanged saves nothing; otherwise the category's rows are replaced
    /// (none when the list is the default) and the DisplayFields signal goes out.
    pub fn display_fields_save(&mut self, w: &mut FieldsWindow) -> Result<()> {
        if w.duplicate_descriptions() {
            return fail("Display Fields cannot have duplicate descriptions or descriptions matching FieldName. Fix all entries before saving.");
        }
        if !w.changed {
            return Ok(());
        }
        let defaults = default_list(w.category, &w.ctx);
        let is_default = w.showing.len() == defaults.len()
            && w.showing.iter().zip(&defaults).all(|(s, d)| s.description.is_empty() && s.internal_name == d.internal_name && s.column_width == d.column_width);
        self.db.execute("DELETE FROM displayfield WHERE Category = ?", (w.category.0,))?;
        if !is_default {
            for (i, d) in w.showing.iter_mut().enumerate() {
                d.item_order = i as i32;
                self.db.insert(d)?;
            }
        }
        crate::setup_provs::signal(self, InvalidType::DisplayFields)
    }

    /// The category window closing: the menu's log entry.
    pub fn display_fields_close(&mut self) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Display Fields", 0)
    }
}
