//! The ortho chart's setup windows: the display fields per tab (FormDisplayFieldsOrthoChart), a field's window
//! (FormDisplayFieldOrthoEdit) and the tabs (FormOrthoChartSetup, FrmOrthoChartTabEdit).
//!
//! 24.3 keeps display fields as objects shared between its lists, compared by reference; here they live in one list
//! (`fields`) and the tab lists hold indexes into it.
use crate::grid::{cells, Grid, GridColumn};
use crate::{fail, Result, Session};
use cd_model::*;

/// A display field and whether it is not yet in the database (24.3's IsNew).
#[derive(Clone, Debug, Default)]
pub struct SField {
    pub f: DisplayField,
    pub is_new: bool,
    /// Made by GetAllAvailableList with DisplayField's constructor, which leaves PickList null: 24.3's setup grid then
    /// calls it a pick list and its window opens on Pick List (null is not ""), though the chart treats it as text.
    pub pick_null: bool,
}

/// A tab link, with the new field it was made for (24.3's TagOD) while that field has no key.
#[derive(Clone, Debug, Default)]
pub struct SLink {
    pub l: OrthoChartTabLink,
    pub is_new: bool,
    pub tag: Option<usize>,
}

/// The fields of a tab (OrthoChartTabFields); `tab` None is the list of fields on no tab ("orphaned").
#[derive(Clone, Debug, Default)]
pub struct SGroup {
    pub tab: Option<OrthoChartTab>,
    pub fields: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct OrthoSetup {
    pub tabs: Vec<OrthoChartTab>,
    pub links: Vec<SLink>,
    links_db: Vec<OrthoChartTabLink>,
    pub fields: Vec<SField>,
    /// _listDisplayFieldsAll: the fields as loaded (indexes into `fields`).
    all: Vec<usize>,
    pub groups: Vec<SGroup>,
    pub combo: usize,
    pub changed: bool,
    /// The available list as last filled (indexes into `fields`).
    pub avail: Vec<usize>,
}

/// The field window (FormDisplayFieldOrthoEdit).
#[derive(Clone, Debug, Default)]
pub struct FieldEdit {
    pub field: usize,
    /// The tab link being edited; a new one is added to the list on OK.
    pub link: SLink,
    pub link_is_added: bool,
    link_index: Option<usize>,
    pub description: String,
    pub description_override: String,
    pub width: String,
    /// 0 Text, 1 Pick List, 2 Signature, 3 Provider.
    pub kind: u8,
    pub pick_list: String,
}

/// The tab setup window (FormOrthoChartSetup): every tab, hidden ones too.
#[derive(Clone, Debug, Default)]
pub struct TabSetup {
    pub tabs: Vec<OrthoChartTab>,
    db: Vec<OrthoChartTab>,
}

impl OrthoSetup {
    fn group_of_tab(&self, tab_num: i64) -> Option<usize> {
        self.groups.iter().position(|g| g.tab.as_ref().is_some_and(|t| t.ortho_chart_tab_num == tab_num))
    }

    fn orphans(&self) -> Option<usize> {
        self.groups.iter().position(|g| g.tab.is_none())
    }

    /// GetSelectedFields.
    pub fn selected(&self) -> usize {
        self.group_of_tab(self.tabs[self.combo].ortho_chart_tab_num).unwrap_or(0)
    }

    /// GetAllFields: every field of every group (the orphaned ones optionally), each once, in first-seen order.
    fn all_fields(&self, with_orphans: bool) -> Vec<usize> {
        let mut out = vec![];
        for g in &self.groups {
            if !with_orphans && g.tab.is_none() {
                continue;
            }
            for &f in &g.fields {
                if !out.contains(&f) {
                    out.push(f);
                }
            }
        }
        out
    }

    fn link_for(&self, tab_num: i64, field: usize) -> Option<usize> {
        let f = &self.fields[field];
        if f.is_new {
            return self.links.iter().position(|l| l.is_new && l.l.ortho_chart_tab_num == tab_num && l.tag.is_some_and(|t| self.fields[t].f.description == f.f.description));
        }
        self.links.iter().position(|l| l.l.ortho_chart_tab_num == tab_num && l.l.display_field_num == f.f.display_field_num)
    }

    /// FillGrids: the tab's fields (description, type, width) and the available list.
    pub fn grid(&mut self) -> Grid {
        let mut g = Grid::default();
        g.title = self.tabs[0].tab_name.clone();
        g.columns = vec![GridColumn { heading: "Description".into(), width: 200.0 }, GridColumn { heading: "Type".into(), width: 80.0 }, GridColumn { heading: "Width".into(), width: 60.0 }];
        let gi = self.selected();
        let tab_num = self.groups[gi].tab.as_ref().map_or(0, |t| t.ortho_chart_tab_num);
        let mut avail = self.all_fields(true);
        for &fi in &self.groups[gi].fields.clone() {
            if let Some(p) = avail.iter().position(|&x| x == fi) {
                avail.remove(p);
            }
            let f = &self.fields[fi].f;
            let mut d = f.description.clone();
            if !f.description_override.is_empty() {
                d += &format!(" ({})", f.description_override);
            }
            let kind = if !f.pick_list.is_empty() || self.fields[fi].pick_null {
                "PickList"
            } else if f.internal_name == "Signature" {
                "Signature"
            } else if f.internal_name == "Provider" {
                "Provider"
            } else {
                "Text"
            };
            let mut width = f.column_width;
            // 24.3 looks the link up among the tab's links by DisplayFieldNum, or for a new field by its description.
            let link = if self.fields[fi].is_new {
                self.links.iter().find(|l| l.l.ortho_chart_tab_num == tab_num && l.is_new && l.tag.is_some_and(|t| self.fields[t].f.description == f.description))
            } else {
                self.links.iter().find(|l| l.l.ortho_chart_tab_num == tab_num && l.l.display_field_num == f.display_field_num)
            };
            if let Some(l) = link {
                if l.l.column_width_override > 0 {
                    width = l.l.column_width_override;
                }
            }
            let r = g.add(cells(vec![d, kind.to_string(), width.to_string()]));
            r.key = fi as i64;
        }
        self.avail = avail;
        g
    }

    /// The available list's texts.
    pub fn avail_names(&self) -> Vec<String> {
        self.avail.iter().map(|&i| self.fields[i].f.description.clone()).collect()
    }

    /// butLeft_Click: a typed new field, or the chosen available fields.
    pub fn add(&mut self, custom: &str, chosen: &[usize]) -> Result<()> {
        if chosen.is_empty() && custom.is_empty() {
            return fail("Please select an item in the list on the right or create a new field first.");
        }
        let gi = self.selected();
        if !custom.is_empty() {
            if self.groups[gi].fields.iter().any(|&f| self.fields[f].f.description == custom) {
                return fail("That field is already displaying.");
            }
            if let Some(f) = self.all_fields(true).into_iter().find(|&f| self.fields[f].f.description == custom) {
                self.groups[gi].fields.push(f);
                self.changed = true;
                return Ok(());
            }
            let f = DisplayField { internal_name: String::new(), column_width: 100, category: DisplayFieldCategory::OrthoChart, description: custom.into(), pick_list: String::new(), ..Default::default() };
            self.fields.push(SField { f, is_new: true, pick_null: false });
            let n = self.fields.len() - 1;
            self.groups[gi].fields.push(n);
        } else {
            let orphans = self.orphans();
            for &c in chosen {
                let f = self.avail[c];
                self.groups[gi].fields.push(f);
                if let Some(o) = orphans {
                    if let Some(p) = self.groups[o].fields.iter().position(|&x| x == f) {
                        self.groups[o].fields.remove(p);
                    }
                }
            }
        }
        self.changed = true;
        Ok(())
    }

    fn in_other_tab(&self, field: usize) -> bool {
        let name = &self.tabs[self.combo].tab_name;
        let num = self.fields[field].f.display_field_num;
        self.groups.iter().filter(|g| g.tab.as_ref().is_some_and(|t| &t.tab_name != name)).any(|g| g.fields.iter().any(|&f| self.fields[f].f.display_field_num == num))
    }

    /// butRight_Click's question, when a field to remove is on no other tab and patients have values for it.
    pub fn remove_question(&mut self, s: &mut Session, rows: &[usize]) -> Result<Option<String>> {
        if rows.is_empty() {
            return fail("Please select an item in the grid on the left first.");
        }
        let gi = self.selected();
        let fs: Vec<usize> = rows.iter().map(|&r| self.groups[gi].fields[r]).collect();
        if fs.len() == 1 {
            if !self.in_other_tab(fs[0]) && in_use(s, &self.fields[fs[0]].f.description)? {
                return Ok(Some("You should not remove this field because it's already in use by patients. Remove anyway?".into()));
            }
            return Ok(None);
        }
        let mut used = vec![];
        for &f in &fs {
            if !self.in_other_tab(f) && in_use(s, &self.fields[f].f.description)? {
                used.push(self.fields[f].f.description.clone());
            }
        }
        if used.is_empty() {
            return Ok(None);
        }
        let mut msg = "You should not remove the following fields because they are already in use by patients:\r\n".to_string();
        for u in used {
            msg += &format!("{u}\r\n");
        }
        msg += "Remove anyway?";
        Ok(Some(msg))
    }

    /// The removal itself (after OK, or when nothing needed asking).
    pub fn remove(&mut self, rows: &[usize]) {
        let gi = self.selected();
        let mut sorted = rows.to_vec();
        sorted.sort();
        let mut removed = vec![];
        for &r in sorted.iter().rev() {
            let f = self.groups[gi].fields[r];
            removed.push(f);
            self.groups[gi].fields.remove(r);
        }
        for f in removed {
            let num = self.fields[f].f.display_field_num;
            let still = self.groups.iter().filter(|g| g.tab.is_some()).any(|g| g.fields.iter().any(|&x| self.fields[x].f.display_field_num == num));
            if still {
                continue;
            }
            match self.orphans() {
                None => self.groups.push(SGroup { tab: None, fields: vec![f] }),
                Some(o) => self.groups[o].fields.push(f),
            }
        }
        self.changed = true;
    }

    /// butUp_Click: each selected field swaps with the one above.
    pub fn up(&mut self, rows: &[usize]) -> Result<Vec<usize>> {
        if rows.is_empty() {
            return fail("Please select an item in the grid first.");
        }
        if rows[0] == 0 {
            return Ok(rows.to_vec());
        }
        let gi = self.selected();
        for &r in rows {
            self.groups[gi].fields.swap(r - 1, r);
        }
        self.changed = true;
        Ok(rows.iter().map(|r| r - 1).collect())
    }

    /// butDown_Click.
    pub fn down(&mut self, rows: &[usize]) -> Result<Vec<usize>> {
        if rows.is_empty() {
            return fail("Please select an item in the grid first.");
        }
        let gi = self.selected();
        if *rows.last().unwrap() == self.groups[gi].fields.len() - 1 {
            return Ok(rows.to_vec());
        }
        for &r in rows.iter().rev() {
            self.groups[gi].fields.swap(r, r + 1);
        }
        self.changed = true;
        Ok(rows.iter().map(|r| r + 1).collect())
    }

    /// gridMain_CellDoubleClick: the field's window, with the tab's link (a new link when there is none).
    pub fn edit_open(&self, row: usize) -> FieldEdit {
        let gi = self.selected();
        let fi = self.groups[gi].fields[row];
        let tab_num = self.tabs[self.combo].ortho_chart_tab_num;
        let index = self.link_for(tab_num, fi);
        let (link, added) = match index {
            Some(i) => (self.links[i].clone(), false),
            None => (SLink { l: OrthoChartTabLink { ortho_chart_tab_num: tab_num, display_field_num: self.fields[fi].f.display_field_num, column_width_override: 0, ..Default::default() }, is_new: true, tag: Some(fi) }, true),
        };
        let f = &self.fields[fi].f;
        let width = if link.l.column_width_override > 0 { link.l.column_width_override } else { f.column_width };
        let kind = if !f.pick_list.is_empty() || self.fields[fi].pick_null {
            1
        } else if f.internal_name == "Signature" {
            2
        } else if f.internal_name == "Provider" {
            3
        } else {
            0
        };
        FieldEdit { field: fi, link, link_is_added: added, link_index: index, description: f.description.clone(), description_override: f.description_override.clone(), width: width.to_string(), kind, pick_list: f.pick_list.clone() }
    }

    /// FormDisplayFieldOrthoEdit's Save, then the list window's update. The link is always given here, so the width
    /// is the tab's override (0 when it equals the field's own width).
    pub fn edit_save(&mut self, e: &FieldEdit) -> Result<()> {
        let width: Option<i32> = e.width.trim().parse().ok().filter(|w| (1..=2000).contains(w));
        let Some(width) = width else { return fail("Please fix data entry errors first.") };
        if e.description.trim().is_empty() {
            return fail("Internal Name cannot be blank.");
        }
        let all = self.all_fields(true);
        if all.iter().any(|&f| f != e.field && self.fields[f].f.description == e.description) {
            return fail("An ortho chart field with that Internal Name already exists.");
        }
        if e.kind == 1 && e.pick_list.is_empty() {
            return fail("Pick list values must be entered first");
        }
        let mut link = e.link.clone();
        {
            let f = &mut self.fields[e.field].f;
            f.description = e.description.clone();
            f.description_override = e.description_override.clone();
            link.l.column_width_override = if width == f.column_width { 0 } else { width };
            f.internal_name = match e.kind {
                2 => "Signature".into(),
                3 => "Provider".into(),
                _ => String::new(),
            };
            f.pick_list = e.pick_list.clone();
        }
        self.fields[e.field].pick_null = false;
        match e.link_index {
            Some(i) => self.links[i] = link,
            None => self.links.push(link),
        }
        self.changed = true;
        Ok(())
    }

    /// butSetupTabs_Click after the tab window's OK: the tab list is read again; a tab's fields stay as they were.
    pub fn tabs_changed(&mut self, s: &mut Session) -> Result<()> {
        let old = std::mem::take(&mut self.groups);
        self.tabs = visible_tabs(s)?;
        for t in self.tabs.clone() {
            match old.iter().find(|g| g.tab.as_ref().is_some_and(|x| x.ortho_chart_tab_num == t.ortho_chart_tab_num)) {
                Some(g) => self.groups.push(SGroup { tab: Some(t), fields: g.fields.clone() }),
                None => {
                    let mut fs = vec![];
                    for l in self.links.iter().filter(|l| l.l.ortho_chart_tab_num == t.ortho_chart_tab_num) {
                        fs.extend(self.all.iter().copied().filter(|&f| self.fields[f].f.display_field_num == l.l.display_field_num));
                    }
                    self.groups.push(SGroup { tab: Some(t), fields: fs });
                }
            }
        }
        self.groups.extend(old.into_iter().filter(|g| g.tab.is_none()));
        self.combo = 0;
        Ok(())
    }
}

fn visible_tabs(s: &mut Session) -> Result<Vec<OrthoChartTab>> {
    Ok(s.db.select::<OrthoChartTab>("ORDER BY ItemOrder", ())?.into_iter().filter(|t| !t.is_hidden).collect())
}

/// OrthoCharts.IsInUse.
fn in_use(s: &mut Session, name: &str) -> Result<bool> {
    Ok(s.db.rows("SELECT COUNT(*) FROM orthochart WHERE FieldName = ?", (name,))?[0][0].as_i64() > 0)
}

impl Session {
    /// FormDisplayFieldsOrthoChart_Load (Setup permission, as the ortho chart's Setup menu and Display Fields ask).
    pub fn ortho_setup_open(&mut self) -> Result<OrthoSetup> {
        self.require(EnumPermType::Setup)?;
        let tabs = visible_tabs(self)?;
        if tabs.is_empty() {
            return fail("The ortho chart has no visible tabs.");
        }
        let links_db = self.db.select::<OrthoChartTabLink>("ORDER BY ItemOrder", ())?;
        // DisplayFields.GetAllAvailableList(OrthoChart): the saved fields, then a new one for each field name patients
        // have values for (and "Signature") that no saved field has.
        let mut fields: Vec<SField> = self.db.select::<DisplayField>("WHERE Category = ? ORDER BY ItemOrder", (DisplayFieldCategory::OrthoChart.0,))?.into_iter().map(|f| SField { f, is_new: false, pick_null: false }).collect();
        let mut names: Vec<String> = self.db.rows_text("SELECT FieldName FROM orthochart GROUP BY FieldName")?.into_iter().map(|r| r[0].as_str().to_string()).collect();
        names.push("Signature".into());
        let mut seen = vec![];
        for n in names {
            if seen.contains(&n) {
                continue;
            }
            seen.push(n.clone());
            if fields.iter().any(|f| f.f.description == n) {
                continue;
            }
            fields.push(SField { f: DisplayField { internal_name: String::new(), column_width: 20, category: DisplayFieldCategory::OrthoChart, description: n, ..Default::default() }, is_new: true, pick_null: true });
        }
        let all: Vec<usize> = (0..fields.len()).collect();
        let mut groups = vec![];
        for t in &tabs {
            let mut fs = vec![];
            for l in links_db.iter().filter(|l| l.ortho_chart_tab_num == t.ortho_chart_tab_num) {
                fs.extend(all.iter().copied().filter(|&f| fields[f].f.display_field_num == l.display_field_num));
            }
            groups.push(SGroup { tab: Some(t.clone()), fields: fs });
        }
        let orphaned: Vec<usize> = all.iter().copied().filter(|&f| fields[f].f.display_field_num == 0 || !links_db.iter().any(|l| l.display_field_num == fields[f].f.display_field_num)).collect();
        if !orphaned.is_empty() {
            groups.push(SGroup { tab: None, fields: orphaned });
        }
        Ok(OrthoSetup { tabs, links: links_db.iter().map(|l| SLink { l: l.clone(), is_new: false, tag: None }).collect(), links_db, fields, all, groups, combo: 0, changed: false, avail: vec![] })
    }

    /// butSave_Click.
    pub fn ortho_setup_save(&mut self, st: &mut OrthoSetup) -> Result<()> {
        let orphans = st.orphans();
        if !st.changed && orphans.is_some_and(|o| st.groups[o].fields.iter().all(|&f| st.fields[f].f.display_field_num == 0)) {
            return Ok(());
        }
        let all = st.all_fields(false);
        let sigs: Vec<String> = all.iter().filter(|&&f| st.fields[f].f.internal_name == "Signature").map(|&f| st.fields[f].f.description.clone()).collect();
        if sigs.len() > 1 {
            return fail(format!("Only one display field can be a signature field.  Fields that have the signature field checkbox checked: {}", sigs.join(", ")));
        }
        for &f in &all {
            if st.fields[f].f.display_field_num == 0 {
                let mut d = st.fields[f].f.clone();
                self.db.insert(&mut d)?;
                st.fields[f].f.display_field_num = d.display_field_num;
            } else {
                let new = st.fields[f].f.clone();
                if let Some(old) = self.db.select_one::<DisplayField>(new.display_field_num)? {
                    self.db.update(&new, &old)?;
                }
            }
        }
        let mut i = st.links.len();
        while i > 0 {
            i -= 1;
            let l = st.links[i].clone();
            let Some(gi) = st.group_of_tab(l.l.ortho_chart_tab_num) else { continue };
            let found = if l.is_new {
                let desc = l.tag.map(|t| st.fields[t].f.description.clone()).unwrap_or_default();
                st.groups[gi].fields.iter().position(|&f| st.fields[f].f.description == desc)
            } else {
                st.groups[gi].fields.iter().position(|&f| st.fields[f].f.display_field_num == l.l.display_field_num)
            };
            match found {
                None => {
                    st.links.remove(i);
                }
                Some(p) => st.links[i].l.item_order = p as i32,
            }
        }
        for gi in 0..st.groups.len() {
            let Some(tab) = st.groups[gi].tab.clone() else { continue };
            for j in 0..st.groups[gi].fields.len() {
                let f = st.groups[gi].fields[j];
                let num = st.fields[f].f.display_field_num;
                let mut link = st.links.iter().position(|l| l.l.ortho_chart_tab_num == tab.ortho_chart_tab_num && l.l.display_field_num == num);
                if st.fields[f].is_new {
                    let desc = st.fields[f].f.description.clone();
                    link = st.links.iter().position(|l| l.is_new && l.l.ortho_chart_tab_num == tab.ortho_chart_tab_num && l.tag.is_some_and(|t| st.fields[t].f.description == desc));
                    if let Some(k) = link {
                        st.links[k].l.display_field_num = num;
                    }
                }
                if link.is_some() {
                    continue;
                }
                // IndexOf: the first place the field is in the tab's list.
                let order = st.groups[gi].fields.iter().position(|&x| x == f).unwrap_or(j);
                st.links.push(SLink { l: OrthoChartTabLink { item_order: order as i32, ortho_chart_tab_num: tab.ortho_chart_tab_num, display_field_num: num, ..Default::default() }, is_new: false, tag: None });
            }
        }
        if let Some(o) = orphans {
            for &f in &st.groups[o].fields.clone() {
                if st.fields[f].f.display_field_num != 0 {
                    self.db.execute("DELETE FROM displayfield WHERE DisplayFieldNum = ?", (st.fields[f].f.display_field_num,))?;
                }
            }
        }
        // OrthoChartTabLinks.Sync against the cache as the window loaded it.
        let mut new: Vec<OrthoChartTabLink> = st.links.iter().map(|l| l.l.clone()).collect();
        let mut old = st.links_db.clone();
        new.sort_by_key(|l| l.ortho_chart_tab_link_num);
        old.sort_by_key(|l| l.ortho_chart_tab_link_num);
        let (mut a, mut b) = (0, 0);
        let (mut ins, mut upd, mut del) = (vec![], vec![], vec![]);
        while a < new.len() || b < old.len() {
            match (new.get(a), old.get(b)) {
                (Some(n), None) => {
                    ins.push(n.clone());
                    a += 1;
                }
                (None, Some(o)) => {
                    del.push(o.ortho_chart_tab_link_num);
                    b += 1;
                }
                (Some(n), Some(o)) if n.ortho_chart_tab_link_num < o.ortho_chart_tab_link_num => {
                    ins.push(n.clone());
                    a += 1;
                }
                (Some(n), Some(o)) if n.ortho_chart_tab_link_num > o.ortho_chart_tab_link_num => {
                    del.push(o.ortho_chart_tab_link_num);
                    b += 1;
                }
                (Some(n), Some(o)) => {
                    upd.push((n.clone(), o.clone()));
                    a += 1;
                    b += 1;
                }
                (None, None) => break,
            }
        }
        for mut l in ins {
            self.db.insert(&mut l)?;
        }
        for (n, o) in upd {
            self.db.update(&n, &o)?;
        }
        if !del.is_empty() {
            let list: Vec<String> = del.iter().map(|x| x.to_string()).collect();
            self.db.execute(&format!("DELETE FROM orthocharttablink WHERE OrthoChartTabLinkNum IN ({})", list.join(",")), ())?;
        }
        crate::setup_provs::signal(self, InvalidType::OrthoChartTabs)?;
        crate::setup_provs::signal(self, InvalidType::DisplayFields)?;
        Ok(())
    }

    /// FormOrthoChartSetup_Load: every tab in ItemOrder.
    pub fn ortho_tabs_open(&mut self) -> Result<TabSetup> {
        let tabs = self.db.select::<OrthoChartTab>("ORDER BY ItemOrder", ())?;
        Ok(TabSetup { tabs: tabs.clone(), db: tabs })
    }

    /// butSave_Click: item orders from the list, at least one tab shown, then OrthoChartTabs.Sync and the signal.
    pub fn ortho_tabs_save(&mut self, t: &mut TabSetup) -> Result<()> {
        let mut visible = false;
        for (i, tab) in t.tabs.iter_mut().enumerate() {
            tab.item_order = i as i32;
            if !tab.is_hidden {
                visible = true;
            }
        }
        if !visible {
            return fail("At least one tab must not be hidden.");
        }
        let mut new = t.tabs.clone();
        let mut old = t.db.clone();
        new.sort_by_key(|x| x.ortho_chart_tab_num);
        old.sort_by_key(|x| x.ortho_chart_tab_num);
        let (mut a, mut b) = (0, 0);
        let (mut ins, mut upd, mut del) = (vec![], vec![], vec![]);
        while a < new.len() || b < old.len() {
            match (new.get(a), old.get(b)) {
                (Some(n), None) => {
                    ins.push(n.clone());
                    a += 1;
                }
                (None, Some(o)) => {
                    del.push(o.ortho_chart_tab_num);
                    b += 1;
                }
                (Some(n), Some(o)) if n.ortho_chart_tab_num < o.ortho_chart_tab_num => {
                    ins.push(n.clone());
                    a += 1;
                }
                (Some(n), Some(o)) if n.ortho_chart_tab_num > o.ortho_chart_tab_num => {
                    del.push(o.ortho_chart_tab_num);
                    b += 1;
                }
                (Some(n), Some(o)) => {
                    upd.push((n.clone(), o.clone()));
                    a += 1;
                    b += 1;
                }
                (None, None) => break,
            }
        }
        for mut x in ins {
            self.db.insert(&mut x)?;
        }
        for (n, o) in upd {
            self.db.update(&n, &o)?;
        }
        for d in del {
            self.db.execute("DELETE FROM orthocharttab WHERE OrthoChartTabNum = ?", (d,))?;
        }
        crate::setup_provs::signal(self, InvalidType::OrthoChartTabs)?;
        Ok(())
    }
}

impl TabSetup {
    /// The tab list (FillGridTabNames).
    pub fn grid(&self) -> Grid {
        let mut g = Grid::default();
        g.columns = vec![GridColumn { heading: "Tab Name".into(), width: 160.0 }, GridColumn { heading: "Is Hidden".into(), width: 100.0 }];
        for t in &self.tabs {
            g.add(cells(vec![t.tab_name.clone(), if t.is_hidden { "X".to_string() } else { String::new() }]));
        }
        g
    }

    /// FrmOrthoChartTabEdit's Save for a tab (index) or a new one (None).
    pub fn edit(&mut self, index: Option<usize>, name: &str, hidden: bool) -> Result<()> {
        if name.trim().is_empty() {
            return fail("Tab Name cannot be blank.");
        }
        match index {
            Some(i) => {
                self.tabs[i].tab_name = name.into();
                self.tabs[i].is_hidden = hidden;
            }
            None => self.tabs.push(OrthoChartTab { tab_name: name.into(), is_hidden: hidden, ..Default::default() }),
        }
        Ok(())
    }

    pub fn up(&mut self, i: usize) -> usize {
        if i == 0 {
            return 0;
        }
        self.tabs.swap(i, i - 1);
        i - 1
    }

    pub fn down(&mut self, i: usize) -> usize {
        if i + 1 >= self.tabs.len() {
            return i;
        }
        self.tabs.swap(i, i + 1);
        i + 1
    }
}
