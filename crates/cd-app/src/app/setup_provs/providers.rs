//! Lists > Providers: the list (show hidden, show deleted, patient counts, search, Add, Up, Down, Alphabetize, the
//! duplicate-abbreviation question on close) and the provider window with its identifiers.
use super::super::shell::Main;
use super::super::widgets;
use super::super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_provs::{ProvAnswers, ProvAsk, ProvEdit, ProvList, ProvSave};
use cd_model::ProviderIdent;
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

const ID_TYPES: [&str; 6] = ["BlueCross", "BlueShield", "SiteNumber", "CommercialNumber", "MedicaidNumber", "None"];

#[derive(Clone, PartialEq)]
enum Ask {
    Alphabetize,
    Close(String),
    Save(ProvAsk),
    DeleteIdent(i64),
}

#[derive(Default)]
pub(in super::super) struct ProvState {
    pub(in super::super) list: Option<ProvList>,
    pub(in super::super) selected: Option<i64>,
    pub(in super::super) edit: Option<ProvEdit>,
    answers: ProvAnswers,
    ident: Option<ProviderIdent>,
    ident_sel: Option<i64>,
    ask: Option<Ask>,
    notice: Option<String>,
}

impl Main {
    pub(in super::super) fn open_providers(&mut self) {
        match self.session.providers_open() {
            Ok(v) => self.setup_provs.providers.list = Some(v),
            Err(e) => self.info = Some(e.0),
        }
    }

    pub(in super::super) fn providers_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.setup_provs.providers;
        let s = &mut self.session;
        let Some(v) = &mut st.list else { return Ok(()) };
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("pv_notice")).show(ctx, |ui| {
                ui.set_max_width(480.0);
                egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                    ui.label(m.replace("\r\n", "\n"));
                });
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if let Some(a) = st.ask.clone() {
            let (text, yes, no) = match &a {
                Ask::Alphabetize => ("Alphabetize all providers (by Abbrev) and move hidden providers to the bottom, followed by all non-person providers? This cannot be undone.".to_string(), "OK", "Cancel"),
                Ask::Close(d) => (format!("Warning.  The following abbreviations are duplicates.  Continue anyway?\n{d}"), "OK", "Cancel"),
                Ask::DeleteIdent(_) => ("Delete the selected Provider Identifier?".to_string(), "OK", "Cancel"),
                Ask::Save(ProvAsk::HideInsBilling) => ("You are about to hide the default ins billing provider. Continue?".to_string(), "Yes", "No"),
                Ask::Save(ProvAsk::DuplicateAbbr) => ("This abbreviation is already in use by another provider.  Continue anyway?".to_string(), "OK", "Cancel"),
                Ask::Save(ProvAsk::Erx) => ("By clicking Yes, you acknowledge and approve Electronic Rx (eRx) fees for this provider. See the website for more details. ERx only works for the United States and its territories. Do you want to continue?".to_string(), "Yes", "No"),
                Ask::Save(ProvAsk::FutureSchedule) => ("If there are any future hours on this provider's schedule, they will be removed.  This does not affect scheduled appointments or any other appointments in any way.".to_string(), "OK", "Cancel"),
            };
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("pv_ask")).show(ctx, |ui| {
                ui.set_max_width(480.0);
                ui.label(text);
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
            let Some(ok) = answer else { return Ok(()) };
            st.ask = None;
            if !ok {
                st.answers = ProvAnswers::default();
                return Ok(());
            }
            match a {
                Ask::Alphabetize => {
                    if let Err(e) = s.providers_alphabetize(v) {
                        st.notice = Some(e.0);
                    }
                }
                Ask::Close(_) => {
                    let _ = s.providers_close(v);
                    st.list = None;
                }
                Ask::DeleteIdent(n) => {
                    if let Some(e) = &mut st.edit {
                        if let Err(err) = s.prov_ident_delete(e, n) {
                            st.notice = Some(err.0);
                        }
                    }
                }
                Ask::Save(q) => {
                    match q {
                        ProvAsk::HideInsBilling => st.answers.hide_ins_billing = true,
                        ProvAsk::DuplicateAbbr => st.answers.duplicate_abbr = true,
                        ProvAsk::Erx => st.answers.erx = true,
                        ProvAsk::FutureSchedule => st.answers.future_schedule = true,
                    }
                    save(s, st);
                }
            }
            return Ok(());
        }
        if let Some(id) = &mut st.ident {
            let mut act: Option<bool> = None;
            egui::Modal::new(egui::Id::unique("pv_ident")).show(ctx, |ui| {
                ui.label(RichText::new("Provider Identifier").strong());
                egui::Grid::new("pv_ident_f").num_columns(2).show(ui, |ui| {
                    ui.label("Payor ID");
                    ui.add(TextEdit::singleline(&mut id.payor_id).desired_width(160.0));
                    ui.end_row();
                    ui.label("Type");
                    ComboBox::from_id_salt("pv_ident_t").selected_text(ID_TYPES.get(id.supp_id_type.0 as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
                        for (i, n) in ID_TYPES.iter().enumerate() {
                            ui.selectable_value(&mut id.supp_id_type.0, i as i64, *n);
                        }
                    });
                    ui.end_row();
                    ui.label("ID Number");
                    ui.add(TextEdit::singleline(&mut id.id_number).desired_width(160.0));
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        act = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        act = Some(false);
                    }
                });
            });
            if let Some(save) = act {
                let mut id = st.ident.take().unwrap();
                if save {
                    if let Some(e) = &mut st.edit {
                        if let Err(err) = s.prov_ident_save(e, &mut id) {
                            st.notice = Some(err.0);
                        }
                    }
                }
            }
            return Ok(());
        }
        if let Some(e) = &mut st.edit {
            let mut open = true;
            let (mut save_click, mut cancel, mut add_ident, mut del_ident) = (false, false, false, false);
            let mut dbl_ident: Option<usize> = None;
            let deleted = e.p.prov_status == cd_model::ProviderStatus::Deleted;
            egui::Window::new("Edit Provider").id(egui::Id::unique("pv_edit")).max_size([900.0, 680.0]).open(&mut open).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(600.0).show(ui, |ui| {
                    ui.add_enabled_ui(!deleted, |ui| {
                        ui.horizontal_top(|ui| {
                            egui::Grid::new("pv_f1").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                                let row = |ui: &mut egui::Ui, label: &str, t: &mut String| {
                                    ui.label(label);
                                    ui.add(TextEdit::singleline(t).desired_width(180.0));
                                    ui.end_row();
                                };
                                if e.p.prov_num != 0 {
                                    ui.label("Provider ID");
                                    ui.label(e.p.prov_num.to_string());
                                    ui.end_row();
                                }
                                row(ui, "Abbreviation", &mut e.p.abbr);
                                ui.label("Last Name");
                                ui.add_enabled(!e.names_locked, TextEdit::singleline(&mut e.p.l_name).desired_width(180.0));
                                ui.end_row();
                                ui.label("First Name");
                                ui.add_enabled(!e.names_locked, TextEdit::singleline(&mut e.p.f_name).desired_width(180.0));
                                ui.end_row();
                                row(ui, "MI", &mut e.p.mi);
                                row(ui, "Suffix", &mut e.p.suffix);
                                row(ui, "Preferred Name", &mut e.p.preferred_name);
                                row(ui, "SSN or TIN", &mut e.p.ssn);
                                ui.label("");
                                ui.horizontal(|ui| {
                                    ui.radio_value(&mut e.p.using_tin, false, "SSN");
                                    ui.radio_value(&mut e.p.using_tin, true, "TIN");
                                });
                                ui.end_row();
                                row(ui, "State License", &mut e.clinic0.state_license);
                                row(ui, "State Where Licensed", &mut e.clinic0.state_where_licensed);
                                row(ui, "DEA Num", &mut e.clinic0.dea_num);
                                row(ui, "State Rx ID", &mut e.clinic0.state_rx_id);
                                row(ui, "Medicaid ID", &mut e.p.medicaid_id);
                                row(ui, "National Provider ID", &mut e.p.national_prov_id);
                                row(ui, "Custom ID", &mut e.p.custom_id);
                                row(ui, "Taxonomy Override", &mut e.p.taxonomy_code_override);
                                row(ui, "Term Date", &mut e.term);
                                row(ui, "Birthdate", &mut e.birthdate);
                                row(ui, "Hourly Prod Goal", &mut e.prod_goal);
                                row(ui, "Web Sched Description", &mut e.p.web_sched_descript);
                            });
                            ui.vertical(|ui| {
                                ui.checkbox(&mut e.p.is_hidden, "Hidden");
                                ui.checkbox(&mut e.p.is_hidden_report, "Hidden On Reports");
                                ui.checkbox(&mut e.p.is_secondary, "Secondary Provider (Hygienist)");
                                ui.checkbox(&mut e.p.sig_on_file, "Signature on File");
                                ui.checkbox(&mut e.p.is_not_person, "Not a Person");
                                ui.checkbox(&mut e.using_erx, "Use Electronic Rx");
                                ui.horizontal(|ui| {
                                    ui.label("Appt Color");
                                    ui.checkbox(&mut e.transparent, "None");
                                    if !e.transparent {
                                        let mut c = argb(e.p.prov_color);
                                        if ui.color_edit_button_srgba(&mut c).changed() {
                                            e.p.prov_color = to_argb(c);
                                        }
                                    }
                                    ui.label("Outline");
                                    let mut c = argb(e.p.outline_color);
                                    if ui.color_edit_button_srgba(&mut c).changed() {
                                        e.p.outline_color = to_argb(c);
                                    }
                                });
                                ui.label("Fee Schedule");
                                ComboBox::from_id_salt("pv_fee").width(220.0).selected_text(e.fee_scheds.get(e.fee_index).map(|f| f.description.clone()).unwrap_or_default()).show_ui(ui, |ui| {
                                    for (i, f) in e.fee_scheds.iter().enumerate() {
                                        ui.selectable_value(&mut e.fee_index, i, &f.description);
                                    }
                                });
                                ui.label("Specialty");
                                ComboBox::from_id_salt("pv_spec").width(220.0).selected_text(e.specialties.get(e.specialty_index).map(|d| d.item_name.clone()).unwrap_or_default()).show_ui(ui, |ui| {
                                    for (i, d) in e.specialties.iter().enumerate() {
                                        ui.selectable_value(&mut e.specialty_index, i, &d.item_name);
                                    }
                                });
                                ui.label("E-claim Billing Prov Override");
                                let name = e.billing_provs.iter().find(|p| p.0 == e.p.prov_num_billing_override).map(|p| p.1.clone()).unwrap_or_default();
                                ComboBox::from_id_salt("pv_over").width(220.0).selected_text(name).show_ui(ui, |ui| {
                                    for (n, d) in &e.billing_provs {
                                        ui.selectable_value(&mut e.p.prov_num_billing_override, *n, d);
                                    }
                                });
                                ui.label("Anesthesia Provider");
                                ui.horizontal(|ui| {
                                    ui.radio_value(&mut e.p.anesth_prov_type, 0, "None");
                                    ui.radio_value(&mut e.p.anesth_prov_type, 1, "Anesth Surgeon");
                                    ui.radio_value(&mut e.p.anesth_prov_type, 2, "Asst/Circulator");
                                });
                                ui.label("Scheduling Note");
                                ui.add(TextEdit::singleline(&mut e.p.sched_note).desired_width(220.0));
                                ui.add_space(6.0);
                                ui.label(RichText::new("Supplemental Provider Identifiers").strong());
                                let mut g = Grid::new("", &[("Payor ID", 90.0), ("Type", 110.0), ("ID Number", 100.0)]);
                                for i in &e.idents {
                                    g.add(cells([i.payor_id.clone(), ID_TYPES.get(i.supp_id_type.0 as usize).copied().unwrap_or("").to_string(), i.id_number.clone()]));
                                }
                                let (rect, _) = ui.allocate_exact_size(vec2(320.0, 120.0), egui::Sense::hover());
                                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                                let sel = st.ident_sel;
                                let r = widgets::grid_with(&mut child, "pv_idents", &g, |i| e.idents.get(i).map(|x| x.provider_ident_num) == sel);
                                if let Some(i) = r.clicked {
                                    st.ident_sel = e.idents.get(i).map(|x| x.provider_ident_num);
                                }
                                dbl_ident = r.double_clicked;
                                ui.horizontal(|ui| {
                                    add_ident = ui.button("Add").clicked();
                                    del_ident = ui.button("Delete").clicked();
                                });
                                ui.add_enabled(false, Button::new("Web Sched Picture")).on_disabled_hover_text("Provider pictures for Web Sched are not built yet in this program.");
                            });
                        });
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        save_click = ui.add_enabled(!deleted, Button::new(RichText::new("Save").strong()).min_size(vec2(90.0, 26.0))).clicked();
                    });
                });
            });
            if add_ident {
                st.ident = Some(ProviderIdent { prov_num: e.p.prov_num, ..Default::default() });
            }
            if let Some(i) = dbl_ident {
                st.ident = e.idents.get(i).cloned();
            }
            if del_ident {
                match st.ident_sel {
                    None => st.notice = Some("Please select an item first.".into()),
                    Some(n) => st.ask = Some(Ask::DeleteIdent(n)),
                }
            }
            if save_click {
                st.answers = ProvAnswers::default();
                save(s, st);
                return Ok(());
            }
            if !open || cancel {
                let e = st.edit.take().unwrap();
                let _ = s.prov_edit_cancel(&e);
            }
            return Ok(());
        }
        let rows = v.grid();
        let mut open = true;
        let (mut add, mut up, mut down, mut alpha, mut close) = (false, false, false, false, false);
        let mut dbl: Option<i64> = None;
        let mut refill = false;
        egui::Window::new("Providers").id(egui::Id::unique("pv_list")).default_size([760.0, 520.0]).max_size([1000.0, 680.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Search");
                ui.add(TextEdit::singleline(&mut v.search).desired_width(140.0));
                ui.checkbox(&mut v.show_hidden, "Show Hidden");
                if ui.checkbox(&mut v.show_deleted, "Show Deleted").changed() {
                    if v.show_deleted {
                        v.show_hidden = true;
                    }
                    refill = v.show_deleted;
                }
                refill |= ui.checkbox(&mut v.show_counts, "Show Patient Counts").changed() && v.show_counts;
            });
            let mut cols: Vec<(&str, f32)> = vec![("Abbrev", 90.0), ("Last Name", 90.0), ("First Name", 90.0), ("User Name", 90.0), ("Hidden", 50.0), ("HideOnReports", 100.0)];
            if v.show_counts {
                cols.push(("PriPats", 50.0));
                cols.push(("SecPats", 50.0));
            }
            let mut g = Grid::new("", &cols);
            for (_, c, red) in &rows {
                let r = g.add(cells(c.clone()));
                if *red {
                    r.text_color = Some(cd_core::grid::colors::RED);
                }
            }
            ui.horizontal_top(|ui| {
                let h = (ui.available_height() - 10.0).min(560.0);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 150.0, h), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel = st.selected;
                let r = widgets::grid_with(&mut child, "pv_rows", &g, |i| rows.get(i).map(|x| x.0) == sel);
                if let Some(i) = r.double_clicked {
                    dbl = rows.get(i).map(|x| x.0);
                } else if let Some(i) = r.clicked {
                    st.selected = rows.get(i).map(|x| x.0);
                }
                ui.vertical(|ui| {
                    add = ui.add(Button::new("Add").min_size(vec2(130.0, 26.0))).clicked();
                    up = ui.add(Button::new("Up").min_size(vec2(130.0, 26.0))).clicked();
                    down = ui.add(Button::new("Down").min_size(vec2(130.0, 26.0))).clicked();
                    alpha = ui.add(Button::new("Alphabetize").min_size(vec2(130.0, 26.0))).clicked();
                    ui.add_space(8.0);
                    let why = "Moving patients between providers and creating users for providers are not built yet in this program.";
                    ui.add_enabled(false, Button::new("Move Patients").min_size(vec2(130.0, 26.0))).on_disabled_hover_text(why);
                    ui.add_enabled(false, Button::new("Create Users").min_size(vec2(130.0, 26.0))).on_disabled_hover_text(why);
                    ui.add_space(8.0);
                    close = ui.add(Button::new("Close").min_size(vec2(130.0, 26.0))).clicked();
                });
            });
        });
        if refill {
            if let Err(e) = s.providers_refresh(v) {
                st.notice = Some(e.0);
            }
        }
        let shown: Vec<i64> = rows.iter().map(|r| r.0).collect();
        if up || down {
            match st.selected.and_then(|n| shown.iter().position(|x| *x == n)) {
                None => st.notice = Some("Please select exactly one provider first.".into()),
                Some(i) => {
                    if let Err(e) = s.providers_move(v, &shown, i, up) {
                        st.notice = Some(e.0);
                    }
                }
            }
        }
        if alpha {
            st.ask = Some(Ask::Alphabetize);
        }
        if add || dbl.is_some() {
            let after = if add { st.selected } else { None };
            match s.prov_edit_open(v, dbl, after, &shown) {
                Ok(e) => st.edit = Some(e),
                Err(e) => st.notice = Some(e.0),
            }
        }
        if !open || close {
            match s.providers_duplicates() {
                Ok(d) if !d.is_empty() => st.ask = Some(Ask::Close(d)),
                _ => {
                    let _ = s.providers_close(v);
                    st.list = None;
                }
            }
        }
        Ok(())
    }
}

/// Save with the answers given so far: a question, a message, or done.
fn save(s: &mut cd_core::Session, st: &mut ProvState) {
    let (Some(v), Some(e)) = (&mut st.list, &mut st.edit) else { return };
    match s.prov_edit_save(v, e, &st.answers) {
        Ok(ProvSave::Ask(q)) => st.ask = Some(Ask::Save(q)),
        Ok(ProvSave::Done(claims)) => {
            st.edit = None;
            st.answers = ProvAnswers::default();
            if !claims.is_empty() {
                st.notice = Some(format!("Outstanding Claims for the Provider Whose Term Has Expired\r\n\r\n{claims}"));
            }
        }
        Err(err) => st.notice = Some(err.0),
    }
}

fn argb(c: i32) -> egui::Color32 {
    let u = c as u32;
    egui::Color32::from_rgb((u >> 16) as u8, (u >> 8) as u8, u as u8)
}

fn to_argb(c: egui::Color32) -> i32 {
    (0xFF00_0000u32 | (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32) as i32
}
