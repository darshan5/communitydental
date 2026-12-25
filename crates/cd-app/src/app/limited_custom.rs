//! The Limited (Custom) picker window (FormLimitedStatementSelect): the account rows with the show, transaction type
//! and date filters, selecting a row selecting what goes with it, All / None / Today, and OK.
use cd_core::statements::limited_custom::LimitedPick;
use cd_core::statements::options::StmtOptions;
use cd_core::Session;
use cd_model::EnumLimitedCustomFamily;
use eframe::egui::{self, vec2, Button, Color32, Context, RichText};

pub struct PickWindow {
    pub pick: LimitedPick,
    pub(super) visible: Vec<usize>,
    /// Selected positions in `visible`.
    pub selected: Vec<usize>,
    from: String,
    to: String,
    pub message: Option<String>,
}

pub enum Closed {
    Open,
    Cancel,
    Ok(Box<StmtOptions>),
}

fn show_name(e: EnumLimitedCustomFamily) -> &'static str {
    match e.0 {
        1 => "Patient",
        2 => "Family",
        3 => "SuperFamily",
        _ => "",
    }
}

impl PickWindow {
    pub fn new(mut pick: LimitedPick) -> Self {
        let visible = pick.visible();
        let selected = pick.fill_selection(&visible);
        let from = cd_core::format::short_date_raw(pick.from);
        let to = cd_core::format::short_date_raw(pick.to);
        PickWindow { pick, visible, selected, from, to, message: None }
    }

    /// FillGrid after a filter changes: the lookup's rows selected again, with what goes with them.
    fn refill(&mut self) {
        self.visible = self.pick.visible();
        self.selected = self.pick.fill_selection(&self.visible);
    }

    pub fn show(&mut self, ctx: &Context, session: &mut Session) -> Closed {
        let mut result = Closed::Open;
        let mut open = true;
        let (mut ok, mut cancel, mut all, mut none, mut today) = (false, false, false, false, false);
        let mut refill = false;
        let mut clicked: Option<(usize, bool)> = None;
        egui::Window::new("Limited Statement Select")
            .id(egui::Id::unique("limited_custom_pick"))
            .default_size([960.0, 560.0])
            .max_height(ctx.content_rect().height() - 40.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label("Show");
                        for s in self.pick.shows.clone() {
                            if ui.radio(self.pick.show == s, show_name(s)).clicked() && self.pick.show != s {
                                self.pick.show = s;
                                refill = true;
                            }
                        }
                    });
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        ui.label("Transaction types");
                        for (i, name) in ["Adjustment", "Claim Payment", "Payment", "Procedure"].iter().enumerate() {
                            if ui.checkbox(&mut self.pick.types[i], *name).changed() {
                                refill = true;
                            }
                        }
                    });
                    ui.add_space(16.0);
                    egui::Grid::new("lcs_dates").num_columns(2).show(ui, |ui| {
                        ui.label("From");
                        if ui.add(egui::TextEdit::singleline(&mut self.from).desired_width(90.0)).lost_focus() {
                            if let Some(d) = cd_core::format::parse_short_date(&self.from) {
                                self.pick.from = d;
                                refill = true;
                            }
                            self.from = cd_core::format::short_date_raw(self.pick.from);
                        }
                        ui.end_row();
                        ui.label("To");
                        if ui.add(egui::TextEdit::singleline(&mut self.to).desired_width(90.0)).lost_focus() {
                            if let Some(d) = cd_core::format::parse_short_date(&self.to) {
                                self.pick.to = d;
                                refill = true;
                            }
                            self.to = cd_core::format::short_date_raw(self.pick.to);
                        }
                        ui.end_row();
                    });
                });
                ui.separator();
                let row_h = 18.0;
                egui::ScrollArea::both().max_height(ui.available_height() - 50.0).auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("lcs_grid").striped(true).spacing(vec2(6.0, 2.0)).show(ui, |ui| {
                        for (_, heading, w) in &self.pick.columns {
                            ui.add_sized([*w as f32, row_h], egui::Label::new(RichText::new(heading).strong()));
                        }
                        ui.end_row();
                        for (j, &i) in self.visible.iter().enumerate() {
                            let sel = self.selected.contains(&j);
                            let c = self.pick.rows[i].color as u32;
                            let color = Color32::from_rgb(((c >> 16) & 255) as u8, ((c >> 8) & 255) as u8, (c & 255) as u8);
                            for (k, text) in self.pick.cells(i).into_iter().enumerate() {
                                let w = self.pick.columns[k].2 as f32;
                                let t = RichText::new(text.replace("\r\n", " ")).color(if sel { Color32::WHITE } else { color });
                                let r = ui.add_sized([w, row_h], egui::Button::selectable(sel, t));
                                if r.clicked() {
                                    clicked = Some((j, ui.input(|i| i.modifiers.command || i.modifiers.shift)));
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    all = ui.button("All").clicked();
                    none = ui.button("None").clicked();
                    today = ui.button("Today").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        ok = ui.add(Button::new("OK").min_size(vec2(80.0, 26.0))).clicked();
                    });
                });
            });
        if refill {
            self.refill();
        }
        if let Some((j, add)) = clicked {
            // gridMain_MouseUp: the grid's selection (Ctrl or Shift adds), then SelectAssociatedTrans.
            let mut sel = if add { self.selected.clone() } else { vec![] };
            if add && sel.contains(&j) {
                sel.retain(|x| *x != j);
            } else {
                sel.push(j);
            }
            self.selected = self.pick.select_associated(&self.visible, sel);
        }
        if all {
            self.selected = self.pick.select_all(&self.visible);
        }
        if none {
            self.selected = self.pick.select_none();
        }
        if today {
            let (s, m) = self.pick.select_today(&self.visible, session.today());
            self.selected = s;
            if let Some(m) = m {
                self.message = Some(m.into());
            }
        }
        if ok {
            match session.statement_limited_custom_ok(&self.pick, &self.visible, &self.selected) {
                Ok(o) => result = Closed::Ok(Box::new(o)),
                Err(e) => self.message = Some(e.0),
            }
        }
        if cancel || !open {
            result = Closed::Cancel;
        }
        result
    }
}
