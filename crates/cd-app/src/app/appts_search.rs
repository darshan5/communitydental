//! The appointment openings search: the panel's "Openings in View" box (ControlAppt's groupSearch with butSearch,
//! butRefresh, butProvDentist, butProvHygenist, butProvPick, butSearchMore and listSearchResults) and the Advanced
//! search window (FormApptSearchAdvanced). The search itself is cd_core::appt_search (ApptSearch).
use super::super::shell::Main;
use super::super::widgets::grid_with;
use super::super::Outcome;
use cd_core::appt_search::{self, Opening, SearchArgs};
use cd_core::format::{parse_short_date, short_date};
use cd_core::grid::{cells, Grid};
use cd_model::*;
use chrono::{Datelike, Duration, Local, NaiveDate};
use eframe::egui::{self, vec2, Color32, ComboBox, RichText, Sense};

/// The "Openings in View" box.
#[derive(Default)]
pub(in super::super) struct SearchBox {
    /// dateSearch: the day the search starts after.
    pub date: String,
    pub before: String,
    pub before_pm: bool,
    pub after: String,
    pub after_pm: bool,
    /// _listBoxProviders: (ProvNum, Abbr).
    pub provs: Vec<(i64, String)>,
    pub results: Vec<Opening>,
    pub selected: Option<usize>,
    /// FormProvidersMultiPick: every visible provider, ticked when picked.
    pub picking: Option<Vec<(i64, String, bool)>>,
}

/// FormApptSearchAdvanced.
pub(in super::super) struct AdvSearch {
    pub apt_num: i64,
    pub from: String,
    pub to: String,
    pub before: String,
    pub before_pm: bool,
    pub after: String,
    pub after_pm: bool,
    pub clinics_on: bool,
    pub clinic: i64,
    pub clinics: Vec<(i64, String)>,
    pub view: i64,
    pub views: Vec<(i64, String)>,
    /// comboBlockout: None (0) then the blockout types not set to Do Not Schedule.
    pub blockouts: Vec<(i64, String)>,
    pub blockout: i64,
    /// comboBoxMultiProv: the clinic's providers (ProvNum, text, IsSecondary); `selected` holds ProvNums, 0 for None.
    pub provs: Vec<(i64, String, bool)>,
    pub selected: Vec<i64>,
    pub results: Vec<Opening>,
    pub more: bool,
    pub error: Option<String>,
}

/// What the search box asks for.
pub(in super::super) enum SearchAct {
    Refresh,
    Dentists,
    Hygienists,
    Pick,
    PickDone(Vec<i64>),
    More,
    Close,
    Go(usize),
}

impl Main {
    /// butSearch_Click.
    pub(in super::super) fn search_open(&mut self) -> Outcome<()> {
        if self.schedule.pinboard.is_empty() {
            return Err("An appointment must be placed on the pinboard before a search can be done.".into());
        }
        if self.schedule.pin_selected.is_none() {
            if self.schedule.pinboard.len() == 1 {
                self.schedule.pin_selected = Some(0);
            } else {
                return Err("An appointment on the pinboard must be selected before a search can be done.".into());
            }
        }
        if self.schedule.panel.search.is_none() {
            let mut b = SearchBox { date: short_date(Local::now().date_naive()), ..Default::default() };
            self.show_search_provs(&mut b)?;
            self.schedule.panel.search = Some(b);
        }
        self.search_do(false)
    }

    /// ShowSearch: the box starts with the pinboard appointment's provider (its hygienist for a hygiene appointment).
    fn show_search_provs(&mut self, b: &mut SearchBox) -> Outcome<()> {
        b.provs.clear();
        let Some(apt_num) = self.schedule.pin_selected.and_then(|i| self.schedule.pinboard.get(i)).map(|p| p.apt_num) else { return Ok(()) };
        let s = &mut self.session;
        let Some(apt) = s.db.select_one::<Appointment>(apt_num).map_err(|e| e.to_string())? else { return Ok(()) };
        for p in s.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())? {
            if (apt.is_hygiene && p.prov_num == apt.prov_hyg) || (!apt.is_hygiene && p.prov_num == apt.prov_num) {
                b.provs.push((p.prov_num, p.abbr));
            }
        }
        Ok(())
    }

    /// DoSearch: the next ten days with an opening after the box's date, the book jumping to the first.
    fn search_do(&mut self, for_recall: bool) -> Outcome<()> {
        let view = self.schedule.day.as_ref().map_or(0, |d| d.view);
        let Some(b) = self.schedule.panel.search.as_mut() else { return Ok(()) };
        let date_after = parse_short_date(&b.date).filter(|d| d.year() >= 1880);
        let Some(date_after) = date_after else { return Err("Invalid date.".into()) };
        let before = appt_search::before_after_ms(&b.before, b.before_pm);
        let after = appt_search::before_after_ms(&b.after, b.after_pm);
        if b.provs.is_empty() {
            return Err("Please pick a provider.".into());
        }
        let prov_nums: Vec<i64> = b.provs.iter().map(|p| p.0).collect();
        let (op_nums, clinic_nums) = appt_search::search_ops_and_clinics(&mut self.session, view).map_err(|e| e.0)?;
        let Some(apt_num) = self.schedule.pin_selected.and_then(|i| self.schedule.pinboard.get(i)).map(|p| p.apt_num) else {
            return Err("Please select an item on the pinboard.".into());
        };
        let blockouts = appt_search::apt_type_blockouts(&mut self.session, apt_num).map_err(|e| e.0)?;
        let args = SearchArgs {
            apt_num,
            date_start: date_after,
            date_end: date_after + Duration::days(731),
            prov_nums,
            op_nums,
            clinic_nums,
            before_ms: before,
            after_ms: after,
            blockout_types: blockouts,
            has_prov_and_blockout: false,
            result_count: 10,
            for_make_recall: for_recall,
        };
        let results = self.session.appt_search_results(&args).map_err(|e| e.0)?;
        let first = results.first().map(|o| o.date_time.date());
        if let Some(b) = self.schedule.panel.search.as_mut() {
            b.results = results;
            b.selected = first.map(|_| 0);
        }
        if let Some(d) = first {
            self.search_go(d);
        }
        Ok(())
    }

    /// ModuleSelected(date): the book shows the opening's day.
    fn search_go(&mut self, d: NaiveDate) {
        self.schedule.date = d;
        self.schedule.panel.cal_month = None;
    }

    /// The pinboard check the provider buttons make before searching.
    fn search_need_pin(&self) -> Outcome<()> {
        if self.schedule.pin_selected.is_none() {
            return Err("There is no appointment on the pinboard.".into());
        }
        Ok(())
    }

    /// Carries out a click in the search box.
    pub(in super::super) fn search_action(&mut self, act: SearchAct, view_provs: &[i64]) -> Outcome<()> {
        match act {
            SearchAct::Refresh => {
                // butRefresh_Click: the last pinboard appointment when none is selected.
                if self.schedule.pin_selected.is_none() {
                    if self.schedule.pinboard.is_empty() {
                        return Err("There are no appointments on the pinboard.".into());
                    }
                    self.schedule.pin_selected = Some(self.schedule.pinboard.len() - 1);
                }
                self.search_do(false)
            }
            SearchAct::Dentists | SearchAct::Hygienists => {
                // butProvDentist_Click / butProvHygenist_Click: the view's providers, dentists or hygienists.
                let hyg = matches!(act, SearchAct::Hygienists);
                let provs = self.session.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())?;
                if let Some(b) = self.schedule.panel.search.as_mut() {
                    b.provs = provs.into_iter().filter(|p| view_provs.contains(&p.prov_num) && p.is_secondary == hyg).map(|p| (p.prov_num, p.abbr)).collect();
                }
                self.search_need_pin()?;
                self.search_do(false)
            }
            SearchAct::Pick => {
                let provs = self.session.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())?;
                if let Some(b) = self.schedule.panel.search.as_mut() {
                    let chosen: Vec<i64> = b.provs.iter().map(|p| p.0).collect();
                    b.picking = Some(provs.into_iter().map(|p| (p.prov_num, format!("{} - {} {}", p.abbr, p.f_name, p.l_name).trim_end().to_string(), chosen.contains(&p.prov_num))).collect());
                }
                Ok(())
            }
            SearchAct::PickDone(nums) => {
                let provs = self.session.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())?;
                if let Some(b) = self.schedule.panel.search.as_mut() {
                    b.picking = None;
                    b.provs = provs.into_iter().filter(|p| nums.contains(&p.prov_num)).map(|p| (p.prov_num, p.abbr)).collect();
                }
                self.search_need_pin()?;
                self.search_do(false)
            }
            SearchAct::More => {
                // butSearchMore_Click: on from the last opening's day.
                self.search_need_pin()?;
                let Some(b) = self.schedule.panel.search.as_mut() else { return Ok(()) };
                let Some(last) = b.results.last() else { return Ok(()) };
                b.date = short_date(last.date_time.date());
                self.search_do(false)
            }
            SearchAct::Close => {
                self.schedule.panel.search = None;
                Ok(())
            }
            SearchAct::Go(i) => {
                let d = self.schedule.panel.search.as_ref().and_then(|b| b.results.get(i)).map(|o| o.date_time.date());
                if let Some(b) = self.schedule.panel.search.as_mut() {
                    b.selected = Some(i);
                }
                if let Some(d) = d {
                    self.search_go(d);
                }
                Ok(())
            }
        }
    }

    /// ButAdvSearch_Click: the first pinboard appointment when none is selected.
    pub(in super::super) fn adv_search_open(&mut self) -> Outcome<()> {
        if self.schedule.pin_selected.is_none() {
            if self.schedule.pinboard.is_empty() {
                return Err("There is no appointment on the pinboard.".into());
            }
            self.schedule.pin_selected = Some(0);
        }
        let apt_num = self.schedule.pinboard[self.schedule.pin_selected.unwrap_or(0)].apt_num;
        let s = &mut self.session;
        if s.db.select_one::<Appointment>(apt_num).map_err(|e| e.to_string())?.is_none() {
            return Err("Invalid appointment on the Pinboard.".into());
        }
        // SetSearchArgs: the box's providers, times and date.
        let (prov_nums, before, after, date_after) = match &self.schedule.panel.search {
            Some(b) => (b.provs.iter().map(|p| p.0).collect::<Vec<_>>(), b.before.clone(), b.after.clone(), parse_short_date(&b.date)),
            None => (vec![], String::new(), String::new(), None),
        };
        let from = date_after.filter(|d| d.year() > 1).unwrap_or_else(|| Local::now().date_naive() + Duration::days(1));
        let to = from.checked_add_months(chrono::Months::new(24)).unwrap_or(from) + Duration::days(1);
        let clinics_on = cd_core::clinics::enabled(&mut s.db).map_err(|e| e.0)?;
        let clinic = if clinics_on { cd_core::clinics::current() } else { 0 };
        let mut clinics = vec![(0, "Unassigned".to_string())];
        if clinics_on {
            clinics.extend(s.db.select::<Clinic>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())?.into_iter().map(|c| (c.clinic_num, c.abbr)));
        }
        let blockouts: Vec<(i64, String)> = std::iter::once((0, "None".to_string()))
            .chain(s.db.select::<Def>("WHERE Category = 25 AND IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())?.into_iter().filter(|d| !d.item_value.contains("NS")).map(|d| (d.def_num, d.item_name)))
            .collect();
        let mut w = AdvSearch {
            apt_num,
            from: short_date(from),
            to: short_date(to),
            before,
            before_pm: false,
            after,
            after_pm: false,
            clinics_on,
            clinic,
            clinics,
            view: 0,
            views: vec![],
            blockouts,
            blockout: 0,
            provs: vec![],
            selected: vec![],
            results: vec![],
            more: false,
            error: None,
        };
        adv_fill_views(s, &mut w)?;
        adv_fill_provs(s, &mut w, &prov_nums, None)?;
        self.schedule.panel.adv = Some(w);
        Ok(())
    }
}

/// FillApptViews: the clinic's appointment views at headquarters with clinics on; the first chosen.
fn adv_fill_views(s: &mut cd_core::Session, w: &mut AdvSearch) -> Outcome<()> {
    w.views.clear();
    if !w.clinics_on || w.clinic > 0 {
        return Ok(());
    }
    w.views = s.db.select::<ApptView>("WHERE ClinicNum = ? ORDER BY ItemOrder", (w.clinic,)).map_err(|e| e.to_string())?.into_iter().map(|v| (v.appt_view_num, v.description)).collect();
    w.view = w.views.first().map_or(0, |v| v.0);
    Ok(())
}

/// FillProviders: None then the clinic's providers (dentists or hygienists only for those buttons), `chosen` selected,
/// None when nothing is.
fn adv_fill_provs(s: &mut cd_core::Session, w: &mut AdvSearch, chosen: &[i64], hyg: Option<bool>) -> Outcome<()> {
    let list = cd_core::clinics_setup::provs_for_clinic(&mut s.db, w.clinic).map_err(|e| e.0)?;
    w.provs = list.into_iter().filter(|p| hyg.is_none_or(|h| p.is_secondary == h)).map(|p| (p.prov_num, format!("{} - {} {}", p.abbr, p.f_name, p.l_name).trim_end().to_string(), p.is_secondary)).collect();
    w.selected = w.provs.iter().filter(|p| chosen.contains(&p.0)).map(|p| p.0).collect();
    if w.selected.is_empty() {
        w.selected = vec![0];
    }
    Ok(())
}

/// FormApptSearchAdvanced.DoSearch: fifteen openings between the two dates (blockout types with providers met
/// together).
fn adv_do_search(s: &mut cd_core::Session, w: &mut AdvSearch) -> Outcome<()> {
    w.results.clear();
    w.error = None;
    let from = parse_short_date(&w.from).filter(|d| d.year() >= 1880);
    let to = parse_short_date(&w.to).filter(|d| d.year() >= 1880);
    let (Some(from), Some(to)) = (from, to) else { return Err("Invalid date selection.".into()) };
    let start = from - Duration::days(1);
    let end = to + Duration::days(1);
    let before = appt_search::before_after_ms(&w.before, w.before_pm);
    let after = appt_search::before_after_ms(&w.after, w.after_pm);
    let behavior = s.db.pref("AppointmentSearchBehavior").map_err(|e| e.to_string())?.and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
    let none = w.selected.contains(&0);
    if behavior == 0 && none {
        return Err("Please pick a provider.".into());
    }
    if none && w.blockout == 0 {
        return Err("Please pick a provider and/or a blockout type.".into());
    }
    let mut prov_nums: Vec<i64> = vec![];
    if w.blockout != 0 {
        prov_nums.push(0);
    }
    if !none {
        prov_nums.extend(w.selected.iter().copied());
    }
    let (op_nums, clinic_nums) = if w.clinics_on {
        if w.clinic == 0 {
            appt_search::view_ops_and_clinics(s, w.view).map_err(|e| e.0)?
        } else {
            let ops = s.db.select::<Operatory>("WHERE IsHidden = 0 AND ClinicNum = ? ORDER BY ItemOrder", (w.clinic,)).map_err(|e| e.to_string())?.iter().map(|o| o.operatory_num).collect();
            (ops, vec![w.clinic])
        }
    } else {
        (s.db.select::<Operatory>("WHERE IsHidden = 0 ORDER BY ItemOrder", ()).map_err(|e| e.to_string())?.iter().map(|o| o.operatory_num).collect(), vec![])
    };
    let args = SearchArgs {
        apt_num: w.apt_num,
        date_start: start,
        date_end: end,
        prov_nums: prov_nums.clone(),
        op_nums,
        clinic_nums,
        before_ms: before,
        after_ms: after,
        blockout_types: Some(vec![w.blockout]),
        has_prov_and_blockout: false,
        result_count: 15,
        for_make_recall: false,
    };
    w.results = if w.blockout != 0 && prov_nums.iter().copied().max().unwrap_or(0) > 0 { s.appt_search_blockout_and_provider(&args) } else { s.appt_search_results(&args) }.map_err(|e| e.0)?;
    Ok(())
}

/// The "Openings in View" box, drawn in the panel; returns what was clicked.
pub(in super::super) fn draw_search_box(ui: &mut egui::Ui, b: &mut SearchBox, width: f32) -> Option<SearchAct> {
    let mut act = None;
    egui::Frame::new().fill(Color32::from_rgb(255, 255, 192)).stroke(egui::Stroke::new(1.0, Color32::from_gray(150))).corner_radius(6).inner_margin(6).show(ui, |ui| {
        ui.set_width(width - 16.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Openings in View").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("X").on_hover_text("Close the search").clicked() {
                    act = Some(SearchAct::Close);
                }
            });
        });
        // groupBox2: Date/Time Restrictions.
        ui.label(RichText::new("Date/Time Restrictions").small().strong());
        egui::Grid::new("appt_search_dt").num_columns(3).spacing(vec2(4.0, 2.0)).show(ui, |ui| {
            ui.label("After");
            ui.add(egui::TextEdit::singleline(&mut b.date).desired_width(90.0));
            ui.label("");
            ui.end_row();
            ui.label("Before");
            ui.add(egui::TextEdit::singleline(&mut b.before).desired_width(50.0));
            ui.horizontal(|ui| {
                ui.radio_value(&mut b.before_pm, false, "am");
                ui.radio_value(&mut b.before_pm, true, "pm");
            });
            ui.end_row();
            ui.label("After");
            ui.add(egui::TextEdit::singleline(&mut b.after).desired_width(50.0));
            ui.horizontal(|ui| {
                ui.radio_value(&mut b.after_pm, false, "am");
                ui.radio_value(&mut b.after_pm, true, "pm");
            });
            ui.end_row();
        });
        // groupBox1: Search by.
        ui.horizontal(|ui| {
            ui.label(RichText::new("Search by").small().strong());
            if ui.small_button("Providers").clicked() {
                act = Some(SearchAct::Dentists);
            }
            if ui.small_button("Hygienists").clicked() {
                act = Some(SearchAct::Hygienists);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Providers");
            if ui.small_button("Providers...").clicked() {
                act = Some(SearchAct::Pick);
            }
        });
        ui.label(if b.provs.is_empty() { "(none)".to_string() } else { b.provs.iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join(", ") });
        // listSearchResults: a click shows that day.
        let mut g = Grid::new("", &[("Day", 40.0), ("Date", 80.0), ("Time", 70.0)]);
        for o in &b.results {
            g.add(cells([o.date_time.format("%a").to_string(), short_date(o.date_time.date()), appt_search::short_time(o.date_time)]));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(width - 18.0, 170.0), Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let sel = b.selected;
        let r = grid_with(&mut child, "appt_search_results", &g, |i| sel == Some(i));
        if let Some(i) = r.clicked {
            act = Some(SearchAct::Go(i));
        }
        ui.horizontal(|ui| {
            if ui.small_button("Search").on_hover_text("Search again for openings").clicked() {
                act = Some(SearchAct::Refresh);
            }
            if ui.small_button("More").on_hover_text("Openings after the last one shown").clicked() {
                act = Some(SearchAct::More);
            }
            if ui.small_button("Close").clicked() {
                act = Some(SearchAct::Close);
            }
        });
    });
    act
}

impl Main {
    /// FormProvidersMultiPick over the box, and the Advanced window.
    pub(in super::super) fn search_windows_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let mut done: Option<Option<Vec<i64>>> = None;
        if let Some(list) = self.schedule.panel.search.as_mut().and_then(|b| b.picking.as_mut()) {
            egui::Modal::new(egui::Id::unique("appt_search_pick")).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.label(RichText::new("Select Providers").strong().size(15.0));
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for (_, name, on) in list.iter_mut() {
                        ui.checkbox(on, name.as_str());
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        done = Some(Some(list.iter().filter(|p| p.2).map(|p| p.0).collect()));
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(None);
                    }
                });
            });
        }
        match done {
            Some(Some(nums)) => {
                let view_provs = vec![];
                self.search_action(SearchAct::PickDone(nums), &view_provs)?;
            }
            Some(None) => {
                if let Some(b) = self.schedule.panel.search.as_mut() {
                    b.picking = None;
                }
            }
            None => {}
        }
        self.adv_search_show(ctx)
    }

    fn adv_search_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(w) = self.schedule.panel.adv.as_mut() else { return Ok(()) };
        let s = &mut self.session;
        let (mut close, mut search, mut more, mut dent, mut hyg, mut clinic_changed) = (false, false, false, false, false, false);
        let mut go: Option<NaiveDate> = None;
        egui::Modal::new(egui::Id::unique("appt_search_adv")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.label(RichText::new("Advanced Search").strong().size(15.0));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(250.0);
                    egui::Grid::new("adv_search_opts").num_columns(2).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
                        ui.label("Search From");
                        ui.add(egui::TextEdit::singleline(&mut w.from).desired_width(100.0));
                        ui.end_row();
                        ui.label("Search To");
                        ui.add(egui::TextEdit::singleline(&mut w.to).desired_width(100.0));
                        ui.end_row();
                        ui.label("Starting before");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut w.before).desired_width(50.0));
                            ui.radio_value(&mut w.before_pm, false, "am");
                            ui.radio_value(&mut w.before_pm, true, "pm");
                        });
                        ui.end_row();
                        ui.label("Starting after");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut w.after).desired_width(50.0));
                            ui.radio_value(&mut w.after_pm, false, "am");
                            ui.radio_value(&mut w.after_pm, true, "pm");
                        });
                        ui.end_row();
                        if w.clinics_on {
                            ui.label("Clinic");
                            let cur = w.clinics.iter().find(|c| c.0 == w.clinic).map_or(String::new(), |c| c.1.clone());
                            ComboBox::from_id_salt("adv_clinic").width(140.0).selected_text(cur).show_ui(ui, |ui| {
                                for (num, name) in &w.clinics {
                                    if ui.selectable_label(w.clinic == *num, name.as_str()).clicked() && w.clinic != *num {
                                        w.clinic = *num;
                                        clinic_changed = true;
                                    }
                                }
                            });
                            ui.end_row();
                            if w.clinic == 0 {
                                ui.label("Appt Views");
                                let cur = w.views.iter().find(|v| v.0 == w.view).map_or(String::new(), |v| v.1.clone());
                                ComboBox::from_id_salt("adv_view").width(140.0).selected_text(cur).show_ui(ui, |ui| {
                                    for (num, name) in &w.views {
                                        ui.selectable_value(&mut w.view, *num, name.as_str());
                                    }
                                });
                                ui.end_row();
                            }
                        }
                        ui.label("Blockout");
                        let cur = w.blockouts.iter().find(|b| b.0 == w.blockout).map_or("None".to_string(), |b| b.1.clone());
                        ComboBox::from_id_salt("adv_blockout").width(140.0).selected_text(cur).show_ui(ui, |ui| {
                            for (num, name) in &w.blockouts {
                                ui.selectable_value(&mut w.blockout, *num, name.as_str());
                            }
                        });
                        ui.end_row();
                    });
                    ui.label("Providers");
                    egui::Frame::new().stroke(egui::Stroke::new(1.0, Color32::from_gray(190))).inner_margin(3).show(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt("adv_provs").max_height(150.0).show(ui, |ui| {
                            ui.set_width(232.0);
                            let mut none = w.selected.contains(&0);
                            if ui.checkbox(&mut none, "None").changed() && none {
                                // comboBoxMultiProv_SelectionChangeCommitted: None stands alone.
                                w.selected = vec![0];
                            }
                            for (num, name, _) in &w.provs {
                                let mut on = w.selected.contains(num);
                                if ui.checkbox(&mut on, name.as_str()).changed() {
                                    w.selected.retain(|x| *x != 0);
                                    if on {
                                        w.selected.push(*num);
                                    } else {
                                        w.selected.retain(|x| x != num);
                                    }
                                    if w.selected.is_empty() {
                                        w.selected = vec![0];
                                    }
                                }
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        dent = ui.button("Providers").on_hover_text("Every dentist, then search").clicked();
                        hyg = ui.button("Hygienists").on_hover_text("Every hygienist, then search").clicked();
                    });
                });
                ui.vertical(|ui| {
                    let mut g = Grid::new("", &[("Day", 85.0), ("Date", 85.0), ("Time", 85.0)]);
                    for o in &w.results {
                        g.add(cells([o.date_time.format("%A").to_string(), short_date(o.date_time.date()), appt_search::short_time(o.date_time)]));
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(290.0, 330.0), Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                    let r = grid_with(&mut child, "adv_search_grid", &g, |_| false);
                    if let Some(i) = r.clicked {
                        go = w.results.get(i).map(|o| o.date_time.date());
                    }
                });
            });
            if let Some(e) = &w.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                search = ui.button("Search").clicked();
                more = ui.add_enabled(w.more, egui::Button::new("More")).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button("Close").clicked();
                });
            });
        });
        if clinic_changed {
            // comboBoxClinic_SelectionChangeCommitted: views for headquarters, the providers kept where they still belong.
            let keep: Vec<i64> = w.selected.iter().copied().filter(|x| *x != 0).collect();
            adv_fill_views(s, w)?;
            adv_fill_provs(s, w, &keep, None)?;
        }
        let mut run = false;
        if dent || hyg {
            adv_fill_provs(s, w, &[], Some(hyg))?;
            w.selected = w.provs.iter().map(|p| p.0).collect();
            if w.selected.is_empty() {
                w.selected = vec![0];
            }
            run = true;
        }
        if search {
            if w.apt_num <= 0 {
                w.error = Some("Invalid appointments on pinboard.".into());
            } else {
                run = true;
                w.more = true;
            }
        }
        if more {
            if let Some(last) = w.results.last() {
                w.from = short_date(last.date_time.date());
                run = true;
            }
        }
        if run {
            if let Err(e) = adv_do_search(s, w) {
                w.error = Some(e);
            }
        }
        if close {
            self.schedule.panel.adv = None;
        }
        if let Some(d) = go {
            // gridMain_CellClick: the book shows that day.
            self.search_go(d);
        }
        Ok(())
    }
}
