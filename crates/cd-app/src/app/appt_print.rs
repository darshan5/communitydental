//! The Appointments toolbar's Print: FormApptPrintSetup (times, font size, columns per page, orientation, color),
//! then the day's printout (ControlApptPanel.PrintPage) on the Appointments printer, or a preview. The routing slip
//! buttons print the day's (or the view's) slips.
use super::shell::Main;
use super::Outcome;
use cd_core::appt_print::{self, PrintSetup};
use cd_core::Session;
use eframe::egui::{self, ComboBox, RichText};

pub(super) struct PrintWin {
    pub setup: PrintSetup,
    /// "Save the changes that were made?" before Preview (true) or OK (false).
    pub ask_save: Option<bool>,
    pub notice: Option<String>,
}

enum Act {
    Save,
    Go(bool),
    Answer(bool, bool),
    AllForDay,
    CurrentView,
    Close,
}

impl Main {
    /// toolBarPrint_Click: at least one operatory showing, then the setup window.
    pub(super) fn appt_print_open(&mut self) -> Outcome<()> {
        // No operatories, or (in week view) no days showing.
        let no_days = self.schedule.week && self.schedule.week_data.as_ref().is_none_or(|w| w.days.is_empty());
        if no_days || self.schedule.day.as_ref().is_none_or(|d| d.columns.is_empty()) {
            return Err("There must be at least one operatory showing in order to Print Appointments.".into());
        }
        let setup = self.session.appt_print_setup_open().map_err(|e| e.0)?;
        self.schedule.print = Some(PrintWin { setup, ask_save: None, notice: None });
        Ok(())
    }

    pub(super) fn show_appt_print(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let weekly = self.schedule.week;
        let Some(w) = &mut self.schedule.print else { return Ok(()) };
        let mut act = None;
        let mut open = true;
        egui::Window::new("Print Setup").id(egui::Id::unique("appt_print_setup")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("appt_print_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                for (label, v, id) in [("Start Time", &mut w.setup.start, "ap_start"), ("Stop Time", &mut w.setup.stop, "ap_stop")] {
                    ui.label(label);
                    ComboBox::from_id_salt(id).selected_text(appt_print::hour_item(*v)).show_ui(ui, |ui| {
                        for i in 0..=24u32 {
                            ui.selectable_value(v, i, appt_print::hour_item(i));
                        }
                    });
                    ui.end_row();
                }
                ui.label("Columns Per Page");
                ui.add(egui::TextEdit::singleline(&mut w.setup.cols).desired_width(50.0));
                ui.end_row();
                ui.label("Font Size");
                ui.add(egui::TextEdit::singleline(&mut w.setup.font_size).desired_width(50.0));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.radio_value(&mut w.setup.landscape, false, "Portrait");
                ui.radio_value(&mut w.setup.landscape, true, "Landscape");
            });
            ui.horizontal(|ui| {
                ui.radio_value(&mut w.setup.color, appt_print::FULL_COLOR, "Full Color");
                ui.radio_value(&mut w.setup.color, appt_print::LESS_COLOR, "Less Color");
                ui.radio_value(&mut w.setup.color, appt_print::GRAYSCALE, "Grayscale");
            });
            // groupBoxPrintRouting: disabled in week view.
            ui.add_enabled_ui(!weekly, |ui| ui.group(|ui| {
                ui.label("Print Routing Slips");
                ui.horizontal(|ui| {
                    if ui.button("All for Day").clicked() {
                        act = Some(Act::AllForDay);
                    }
                    if ui.button("Current View").clicked() {
                        act = Some(Act::CurrentView);
                    }
                });
            }));
            if let Some(n) = &w.notice {
                ui.label(RichText::new(n).color(super::RED));
            }
            if let Some(preview) = w.ask_save {
                ui.separator();
                ui.label("Save the changes that were made?");
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        act = Some(Act::Answer(preview, true));
                    }
                    if ui.button("No").clicked() {
                        act = Some(Act::Answer(preview, false));
                    }
                });
                return;
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    act = Some(Act::Save);
                }
                if ui.button("Preview").clicked() {
                    act = Some(Act::Go(true));
                }
                if ui.button("OK").clicked() {
                    act = Some(Act::Go(false));
                }
                if ui.button("Cancel").clicked() {
                    act = Some(Act::Close);
                }
            });
        });
        if !open {
            act = Some(Act::Close);
        }
        let Some(act) = act else { return Ok(()) };
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let w = self.schedule.print.as_mut().unwrap();
        match act {
            Act::Close => self.schedule.print = None,
            Act::Save => {
                // butSave_Click: SaveChanges with its message.
                w.notice = Some(match self.session.appt_print_setup_save(&w.setup) {
                    Ok(()) => "Settings saved.".into(),
                    Err(e) => e.0,
                });
            }
            Act::Go(preview) => {
                // PrintViewSetup: the checks, then the question when anything differs from what's saved.
                if let Err(e) = w.setup.check() {
                    w.notice = Some(e.0);
                    return Ok(());
                }
                if self.session.appt_print_setup_changed(&w.setup).map_err(|e| e.0)? {
                    w.ask_save = Some(preview);
                    return Ok(());
                }
                return self.appt_print_run(preview);
            }
            Act::Answer(preview, yes) => {
                w.ask_save = None;
                if yes {
                    self.session.appt_print_setup_save(&w.setup).map_err(|e| e.0)?;
                }
                return self.appt_print_run(preview);
            }
            Act::AllForDay => {
                let date = self.schedule.date;
                let s = &mut self.session;
                let apts = s.routing_apts(date, &[], &[]).map_err(|e| e.0)?;
                routing_log(s)?;
                let def = s.routing_slip_menu_def().map_err(|e| e.0)?;
                super::sheets_fill::print_routing_slips(s, &apts, def)?;
            }
            Act::CurrentView => {
                // The view's appointments, in time order.
                let mut blocks: Vec<(chrono::NaiveDateTime, i64)> = self.schedule.day.as_ref().map(|d| d.blocks.iter().map(|b| (b.start, b.apt_num)).collect()).unwrap_or_default();
                blocks.sort_by_key(|x| x.0);
                let apts: Vec<i64> = blocks.into_iter().map(|x| x.1).collect();
                let s = &mut self.session;
                routing_log(s)?;
                let def = s.routing_slip_menu_def().map_err(|e| e.0)?;
                super::sheets_fill::print_routing_slips(s, &apts, def)?;
            }
        }
        Ok(())
    }

    /// The printout itself: the Appointments printer and its log entry, or a preview opened as a PDF.
    fn appt_print_run(&mut self, preview: bool) -> Outcome<()> {
        let Some(w) = self.schedule.print.take() else { return Ok(()) };
        let Some(day) = self.schedule.day.clone() else { return Ok(()) };
        let o = w.setup.opts();
        let doc = match self.schedule.week_data.as_ref().filter(|_| self.schedule.week) {
            Some(week) => appt_print::layout_week(week, &o),
            None => appt_print::layout(&day, &o),
        };
        let title = Session::appt_print_title(day.date);
        if preview {
            let bytes = cd_core::sheets_print::pdf::write(&doc, "Appointments");
            let dir = std::env::temp_dir().join("communitydental");
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("appointments_{}.pdf", day.date.format("%Y%m%d")));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            return super::printing::open_file(&path.to_string_lossy());
        }
        super::printing::check()?;
        let s = &mut self.session;
        let target = s.print_target(appt_print::PRINT_SITUATION, &super::printing::installed()).map_err(|e| e.0)?;
        let paper = super::printing::Paper { size: None, landscape: o.landscape };
        let text = title.clone();
        let mut log = || s.print_log(0, &text).map_err(|e| e.0);
        super::printing::print(&doc, &title, 1, &target, paper, &mut log)?;
        Ok(())
    }
}

/// FormRpRouting's "Routing Slips report run." entry (written when the auto-run window closes).
fn routing_log(s: &mut Session) -> Outcome<()> {
    let user = s.user.clone();
    cd_core::security_log::write(&mut s.db, &user, cd_model::EnumPermType::Reports, 0, "Routing Slips report run.", 0).map_err(|e| e.to_string())
}
