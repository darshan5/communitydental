//! Lists > Insurance Carriers (the list, Add, Combine, the carrier window) and Lists > Insurance Plans (the search
//! list, Hide Unused, a plan's window in setup_ins_plan.rs). Merging plans is not built yet.
use super::widgets;
use cd_core::grid::{cells, Grid};
use cd_core::setup_ins::{carrier_typed, phone_auto_format, CarrierEdit, CarrierFilter, CarrierRow, PlanFilter, PlanRow};
use cd_core::Session;
use cd_model::*;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[derive(Clone, PartialEq)]
enum Ask {
    Delete,
    Combine,
    /// Combine's mismatch warning (Yes/No), with the carrier kept.
    Mismatch(String, i64),
}

#[derive(Default)]
pub(crate) struct CarriersWin {
    pub(crate) filter: CarrierFilter,
    pub(crate) rows: Vec<CarrierRow>,
    pub(crate) selected: Vec<i64>,
    pub(crate) edit: Option<CarrierEdit>,
    ask: Option<Ask>,
    /// Combine: picking the carrier to keep.
    picking: Option<Option<i64>>,
    can_add: bool,
}

#[derive(Default)]
pub(crate) struct PlansWin {
    pub(crate) filter: PlanFilter,
    pub(crate) rows: Vec<PlanRow>,
    selected: Option<usize>,
    ask_hide: Option<i64>,
    pub(crate) plan: Option<super::plan::PlanWin>,
}

pub(crate) fn carriers_open(s: &mut Session) -> Result<CarriersWin, String> {
    let filter = CarrierFilter::default();
    let rows = s.carriers_list(&filter).map_err(|e| e.0)?;
    Ok(CarriersWin { can_add: s.carriers_can_add().unwrap_or(false), filter, rows, ..Default::default() })
}

pub(crate) fn plans_open(s: &mut Session) -> Result<PlansWin, String> {
    let filter = PlanFilter { by_employer: true, ..Default::default() };
    let rows = s.ins_plans_list(&filter).map_err(|e| e.0)?;
    Ok(PlansWin { filter, rows, ..Default::default() })
}

fn yes_no(ctx: &egui::Context, id: &str, text: &str, yes: &str, no: &str) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_max_width(480.0);
        ui.label(text.replace("\r\n", "\n"));
        ui.horizontal(|ui| {
            if ui.button(yes).clicked() {
                answer = Some(true);
            }
            if ui.button(no).clicked() {
                answer = Some(false);
            }
        });
    });
    answer
}

/// The carriers window, its carrier window and Combine. Returns a message to show.
pub(crate) fn show_carriers(ctx: &egui::Context, s: &mut Session, w: &mut CarriersWin, closed: &mut bool) -> Option<String> {
    let mut msg = None;
    let refill = |s: &mut Session, w: &mut CarriersWin| {
        if let Ok(r) = s.carriers_list(&w.filter) {
            w.rows = r;
        }
        let nums: Vec<i64> = w.rows.iter().map(|r| r.carrier_num).collect();
        w.selected.retain(|n| nums.contains(n));
    };
    if let Some(a) = w.ask.clone() {
        let (text, yes, no) = match &a {
            Ask::Delete => ("Delete Carrier?".to_string(), "OK", "Cancel"),
            Ask::Combine => ("Combine all these carriers into a single carrier? This will affect all patients using these carriers.  The next window will let you select which carrier to keep when combining.".to_string(), "OK", "Cancel"),
            Ask::Mismatch(t, _) => (t.clone(), "Yes", "No"),
        };
        if let Some(ok) = yes_no(ctx, "car_ask", &text, yes, no) {
            w.ask = None;
            match (a, ok) {
                (Ask::Delete, true) => {
                    if let Some(e) = &w.edit {
                        match s.carrier_delete(e) {
                            Ok(()) => {
                                w.edit = None;
                                refill(s, w);
                            }
                            Err(err) => msg = Some(err.0),
                        }
                    }
                }
                (Ask::Combine, true) => w.picking = Some(None),
                (Ask::Mismatch(_, keep), true) => {
                    let nums = w.selected.clone();
                    if let Err(err) = s.carrier_combine(&nums, keep) {
                        msg = Some(err.0);
                    }
                    refill(s, w);
                }
                _ => {}
            }
        }
        return msg;
    }
    if let Some(pick) = w.picking {
        let list = s.carriers_by_nums(&w.selected).unwrap_or_default();
        let mut chosen: Option<Option<i64>> = None;
        egui::Modal::new(egui::Id::unique("car_pick")).show(ctx, |ui| {
            ui.label(RichText::new("Combine Carriers").strong());
            ui.label("Select the carrier to keep.");
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for c in &list {
                    let r = ui.selectable_label(pick == Some(c.carrier_num), format!("{}  {}  {}  {}", c.carrier_name, c.phone, c.address, c.elect_id));
                    if r.clicked() {
                        w.picking = Some(Some(c.carrier_num));
                    }
                    if r.double_clicked() {
                        chosen = Some(Some(c.carrier_num));
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(w.picking.flatten().is_some(), Button::new("OK")).clicked() {
                    chosen = Some(w.picking.flatten());
                }
                if ui.button("Cancel").clicked() {
                    chosen = Some(None);
                }
            });
        });
        match chosen {
            Some(Some(keep)) => {
                w.picking = None;
                let nums = w.selected.clone();
                match s.carrier_combine_warning(&nums, keep) {
                    Ok(Some(t)) => w.ask = Some(Ask::Mismatch(t, keep)),
                    Ok(None) => {
                        if let Err(err) = s.carrier_combine(&nums, keep) {
                            msg = Some(err.0);
                        }
                        refill(s, w);
                    }
                    Err(err) => msg = Some(err.0),
                }
            }
            Some(None) => w.picking = None,
            None => {}
        }
        return msg;
    }
    if let Some(e) = &mut w.edit {
        let mut open = true;
        let (mut save, mut cancel, mut delete) = (false, false, false);
        let enabled = e.can_edit;
        egui::Window::new("Edit Carrier").id(egui::Id::unique("car_edit")).resizable(false).max_size([640.0, 700.0]).open(&mut open).show(ctx, |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                egui::Grid::new("car_fields").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
                    if e.carrier.carrier_num != 0 {
                        ui.label("Carrier Num");
                        ui.label(e.carrier.carrier_num.to_string());
                        ui.end_row();
                    }
                    let c = &mut e.carrier;
                    let text = |ui: &mut egui::Ui, label: &str, field: &str, v: &mut String, w: f32| {
                        ui.label(label);
                        if ui.add(TextEdit::singleline(v).desired_width(w)).changed() {
                            *v = if field == "phone" { phone_auto_format(v) } else { carrier_typed(field, v) };
                        }
                        ui.end_row();
                    };
                    text(ui, "Carrier Name", "name", &mut c.carrier_name, 300.0);
                    text(ui, "Phone", "phone", &mut c.phone, 140.0);
                    text(ui, "Address", "address", &mut c.address, 300.0);
                    text(ui, "Address 2", "address2", &mut c.address2, 300.0);
                    text(ui, "City", "city", &mut c.city, 160.0);
                    text(ui, "ST", "state", &mut c.state, 60.0);
                    text(ui, "Zip", "zip", &mut c.zip, 100.0);
                    text(ui, "Electronic ID", "elect", &mut c.elect_id, 100.0);
                    ui.label("Send Electronically");
                    let names = ["Send Claims Electronically", "Don't Send Claims Electronically", "Don't Send Secondary Claims Electronically"];
                    ComboBox::from_id_salt("car_send").width(300.0).selected_text(names.get(c.no_send_elect.0 as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                        for (i, n) in names.iter().enumerate() {
                            ui.selectable_value(&mut c.no_send_elect.0, i as i64, *n);
                        }
                    });
                    ui.end_row();
                    ui.label("Send Paid By Other Ins At");
                    let cob = ["Default", "Claim Level", "Procedure Level", "Both"];
                    ComboBox::from_id_salt("car_cob").selected_text(cob.get(c.cob_ins_paid_behavior_override.0 as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                        for (i, n) in cob.iter().enumerate() {
                            ui.selectable_value(&mut c.cob_ins_paid_behavior_override.0, i as i64, *n);
                        }
                    });
                    ui.end_row();
                    ui.label("ERA Automation");
                    let era = ["Use Global", "Review All", "Semi-Automatic", "Fully Automatic"];
                    ComboBox::from_id_salt("car_era").selected_text(era.get(c.era_automation_override.0 as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                        for (i, n) in era.iter().enumerate() {
                            ui.selectable_value(&mut c.era_automation_override.0, i as i64, *n);
                        }
                    });
                    ui.end_row();
                    ui.label("Consolidate Ortho Ins Payments");
                    let ortho = ["Use Global Preference", "On", "Off"];
                    ComboBox::from_id_salt("car_ortho").selected_text(ortho.get(c.ortho_ins_pay_consolidate.0 as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                        for (i, n) in ortho.iter().enumerate() {
                            ui.selectable_value(&mut c.ortho_ins_pay_consolidate.0, i as i64, *n);
                        }
                    });
                    ui.end_row();
                    if !e.group_names.is_empty() {
                        ui.label("Carrier Group");
                        let cur = e.group_names.iter().find(|d| d.def_num == c.carrier_group_name).map_or("Unspecified".to_string(), |d| d.item_name.clone());
                        ComboBox::from_id_salt("car_group").selected_text(cur).show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.carrier_group_name, 0, "Unspecified");
                            for d in &e.group_names {
                                ui.selectable_value(&mut c.carrier_group_name, d.def_num, &d.item_name);
                            }
                        });
                        ui.end_row();
                    }
                    ui.label("");
                    ui.checkbox(&mut c.is_hidden, "Hidden");
                    ui.end_row();
                    ui.label("");
                    let mut rte = c.trusted_etrans_flags.0 & 1 != 0;
                    if ui.checkbox(&mut rte, "Real-time eligibility").changed() {
                        c.trusted_etrans_flags = TrustedEtransTypes(if rte { 1 } else { 0 });
                    }
                    ui.end_row();
                    ui.label("Imported benefit coinsurance");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut c.is_coinsurance_inverted, false, "Patient portion");
                        ui.radio_value(&mut c.is_coinsurance_inverted, true, "Insurance portion");
                    });
                    ui.end_row();
                    ui.label("Text Background");
                    ui.horizontal(|ui| {
                        let v = c.appt_text_back_color as u32;
                        let mut rgb = [((v >> 16) & 255) as u8, ((v >> 8) & 255) as u8, (v & 255) as u8];
                        if ui.color_edit_button_srgb(&mut rgb).changed() {
                            c.appt_text_back_color = (0xFF00_0000u32 | (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32) as i32;
                        }
                        ui.weak("(black means none)");
                    });
                    ui.end_row();
                    ui.label("Plans using it");
                    ui.label(e.dependent_plans.len().to_string());
                    ui.end_row();
                });
                if !e.dependent_plans.is_empty() {
                    egui::ScrollArea::vertical().id_salt("car_dep").max_height(80.0).show(ui, |ui| {
                        for p in &e.dependent_plans {
                            ui.label(p);
                        }
                    });
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                delete = ui.add_enabled(enabled && !e.is_new, Button::new("Delete")).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add_enabled(enabled, Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
                });
            });
        });
        if save {
            match s.carrier_save(e) {
                Ok(()) => {
                    let num = e.carrier.carrier_num;
                    w.edit = None;
                    refill(s, w);
                    w.selected = vec![num];
                }
                Err(err) => msg = Some(err.0),
            }
            return msg;
        }
        if delete {
            w.ask = Some(Ask::Delete);
        }
        if !open || cancel {
            w.edit = None;
        }
        return msg;
    }
    let mut open = true;
    let (mut add, mut combine, mut close, mut changed) = (false, false, false, false);
    let mut dbl: Option<i64> = None;
    egui::Window::new("Insurance Carriers").id(egui::Id::unique("carriers")).default_size([960.0, 560.0]).max_size([1200.0, 680.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Carrier");
            changed |= ui.add(TextEdit::singleline(&mut w.filter.name).desired_width(140.0)).changed();
            ui.label("Phone");
            changed |= ui.add(TextEdit::singleline(&mut w.filter.phone).desired_width(110.0)).changed();
            ui.label("Electronic ID");
            changed |= ui.add(TextEdit::singleline(&mut w.filter.elect_id).desired_width(80.0)).changed();
            changed |= ui.checkbox(&mut w.filter.show_hidden, "Show Hidden").changed();
        });
        let mut g = Grid::new("", &[("Carrier Name", 160.0), ("Phone", 90.0), ("Address", 130.0), ("City", 90.0), ("ST", 50.0), ("Zip", 70.0), ("ElectID", 50.0), ("Hidden", 50.0), ("Plans", 50.0)]);
        for r in &w.rows {
            g.add(cells(r.cells.clone()));
        }
        let h = (ui.available_height() - 40.0).clamp(120.0, 520.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let sel = w.selected.clone();
        let rows = &w.rows;
        let r = widgets::grid_with(&mut child, "car_rows", &g, |i| rows.get(i).is_some_and(|x| sel.contains(&x.carrier_num)));
        let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
        if let Some(i) = r.double_clicked {
            dbl = rows.get(i).map(|x| x.carrier_num);
        } else if let Some(i) = r.clicked {
            if let Some(n) = rows.get(i).map(|x| x.carrier_num) {
                if ctrl {
                    if let Some(k) = w.selected.iter().position(|x| *x == n) {
                        w.selected.remove(k);
                    } else {
                        w.selected.push(n);
                    }
                } else {
                    w.selected = vec![n];
                }
            }
        }
        ui.horizontal(|ui| {
            add = ui.add_enabled(w.can_add, Button::new("Add")).clicked();
            combine = ui.button("Combine").clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
            });
        });
    });
    if changed {
        refill(s, w);
    }
    if let Some(n) = dbl {
        match s.carrier_open(n) {
            Ok(mut e) => {
                e.carrier.phone = phone_auto_format(&e.carrier.phone);
                w.edit = Some(e);
            }
            Err(err) => msg = Some(err.0),
        }
    }
    if add {
        match s.carrier_new(&w.filter) {
            Ok(mut e) => {
                e.carrier.phone = phone_auto_format(&e.carrier.phone);
                w.edit = Some(e);
            }
            Err(err) => msg = Some(err.0),
        }
    }
    if combine {
        let nums = w.selected.clone();
        match s.carrier_combine_check(&nums) {
            Ok(()) => w.ask = Some(Ask::Combine),
            Err(err) => msg = Some(err.0),
        }
    }
    if !open || close {
        *closed = true;
    }
    msg
}

/// The insurance plans window. Returns a message to show.
pub(crate) fn show_plans(ctx: &egui::Context, s: &mut Session, w: &mut PlansWin, closed: &mut bool) -> Option<String> {
    let mut msg = None;
    if let Some(n) = w.ask_hide {
        let text = format!("{n} plans found that are not in use by any subscribers.  Hide all of them?");
        if let Some(yes) = yes_no(ctx, "plans_hide", &text, "Yes", "No") {
            w.ask_hide = None;
            if yes {
                match s.ins_plans_hide_unused() {
                    Ok(()) => {
                        if let Ok(r) = s.ins_plans_list(&w.filter) {
                            w.rows = r;
                        }
                        msg = Some("Done.".into());
                    }
                    Err(e) => msg = Some(e.0),
                }
            }
        }
        return msg;
    }
    let mut open = true;
    let (mut changed, mut get_all, mut hide, mut close) = (false, false, false, false);
    let mut dbl = None;
    if let Some(pw) = &mut w.plan {
        let (mut plan_closed, mut saved) = (false, false);
        msg = super::plan::show(ctx, s, pw, &mut plan_closed, &mut saved);
        if plan_closed {
            w.plan = None;
        }
        if saved {
            if let Ok(r) = s.ins_plans_list(&w.filter) {
                w.rows = r;
            }
        }
    }
    egui::Window::new("Insurance Plans").id(egui::Id::unique("ins_plans")).default_size([1100.0, 600.0]).max_size([1300.0, 700.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (label, v, wd) in [
                ("Employer", &mut w.filter.employer, 110.0),
                ("Carrier", &mut w.filter.carrier, 110.0),
                ("Group Name", &mut w.filter.group_name, 100.0),
                ("Group Num", &mut w.filter.group_num, 80.0),
                ("Plan Num", &mut w.filter.plan_num, 60.0),
            ] {
                ui.label(label);
                changed |= ui.add(TextEdit::singleline(v).desired_width(wd)).changed();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Order by");
            changed |= ui.radio_value(&mut w.filter.by_employer, true, "Employer").changed();
            changed |= ui.radio_value(&mut w.filter.by_employer, false, "Carrier").changed();
            changed |= ui.checkbox(&mut w.filter.show_hidden, "Show Hidden").changed();
            get_all = ui.button("Get All").on_hover_text("Show every plan instead of the first 200").clicked();
        });
        let mut g = Grid::new(
            "",
            &[("Employer", 140.0), ("Carrier", 140.0), ("Phone", 82.0), ("Address", 120.0), ("City", 80.0), ("ST", 25.0), ("Zip", 50.0), ("Group#", 70.0), ("Group Name", 90.0), ("noE", 35.0), ("ElectID", 45.0), ("Subs", 40.0)],
        );
        for r in &w.rows {
            g.add(cells(r.cells.clone()));
        }
        let h = (ui.available_height() - 40.0).clamp(120.0, 540.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let r = widgets::grid(&mut child, "plans_rows", &g, w.selected);
        if let Some(i) = r.clicked {
            w.selected = Some(i);
        }
        dbl = r.double_clicked;
        ui.horizontal(|ui| {
            ui.add_enabled(false, Button::new("Merge")).on_disabled_hover_text("Merging insurance plans is not built yet in this program.");
            hide = ui.button("Hide Unused").clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
            });
        });
    });
    if changed || get_all {
        w.filter.all = get_all;
        match s.ins_plans_list(&w.filter) {
            Ok(r) => w.rows = r,
            Err(e) => msg = Some(e.0),
        }
        w.filter.all = false;
    }
    if let Some(i) = dbl {
        w.selected = Some(i);
        match super::plan::open(s, w.rows[i].plan_num) {
            Ok(p) => w.plan = Some(p),
            Err(e) => {
                // "Insurance plan selected no longer exists." and the list refilled.
                msg = Some(e);
                if let Ok(r) = s.ins_plans_list(&w.filter) {
                    w.rows = r;
                }
            }
        }
    }
    if hide {
        match s.ins_plans_unused_count() {
            Ok(0) => msg = Some("All plans are in use.".into()),
            Ok(n) => w.ask_hide = Some(n),
            Err(e) => msg = Some(e.0),
        }
    }
    if !open || close {
        *closed = true;
    }
    msg
}
