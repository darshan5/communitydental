//! Manage > Supply Inventory and the windows it opens: supplies needed, suppliers, supplies, orders and equipment.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::supplies::{EquipmentFields, OrderFields, SupplyFields, SupplyFilter};
use cd_model::{Equipment, Supplier, Supply, SupplyNeeded, SupplyOrder, SupplyOrderItem};
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

/// The windows open, bottom first.
pub(super) enum SupplyWin {
    Needed { item: SupplyNeeded, date: String, desc: String },
    Suppliers { rows: Vec<Supplier>, selected: Option<usize> },
    SupplierEdit { item: Supplier, edit: Supplier },
    Supplies { filter: SupplyFilter, supplier: Option<i64>, category: Option<i64>, list: Vec<Supply>, rows: Vec<Vec<String>>, selected: Vec<usize>, enter_qty: bool, qty_edit: Option<(usize, String, String)> },
    SupplyEdit { item: Supply, fields: SupplyFields },
    Orders { supplier: Option<i64>, show_received: bool, orders: Vec<(SupplyOrder, Vec<String>)>, selected: Option<usize>, items: Vec<(SupplyOrderItem, Vec<String>)> },
    OrderEdit { item: SupplyOrder, fields: OrderFields },
    ItemEdit { item: SupplyOrderItem, supply: Supply, qty: String, price: String, received: String },
    PickSupplies { order: SupplyOrder, list: Vec<Supply>, rows: Vec<Vec<String>>, selected: Vec<usize> },
    Equipment { mode: u8, from: String, to: String, find: String, list: Vec<Equipment>, rows: Vec<Vec<String>>, selected: Option<usize> },
    EquipmentEdit { item: Equipment, fields: EquipmentFields },
}

#[derive(Default)]
pub(super) struct SupplyState {
    pub needed: Vec<SupplyNeeded>,
    pub selected: Option<usize>,
    pub stack: Vec<SupplyWin>,
    pub error: Option<String>,
    /// A question waiting for an answer: its text and what OK does.
    pub question: Option<(String, Answer)>,
    pub notice: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    DeleteSupplier,
    DeleteSupply,
    DeleteOrder,
    MarkItems,
    EquipmentFuture,
    DeleteEquipment,
}

fn modal_buttons(ui: &mut egui::Ui, delete: bool) -> (bool, bool, bool) {
    let (mut save, mut cancel, mut del) = (false, false, false);
    ui.horizontal(|ui| {
        if delete {
            del = ui.button("Delete").clicked();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
            save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
        });
    });
    (save, cancel, del)
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &cd_core::grid::Grid, w: f32, h: f32, is_sel: impl Fn(usize) -> bool) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid_with(&mut child, id, g, is_sel)
}

fn toggle(sel: &mut Vec<usize>, i: usize, add: bool) {
    if add {
        if let Some(k) = sel.iter().position(|x| *x == i) {
            sel.remove(k);
        } else {
            sel.push(i);
        }
    } else {
        *sel = vec![i];
    }
}

impl Main {
    pub(super) fn open_supplies(&mut self) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let needed = self.session.supplies_needed().map_err(|e| e.0)?;
        self.supplies = Some(Box::new(SupplyState { needed, ..Default::default() }));
        Ok(())
    }

    pub(super) fn show_supplies(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.supplies else { return Ok(()) };
        let s = &mut self.session;
        if let Some(n) = st.notice.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("sup_notice")).show(ctx, |ui| {
                ui.label(&n);
                ok = ui.button("OK").clicked();
            });
            if ok {
                st.notice = None;
            }
            return Ok(());
        }
        if let Some((q, what)) = st.question.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("sup_q")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(&q);
                ui.horizontal(|ui| {
                    let (y, n) = if what == Answer::MarkItems { ("Yes", "No") } else { ("OK", "Cancel") };
                    if ui.button(y).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(n).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                st.question = None;
                answer_question(s, st, what, a);
            }
            return Ok(());
        }
        if !st.stack.is_empty() {
            show_top(s, st, ctx);
            return Ok(());
        }
        // FormSupplyInventory.
        let (mut close, mut add, mut open_supplies, mut open_orders, mut open_equipment, mut open_suppliers) = (false, false, false, false, false, false);
        let mut print_needed = false;
        let mut open_cats = false;
        let mut edit: Option<usize> = None;
        egui::Modal::new(egui::Id::unique("supply_inventory")).show(ctx, |ui| {
            ui.set_min_width(520.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Supply Inventory").strong().size(15.0));
                ui.separator();
                open_suppliers = ui.button("Suppliers").clicked();
                open_cats = ui.button("Categories").clicked();
            });
            ui.horizontal(|ui| {
                open_supplies = ui.add(Button::new("Supplies").min_size(vec2(100.0, 26.0))).clicked();
                open_orders = ui.add(Button::new("Orders").min_size(vec2(100.0, 26.0))).clicked();
                open_equipment = ui.add(Button::new("Equipment").min_size(vec2(100.0, 26.0))).clicked();
            });
            ui.label(RichText::new("Supplies Needed").strong());
            let mut g = cd_core::grid::Grid::new("Supplies Needed", &[("Date Added", 80.0), ("Description", 380.0)]);
            for n in &st.needed {
                g.add(cd_core::grid::cells([cd_core::format::short_date_raw(n.date_added), n.description.clone()]));
            }
            let r = grid_box(ui, "sup_needed", &g, 500.0, 300.0, |i| st.selected == Some(i));
            if let Some(i) = r.clicked {
                st.selected = Some(i);
            }
            if let Some(i) = r.double_clicked {
                edit = Some(i);
            }
            if let Some(e) = &st.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                print_needed = ui.button("Print").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        st.error = None;
        if print_needed {
            let rows: Vec<Vec<String>> = st.needed.iter().map(|n| vec![cd_core::format::short_date_raw(n.date_added), n.description.clone()]).collect();
            let doc = cd_core::print_more::supplies_needed_doc(&[("Date Added", 80), ("Description", 380)], rows);
            if let Err(e) = super::printing::print_logged(s, &doc, "Supplies needed list printed", false, 0) {
                st.error = Some(e);
            }
        }
        let today = s.today();
        if add {
            st.stack.push(SupplyWin::Needed { item: SupplyNeeded { date_added: today, ..Default::default() }, date: cd_core::format::short_date_raw(today), desc: String::new() });
        }
        if let Some(i) = edit {
            let n = st.needed[i].clone();
            st.stack.push(SupplyWin::Needed { date: cd_core::format::short_date_raw(n.date_added), desc: n.description.clone(), item: n });
        }
        if open_suppliers {
            match s.suppliers_open() {
                Ok(rows) => st.stack.push(SupplyWin::Suppliers { rows, selected: None }),
                Err(e) => st.error = Some(e.0),
            }
        }
        if open_supplies {
            let filter = SupplyFilter::default();
            match s.supplies_list(&filter) {
                Ok((list, rows)) => st.stack.push(SupplyWin::Supplies { filter, supplier: None, category: None, list, rows, selected: vec![], enter_qty: false, qty_edit: None }),
                Err(e) => st.error = Some(e.0),
            }
        }
        if open_orders {
            let show = s.supply_show_received().unwrap_or(false);
            match s.supply_orders(0, show) {
                Ok(orders) => st.stack.push(SupplyWin::Orders { supplier: None, show_received: show, orders, selected: None, items: vec![] }),
                Err(e) => st.error = Some(e.0),
            }
        }
        if open_equipment {
            match s.equipment_list(2, "", "", "") {
                Ok((list, rows)) => st.stack.push(SupplyWin::Equipment { mode: 2, from: String::new(), to: String::new(), find: String::new(), list, rows, selected: None }),
                Err(e) => st.error = Some(e.0),
            }
        }
        if close {
            self.supplies = None;
        }
        if open_cats {
            // FormDefinitions on Supply Categories (DefEdit, "Definitions." when it closes).
            self.open_defs_at(cd_model::DefCat::SupplyCats);
        }
        Ok(())
    }
}

/// What the window below shows again after one closes.
fn refresh_below(s: &mut cd_core::Session, st: &mut SupplyState) {
    match st.stack.last_mut() {
        None => st.needed = s.supplies_needed().unwrap_or_default(),
        Some(SupplyWin::Suppliers { rows, .. }) => *rows = s.suppliers().unwrap_or_default(),
        Some(SupplyWin::Supplies { filter, list, rows, .. }) => {
            if let Ok((l, r)) = s.supplies_list(filter) {
                *list = l;
                *rows = r;
            }
        }
        Some(SupplyWin::Orders { supplier, show_received, orders, selected, items }) => {
            let keep = selected.and_then(|i| orders.get(i)).map(|o| o.0.supply_order_num);
            *orders = s.supply_orders(supplier.unwrap_or(0), *show_received).unwrap_or_default();
            *selected = keep.and_then(|n| orders.iter().position(|o| o.0.supply_order_num == n));
            *items = match selected.and_then(|i| orders.get(i)) {
                Some(o) => s.supply_order_items(o.0.supply_order_num).unwrap_or_default(),
                None => vec![],
            };
        }
        Some(SupplyWin::Equipment { mode, from, to, find, list, rows, .. }) => {
            if let Ok((l, r)) = s.equipment_list(*mode, from, to, find) {
                *list = l;
                *rows = r;
            }
        }
        _ => {}
    }
}

fn close_top(s: &mut cd_core::Session, st: &mut SupplyState) {
    st.stack.pop();
    st.error = None;
    refresh_below(s, st);
}

fn answer_question(s: &mut cd_core::Session, st: &mut SupplyState, what: Answer, yes: bool) {
    let r = match (what, st.stack.last_mut()) {
        (Answer::DeleteSupplier, Some(SupplyWin::SupplierEdit { item, .. })) if yes => s.supplier_delete(item).map(|_| true),
        (Answer::DeleteSupply, Some(SupplyWin::SupplyEdit { item, .. })) if yes => s.supply_delete(item).map(|_| true),
        (Answer::DeleteOrder, Some(SupplyWin::OrderEdit { item, .. })) if yes => s.supply_order_delete(item).map(|_| true),
        (Answer::MarkItems, Some(SupplyWin::OrderEdit { item, fields })) => s.supply_order_save(item, fields, Some(yes)).map(|_| true),
        (Answer::EquipmentFuture, Some(SupplyWin::EquipmentEdit { item, fields })) if yes => s.equipment_save(item, fields, true).map(|_| true),
        (Answer::DeleteEquipment, Some(SupplyWin::EquipmentEdit { item, .. })) if yes => s.equipment_delete(item).map(|_| true),
        _ => Ok(false),
    };
    match r {
        Ok(true) => close_top(s, st),
        Ok(false) => {}
        Err(e) => st.error = Some(e.0),
    }
}

fn show_top(s: &mut cd_core::Session, st: &mut SupplyState, ctx: &egui::Context) {
    let err = st.error.clone();
    let show_err = |ui: &mut egui::Ui| {
        if let Some(e) = &err {
            ui.colored_label(Color32::DARK_RED, e);
        }
    };
    let mut done = false; // close the top window and refresh the one below
    let mut push: Option<SupplyWin> = None;
    let mut ask: Option<(String, Answer)> = None;
    let mut new_err: Option<String> = None;
    let mut notice: Option<String> = None;
    let add_mod = ctx.input(|i| i.modifiers.command || i.modifiers.shift);
    let Some(top) = st.stack.last_mut() else { return };
    match top {
        SupplyWin::Needed { item, date, desc } => {
            let mut r = (false, false, false);
            egui::Modal::new(egui::Id::unique("sup_needed_edit")).show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(RichText::new("Supply Needed").strong().size(15.0));
                egui::Grid::new("sne").num_columns(2).show(ui, |ui| {
                    ui.label("Date");
                    ui.add(TextEdit::singleline(date).desired_width(100.0));
                    ui.end_row();
                    ui.label("Description");
                    ui.add(TextEdit::multiline(desc).desired_width(260.0).desired_rows(3));
                    ui.end_row();
                });
                show_err(ui);
                r = modal_buttons(ui, true);
            });
            let (save, cancel, del) = r;
            if save {
                match s.supply_needed_save(item, date, desc) {
                    Ok(()) => done = true,
                    Err(e) => new_err = Some(e.0),
                }
            } else if del {
                // FrmSupplyNeededEdit deletes without asking.
                match s.supply_needed_delete(item) {
                    Ok(()) => done = true,
                    Err(e) => new_err = Some(e.0),
                }
            } else if cancel {
                done = true;
            }
        }
        SupplyWin::Suppliers { rows, selected } => {
            let (mut add, mut close) = (false, false);
            let mut open: Option<usize> = None;
            egui::Modal::new(egui::Id::unique("sup_suppliers")).show(ctx, |ui| {
                ui.set_min_width(800.0);
                ui.label(RichText::new("Suppliers").strong().size(15.0));
                let mut g = cd_core::grid::Grid::new("Suppliers", &[("Name", 110.0), ("Phone", 90.0), ("CustomerID", 80.0), ("Website", 180.0), ("UserName", 80.0), ("Password", 80.0), ("Note", 150.0)]);
                for x in rows.iter() {
                    g.add(cd_core::grid::cells([x.name.clone(), x.phone.clone(), x.customer_id.clone(), x.website.clone(), x.user_name.clone(), x.password.clone(), x.note.clone()]));
                }
                let r = grid_box(ui, "sup_sup_grid", &g, 780.0, 320.0, |i| *selected == Some(i));
                if let Some(i) = r.clicked {
                    *selected = Some(i);
                }
                open = r.double_clicked;
                show_err(ui);
                ui.horizontal(|ui| {
                    add = ui.button("Add").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if add {
                push = Some(SupplyWin::SupplierEdit { item: Supplier::default(), edit: Supplier::default() });
            }
            if let Some(i) = open {
                push = Some(SupplyWin::SupplierEdit { item: rows[i].clone(), edit: rows[i].clone() });
            }
            if close {
                done = true;
            }
        }
        SupplyWin::SupplierEdit { item, edit } => {
            let mut r = (false, false, false);
            egui::Modal::new(egui::Id::unique("sup_supplier_edit")).show(ctx, |ui| {
                ui.set_min_width(420.0);
                ui.label(RichText::new("Supplier").strong().size(15.0));
                egui::Grid::new("spe").num_columns(2).show(ui, |ui| {
                    for (l, v) in [("Name", &mut edit.name), ("Phone", &mut edit.phone), ("Customer ID", &mut edit.customer_id), ("Website", &mut edit.website), ("User Name", &mut edit.user_name), ("Password", &mut edit.password)] {
                        ui.label(l);
                        ui.add(TextEdit::singleline(v).desired_width(260.0));
                        ui.end_row();
                    }
                    ui.label("Note");
                    ui.add(TextEdit::multiline(&mut edit.note).desired_width(260.0).desired_rows(3));
                    ui.end_row();
                });
                show_err(ui);
                r = modal_buttons(ui, true);
            });
            let (save, cancel, del) = r;
            if save {
                let e = edit.clone();
                match s.supplier_save(item, &e) {
                    Ok(()) => done = true,
                    Err(x) => new_err = Some(x.0),
                }
            } else if del {
                if item.supplier_num == 0 {
                    done = true;
                } else {
                    ask = Some(("Delete?".into(), Answer::DeleteSupplier));
                }
            } else if cancel {
                done = true;
            }
        }
        SupplyWin::Supplies { filter, supplier, category, list, rows, selected, enter_qty, qty_edit } => {
            let suppliers = s.suppliers().unwrap_or_default();
            let cats = s.supply_categories().unwrap_or_default();
            let (mut refill, mut add, mut up, mut down, mut orders_sel, mut orders_qty, mut close) = (false, false, false, false, false, false, false);
            let mut open: Option<usize> = None;
            egui::Modal::new(egui::Id::unique("sup_supplies")).show(ctx, |ui| {
                ui.set_min_width(860.0);
                ui.label(RichText::new("Supplies").strong().size(15.0));
                ui.horizontal(|ui| {
                    ui.label("Supplier");
                    let name = supplier.and_then(|n| suppliers.iter().find(|x| x.supplier_num == n)).map_or("All".to_string(), |x| x.name.clone());
                    ComboBox::from_id_salt("sup_supplier").width(150.0).selected_text(name).show_ui(ui, |ui| {
                        refill |= ui.selectable_value(supplier, None, "All").clicked();
                        for x in &suppliers {
                            refill |= ui.selectable_value(supplier, Some(x.supplier_num), &x.name).clicked();
                        }
                    });
                    ui.label("Category");
                    let cname = category.and_then(|n| cats.iter().find(|x| x.def_num == n)).map_or("All".to_string(), |x| x.item_name.clone());
                    ComboBox::from_id_salt("sup_cat").width(150.0).selected_text(cname).show_ui(ui, |ui| {
                        refill |= ui.selectable_value(category, None, "All").clicked();
                        for x in &cats {
                            refill |= ui.selectable_value(category, Some(x.def_num), &x.item_name).clicked();
                        }
                    });
                    ui.label("Search");
                    refill |= ui.add(TextEdit::singleline(&mut filter.find).desired_width(120.0)).changed();
                    refill |= ui.checkbox(&mut filter.show_hidden, "Show Hidden").clicked();
                    if ui.checkbox(enter_qty, "Enter Qtys").clicked() {
                        refill = true;
                    }
                });
                let cols = [("Category", 130.0), ("Catalog #", 80.0), ("Supplier", 100.0), ("Description", 160.0), ("Price", 60.0), ("Stock", 50.0), ("On Hand", 60.0), ("Order", 50.0), ("Hidden", 50.0)];
                let mut g = cd_core::grid::Grid::new("Supplies", &cols);
                for r in rows.iter() {
                    g.add(cd_core::grid::cells(r.clone()));
                }
                let sel = selected.clone();
                let r = grid_box(ui, "sup_supplies_grid", &g, 840.0, 400.0, |i| sel.contains(&i));
                if let Some(i) = r.clicked {
                    toggle(selected, i, add_mod);
                    if *enter_qty {
                        *qty_edit = list.get(i).map(|x| (i, format!("{}", x.level_on_hand), if x.order_qty == 0 { String::new() } else { x.order_qty.to_string() }));
                    }
                }
                open = r.double_clicked;
                if let Some((i, on_hand, order)) = qty_edit {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}:", list.get(*i).map(|x| x.descript.clone()).unwrap_or_default()));
                        ui.label("On Hand");
                        ui.add(TextEdit::singleline(on_hand).desired_width(60.0));
                        ui.label("Order");
                        ui.add(TextEdit::singleline(order).desired_width(60.0));
                        if ui.button("Set").clicked() {
                            if let Some(x) = list.get(*i) {
                                if let Err(e) = s.supply_set_counts(x, on_hand, order) {
                                    new_err = Some(e.0);
                                }
                                refill = true;
                            }
                        }
                    });
                }
                show_err(ui);
                ui.horizontal(|ui| {
                    add = ui.button("Add").clicked();
                    up = ui.button("Up").clicked();
                    down = ui.button("Down").clicked();
                    ui.separator();
                    ui.label("Create Orders from");
                    orders_sel = ui.button("Selected").clicked();
                    orders_qty = ui.button("Order Qtys").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            filter.suppliers = supplier.map(|n| vec![n]);
            filter.categories = category.map(|n| vec![n]);
            if add {
                let sel = selected.first().and_then(|i| list.get(*i)).cloned();
                match s.supply_new(*supplier, sel.as_ref(), *category) {
                    Ok((item, fields)) => push = Some(SupplyWin::SupplyEdit { item, fields }),
                    Err(e) => new_err = Some(e.0),
                }
            }
            if let Some(i) = open {
                let item = list[i].clone();
                let fields = s.supply_fields(&item);
                push = Some(SupplyWin::SupplyEdit { item, fields });
            }
            if up || down {
                let f = filter.clone();
                match s.supply_move(&f, list, selected, up) {
                    Ok(()) => {
                        // The selection moves with the supplies.
                        let n = list.len();
                        let moved = (up && selected.iter().all(|i| *i > 0)) || (!up && selected.iter().all(|i| i + 1 < n));
                        if moved {
                            for i in selected.iter_mut() {
                                if up {
                                    *i -= 1;
                                } else {
                                    *i += 1;
                                }
                            }
                        }
                        refill = true;
                    }
                    Err(e) => new_err = Some(e.0),
                }
            }
            if orders_sel || orders_qty {
                let chosen: Vec<Supply> = if orders_qty { list.clone() } else { selected.iter().filter_map(|i| list.get(*i).cloned()).collect() };
                match s.supply_create_orders(&chosen, orders_qty) {
                    Ok(n) => {
                        notice = Some(format!("Done. Added {n} orders.  Manage orders from Orders window"));
                        done = true;
                    }
                    Err(e) => new_err = Some(e.0),
                }
            }
            if refill && !done {
                match s.supplies_list(filter) {
                    Ok((l, r)) => {
                        *list = l;
                        *rows = r;
                    }
                    Err(e) => new_err = Some(e.0),
                }
            }
            if close {
                done = true;
            }
        }
        SupplyWin::SupplyEdit { item, fields } => {
            let cats = s.supply_categories().unwrap_or_default();
            let supplier = s.suppliers().unwrap_or_default().into_iter().find(|x| x.supplier_num == item.supplier_num).map(|x| x.name).unwrap_or_default();
            let mut r = (false, false, false);
            egui::Modal::new(egui::Id::unique("sup_supply_edit")).show(ctx, |ui| {
                ui.set_min_width(420.0);
                ui.label(RichText::new("Supply").strong().size(15.0));
                egui::Grid::new("sse").num_columns(2).show(ui, |ui| {
                    ui.label("Supplier");
                    ui.label(supplier);
                    ui.end_row();
                    ui.label("Category");
                    let cname = cats.iter().find(|x| x.def_num == fields.category).map(|x| x.item_name.clone()).unwrap_or_default();
                    ComboBox::from_id_salt("sse_cat").width(200.0).selected_text(cname).show_ui(ui, |ui| {
                        for c in &cats {
                            ui.selectable_value(&mut fields.category, c.def_num, &c.item_name);
                        }
                    });
                    ui.end_row();
                    for (l, v) in [
                        ("Catalog #", &mut fields.catalog_number),
                        ("Description", &mut fields.descript),
                        ("Level Desired", &mut fields.level_desired),
                        ("Order Qty", &mut fields.order_qty),
                        ("Price", &mut fields.price),
                        ("On Hand", &mut fields.on_hand),
                    ] {
                        ui.label(l);
                        ui.add(TextEdit::singleline(v).desired_width(200.0));
                        ui.end_row();
                    }
                    ui.label("");
                    ui.checkbox(&mut fields.hidden, "Hidden");
                    ui.end_row();
                });
                show_err(ui);
                r = modal_buttons(ui, true);
            });
            let (save, cancel, del) = r;
            if save {
                let f = fields.clone();
                match s.supply_save(item, &f) {
                    Ok(()) => done = true,
                    Err(e) => new_err = Some(e.0),
                }
            } else if del {
                if item.supply_num == 0 {
                    done = true;
                } else {
                    ask = Some(("Delete?".into(), Answer::DeleteSupply));
                }
            } else if cancel {
                done = true;
            }
        }
        SupplyWin::Orders { supplier, show_received, orders, selected, items } => {
            let suppliers = s.suppliers().unwrap_or_default();
            let (mut refill, mut new_order, mut add_supply, mut close) = (false, false, false, false);
            let mut print_order = false;
            let (mut open_order, mut open_item, mut pick): (Option<usize>, Option<usize>, Option<usize>) = (None, None, None);
            egui::Modal::new(egui::Id::unique("sup_orders")).show(ctx, |ui| {
                ui.set_min_width(860.0);
                ui.label(RichText::new("Supply Orders").strong().size(15.0));
                ui.horizontal(|ui| {
                    ui.label("Supplier");
                    let name = supplier.and_then(|n| suppliers.iter().find(|x| x.supplier_num == n)).map_or("All".to_string(), |x| x.name.clone());
                    ComboBox::from_id_salt("so_supplier").width(160.0).selected_text(name).show_ui(ui, |ui| {
                        refill |= ui.selectable_value(supplier, None, "All").clicked();
                        for x in &suppliers {
                            refill |= ui.selectable_value(supplier, Some(x.supplier_num), &x.name).clicked();
                        }
                    });
                    refill |= ui.checkbox(show_received, "Show Received").clicked();
                    new_order = ui.button("New Order").clicked();
                });
                let mut g = cd_core::grid::Grid::new("Orders", &[("Date Placed", 80.0), ("Date Received", 90.0), ("Amount", 70.0), ("Shipping", 70.0), ("Supplier", 120.0), ("Note", 260.0), ("Placed By", 100.0)]);
                for (_, c) in orders.iter() {
                    g.add(cd_core::grid::cells(c.clone()));
                }
                let r = grid_box(ui, "so_grid", &g, 840.0, 220.0, |i| *selected == Some(i));
                pick = r.clicked;
                open_order = r.double_clicked;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Supplies on the Order").strong());
                    add_supply = ui.button("Add Supply").clicked();
                });
                let mut g = cd_core::grid::Grid::new("Items", &[("Catalog #", 80.0), ("Description", 320.0), ("Qty", 60.0), ("Price/Unit", 70.0), ("Subtotal", 70.0), ("Date Received", 90.0)]);
                for (_, c) in items.iter() {
                    g.add(cd_core::grid::cells(c.clone()));
                }
                let r = grid_box(ui, "so_items", &g, 840.0, 220.0, |_| false);
                open_item = r.double_clicked;
                show_err(ui);
                ui.horizontal(|ui| {
                    print_order = ui.button("Print").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if print_order {
                // butPrint_Click: the selected order's items, under its heading.
                match selected.and_then(|i| orders.get(i)) {
                    Some((o, _)) if !items.is_empty() => {
                        let sup = suppliers.iter().find(|x| x.supplier_num == o.supplier_num).cloned().unwrap_or_default();
                        let rows: Vec<Vec<String>> = items.iter().map(|(_, c)| c.clone()).collect();
                        let doc = cd_core::print_more::supply_order_doc(
                            o.supply_order_num,
                            o.date_placed,
                            (&sup.name, &sup.phone, &sup.note),
                            &[("Catalog #", 80), ("Description", 320), ("Qty", 60), ("Price/Unit", 70), ("Subtotal", 70), ("Date Received", 90)],
                            rows,
                        );
                        if let Err(e) = super::printing::print_logged(s, &doc, &cd_core::print_more::supply_order_title(o.date_placed), false, 0) {
                            new_err = Some(e);
                        }
                    }
                    _ => new_err = Some("Supply list is Empty.".into()),
                }
            }
            if let Some(i) = pick.or(open_order) {
                *selected = Some(i);
                *items = s.supply_order_items(orders[i].0.supply_order_num).unwrap_or_default();
            }
            if refill {
                *orders = s.supply_orders(supplier.unwrap_or(0), *show_received).unwrap_or_default();
                *selected = None;
                items.clear();
            }
            if new_order {
                let list: Vec<SupplyOrder> = orders.iter().map(|x| x.0.clone()).collect();
                match s.supply_order_new(*supplier, &list) {
                    Ok(o) => {
                        *orders = s.supply_orders(supplier.unwrap_or(0), *show_received).unwrap_or_default();
                        *selected = orders.iter().position(|x| x.0.supply_order_num == o.supply_order_num);
                        items.clear();
                    }
                    Err(e) => new_err = Some(e.0),
                }
            }
            if let Some(i) = open_order {
                let mut item = orders[i].0.clone();
                let fields = s.supply_order_fields(&mut item);
                push = Some(SupplyWin::OrderEdit { item, fields });
            }
            if let Some(i) = open_item {
                let item = items[i].0.clone();
                let supply = s.db.select_one::<Supply>(item.supply_num).ok().flatten().unwrap_or_default();
                push = Some(SupplyWin::ItemEdit { qty: item.qty.to_string(), price: cd_core::supplies::n2(item.price), received: if chrono::Datelike::year(&item.date_received) > 1880 { cd_core::format::short_date_raw(item.date_received) } else { String::new() }, item, supply });
            }
            if add_supply {
                match selected.and_then(|i| orders.get(i)) {
                    None => new_err = Some("Please select a supply order to add items to first.".into()),
                    Some(o) => {
                        let f = SupplyFilter { suppliers: Some(vec![o.0.supplier_num]), ..Default::default() };
                        if let Ok((list, rows)) = s.supplies_list(&f) {
                            push = Some(SupplyWin::PickSupplies { order: o.0.clone(), list, rows, selected: vec![] });
                        }
                    }
                }
            }
            if close {
                // FormClosing: the Show Received box is remembered.
                let _ = s.supply_set_show_received(*show_received);
                done = true;
            }
        }
        SupplyWin::PickSupplies { order, list, rows, selected } => {
            let (mut ok, mut cancel) = (false, false);
            let mut dbl: Option<usize> = None;
            egui::Modal::new(egui::Id::unique("sup_pick")).show(ctx, |ui| {
                ui.set_min_width(700.0);
                ui.label(RichText::new("Select Supplies").strong().size(15.0));
                let mut g = cd_core::grid::Grid::new("Supplies", &[("Category", 130.0), ("Catalog #", 80.0), ("Supplier", 100.0), ("Description", 200.0), ("Price", 60.0)]);
                for r in rows.iter() {
                    g.add(cd_core::grid::cells(r[..5].to_vec()));
                }
                let sel = selected.clone();
                let r = grid_box(ui, "sup_pick_grid", &g, 680.0, 360.0, |i| sel.contains(&i));
                if let Some(i) = r.clicked {
                    toggle(selected, i, add_mod);
                }
                dbl = r.double_clicked;
                show_err(ui);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                        ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            let chosen: Option<Vec<Supply>> = if let Some(i) = dbl {
                Some(vec![list[i].clone()])
            } else if ok {
                if selected.is_empty() {
                    new_err = Some("Please select a supply from the list first.".into());
                    None
                } else {
                    Some(selected.iter().map(|i| list[*i].clone()).collect())
                }
            } else {
                None
            };
            if let Some(c) = chosen {
                match s.supply_order_add(order, &c) {
                    Ok(()) => done = true,
                    Err(e) => new_err = Some(e.0),
                }
            }
            if cancel {
                done = true;
            }
        }
        SupplyWin::OrderEdit { item, fields } => {
            let users = s.db.select::<cd_model::Userod>("WHERE IsHidden = 0 ORDER BY UserName", ()).unwrap_or_default();
            let supplier = s.suppliers().unwrap_or_default().into_iter().find(|x| x.supplier_num == item.supplier_num).map(|x| x.name).unwrap_or_default();
            let today = s.today();
            let mut r = (false, false, false);
            egui::Modal::new(egui::Id::unique("sup_order_edit")).show(ctx, |ui| {
                ui.set_min_width(420.0);
                ui.label(RichText::new("Supply Order").strong().size(15.0));
                egui::Grid::new("soe").num_columns(2).show(ui, |ui| {
                    ui.label("Supplier");
                    ui.label(supplier);
                    ui.end_row();
                    ui.label("Date Placed");
                    ui.add(TextEdit::singleline(&mut fields.date_placed).desired_width(100.0));
                    ui.end_row();
                    ui.label("Placed By");
                    let uname = users.iter().find(|u| u.user_num == fields.user_num).map_or("none".to_string(), |u| u.user_name.clone());
                    ComboBox::from_id_salt("soe_user").width(160.0).selected_text(uname).show_ui(ui, |ui| {
                        ui.selectable_value(&mut fields.user_num, 0, "none");
                        for u in &users {
                            ui.selectable_value(&mut fields.user_num, u.user_num, &u.user_name);
                        }
                    });
                    ui.end_row();
                    ui.label("Amount");
                    ui.add(TextEdit::singleline(&mut fields.amount_total).desired_width(100.0));
                    ui.end_row();
                    ui.label("Shipping");
                    ui.add(TextEdit::singleline(&mut fields.shipping).desired_width(100.0));
                    ui.end_row();
                    ui.label("Date Received");
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut fields.date_received).desired_width(100.0));
                        if ui.small_button("Today").clicked() {
                            fields.date_received = cd_core::format::short_date_raw(today);
                        }
                    });
                    ui.end_row();
                    ui.label("Note");
                    ui.add(TextEdit::multiline(&mut fields.note).desired_width(240.0).desired_rows(3));
                    ui.end_row();
                });
                show_err(ui);
                r = modal_buttons(ui, true);
            });
            let (save, cancel, del) = r;
            if save {
                let f = fields.clone();
                match s.supply_order_save(item, &f, None) {
                    Ok(Some(q)) => ask = Some((q, Answer::MarkItems)),
                    Ok(None) => done = true,
                    Err(e) => new_err = Some(e.0),
                }
            } else if del {
                ask = Some(("Delete entire order?".into(), Answer::DeleteOrder));
            } else if cancel {
                done = true;
            }
        }
        SupplyWin::ItemEdit { item, supply, qty, price, received } => {
            let today = s.today();
            let mut r = (false, false, false);
            egui::Modal::new(egui::Id::unique("sup_item_edit")).show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(RichText::new("Supply Order Item").strong().size(15.0));
                egui::Grid::new("sie").num_columns(2).show(ui, |ui| {
                    ui.label("Catalog #");
                    ui.label(&supply.catalog_number);
                    ui.end_row();
                    ui.label("Description");
                    ui.label(&supply.descript);
                    ui.end_row();
                    ui.label("Qty");
                    ui.add(TextEdit::singleline(qty).desired_width(80.0));
                    ui.end_row();
                    ui.label("Price/Unit");
                    ui.add(TextEdit::singleline(price).desired_width(80.0));
                    ui.end_row();
                    ui.label("Subtotal");
                    let sub = qty.trim().parse::<i32>().ok().zip(price.trim().replace(',', "").parse::<f64>().ok()).map(|(q, p)| cd_core::supplies::n2(q as f64 * p)).unwrap_or_default();
                    ui.label(sub);
                    ui.end_row();
                    ui.label("Date Received");
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(received).desired_width(100.0));
                        if ui.small_button("Today").clicked() {
                            *received = cd_core::format::short_date_raw(today);
                        }
                    });
                    ui.end_row();
                });
                show_err(ui);
                r = modal_buttons(ui, true);
            });
            let (save, cancel, del) = r;
            let res = if save {
                Some(s.supply_order_item_save(item, qty, price, received))
            } else if del {
                Some(s.supply_order_item_delete(item))
            } else {
                None
            };
            match res {
                Some(Ok(())) => done = true,
                Some(Err(e)) => new_err = Some(e.0),
                None => {}
            }
            if cancel {
                done = true;
            }
        }
        SupplyWin::Equipment { mode, from, to, find, list, rows, selected } => {
            let (mut refill, mut add, mut close) = (false, false, false);
            let mut print_eq = false;
            let mut open: Option<usize> = None;
            egui::Modal::new(egui::Id::unique("sup_equipment")).show(ctx, |ui| {
                ui.set_min_width(860.0);
                ui.label(RichText::new("Equipment").strong().size(15.0));
                ui.horizontal(|ui| {
                    refill |= ui.radio_value(mode, 0, "Purchased").clicked();
                    refill |= ui.radio_value(mode, 1, "Sold").clicked();
                    refill |= ui.radio_value(mode, 2, "All").clicked();
                    ui.label("From");
                    ui.add(TextEdit::singleline(from).desired_width(90.0));
                    ui.label("To");
                    ui.add(TextEdit::singleline(to).desired_width(90.0));
                    refill |= ui.button("Refresh").clicked();
                    ui.label("SN/Descr/Loc");
                    refill |= ui.add(TextEdit::singleline(find).desired_width(120.0)).changed();
                });
                let mut cols = vec![("Description", 150.0), ("SerialNumber", 90.0), ("Yr", 40.0), ("DatePurchased", 90.0)];
                if *mode != 0 {
                    cols.push(("DateSold", 90.0));
                }
                cols.extend([("Cost", 80.0), ("Est Value", 80.0)]);
                if *mode != 0 {
                    cols.push(("Location", 80.0));
                }
                cols.push(("Status", 160.0));
                let mut g = cd_core::grid::Grid::new("Equipment", &cols);
                for r in rows.iter() {
                    g.add(cd_core::grid::cells(r.clone()));
                }
                let r = grid_box(ui, "eq_grid", &g, 840.0, 380.0, |i| *selected == Some(i));
                if let Some(i) = r.clicked {
                    *selected = Some(i);
                }
                open = r.double_clicked;
                show_err(ui);
                ui.horizontal(|ui| {
                    add = ui.button("Add").clicked();
                    print_eq = ui.button("Print").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
                    });
                });
            });
            if print_eq {
                let mut c: Vec<(&str, i32)> = vec![("Description", 150), ("SerialNumber", 90), ("Yr", 40), ("DatePurchased", 90)];
                if *mode != 0 {
                    c.push(("DateSold", 90));
                }
                c.extend([("Cost", 80), ("Est Value", 80)]);
                if *mode != 0 {
                    c.push(("Location", 80));
                }
                c.push(("Status", 160));
                let doc = cd_core::print_more::equipment_doc(*mode as i32, from, to, &c, rows.clone());
                if let Err(e) = super::printing::print_logged(s, &doc, "Equipment list printed", true, 0) {
                    new_err = Some(e);
                }
            }
            if refill {
                match s.equipment_list(*mode, from, to, find) {
                    Ok((l, r)) => {
                        *list = l;
                        *rows = r;
                    }
                    Err(e) => new_err = Some(e.0),
                }
            }
            if add {
                match s.equipment_new() {
                    Ok(item) => {
                        let fields = s.equipment_fields(&item);
                        push = Some(SupplyWin::EquipmentEdit { item, fields });
                    }
                    Err(e) => new_err = Some(e.0),
                }
            }
            if let Some(i) = open {
                let item = list[i].clone();
                let fields = s.equipment_fields(&item);
                push = Some(SupplyWin::EquipmentEdit { item, fields });
            }
            if close {
                done = true;
            }
        }
        SupplyWin::EquipmentEdit { item, fields } => {
            let mut r = (false, false, false);
            let mut generate = false;
            egui::Modal::new(egui::Id::unique("sup_equipment_edit")).show(ctx, |ui| {
                ui.set_min_width(420.0);
                ui.label(RichText::new("Equipment").strong().size(15.0));
                egui::Grid::new("eqe").num_columns(2).show(ui, |ui| {
                    ui.label("Date Entry");
                    ui.label(cd_core::format::short_date_raw(item.date_entry));
                    ui.end_row();
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut fields.description).desired_width(240.0));
                    ui.end_row();
                    ui.label("Serial Number");
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut fields.serial_number).desired_width(120.0));
                        generate = ui.small_button("Generate").clicked();
                    });
                    ui.end_row();
                    for (l, v) in [
                        ("Model Year", &mut fields.model_year),
                        ("Date Purchased", &mut fields.date_purchased),
                        ("Date Sold", &mut fields.date_sold),
                        ("Purchase Cost", &mut fields.purchase_cost),
                        ("Est Value", &mut fields.market_value),
                        ("Location", &mut fields.location),
                        ("Status", &mut fields.status),
                    ] {
                        ui.label(l);
                        ui.add(TextEdit::singleline(v).desired_width(240.0));
                        ui.end_row();
                    }
                });
                show_err(ui);
                r = modal_buttons(ui, true);
            });
            if generate {
                match s.equipment_serial() {
                    Ok(sn) => {
                        item.serial_number = sn.clone();
                        fields.serial_number = sn;
                    }
                    Err(e) => new_err = Some(e.0),
                }
            }
            let (save, cancel, del) = r;
            if save {
                let f = fields.clone();
                match s.equipment_save(item, &f, false) {
                    Ok(Some(q)) => ask = Some((q, Answer::EquipmentFuture)),
                    Ok(None) => done = true,
                    Err(e) => new_err = Some(e.0),
                }
            } else if del {
                if item.equipment_num == 0 {
                    done = true;
                } else {
                    ask = Some(("Delete?".into(), Answer::DeleteEquipment));
                }
            } else if cancel {
                done = true;
            }
        }
    }
    if new_err.is_some() {
        st.error = new_err;
    }
    if let Some(w) = push {
        st.error = None;
        st.stack.push(w);
    }
    if ask.is_some() {
        st.question = ask;
    }
    if done {
        close_top(s, st);
    }
    if notice.is_some() {
        st.notice = notice;
    }
}
