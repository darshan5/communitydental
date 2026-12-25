//! The vital sign window (FormVitalsignEdit2014) from the medical window's Vital Signs grid: date, height, weight,
//! BMI with its over/underweight label and percentile, blood pressure, pulse, and the LOINC height and weight exam
//! codes, saved as 24.3 saves them.
use crate::patient_select::pin_date;
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate};

/// InterventionCodeSet, as far as the BMI uses it (AboveNormalWeight is 0, the window's starting value).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Intervention {
    #[default]
    AboveNormalWeight,
    BelowNormalWeight,
    Nutrition,
    None,
}

/// The window.
#[derive(Clone, Debug, Default)]
pub struct VitalEdit {
    pub v: Vitalsign,
    pub is_new: bool,
    pub birthdate: NaiveDate,
    pub gender: PatientGender,
    pub date: String,
    pub height: String,
    pub weight: String,
    pub bp_sys: String,
    pub bp_dia: String,
    pub pulse: String,
    /// AgeBeforeJanFirst: the year taken less the birth year less one (recomputed when the date box is left).
    pub age_before_jan_first: i32,
    /// The height and weight exam code combos: None, then the LOINC codes the loinc table has.
    pub height_codes: Vec<Loinc>,
    pub weight_codes: Vec<Loinc>,
    /// Selected index (0 is None).
    pub height_sel: usize,
    pub weight_sel: usize,
    /// The message 24.3 shows on load when the loinc table lacks the codes.
    pub loinc_notice: Option<String>,
    // What CalcBMI shows.
    pub bmi_text: String,
    pub weight_label: String,
    /// textBMIPercentile: blank until a BMI is worked out, then the percentile or -1.
    pub percentile_text: String,
    pub percentile_visible: bool,
    pub bmi_exam_code_text: String,
    pub percentile_code_text: String,
    pub intervention: Intervention,
    has_bmi_exam_loinc: bool,
    has_percentile_loinc: bool,
}

const LOINC_NOTICE: &str = "The LOINC table does not contain one or more codes used to report vitalsign exam statistics.  The LOINC table should be updated by running the Code System Importer tool found in Setup | Chart | EHR.";

/// Vitalsigns.CalcBMI.
pub fn calc_bmi(weight: f32, height: f32) -> f32 {
    if weight == 0.0 || height == 0.0 {
        return 0.0;
    }
    (weight * 703f32) / (height * height)
}

/// Vitalsigns.GetBMIInterventionCode.
pub fn bmi_intervention(bmi: f32, age_before_jan_first: i32) -> Intervention {
    if age_before_jan_first < 18 {
        return Intervention::Nutrition;
    }
    if age_before_jan_first < 65 {
        if bmi < 18.5 {
            return Intervention::BelowNormalWeight;
        }
        if bmi < 25.0 {
            return Intervention::None;
        }
        return Intervention::AboveNormalWeight;
    }
    if bmi < 23.0 {
        return Intervention::BelowNormalWeight;
    }
    if bmi < 30.0 {
        return Intervention::None;
    }
    Intervention::AboveNormalWeight
}

/// Vitalsigns.GetBMIPercentileUsingZScore.
fn percentile_from_z(z: f32) -> i32 {
    const P: [f32; 99] = [
        -2.325, -2.055, -1.885, -1.755, -1.645, -1.555, -1.475, -1.405, -1.345, -1.285, -1.225, -1.175, -1.125, -1.085, -1.035, -0.995, -0.955, -0.915, -0.875, -0.845, -0.805,
        -0.775, -0.735, -0.705, -0.675, -0.645, -0.615, -0.585, -0.555, -0.525, -0.495, -0.465, -0.435, -0.415, -0.385, -0.355, -0.335, -0.305, -0.275, -0.255, -0.225, -0.205,
        -0.175, -0.155, -0.125, -0.105, -0.075, -0.055, -0.025, -0.005, 0.025, 0.055, 0.075, 0.105, 0.125, 0.155, 0.175, 0.205, 0.225, 0.255, 0.275, 0.305, 0.335, 0.355, 0.385,
        0.415, 0.435, 0.465, 0.495, 0.525, 0.555, 0.585, 0.615, 0.645, 0.675, 0.705, 0.735, 0.775, 0.805, 0.845, 0.875, 0.915, 0.955, 0.995, 1.035, 1.085, 1.125, 1.175, 1.225,
        1.285, 1.345, 1.405, 1.475, 1.555, 1.645, 1.755, 1.885, 2.055, 2.325,
    ];
    for (i, p) in P.iter().enumerate() {
        if z < *p {
            return i as i32;
        }
    }
    // The 99th entry is float.MaxValue: any number below it.
    if z < f32::MAX {
        return 99;
    }
    -1
}

/// Vitalsigns.GetBMIPercentile: the age in months at the exam, the CDC's L, M and S for the gender, the z-score.
pub fn bmi_percentile(bmi: f32, birth: NaiveDate, gender: PatientGender, exam: Option<NaiveDate>) -> i32 {
    let Some(exam) = exam else { return -1 };
    if exam < birth || birth.year() < 1880 {
        return -1;
    }
    let mut years = exam.year() - birth.year();
    if exam.month() < birth.month() || (exam.month() == birth.month() && exam.day() < birth.day()) {
        years -= 1;
    }
    let mut months = exam.month() as i32 - birth.month() as i32;
    if birth.day() > exam.day() {
        months -= 1;
    }
    if months < 0 {
        months += 12;
    }
    months += years * 12;
    let g = match gender {
        PatientGender::Male => "m",
        PatientGender::Female => "f",
        _ => return -1,
    };
    let key = format!("{g}{months}");
    // 24.3 throws when the age has no entry; here there is no percentile.
    let Some((_, lms)) = crate::vitals_lms::LMS.iter().find(|(k, _)| *k == key) else { return -1 };
    let z = ((bmi / lms[1]).powf(lms[0]) - 1.0) / (lms[0] * lms[2]);
    percentile_from_z(z)
}

fn float_text(f: f32) -> String {
    format!("{f}")
}

impl Session {
    fn loincs_for(&mut self, codes: &str) -> Result<Vec<Loinc>> {
        let list: Vec<String> = codes.split(',').map(|c| format!("'{c}'")).collect();
        Ok(self.db.select(&format!("WHERE LoincCode IN({}) ", list.join(",")), ())?)
    }

    fn loinc_exists(&mut self, code: &str) -> Result<bool> {
        Ok(self.db.rows("SELECT COUNT(*) FROM loinc WHERE LoincCode = ?", (code.to_string(),))?[0][0].as_i64() > 0)
    }

    fn snomed_exists(&mut self, code: &str) -> Result<bool> {
        Ok(self.db.rows("SELECT COUNT(*) FROM snomed WHERE SnomedCode = ?", (code.to_string(),))?[0][0].as_i64() > 0)
    }

    /// The medical window's Add: a new vital sign dated today.
    pub fn vital_new(&mut self, pat_num: i64) -> Result<VitalEdit> {
        let v = Vitalsign { pat_num, date_taken: self.today(), ..Default::default() };
        self.vital_load(v, true)
    }

    /// A double-click on the Vital Signs grid.
    pub fn vital_open(&mut self, vitalsign_num: i64) -> Result<Option<VitalEdit>> {
        let Some(v) = self.db.select_one::<Vitalsign>(vitalsign_num)? else { return Ok(None) };
        Ok(Some(self.vital_load(v, false)?))
    }

    /// FormVitalsignEdit2014_Load.
    fn vital_load(&mut self, v: Vitalsign, is_new: bool) -> Result<VitalEdit> {
        let pat = self.db.select_one::<Patient>(v.pat_num)?.unwrap_or_default();
        let date = v.date_taken.format("%-m/%-d/%Y").to_string();
        let mut e = VitalEdit {
            is_new,
            birthdate: pat.birthdate,
            gender: pat.gender,
            age_before_jan_first: pin_date(&date).map_or(1, |d| d.year()) - pat.birthdate.year() - 1,
            pulse: if v.pulse != 0 { v.pulse.to_string() } else { String::new() },
            height: if v.height != 0.0 { float_text(v.height) } else { String::new() },
            weight: if v.weight != 0.0 { float_text(v.weight) } else { String::new() },
            bp_dia: if v.bp_diastolic != 0 { v.bp_diastolic.to_string() } else { String::new() },
            bp_sys: if v.bp_systolic != 0 { v.bp_systolic.to_string() } else { String::new() },
            date,
            has_bmi_exam_loinc: self.loinc_exists("39156-5")?,
            has_percentile_loinc: self.loinc_exists("59576-9")?,
            ..Default::default()
        };
        self.vital_calc(&mut e);
        // FillBMICodeLists.
        let bmi = self.loincs_for("59574-4,59575-1,59576-9")?;
        e.height_codes = self.loincs_for("8302-2,3137-7,3138-5,8306-3,8307-1,8308-9")?;
        e.weight_codes = self.loincs_for("29463-7,18833-4,3141-9,3142-7,8350-1,8351-9")?;
        if bmi.len() < 3 || e.height_codes.len() < 6 || e.weight_codes.len() < 6 {
            e.loinc_notice = Some(LOINC_NOTICE.into());
        }
        e.percentile_code_text = v.bmi_exam_code.clone();
        // The first code is picked, or the one the vital sign has.
        for (i, l) in e.height_codes.iter().enumerate() {
            if i == 0 || v.height_exam_code == l.loinc_code {
                e.height_sel = i + 1;
            }
        }
        for (i, l) in e.weight_codes.iter().enumerate() {
            if i == 0 || v.weight_exam_code == l.loinc_code {
                e.weight_sel = i + 1;
            }
        }
        e.v = v;
        Ok(e)
    }

    /// A combo item's text: the long common name, or the short name when the long one doesn't fit.
    pub fn vital_code_text(l: &Loinc) -> String {
        if l.name_short.is_empty() || l.name_long_common.chars().count() < 30 {
            l.name_long_common.clone()
        } else {
            l.name_short.clone()
        }
    }

    /// textDateTaken_Leave: the age before January first again, then CalcBMI.
    pub fn vital_date_left(&mut self, e: &mut VitalEdit) {
        e.age_before_jan_first = pin_date(&e.date).map_or(1, |d| d.year()) - e.birthdate.year() - 1;
        self.vital_calc(e);
    }

    /// CalcBMI (run when the height or the weight changes).
    pub fn vital_calc(&mut self, e: &mut VitalEdit) {
        e.weight_label.clear();
        let (Ok(height), Ok(weight)) = (e.height.trim().parse::<f32>(), e.weight.trim().parse::<f32>()) else {
            e.bmi_exam_code_text.clear();
            return;
        };
        if height <= 0.0 || weight <= 0.0 {
            e.bmi_exam_code_text.clear();
            return;
        }
        let bmi = calc_bmi(weight, height);
        e.bmi_text = crate::report_daily::num_fmt(bmi as f64, 1);
        e.intervention = bmi_intervention(bmi, e.age_before_jan_first);
        e.weight_label = match e.intervention {
            Intervention::BelowNormalWeight => "Underweight".into(),
            Intervention::AboveNormalWeight => "Overweight".into(),
            _ => String::new(),
        };
        let mut pct = -1;
        if e.age_before_jan_first < 17 && e.age_before_jan_first > 2 {
            pct = bmi_percentile(bmi, e.birthdate, e.gender, pin_date(&e.date));
        }
        e.percentile_text = pct.to_string();
        e.percentile_visible = pct > -1;
        if pct > -1 && e.has_percentile_loinc {
            e.percentile_code_text = "LOINC 59576-9".into();
        }
        if e.has_bmi_exam_loinc {
            e.bmi_exam_code_text = "LOINC 39156-5".into();
        }
    }

    /// The blood pressure exam code texts beside the boxes (textBPs/textBPd TextChanged).
    pub fn vital_bp_code(&mut self, text: &str, code: &str) -> String {
        if text == "0" || text.trim().parse::<i32>().is_err() {
            return String::new();
        }
        if self.loinc_exists(code).unwrap_or(false) { format!("LOINC {code}") } else { String::new() }
    }

    /// butSave: the checks in 24.3's order, then SetFields and the weight code; inserted or updated.
    pub fn vital_save(&mut self, e: &mut VitalEdit) -> Result<()> {
        if e.date.is_empty() {
            return fail("Please enter a date.");
        }
        let Some(date) = pin_date(&e.date).filter(|d| d.year() > 1) else { return fail("Please fix date first.") };
        if date < e.birthdate {
            return fail("Exam date cannot be before the patient's birthdate.");
        }
        let num_f = |t: &str, msg: &str| -> Result<f32> {
            if t.is_empty() {
                return Ok(0.0);
            }
            match t.trim().parse::<f32>() {
                Ok(f) if f >= 0.0 => Ok(f),
                _ => fail(msg),
            }
        };
        let height = num_f(&e.height, "Please fix height first.")?;
        let weight = num_f(&e.weight, "Please fix weight first.")?;
        let parse_i = |t: &str| -> std::result::Result<i32, ()> { if t.is_empty() { Ok(0) } else { t.trim().parse::<i32>().map_err(|_| ()) } };
        let (Ok(bp_sys), Ok(bp_dia)) = (parse_i(&e.bp_sys), parse_i(&e.bp_dia)) else { return fail("Please fix BP first.") };
        if bp_sys < 0 || bp_dia < 0 {
            return fail("Please fix BP first.");
        }
        let Ok(pulse) = parse_i(&e.pulse) else { return fail("Please fix Pulse first.") };
        if pulse < 0 {
            return fail("Please fix Pulse first.");
        }
        // The combos' "None" is a blank code (LoincNum 0), which leaves the vital sign's code as it is; only no selection
        // at all is refused.
        let pick = |sel: usize, list: &[Loinc]| -> Option<Loinc> { if sel == 0 { Some(Loinc::default()) } else { list.get(sel - 1).cloned() } };
        let Some(hcode) = pick(e.height_sel, &e.height_codes) else { return fail("Please select Height code first.") };
        let Some(wcode) = pick(e.weight_sel, &e.weight_codes) else { return fail("Please select Weight code first.") };
        // Vitalsigns.SetFields.
        let v = &mut e.v;
        v.date_taken = date;
        v.pulse = pulse;
        v.height = height;
        v.weight = weight;
        v.bp_diastolic = bp_dia;
        v.bp_systolic = bp_sys;
        // PIn.Int of the percentile box: blank (no BMI worked out yet) is 0.
        let pct: i32 = e.percentile_text.trim().parse().unwrap_or(0);
        v.bmi_percentile = pct;
        v.bmi_exam_code = if pct > -1 && e.has_percentile_loinc { "59576-9".into() } else { String::new() };
        if hcode.loinc_num != 0 {
            v.height_exam_code = hcode.loinc_code.clone();
        }
        if wcode.loinc_num != 0 {
            v.weight_exam_code = wcode.loinc_code.clone();
        }
        // Vitalsigns.SetWeightCodes.
        v.weight_code = match e.intervention {
            Intervention::AboveNormalWeight if self.snomed_exists("238131007")? => "238131007".into(),
            Intervention::BelowNormalWeight if self.snomed_exists("248342006")? => "248342006".into(),
            _ => String::new(),
        };
        // The pregnancy diagnosis and "not performed" reason aren't built: the vital sign keeps the ones it has.
        if e.is_new {
            let mut n = e.v.clone();
            self.db.insert(&mut n)?;
            e.v = n;
            e.is_new = false;
        } else {
            let old = self.db.select_one::<Vitalsign>(e.v.vitalsign_num)?.unwrap_or_default();
            let cur = e.v.clone();
            self.db.update(&cur, &old)?;
        }
        Ok(())
    }

    /// butDelete after "Delete?" (a new vital sign just closes): its "not performed" row, then the vital sign.
    pub fn vital_delete(&mut self, e: &VitalEdit) -> Result<()> {
        if e.is_new {
            return Ok(());
        }
        if e.v.ehr_not_performed_num != 0 {
            self.db.execute("DELETE FROM ehrnotperformed WHERE EhrNotPerformedNum = ?", (e.v.ehr_not_performed_num,))?;
        }
        self.db.execute("DELETE FROM vitalsign WHERE VitalsignNum = ?", (e.v.vitalsign_num,))?;
        Ok(())
    }
}
