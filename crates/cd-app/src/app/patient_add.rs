//! Select Patient's Add Pt (the new patient's edit window, FormPatientEdit) and Add Many (FrmPatientAddAll).
use super::shell::Main;
use super::Outcome;
use cd_core::patient_add::family::{AddFamily, FamSave};
use cd_core::patient_add::{status_name, EditAsk, EditSave, PatientEdit};
use cd_core::setup_ins::{PlanFilter, PlanRow};
use cd_model::*;
use eframe::egui::{self, ComboBox, Id, RichText, TextEdit};

/// The windows' state.
#[derive(Default)]
pub struct State {
    pub edit: Option<PatientEdit>,
    pub ask: Option<(EditAsk, String)>,
    pub yes: Vec<EditAsk>,
    pub family: Option<AddFamily>,
    pub fam_ask: Option<(usize, String)>,
    pub fam_yes: Vec<usize>,
    /// The plan picker for insurance box 0 or 1, with its rows.
    pub pick_plan: Option<(usize, Vec<PlanRow>, Option<usize>)>,
    pub pick_referral: Option<(Vec<Referral>, Option<usize>)>,
}

fn text(ui: &mut egui::Ui, label: &str, v: &mut String, w: f32) -> bool {
    ui.label(label);
    let r = ui.add(TextEdit::singleline(v).desired_width(w));
    ui.end_row();
    r.changed()
}

fn combo<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, v: &mut T, items: &[(T, String)], w: f32) -> bool {
    let shown = items.iter().find(|i| i.0 == *v).map_or(String::new(), |i| i.1.clone());
    let mut changed = false;
    ComboBox::from_id_salt(id).width(w).selected_text(shown).show_ui(ui, |ui| {
        for (k, name) in items {
            changed |= ui.selectable_value(v, *k, name).changed();
        }
    });
    changed
}

const GENDERS: [(PatientGender, &str); 4] = [(PatientGender::Male, "Male"), (PatientGender::Female, "Female"), (PatientGender::Other, "Other"), (PatientGender::Unknown, "Unknown")];
const POSITIONS: [(PatientPosition, &str); 5] =
    [(PatientPosition::Single, "Single"), (PatientPosition::Married, "Married"), (PatientPosition::Child, "Child"), (PatientPosition::Widowed, "Widowed"), (PatientPosition::Divorced, "Divorced")];
const CONTACTS: [&str; 9] = ["None", "DoNotCall", "HmPhone", "WkPhone", "WirelessPh", "Email", "SeeNotes", "Mail", "TextMessage"];

impl Main {
    /// Add Pt: the new row, then its edit window over Select Patient.
    pub(super) fn add_pt_click(&mut self) -> Outcome<()> {
        let Some(find) = &self.find else { return Ok(()) };
        let (l, f, c, b, clinic) = (find.l_name.clone(), find.f_name.clone(), find.chart.clone(), find.birthdate.clone(), find.clinic);
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let e = self.session.add_pt_start(&l, &f, &c, &b, clinic).map_err(|e| e.0)?;
        self.patient_add.edit = Some(e);
        self.patient_add.yes.clear();
        Ok(())
    }

    /// Add Many: the Add Family window over Select Patient.
    pub(super) fn add_many_click(&mut self) -> Outcome<()> {
        let Some(find) = &self.find else { return Ok(()) };
        let (l, f, c, b) = (find.l_name.clone(), find.f_name.clone(), find.chart.clone(), find.birthdate.clone());
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        self.patient_add.family = Some(self.session.add_family_open(&l, &f, &c, &b).map_err(|e| e.0)?);
        self.patient_add.fam_yes.clear();
        Ok(())
    }

    /// The windows, each frame. Gives the patient to select when one was added.
    pub(super) fn patient_add_show(&mut self, ctx: &egui::Context) -> Outcome<Option<i64>> {
        if self.patient_add.edit.is_some() {
            return self.patient_edit_window(ctx);
        }
        if self.patient_add.family.is_some() {
            return self.add_family_window(ctx);
        }
        Ok(None)
    }

    fn patient_edit_window(&mut self, ctx: &egui::Context) -> Outcome<Option<i64>> {
        let st = &mut self.patient_add;
        let Some(e) = st.edit.as_mut() else { return Ok(None) };
        let mut save = false;
        let mut cancel = false;
        let mut answer: Option<bool> = None;
        let height = (ctx.content_rect().height() - 240.0).clamp(300.0, 640.0);
        egui::Modal::new(Id::unique("patient_edit")).show(ctx, |ui| {
            ui.set_width(940.0);
            ui.heading("Edit Patient Information");
            ui.label(format!("Patient Number {}", e.pat.pat_num));
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                ui.columns(3, |c| {
                    egui::Grid::new("pe_a").num_columns(2).spacing([8.0, 4.0]).show(&mut c[0], |ui| {
                        text(ui, "Last Name", &mut e.pat.l_name, 160.0);
                        text(ui, "First Name", &mut e.pat.f_name, 160.0);
                        text(ui, "Middle Initial", &mut e.pat.middle_i, 60.0);
                        text(ui, "Preferred Name", &mut e.pat.preferred, 160.0);
                        text(ui, "Title (Mr., etc.)", &mut e.pat.title, 60.0);
                        text(ui, "Salutation (Dear __)", &mut e.pat.salutation, 160.0);
                        ui.label("Status");
                        let items: Vec<(PatientStatus, String)> = e.lists.statuses.iter().map(|s| (*s, status_name(*s).to_string())).collect();
                        combo(ui, "pe_status", &mut e.pat.pat_status, &items, 150.0);
                        ui.end_row();
                        ui.label("Gender");
                        combo(ui, "pe_gender", &mut e.pat.gender, &GENDERS.map(|(g, n)| (g, n.to_string())), 150.0);
                        ui.end_row();
                        ui.label("Position");
                        combo(ui, "pe_pos", &mut e.pat.position, &POSITIONS.map(|(g, n)| (g, n.to_string())), 150.0);
                        ui.end_row();
                        text(ui, "Birthdate", &mut e.birthdate, 100.0);
                        text(ui, "SS#", &mut e.ssn, 120.0);
                        text(ui, "Medicaid ID", &mut e.pat.medicaid_id, 120.0);
                        text(ui, "Chart Number", &mut e.pat.chart_number, 120.0);
                        text(ui, "Ask To Arrive Early", &mut e.arrive_early, 50.0);
                        ui.label("Language");
                        let mut langs = vec![(0usize, "None".to_string())];
                        langs.extend(e.lists.languages.iter().enumerate().map(|(i, l)| (i + 1, l.1.clone())));
                        combo(ui, "pe_lang", &mut e.language, &langs, 150.0);
                        ui.end_row();
                        text(ui, "Date First Visit", &mut e.first_visit, 100.0);
                        text(ui, "Date Time Deceased", &mut e.deceased, 140.0);
                    });
                    egui::Grid::new("pe_b").num_columns(2).spacing([8.0, 4.0]).show(&mut c[1], |ui| {
                        text(ui, "Address", &mut e.pat.address, 170.0);
                        text(ui, "Address2", &mut e.pat.address2, 170.0);
                        text(ui, "City", &mut e.pat.city, 170.0);
                        text(ui, "ST", &mut e.pat.state, 60.0);
                        text(ui, "Zip", &mut e.pat.zip, 90.0);
                        if e.lists.country_visible {
                            text(ui, "Country", &mut e.pat.country, 120.0);
                        }
                        text(ui, "Home Phone", &mut e.pat.hm_phone, 120.0);
                        text(ui, "Work Phone", &mut e.pat.wk_phone, 120.0);
                        text(ui, "Wireless Phone", &mut e.pat.wireless_phone, 120.0);
                        ui.label("Text OK");
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut e.txt_yes, "Y").changed() && e.txt_yes {
                                e.txt_no = false;
                            }
                            if ui.checkbox(&mut e.txt_no, "N").changed() && e.txt_no {
                                e.txt_yes = false;
                            }
                        });
                        ui.end_row();
                        text(ui, "E-mail", &mut e.pat.email, 170.0);
                        ui.label("Address and Phone Notes");
                        ui.add(TextEdit::multiline(&mut e.pat.addr_note).desired_rows(2).desired_width(170.0));
                        ui.end_row();
                        ui.label("Same for entire family");
                        ui.vertical(|ui| {
                            ui.checkbox(&mut e.same_address, "Address and Phone");
                            ui.checkbox(&mut e.same_notes, "Address and Phone Notes");
                            ui.checkbox(&mut e.same_email_phone, "E-mail, Wireless Phone, Work Phone");
                            ui.checkbox(&mut e.same_bill_prov, "Billing / Provider");
                            ui.checkbox(&mut e.same_arrive_early, "Ask To Arrive Early");
                        });
                        ui.end_row();
                        text(ui, "ICE Name", &mut e.note.ice_name, 150.0);
                        text(ui, "ICE Phone", &mut e.note.ice_phone, 120.0);
                    });
                    egui::Grid::new("pe_c").num_columns(2).spacing([8.0, 4.0]).show(&mut c[2], |ui| {
                        ui.label("Primary Provider");
                        let mut provs = e.lists.providers.clone();
                        if e.pat.pri_prov == 0 {
                            provs.insert(0, (0, "Select Provider".into()));
                        }
                        ui.add_enabled_ui(e.lists.can_edit_pri_prov, |ui| combo(ui, "pe_pri", &mut e.pat.pri_prov, &provs, 170.0));
                        ui.end_row();
                        ui.label("Secondary Provider");
                        let mut secs = vec![(0, "None".to_string())];
                        secs.extend(e.lists.providers.iter().cloned());
                        combo(ui, "pe_sec", &mut e.pat.sec_prov, &secs, 170.0);
                        ui.end_row();
                        ui.label("Fee Schedule");
                        combo(ui, "pe_fee", &mut e.pat.fee_sched, &e.lists.fee_scheds.clone(), 170.0);
                        ui.end_row();
                        ui.label("Billing Type");
                        ui.add_enabled_ui(e.lists.can_edit_billing, |ui| combo(ui, "pe_bill", &mut e.pat.billing_type, &e.lists.billing_types.clone(), 170.0));
                        ui.end_row();
                        if e.lists.clinics_enabled {
                            ui.label("Clinic");
                            let mut cl = vec![(0, "Unassigned".to_string())];
                            cl.extend(e.lists.clinics.iter().cloned());
                            combo(ui, "pe_clinic", &mut e.pat.clinic_num, &cl, 170.0);
                            ui.end_row();
                        }
                        text(ui, "Credit Type", &mut e.pat.credit_type, 40.0);
                        text(ui, "Employer", &mut e.employer, 170.0);
                        ui.label("Student Status");
                        ui.horizontal(|ui| {
                            for (k, n) in [("N", "Non"), ("F", "Full"), ("P", "Part")] {
                                let on = e.pat.student_status == k || (k == "N" && e.pat.student_status.is_empty());
                                if ui.radio(on, n).clicked() {
                                    e.pat.student_status = k.into();
                                }
                            }
                        });
                        ui.end_row();
                        text(ui, "School", &mut e.pat.school_name, 170.0);
                        for (id, label, v) in [("pe_contact", "Contact Method", &mut e.pat.prefer_contact_method), ("pe_confirm", "Confirm Method", &mut e.pat.prefer_confirm_method), ("pe_recall", "Recall Method", &mut e.pat.prefer_recall_method)] {
                            ui.label(label);
                            combo(ui, id, v, &CONTACTS.iter().enumerate().map(|(i, n)| (ContactMethod(i as i64), n.to_string())).collect::<Vec<_>>(), 140.0);
                            ui.end_row();
                        }
                        ui.label("Exclude from E-Comm");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut e.opt_out_text, "Text");
                            ui.checkbox(&mut e.opt_out_email, "Email");
                        });
                        ui.end_row();
                        ui.label("Specialty");
                        let mut sp = vec![(0, "Unspecified".to_string())];
                        sp.extend(e.lists.specialties.iter().cloned());
                        combo(ui, "pe_spec", &mut e.specialty, &sp, 170.0);
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut e.restrict_sched, "Restrict scheduling");
                        ui.end_row();
                        if !e.lists.hide_public_health {
                            text(ui, "County", &mut e.pat.county, 150.0);
                            ui.label("Grade Level");
                            let grades: Vec<(PatientGrade, String)> = (0..=16).map(|i| (PatientGrade(i), PatientGrade(i).name().to_string())).collect();
                            combo(ui, "pe_grade", &mut e.pat.grade_level, &grades, 140.0);
                            ui.end_row();
                            ui.label("Treatment Urgency");
                            let urg: Vec<(TreatmentUrgency, String)> = (0..=3).map(|i| (TreatmentUrgency(i), TreatmentUrgency(i).name().to_string())).collect();
                            combo(ui, "pe_urg", &mut e.pat.urgency, &urg, 140.0);
                            ui.end_row();
                        }
                        if !e.lists.hide_hospitals {
                            text(ui, "Ward", &mut e.pat.ward, 100.0);
                            text(ui, "Date Admitted", &mut e.admit_date, 100.0);
                            text(ui, "Discharge Date", &mut e.discharge_date, 100.0);
                        }
                    });
                });
            });
            ui.separator();
            if let Some((_, q)) = &st.ask {
                ui.label(RichText::new(q).strong());
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            }
        });
        if let Some(a) = answer {
            let (q, _) = st.ask.take().unwrap();
            if !a {
                return Ok(None);
            }
            st.yes.push(q);
            save = true;
        }
        if cancel {
            let e = st.edit.take().unwrap();
            self.session.patient_edit_cancel(&e).map_err(|e| e.0)?;
            return Ok(None);
        }
        if !save {
            return Ok(None);
        }
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let yes = self.patient_add.yes.clone();
        let e = self.patient_add.edit.as_mut().unwrap();
        match self.session.patient_edit_save(e, &yes).map_err(|e| e.0)? {
            EditSave::Ask(q, text) => {
                self.patient_add.ask = Some((q, text));
                Ok(None)
            }
            EditSave::Saved => {
                let n = e.pat.pat_num;
                self.patient_add.edit = None;
                self.session.patient_added(n).map_err(|e| e.0)?;
                Ok(Some(n))
            }
        }
    }

    fn add_family_window(&mut self, ctx: &egui::Context) -> Outcome<Option<i64>> {
        let mut save = false;
        let mut cancel = false;
        let mut answer: Option<bool> = None;
        let mut pick: Option<usize> = None;
        let mut pick_ref = false;
        let height = (ctx.content_rect().height() - 260.0).clamp(300.0, 640.0);
        let st = &mut self.patient_add;
        let Some(f) = st.family.as_mut() else { return Ok(None) };
        egui::Modal::new(Id::unique("add_family")).show(ctx, |ui| {
            ui.set_width(1100.0);
            ui.heading("Add Family");
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                let pri_items: Vec<(usize, String)> = f.pri_prov_items().into_iter().enumerate().collect();
                let mut sec_items = vec![(0usize, "none".to_string())];
                sec_items.extend(f.providers.iter().enumerate().map(|(i, p)| (i + 1, p.1.clone())));
                let statuses: Vec<(usize, String)> = f.statuses.iter().enumerate().map(|(i, s)| (i, status_name(*s).to_string())).collect();
                let bills: Vec<(Option<usize>, String)> = f.billing_types.iter().enumerate().map(|(i, b)| (Some(i), b.1.clone())).collect();
                egui::Grid::new("af_members").num_columns(6).spacing([8.0, 3.0]).show(ui, |ui| {
                    ui.label("");
                    for h in ["Guarantor", "Patient 2", "Child 1", "Child 2", "Child 3"] {
                        ui.label(RichText::new(h).strong());
                    }
                    ui.end_row();
                    let rows = ["Last Name", "First Name", "Birthdate", "Gender", "Position", "Primary Provider", "Secondary Provider", "SS#", "Email", "Wireless Ph", "Text OK", "Status", "Billing Type", "Insurance 1", "Insurance 2"];
                    for (r, label) in rows.iter().enumerate() {
                        ui.label(*label);
                        for i in 0..5 {
                            let id = format!("af_{r}_{i}");
                            match r {
                                0 => {
                                    if ui.add(TextEdit::singleline(&mut f.m[i].l_name).desired_width(140.0)).changed() {
                                        f.l_name_changed(i);
                                    }
                                }
                                1 => {
                                    if ui.add(TextEdit::singleline(&mut f.m[i].f_name).desired_width(140.0)).changed() {
                                        f.f_name_changed(i);
                                    }
                                }
                                2 => {
                                    ui.add(TextEdit::singleline(&mut f.m[i].birthdate).desired_width(140.0));
                                }
                                3 => {
                                    let mut g = f.m[i].gender;
                                    let items: Vec<(Option<PatientGender>, String)> = GENDERS.iter().map(|(g, n)| (Some(*g), n.to_string())).collect();
                                    combo(ui, &id, &mut g, &items, 130.0);
                                    f.m[i].gender = g;
                                }
                                4 => {
                                    if i < 2 {
                                        combo(ui, &id, &mut f.m[i].position, &POSITIONS.map(|(g, n)| (g, n.to_string())), 130.0);
                                    } else {
                                        ui.label("Child");
                                    }
                                }
                                5 => {
                                    if combo(ui, &id, &mut f.m[i].pri_prov, &pri_items, 130.0) && i == 0 {
                                        f.pri_prov1_changed();
                                    }
                                }
                                6 => {
                                    if combo(ui, &id, &mut f.m[i].sec_prov, &sec_items, 130.0) && i == 0 {
                                        f.sec_prov1_changed();
                                    }
                                }
                                7 => {
                                    ui.add(TextEdit::singleline(&mut f.m[i].ssn).desired_width(140.0));
                                }
                                8 => {
                                    if ui.add(TextEdit::singleline(&mut f.m[i].email).desired_width(140.0)).changed() && i == 0 {
                                        f.email1_changed();
                                    }
                                }
                                9 => {
                                    if ui.add(TextEdit::singleline(&mut f.m[i].wireless).desired_width(140.0)).changed() && i == 0 {
                                        f.wireless1_changed();
                                    }
                                }
                                10 => {
                                    ui.horizontal(|ui| {
                                        let m = &mut f.m[i];
                                        if ui.checkbox(&mut m.txt_yes, "Y").changed() && m.txt_yes {
                                            m.txt_no = false;
                                        }
                                        if ui.checkbox(&mut m.txt_no, "N").changed() && m.txt_no {
                                            m.txt_yes = false;
                                        }
                                    });
                                }
                                11 => {
                                    combo(ui, &id, &mut f.m[i].status, &statuses, 130.0);
                                }
                                12 => {
                                    if combo(ui, &id, &mut f.m[i].billing, &bills, 130.0) && i == 0 {
                                        f.billing1_changed();
                                    }
                                }
                                13 => {
                                    if ui.checkbox(&mut f.m[i].ins1, "").changed() && i == 0 {
                                        f.ins_check1(0);
                                    }
                                }
                                _ => {
                                    if ui.checkbox(&mut f.m[i].ins2, "").changed() && i == 0 {
                                        f.ins_check1(1);
                                    }
                                }
                            }
                        }
                        ui.end_row();
                    }
                });
                ui.separator();
                ui.columns(3, |c| {
                    egui::Grid::new("af_addr").num_columns(2).spacing([8.0, 4.0]).show(&mut c[0], |ui| {
                        text(ui, "Home Phone", &mut f.hm_phone, 150.0);
                        text(ui, "Address", &mut f.address, 180.0);
                        text(ui, "Address2", &mut f.address2, 180.0);
                        text(ui, "City", &mut f.city, 180.0);
                        text(ui, "ST", &mut f.state, 60.0);
                        text(ui, "Zip", &mut f.zip, 90.0);
                        if f.country_visible {
                            text(ui, "Country", &mut f.country, 120.0);
                        }
                        ui.label("Address and Phone Notes");
                        ui.add(TextEdit::multiline(&mut f.addr_note).desired_rows(2).desired_width(180.0));
                        ui.end_row();
                        ui.label("Referred From");
                        ui.horizontal(|ui| {
                            let name = f.referral.as_ref().map_or(String::new(), |r| format!("{}, {}", r.l_name, r.f_name));
                            ui.label(name);
                            if ui.add_enabled(f.can_add_referral, egui::Button::new("...")).clicked() {
                                pick_ref = true;
                            }
                            if ui.add_enabled(f.can_add_referral, egui::Button::new("Clear")).clicked() {
                                f.referral = None;
                            }
                        });
                        ui.end_row();
                    });
                    let subs: Vec<(usize, String)> = f.subscriber_items().into_iter().enumerate().collect();
                    for k in 0..2 {
                        egui::Grid::new(format!("af_ins{k}")).num_columns(2).spacing([8.0, 4.0]).show(&mut c[k + 1], |ui| {
                            ui.label(RichText::new(format!("Insurance {}", k + 1)).strong());
                            if ui.add_enabled(f.can_edit_ins, egui::Button::new("Pick From List")).clicked() {
                                pick = Some(k);
                            }
                            ui.end_row();
                            ui.label("Subscriber");
                            combo(ui, &format!("af_sub{k}"), &mut f.ins[k].subscriber, &subs, 170.0);
                            ui.end_row();
                            text(ui, "Subscriber ID", &mut f.ins[k].subscriber_id, 150.0);
                            ui.add_enabled_ui(f.can_edit_ins, |ui| {
                                ui.label("");
                            });
                            ui.end_row();
                            let b = &mut f.ins[k];
                            text(ui, "Employer", &mut b.employer, 170.0);
                            text(ui, "Carrier", &mut b.carrier, 170.0);
                            text(ui, "Phone", &mut b.phone, 130.0);
                            text(ui, "Group Name", &mut b.group_name, 170.0);
                            text(ui, "Group Num", &mut b.group_num, 130.0);
                        });
                    }
                });
            });
            ui.separator();
            if let Some((_, q)) = &st.fam_ask {
                ui.label(RichText::new(format!("Potential Duplicate Patient: {q}")).strong());
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            }
        });
        if let Some(k) = pick {
            let filter = PlanFilter { employer: f.ins[k].employer.clone(), carrier: f.ins[k].carrier.clone(), ..Default::default() };
            let rows = self.session.ins_plans_list(&filter).map_err(|e| e.0)?;
            self.patient_add.pick_plan = Some((k, rows, None));
        }
        if pick_ref {
            let rows = self.session.add_family_referrals().map_err(|e| e.0)?;
            self.patient_add.pick_referral = Some((rows, None));
        }
        self.add_family_pickers(ctx)?;
        let st = &mut self.patient_add;
        if let Some(a) = answer {
            let (i, _) = st.fam_ask.take().unwrap();
            if !a {
                return Ok(None);
            }
            st.fam_yes.push(i);
            save = true;
        }
        if cancel {
            st.family = None;
            return Ok(None);
        }
        if !save {
            return Ok(None);
        }
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let yes = self.patient_add.fam_yes.clone();
        let f = self.patient_add.family.as_mut().unwrap();
        match self.session.add_family_save(f, &yes).map_err(|e| e.0)? {
            FamSave::Duplicate(i, q) => {
                self.patient_add.fam_ask = Some((i, q));
                Ok(None)
            }
            FamSave::Saved(n) => {
                self.patient_add.family = None;
                self.info = Some("Done".into());
                Ok(Some(n))
            }
        }
    }

    /// FrmInsPlanSelect and the referral list, over Add Family.
    fn add_family_pickers(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let mut chosen_plan: Option<(usize, i64)> = None;
        let mut close_plan = false;
        if let Some((k, rows, sel)) = &mut self.patient_add.pick_plan {
            egui::Modal::new(Id::unique("af_plan_pick")).show(ctx, |ui| {
                ui.set_width(900.0);
                ui.heading("Insurance Plans");
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    egui::Grid::new("af_plans").striped(true).num_columns(5).show(ui, |ui| {
                        for h in ["Employer", "Carrier", "Phone", "Group#", "Group Name"] {
                            ui.label(RichText::new(h).strong());
                        }
                        ui.end_row();
                        for (i, r) in rows.iter().enumerate() {
                            let on = *sel == Some(i);
                            let cells = [0usize, 1, 2, 7, 8].map(|c| r.cells.get(c).cloned().unwrap_or_default());
                            let resp = ui.selectable_label(on, &cells[0]);
                            if resp.clicked() {
                                *sel = Some(i);
                            }
                            if resp.double_clicked() {
                                chosen_plan = Some((*k, r.plan_num));
                            }
                            for c in &cells[1..] {
                                ui.label(c);
                            }
                            ui.end_row();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        if let Some(i) = *sel {
                            chosen_plan = Some((*k, rows[i].plan_num));
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        close_plan = true;
                    }
                });
            });
        }
        if close_plan {
            self.patient_add.pick_plan = None;
        }
        if let Some((k, num)) = chosen_plan {
            self.patient_add.pick_plan = None;
            if let Some(f) = self.patient_add.family.as_mut() {
                self.session.add_family_pick_plan(f, k, num).map_err(|e| e.0)?;
            }
        }
        let mut chosen_ref: Option<Referral> = None;
        let mut close_ref = false;
        if let Some((rows, sel)) = &mut self.patient_add.pick_referral {
            egui::Modal::new(Id::unique("af_ref_pick")).show(ctx, |ui| {
                ui.set_width(520.0);
                ui.heading("Select Referral");
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    for (i, r) in rows.iter().enumerate() {
                        let resp = ui.selectable_label(*sel == Some(i), format!("{}, {} {}", r.l_name, r.f_name, r.title));
                        if resp.clicked() {
                            *sel = Some(i);
                        }
                        if resp.double_clicked() {
                            chosen_ref = Some(r.clone());
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        if let Some(i) = *sel {
                            chosen_ref = Some(rows[i].clone());
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        close_ref = true;
                    }
                });
            });
        }
        if close_ref {
            self.patient_add.pick_referral = None;
        }
        if let Some(r) = chosen_ref {
            self.patient_add.pick_referral = None;
            if let Some(f) = self.patient_add.family.as_mut() {
                f.referral = Some(r);
            }
        }
        Ok(())
    }
}
