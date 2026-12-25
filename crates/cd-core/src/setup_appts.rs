//! Setup > Appointments: Operatories (FormOperatories / FormOperatoryEdit: the list kept in memory and synced on
//! close, as 24.3 does), with Appointment Types and Recall Types in the submodules.
use crate::{fail, Result, Session};
use cd_model::*;

pub mod appt_types;
pub mod recall_types;
pub mod rules;
pub mod views;

/// An operatory in the window, with its Web Sched appointment types (None: never looked at, as 24.3's null lists).
#[derive(Clone, Debug, Default)]
pub struct OpRow {
    pub op: Operatory,
    pub wsnpa: Option<Vec<i64>>,
    pub wsep: Option<Vec<i64>>,
    /// Operatory.IsInHQView: in a headquarters appointment view (true for safety on new rows, as 24.3).
    pub in_hq_view: bool,
}

/// The Operatories window.
#[derive(Clone, Debug, Default)]
pub struct OpsSetup {
    pub ops: Vec<OpRow>,
    pub old: Vec<Operatory>,
    pub provs: Vec<(i64, String)>,
    /// Clinics on: the clinic picker (All, then the user's clinics) with its pick, and every clinic's abbreviation.
    pub clinics_on: bool,
    pub clinic_choices: Vec<(i64, String)>,
    pub clinic_sel: i64,
    pub clinic_abbrs: Vec<(i64, String)>,
}

impl OpsSetup {
    /// The list indexes the grid shows: every operatory, or with a clinic picked only that clinic's.
    pub fn shown(&self) -> Vec<usize> {
        (0..self.ops.len()).filter(|&i| !self.clinics_on || self.clinic_sel == crate::clinics_setup::ALL || self.ops[i].op.clinic_num == self.clinic_sel).collect()
    }

    fn prov(&self, n: i64) -> String {
        self.provs.iter().find(|p| p.0 == n).map(|p| p.1.clone()).unwrap_or_default()
    }

    /// FillGrid: Op Name, Abbrev, IsHidden, (Clinic,) Provider, Hygienist, IsHygiene, IsWebSched, IsNewPat, IsExistPat.
    pub fn rows(&self) -> Vec<Vec<String>> {
        let x = |b: bool| if b { "X".to_string() } else { String::new() };
        self.shown()
            .into_iter()
            .map(|i| &self.ops[i])
            .map(|r| {
                let o = &r.op;
                let mut row = vec![o.op_name.clone(), o.abbrev.clone(), x(o.is_hidden)];
                if self.clinics_on {
                    row.push(self.clinic_abbrs.iter().find(|c| c.0 == o.clinic_num).map(|c| c.1.clone()).unwrap_or_default());
                }
                row.extend([
                    self.prov(o.prov_dentist),
                    self.prov(o.prov_hygienist),
                    x(o.is_hygiene),
                    x(o.is_web_sched),
                    x(r.wsnpa.as_ref().is_some_and(|l| !l.is_empty())),
                    x(r.wsep.as_ref().is_some_and(|l| !l.is_empty())),
                ]);
                row
            })
            .collect()
    }

    /// Up (true) or Down: the item orders of the row and its neighbour swapped, the list re-sorted by item order.
    pub fn move_row(&mut self, i: usize, up: bool) -> Result<Option<usize>> {
        if i >= self.ops.len() {
            return fail("You must first select a row.");
        }
        // `i` is the grid row; its neighbour is the grid's row above or below.
        let shown = self.shown();
        if i >= shown.len() {
            return fail("You must first select a row.");
        }
        let gj = if up {
            if i == 0 {
                return Ok(Some(i));
            }
            i - 1
        } else {
            if i + 1 == shown.len() {
                return Ok(Some(i));
            }
            i + 1
        };
        let (li, lj) = (shown[i], shown[gj]);
        // CanReorderOps: with a clinic picked, operatories in a headquarters view keep their order.
        if self.clinics_on && self.clinic_sel != crate::clinics_setup::ALL && (self.ops[li].in_hq_view || self.ops[lj].in_hq_view) {
            let abbr = self.clinic_choices.iter().find(|c| c.0 == self.clinic_sel).map(|c| c.1.clone()).unwrap_or_default();
            return fail(format!(
                "You cannot change the order of the Operatories '{}' and '{}' with Clinic '{abbr}' selected because it is also a member of a Headquarters Appointment View. You must set your clinic selection to 'All' to reorder these operatories.",
                self.ops[li].op.abbrev, self.ops[lj].op.abbrev
            ));
        }
        let a = self.ops[li].op.item_order;
        self.ops[li].op.item_order = self.ops[lj].op.item_order;
        self.ops[lj].op.item_order = a;
        // _listOperatories.OrderBy(ItemOrder): stable, from the list's order before the move.
        let mut sorted = self.ops.clone();
        sorted.sort_by_key(|r| r.op.item_order);
        self.ops = sorted;
        Ok(Some(gj))
    }
}

/// The operatory window.
#[derive(Clone, Debug, Default)]
pub struct OpEdit {
    pub row: OpRow,
    pub is_new: bool,
    /// The list index (existing) or the item order a new one goes to.
    pub index: usize,
    pub types: Vec<Def>,
    pub wsnpa_names: String,
    pub wsep_names: String,
}

impl Session {
    /// FormOperatories_Load: the operatories by item order with their Web Sched links.
    pub fn ops_setup_open(&mut self) -> Result<OpsSetup> {
        self.require(EnumPermType::Setup)?;
        let ops = self.db.select::<Operatory>("ORDER BY ItemOrder", ())?;
        let links = self.db.select::<DefLink>("WHERE LinkType = ?", (DefLinkType::Operatory.0,))?;
        let defs = self.db.select::<Def>("WHERE Category IN (?, ?)", (DefCat::WebSchedNewPatApptTypes.0, DefCat::WebSchedExistingApptTypes.0))?;
        let in_cat = |n: i64, c: DefCat| defs.iter().any(|d| d.def_num == n && d.category == c);
        let hq_ops: Vec<i64> = self
            .db
            .rows("SELECT apptviewitem.OpNum FROM apptviewitem INNER JOIN apptview ON apptview.ApptViewNum=apptviewitem.ApptViewNum AND apptview.ClinicNum=0 GROUP BY apptviewitem.OpNum", ())?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        let rows = ops
            .iter()
            .map(|o| {
                let mine: Vec<&DefLink> = links.iter().filter(|l| l.f_key == o.operatory_num).collect();
                let np: Vec<i64> = mine.iter().filter(|l| in_cat(l.def_num, DefCat::WebSchedNewPatApptTypes)).map(|l| l.def_num).collect();
                let ep: Vec<i64> = mine.iter().filter(|l| in_cat(l.def_num, DefCat::WebSchedExistingApptTypes)).map(|l| l.def_num).collect();
                OpRow { op: o.clone(), wsnpa: (!np.is_empty()).then_some(np), wsep: (!ep.is_empty()).then_some(ep), in_hq_view: hq_ops.contains(&o.operatory_num) }
            })
            .collect();
        let provs = self.db.select::<Provider>("", ())?.into_iter().map(|p| (p.prov_num, p.abbr)).collect();
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let user = self.user.clone();
        let (clinic_choices, clinic_sel) = if clinics_on { crate::clinics_setup::picker(&mut self.db, &user, true, false, "Headquarters")? } else { (vec![], crate::clinics_setup::ALL) };
        let clinic_abbrs = crate::clinics::all(&mut self.db)?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect();
        Ok(OpsSetup { ops: rows, old: ops, provs, clinics_on, clinic_choices, clinic_sel, clinic_abbrs })
    }

    fn def_names(&mut self, nums: &Option<Vec<i64>>) -> Result<String> {
        let mut out = vec![];
        for n in nums.iter().flatten() {
            if let Some(d) = self.db.select_one::<Def>(*n)? {
                out.push(d.item_name);
            }
        }
        Ok(out.join(", "))
    }

    /// Double-click (index) or Add (new, at the selected row's position or the end).
    pub fn op_edit_open(&mut self, v: &OpsSetup, index: Option<usize>, selected: Option<usize>) -> Result<OpEdit> {
        let (row, is_new, index) = match index {
            Some(i) => (v.ops[i].clone(), false, i),
            None => {
                let order = selected.unwrap_or(v.ops.len());
                // butAdd: with a clinic picked the new operatory is that clinic's, and not in a headquarters view.
                let mut op = Operatory { item_order: order as i32, ..Default::default() };
                let mut in_hq_view = true;
                if v.clinics_on && v.clinic_sel != crate::clinics_setup::ALL && v.clinic_sel != -1 {
                    op.clinic_num = v.clinic_sel;
                    in_hq_view = false;
                }
                (OpRow { op, wsnpa: None, wsep: None, in_hq_view }, true, order)
            }
        };
        let types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::OperatoryTypes.0,))?;
        let wsnpa_names = self.def_names(&row.wsnpa)?;
        let wsep_names = self.def_names(&row.wsep)?;
        Ok(OpEdit { row, is_new, index, types, wsnpa_names, wsep_names })
    }

    /// The providers offered (none first): FillCombosProv, Providers.GetProvsForClinic(the window's clinic).
    pub fn op_edit_provs(&mut self) -> Result<Vec<(i64, String)>> {
        self.op_edit_provs_for(0)
    }

    pub fn op_edit_provs_for(&mut self, clinic_num: i64) -> Result<Vec<(i64, String)>> {
        let mut out = vec![(0, "None".to_string())];
        out.extend(crate::clinics_setup::provs_for_clinic(&mut self.db, clinic_num)?.into_iter().map(|p| (p.prov_num, p.abbr)));
        Ok(out)
    }

    /// The operatory window's clinic box (clinics on): "None" (headquarters) and the user's clinics.
    pub fn op_edit_clinics(&mut self) -> Result<Vec<(i64, String)>> {
        let user = self.user.clone();
        Ok(crate::clinics_setup::picker(&mut self.db, &user, false, true, "None")?.0)
    }

    /// Save in the operatory window: the checks, then the row changed in the list (a new one inserted at its place
    /// and every item order renumbered). Nothing is written until the list closes.
    pub fn op_edit_save(&mut self, v: &mut OpsSetup, e: &mut OpEdit) -> Result<()> {
        if e.row.op.op_name.is_empty() {
            return fail("Operatory name cannot be blank.");
        }
        if e.row.op.is_hidden {
            let n = self.db.rows(
                "SELECT COUNT(*) FROM appointment WHERE Op = ? AND AptStatus NOT IN (3) AND AptDateTime > NOW()",
                (e.row.op.operatory_num,),
            )?[0][0]
                .as_i64();
            if n > 0 {
                e.row.op.is_hidden = false;
                return fail("Operatory cannot be hidden if there are future appointments.");
            }
        }
        // The Web Sched lists become set (possibly empty) once the window saves.
        e.row.wsnpa = Some(e.row.wsnpa.clone().unwrap_or_default());
        e.row.wsep = Some(e.row.wsep.clone().unwrap_or_default());
        if e.is_new {
            let at = (e.row.op.item_order as usize).min(v.ops.len());
            v.ops.insert(at, e.row.clone());
            for (i, r) in v.ops.iter_mut().enumerate() {
                r.op.item_order = i as i32;
            }
        } else {
            v.ops[e.index] = e.row.clone();
        }
        Ok(())
    }

    /// FormOperatories_Closing (ReorderAndSync): item orders renumbered by position, the list synced with the
    /// database (inserts, then changed columns), the Web Sched links synced, and the Operatories signal.
    pub fn ops_setup_close(&mut self, v: &mut OpsSetup) -> Result<()> {
        for (i, r) in v.ops.iter_mut().enumerate() {
            r.op.item_order = i as i32;
        }
        // Crud Sync: both lists sorted by key (List.Sort), new rows (key 0) inserted first.
        let mut order: Vec<usize> = (0..v.ops.len()).collect();
        crate::dotnet_sort::sort_by(&mut order, |a, b| v.ops[*a].op.operatory_num.cmp(&v.ops[*b].op.operatory_num));
        for &i in &order {
            if v.ops[i].op.operatory_num == 0 {
                let mut o = v.ops[i].op.clone();
                self.db.insert(&mut o)?;
                v.ops[i].op = o;
            }
        }
        for &i in &order {
            let o = &v.ops[i].op;
            if let Some(old) = v.old.iter().find(|x| x.operatory_num == o.operatory_num) {
                if old != o {
                    self.db.update(o, old)?;
                }
            }
        }
        let links = self.db.select::<DefLink>("WHERE LinkType = ?", (DefLinkType::Operatory.0,))?;
        for (cat, np) in [(DefCat::WebSchedNewPatApptTypes, true), (DefCat::WebSchedExistingApptTypes, false)] {
            let cat_defs: Vec<i64> = self.db.select::<Def>("WHERE Category = ?", (cat.0,))?.into_iter().map(|d| d.def_num).collect();
            for r in &v.ops {
                let Some(want) = (if np { &r.wsnpa } else { &r.wsep }) else { continue };
                let have: Vec<&DefLink> = links.iter().filter(|l| l.f_key == r.op.operatory_num && cat_defs.contains(&l.def_num)).collect();
                for l in have.iter().filter(|l| !want.contains(&l.def_num)) {
                    self.db.execute("DELETE FROM deflink WHERE DefLinkNum = ?", (l.def_link_num,))?;
                }
                for d in want.iter().filter(|d| !have.iter().any(|l| l.def_num == **d)) {
                    let mut l = DefLink { def_num: *d, f_key: r.op.operatory_num, link_type: DefLinkType::Operatory, ..Default::default() };
                    self.db.insert(&mut l)?;
                }
            }
        }
        let mut sig = Signalod { i_type: InvalidType::Operatories, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        v.old = v.ops.iter().map(|r| r.op.clone()).collect();
        Ok(())
    }
}
