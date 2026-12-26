//! The insurance plan window for a plan opened from Lists > Insurance Plans, with its benefits window and benefit
//! window. Eligibility requests, the Blue Book, substitution codes and the ortho procedure picker are not built yet.
use super::widgets;
use cd_core::grid::{cells, Grid};
use cd_core::setup_ins::{BenefitForm, BenefitsEdit, PlanAsk, PlanEdit, PlanSave, PLAN_TYPES, PT_CAPITATION};
use cd_core::Session;
use cd_model::*;
use eframe::egui::{self, vec2, Button, ComboBox, TextEdit};

const BENEFIT_TYPES: [&str; 7] = ["ActiveCoverage", "CoInsurance", "Deductible", "CoPayment", "Exclusions", "Limitations", "WaitingPeriod"];
const TIME_PERIODS: [&str; 6] = ["None", "ServiceYear", "CalendarYear", "Lifetime", "Years", "NumberInLast12Months"];
const QUALIFIERS: [&str; 6] = ["None", "NumberOfServices", "AgeLimit", "Visits", "Years", "Months"];
const LEVELS: [&str; 3] = ["None", "Individual", "Family"];
const TREAT_AREAS: [&str; 8] = ["Default", "Surf", "Tooth", "Mouth", "Quad", "Sextant", "Arch", "ToothRange"];
const COB_RULES: [&str; 4] = ["Basic", "Standard", "CarveOut", "SecondaryMedicaid"];
const SEND: [&str; 3] = ["SendElect", "NoSendElect", "NoSendSecondaryElect"];
const EXCLUSION: [&str; 3] = ["PracticeDefault", "DoNothing", "UseUcrFee"];
const YN_TEXT: [&str; 3] = ["Default", "Yes", "No"];
const ORTHO_TYPES: [&str; 3] = ["InitialClaimOnly", "InitialPlusVisit", "InitialPlusPeriodic"];
const ORTHO_FREQ: [&str; 4] = ["Monthly", "Quarterly", "SemiAnnual", "Annual"];

pub(crate) struct PlanWin {
    pub(crate) e: PlanEdit,
    yes: Vec<PlanAsk>,
    ask: Option<(PlanAsk, String)>,
    type_ask: Option<(usize, &'static str)>,
    payors: Vec<String>,
    elect_cur: String,
    elect_ask: bool,
    picking: Option<Vec<(i64, String)>>,
    benefits: Option<BenefitsWin>,
    msg: Option<String>,
    /// Opened from a patient: the patient plan and subscriber part (its plan state lives in `e` while open).
    pub(crate) pp: Option<Box<cd_core::acct_ins::PatPlanEdit>>,
}

struct BenefitsWin {
    b: BenefitsEdit,
    selected: Vec<usize>,
    form: Option<BenefitForm>,
    ask_clear: bool,
}

impl PlanWin {
    /// The benefits window open, for tests.
    #[allow(dead_code)]
    pub(crate) fn benefits_open(&self) -> bool {
        self.benefits.is_some()
    }
}

pub(crate) fn open(s: &mut Session, plan_num: i64) -> Result<PlanWin, String> {
    let e = s.ins_plan_open(plan_num).map_err(|e| e.0)?;
    let payors = s.ins_plan_payors(&e.car.elect_id).unwrap_or_default();
    Ok(PlanWin { elect_cur: e.car.elect_id.clone(), e, yes: vec![], ask: None, type_ask: None, payors, elect_ask: false, picking: None, benefits: None, msg: None, pp: None })
}

/// The window opened from a patient (Add Insurance, or a plan in the Family module's insurance grid).
pub(crate) fn open_pat(s: &mut Session, mut pp: cd_core::acct_ins::PatPlanEdit) -> PlanWin {
    let e = std::mem::take(&mut pp.plan);
    let payors = s.ins_plan_payors(&e.car.elect_id).unwrap_or_default();
    PlanWin { elect_cur: e.car.elect_id.clone(), e, yes: vec![], ask: None, type_ask: None, payors, elect_ask: false, picking: None, benefits: None, msg: None, pp: Some(Box::new(pp)) }
}

/// The patient plan back with its plan state, for Cancel's clean-up.
pub(crate) fn take_pat(w: &mut PlanWin) -> Option<cd_core::acct_ins::PatPlanEdit> {
    let mut pp = *w.pp.take()?;
    pp.plan = std::mem::take(&mut w.e);
    Some(pp)
}

const RELATS: [&str; 9] = ["Self", "Spouse", "Child", "Employee", "HandicapDep", "SignifOther", "InjuredPlaintiff", "LifePartner", "Dependent"];

/// panelPat and groupSubscriber: the subscriber's boxes and the patient's plan boxes.
fn patient_part(ui: &mut egui::Ui, pp: &mut cd_core::acct_ins::PatPlanEdit) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            egui::Grid::new("pp_sub").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                ui.label("Subscriber");
                ui.label(&pp.subscriber_name);
                ui.end_row();
                ui.label("Subscriber ID");
                ui.add(TextEdit::singleline(&mut pp.subscriber_id).desired_width(160.0));
                ui.end_row();
                ui.label("Effective Dt");
                ui.add(TextEdit::singleline(&mut pp.date_effective).desired_width(90.0));
                ui.end_row();
                ui.label("Term Dt");
                ui.add(TextEdit::singleline(&mut pp.date_term).desired_width(90.0));
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut pp.release, "Release Info");
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut pp.assign, "Assign Benefits");
                ui.end_row();
                ui.label("Note");
                ui.add(TextEdit::multiline(&mut pp.subsc_note).desired_rows(2).desired_width(220.0));
                ui.end_row();
            });
            ui.add_space(16.0);
            egui::Grid::new("pp_pat").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                ui.label("Relationship");
                let shown = pp.relationship.and_then(|r| RELATS.get(r as usize)).copied().unwrap_or("");
                ComboBox::from_id_salt("pp_relat").width(140.0).selected_text(shown).show_ui(ui, |ui| {
                    for (i, n) in RELATS.iter().enumerate() {
                        ui.selectable_value(&mut pp.relationship, Some(i as i64), *n);
                    }
                });
                ui.end_row();
                ui.label("Order");
                ui.add(TextEdit::singleline(&mut pp.ordinal).desired_width(40.0));
                ui.end_row();
                ui.label("Patient ID");
                ui.add(TextEdit::singleline(&mut pp.pat_id).desired_width(140.0));
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut pp.pending, "Pending");
                ui.end_row();
                ui.label("Other subscribers");
                ui.label(pp.others.to_string());
                ui.end_row();
                if !pp.is_new_plan && pp.others != 0 {
                    ui.label("Changes");
                    ui.vertical(|ui| {
                        ui.radio_value(&mut pp.change_all, true, "Change Plan for all subscribers");
                        ui.radio_value(&mut pp.change_all, false, "Create new Plan if needed");
                    });
                    ui.end_row();
                }
            });
        });
    });
    ui.add_space(4.0);
}

fn modal(ctx: &egui::Context, id: &str, text: &str, yes: &str, no: &str) -> Option<bool> {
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

fn pick(ui: &mut egui::Ui, id: &str, width: f32, value: &mut i64, items: &[(i64, String)], none: bool, shown: String) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt(id).width(width).selected_text(shown).show_ui(ui, |ui| {
        if none {
            changed |= ui.selectable_value(value, 0, "None").changed();
        }
        for (n, t) in items {
            changed |= ui.selectable_value(value, *n, t).changed();
        }
    });
    changed
}

fn pick_index(ui: &mut egui::Ui, id: &str, width: f32, value: &mut i64, names: &[&str]) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt(id).width(width).selected_text(names.get(*value as usize).copied().unwrap_or("")).show_ui(ui, |ui| {
        for (i, n) in names.iter().enumerate() {
            changed |= ui.selectable_value(value, i as i64, *n).changed();
        }
    });
    changed
}

fn grid_box(ui: &mut egui::Ui, id: &str, g: &Grid, sel: impl Fn(usize) -> bool, w: f32, h: f32) -> widgets::GridResponse {
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    widgets::grid_with(&mut child, id, g, sel)
}

/// The plan window. Returns a message to show; `closed` when it closes and `saved` when Save went through.
pub(crate) fn show(ctx: &egui::Context, s: &mut Session, w: &mut PlanWin, closed: &mut bool, saved: &mut bool) -> Option<String> {
    let mut msg = w.msg.take();
    if let Some((k, text)) = w.ask.clone() {
        let (yes, no) = if k == PlanAsk::ReceivedClaims { ("OK", "Cancel") } else { ("Yes", "No") };
        match modal(ctx, "plan_ask", &text, yes, no) {
            Some(true) => {
                w.ask = None;
                w.yes.push(k);
                save(s, w, &mut msg, closed, saved);
            }
            Some(false) => {
                w.ask = None;
                w.yes.clear();
            }
            None => {}
        }
    }
    if let Some((item, text)) = w.type_ask {
        match modal(ctx, "plan_type_ask", text, "OK", "Cancel") {
            Some(true) => {
                w.type_ask = None;
                w.e.set_plan_type(item);
            }
            Some(false) => w.type_ask = None,
            None => {}
        }
    }
    if w.elect_ask {
        match modal(ctx, "plan_elect_ask", "Electronic ID not found. Continue anyway?", "OK", "Cancel") {
            Some(true) => {
                w.elect_ask = false;
                w.elect_cur = w.e.car.elect_id.clone();
                w.payors = s.ins_plan_payors(&w.elect_cur).unwrap_or_default();
            }
            Some(false) => {
                w.elect_ask = false;
                w.e.car.elect_id = w.elect_cur.clone();
            }
            None => {}
        }
    }
    if let Some(list) = &w.picking {
        let mut chosen = None;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("plan_pick_carrier")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label("Pick a carrier");
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (n, name) in list {
                    if ui.selectable_label(false, format!("{name}  (#{n})")).clicked() {
                        chosen = Some(*n);
                    }
                }
            });
            cancel = ui.button("Cancel").clicked();
        });
        if let Some(n) = chosen {
            if let Err(e) = s.ins_plan_pick_carrier(&mut w.e, n) {
                msg = Some(e.0);
            }
            w.elect_cur = w.e.car.elect_id.clone();
            w.payors = s.ins_plan_payors(&w.elect_cur).unwrap_or_default();
            w.picking = None;
        } else if cancel {
            w.picking = None;
        }
    }
    let mut open = true;
    let (mut do_save, mut cancel, mut edit_benefits) = (false, false, false);
    let modal_up = w.ask.is_some() || w.type_ask.is_some() || w.elect_ask || w.picking.is_some() || w.benefits.is_some();
    egui::Window::new("Edit Insurance Plan").id(egui::Id::unique("ins_plan_edit")).default_size([1000.0, 640.0]).max_size([1100.0, 680.0]).collapsible(false).open(&mut open).show(ctx, |ui| {
        ui.add_enabled_ui(!modal_up, |ui| {
            egui::ScrollArea::vertical().max_height(600.0).show(ui, |ui| {
                if let Some(pp) = w.pp.as_mut() {
                    patient_part(ui, pp);
                }
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(470.0);
                        left_column(ui, s, w);
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(480.0);
                        edit_benefits = right_column(ui, w);
                    });
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    do_save = ui.add(Button::new("Save").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
    });
    // The benefits window sits over the plan window.
    if w.benefits.is_some() {
        show_benefits(ctx, s, w);
        if msg.is_none() {
            msg = w.msg.take();
        }
    }
    if edit_benefits {
        let b = s.ins_benefits_open(&w.e);
        w.benefits = Some(BenefitsWin { b, selected: vec![], form: None, ask_clear: false });
    }
    if do_save {
        w.yes.clear();
        save(s, w, &mut msg, closed, saved);
    }
    if !open || cancel {
        *closed = true;
    }
    msg
}

fn save(s: &mut Session, w: &mut PlanWin, msg: &mut Option<String>, closed: &mut bool, saved: &mut bool) {
    let result = match w.pp.as_mut() {
        Some(pp) => {
            pp.plan = std::mem::take(&mut w.e);
            let r = s.pat_plan_save(pp, &w.yes);
            w.e = std::mem::take(&mut pp.plan);
            r
        }
        None => s.ins_plan_save(&mut w.e, &w.yes),
    };
    match result {
        Ok(PlanSave::Saved) => {
            *saved = true;
            *closed = true;
        }
        Ok(PlanSave::Ask(k, text)) => w.ask = Some((k, text)),
        Err(e) => *msg = Some(e.0),
    }
}

fn left_column(ui: &mut egui::Ui, s: &mut Session, w: &mut PlanWin) {
    let e = &mut w.e;
    let ed = e.can_edit;
    egui::Grid::new("plan_left").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("Employer");
        ui.add_enabled(ed, TextEdit::singleline(&mut e.employer).desired_width(300.0));
        ui.end_row();
    });
    ui.add_space(4.0);
    let car_ed = e.can_carrier && e.can_carrier_create;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.add_enabled_ui(e.can_carrier, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Carrier");
                if ui.button("Pick From List").clicked() {
                    w.picking = Some(s.ins_plan_carrier_choices().unwrap_or_default());
                }
            });
            let mut elect_left = false;
            egui::Grid::new("plan_carrier").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                for (label, v) in [("Carrier", &mut e.car.name), ("Phone", &mut e.car.phone), ("Address", &mut e.car.address), ("Address2", &mut e.car.address2), ("City", &mut e.car.city)] {
                    ui.label(label);
                    ui.add_enabled(car_ed, TextEdit::singleline(v).desired_width(300.0));
                    ui.end_row();
                }
                ui.label("ST, Zip");
                ui.horizontal(|ui| {
                    ui.add_enabled(car_ed, TextEdit::singleline(&mut e.car.state).desired_width(50.0));
                    ui.add_enabled(car_ed, TextEdit::singleline(&mut e.car.zip).desired_width(90.0));
                });
                ui.end_row();
                ui.label("Electronic ID");
                ui.horizontal(|ui| {
                    let r = ui.add_enabled(car_ed, TextEdit::singleline(&mut e.car.elect_id).desired_width(80.0));
                    elect_left = r.lost_focus();
                    ui.add_enabled(false, Button::new("Search IDs")).on_disabled_hover_text("Searching the electronic ID list is not built yet in this program.");
                    ui.label(w.payors.first().cloned().unwrap_or_default());
                });
                ui.end_row();
                ui.label("Send Electronically");
                ui.add_enabled_ui(car_ed, |ui| {
                    pick_index(ui, "plan_send", 200.0, &mut e.car.no_send.0, &SEND);
                });
                ui.end_row();
            });
            if elect_left && e.car.elect_id != w.elect_cur {
                if s.ins_plan_elect_id_known(&e.car.elect_id).unwrap_or(true) {
                    w.elect_cur = e.car.elect_id.clone();
                    w.payors = s.ins_plan_payors(&w.elect_cur).unwrap_or_default();
                } else {
                    w.elect_ask = true;
                }
            }
        });
    });
    ui.add_space(4.0);
    ui.add_enabled_ui(ed, |ui| {
        let lists = e.lists.clone();
        egui::Grid::new("plan_fields").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
            ui.label("Group Name");
            ui.add(TextEdit::singleline(&mut e.plan.group_name).desired_width(300.0));
            ui.end_row();
            ui.label("Group Num");
            ui.add(TextEdit::singleline(&mut e.plan.group_num).desired_width(300.0));
            ui.end_row();
            if e.show_bin {
                ui.label("BIN");
                ui.add(TextEdit::singleline(&mut e.plan.rx_bin).desired_width(120.0));
                ui.end_row();
            }
            ui.label("Plan Type");
            let count = if e.hide_capitation { PT_CAPITATION } else { PLAN_TYPES.len() };
            let mut item = e.plan_type;
            ComboBox::from_id_salt("plan_type").width(220.0).selected_text(PLAN_TYPES.get(e.plan_type).copied().unwrap_or("")).show_ui(ui, |ui| {
                for (i, t) in PLAN_TYPES.iter().take(count).enumerate() {
                    ui.selectable_value(&mut item, i, *t);
                }
            });
            if item != e.plan_type {
                match e.plan_type_question(item) {
                    Some(q) => w.type_ask = Some((item, q)),
                    None => e.set_plan_type(item),
                }
            }
            ui.end_row();
            let std: Vec<(i64, String)> = lists.fee_list(FeeScheduleType::Normal).iter().map(|f| (f.fee_sched_num, f.description.clone())).collect();
            ui.label("Fee Schedule");
            let mut fee = e.plan.fee_sched;
            let shown = if fee == 0 { "None".into() } else { lists.fee_desc(fee) };
            if pick(ui, "plan_fee", 220.0, &mut fee, &std, true, shown) {
                e.fee_sched_picked(fee);
            }
            ui.end_row();
            ui.label("Claim Form");
            let shown = lists.claim_forms.iter().find(|c| c.0 == e.plan.claim_form_num).map_or(String::new(), |c| c.1.clone());
            pick(ui, "plan_form", 220.0, &mut e.plan.claim_form_num, &lists.claim_forms, false, shown);
            ui.end_row();
            ui.label(e.copay_label());
            let copay: Vec<(i64, String)> = e.copay_list().iter().map(|f| (f.fee_sched_num, f.description.clone())).collect();
            let shown = if e.plan.copay_fee_sched == 0 { "None".into() } else { lists.fee_desc(e.plan.copay_fee_sched) };
            pick(ui, "plan_copay", 220.0, &mut e.plan.copay_fee_sched, &copay, true, shown);
            ui.end_row();
            let (out_on, manual_on) = e.allowed_enabled();
            ui.label("Out of Network");
            let out: Vec<(i64, String)> = lists.fee_list(FeeScheduleType::OutNetwork).iter().map(|f| (f.fee_sched_num, f.description.clone())).collect();
            let shown = if e.plan.allowed_fee_sched == 0 { "None".into() } else { lists.fee_desc(e.plan.allowed_fee_sched) };
            ui.add_enabled_ui(out_on, |ui| pick(ui, "plan_out", 220.0, &mut e.plan.allowed_fee_sched, &out, true, shown));
            ui.end_row();
            if e.blue_book {
                ui.label("Manual Blue Book");
                let man: Vec<(i64, String)> = lists.fee_list(FeeScheduleType::ManualBlueBook).iter().map(|f| (f.fee_sched_num, f.description.clone())).collect();
                let shown = if e.plan.manual_fee_sched_num == 0 { "None".into() } else { lists.fee_desc(e.plan.manual_fee_sched_num) };
                ui.add_enabled_ui(manual_on, |ui| pick(ui, "plan_manual", 220.0, &mut e.plan.manual_fee_sched_num, &man, true, shown));
                ui.end_row();
            }
            ui.label("COB Rule");
            pick_index(ui, "plan_cob", 220.0, &mut e.plan.cob_rule.0, &COB_RULES);
            ui.end_row();
            ui.label("Filing Code");
            let codes: Vec<(i64, String)> = lists.filing_codes.iter().map(|f| (f.ins_filing_code_num, f.descript.clone())).collect();
            let shown = codes.iter().find(|c| c.0 == e.plan.filing_code).map_or(String::new(), |c| c.1.clone());
            if pick(ui, "plan_filing", 220.0, &mut e.plan.filing_code, &codes, false, shown) {
                e.plan.filing_code_subtype = 0;
            }
            ui.end_row();
            ui.label("Filing Code Subtype");
            let subs: Vec<(i64, String)> = lists.subtypes(e.plan.filing_code).iter().map(|f| (f.ins_filing_code_subtype_num, f.descript.clone())).collect();
            let shown = subs.iter().find(|c| c.0 == e.plan.filing_code_subtype).map_or(String::new(), |c| c.1.clone());
            pick(ui, "plan_subtype", 220.0, &mut e.plan.filing_code_subtype, &subs, false, shown);
            ui.end_row();
            ui.label("Billing Type");
            let shown = lists.billing_types.iter().find(|c| c.0 == e.plan.billing_type).map_or("None".into(), |c| c.1.clone());
            pick(ui, "plan_bill", 220.0, &mut e.plan.billing_type, &lists.billing_types, true, shown);
            ui.end_row();
            ui.label("Exclusion Fee Rule");
            pick_index(ui, "plan_excl", 220.0, &mut e.plan.exclusion_fee_rule.0, &EXCLUSION);
            ui.end_row();
            ui.label("Zero Write-offs on Annual Max");
            pick_index(ui, "plan_zwo_max", 120.0, &mut e.plan.ins_plans_zero_write_offs_on_annual_max_override.0, &YN_TEXT);
            ui.end_row();
            ui.label("Zero Write-offs on Frequency or Aging");
            pick_index(ui, "plan_zwo_freq", 120.0, &mut e.plan.ins_plans_zero_write_offs_on_freq_or_aging_override.0, &YN_TEXT);
            ui.end_row();
            ui.label("Per Visit: Patient Copay");
            ui.add(TextEdit::singleline(&mut e.per_visit_pat).desired_width(80.0));
            ui.end_row();
            ui.label("Per Visit: Insurance");
            ui.add(TextEdit::singleline(&mut e.per_visit_ins).desired_width(80.0));
            ui.end_row();
        });
        ui.checkbox(&mut e.plan.use_alt_code, "Use Alternate Code (for some Medicaid plans)");
        ui.checkbox(&mut e.plan.code_subst_none, "Don't Substitute Codes (e.g. posterior composites)");
        ui.checkbox(&mut e.plan.has_ppo_subst_writeoffs, "PPO write-offs on substituted codes");
        if e.show_medical {
            ui.checkbox(&mut e.plan.is_medical, "Medical Insurance");
        }
        ui.checkbox(&mut e.plan.claims_use_ucr, "Claims show UCR fee, not billed fee");
        ui.checkbox(&mut e.plan.is_hidden, "Hidden");
        ui.checkbox(&mut e.plan.show_base_units, "Show Base Units");
        ui.checkbox(&mut e.plan.hide_from_verify_list, "Don't Verify");
        if e.blue_book_visible() {
            ui.checkbox(&mut e.plan.is_blue_book_enabled, "Use Blue Book");
        }
        ui.label("Plan Note");
        ui.add(TextEdit::multiline(&mut e.plan.plan_note).desired_width(450.0).desired_rows(3));
    });
}

/// Returns true when the benefits are to be edited.
fn right_column(ui: &mut egui::Ui, w: &mut PlanWin) -> bool {
    let e = &mut w.e;
    let mut edit = false;
    ui.horizontal(|ui| {
        ui.label(format!("Plan Num {}", e.plan.plan_num));
        ui.label(format!("Other Subscribers: {}", e.linked));
    });
    if !e.linked_names.is_empty() {
        egui::ScrollArea::vertical().id_salt("plan_linked").max_height(60.0).show(ui, |ui| {
            for n in &e.linked_names {
                ui.label(n);
            }
        });
    }
    ui.horizontal(|ui| {
        ui.label(format!("Benefits last verified: {}", e.date_verified));
        ui.add_enabled(false, Button::new("Verify")).on_disabled_hover_text("Changing the verified date is not built yet in this program.");
    });
    let mut g = Grid::new("Benefits", &[("Pat", 28.0), ("Level", 60.0), ("Type", 70.0), ("Category", 90.0), ("%", 30.0), ("Amt", 50.0), ("Time Period", 80.0), ("Quantity", 115.0)]);
    for r in e.benefit_rows() {
        g.add(cells(r));
    }
    let r = grid_box(ui, "plan_benefits", &g, |_| false, 470.0, 260.0);
    edit |= r.double_clicked.is_some();
    ui.horizontal(|ui| {
        edit |= ui.add_enabled(e.can_edit, Button::new("Edit Benefits")).clicked();
        ui.add_enabled(false, Button::new("Eligibility (270)")).on_disabled_hover_text("Electronic eligibility requests are not built yet in this program.");
        ui.add_enabled(false, Button::new("Substitution Codes")).on_disabled_hover_text("Substitution codes are not built yet in this program.");
    });
    if e.blue_book {
        ui.add_enabled(false, Button::new("Blue Book")).on_disabled_hover_text("The Blue Book is not built yet in this program.");
    }
    if e.ortho_enabled {
        ui.separator();
        ui.strong("Ortho");
        ui.add_enabled_ui(e.can_edit, |ui| {
            egui::Grid::new("plan_ortho").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                ui.label("Ortho Claim Type");
                pick_index(ui, "plan_ortho_type", 180.0, &mut e.plan.ortho_type.0, &ORTHO_TYPES);
                ui.end_row();
                let periodic = e.plan.ortho_type == OrthoClaimType::InitialPlusPeriodic;
                ui.label("Auto Proc Period");
                ui.add_enabled_ui(periodic, |ui| pick_index(ui, "plan_ortho_freq", 180.0, &mut e.plan.ortho_auto_proc_freq.0, &ORTHO_FREQ));
                ui.end_row();
                ui.label("Auto Proc");
                ui.horizontal(|ui| {
                    ui.label(&e.ortho_proc);
                    ui.add_enabled(false, Button::new("Pick")).on_disabled_hover_text("Picking the ortho auto procedure is not built yet in this program.");
                });
                ui.end_row();
                ui.label("Fee Billed");
                ui.add_enabled(periodic, TextEdit::singleline(&mut e.ortho_fee).desired_width(80.0));
                ui.end_row();
                let mut wait = e.plan.ortho_auto_claim_days_wait > 0;
                if ui.add_enabled(periodic, egui::Checkbox::new(&mut wait, "Wait 30 days")).changed() {
                    e.plan.ortho_auto_claim_days_wait = if wait { 30 } else { 0 };
                }
                ui.end_row();
            });
        });
    }
    if !e.can_edit {
        ui.label("No Insurance Plan Edit permission.");
    }
    edit
}

fn show_benefits(ctx: &egui::Context, s: &mut Session, w: &mut PlanWin) {
    let Some(bw) = &mut w.benefits else { return };
    let lists = w.e.lists.clone();
    // The benefit window.
    if let Some(f) = &mut bw.form {
        let (mut ok, mut cancel, mut delete) = (false, false, false);
        egui::Window::new("Benefit").id(egui::Id::unique("plan_benefit_form")).collapsible(false).resizable(false).max_size([560.0, 600.0]).show(ctx, |ui| {
            ui.checkbox(&mut f.pat, "Patient Override");
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.label("Category");
                    egui::ScrollArea::vertical().id_salt("bf_cat").max_height(160.0).show(ui, |ui| {
                        ui.selectable_value(&mut f.cov_cat, 0, "None");
                        for c in lists.cov_cats.iter().filter(|c| !c.is_hidden) {
                            ui.selectable_value(&mut f.cov_cat, c.cov_cat_num, &c.description);
                        }
                    });
                    ui.label("Proc Code");
                    ui.add(TextEdit::singleline(&mut f.proc_code).desired_width(100.0));
                    ui.label("Code Group");
                    let groups: Vec<(i64, String)> = lists.code_groups.iter().map(|g| (g.code_group_num, g.group_name.clone())).collect();
                    let shown = groups.iter().find(|g| g.0 == f.code_group).map_or("None".into(), |g| g.1.clone());
                    pick(ui, "bf_group", 160.0, &mut f.code_group, &groups, true, shown);
                    ui.label("Percent");
                    ui.add(TextEdit::singleline(&mut f.percent).desired_width(60.0));
                    ui.label("Amount");
                    ui.add(TextEdit::singleline(&mut f.amount).desired_width(90.0));
                    ui.label("Quantity");
                    ui.add(TextEdit::singleline(&mut f.quantity).desired_width(60.0));
                });
                ui.vertical(|ui| {
                    ui.label("Type");
                    pick_index(ui, "bf_type", 160.0, &mut f.benefit_type.0, &BENEFIT_TYPES);
                    ui.label("Time Period");
                    pick_index(ui, "bf_period", 160.0, &mut f.time_period.0, &TIME_PERIODS);
                    ui.label("Quantity Qualifier");
                    pick_index(ui, "bf_qual", 160.0, &mut f.qualifier.0, &QUALIFIERS);
                    ui.label("Coverage Level");
                    pick_index(ui, "bf_level", 160.0, &mut f.coverage.0, &LEVELS);
                    ui.label("Treatment Area");
                    pick_index(ui, "bf_area", 160.0, &mut f.treat_area.0, &TREAT_AREAS);
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                delete = ui.button("Delete").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    ok = ui.add_enabled(w.e.can_edit, Button::new("Save").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if ok {
            match s.ins_benefit_form_save(&mut w.e, f) {
                Ok(b) => {
                    match f.index {
                        Some(i) => bw.b.list[i] = b,
                        None => bw.b.list.push(b),
                    }
                    w.e.lists.sort(&mut bw.b.list);
                    bw.form = None;
                }
                Err(e) => w.msg = Some(e.0),
            }
        } else if delete {
            if let Some(i) = f.index {
                bw.b.list.remove(i);
            }
            bw.selected.clear();
            bw.form = None;
        } else if cancel {
            bw.form = None;
        }
        return;
    }
    if bw.ask_clear {
        match modal(ctx, "plan_benefits_clear", "Delete all benefits in list?", "OK", "Cancel") {
            Some(true) => {
                bw.ask_clear = false;
                bw.b.list.clear();
                bw.selected.clear();
            }
            Some(false) => {
                bw.ask_clear = false;
                bw.selected.clear();
            }
            None => {}
        }
        return;
    }
    let (mut ok, mut cancel, mut add, mut clear) = (false, false, false, false);
    let mut dbl = None;
    let mut open = true;
    egui::Window::new("Edit Benefits").id(egui::Id::unique("plan_benefits_win")).collapsible(false).default_size([840.0, 520.0]).max_size([900.0, 620.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let mut cal = bw.b.calendar;
            if ui.checkbox(&mut cal, "Calendar Year").changed() {
                bw.b.set_calendar(cal);
            }
            ui.label("Benefit year starts in month");
            ui.add_enabled(!bw.b.calendar, TextEdit::singleline(&mut bw.b.month).desired_width(40.0));
            let mut simple = false;
            ui.add_enabled(false, egui::Checkbox::new(&mut simple, "Simplified View")).on_disabled_hover_text("The simplified view is not built yet in this program; all benefits are listed here.");
        });
        let mut g = Grid::new("Benefits", &[("Pat", 35.0), ("Level", 60.0), ("Type", 90.0), ("Category", 90.0), ("%", 35.0), ("Amt", 50.0), ("Time Period", 90.0), ("Quantity", 125.0), ("Treat Area", 100.0)]);
        for r in bw.b.rows(&lists) {
            g.add(cells(r));
        }
        let h = (ui.available_height() - 50.0).clamp(160.0, 440.0);
        let sel = bw.selected.clone();
        let r = grid_box(ui, "plan_benefits_grid", &g, |i| sel.contains(&i), 800.0, h);
        if let Some(i) = r.clicked {
            if ui.input(|inp| inp.modifiers.ctrl) {
                if let Some(p) = bw.selected.iter().position(|x| *x == i) {
                    bw.selected.remove(p);
                } else {
                    bw.selected.push(i);
                }
            } else {
                bw.selected = vec![i];
            }
        }
        dbl = r.double_clicked;
        ui.horizontal(|ui| {
            add = ui.add_enabled(w.e.can_edit, Button::new("Add")).clicked();
            clear = ui.add_enabled(w.e.can_edit, Button::new("Delete")).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                ok = ui.add_enabled(w.e.can_edit, Button::new("Save").min_size(vec2(80.0, 26.0))).clicked();
            });
        });
    });
    if let Some(i) = dbl {
        bw.form = Some(BenefitForm::open(bw.b.list[i].clone(), false, Some(i), &lists));
    } else if add {
        bw.form = Some(BenefitForm::open(bw.b.new_benefit(&lists), true, None, &lists));
    } else if clear {
        if bw.selected.is_empty() {
            bw.ask_clear = true;
        } else {
            let mut sel = bw.selected.clone();
            sel.sort_unstable();
            for i in sel.into_iter().rev() {
                bw.b.list.remove(i);
            }
            bw.selected.clear();
        }
    } else if ok {
        let b = bw.b.clone();
        match s.ins_benefits_save(&mut w.e, &b) {
            Ok(()) => w.benefits = None,
            Err(e) => w.msg = Some(e.0),
        }
    } else if cancel || !open {
        w.benefits = None;
    }
}
