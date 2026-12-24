//! Insurance and fee setup windows: Setup > Family/Insurance > Insurance Categories (FormInsCatsSetup with
//! FormInsCatEdit and FormInsSpanEdit) and Insurance Filing Codes (FormInsFilingCodes, FormInsFilingCodeEdit and its
//! subtypes); Insurance Carriers and Insurance Plans in setup_ins/carriers.rs.
mod carriers;
mod plan;
pub use plan::*;
pub use carriers::*;

use crate::{fail, Result, Session};
use cd_model::*;

/// EbenefitCategory names in enum order (the category window's E-Benefit list).
pub const EBENEFIT_CATS: [&str; 15] = [
    "None", "General", "Diagnostic", "Periodontics", "Restorative", "Endodontics", "MaxillofacialProsth", "Crowns", "Accident", "Orthodontics", "Prosthodontics",
    "OralSurgery", "RoutinePreventive", "DiagnosticXRay", "Adjunctive",
];

/// A row of the categories grid: a category (shaded) or one of its spans.
#[derive(Clone, Debug, PartialEq)]
pub enum CatRow {
    Cat(CovCat),
    Span(CovSpan),
}

impl CatRow {
    /// Category, From Code, To Code, Hidden, E-Benefit Category.
    pub fn cells(&self) -> Vec<String> {
        match self {
            CatRow::Cat(c) => vec![
                c.description.clone(),
                String::new(),
                String::new(),
                if c.is_hidden { "X".into() } else { String::new() },
                if c.ebenefit_cat.0 == 0 { String::new() } else { EBENEFIT_CATS.get(c.ebenefit_cat.0 as usize).copied().unwrap_or("").into() },
            ],
            CatRow::Span(s) => vec![String::new(), s.from_code.clone(), s.to_code.clone(), String::new(), String::new()],
        }
    }
}

fn ins_signal(s: &mut Session, t: InvalidType) -> Result<()> {
    let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
    s.db.insert(&mut sig)?;
    Ok(())
}

/// .NET's String.Compare for codes (culture order is close to case-insensitive for code characters).
fn code_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then(b.cmp(a))
}

/// The category window being edited (FormInsCatEdit).
#[derive(Clone, Debug, Default)]
pub struct CatEdit {
    pub cat: CovCat,
    pub is_new: bool,
    pub description: String,
    pub percent: String,
    pub hidden: bool,
    pub ebenefit: usize,
}

/// FormInsCatsSetup's window: whether anything changed (InsCats signal on closing).
#[derive(Clone, Debug, Default)]
pub struct InsCats {
    pub rows: Vec<CatRow>,
    pub changed: bool,
}

impl Session {
    /// FillSpans: the categories in order, each followed by its spans (by From Code).
    pub fn ins_cats_fill(&mut self, v: &mut InsCats) -> Result<()> {
        let cats = self.db.select::<CovCat>("ORDER BY CovOrder", ())?;
        let spans = self.db.select::<CovSpan>("ORDER BY FromCode", ())?;
        v.rows.clear();
        for c in cats {
            let n = c.cov_cat_num;
            v.rows.push(CatRow::Cat(c));
            for s in spans.iter().filter(|s| s.cov_cat_num == n) {
                v.rows.push(CatRow::Span(s.clone()));
            }
        }
        Ok(())
    }

    pub fn ins_cats_open(&mut self) -> Result<InsCats> {
        self.require(EnumPermType::Setup)?;
        let mut v = InsCats::default();
        self.ins_cats_fill(&mut v)?;
        Ok(v)
    }

    /// Add Category (a new one at the end, no default percent) or double-click on a category.
    pub fn ins_cat_edit(&mut self, v: &InsCats, num: Option<i64>) -> Result<CatEdit> {
        let (cat, is_new) = match num {
            Some(n) => (self.db.select_one::<CovCat>(n)?.ok_or_else(|| crate::Error("The category was deleted.".into()))?, false),
            None => (CovCat { cov_order: v.rows.iter().filter(|r| matches!(r, CatRow::Cat(_))).count() as i32, default_percent: -1, ..Default::default() }, true),
        };
        Ok(CatEdit {
            description: cat.description.clone(),
            percent: if cat.default_percent == -1 { String::new() } else { cat.default_percent.to_string() },
            hidden: cat.is_hidden,
            ebenefit: cat.ebenefit_cat.0 as usize,
            cat,
            is_new,
        })
    }

    /// FormInsCatEdit's Save.
    pub fn ins_cat_save(&mut self, v: &mut InsCats, e: &mut CatEdit) -> Result<()> {
        let pct = e.percent.trim();
        let percent = if pct.is_empty() {
            -1
        } else {
            match pct.parse::<i32>() {
                Ok(p) if (0..=100).contains(&p) => p,
                _ => return fail("Please fix data entry errors first."),
            }
        };
        let old = e.cat.clone();
        e.cat.description = e.description.clone();
        e.cat.default_percent = percent;
        e.cat.is_hidden = e.hidden;
        e.cat.ebenefit_cat = EbenefitCategory(e.ebenefit as i64);
        if e.is_new {
            self.db.insert(&mut e.cat)?;
            e.is_new = false;
        } else {
            self.db.update(&e.cat, &old)?;
        }
        v.changed = true;
        self.ins_cats_fill(v)
    }

    /// Up / Down for a category (CovCats.MoveUp/MoveDown: the two orders set from their places in the list).
    pub fn ins_cat_move(&mut self, v: &mut InsCats, num: i64, up: bool) -> Result<()> {
        let cats = self.db.select::<CovCat>("ORDER BY CovOrder", ())?;
        let Some(i) = cats.iter().position(|c| c.cov_cat_num == num) else { return Ok(()) };
        let j = if up {
            if i == 0 {
                return Ok(());
            }
            i - 1
        } else {
            if i + 1 >= cats.len() {
                return Ok(());
            }
            i + 1
        };
        for (k, order) in [(i, j), (j, i)] {
            let mut c = cats[k].clone();
            c.cov_order = order as i32;
            self.db.update(&c, &cats[k])?;
        }
        v.changed = true;
        self.ins_cats_fill(v)
    }

    /// Whether FormInsSpanEdit asks "One of the codes is not a standard ADA code.  Use anyway?" first (en-US).
    pub fn ins_span_needs_question(from: &str, to: &str) -> bool {
        let ada = |t: &str| t.len() == 5 && t.starts_with('D') && t[1..].chars().all(|c| c.is_alphanumeric() || c == '_');
        !ada(from) || !ada(to)
    }

    /// FormInsSpanEdit's Save (after the question when asked): CovSpans.Validate, then insert or update.
    pub fn ins_span_save(&mut self, v: &mut InsCats, span: &CovSpan, from: &str, to: &str) -> Result<()> {
        if from.is_empty() || to.is_empty() {
            return fail("Codes not allowed to be blank.");
        }
        if code_cmp(to, from) == std::cmp::Ordering::Less {
            return fail("From Code must be less than To Code.  Remember that the comparison is alphabetical, not numeric.  For instance, 100 would come before 2, but after 02.");
        }
        let mut n = span.clone();
        n.from_code = from.into();
        n.to_code = to.into();
        if n.cov_span_num == 0 {
            self.db.insert(&mut n)?;
        } else {
            self.db.update(&n, span)?;
        }
        v.changed = true;
        self.ins_cats_fill(v)
    }

    pub fn ins_span_delete(&mut self, v: &mut InsCats, span: &CovSpan) -> Result<()> {
        self.db.execute("DELETE FROM covspan WHERE CovSpanNum = ?", (span.cov_span_num,))?;
        v.changed = true;
        self.ins_cats_fill(v)
    }

    /// Closing: the InsCats signal when anything changed.
    pub fn ins_cats_close(&mut self, v: &InsCats) -> Result<()> {
        if v.changed {
            ins_signal(self, InvalidType::InsCats)?;
        }
        Ok(())
    }
}

/// Insurance Filing Codes.
#[derive(Clone, Debug, Default)]
pub struct FilingCodes {
    pub codes: Vec<InsFilingCode>,
    pub groups: Vec<Def>,
    pub changed: bool,
}

impl FilingCodes {
    /// Description, Group, EclaimCode.
    pub fn rows(&self) -> Vec<Vec<String>> {
        self.codes
            .iter()
            .map(|c| {
                let g = if c.group_type > 0 { self.groups.iter().find(|d| d.def_num == c.group_type).map(|d| d.item_name.clone()).unwrap_or_default() } else { String::new() };
                vec![c.descript.clone(), g, c.eclaim_code.clone()]
            })
            .collect()
    }
}

/// FormInsFilingCodeEdit.
#[derive(Clone, Debug, Default)]
pub struct FilingCodeEdit {
    pub code: InsFilingCode,
    pub is_new: bool,
    pub descript: String,
    pub eclaim: String,
    pub group: i64,
    pub exclude_other: bool,
    pub subtypes: Vec<InsFilingCodeSubtype>,
    pub groups: Vec<Def>,
}

impl Session {
    fn filing_fill(&mut self, v: &mut FilingCodes) -> Result<()> {
        v.codes = self.db.select::<InsFilingCode>("ORDER BY ItemOrder", ())?;
        v.groups = self.db.select::<Def>("WHERE Category = ?", (DefCat::InsuranceFilingCodeGroup.0,))?;
        Ok(())
    }

    /// FormInsFilingCodes_Load: the item orders made 0, 1, 2... first.
    pub fn filing_codes_open(&mut self) -> Result<FilingCodes> {
        self.require(EnumPermType::Setup)?;
        let mut v = FilingCodes::default();
        self.filing_fill(&mut v)?;
        for (i, c) in v.codes.clone().iter().enumerate() {
            if c.item_order != i as i32 {
                let mut n = c.clone();
                n.item_order = i as i32;
                self.db.update(&n, c)?;
                v.changed = true;
            }
        }
        self.filing_fill(&mut v)?;
        Ok(v)
    }

    /// Up / Down: the two codes swap their orders. Returns the new selected index.
    pub fn filing_move(&mut self, v: &mut FilingCodes, idx: Option<usize>, up: bool) -> Result<Option<usize>> {
        let Some(i) = idx else { return fail("Please select an insurance filing code first.") };
        let j = if up {
            if i == 0 {
                return Ok(Some(i));
            }
            i - 1
        } else {
            if i + 1 >= v.codes.len() {
                return Ok(Some(i));
            }
            i + 1
        };
        let (a, b) = (v.codes[i].clone(), v.codes[j].clone());
        let (mut na, mut nb) = (a.clone(), b.clone());
        na.item_order = b.item_order;
        nb.item_order = a.item_order;
        self.db.update(&nb, &b)?;
        self.db.update(&na, &a)?;
        v.changed = true;
        self.filing_fill(v)?;
        Ok(Some(j))
    }

    /// Add (a new code at the end) or double-click.
    pub fn filing_edit_open(&mut self, v: &FilingCodes, num: Option<i64>) -> Result<FilingCodeEdit> {
        let (code, is_new) = match num {
            Some(n) => (self.db.select_one::<InsFilingCode>(n)?.ok_or_else(|| crate::Error("The code was deleted.".into()))?, false),
            None => (InsFilingCode { item_order: v.codes.len() as i32, ..Default::default() }, true),
        };
        let subtypes = self.db.select::<InsFilingCodeSubtype>("WHERE InsFilingCodeNum = ? AND InsFilingCodeNum > 0", (code.ins_filing_code_num,))?;
        Ok(FilingCodeEdit {
            descript: code.descript.clone(),
            eclaim: code.eclaim_code.clone(),
            group: code.group_type,
            exclude_other: code.exclude_other_coverage_on_pri_claims,
            groups: self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::InsuranceFilingCodeGroup.0,))?,
            subtypes,
            code,
            is_new,
        })
    }

    /// SaveFilingCode: insert the first time, update after.
    fn filing_store(&mut self, e: &mut FilingCodeEdit) -> Result<()> {
        let old = e.code.clone();
        e.code.descript = e.descript.clone();
        e.code.eclaim_code = e.eclaim.clone();
        e.code.group_type = e.group;
        e.code.exclude_other_coverage_on_pri_claims = e.exclude_other;
        if e.code.ins_filing_code_num <= 0 {
            self.db.insert(&mut e.code)?;
        } else {
            self.db.update(&e.code, &old)?;
        }
        Ok(())
    }

    /// Save.
    pub fn filing_edit_save(&mut self, v: &mut FilingCodes, e: &mut FilingCodeEdit) -> Result<()> {
        if e.descript.is_empty() {
            return fail("Please enter a description.");
        }
        if e.eclaim.is_empty() {
            return fail("Please enter an electronic claim code.");
        }
        self.filing_store(e)?;
        v.changed = true;
        self.filing_fill(v)
    }

    /// The subtype window's OK: a new subtype (the code saved first if new) or an edited one.
    pub fn filing_subtype_save(&mut self, e: &mut FilingCodeEdit, sub: &InsFilingCodeSubtype, descript: &str) -> Result<()> {
        let mut n = sub.clone();
        n.descript = descript.into();
        if n.ins_filing_code_subtype_num == 0 {
            if e.code.ins_filing_code_num <= 0 {
                self.filing_store(e)?;
            }
            n.ins_filing_code_num = e.code.ins_filing_code_num;
            self.db.insert(&mut n)?;
        } else {
            self.db.update(&n, sub)?;
        }
        e.subtypes = self.db.select::<InsFilingCodeSubtype>("WHERE InsFilingCodeNum = ?", (e.code.ins_filing_code_num,))?;
        Ok(())
    }

    /// Delete after "Delete this code?" (and Cancel on a new code that was saved for its subtypes): refused while plans
    /// use it.
    pub fn filing_edit_delete(&mut self, v: &mut FilingCodes, e: &FilingCodeEdit) -> Result<()> {
        let n = e.code.ins_filing_code_num;
        if n <= 0 {
            return Ok(());
        }
        let used = self.db.rows("SELECT COUNT(*) FROM insplan WHERE FilingCode=?", (n,))?[0][0].as_i64();
        if used != 0 {
            return fail("Already in use by insplans.");
        }
        self.db.execute("DELETE FROM insfilingcode WHERE InsFilingCodeNum = ?", (n,))?;
        self.db.execute("DELETE FROM insfilingcodesubtype WHERE InsFilingCodeNum = ?", (n,))?;
        v.changed = true;
        self.filing_fill(v)
    }

    /// Closing: the InsFilingCodes signal when anything changed.
    pub fn filing_codes_close(&mut self, v: &FilingCodes) -> Result<()> {
        if v.changed {
            ins_signal(self, InvalidType::InsFilingCodes)?;
        }
        Ok(())
    }
}
