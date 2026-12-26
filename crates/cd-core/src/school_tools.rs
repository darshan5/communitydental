//! Tools > Certifications (FormCertifications, FormCertEmployee, FormCertificationSetup, FormCertificationEdit) and
//! Tools > Evaluations (FormEvaluations, FormEvaluationEdit, FormEvaluationDefs, FormEvaluationDefEdit,
//! FormEvaluationCriterionDefEdit), with the business calls they use (Certs, CertEmployees, Evaluations,
//! EvaluationDefs, EvaluationCriterions, EvaluationCriterionDefs, GradingScales, GradingScaleItems).
use crate::format::{parse_short_date, short_date_raw};
use crate::grid::{cells, Grid};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::NaiveDate;
use std::collections::HashMap;

/// float.ToString() of .NET Framework: up to 7 significant digits ("G"), scientific below 1E-05 and from 1E+07.
pub fn f32_text(v: f32) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v.is_nan() { "NaN".into() } else if v.is_infinite() { if v > 0.0 { "Infinity".into() } else { "-Infinity".into() } } else { "0".into() };
    }
    let e = format!("{:.6e}", v);
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap_or(0);
    let neg = mant.starts_with('-');
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let sign = if neg { "-" } else { "" };
    if !(-4..7).contains(&exp) {
        let m = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits.to_string() };
        return format!("{sign}{m}E{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let s = if exp >= 0 {
        let int_len = exp as usize + 1;
        if digits.len() <= int_len {
            format!("{}{}", digits, "0".repeat(int_len - digits.len()))
        } else {
            format!("{}.{}", &digits[..int_len], &digits[int_len..])
        }
    } else {
        format!("0.{}{}", "0".repeat((-exp - 1) as usize), digits)
    };
    format!("{sign}{s}")
}

/// float.TryParse for en-US (leading/trailing white space, thousands separators allowed).
pub fn parse_f32(text: &str) -> Option<f32> {
    let t = text.trim().replace(',', "");
    if t.is_empty() {
        return None;
    }
    t.parse::<f32>().ok()
}

/// Provider.GetLongDesc: "ProvNum- LName, FName" while dental schools show, else "Abbr- LName, FName"; " (hidden)".
pub fn prov_long_desc(p: &Provider, hide_schools: bool) -> String {
    if p.prov_num == 0 {
        return p.abbr.clone();
    }
    let mut s = if hide_schools { format!("{}- {}, {}", p.abbr, p.l_name, p.f_name) } else { format!("{}- {}, {}", p.prov_num, p.l_name, p.f_name) };
    if p.is_hidden {
        s += " (hidden)";
    }
    s
}

// ---------------------------------------------------------------------------------------------------------------
// Certifications
// ---------------------------------------------------------------------------------------------------------------

/// What FormCertifications loads.
#[derive(Clone, Debug, Default)]
pub struct CertData {
    /// Employees.GetDeepCopy (IsHidden, FName, LName) without " Escalate As Needed".
    pub employees: Vec<Employee>,
    /// The supervisors for the Reports To box (after "Any"), ordered by FName.
    pub supervisors: Vec<Employee>,
    /// Defs.GetDefsForCategory(CertificationCategories, true).
    pub defs: Vec<Def>,
    /// Certs.GetAll(true).
    pub certs: Vec<Cert>,
}

impl CertData {
    /// The employee list for the "Any" supervisor: not hidden.
    pub fn employees_shown(&self) -> Vec<&Employee> {
        self.employees.iter().filter(|e| !e.is_hidden).collect()
    }

    /// comboSupervisor_SelectionChangeCommitted: the supervisor's not hidden reports.
    pub fn employees_for_supervisor(&self, sup: i64) -> Vec<&Employee> {
        self.employees.iter().filter(|e| e.reports_to == sup && !e.is_hidden).collect()
    }

    /// textEmpSearch_KeyUp: first names starting with the text (lower case), not hidden.
    pub fn employees_search(&self, text: &str) -> Vec<&Employee> {
        let t = text.to_lowercase();
        self.employees.iter().filter(|e| e.f_name.to_lowercase().starts_with(&t) && !e.is_hidden).collect()
    }

    fn def(&self, num: i64) -> Option<&Def> {
        self.defs.iter().find(|d| d.def_num == num)
    }

    /// GetCertsForCategories: not hidden certs of the selected categories (all when All), by category order then
    /// cert order.
    pub fn certs_for_categories(&self, all: bool, selected: &[i64]) -> Vec<Cert> {
        let defs: Vec<&Def> = if all { self.defs.iter().collect() } else { self.defs.iter().filter(|d| selected.contains(&d.def_num)).collect() };
        let mut v: Vec<Cert> = self.certs.iter().filter(|c| !c.is_hidden && defs.iter().any(|d| d.def_num == c.cert_category_num)).cloned().collect();
        v.sort_by_key(|c| (defs.iter().find(|d| d.def_num == c.cert_category_num).map_or(0, |d| d.item_order), c.item_order));
        v
    }

    fn cat_ok(all: bool, selected: &[i64], def: i64) -> bool {
        all || selected.contains(&def)
    }

    /// FillGrid for "By Category": by completion date (Sort by Date checked, Incomplete unchecked) or by category
    /// and cert order. `ces` is the selected employee's CertEmployees.GetAllForEmployee (empty when none).
    pub fn grid_by_category(&self, ces: &[CertEmployee], all: bool, selected: &[i64], incomplete: bool, sort_date: bool) -> Grid {
        let mut g = Grid::new("", &[("Category", 80.0), ("Certification", 175.0), ("Wiki Page", 175.0), ("Date", 65.0), ("Note", 207.0)]);
        let mut ces: Vec<&CertEmployee> = ces.iter().collect();
        ces.sort_by_key(|c| c.date_completed);
        let find = |num: i64| ces.iter().find(|c| c.cert_num == num).copied();
        let mut last = String::new();
        let mut push = |g: &mut Grid, cat_name: &str, c: &Cert, ce: Option<&CertEmployee>| {
            let first = if last == cat_name { String::new() } else { last = cat_name.to_string(); cat_name.to_string() };
            let (d, n) = ce.map_or((String::new(), String::new()), |e| (short_date_raw(e.date_completed), e.note.clone()));
            let r = g.add(cells([first, c.description.clone(), c.wiki_page_link.clone(), d, n]));
            r.key = c.cert_num;
        };
        if sort_date && !incomplete {
            let mut list: Vec<&Cert> = self.certs.iter().filter(|c| !c.is_hidden && self.def(c.cert_category_num).is_some()).collect();
            // OrderByDescending(date completed, min when none), ThenBy(category order), ThenBy(cert order); stable.
            list.sort_by(|a, b| {
                let da = find(a.cert_num).map_or(NaiveDate::MIN, |e| e.date_completed);
                let db = find(b.cert_num).map_or(NaiveDate::MIN, |e| e.date_completed);
                db.cmp(&da)
                    .then(self.def(a.cert_category_num).map_or(0, |d| d.item_order).cmp(&self.def(b.cert_category_num).map_or(0, |d| d.item_order)))
                    .then(a.item_order.cmp(&b.item_order))
            });
            for c in list {
                let def = self.def(c.cert_category_num).unwrap();
                if !Self::cat_ok(all, selected, def.def_num) {
                    continue;
                }
                push(&mut g, &def.item_name.clone(), c, find(c.cert_num));
            }
        } else {
            for def in &self.defs {
                let mut list: Vec<&Cert> = self.certs.iter().filter(|c| c.cert_category_num == def.def_num && !c.is_hidden).collect();
                list.sort_by_key(|c| c.item_order);
                for c in list {
                    let ce = find(c.cert_num);
                    if incomplete && ce.is_some() {
                        continue;
                    }
                    if !Self::cat_ok(all, selected, def.def_num) {
                        continue;
                    }
                    push(&mut g, &def.item_name, c, ce);
                }
            }
        }
        g
    }

    /// FillGridByCertComplete: the selected cert's completions (CertEmployees.GetAllForCert), by date descending or
    /// by employee first name; hidden certs and hidden employees skipped.
    pub fn grid_by_cert(&self, cert: Option<&Cert>, ces: &[CertEmployee], sort_date: bool) -> Grid {
        let mut g = Grid::new("", &[("Certification", 175.0), ("Wiki Page", 175.0), ("Employee", 120.0), ("Date", 65.0), ("Note", 167.0)]);
        let Some(cert) = cert else { return g };
        let emp = |n: i64| self.employees.iter().find(|e| e.employee_num == n);
        let mut ces: Vec<&CertEmployee> = ces.iter().collect();
        if sort_date {
            ces.sort_by(|a, b| b.date_completed.cmp(&a.date_completed));
        } else {
            ces.sort_by(|a, b| culture_cmp(&emp(a.employee_num).map_or(String::new(), |e| e.f_name.clone()), &emp(b.employee_num).map_or(String::new(), |e| e.f_name.clone())));
        }
        let mut last = String::new();
        for ce in ces {
            let Some(e) = emp(ce.employee_num) else { continue };
            if cert.is_hidden || e.is_hidden {
                continue;
            }
            let (c1, c2) = if last == cert.description { (String::new(), String::new()) } else { last = cert.description.clone(); (cert.description.clone(), cert.wiki_page_link.clone()) };
            g.add(cells([c1, c2, format!("{} {}", e.f_name, e.l_name), short_date_raw(ce.date_completed), ce.note.clone()]));
        }
        g
    }
}

/// String.Compare under the en-US culture for plain names: case is a tie breaker after letters.
pub fn culture_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}

/// The edit window of one completion (FormCertEmployee).
#[derive(Clone, Debug, Default)]
pub struct CertEmpWin {
    pub ce: CertEmployee,
    pub is_new: bool,
    pub employee: String,
    pub cert: String,
    pub category: String,
    pub cert_num: i64,
    pub employee_num: i64,
    pub date: String,
    pub note: String,
}

/// The certification edit window (FormCertificationEdit).
#[derive(Clone, Debug, Default)]
pub struct CertEditWin {
    pub cert: Cert,
    pub is_new: bool,
    pub description: String,
    pub wiki: String,
    pub hidden: bool,
    /// Defs.GetDefsForCategory(CertificationCategories) (short list) and the selected index (-1 for none).
    pub defs: Vec<Def>,
    pub sel: i32,
}

impl Session {
    /// FormCertifications_Load.
    pub fn cert_load(&mut self) -> Result<CertData> {
        let all = self.db.select::<Employee>("ORDER BY IsHidden,FName,LName", ())?;
        let mut employees = all.clone();
        if let Some(i) = employees.iter().position(|e| e.f_name == " Escalate As Needed") {
            employees.remove(i);
        }
        let mut supervisors: Vec<Employee> = vec![];
        for e in &employees {
            if e.reports_to == 0 || supervisors.iter().any(|s| s.employee_num == e.reports_to) {
                continue;
            }
            if let Some(s) = all.iter().find(|x| x.employee_num == e.reports_to) {
                supervisors.push(s.clone());
            }
        }
        supervisors.sort_by(|a, b| culture_cmp(&a.f_name, &b.f_name));
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::CertificationCategories.0,))?;
        let certs = self.cert_all()?;
        Ok(CertData { employees, supervisors, defs, certs })
    }

    /// Certs.GetAll(true).
    pub fn cert_all(&mut self) -> Result<Vec<Cert>> {
        Ok(self.db.select::<Cert>("ORDER BY ItemOrder", ())?)
    }

    /// CertEmployees.GetAllForEmployee.
    pub fn cert_emps_for_employee(&mut self, emp: i64) -> Result<Vec<CertEmployee>> {
        Ok(self.db.select::<CertEmployee>("WHERE EmployeeNum = ?", (emp,))?)
    }

    /// CertEmployees.GetAllForCert.
    pub fn cert_emps_for_cert(&mut self, cert: i64) -> Result<Vec<CertEmployee>> {
        Ok(self.db.select::<CertEmployee>("WHERE CertNum = ?", (cert,))?)
    }

    /// gridMain_CellDoubleClick: the permission, the employee check, then the completion window (new when none).
    pub fn cert_emp_open(&mut self, cert_num: i64, employee: Option<i64>) -> Result<CertEmpWin> {
        self.require(EnumPermType::CertificationEmployee)?;
        let Some(emp) = employee else { return fail("Please select an Employee first.") };
        let cert = self.db.select_one::<Cert>(cert_num)?.unwrap_or_default();
        let e = self.db.select_one::<Employee>(emp)?.unwrap_or_default();
        let category = self.db.select_one::<Def>(cert.cert_category_num)?.map_or(String::new(), |d| d.item_name);
        let found = self.db.select::<CertEmployee>("WHERE CertNum = ? AND EmployeeNum = ?", (cert.cert_num, emp))?.into_iter().next();
        let mut w = CertEmpWin {
            employee: format!("{} {}", e.f_name, e.l_name),
            cert: cert.description.clone(),
            category,
            cert_num: cert.cert_num,
            employee_num: emp,
            ..Default::default()
        };
        match found {
            Some(ce) => {
                w.date = short_date_raw(ce.date_completed);
                w.note = ce.note.clone();
                w.ce = ce;
            }
            None => w.is_new = true,
        }
        Ok(w)
    }

    /// FormCertEmployee butSave_Click.
    pub fn cert_emp_save(&mut self, w: &CertEmpWin) -> Result<i64> {
        let Some(d) = (if w.date.trim().is_empty() { None } else { parse_short_date(&w.date) }) else { return fail("Please enter a valid date.") };
        if d > self.today() {
            return fail("Date can not be greater than today.");
        }
        let mut ce = w.ce.clone();
        ce.date_completed = d;
        ce.note = w.note.clone();
        ce.user_num = self.user.user_num;
        if w.is_new {
            ce.cert_num = w.cert_num;
            ce.employee_num = w.employee_num;
            self.db.insert(&mut ce)?;
        } else {
            self.db.update(&ce, &w.ce)?;
        }
        Ok(ce.cert_employee_num)
    }

    /// FormCertEmployee butDelete_Click (after OK to "Delete Certification Completion?").
    pub fn cert_emp_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM certemployee WHERE CertEmployeeNum = ?", (num,))?;
        Ok(())
    }

    /// FormCertificationSetup FillGrid: the category's certs (Certs.GetAllForCategory), each ItemOrder repaired to its
    /// row index.
    pub fn cert_setup_fill(&mut self, cat: i64) -> Result<(Vec<Cert>, Grid)> {
        let mut list = self.db.select::<Cert>("WHERE CertCategoryNum = ? ORDER BY ItemOrder", (cat,))?;
        let mut g = Grid::new("", &[("Certification", 260.0), ("WikiPage", 260.0), ("Hidden", 66.0)]);
        for (i, c) in list.iter_mut().enumerate() {
            if c.item_order != i as i32 {
                let old = c.clone();
                c.item_order = i as i32;
                self.db.update(c, &old)?;
            }
            g.add(cells([c.description.clone(), c.wiki_page_link.clone(), if c.is_hidden { "X".into() } else { String::new() }]));
        }
        Ok((list, g))
    }

    /// butUp_Click / butDown_Click on the filled list.
    pub fn cert_setup_move(&mut self, list: &[Cert], idx: Option<usize>, up: bool) -> Result<Option<usize>> {
        let Some(i) = idx else { return fail("Please select a category first.") };
        let j = if up {
            if i == 0 {
                return Ok(None);
            }
            i - 1
        } else {
            if i + 1 >= list.len() {
                return Ok(None);
            }
            i + 1
        };
        let mut a = list[i].clone();
        a.item_order = j as i32;
        self.db.update(&a, &list[i])?;
        let mut b = list[j].clone();
        b.item_order = i as i32;
        self.db.update(&b, &list[j])?;
        Ok(Some(j))
    }

    /// FormCertificationEdit_Load for a new cert (Add) or an existing one (double click).
    pub fn cert_edit_open(&mut self, cert: Option<i64>, new_cat: i64, new_order: i32) -> Result<CertEditWin> {
        let (c, is_new) = match cert {
            Some(n) => (self.db.select_one::<Cert>(n)?.unwrap_or_default(), false),
            None => (Cert { cert_category_num: new_cat, item_order: new_order, ..Default::default() }, true),
        };
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::CertificationCategories.0,))?;
        let sel = defs.iter().position(|d| d.def_num == c.cert_category_num).map_or(-1, |i| i as i32);
        Ok(CertEditWin { description: c.description.clone(), wiki: c.wiki_page_link.clone(), hidden: c.is_hidden, cert: c, is_new, defs, sel })
    }

    /// FormCertificationEdit butSave_Click.
    pub fn cert_edit_save(&mut self, w: &CertEditWin) -> Result<i64> {
        if w.description.is_empty() {
            return fail("Description cannot be blank.");
        }
        let Some(def) = (w.sel >= 0).then(|| w.defs.get(w.sel as usize)).flatten() else { return fail("Please select a category.") };
        let mut c = w.cert.clone();
        c.description = w.description.clone();
        c.wiki_page_link = w.wiki.clone();
        c.is_hidden = w.hidden;
        let old_cat = c.cert_category_num;
        c.cert_category_num = def.def_num;
        if c.cert_category_num != old_cat {
            c.item_order = self.cert_all()?.iter().filter(|x| x.cert_category_num == def.def_num).count() as i32;
        }
        if w.is_new {
            self.db.insert(&mut c)?;
        } else {
            self.db.update(&c, &w.cert)?;
        }
        Ok(c.cert_num)
    }

    /// FormCertificationEdit butDelete_Click: refused while any employee has the cert; the caller asks "Are you sure
    /// you want to delete this certification?" first when `confirmed` is false.
    pub fn cert_edit_delete_check(&mut self, cert_num: i64) -> Result<()> {
        if !self.db.select::<CertEmployee>("", ())?.iter().any(|c| c.cert_num == cert_num) {
            return Ok(());
        }
        fail("Certificiation is still in use, remove Certification from all applicable employees first.")
    }

    pub fn cert_delete(&mut self, cert_num: i64) -> Result<()> {
        self.db.execute("DELETE FROM cert WHERE CertNum = ?", (cert_num,))?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Evaluations
// ---------------------------------------------------------------------------------------------------------------

/// What FormEvaluations loads.
#[derive(Clone, Debug, Default)]
pub struct EvalsData {
    /// The user's provider (Providers.GetProv(CurUser.ProvNum)).
    pub provider: Option<Provider>,
    pub is_admin: bool,
    /// SchoolCourses.GetDeepCopy (by CourseID).
    pub courses: Vec<SchoolCourse>,
    /// Providers.GetInstructors.
    pub instructors: Vec<Provider>,
    pub hide_schools: bool,
}

impl EvalsData {
    /// The Add button shows for instructors only.
    pub fn can_add(&self) -> bool {
        self.provider.as_ref().is_some_and(|p| p.is_instructor)
    }

    /// The instructor box's starting index (0 = All).
    pub fn instructor_index(&self) -> usize {
        match &self.provider {
            Some(p) if p.is_instructor => self.instructors.iter().position(|i| i.prov_num == p.prov_num).map_or(0, |i| i + 1),
            _ => 0,
        }
    }
}

/// One row of Evaluations.GetFilteredList.
#[derive(Clone, Debug, Default)]
pub struct EvalRow {
    pub evaluation_num: i64,
    pub title: String,
    pub date: String,
    pub student_num: String,
    pub instruct_num: String,
    pub l_name: String,
    pub f_name: String,
    pub course_id: String,
    pub scale: String,
    pub grade: String,
}

/// The filters of FormEvaluations FillGrid.
#[derive(Clone, Debug, Default)]
pub struct EvalFilter {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub last: String,
    pub first: String,
    pub prov_num: i64,
    pub course: i64,
    pub instructor: i64,
}

pub fn evals_grid(rows: &[EvalRow]) -> Grid {
    let mut g = Grid::new(
        "",
        &[("Date", 70.0), ("Title", 90.0), ("Instructor", 90.0), ("ProvNum", 60.0), ("Last Name", 90.0), ("First Name", 80.0), ("Course", 90.0), ("Grade", 60.0), ("Grading Scale", 90.0)],
    );
    for r in rows {
        let d = crate::format::parse_date_time(&r.date).map(|t| short_date_raw(t.date())).or_else(|| NaiveDate::parse_from_str(&r.date, "%Y-%m-%d").ok().map(short_date_raw)).unwrap_or_default();
        let row = g.add(cells([d, r.title.clone(), r.instruct_num.clone(), r.student_num.clone(), r.l_name.clone(), r.f_name.clone(), r.course_id.clone(), r.grade.clone(), r.scale.clone()]));
        row.key = r.evaluation_num;
    }
    g
}

/// One row of EvaluationDefs.GetAllByCourse.
#[derive(Clone, Debug, Default)]
pub struct EvalDefRow {
    pub evaluation_def_num: i64,
    pub title: String,
    pub course_id: String,
}

pub fn eval_defs_grid(rows: &[EvalDefRow]) -> Grid {
    let mut g = Grid::new("", &[("Course", 100.0), ("Evaluation Title", 180.0)]);
    for r in rows {
        g.add(cells([r.course_id.clone(), r.title.clone()])).key = r.evaluation_def_num;
    }
    g
}

/// FormEvaluationEdit's state.
#[derive(Clone, Debug, Default)]
pub struct EvalEdit {
    pub eval: Evaluation,
    pub is_new: bool,
    pub date: String,
    pub title: String,
    pub scale: GradingScale,
    pub scale_items: Vec<GradingScaleItem>,
    pub instructor: String,
    pub student: Option<Provider>,
    pub student_text: String,
    pub course: String,
    pub criteria: Vec<EvaluationCriterion>,
    /// The scales the criteria use (first appearance) and their items.
    pub scales: Vec<GradingScale>,
    pub items: HashMap<i64, Vec<GradingScaleItem>>,
    pub grade_number: String,
    pub grade_showing: String,
    pub number_override: String,
    pub showing_override: String,
    /// The Number column's text per criterion as typed, before CellLeave settles it.
    pub number_text: Vec<String>,
}

impl EvalEdit {
    /// FillGridCriterion.
    pub fn criteria_grid(&self) -> Grid {
        let mut g = Grid::new("", &[("Description", 150.0), ("Grading Scale", 90.0), ("Showing", 60.0), ("Number", 60.0), ("Note", 120.0)]);
        for c in &self.criteria {
            if c.is_category_name {
                g.add(cells([c.criterion_descript.clone(), String::new(), String::new(), String::new(), String::new()])).bold = true;
            } else {
                let sc = self.scales.iter().find(|s| s.grading_scale_num == c.grading_scale_num).map_or(String::new(), |s| s.description.clone());
                g.add(cells([c.criterion_descript.clone(), sc, c.grade_showing.clone(), f32_text(c.grade_number), c.notes.clone()]));
            }
        }
        g
    }

    /// FillGridGrading for the selected criterion: (columns, rows).
    pub fn grading_grid(&self, idx: usize) -> Grid {
        let Some(c) = self.criteria.get(idx) else { return Grid::default() };
        let scale = self.scales.iter().find(|s| s.grading_scale_num == c.grading_scale_num);
        match scale.map(|s| s.scale_type) {
            Some(EnumScaleType::Weighted) => {
                let mut g = Grid::new("", &[("Max Point Value", 100.0)]);
                if !c.is_category_name {
                    g.add(cells([f32_text(c.max_points_poss)]));
                }
                g
            }
            Some(EnumScaleType::Percentage) => {
                let mut g = Grid::new("", &[("Percentage", 100.0)]);
                if !c.is_category_name {
                    g.add(cells(["0 to 100"]));
                }
                g
            }
            _ => {
                let mut g = Grid::new("", &[("Number", 60.0), ("Showing", 60.0), ("Description", 150.0)]);
                if !c.is_category_name {
                    for it in self.items.get(&c.grading_scale_num).map(|v| v.as_slice()).unwrap_or(&[]) {
                        g.add(cells([f32_text(it.grade_number), it.grade_showing.clone(), it.description.clone()]));
                    }
                }
                g
            }
        }
    }

    /// gridCriterion_CellLeave for the Number column: a number of the scale (pick list: one of its items) sets the
    /// criterion, anything else puts the old number back.
    pub fn set_number(&mut self, idx: usize, text: &str) {
        let Some(c) = self.criteria.get(idx).cloned() else { return };
        if c.is_category_name {
            return;
        }
        let Some(n) = parse_f32(text) else { return };
        let scale = self.scales.iter().find(|s| s.grading_scale_num == c.grading_scale_num).cloned();
        if scale.as_ref().is_some_and(|s| s.scale_type == EnumScaleType::PickList) {
            let item = self.items.get(&c.grading_scale_num).and_then(|v| v.iter().find(|i| i.grade_number == n)).cloned();
            match item {
                Some(i) => self.criteria[idx].grade_showing = i.grade_showing,
                None => return,
            }
        } else {
            self.criteria[idx].grade_showing = f32_text(n);
        }
        self.criteria[idx].grade_number = n;
        self.recalc();
    }

    /// gridGrades_CellClick: a pick list item chosen for the criterion.
    pub fn pick_item(&mut self, idx: usize, item: usize) {
        let Some(c) = self.criteria.get(idx).cloned() else { return };
        let Some(scale) = self.scales.iter().find(|s| s.grading_scale_num == c.grading_scale_num) else { return };
        if scale.scale_type != EnumScaleType::PickList {
            return;
        }
        let Some(it) = self.items.get(&c.grading_scale_num).and_then(|v| v.get(item)).cloned() else { return };
        self.criteria[idx].grade_number = it.grade_number;
        self.criteria[idx].grade_showing = it.grade_showing;
        self.recalc();
    }

    /// RecalculateGrades.
    pub fn recalc(&mut self) {
        let mut n: f32 = 0.0;
        let mut count = 0i32;
        let mut sum: f32 = 0.0;
        let mut max: f32 = 0.0;
        for c in &self.criteria {
            let s = self.scales.iter().find(|s| s.grading_scale_num == c.grading_scale_num);
            if s.is_some_and(|s| s.scale_type == self.scale.scale_type) {
                count += 1;
                sum += c.grade_number;
                max += c.max_points_poss;
            }
        }
        let t = self.scale.scale_type;
        if (t == EnumScaleType::PickList || t == EnumScaleType::Percentage) && count != 0 {
            n = sum / count as f32;
        }
        if t == EnumScaleType::Weighted {
            n = sum;
        }
        if t == EnumScaleType::Percentage {
            self.grade_number = f32_text(n);
            self.grade_showing = f32_text(n);
        }
        if t == EnumScaleType::PickList {
            let mut dif = f32::MAX;
            let (mut num, mut show) = (0f32, String::new());
            for i in &self.scale_items {
                if (i.grade_number - n).abs() < dif {
                    dif = (i.grade_number - n).abs();
                    num = i.grade_number;
                    show = i.grade_showing.clone();
                }
            }
            self.grade_number = f32_text(num);
            self.grade_showing = show;
        }
        if t == EnumScaleType::Weighted {
            self.grade_number = f32_text(n);
            self.grade_showing = format!("{}/{}", f32_text(n), f32_text(max));
        }
    }
}

/// FormEvaluationDefEdit's state.
#[derive(Clone, Debug, Default)]
pub struct EvalDefEdit {
    pub def: EvaluationDef,
    pub is_new: bool,
    pub title: String,
    pub course: String,
    pub scale_name: String,
    pub criteria: Vec<EvaluationCriterionDef>,
    /// _listItemOrders: criterion def keys in the shown order.
    pub orders: Vec<i64>,
    /// GradingScales.RefreshList (plus any picked later).
    pub scales: Vec<GradingScale>,
}

impl EvalDefEdit {
    fn weighted(&self) -> bool {
        self.def.grading_scale_num != 0 && self.scales.iter().find(|s| s.grading_scale_num == self.def.grading_scale_num).is_some_and(|s| s.scale_type == EnumScaleType::Weighted)
    }

    /// Whether Total Points shows.
    pub fn shows_total(&self) -> bool {
        if self.scales.is_empty() || self.is_new && self.def.grading_scale_num == 0 {
            return true;
        }
        match self.scales.iter().find(|s| s.grading_scale_num == self.def.grading_scale_num) {
            Some(s) => s.scale_type == EnumScaleType::Weighted,
            None => true,
        }
    }

    /// FillGrid and the total points.
    pub fn grid(&self) -> (Grid, String) {
        let w = self.weighted();
        let mut cols: Vec<(&str, f32)> = vec![("Description", 140.0), ("Grading Scale", 100.0)];
        if w {
            cols.push(("Max Points", 80.0));
        }
        let mut g = Grid::new("", &cols);
        let mut points: f32 = 0.0;
        for c in &self.criteria {
            let mut row = vec![c.criterion_descript.clone()];
            if c.is_category_name {
                row.push(String::new());
            } else if let Some(s) = self.scales.iter().find(|s| s.grading_scale_num == c.grading_scale_num) {
                row.push(s.description.clone());
            }
            if w {
                points += c.max_points_poss;
                row.push(if c.is_category_name { String::new() } else { f32_text(c.max_points_poss) });
            }
            let r = g.add(cells(row));
            r.bold = c.is_category_name;
            r.key = c.evaluation_criterion_def_num;
        }
        (g, f32_text(points))
    }

    /// SynchItemOrder: the refreshed criteria put in the order of the kept keys.
    pub fn synch(&mut self, fresh: Vec<EvaluationCriterionDef>) {
        let mut v = vec![];
        for k in &self.orders {
            if let Some(c) = fresh.iter().find(|c| c.evaluation_criterion_def_num == *k) {
                v.push(c.clone());
            }
        }
        self.criteria = v;
    }

    /// butUp_Click / butDown_Click with the selected rows (ascending).
    pub fn move_rows(&mut self, sel: &[usize], up: bool) -> Result<Vec<usize>> {
        if sel.is_empty() {
            return fail("Please select an item in the grid first.");
        }
        if up {
            if sel[0] == 0 {
                return Ok(sel.to_vec());
            }
            for &i in sel {
                self.criteria.swap(i - 1, i);
                self.orders.swap(i - 1, i);
            }
            Ok(sel.iter().map(|i| i - 1).collect())
        } else {
            if *sel.last().unwrap() + 1 >= self.criteria.len() {
                return Ok(sel.to_vec());
            }
            for &i in sel.iter().rev() {
                self.criteria.swap(i, i + 1);
                self.orders.swap(i, i + 1);
            }
            Ok(sel.iter().map(|i| i + 1).collect())
        }
    }
}

/// FormEvaluationCriterionDefEdit's state.
#[derive(Clone, Debug, Default)]
pub struct CritDefEdit {
    pub crit: EvaluationCriterionDef,
    pub is_new: bool,
    pub descript: String,
    pub scale: GradingScale,
    pub is_category: bool,
    pub points: String,
}

impl CritDefEdit {
    pub fn shows_points(&self) -> bool {
        self.scale.scale_type == EnumScaleType::Weighted
    }
}

impl Session {
    /// The Evaluations menu item's check, then FormEvaluations_Load.
    pub fn evals_open(&mut self) -> Result<EvalsData> {
        let provider = if self.user.prov_num == 0 { None } else { self.db.select_one::<Provider>(self.user.prov_num)? };
        let is_admin = self.require(EnumPermType::AdminDentalEvaluations).is_ok();
        let allowed = if self.user.prov_num == 0 { is_admin } else { provider.as_ref().is_some_and(|p| p.is_instructor) || is_admin };
        if !allowed {
            return fail("Only users with the Admin Dental Evaluations permission or Instructors may view or edit evaluations.");
        }
        let hide_schools = self.db.pref("EasyHideDentalSchools")?.is_some_and(|v| v == "1");
        let courses = self.db.select::<SchoolCourse>("ORDER BY CourseID", ())?;
        let order = if hide_schools { "ORDER BY ItemOrder" } else { "" };
        let instructors = self.db.select::<Provider>(order, ())?.into_iter().filter(|p| p.is_instructor).collect();
        Ok(EvalsData { provider, is_admin, courses, instructors, hide_schools })
    }

    /// Evaluations.GetFilteredList.
    pub fn evals_list(&mut self, f: &EvalFilter) -> Result<Vec<EvalRow>> {
        let mut c = String::from(
            "SELECT evaluation.EvaluationNum,evaluation.EvalTitle,evaluation.DateEval,evaluation.StudentNum,evaluation.InstructNum,\
             stu.LName,stu.FName,schoolcourse.CourseID,gradingscale.Description,evaluation.OverallGradeShowing FROM evaluation \
             INNER JOIN provider ins ON ins.ProvNum=evaluation.InstructNum \
             INNER JOIN provider stu ON stu.ProvNum=evaluation.StudentNum \
             INNER JOIN schoolcourse ON schoolcourse.SchoolCourseNum=evaluation.SchoolCourseNum \
             INNER JOIN gradingscale ON gradingscale.GradingScaleNum=evaluation.GradingScaleNum \
             WHERE TRUE",
        );
        let esc = |s: &str| s.replace('\\', "\\\\").replace('\'', "\\'");
        if !f.last.trim().is_empty() {
            c += &format!(" AND stu.LName LIKE '%{}%'", esc(&f.last));
        }
        if !f.first.trim().is_empty() {
            c += &format!(" AND stu.FName LIKE '%{}%'", esc(&f.first));
        }
        if f.prov_num != 0 {
            c += &format!(" AND evaluation.StudentNum = '{}'", f.prov_num);
        }
        if f.course != 0 {
            c += &format!(" AND schoolcourse.SchoolCourseNum = '{}'", f.course);
        }
        if f.instructor != 0 {
            c += &format!(" AND evaluation.InstructNum = '{}'", f.instructor);
        }
        c += &format!(" AND evaluation.DateEval BETWEEN '{}' AND '{}'", f.start.format("%Y-%m-%d"), f.end.format("%Y-%m-%d"));
        c += " ORDER BY DateEval,LName";
        Ok(self
            .db
            .rows_text(&c)?
            .iter()
            .map(|r| EvalRow {
                evaluation_num: r[0].as_str().parse().unwrap_or(0),
                title: r[1].as_str().to_string(),
                date: r[2].as_str().to_string(),
                student_num: r[3].as_str().to_string(),
                instruct_num: r[4].as_str().to_string(),
                l_name: r[5].as_str().to_string(),
                f_name: r[6].as_str().to_string(),
                course_id: r[7].as_str().to_string(),
                scale: r[8].as_str().to_string(),
                grade: r[9].as_str().to_string(),
            })
            .collect())
    }

    /// EvaluationDefs.GetAllByCourse.
    pub fn eval_defs_list(&mut self, course: i64) -> Result<Vec<EvalDefRow>> {
        let mut c = String::from(
            "SELECT evaluationdef.EvaluationDefNum, evaluationdef.EvalTitle, schoolcourse.CourseID FROM evaluationdef \
             INNER JOIN schoolcourse ON schoolcourse.SchoolCourseNum=evaluationdef.SchoolCourseNum WHERE TRUE",
        );
        if course != 0 {
            c += &format!(" AND schoolcourse.SchoolCourseNum = '{course}'");
        }
        c += " ORDER BY CourseID,EvalTitle";
        Ok(self
            .db
            .rows_text(&c)?
            .iter()
            .map(|r| EvalDefRow { evaluation_def_num: r[0].as_str().parse().unwrap_or(0), title: r[1].as_str().to_string(), course_id: r[2].as_str().to_string() })
            .collect())
    }

    fn crit_defs_for(&mut self, def: i64) -> Result<Vec<EvaluationCriterionDef>> {
        Ok(self.db.select::<EvaluationCriterionDef>("WHERE EvaluationDefNum = ? ORDER BY ItemOrder", (def,))?)
    }

    /// butDuplicate_Click: the def copied with "-copy" and its criteria.
    pub fn eval_def_duplicate(&mut self, def: Option<i64>) -> Result<i64> {
        let Some(def) = def else { return fail("Please select an evaluation to duplicate") };
        let old = self.db.select_one::<EvaluationDef>(def)?.unwrap_or_default();
        let mut new = old.clone();
        new.eval_title += "-copy";
        self.db.insert(&mut new)?;
        for c in self.crit_defs_for(old.evaluation_def_num)? {
            let mut n = c.clone();
            n.evaluation_def_num = new.evaluation_def_num;
            self.db.insert(&mut n)?;
        }
        Ok(new.evaluation_def_num)
    }

    /// CopyDefToEvaluation: a new evaluation (today, the user's provider as instructor) with the def's criteria.
    pub fn eval_from_def(&mut self, def: i64) -> Result<i64> {
        let d = self.db.select_one::<EvaluationDef>(def)?.unwrap_or_default();
        let mut e = Evaluation {
            date_eval: self.today(),
            eval_title: d.eval_title.clone(),
            grading_scale_num: d.grading_scale_num,
            instruct_num: self.user.prov_num,
            school_course_num: d.school_course_num,
            ..Default::default()
        };
        self.db.insert(&mut e)?;
        for c in self.crit_defs_for(d.evaluation_def_num)? {
            let mut n = EvaluationCriterion {
                criterion_descript: c.criterion_descript.clone(),
                evaluation_num: e.evaluation_num,
                grading_scale_num: c.grading_scale_num,
                is_category_name: c.is_category_name,
                item_order: c.item_order,
                max_points_poss: c.max_points_poss,
                ..Default::default()
            };
            self.db.insert(&mut n)?;
        }
        Ok(e.evaluation_num)
    }

    /// FormEvaluationEdit_Load.
    pub fn eval_edit_open(&mut self, num: i64, is_new: bool) -> Result<EvalEdit> {
        let eval = self.db.select_one::<Evaluation>(num)?.unwrap_or_default();
        let hide = self.db.pref("EasyHideDentalSchools")?.is_some_and(|v| v == "1");
        let scale = self.db.select_one::<GradingScale>(eval.grading_scale_num)?.unwrap_or_default();
        let scale_items = self.scale_items(eval.grading_scale_num)?;
        let instructor = self.db.select_one::<Provider>(eval.instruct_num)?.map_or(String::new(), |p| prov_long_desc(&p, hide));
        let student = self.db.select_one::<Provider>(eval.student_num)?;
        let student_text = student.as_ref().map_or(String::new(), |p| prov_long_desc(p, hide));
        let course = self.db.select_one::<SchoolCourse>(eval.school_course_num)?.map_or(String::new(), |c| format!("{} {}", c.course_id, c.descript));
        let criteria = self.db.select::<EvaluationCriterion>("WHERE EvaluationNum = ?", (eval.evaluation_num,))?;
        let mut scales: Vec<GradingScale> = vec![];
        let mut items = HashMap::new();
        for c in &criteria {
            let s = self.db.select_one::<GradingScale>(c.grading_scale_num)?.unwrap_or_default();
            if !scales.iter().any(|x| x.grading_scale_num == s.grading_scale_num) {
                scales.push(s.clone());
            }
            if let std::collections::hash_map::Entry::Vacant(e) = items.entry(s.grading_scale_num) {
                e.insert(self.scale_items(s.grading_scale_num)?);
            }
        }
        let mut w = EvalEdit {
            date: short_date_raw(eval.date_eval),
            title: eval.eval_title.clone(),
            scale,
            scale_items,
            instructor,
            student,
            student_text,
            course,
            number_override: f32_text(eval.overall_grade_number),
            showing_override: eval.overall_grade_showing.clone(),
            number_text: criteria.iter().map(|c| f32_text(c.grade_number)).collect(),
            criteria,
            scales,
            items,
            is_new,
            eval,
            ..Default::default()
        };
        w.recalc();
        if w.grade_number == w.number_override {
            w.number_override.clear();
        }
        if w.grade_showing == w.showing_override {
            w.showing_override.clear();
        }
        Ok(w)
    }

    /// GradingScaleItems.Refresh.
    pub fn scale_items(&mut self, scale: i64) -> Result<Vec<GradingScaleItem>> {
        Ok(self.db.select::<GradingScaleItem>("WHERE GradingScaleNum = ? ORDER BY GradeNumber DESC", (scale,))?)
    }

    /// The student picker's list (FrmProviderPick IsStudentPicker): providers in a school class.
    pub fn eval_students(&mut self) -> Result<Vec<Provider>> {
        Ok(self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().filter(|p| p.school_class_num != 0).collect())
    }

    /// The student picked.
    pub fn eval_set_student(&mut self, w: &mut EvalEdit, prov: i64) -> Result<()> {
        let hide = self.db.pref("EasyHideDentalSchools")?.is_some_and(|v| v == "1");
        if let Some(p) = self.db.select_one::<Provider>(prov)? {
            w.eval.student_num = p.prov_num;
            w.student_text = prov_long_desc(&p, hide);
            w.student = Some(p);
        }
        Ok(())
    }

    /// FormEvaluationEdit butSave_Click (the notes per criterion as the grid shows them).
    pub fn eval_edit_save(&mut self, w: &EvalEdit) -> Result<()> {
        let Some(d) = (if w.date.trim().is_empty() { None } else { parse_short_date(&w.date) }) else {
            return if w.date.trim().is_empty() { fail("Please enter a date.") } else { fail("Please fix data entry errors first.") };
        };
        let Some(student) = &w.student else { return fail("Please attach a student to this evaluation.") };
        let mut e = w.eval.clone();
        if !w.number_override.trim().is_empty() {
            let Some(n) = parse_f32(&w.number_override) else {
                return fail("The override for Overall Grade Number is not a valid number.  Please input a valid number to save the evaluation.");
            };
            e.overall_grade_number = n;
        }
        let olds = self.db.select::<EvaluationCriterion>("WHERE EvaluationNum = ?", (e.evaluation_num,))?;
        for c in &w.criteria {
            match olds.iter().find(|o| o.evaluation_criterion_num == c.evaluation_criterion_num) {
                Some(o) => {
                    self.db.update(c, o)?;
                }
                None => {
                    let mut n = c.clone();
                    self.db.insert(&mut n)?;
                }
            }
        }
        e.date_eval = d;
        e.student_num = student.prov_num;
        e.overall_grade_showing = w.grade_showing.clone();
        e.overall_grade_number = parse_f32(&w.grade_number).unwrap_or(0.0);
        if !w.showing_override.trim().is_empty() {
            e.overall_grade_showing = w.showing_override.clone();
        }
        let old = self.db.select_one::<Evaluation>(e.evaluation_num)?.unwrap_or_default();
        self.db.update(&e, &old)?;
        Ok(())
    }

    /// Evaluations.Delete (the criteria stay, as 24.3 leaves them).
    pub fn eval_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM evaluation WHERE EvaluationNum = ?", (num,))?;
        Ok(())
    }

    /// butAdd_Click: a blank def inserted at once (deleted again on Cancel).
    pub fn eval_def_add(&mut self) -> Result<i64> {
        let mut d = EvaluationDef::default();
        self.db.insert(&mut d)?;
        Ok(d.evaluation_def_num)
    }

    /// FormEvaluationDefEdit_Load.
    pub fn eval_def_open(&mut self, num: i64, is_new: bool) -> Result<EvalDefEdit> {
        let def = self.db.select_one::<EvaluationDef>(num)?.unwrap_or_default();
        let (mut title, mut course, mut scale_name) = (String::new(), String::new(), String::new());
        if !is_new {
            title = def.eval_title.clone();
            course = self.db.select_one::<SchoolCourse>(def.school_course_num)?.map_or(String::new(), |c| format!("{} {}", c.course_id, c.descript));
            scale_name = self.db.select_one::<GradingScale>(def.grading_scale_num)?.map_or(String::new(), |s| s.description);
        }
        let criteria = self.crit_defs_for(def.evaluation_def_num)?;
        let orders = criteria.iter().map(|c| c.evaluation_criterion_def_num).collect();
        let scales = self.db.select::<GradingScale>("", ())?;
        Ok(EvalDefEdit { def, is_new, title, course, scale_name, criteria, orders, scales })
    }

    /// GradingScales.RefreshList for the grading scale picker.
    pub fn grading_scales(&mut self) -> Result<Vec<GradingScale>> {
        Ok(self.db.select::<GradingScale>("", ())?)
    }

    /// SchoolCourses.GetDeepCopy for the course picker.
    pub fn school_courses(&mut self) -> Result<Vec<SchoolCourse>> {
        Ok(self.db.select::<SchoolCourse>("ORDER BY CourseID", ())?)
    }

    /// The grading scale picked for the def.
    pub fn eval_def_set_scale(&mut self, w: &mut EvalDefEdit, scale: i64) -> Result<()> {
        let s = self.db.select_one::<GradingScale>(scale)?.unwrap_or_default();
        w.scale_name = s.description.clone();
        w.def.grading_scale_num = s.grading_scale_num;
        if !w.scales.iter().any(|x| x.grading_scale_num == s.grading_scale_num) {
            w.scales.push(s);
        }
        Ok(())
    }

    /// The criteria read again after an edit, keeping the window's order (a deleted one dropped from it).
    pub fn eval_def_refresh(&mut self, w: &mut EvalDefEdit, removed: Option<i64>, added: Option<i64>) -> Result<()> {
        let fresh = self.crit_defs_for(w.def.evaluation_def_num)?;
        if let Some(r) = removed {
            if fresh.len() != w.orders.len() {
                w.orders.retain(|k| *k != r);
            }
        }
        if let Some(a) = added {
            w.orders.push(a);
        }
        w.synch(fresh);
        Ok(())
    }

    /// FormEvaluationDefEdit butSave_Click; `confirm` answers the title-change question (asked when None is passed
    /// and the title changed: Err with the question text).
    pub fn eval_def_save(&mut self, w: &EvalDefEdit, confirm: Option<bool>) -> Result<bool> {
        if w.def.school_course_num == 0 {
            return fail("A school course must be selected for this evaluation def before it can be saved.");
        }
        if w.def.grading_scale_num == 0 {
            return fail("A grading scale must be selected for this evaluation def before it can be saved.");
        }
        if !w.def.eval_title.trim().is_empty() && w.def.eval_title != w.title {
            match confirm {
                None => return fail("Changing the EvaluationDef titles during a term could interfere with grading reports.  Continue?"),
                Some(false) => return Ok(false),
                Some(true) => {}
            }
        }
        let mut d = w.def.clone();
        d.eval_title = w.title.clone();
        let old = self.db.select_one::<EvaluationDef>(d.evaluation_def_num)?.unwrap_or_default();
        self.db.update(&d, &old)?;
        let olds = self.crit_defs_for(d.evaluation_def_num)?;
        for (i, c) in w.criteria.iter().enumerate() {
            let mut n = c.clone();
            n.item_order = i as i32;
            if let Some(o) = olds.iter().find(|o| o.evaluation_criterion_def_num == c.evaluation_criterion_def_num) {
                self.db.update(&n, o)?;
            }
        }
        Ok(true)
    }

    /// EvaluationDefs.Delete: the def and its criteria.
    pub fn eval_def_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM evaluationdef WHERE EvaluationDefNum = ?", (num,))?;
        self.db.execute("DELETE FROM evaluationcriteriondef WHERE EvaluationDefNum = ?", (num,))?;
        Ok(())
    }

    /// FormEvaluationCriterionDefEdit_Load for a new criterion (Add) or an existing one.
    pub fn crit_def_open(&mut self, w: &EvalDefEdit, num: Option<i64>) -> Result<CritDefEdit> {
        if num.is_none() && w.def.grading_scale_num == 0 {
            return fail("Please select a grading scale before adding criterion.");
        }
        let (crit, is_new) = match num {
            Some(n) => (self.db.select_one::<EvaluationCriterionDef>(n)?.unwrap_or_default(), false),
            None => (EvaluationCriterionDef { evaluation_def_num: w.def.evaluation_def_num, grading_scale_num: w.def.grading_scale_num, ..Default::default() }, true),
        };
        let scale = self.db.select_one::<GradingScale>(crit.grading_scale_num)?.unwrap_or_default();
        let points = if scale.scale_type == EnumScaleType::Weighted { f32_text(crit.max_points_poss) } else { String::new() };
        Ok(CritDefEdit { descript: crit.criterion_descript.clone(), is_category: crit.is_category_name, crit, is_new, scale, points })
    }

    /// The grading scale picked for the criterion.
    pub fn crit_def_set_scale(&mut self, w: &mut CritDefEdit, scale: i64) -> Result<()> {
        let s = self.db.select_one::<GradingScale>(scale)?.unwrap_or_default();
        w.crit.grading_scale_num = s.grading_scale_num;
        w.points = if s.scale_type == EnumScaleType::Weighted { f32_text(w.crit.max_points_poss) } else { String::new() };
        w.scale = s;
        Ok(())
    }

    /// FormEvaluationCriterionDefEdit butSave_Click.
    pub fn crit_def_save(&mut self, w: &CritDefEdit) -> Result<i64> {
        if w.descript.is_empty() {
            return fail("Description cannot be blank.");
        }
        let mut points = 0f32;
        if w.scale.scale_type == EnumScaleType::Weighted {
            match parse_f32(&w.points) {
                Some(p) => points = p,
                None => return fail("The specified point value is not a valid number.  Please input a valid number to save the criterion."),
            }
        }
        let mut c = w.crit.clone();
        c.criterion_descript = w.descript.clone();
        c.is_category_name = w.is_category;
        c.max_points_poss = points;
        if w.is_new {
            self.db.insert(&mut c)?;
        } else {
            self.db.update(&c, &w.crit)?;
        }
        Ok(c.evaluation_criterion_def_num)
    }

    pub fn crit_def_delete(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM evaluationcriteriondef WHERE EvaluationCriterionDefNum = ?", (num,))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::f32_text;

    #[test]
    fn float_text() {
        assert_eq!(f32_text(0.0), "0");
        assert_eq!(f32_text(3.5), "3.5");
        assert_eq!(f32_text(10.0), "10");
        assert_eq!(f32_text(2.0 / 3.0), "0.6666667");
        assert_eq!(f32_text(1234567.0), "1234567");
        assert_eq!(f32_text(12345678.0), "1.234568E+07");
        assert_eq!(f32_text(0.0001), "0.0001");
        assert_eq!(f32_text(0.00001), "1E-05");
        assert_eq!(f32_text(-2.25), "-2.25");
    }
}
