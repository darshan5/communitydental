//! The mobile layout a patient form, medical history, consent or exam sheet keeps beside its page layout: each mobile
//! field's TabOrderMobile (1 based, repeated for a radio group's items, 0 for fields left out). 24.3 keeps a copy of
//! the sheet in its mobile designer, refreshed each time the field list is refilled, and on every refill after the
//! first (and on Save) writes the designer's order back into the sheet (SheetEditMobileCtrl.SetSheetDef and
//! MergeMobileSheetFieldDefs). This module does the same with the designer's order as 24.3 builds it; dragging rows in
//! the designer is not built.
use super::{avail, is_mobile_allowed, Sheet};
use cd_model::{SheetFieldDef, SheetFieldType as T};

/// SheetFieldDefs.IsMobileFieldType.
pub fn is_mobile_field_type(t: T, tab_order_mobile: i32) -> bool {
    matches!(t, T::ComboBox | T::InputField | T::MobileHeader | T::SigBox | T::OutputText)
        || (tab_order_mobile >= 1 && t == T::StaticText)
        || t == T::CheckBox
}

/// SheetFieldDefs.GetUiLabelMobileRadioButton.
pub fn ui_label_radio(f: &SheetFieldDef) -> String {
    if f.field_type != T::CheckBox {
        return String::new();
    }
    if f.ui_label_mobile_radio_button.is_empty() {
        f.radio_button_value.clone()
    } else {
        f.ui_label_mobile_radio_button.clone()
    }
}

/// SheetFieldDefs.CompareSheetFieldDefsByValueForMobileLayout.
pub fn same_by_value(a: &SheetFieldDef, b: &SheetFieldDef, ignore_language: bool) -> bool {
    if !ignore_language && (a.sheet_def_num != b.sheet_def_num || a.language != b.language || a.sheet_field_def_num != b.sheet_field_def_num) {
        return false;
    }
    if a.field_name != b.field_name
        || a.field_type != b.field_type
        || a.field_value != b.field_value
        || a.radio_button_group != b.radio_button_group
        || a.radio_button_value != b.radio_button_value
        || a.ui_label_mobile != b.ui_label_mobile
    {
        return false;
    }
    if ui_label_radio(a) != ui_label_radio(b) && a.sheet_field_def_num != b.sheet_field_def_num {
        return false;
    }
    if (a.x_pos != b.x_pos || a.y_pos != b.y_pos) && a.sheet_field_def_num != b.sheet_field_def_num {
        return false;
    }
    true
}

/// SheetFieldDefs.GetRadioGroupForSheetFieldDef: the check boxes grouped with `f` (indexes into `all`, among `pool`).
fn radio_group(f: &SheetFieldDef, all: &[SheetFieldDef], pool: &[usize]) -> Vec<usize> {
    let mobile: Vec<usize> = pool.iter().copied().filter(|i| is_mobile_field_type(all[*i].field_type, all[*i].tab_order_mobile)).collect();
    let c1 = |x: &SheetFieldDef| x.field_name == "misc" && !x.radio_button_group.is_empty();
    let c2 = |x: &SheetFieldDef| x.field_name != "misc" && !x.field_name.contains("checkMed") && !x.radio_button_value.is_empty();
    let radio1: Vec<usize> = mobile.iter().copied().filter(|i| all[*i].field_type == T::CheckBox && c1(&all[*i])).collect();
    let radio2: Vec<usize> = mobile.iter().copied().filter(|i| all[*i].field_type == T::CheckBox && c2(&all[*i])).collect();
    let groups: Vec<usize> = mobile
        .iter()
        .copied()
        .filter(|i| {
            let x = &all[*i];
            x.field_name == "misc" && x.field_type == T::CheckBox && !x.ui_label_mobile.is_empty() && x.radio_button_group.is_empty()
        })
        .filter(|i| !radio1.contains(i) && !radio2.contains(i))
        .collect();
    if radio1.iter().any(|i| same_by_value(&all[*i], f, false)) {
        radio1.into_iter().filter(|i| all[*i].radio_button_group == f.radio_button_group).collect()
    } else if radio2.iter().any(|i| same_by_value(&all[*i], f, false)) {
        radio2.into_iter().filter(|i| all[*i].field_name == f.field_name).collect()
    } else if groups.iter().any(|i| same_by_value(&all[*i], f, false)) {
        groups.into_iter().filter(|i| all[*i].ui_label_mobile == f.ui_label_mobile).collect()
    } else {
        pool.iter().copied().filter(|i| same_by_value(&all[*i], f, false)).collect()
    }
}

/// The designer's copy of the sheet as of the last refill.
#[derive(Clone, Debug)]
struct Snapshot {
    sheet_def_num: i64,
    has_mobile_layout: bool,
    fields: Vec<SheetFieldDef>,
    /// The designer's rows in order, each row's fields (indexes into `fields`).
    rows: Vec<Vec<usize>>,
}

/// The mobile designer's state inside the editor.
#[derive(Clone, Debug, Default)]
pub struct Mobile {
    snap: Option<Snapshot>,
    /// The designer's "Use Mobile Layout" box.
    check_use: bool,
    /// The designer is showing (24.3 opens it with the editor when the sheet uses its mobile layout): an undo of
    /// movements only refreshes it.
    pub visible: bool,
}

/// Where a merged row comes from: the designer's copy, or the sheet itself (static text added back in).
#[derive(Clone, Copy, PartialEq)]
enum Ref {
    Snap(usize),
    Orig(usize),
}

impl Mobile {
    /// The designer's rows as 24.3 orders them (SetSheetDef), for the given copy of the sheet; radio items get their
    /// shown label (as 24.3 sets it on its copy).
    fn rows(fields: &mut [SheetFieldDef], language: &str) -> Vec<Vec<usize>> {
        let mobile: Vec<usize> = (0..fields.len()).filter(|i| is_mobile_field_type(fields[*i].field_type, fields[*i].tab_order_mobile) && fields[*i].language == language).collect();
        let c1 = |x: &SheetFieldDef| x.field_name == "misc" && !x.radio_button_group.is_empty();
        let c2 = |x: &SheetFieldDef| x.field_name != "misc" && !x.radio_button_value.is_empty();
        let by_tom = |v: &mut Vec<usize>, f: &[SheetFieldDef]| v.sort_by_key(|i| f[*i].tab_order_mobile);
        let mut superset: Vec<usize> = mobile.iter().copied().filter(|i| fields[*i].field_type == T::CheckBox && (c1(&fields[*i]) || c2(&fields[*i]))).collect();
        by_tom(&mut superset, fields);
        // A group: (name, max desktop tab order, max mobile tab order, items).
        type Group = (String, i32, i32, Vec<usize>);
        let group_by = |items: &[usize], key: &dyn Fn(&SheetFieldDef) -> String, f: &[SheetFieldDef], min: usize| -> Vec<Group> {
            let mut out: Vec<(String, Vec<usize>)> = vec![];
            for i in items {
                let k = key(&f[*i]);
                match out.iter_mut().find(|g| g.0 == k) {
                    Some(g) => g.1.push(*i),
                    None => out.push((k, vec![*i])),
                }
            }
            out.into_iter()
                .filter(|g| g.1.len() >= min)
                .map(|(_, v)| {
                    let name = key(&f[v[0]]);
                    let max_tab = v.iter().map(|i| f[*i].tab_order).max().unwrap_or(0);
                    let max_tom = v.iter().map(|i| f[*i].tab_order_mobile).max().unwrap_or(0);
                    (name, max_tab, max_tom, v)
                })
                .collect()
        };
        let r1: Vec<usize> = superset.iter().copied().filter(|i| c1(&fields[*i])).collect();
        let radio1 = group_by(&r1, &|x| x.radio_button_group.clone(), fields, 2);
        let r2: Vec<usize> = superset.iter().copied().filter(|i| c2(&fields[*i])).collect();
        let radio2 = group_by(&r2, &|x| x.field_name.clone(), fields, 2);
        let grouped: Vec<usize> = radio1.iter().chain(radio2.iter()).flat_map(|g| g.3.clone()).collect();
        let mut rest: Vec<usize> = mobile.iter().copied().filter(|i| !grouped.contains(i)).collect();
        by_tom(&mut rest, fields);
        let cg: Vec<usize> = rest
            .iter()
            .copied()
            .filter(|i| {
                let x = &fields[*i];
                x.field_name == "misc" && x.field_type == T::CheckBox && !x.ui_label_mobile.is_empty() && x.radio_button_group.is_empty()
            })
            .collect();
        let checks = group_by(&cg, &|x| x.ui_label_mobile.clone(), fields, 2);
        let cm: Vec<usize> = rest.iter().copied().filter(|i| fields[*i].field_name.contains("checkMed") && fields[*i].field_type == T::CheckBox).collect();
        let check_meds = group_by(&cm, &|x| x.ui_label_mobile.clone(), fields, 1);
        let removed: Vec<i64> = radio1
            .iter()
            .chain(radio2.iter())
            .chain(checks.iter())
            .chain(check_meds.iter())
            .flat_map(|g| g.3.iter().map(|i| fields[*i].sheet_field_def_num))
            .collect();
        let singles: Vec<Group> = mobile
            .iter()
            .copied()
            .filter(|i| !removed.contains(&fields[*i].sheet_field_def_num))
            .map(|i| (fields[i].field_name.clone(), fields[i].tab_order, fields[i].tab_order_mobile, vec![i]))
            .collect();
        let mut all: Vec<Group> = radio1.into_iter().chain(radio2).chain(checks).chain(singles).collect();
        let key = |g: &Group, f: &[SheetFieldDef]| (f[g.3[0]].field_type == T::MobileHeader && g.2 == 0, g.2 > 0);
        all.sort_by(|a, b| {
            let (ha, ma) = key(a, fields);
            let (hb, mb) = key(b, fields);
            hb.cmp(&ha)
                .then(mb.cmp(&ma))
                .then(a.2.cmp(&b.2))
                .then((b.1 > 0).cmp(&(a.1 > 0)))
                .then(a.1.cmp(&b.1))
                .then_with(|| crate::format::compare_codes(&a.0, &b.0))
        });
        for g in &all {
            let first = &fields[g.3[0]];
            let check_group = g.3.len() > 1 && first.field_type == T::CheckBox && first.field_name == "misc" && {
                let labels: Vec<&str> = g.3.iter().map(|i| fields[*i].ui_label_mobile.as_str()).collect();
                let distinct_groups = {
                    let mut v: Vec<&str> = g.3.iter().map(|i| fields[*i].radio_button_group.as_str()).collect();
                    v.sort_unstable();
                    v.dedup();
                    v.len()
                };
                labels.iter().all(|l| *l == labels[0]) && (distinct_groups != 1 || g.3.iter().all(|i| fields[*i].radio_button_group.is_empty()))
            };
            if !check_group && (g.3.len() > 1 || !first.radio_button_value.is_empty()) {
                for i in &g.3 {
                    let l = ui_label_radio(&fields[*i]);
                    fields[*i].ui_label_mobile_radio_button = l;
                }
            }
        }
        all.into_iter().map(|g| g.3).collect()
    }

    /// SetSheetDef, called where 24.3 refills the field list: after the first time, the designer's order is written
    /// into the sheet first. Ok(Some) is 24.3's message when the designer refuses to turn the mobile layout off.
    pub fn refresh(&mut self, sheet: &mut Sheet, read_only: bool, eclipboard_uses: bool) -> Option<&'static str> {
        let mut msg = None;
        if sheet.def.has_mobile_layout != self.check_use {
            if !sheet.def.has_mobile_layout && self.snap.as_ref().is_some_and(|s| s.sheet_def_num > 0) && eclipboard_uses {
                msg = Some(
                    "This sheet is currently being used by eClipboard, which requires sheets to have a mobile layout. You must remove this form from eClipboard rules before you can remove the mobile layout for this sheet.",
                );
                self.check_use = true;
                if let Some(s) = &mut self.snap {
                    s.has_mobile_layout = true;
                }
                sheet.def.has_mobile_layout = true;
            } else {
                self.check_use = sheet.def.has_mobile_layout;
                if let Some(s) = &mut self.snap {
                    s.has_mobile_layout = self.check_use;
                }
            }
        }
        if self.snap.as_ref().is_some_and(|s| s.sheet_def_num == sheet.def.sheet_def_num) {
            let _ = self.merge(sheet, false, read_only);
        }
        let mut fields = sheet.fields.clone();
        let rows = Self::rows(&mut fields, "");
        self.snap = Some(Snapshot { sheet_def_num: sheet.def.sheet_def_num, has_mobile_layout: sheet.def.has_mobile_layout, fields, rows });
        msg
    }

    /// MergeMobileSheetFieldDefs: Err is 24.3's message (Save shows it and stops).
    pub fn merge(&mut self, sheet: &mut Sheet, require_validation: bool, read_only: bool) -> Result<(), String> {
        if !is_mobile_allowed(sheet.def.sheet_type) {
            return Ok(());
        }
        if read_only {
            return Err("Mobile field editing is not allowed in Read-Only mode.".into());
        }
        let Some(snap) = self.snap.as_mut() else {
            return Err("Sheet Def not set in mobile field editor.".into());
        };
        if sheet.def.sheet_def_num != snap.sheet_def_num {
            return Err("SheetDefNum mismtach. Unable to save mobile field settings.".into());
        }
        let orig = &mut sheet.fields;
        let mut list: Vec<Ref> = snap.rows.iter().flatten().map(|i| Ref::Snap(*i)).collect();
        let get = |r: Ref, snap: &Snapshot, orig: &Vec<SheetFieldDef>| -> SheetFieldDef {
            match r {
                Ref::Snap(i) => snap.fields[i].clone(),
                Ref::Orig(i) => orig[i].clone(),
            }
        };
        let language = list.first().map_or(String::new(), |r| get(*r, snap, orig).language);
        let remove: Vec<i64> = orig
            .iter()
            .filter(|x| x.field_type == T::StaticText && x.tab_order_mobile <= 0 && x.language == language)
            .map(|x| x.sheet_field_def_num)
            .collect();
        list.retain(|r| !remove.contains(&get(*r, snap, orig).sheet_field_def_num));
        let nums: Vec<i64> = list.iter().map(|r| get(*r, snap, orig).sheet_field_def_num).collect();
        let add: Vec<Ref> = (0..orig.len())
            .filter(|i| {
                let x = &orig[*i];
                x.field_type == T::StaticText && x.tab_order_mobile > 0 && x.language == language && !nums.contains(&x.sheet_field_def_num)
            })
            .map(Ref::Orig)
            .collect();
        list.splice(0..0, add);
        let set_tom = |r: Ref, v: i32, snap: &mut Snapshot, orig: &mut Vec<SheetFieldDef>| match r {
            Ref::Snap(i) => snap.fields[i].tab_order_mobile = v,
            Ref::Orig(i) => orig[i].tab_order_mobile = v,
        };
        // Numbering, for the default language.
        let mut tab = 1;
        let mut done: Vec<usize> = vec![];
        let list_nums: Vec<i64> = list.iter().map(|r| get(*r, snap, orig).sheet_field_def_num).collect();
        for r in list.clone() {
            let item = get(r, snap, orig);
            if !item.language.trim().is_empty() {
                continue;
            }
            if done.iter().any(|o| same_by_value(&orig[*o], &item, false)) {
                continue;
            }
            set_tom(r, tab, snap, orig);
            let mine = tab;
            tab += 1;
            if item.field_type == T::CheckBox {
                let mut item = item;
                item.tab_order_mobile = mine;
                let pool: Vec<usize> = (0..orig.len()).filter(|i| orig[*i].language.trim().is_empty()).collect();
                let mut group = radio_group(&item, orig, &pool);
                let pos = |i: &usize| list_nums.iter().position(|n| *n == orig[*i].sheet_field_def_num).map_or(-1, |p| p as i64);
                let mut keyed: Vec<(bool, i64, usize)> = group.iter().map(|i| (list_nums.contains(&orig[*i].sheet_field_def_num), pos(i), *i)).collect();
                keyed.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
                group = keyed.into_iter().map(|k| k.2).collect();
                for g in group {
                    if same_by_value(&orig[g], &item, false) {
                        orig[g].tab_order_mobile = mine;
                        continue;
                    }
                    orig[g].tab_order_mobile = tab;
                    tab += 1;
                    done.push(g);
                }
            }
        }
        // Other languages (with "Sync matched fields" off, 24.3's default): the designer only holds one language.
        let mobile_nums: Vec<i64> = list.iter().map(|r| get(*r, snap, orig)).filter(|f| f.tab_order_mobile > 0).map(|f| f.sheet_field_def_num).collect();
        let non_mobile: Vec<usize> = (0..snap.fields.len()).filter(|i| snap.fields[*i].language == language && !mobile_nums.contains(&snap.fields[*i].sheet_field_def_num)).collect();
        for i in &non_mobile {
            snap.fields[*i].tab_order_mobile = 0;
        }
        if sheet.def.has_mobile_layout {
            let texts: Vec<(i64, String)> = snap.rows.iter().flatten().filter(|i| snap.fields[**i].field_type == T::CheckBox).map(|i| (snap.fields[*i].sheet_field_def_num, snap.fields[*i].ui_label_mobile_radio_button.clone())).collect();
            let errors = list.iter().any(|r| {
                let f = get(*r, snap, orig);
                match f.field_type {
                    T::StaticText => f.field_value.is_empty(),
                    T::CheckBox => {
                        texts.iter().find(|t| t.0 == f.sheet_field_def_num).is_some_and(|t| t.1.is_empty())
                            || (!f.field_name.contains("checkMed") && !f.field_name.is_empty() && f.field_name != "misc" && !avail::radio(&f.field_name).is_empty() && f.ui_label_mobile.is_empty())
                    }
                    _ => f.ui_label_mobile.is_empty(),
                }
            });
            if errors && require_validation {
                return Err("All mobile fields must have a valid Mobile Caption. Turn off 'Use Mobile Layout' for this Sheet or set all Mobile Captions.".into());
            }
        }
        // Union of the designer's rows and the rest of its copy: the first with the key wins.
        let all: Vec<(i64, i32)> = list
            .iter()
            .map(|r| get(*r, snap, orig))
            .chain(non_mobile.iter().map(|i| snap.fields[*i].clone()))
            .map(|f| (f.sheet_field_def_num, f.tab_order_mobile))
            .collect();
        for f in orig.iter_mut() {
            if f.field_type == T::CheckBox {
                continue;
            }
            if let Some((_, v)) = all.iter().find(|a| a.0 == f.sheet_field_def_num) {
                f.tab_order_mobile = *v;
            }
        }
        sheet.def.has_mobile_layout = snap.has_mobile_layout;
        Ok(())
    }
}
