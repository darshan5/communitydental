//! The electronic transaction windows (a sent claim or report with its acknowledgement, and a 277 claim status
//! report), and the claim custom tracking status window used by the claim window and the ERA window.
use super::widgets;
use cd_core::etrans_view::{EtransView, TrackSave, TrackView, View277, TRACK_NONE_QUESTION};
use cd_core::grid::{cells, Grid};
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

/// FormEtransEdit.
pub(super) struct EtransWin {
    pub v: EtransView,
    pub notice: Option<String>,
}

/// FormEtrans277Edit, with the raw message window.
pub(super) struct Win277 {
    pub v: View277,
    pub raw: bool,
}

/// FormClaimCustomTrackingUpdate, with its question and messages.
pub(super) struct TrackWin {
    pub v: TrackView,
    pub ask_none: bool,
    pub notice: Option<String>,
}

/// The claim window's custom tracking history and status window.
#[derive(Default)]
pub(super) struct ClaimExtra {
    pub rows: Option<Vec<cd_core::etrans_view::TrackRow>>,
    pub track: Option<TrackWin>,
    /// The row double-clicked is being edited (refill afterwards).
    pub editing: bool,
}

/// FormEtransEdit: Some(true) when it closed with Save or a print (the history refills), Some(false) when cancelled.
pub(super) fn show_etrans(ctx: &egui::Context, s: &mut cd_core::Session, w: &mut EtransWin) -> Option<bool> {
    let mut open = true;
    let (mut save, mut print, mut cancel) = (false, false, false);
    egui::Window::new("Etrans Edit").id(egui::Id::new("etrans_edit")).open(&mut open).collapsible(false).default_size([760.0, 620.0]).max_height(ctx.content_rect().height() - 40.0).show(ctx, |ui| {
        egui::Grid::new("etrans_edit_boxes").num_columns(2).show(ui, |ui| {
            for (label, value) in [("DateTime Trans", &w.v.date_time_trans), ("ClaimNum", &w.v.claim_num), ("BatchNumber", &w.v.batch_number), ("TransSetNum", &w.v.trans_set_num), ("AckCode", &w.v.ack_code)] {
                ui.label(label);
                ui.add_enabled(false, TextEdit::singleline(&mut value.clone()).desired_width(220.0));
                ui.end_row();
            }
            ui.label("Note");
            ui.add(TextEdit::multiline(&mut w.v.note).desired_width(500.0).desired_rows(2));
            ui.end_row();
        });
        ui.label("Message Text Sent");
        egui::ScrollArea::vertical().id_salt("etrans_msg").max_height(180.0).show(ui, |ui| {
            ui.add(TextEdit::multiline(&mut w.v.message_text.clone()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).interactive(true));
        });
        if w.v.ack.is_some() {
            ui.group(|ui| {
                ui.label(RichText::new("Acknowledgement").strong());
                ui.horizontal(|ui| {
                    ui.label("DateTime Ack");
                    ui.add_enabled(false, TextEdit::singleline(&mut w.v.ack_date_time.clone()).desired_width(200.0));
                });
                ui.label("Message Text Received");
                egui::ScrollArea::vertical().id_salt("etrans_ack_msg").max_height(140.0).show(ui, |ui| {
                    ui.add(TextEdit::multiline(&mut w.v.ack_message.clone()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                });
                ui.horizontal(|ui| {
                    ui.label("Note");
                    ui.add(TextEdit::multiline(&mut w.v.ack_note).desired_width(500.0).desired_rows(2));
                });
            });
        }
        if let Some(n) = &w.notice {
            ui.colored_label(egui::Color32::DARK_RED, n);
        }
        ui.horizontal(|ui| {
            print = ui.add(Button::new("Print").min_size(vec2(75.0, 24.0))).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    if save {
        return match s.etrans_view_save(&w.v) {
            Ok(()) => Some(true),
            Err(e) => {
                w.notice = Some(e.0);
                None
            }
        };
    }
    if print {
        // PrinterL.TryPrintOrDebugRpPreview: logged "Etrans message text from <date> printed" for the patient.
        let doc = cd_core::etrans_view::etrans_print_doc(&w.v.message_text);
        let title = format!("Etrans message text from {} printed", cd_core::format::short_date_raw(w.v.etrans.date_time_trans.date()));
        let pat = w.v.etrans.pat_num;
        let r = super::printing::check().and_then(|_| {
            let target = s.print_target(0, &super::printing::installed()).map_err(|e| e.0)?;
            let t = title.clone();
            let mut log = || s.print_log(pat, &t).map_err(|e| e.0);
            super::printing::print(&doc, &title, 1, &target, super::printing::Paper { size: None, landscape: false }, &mut log)
        });
        match r {
            Ok(super::printing::Outcome::Printed) => {
                return match s.etrans_view_printed(&w.v) {
                    Ok(()) => Some(true),
                    Err(e) => {
                        w.notice = Some(e.0);
                        None
                    }
                };
            }
            Ok(_) => {}
            Err(e) => w.notice = Some(e),
        }
    }
    if !open || cancel {
        return Some(false);
    }
    None
}

/// FormEtrans277Edit: true when it closed.
pub(super) fn show_277(ctx: &egui::Context, w: &mut Win277) -> bool {
    let mut open = true;
    let mut close = false;
    egui::Window::new(w.v.title.clone()).id(egui::Id::new("etrans_277")).open(&mut open).collapsible(false).default_size([980.0, 520.0]).max_height(ctx.content_rect().height() - 40.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Receipt Date");
            ui.add_enabled(false, TextEdit::singleline(&mut w.v.receipt_date.clone()).desired_width(90.0));
            ui.label("Process Date");
            ui.add_enabled(false, TextEdit::singleline(&mut w.v.process_date.clone()).desired_width(90.0));
        });
        ui.horizontal(|ui| {
            for (l, v) in [("Quantity Accepted", &w.v.quantity_accepted), ("Quantity Rejected", &w.v.quantity_rejected), ("Amount Accepted", &w.v.amount_accepted), ("Amount Rejected", &w.v.amount_rejected)] {
                ui.label(l);
                ui.add_enabled(false, TextEdit::singleline(&mut v.clone()).desired_width(80.0));
            }
        });
        let widths = |c: &str| match c {
            "ServDateFrom" => 86.0,
            "ServDateTo" | "ServiceDate" | "Amount" => 80.0,
            "Status" => 54.0,
            "LName" => 150.0,
            "FName" | "ClaimIdentifier" => 100.0,
            "PayorControlNum" => 126.0,
            _ => 200.0,
        };
        let cols: Vec<(&str, f32)> = w.v.columns.iter().map(|c| (c.as_str(), widths(c))).collect();
        let mut g = Grid::new("", &cols);
        for r in &w.v.rows {
            g.add(cells(r.clone()));
        }
        egui::ScrollArea::vertical().id_salt("etrans_277_grid").max_height(360.0).show(ui, |ui| {
            widgets::grid(ui, "etrans_277_rows", &g, None);
        });
        ui.horizontal(|ui| {
            if ui.button("Raw Message").clicked() {
                w.raw = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    if w.raw {
        let mut raw_open = true;
        egui::Window::new("Raw Message").id(egui::Id::new("etrans_277_raw")).open(&mut raw_open).default_size([700.0, 400.0]).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(TextEdit::multiline(&mut w.v.raw.clone()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
            });
        });
        if !raw_open {
            w.raw = false;
        }
    }
    !open || close
}

/// FormClaimCustomTrackingUpdate: Some(Some(entries)) when saved, Some(None) when cancelled.
pub(super) fn show_track(ctx: &egui::Context, s: &mut cd_core::Session, w: &mut TrackWin) -> Option<Option<Vec<cd_model::ClaimTracking>>> {
    if w.ask_none {
        let mut answer: Option<bool> = None;
        egui::Modal::new(egui::Id::new("track_none_q")).show(ctx, |ui| {
            ui.label(TRACK_NONE_QUESTION);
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
                w.ask_none = false;
                return match s.claim_track_save(&mut w.v, true) {
                    Ok((_, saved)) => Some(Some(saved)),
                    Err(e) => {
                        w.notice = Some(e.0);
                        None
                    }
                };
            }
            Some(false) => w.ask_none = false,
            None => return None,
        }
    }
    let mut open = true;
    let (mut save, mut cancel) = (false, false);
    egui::Window::new("Custom Tracking Status Update").id(egui::Id::new("claim_track")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        egui::Grid::new("claim_track_g").num_columns(2).show(ui, |ui| {
            ui.label("Custom Track Status");
            let shown = w.v.status.and_then(|i| w.v.statuses.get(i)).map_or(String::new(), |s| s.1.clone());
            egui::ComboBox::from_id_salt("track_status").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                for (i, (_, n)) in w.v.statuses.iter().enumerate() {
                    if ui.selectable_label(w.v.status == Some(i), n).clicked() {
                        w.v.status = Some(i);
                    }
                }
            });
            ui.end_row();
            ui.label("Error Code");
            ui.add_enabled_ui(w.v.errors_enabled, |ui| {
                let shown = w.v.errors.get(w.v.error).map_or(String::new(), |e| e.1.clone());
                egui::ComboBox::from_id_salt("track_error").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                    for (i, (_, n, _)) in w.v.errors.iter().enumerate() {
                        ui.selectable_value(&mut w.v.error, i, n);
                    }
                });
            });
            ui.end_row();
            ui.label("Error Description");
            ui.add_enabled(false, TextEdit::multiline(&mut cd_core::Session::claim_track_error_desc(&w.v)).desired_width(300.0).desired_rows(2));
            ui.end_row();
            ui.label("Notes");
            ui.add(TextEdit::multiline(&mut w.v.note).desired_width(300.0).desired_rows(4));
            ui.end_row();
        });
        if let Some(n) = &w.notice {
            ui.colored_label(egui::Color32::DARK_RED, n);
        }
        ui.horizontal(|ui| {
            save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
            cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
        });
    });
    if save {
        w.notice = None;
        match s.claim_track_save(&mut w.v, false) {
            Ok((TrackSave::AskNone, _)) => w.ask_none = true,
            Ok((TrackSave::Saved, saved)) => return Some(Some(saved)),
            Err(e) => w.notice = Some(e.0),
        }
    }
    if !open || cancel {
        return Some(None);
    }
    None
}

/// The claim window's "Claim Custom Tracking Status History" grid with its Add button; a double-click edits a row
/// (ClaimHistoryEdit for its date). Returns nothing; the window's state is in `ex`.
/// Returns the claim's new custom tracking once a status was saved.
pub(super) fn claim_tracking_section(ui: &mut egui::Ui, s: &mut cd_core::Session, claim_num: i64, is_new: bool, ex: &mut ClaimExtra, error: &mut Option<String>) -> Option<i64> {
    let mut set = None;
    if ex.rows.is_none() && !is_new {
        ex.rows = s.claim_track_rows(claim_num).ok();
    }
    ui.label(RichText::new("Claim Custom Tracking Status History").strong());
    let cols = [("Date", 120.0), ("Description", 270.0), ("Log Note", 320.0), ("ErrorCode", 90.0), ("User", 90.0)];
    let mut g = Grid::new("", &cols);
    for r in ex.rows.iter().flatten() {
        g.add(cells(r.cells.clone()));
    }
    let r = egui::ScrollArea::vertical().id_salt("claim_track_hist").max_height(90.0).show(ui, |ui| widgets::grid(ui, "claim_track_rows", &g, None)).inner;
    let add = ui.add_enabled(!is_new, Button::new("Add")).on_hover_text("Add a custom tracking status").clicked();
    if add {
        match s.claim_track_open(vec![claim_num], "", None) {
            Ok(v) => ex.track = Some(TrackWin { v, ask_none: false, notice: None }),
            Err(e) => *error = Some(e.0),
        }
    }
    if let Some(i) = r.double_clicked {
        if let Some(t) = ex.rows.as_ref().and_then(|l| l.get(i)).map(|r| r.tracking.clone()) {
            match s.require_for_date(cd_model::EnumPermType::ClaimHistoryEdit, t.date_time_entry.date()) {
                Ok(()) => match s.claim_track_open(vec![claim_num], "", Some(t)) {
                    Ok(v) => {
                        ex.track = Some(TrackWin { v, ask_none: false, notice: None });
                        ex.editing = true;
                    }
                    Err(e) => *error = Some(e.0),
                },
                Err(e) => *error = Some(e.0),
            }
        }
    }
    if let Some(w) = &mut ex.track {
        if let Some(done) = show_track(ui.ctx(), s, w) {
            if let Some(saved) = done {
                // The claim window's claim carries the new custom tracking, as 24.3's shared claim object does.
                if let Some(d) = w.v.statuses.get(w.v.status.unwrap_or(0)) {
                    if !saved.is_empty() {
                        set = Some(d.0);
                    }
                }
                ex.rows = None;
            }
            ex.track = None;
            ex.editing = false;
        }
    }
    set
}
