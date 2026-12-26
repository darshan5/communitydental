//! The Edit Adjustment window (FormAdjust in 24.3, 731 by 504) and the procedure picker its Attach button opens
//! (FormProcSelect).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::account_entries::CreditCalc;
use cd_core::adjust::{AdjInput, AdjProcInfo, AdjQuestion, AdjSave, AdjustView, ProcPicker};
use cd_core::format::short_date;
use cd_core::Session;
use eframe::egui::{self, vec2, Button, Color32, ComboBox, RichText, TextEdit};

pub(super) struct AdjustForm {
    pub view: AdjustView,
    pub input: AdjInput,
    pub info: AdjProcInfo,
    /// The amount the breakdown was last figured for (it refreshes as the amount box is left, as 24.3's Validating).
    info_for: (String, Option<usize>, Option<usize>, i64),
    pub proc_date_locked: bool,
    pub prov_locked: bool,
    pub picker: Option<PickerForm>,
    pub question: Option<AdjQuestion>,
    pub answered: Vec<AdjQuestion>,
    pub error: Option<String>,
}

pub(super) struct PickerForm {
    pub data: ProcPicker,
    pub selected: Option<usize>,
}

#[allow(dead_code)]
pub(super) enum AdjClosed {
    Saved,
    Deleted,
    Cancelled,
}

impl AdjustForm {
    pub fn open(s: &mut Session, adj: cd_model::Adjustment, is_new: bool, name_pat: i64) -> cd_core::Result<AdjustForm> {
        let view = s.adjust_open(adj, is_new, name_pat)?;
        let input = AdjInput {
            adj_date: view.adj_date.clone(),
            proc_date: view.proc_date.clone(),
            amount: view.amount.clone(),
            sel_pos: view.sel_pos,
            sel_neg: view.sel_neg,
            prov_num: view.adj.prov_num,
            clinic_num: view.adj.clinic_num,
            note: view.adj.adj_note.replace("\r\n", "\n"),
            proc_num: view.adj.proc_num,
        };
        let mut f = AdjustForm {
            proc_date_locked: view.adj.proc_num != 0,
            prov_locked: view.prov_locked,
            info: AdjProcInfo::default(),
            info_for: (String::new(), None, None, -1),
            picker: None,
            question: None,
            answered: vec![],
            error: view.load_message.clone(),
            input,
            view,
        };
        f.refresh_info(s)?;
        Ok(f)
    }

    /// FillProcedure.
    fn refresh_info(&mut self, s: &mut Session) -> cd_core::Result<()> {
        let key = (self.input.amount.clone(), self.input.sel_pos, self.input.sel_neg, self.input.proc_num);
        if key == self.info_for {
            return Ok(());
        }
        let cur = Session::signed_amount(&self.view, &self.input.amount, self.input.sel_pos, self.input.sel_neg);
        self.info = s.adjust_proc_info(self.input.proc_num, self.view.adj.adj_num, cur)?;
        if self.input.proc_num != 0 {
            self.input.proc_date = self.info.proc_date.clone();
        }
        self.info_for = key;
        Ok(())
    }

    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session) -> (Option<AdjClosed>, Result<(), String>) {
        if self.picker.is_some() {
            return (None, self.show_picker(ctx, s));
        }
        if let Some(q) = self.question {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("adj_question")).show(ctx, |ui| {
                ui.set_width(380.0);
                if q == AdjQuestion::NegativeRemaining {
                    ui.label(RichText::new("Overpaid Procedure Warning").strong());
                }
                ui.label(q.text());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(true);
                    }
                    if ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked() {
                        answer = Some(false);
                    }
                });
            });
            return match answer {
                None => (None, Ok(())),
                Some(false) => {
                    self.question = None;
                    self.answered.clear();
                    (None, Ok(()))
                }
                Some(true) => {
                    self.question = None;
                    self.answered.push(q);
                    self.save(s)
                }
            };
        }
        let mut save = false;
        let mut delete = false;
        let mut cancel = false;
        let mut attach = false;
        let mut detach = false;
        let mut refresh = false;
        let v = &self.view;
        let inp = &mut self.input;
        let editable = v.can_save;
        egui::Modal::new(egui::Id::unique("adjust")).show(ctx, |ui| {
            ui.set_width(731.0);
            ui.label(RichText::new("Edit Adjustment").strong().size(15.0));
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                // Dates, amount, provider, clinic and note.
                ui.vertical(|ui| {
                    ui.set_width(250.0);
                    egui::Grid::new("adj_fields").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        ui.label("Entry Date");
                        ui.add_enabled(false, TextEdit::singleline(&mut v.date_entry.clone()).desired_width(90.0));
                        ui.end_row();
                        ui.label("Adjustment Date");
                        ui.add_enabled(editable, TextEdit::singleline(&mut inp.adj_date).desired_width(90.0));
                        ui.end_row();
                        ui.label("(procedure date)");
                        ui.add_enabled(editable && !self.proc_date_locked, TextEdit::singleline(&mut inp.proc_date).desired_width(90.0));
                        ui.end_row();
                        ui.label("Amount");
                        let r = ui.add_enabled(editable, TextEdit::singleline(&mut inp.amount).desired_width(90.0));
                        if r.lost_focus() {
                            refresh = true;
                        }
                        ui.end_row();
                        ui.label("Provider");
                        let name = v.providers.iter().find(|p| p.prov_num == inp.prov_num).map_or(String::new(), |p| p.abbr.clone());
                        ui.add_enabled_ui(editable && !self.prov_locked, |ui| {
                            ComboBox::from_id_salt("adj_prov").width(130.0).selected_text(name).show_ui(ui, |ui| {
                                for p in &v.providers {
                                    ui.selectable_value(&mut inp.prov_num, p.prov_num, &p.abbr);
                                }
                            });
                        });
                        ui.end_row();
                        if let Some(clinics) = &v.clinics {
                            ui.label("Clinic");
                            let name = if inp.clinic_num == 0 { "None".to_string() } else { clinics.iter().find(|c| c.clinic_num == inp.clinic_num).map_or(String::new(), |c| c.abbr.clone()) };
                            ui.add_enabled_ui(editable && !self.prov_locked, |ui| {
                                ComboBox::from_id_salt("adj_clinic").width(130.0).selected_text(name).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut inp.clinic_num, 0, "None");
                                    for c in clinics {
                                        ui.selectable_value(&mut inp.clinic_num, c.clinic_num, &c.abbr);
                                    }
                                });
                            });
                            ui.end_row();
                        }
                    });
                    if self.prov_locked && v.can_edit_anyway {
                        ui.colored_label(Color32::from_rgb(0x8B, 0x1A, 0x1A), "This adjustment is attached to a procedure and should not be edited");
                        if ui.button("Edit Anyway").clicked() {
                            self.prov_locked = false;
                        }
                    }
                    ui.add_space(4.0);
                    let l = ui.label("Note");
                    super::spell::note_qp_enabled(ui, editable, &mut inp.note, super::note_box::NoteOpts::qp(4), |t| t.desired_rows(5).desired_width(240.0)).labelled_by(l.id);
                });
                // The types.
                ui.vertical(|ui| {
                    ui.set_width(200.0);
                    if let Some(dp) = &v.discount_plan {
                        ui.label(dp);
                    } else {
                        ui.label(RichText::new("Additions").strong());
                        egui::ScrollArea::vertical().id_salt("adj_pos").max_height(150.0).show(ui, |ui| {
                            for (i, d) in v.pos.iter().enumerate() {
                                if ui.add_enabled(editable, egui::Button::selectable(inp.sel_pos == Some(i), &d.item_name)).clicked() {
                                    inp.sel_pos = Some(i);
                                    inp.sel_neg = None;
                                    refresh = true;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new("Subtractions").strong());
                        egui::ScrollArea::vertical().id_salt("adj_neg").max_height(150.0).show(ui, |ui| {
                            for (i, d) in v.neg.iter().enumerate() {
                                if ui.add_enabled(editable, egui::Button::selectable(inp.sel_neg == Some(i), &d.item_name)).clicked() {
                                    inp.sel_neg = Some(i);
                                    inp.sel_pos = None;
                                    refresh = true;
                                }
                            }
                        });
                    }
                });
                // The procedure.
                ui.vertical(|ui| {
                    ui.group(|ui| {
                        ui.set_width(240.0);
                        ui.label(RichText::new("Procedure").strong());
                        ui.horizontal(|ui| {
                            attach = ui.add_enabled(editable && !v.procs_locked, Button::new("Attach").min_size(vec2(75.0, 24.0))).clicked();
                            detach = ui.add_enabled(editable && !v.procs_locked && inp.proc_num != 0, Button::new("Detach").min_size(vec2(75.0, 24.0))).clicked();
                        });
                        if v.procs_locked {
                            ui.colored_label(Color32::from_rgb(0xB2, 0x22, 0x22), "Procedures cannot be attached to adjustments unless all payments or payment plans for the adjustment are removed.");
                        }
                        let i = &self.info;
                        egui::Grid::new("adj_proc").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                            for (label, value) in [
                                ("Date", &i.proc_date),
                                ("Provider", &i.prov),
                                ("Tooth", &i.tooth),
                                ("Description", &i.descript),
                                ("Fee", &i.fee),
                                ("Write-offs", &i.writeoff),
                                ("Ins Paid", &i.ins_paid),
                                ("Ins Est", &i.ins_est),
                                ("Adjustments", &i.adj),
                                ("Patient Paid", &i.pat_paid),
                                ("This Adjustment", &i.adj_cur),
                            ] {
                                ui.label(label);
                                ui.label(value.as_str());
                                ui.end_row();
                            }
                            ui.label(RichText::new("Remaining").strong());
                            ui.label(RichText::new(&i.remaining).strong());
                            ui.end_row();
                        });
                    });
                });
            });
            if let Some(e) = &self.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                delete = ui.add_enabled(v.can_delete || v.is_new, Button::new("Delete").min_size(vec2(75.0, 24.0))).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    save = ui.add_enabled(editable, Button::new(RichText::new("Save").strong()).fill(widgets::ACCENT.gamma_multiply(0.25)).min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if refresh {
            if let Err(e) = self.refresh_info(s) {
                return (None, Err(e.to_string()));
            }
        }
        if attach {
            match s.proc_picker(self.view.adj.pat_num, None) {
                Ok(data) => self.picker = Some(PickerForm { data, selected: None }),
                Err(e) => self.error = Some(e.0),
            }
            return (None, Ok(()));
        }
        if detach {
            self.proc_date_locked = false;
            self.prov_locked = false;
            self.input.proc_num = 0;
            let _ = self.refresh_info(s);
            return (None, Ok(()));
        }
        if cancel {
            return (Some(AdjClosed::Cancelled), Ok(()));
        }
        if delete {
            if self.view.is_new {
                return (Some(AdjClosed::Cancelled), Ok(()));
            }
            return match s.adjust_delete(&self.view) {
                Ok(()) => (Some(AdjClosed::Deleted), Ok(())),
                Err(e) => {
                    self.error = Some(e.0);
                    (None, Ok(()))
                }
            };
        }
        if save {
            if let Err(e) = self.refresh_info(s) {
                return (None, Err(e.to_string()));
            }
            self.answered.clear();
            return self.save(s);
        }
        (None, Ok(()))
    }

    fn save(&mut self, s: &mut Session) -> (Option<AdjClosed>, Result<(), String>) {
        if let Err(e) = s.db.ensure_connected() {
            return (None, Err(e.to_string()));
        }
        match s.adjust_save(&self.view, &self.input, &self.answered) {
            Ok(AdjSave::Saved) => (Some(AdjClosed::Saved), Ok(())),
            Ok(AdjSave::Ask(q)) => {
                self.question = Some(q);
                (None, Ok(()))
            }
            Err(e) => {
                self.error = Some(e.0);
                (None, Ok(()))
            }
        }
    }

    /// FormProcSelect ("Select Procedure"), with its credit options.
    fn show_picker(&mut self, ctx: &egui::Context, s: &mut Session) -> Result<(), String> {
        let Some(p) = &mut self.picker else { return Ok(()) };
        let mut ok = false;
        let mut cancel = false;
        let mut calc = p.data.calc;
        let mut picked_twice = false;
        egui::Modal::new(egui::Id::unique("proc_select")).show(ctx, |ui| {
            ui.set_width(640.0);
            ui.label(RichText::new("Select Procedure").strong().size(15.0));
            ui.horizontal(|ui| {
                ui.label("Credit filter");
                ui.radio_value(&mut calc, CreditCalc::IncludeAll, "Include all credits");
                ui.radio_value(&mut calc, CreditCalc::AllocatedOnly, "Only allocated credits");
                ui.radio_value(&mut calc, CreditCalc::ExcludeAll, "Exclude all credits");
            });
            let mut g = cd_core::grid::Grid::new("Procedures", &p.data.columns.iter().map(|(n, w)| (n.as_str(), *w)).collect::<Vec<_>>());
            for r in &p.data.rows {
                g.add(cd_core::grid::cells(r.cells.clone()));
            }
            ui.allocate_ui(vec2(640.0, 360.0), |ui| {
                let r = widgets::grid(ui, "proc_select_grid", &g, p.selected);
                if let Some(i) = r.clicked {
                    p.selected = Some(i);
                }
                if let Some(i) = r.double_clicked {
                    p.selected = Some(i);
                    picked_twice = true;
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                    ok = ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
        if calc != p.data.calc {
            p.data = s.proc_picker(self.view.adj.pat_num, Some(calc)).map_err(|e| e.to_string())?;
            p.selected = None;
            return Ok(());
        }
        if cancel {
            self.picker = None;
            return Ok(());
        }
        if !(ok || picked_twice) {
            return Ok(());
        }
        let Some(i) = p.selected else {
            self.error = Some("Please select an item first.".into());
            return Ok(());
        };
        let proc = p.data.rows[i].proc.clone();
        self.picker = None;
        match s.adjust_attach_check(&proc) {
            Ok(link) => {
                if let Some((prov, clinic)) = link {
                    self.input.clinic_num = clinic;
                    self.input.prov_num = prov;
                    if self.view.rigorous == cd_core::adjust::RIGOROUS_ENFORCE_FULLY {
                        self.prov_locked = true;
                    }
                }
                self.input.proc_num = proc.proc_num;
                self.input.proc_date = short_date(proc.proc_date);
                self.proc_date_locked = true;
                self.refresh_info(s).map_err(|e| e.to_string())?;
            }
            Err(e) => self.error = Some(e.0),
        }
        Ok(())
    }
}

impl Main {
    /// The Account module's Adjustment button (AddAdjustmentToSelectedProcsHelper).
    pub(super) fn start_adjustment(&mut self, pat_num: i64, selected_procs: &[i64]) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let adj = self.session.new_adjustment(pat_num, selected_procs).map_err(|e| e.to_string())?;
        let name_pat = adj.pat_num;
        let form = AdjustForm::open(&mut self.session, adj, true, name_pat).map_err(|e| e.to_string())?;
        self.adjust = Some(Box::new(form));
        Ok(())
    }

    /// A double click on an adjustment in the ledger. 24.3 names the current patient in its entries.
    pub(super) fn edit_adjustment(&mut self, adj_num: i64, current_pat: i64) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let Some(adj) = self.session.db.select_one::<cd_model::Adjustment>(adj_num).map_err(|e| e.to_string())? else {
            self.account = None;
            return Err("The adjustment has been deleted.".into());
        };
        let form = AdjustForm::open(&mut self.session, adj, false, current_pat).map_err(|e| e.to_string())?;
        self.adjust = Some(Box::new(form));
        Ok(())
    }

    pub(super) fn show_adjust(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(form) = &mut self.adjust else { return Ok(()) };
        let (closed, result) = form.show(ctx, &mut self.session);
        if closed.is_some() {
            self.adjust = None;
            // The module refreshes either way (ModuleSelected).
            self.account = None;
            if let Some(flow) = &mut self.break_flow {
                flow.adjust_done = true;
            }
        }
        result
    }
}
