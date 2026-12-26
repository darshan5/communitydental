//! Claims leftovers: the EOB scans window of an insurance check (FormImages opened with a ClaimPaymentNum: the
//! check's EOB list, Import, Delete and the picture), the carrier picker of the batch window (FormCarriers in select
//! mode), the claim window's insurance payments grid, and the check window's deposit Edit.
use super::shell::Main;
use super::widgets;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

/// The EOB window of one check.
pub(super) struct EobWin {
    pub claim_payment_num: i64,
    pub rows: Vec<cd_model::EobAttach>,
    pub selected: Option<usize>,
    /// The picture showing, by EobAttachNum.
    texture: Option<(i64, Option<egui::TextureHandle>)>,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

impl EobWin {
    pub(super) fn open(s: &mut cd_core::Session, claim_payment_num: i64) -> Result<EobWin, String> {
        let rows = s.eob_list(claim_payment_num).map_err(|e| e.0)?;
        // ModuleSelectedClaimPayment selects the first node.
        let selected = if rows.is_empty() { None } else { Some(0) };
        Ok(EobWin { claim_payment_num, rows, selected, texture: None, confirm_delete: false, error: None })
    }

    fn refill(&mut self, s: &mut cd_core::Session) {
        self.rows = s.eob_list(self.claim_payment_num).unwrap_or_default();
    }

    /// Import with the files chosen (ToolBarImport_Click for an EOB): each file imported; the tree refilled and the
    /// last one selected.
    pub(super) fn import(&mut self, s: &mut cd_core::Session, files: &[String]) {
        let mut last = None;
        let mut copied = true;
        for f in files {
            match s.eob_import(self.claim_payment_num, f) {
                Ok(e) => last = Some(e.eob_attach_num),
                Err(e) => {
                    self.error = Some(e.0);
                    copied = false;
                }
            }
        }
        if copied {
            self.refill(s);
        }
        if let Some(n) = last {
            self.refill(s);
            self.selected = self.rows.iter().position(|r| r.eob_attach_num == n);
        }
    }

    /// Delete after "Delete EOB?" (OK).
    pub(super) fn delete_selected(&mut self, s: &mut cd_core::Session) {
        let Some(e) = self.selected.and_then(|i| self.rows.get(i)).cloned() else { return };
        self.texture = None;
        if let Err(err) = s.eob_delete(&e) {
            self.error = Some(err.0);
        }
        self.selected = None;
        self.refill(s);
    }
}

/// The EOB window. Returns true when it closes.
pub(super) fn show_eob(ctx: &egui::Context, s: &mut cd_core::Session, w: &mut EobWin) -> bool {
    if w.confirm_delete {
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("eob_delete_q")).show(ctx, |ui| {
            ui.label("Delete EOB?");
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                w.confirm_delete = false;
                w.delete_selected(s);
            }
            Some(false) => w.confirm_delete = false,
            None => {}
        }
        return false;
    }
    let (mut close, mut import, mut delete) = (false, false, false);
    let sel = w.selected.and_then(|i| w.rows.get(i)).cloned();
    if let Some(e) = &sel {
        if w.texture.as_ref().map(|t| t.0) != Some(e.eob_attach_num) {
            let tex = s.eob_bytes(e).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|img| {
                let rgba = img.to_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
                ctx.load_texture(format!("eob{}", e.eob_attach_num), ci, egui::TextureOptions::LINEAR)
            });
            w.texture = Some((e.eob_attach_num, tex));
        }
    } else {
        w.texture = None;
    }
    egui::Modal::new(egui::Id::unique("eob_images")).show(ctx, |ui| {
        ui.set_min_width(900.0);
        ui.label(RichText::new("Images").strong().size(15.0));
        ui.horizontal(|ui| {
            import = ui.button("Import").on_hover_text("Import a scanned EOB from a file").clicked();
            delete = ui.add_enabled(sel.is_some(), Button::new("Delete")).clicked();
        });
        ui.horizontal_top(|ui| {
            // A fixed row height: the separator spans the row, and in a self-sizing window it would grow it every frame.
            ui.set_height(500.0);
            ui.vertical(|ui| {
                ui.set_width(220.0);
                egui::ScrollArea::vertical().id_salt("eob_tree").max_height(500.0).show(ui, |ui| {
                    for (i, r) in w.rows.iter().enumerate() {
                        if ui.selectable_label(w.selected == Some(i), &r.file_name).clicked() {
                            w.selected = Some(i);
                        }
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                match w.texture.as_ref().and_then(|t| t.1.as_ref()) {
                    Some(t) => {
                        let size = t.size_vec2();
                        let scale = (640.0 / size.x).min(500.0 / size.y).min(1.0);
                        ui.image((t.id(), size * scale));
                    }
                    None if sel.is_some() => {
                        ui.weak("This file can't be shown here.");
                    }
                    None => {}
                }
            });
        });
        if let Some(e) = &w.error {
            ui.colored_label(Color32::DARK_RED, e);
        }
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    if import {
        w.error = None;
        if let Some(files) = rfd::FileDialog::new().set_title("Import").pick_files() {
            let names: Vec<String> = files.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            w.import(s, &names);
        }
    }
    if delete {
        w.confirm_delete = true;
    }
    close
}

/// FormCarriers in select mode: the carriers not hidden; OK or double-click picks one.
#[derive(Default)]
pub(super) struct CarrierPick {
    pub rows: Vec<cd_core::setup_ins::CarrierRow>,
    pub selected: Option<usize>,
}

impl CarrierPick {
    pub(super) fn open(s: &mut cd_core::Session) -> Result<CarrierPick, String> {
        let rows = s.carriers_list(&Default::default()).map_err(|e| e.0)?;
        Ok(CarrierPick { rows, selected: None })
    }
}

/// Some(Some(name)) when a carrier is picked, Some(None) on Cancel.
pub(super) fn show_carrier_pick(ctx: &egui::Context, w: &mut CarrierPick) -> Option<Option<String>> {
    let mut out = None;
    egui::Modal::new(egui::Id::unique("carrier_pick")).show(ctx, |ui| {
        ui.set_min_width(760.0);
        ui.label(RichText::new("Carriers").strong().size(15.0));
        let mut g = cd_core::grid::Grid::new("Carriers", &[("Carrier Name", 160.0), ("Phone", 90.0), ("Address", 130.0), ("City", 90.0), ("ST", 30.0), ("Zip", 60.0), ("ElectID", 60.0)]);
        for r in &w.rows {
            g.add(cd_core::grid::cells(r.cells.iter().take(7).cloned().collect::<Vec<String>>()));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(740.0, 380.0), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let r = widgets::grid(&mut child, "carrier_pick_grid", &g, w.selected);
        if let Some(i) = r.clicked {
            w.selected = Some(i);
        }
        if let Some(i) = r.double_clicked {
            out = Some(w.rows.get(i).and_then(|r| r.cells.first().cloned()));
        }
        ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                out = Some(None);
            }
            if ui.add_enabled(w.selected.is_some(), Button::new(RichText::new("OK").strong()).min_size(vec2(75.0, 24.0))).clicked() {
                out = Some(w.selected.and_then(|i| w.rows.get(i)).and_then(|r| r.cells.first().cloned()));
            }
        }));
    });
    out
}

/// The claim window's insurance payments grid (gridPay); the row double-clicked.
pub(super) fn claim_checks_grid(ui: &mut egui::Ui, rows: &[cd_core::claims_more2::ClaimCheckRow]) -> Option<i64> {
    let mut g = cd_core::grid::Grid::new("Insurance Payments", &[("Date", 70.0), ("Type", 60.0), ("Amount", 80.0), ("Check Num", 90.0), ("Bank/Branch", 100.0), ("Note", 180.0)]);
    for r in rows {
        g.add(cd_core::grid::cells(r.cells.clone()));
    }
    let (rect, _) = ui.allocate_exact_size(vec2(600.0, 70.0), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    let r = widgets::grid(&mut child, "claim_checks", &g, None);
    r.double_clicked.and_then(|i| rows.get(i)).map(|r| r.claim_payment_num)
}

/// The check window's Payment Group and (clinics on) Clinic boxes.
pub(super) fn check_group_clinic(ui: &mut egui::Ui, salt: &str, c: &cd_core::claims::CheckView, f: &mut cd_core::claims::CheckFields, clinics: &Option<Vec<(i64, String)>>) {
    egui::Grid::new(format!("{salt}_gc")).num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
        ui.label("Payment Group");
        let name = c.pay_groups.iter().find(|d| d.def_num == f.pay_group).map_or(String::new(), |d| d.item_name.clone());
        egui::ComboBox::from_id_salt(format!("{salt}_group")).width(220.0).selected_text(name).show_ui(ui, |ui| {
            for d in &c.pay_groups {
                ui.selectable_value(&mut f.pay_group, d.def_num, &d.item_name);
            }
        });
        ui.end_row();
        if let Some(list) = clinics {
            ui.label("Clinic");
            let name = list.iter().find(|x| x.0 == f.clinic_num && x.0 != 0).map(|x| x.1.clone()).unwrap_or_else(|| "None".into());
            egui::ComboBox::from_id_salt(format!("{salt}_clinic")).width(220.0).selected_text(name).show_ui(ui, |ui| {
                ui.selectable_value(&mut f.clinic_num, 0, "None");
                for (n, a) in list.iter().filter(|x| x.0 != 0) {
                    ui.selectable_value(&mut f.clinic_num, *n, a);
                }
            });
            ui.end_row();
        }
    });
}

/// The clinics a check window offers (clinics on): the user's clinics.
pub(super) fn check_clinics(s: &mut cd_core::Session) -> Option<Vec<(i64, String)>> {
    if !cd_core::clinics::enabled(&mut s.db).unwrap_or(false) {
        return None;
    }
    let user = s.user.clone();
    let mut list = vec![(0, "None".to_string())];
    for c in cd_core::clinics::for_user(&mut s.db, &user, false).unwrap_or_default() {
        list.push((c.clinic_num, c.abbr.clone()));
    }
    Some(list)
}

/// A text box for searching the batch window's carrier, with its "..." picker button. Returns (changed, pick).
pub(super) fn carrier_box(ui: &mut egui::Ui, text: &mut String) -> (bool, bool) {
    let changed = ui.add(TextEdit::singleline(text).desired_width(160.0)).lost_focus();
    let pick = ui.small_button("...").on_hover_text("Pick a carrier").clicked();
    (changed, pick)
}

impl Main {
    /// butDepositEdit_Click: the deposit window over the check window.
    pub(super) fn check_deposit_edit_open(&mut self, deposit_num: i64) {
        match self.session.deposit_open(deposit_num) {
            Ok(e) => self.deposits = Some(Box::new(super::deposit::DepositsState { edit: Some(e), from_check: true, ..Default::default() })),
            Err(e) => self.info = Some(e.0),
        }
    }

    /// Whether the deposit window opened from a check window just closed (the state is dropped).
    pub(super) fn check_deposit_edit_done(&mut self) -> bool {
        if self.deposits.as_ref().is_some_and(|d| d.from_check && d.edit.is_none()) {
            self.deposits = None;
            return true;
        }
        false
    }

    /// The deposit window opened from a check window is still open.
    pub(super) fn check_deposit_editing(&self) -> bool {
        self.deposits.as_ref().is_some_and(|d| d.from_check && d.edit.is_some())
    }
}
