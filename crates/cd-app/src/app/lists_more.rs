//! Lists > Contacts (FormContacts / FormContactEdit), Counties (FormCounties / FrmCountyEdit), State Abbreviations
//! (FormStateAbbrs / FormStateAbbrEdit) and Zip Codes (FrmZipCodes / FrmZipCodeEdit).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::lists_more::{cap_first, cap_state};
use cd_core::Session;
use cd_model::{Contact, County, Def, StateAbbr, ZipCode};
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

#[cfg(test)]
#[path = "small_items_test.rs"]
mod small_items_test;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Ask {
    ZipDelete(i64),
    StateDelete(i64),
    ContactDelete,
}

pub(super) struct ZipWin {
    pub list: Vec<ZipCode>,
    pub sel: Option<usize>,
    pub changed: bool,
}

pub(super) struct ZipEdit {
    pub zip: ZipCode,
    pub digits: String,
    pub city: String,
    pub state: String,
    pub frequent: bool,
}

pub(super) struct StateWin {
    pub list: Vec<StateAbbr>,
    pub sel: Option<usize>,
    pub medicaid: bool,
    pub changed: bool,
}

pub(super) struct StateEdit {
    pub abbr: StateAbbr,
    pub description: String,
    pub text_abbr: String,
    pub med_len: String,
}

pub(super) struct CountyWin {
    pub list: Vec<County>,
    pub sel: Option<usize>,
}

pub(super) struct CountyEdit {
    pub county: County,
    pub name: String,
    pub code: String,
}

pub(super) struct ContactWin {
    pub cats: Vec<Def>,
    pub cat: Option<usize>,
    pub list: Vec<Contact>,
    pub sel: Option<usize>,
}

pub(super) struct ContactEdit {
    pub contact: Contact,
    pub cat: Option<usize>,
    pub l_name: String,
    pub f_name: String,
    pub wk_phone: String,
    pub fax: String,
    pub notes: String,
}

#[derive(Default)]
pub(super) struct State {
    pub zips: Option<ZipWin>,
    pub zip_edit: Option<ZipEdit>,
    pub states: Option<StateWin>,
    pub state_edit: Option<StateEdit>,
    pub counties: Option<CountyWin>,
    pub county_edit: Option<CountyEdit>,
    pub contacts: Option<ContactWin>,
    pub contact_edit: Option<ContactEdit>,
    pub ask: Option<(Ask, String)>,
    pub notice: Option<String>,
}

fn buttons(ui: &mut egui::Ui, names: &[&str]) -> Option<usize> {
    let mut out = None;
    ui.horizontal(|ui| {
        for (i, n) in names.iter().enumerate() {
            if ui.add(Button::new(*n).min_size(vec2(75.0, 24.0))).clicked() {
                out = Some(i);
            }
        }
    });
    out
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &cd_core::grid::Grid, size: egui::Vec2, sel: Option<usize>) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid(&mut child, id, g, sel)
}

fn field(ui: &mut egui::Ui, label: &str, text: &mut String, width: f32) -> bool {
    ui.label(label);
    let r = ui.add(TextEdit::singleline(text).desired_width(width)).changed();
    ui.end_row();
    r
}

fn refill_contacts(s: &mut Session, w: &mut ContactWin) -> Result<(), String> {
    let Some(cat) = w.cat.and_then(|i| w.cats.get(i)) else {
        w.list.clear();
        return Ok(());
    };
    w.list = s.contacts(cat.def_num).map_err(|e| e.0)?;
    w.sel = None;
    Ok(())
}

impl Main {
    /// The Lists menu's Contacts, Counties, Referrals, State Abbreviations and Zip Codes items.
    pub(super) fn lists_more_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Contacts").clicked() {
            self.lists_contacts_open();
            ui.close();
        }
        if ui.button("Counties").clicked() {
            self.lists_counties_open();
            ui.close();
        }
        if ui.button("Lab Cases").clicked() {
            self.lists_lab_cases_open();
            ui.close();
        }
        if ui.button("Pharmacies").clicked() {
            self.lists_pharmacies_open();
            ui.close();
        }
        if ui.button("Referrals").clicked() {
            self.referrals_list_open();
            ui.close();
        }
        if ui.button("Sites").clicked() {
            self.lists_sites_open();
            ui.close();
        }
        if ui.button("State Abbreviations").clicked() {
            self.lists_states_open();
            ui.close();
        }
        if ui.button("Zip Codes").clicked() {
            self.lists_zips_open();
            ui.close();
        }
    }

    pub(super) fn lists_zips_open(&mut self) {
        match self.session.zip_codes() {
            Ok(list) => self.lists_more.zips = Some(ZipWin { list, sel: None, changed: false }),
            Err(e) => self.lists_more.notice = Some(e.0),
        }
    }

    pub(super) fn lists_states_open(&mut self) {
        let s = &mut self.session;
        match (s.state_abbrs(), s.enforce_medicaid_id_length()) {
            (Ok(list), Ok(medicaid)) => self.lists_more.states = Some(StateWin { list, sel: None, medicaid, changed: false }),
            (Err(e), _) | (_, Err(e)) => self.lists_more.notice = Some(e.0),
        }
    }

    pub(super) fn lists_counties_open(&mut self) {
        let s = &mut self.session;
        match s.counties_open_check().and_then(|_| s.counties()) {
            Ok(list) => self.lists_more.counties = Some(CountyWin { list, sel: None }),
            Err(e) => self.lists_more.notice = Some(e.0),
        }
    }

    pub(super) fn lists_contacts_open(&mut self) {
        let s = &mut self.session;
        match s.contact_categories() {
            Ok(cats) => {
                let cat = (!cats.is_empty()).then_some(0);
                let mut w = ContactWin { cats, cat, list: vec![], sel: None };
                if let Err(e) = refill_contacts(s, &mut w) {
                    self.lists_more.notice = Some(e);
                }
                self.lists_more.contacts = Some(w);
            }
            Err(e) => self.lists_more.notice = Some(e.0),
        }
    }

    pub(super) fn lists_more_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.lists_more;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::unique("lm_notice")).show(ctx, |ui| {
                ui.label(&m);
                ok = ui.button("OK").clicked();
            });
            if ok {
                st.notice = None;
            }
            return Ok(());
        }
        if let Some((a, q)) = st.ask.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("lm_ask")).show(ctx, |ui| {
                ui.label(&q);
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                st.ask = None;
                if yes {
                    answer_ask(st, s, a);
                }
            }
            return Ok(());
        }
        show_zips(ctx, st, s);
        show_states(ctx, st, s);
        show_counties(ctx, st, s);
        show_contacts(ctx, st, s);
        Ok(())
    }
}

fn answer_ask(st: &mut State, s: &mut Session, a: Ask) {
    let r = match a {
        Ask::ZipDelete(num) => s.zip_code_delete(num).and_then(|_| {
            if let Some(w) = st.zips.as_mut() {
                w.changed = true;
                w.list = s.zip_codes()?;
                w.sel = None;
            }
            Ok(())
        }),
        Ask::StateDelete(num) => s.state_abbr_delete(num).and_then(|_| {
            st.state_edit = None;
            if let Some(w) = st.states.as_mut() {
                w.changed = true;
                w.list = s.state_abbrs()?;
            }
            Ok(())
        }),
        Ask::ContactDelete => {
            let Some(e) = st.contact_edit.take() else { return };
            if e.contact.contact_num == 0 {
                return;
            }
            s.contact_delete(e.contact.contact_num).map(|_| {
                if let Some(w) = st.contacts.as_mut() {
                    if let Err(x) = refill_contacts(s, w) {
                        st.notice = Some(x);
                    }
                }
            })
        }
    };
    if let Err(e) = r {
        st.notice = Some(e.0);
    }
}

fn show_zips(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = st.zip_edit.as_mut() {
        let mut act = None;
        let title = if e.zip.zip_code_num == 0 { "Add Zip Code" } else { "Edit Zip Code" };
        egui::Window::new(title).id(egui::Id::unique("lm_zip_edit")).resizable(false).collapsible(false).show(ctx, |ui| {
            egui::Grid::new("lm_zip_edit_g").num_columns(2).show(ui, |ui| {
                field(ui, "Zip Code", &mut e.digits, 100.0);
                if field(ui, "City", &mut e.city, 200.0) {
                    cap_first(&mut e.city);
                }
                if field(ui, "ST", &mut e.state, 60.0) {
                    cap_state(&mut e.state);
                }
                ui.label("");
                ui.checkbox(&mut e.frequent, "Used Frequently");
                ui.end_row();
            });
            act = buttons(ui, &["Save", "Cancel"]);
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                act = Some(0);
            }
        });
        match act {
            Some(0) => {
                let (d, c, stt, f) = (e.digits.clone(), e.city.clone(), e.state.clone(), e.frequent);
                match s.zip_code_save(&mut e.zip, &d, &c, &stt, f) {
                    Ok(()) => {
                        st.zip_edit = None;
                        if let Some(w) = st.zips.as_mut() {
                            w.changed = true;
                            match s.zip_codes() {
                                Ok(l) => w.list = l,
                                Err(x) => st.notice = Some(x.0),
                            }
                        }
                    }
                    Err(x) => st.notice = Some(x.0),
                }
            }
            Some(_) => st.zip_edit = None,
            None => {}
        }
        return;
    }
    let Some(w) = st.zips.as_mut() else { return };
    let mut act = None;
    let mut dbl = None;
    let mut open = true;
    egui::Window::new("Zip Codes").id(egui::Id::unique("lm_zips")).resizable(false).open(&mut open).show(ctx, |ui| {
        let g = Session::zip_codes_grid(&w.list);
        let r = grid_box(ui, "lm_zips_grid", &g, vec2(560.0, 420.0), w.sel);
        if let Some(i) = r.clicked {
            w.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            w.sel = Some(i);
            dbl = Some(i);
        }
        act = buttons(ui, &["Add", "Delete", "Close"]);
    });
    if let Some(i) = dbl {
        let z = w.list[i].clone();
        st.zip_edit = Some(ZipEdit { digits: z.zip_code_digits.clone(), city: z.city.clone(), state: z.state.clone(), frequent: z.is_frequent, zip: z });
        return;
    }
    match act {
        Some(0) => st.zip_edit = Some(ZipEdit { zip: ZipCode::default(), digits: String::new(), city: String::new(), state: String::new(), frequent: false }),
        Some(1) => match w.sel.and_then(|i| w.list.get(i)) {
            Some(z) => st.ask = Some((Ask::ZipDelete(z.zip_code_num), "Delete Zipcode?".into())),
            None => st.notice = Some("Please select an item first.".into()),
        },
        _ if act == Some(2) || !open => {
            let changed = w.changed;
            st.zips = None;
            if let Err(e) = s.zip_codes_close(changed) {
                st.notice = Some(e.0);
            }
        }
        _ => {}
    }
}

fn show_states(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = st.state_edit.as_mut() {
        let medicaid = st.states.as_ref().is_some_and(|w| w.medicaid);
        let mut act = None;
        egui::Window::new("State Abbreviation Edit").id(egui::Id::unique("lm_state_edit")).resizable(false).collapsible(false).show(ctx, |ui| {
            egui::Grid::new("lm_state_edit_g").num_columns(2).show(ui, |ui| {
                field(ui, "Description", &mut e.description, 200.0);
                field(ui, "Abbreviation", &mut e.text_abbr, 60.0);
                if medicaid {
                    field(ui, "Medicaid ID Length", &mut e.med_len, 60.0);
                }
            });
            act = buttons(ui, &["Delete", "Save", "Cancel"]);
        });
        match act {
            Some(0) if e.abbr.state_abbr_num == 0 => st.state_edit = None,
            Some(0) => st.ask = Some((Ask::StateDelete(e.abbr.state_abbr_num), "Delete State Abbr?".into())),
            Some(1) => {
                let (d, a, m) = (e.description.clone(), e.text_abbr.clone(), e.med_len.clone());
                match s.state_abbr_save(&mut e.abbr, &d, &a, medicaid.then_some(m.as_str())) {
                    Ok(()) => {
                        st.state_edit = None;
                        if let Some(w) = st.states.as_mut() {
                            w.changed = true;
                            match s.state_abbrs() {
                                Ok(l) => w.list = l,
                                Err(x) => st.notice = Some(x.0),
                            }
                        }
                    }
                    Err(x) => st.notice = Some(x.0),
                }
            }
            Some(_) => st.state_edit = None,
            None => {}
        }
        return;
    }
    let Some(w) = st.states.as_mut() else { return };
    let mut act = None;
    let mut dbl = None;
    let mut open = true;
    egui::Window::new("State Abbreviations").id(egui::Id::unique("lm_states")).resizable(false).open(&mut open).show(ctx, |ui| {
        let g = Session::state_abbrs_grid(&w.list, w.medicaid);
        let r = grid_box(ui, "lm_states_grid", &g, vec2(if w.medicaid { 480.0 } else { 300.0 }, 420.0), w.sel);
        if let Some(i) = r.clicked {
            w.sel = Some(i);
        }
        if let Some(i) = r.double_clicked {
            w.sel = Some(i);
            dbl = Some(i);
        }
        act = buttons(ui, &["Add", "OK"]);
    });
    let edit = |a: StateAbbr| StateEdit {
        description: a.description.clone(),
        text_abbr: a.abbr.clone(),
        med_len: if a.medicaid_id_length == 0 { String::new() } else { a.medicaid_id_length.to_string() },
        abbr: a,
    };
    if let Some(i) = dbl {
        let a = w.list[i].clone();
        match s.state_abbr_open_check() {
            Ok(()) => st.state_edit = Some(edit(a)),
            Err(x) => st.notice = Some(x.0),
        }
        return;
    }
    match act {
        Some(0) => match s.state_abbr_open_check() {
            Ok(()) => st.state_edit = Some(edit(StateAbbr::default())),
            Err(x) => st.notice = Some(x.0),
        },
        _ if act == Some(1) || !open => {
            let changed = w.changed;
            st.states = None;
            if let Err(e) = s.state_abbrs_close(changed) {
                st.notice = Some(e.0);
            }
        }
        _ => {}
    }
}

fn show_counties(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = st.county_edit.as_mut() {
        let mut act = None;
        egui::Window::new("County Edit").id(egui::Id::unique("lm_county_edit")).resizable(false).collapsible(false).show(ctx, |ui| {
            egui::Grid::new("lm_county_edit_g").num_columns(2).show(ui, |ui| {
                if field(ui, "County Name", &mut e.name, 200.0) {
                    cap_first(&mut e.name);
                }
                field(ui, "County Code (use varies)", &mut e.code, 100.0);
            });
            act = buttons(ui, &["Save", "Cancel"]);
        });
        match act {
            Some(0) => {
                let (n, c) = (e.name.clone(), e.code.clone());
                match s.county_save(&mut e.county, &n, &c) {
                    Ok(()) => {
                        st.county_edit = None;
                        if let Some(w) = st.counties.as_mut() {
                            match s.counties() {
                                Ok(l) => w.list = l,
                                Err(x) => st.notice = Some(x.0),
                            }
                        }
                    }
                    Err(x) => st.notice = Some(x.0),
                }
            }
            Some(_) => st.county_edit = None,
            None => {}
        }
        return;
    }
    let Some(w) = st.counties.as_mut() else { return };
    let mut act = None;
    let mut dbl = None;
    let mut open = true;
    egui::Window::new("Counties").id(egui::Id::unique("lm_counties")).resizable(false).open(&mut open).show(ctx, |ui| {
        ui.label("This is a list of Counties  for Public Health");
        egui::Frame::new().stroke(egui::Stroke::new(1.0, widgets::BORDER)).inner_margin(4).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("lm_counties_list").min_scrolled_height(300.0).max_height(300.0).show(ui, |ui| {
                ui.set_min_width(260.0);
                for (i, c) in w.list.iter().enumerate() {
                    let r = ui.selectable_label(w.sel == Some(i), Session::county_line(c));
                    if r.clicked() {
                        w.sel = Some(i);
                    }
                    if r.double_clicked() {
                        dbl = Some(i);
                    }
                }
            });
        });
        act = buttons(ui, &["Add", "Remove", "Close"]);
    });
    if let Some(i) = dbl {
        let c = w.list[i].clone();
        st.county_edit = Some(CountyEdit { name: c.county_name.clone(), code: c.county_code.clone(), county: c });
        return;
    }
    match act {
        Some(0) => st.county_edit = Some(CountyEdit { county: County::default(), name: String::new(), code: String::new() }),
        Some(1) => match w.sel.and_then(|i| w.list.get(i)).cloned() {
            Some(c) => match s.county_delete(&c).and_then(|_| s.counties()) {
                Ok(l) => {
                    w.list = l;
                    w.sel = None;
                }
                Err(x) => st.notice = Some(x.0),
            },
            None => st.notice = Some("Please select an item first.".into()),
        },
        _ if act == Some(2) || !open => st.counties = None,
        _ => {}
    }
}

fn show_contacts(ctx: &egui::Context, st: &mut State, s: &mut Session) {
    if let Some(e) = st.contact_edit.as_mut() {
        let cats = st.contacts.as_ref().map(|w| w.cats.clone()).unwrap_or_default();
        let mut act = None;
        egui::Window::new("Edit Contact").id(egui::Id::unique("lm_contact_edit")).resizable(false).collapsible(false).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label("Category");
                    egui::Frame::new().stroke(egui::Stroke::new(1.0, widgets::BORDER)).inner_margin(4).show(ui, |ui| {
                        ui.set_min_width(120.0);
                        for (i, d) in cats.iter().enumerate() {
                            if ui.selectable_label(e.cat == Some(i), &d.item_name).clicked() {
                                e.cat = Some(i);
                            }
                        }
                    });
                });
                egui::Grid::new("lm_contact_edit_g").num_columns(2).show(ui, |ui| {
                    if field(ui, "Last Name", &mut e.l_name, 200.0) {
                        cap_first(&mut e.l_name);
                    }
                    if field(ui, "First Name (optional)", &mut e.f_name, 200.0) {
                        cap_first(&mut e.f_name);
                    }
                    field(ui, "Wk Phone", &mut e.wk_phone, 140.0);
                    field(ui, "Fax", &mut e.fax, 140.0);
                    ui.label("Notes");
                    ui.add(TextEdit::multiline(&mut e.notes).desired_width(260.0).desired_rows(4));
                    ui.end_row();
                });
            });
            act = buttons(ui, &["Delete", "Save", "Cancel"]);
        });
        match act {
            Some(0) => st.ask = Some((Ask::ContactDelete, "Delete contact".into())),
            Some(1) => {
                if e.l_name.is_empty() {
                    st.notice = Some("Last Name cannot be blank.".into());
                    return;
                }
                // 24.3 takes the selected category; there is always one when the window was opened from a category.
                let Some(cat) = e.cat.and_then(|i| cats.get(i)).map(|d| d.def_num) else { return };
                let (l, f, w2, fx, n) = (e.l_name.clone(), e.f_name.clone(), e.wk_phone.clone(), e.fax.clone(), e.notes.clone());
                match s.contact_save(&mut e.contact, cat, &l, &f, &w2, &fx, &n) {
                    Ok(()) => {
                        st.contact_edit = None;
                        if let Some(w) = st.contacts.as_mut() {
                            if let Err(x) = refill_contacts(s, w) {
                                st.notice = Some(x);
                            }
                        }
                    }
                    Err(x) => st.notice = Some(x.0),
                }
            }
            Some(_) => st.contact_edit = None,
            None => {}
        }
        return;
    }
    let Some(w) = st.contacts.as_mut() else { return };
    let mut act = None;
    let mut dbl = None;
    let mut cat_changed = false;
    let mut open = true;
    egui::Window::new("Contacts").id(egui::Id::unique("lm_contacts")).resizable(false).open(&mut open).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label("Category");
                egui::Frame::new().stroke(egui::Stroke::new(1.0, widgets::BORDER)).inner_margin(4).show(ui, |ui| {
                    ui.set_min_width(120.0);
                    for (i, d) in w.cats.iter().enumerate() {
                        if ui.selectable_label(w.cat == Some(i), &d.item_name).clicked() && w.cat != Some(i) {
                            w.cat = Some(i);
                            cat_changed = true;
                        }
                    }
                });
            });
            let g = Session::contacts_grid(&w.list);
            let r = grid_box(ui, "lm_contacts_grid", &g, vec2(660.0, 400.0), w.sel);
            if let Some(i) = r.clicked {
                w.sel = Some(i);
            }
            if let Some(i) = r.double_clicked {
                dbl = Some(i);
            }
        });
        act = buttons(ui, &["Add", "Close"]);
        if w.cats.is_empty() {
            ui.label(RichText::new("There are no contact categories (Setup > Definitions > Contact Categories).").weak());
        }
    });
    if cat_changed {
        if let Err(x) = refill_contacts(s, w) {
            st.notice = Some(x);
        }
    }
    let edit = |c: Contact, cats: &[Def]| ContactEdit {
        cat: cats.iter().position(|d| d.def_num == c.category),
        l_name: c.l_name.clone(),
        f_name: c.f_name.clone(),
        wk_phone: c.wk_phone.clone(),
        fax: c.fax.clone(),
        notes: c.notes.clone(),
        contact: c,
    };
    if let Some(i) = dbl {
        let c = w.list[i].clone();
        st.contact_edit = Some(edit(c, &w.cats));
        return;
    }
    match act {
        // 24.3 indexes the selected category; with none it would fail, so Add does nothing then.
        Some(0) => {
            if let Some(d) = w.cat.and_then(|i| w.cats.get(i)) {
                let c = Contact { category: d.def_num, ..Default::default() };
                st.contact_edit = Some(edit(c, &w.cats));
            }
        }
        _ if act == Some(1) || !open => st.contacts = None,
        _ => {}
    }
}
