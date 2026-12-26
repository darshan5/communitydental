//! Select Patient's Add Pt (the new patient's edit window, FormPatientEdit) and Add Many (FrmPatientAddAll).
use super::shell::Main;
use super::Outcome;
use cd_core::patient_add::family::{AddFamily, FamSave};
use cd_core::patient_add::existing::{relationship_names, GuardianEdit};
use cd_core::patient_add::health::{self, RaceWindow, TreeNode};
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
    /// The edit window's guardian window, and whether its family member list is open.
    pub guardian: Option<GuardianEdit>,
    pub guardian_pick: bool,
    /// "Replace existing relationships with default relationships for entire family?"
    pub defaults_ask: bool,
    /// "Is the referral source an existing patient?"
    pub referral_ask: bool,
    /// The referral list the edit window's Referred From picks from.
    pub edit_referrals: Option<(Vec<Referral>, Option<usize>)>,
    /// A message shown over the edit window.
    pub edit_msg: Option<String>,
    /// The public health tab's windows: races and ethnicities (with the selected tree nodes and grid rows), the
    /// responsible party's family member list, the site list.
    pub race_win: Option<RaceWin>,
    pub resp_pick: bool,
    pub site_pick: Option<(Vec<Site>, Option<usize>)>,
    /// Referred From with a patient as the source: the patient search, then the referral window.
    pub ref_pat_pick: Option<(String, Vec<(i64, String)>, Option<usize>)>,
    pub ref_edit: Option<cd_core::referrals::ReferralEdit>,
    pub ref_same_ask: bool,
    /// The last patient the edit window saved (for windows that open it and read its result: the screening group's
    /// patient list).
    pub saved_pat: Option<i64>,
    /// The Family module's Add: the window's patient whose family the new member joins after OK.
    pub family_add_from: Option<i64>,
}

/// FrmPatientRaceEthnicity on screen.
pub struct RaceWin {
    pub w: RaceWindow,
    pub race_tree: Option<usize>,
    pub eth_tree: Option<usize>,
    pub race_rows: Vec<usize>,
    pub eth_rows: Vec<usize>,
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

    /// A double-click in the Family module (the family list, or a patient information row that isn't a referral or
    /// other link): the edit window for the current patient.
    pub(super) fn patient_edit_existing(&mut self, pat_num: i64, check_terminal: bool) -> Outcome<()> {
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let e = self.session.patient_edit_open_existing(pat_num, check_terminal).map_err(|e| e.0)?;
        self.patient_add.edit = Some(e);
        self.patient_add.yes.clear();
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
        if self.patient_add.guardian.is_some() {
            return self.guardian_window(ctx).map(|_| None);
        }
        if self.patient_add.edit_referrals.is_some() {
            return self.edit_referral_window(ctx).map(|_| None);
        }
        if self.patient_add.race_win.is_some() || self.patient_add.resp_pick || self.patient_add.site_pick.is_some() || self.patient_add.ref_pat_pick.is_some() || self.patient_add.ref_edit.is_some() {
            return self.public_health_windows(ctx).map(|_| None);
        }
        let mut pick_race = false;
        let mut pick_resp = false;
        let mut clear_resp = false;
        let mut pick_site = false;
        let st = &mut self.patient_add;
        let Some(e) = st.edit.as_mut() else { return Ok(None) };
        let mut save = false;
        let mut cancel = false;
        let mut answer: Option<bool> = None;
        let mut view_ssn = false;
        let mut view_birth = false;
        let mut add_guardian = false;
        let mut edit_guardian: Option<usize> = None;
        let mut defaults = false;
        let mut defaults_answer: Option<bool> = None;
        let mut referred_from = false;
        let mut referral_answer: Option<bool> = None;
        let mut msg_ok = false;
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
                        if e.pronoun_visible {
                            ui.label("Preferred Pronoun");
                            let items: Vec<(PronounPreferred, String)> = (0..=3).map(|i| (PronounPreferred(i), PronounPreferred(i).name().to_string())).collect();
                            combo(ui, "pe_pronoun", &mut e.note.pronoun, &items, 150.0);
                            ui.end_row();
                        }
                        ui.label("Birthdate");
                        ui.horizontal(|ui| {
                            if e.birth_masked {
                                ui.add_enabled(false, TextEdit::singleline(&mut e.birth_mask_text.clone()).desired_width(100.0));
                            } else {
                                ui.add(TextEdit::singleline(&mut e.birthdate).desired_width(100.0));
                            }
                            if e.birth_masked && e.birth_view_visible && ui.button("View").clicked() {
                                view_birth = true;
                            }
                        });
                        ui.end_row();
                        ui.label("SS#");
                        ui.horizontal(|ui| {
                            ui.add_enabled(!e.ssn_read_only, TextEdit::singleline(&mut e.ssn).desired_width(120.0));
                            if e.ssn_view_visible && e.ssn_read_only && ui.button("View").clicked() {
                                view_ssn = true;
                            }
                        });
                        ui.end_row();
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
                            if e.super_visible {
                                ui.checkbox(&mut e.same_address_super, "Same for entire super family");
                            }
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
                        ui.add_enabled_ui(e.can_restrict, |ui| ui.checkbox(&mut e.restrict_sched, "Restrict scheduling"));
                        ui.end_row();
                        if e.super_billing_visible {
                            ui.label("");
                            ui.add_enabled_ui(e.lists.can_edit_billing, |ui| ui.checkbox(&mut e.pat.has_super_billing, "Included in Super Family Billing"));
                            ui.end_row();
                        }
                        ui.label("Referred From");
                        ui.horizontal(|ui| {
                            ui.add_enabled(false, TextEdit::singleline(&mut e.referred_from.clone()).desired_width(140.0));
                            if ui.add_enabled(e.can_save, egui::Button::new("...")).clicked() {
                                referred_from = true;
                            }
                        });
                        ui.end_row();
                        ui.label("Family Relationships");
                        ui.vertical(|ui| {
                            egui::ScrollArea::vertical().id_salt("pe_guardians").max_height(70.0).show(ui, |ui| {
                                for (i, line) in e.guardian_lines.iter().enumerate() {
                                    if ui.selectable_label(false, line).double_clicked() {
                                        edit_guardian = Some(i);
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                if ui.button("Add").clicked() {
                                    add_guardian = true;
                                }
                                if ui.button("Defaults").clicked() {
                                    defaults = true;
                                }
                            });
                        });
                        ui.end_row();
                        if !e.lists.hide_public_health {
                            ui.label("Race");
                            ui.horizontal(|ui| {
                                ui.add_enabled(false, TextEdit::singleline(&mut health::race_description(&e.races)).desired_width(130.0));
                                if e.race_window_on && ui.button("...").clicked() {
                                    pick_race = true;
                                }
                            });
                            ui.end_row();
                            ui.label("Ethnicity");
                            ui.add_enabled(false, TextEdit::singleline(&mut health::ethnicity_description(&e.races)).desired_width(150.0));
                            ui.end_row();
                            ui.label("Sexual Orientation");
                            sogi_combo(ui, "pe_sexor", &mut e.sex_orientation, &health::SEX_ORIENTATIONS);
                            ui.end_row();
                            if e.sex_orientation == Some(health::SEX_ORIENTATION_OTHER) {
                                text(ui, "Please specify", &mut e.sex_orientation_note, 150.0);
                            }
                            ui.label("Gender Identity");
                            sogi_combo(ui, "pe_gender_id", &mut e.gender_identity, &health::GENDER_IDS);
                            ui.end_row();
                            if e.gender_identity == Some(health::GENDER_ID_OTHER) {
                                text(ui, "Please specify", &mut e.gender_identity_note, 150.0);
                            }
                            ui.label("Site (or Grade School)");
                            ui.horizontal(|ui| {
                                ui.add(TextEdit::singleline(&mut e.site).desired_width(130.0));
                                if ui.button("...").clicked() {
                                    pick_site = true;
                                }
                            });
                            ui.end_row();
                            ui.label("Responsible Party");
                            ui.horizontal(|ui| {
                                ui.add_enabled(false, TextEdit::singleline(&mut e.resp_party_name.clone()).desired_width(110.0));
                                if ui.button("...").clicked() {
                                    pick_resp = true;
                                }
                                if ui.button("Clear").clicked() {
                                    clear_resp = true;
                                }
                            });
                            ui.end_row();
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
            if let Some(m) = &st.edit_msg {
                ui.label(RichText::new(m).strong());
                if ui.button("OK").clicked() {
                    msg_ok = true;
                }
            } else if st.defaults_ask {
                ui.label(RichText::new("Replace existing relationships with default relationships for entire family?").strong());
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        defaults_answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        defaults_answer = Some(false);
                    }
                });
            } else if st.referral_ask {
                ui.label(RichText::new("Is the referral source an existing patient?").strong());
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        referral_answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        referral_answer = Some(false);
                    }
                });
            } else if let Some((q, text)) = &st.ask {
                let (y, n) = if *q == EditAsk::DeleteFuture { ("Yes", "No") } else { ("OK", "Cancel") };
                ui.label(RichText::new(text).strong());
                ui.horizontal(|ui| {
                    if ui.button(y).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(n).clicked() {
                        answer = Some(false);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    if ui.add_enabled(e.can_save, egui::Button::new("Save")).clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            }
        });
        if msg_ok {
            st.edit_msg = None;
        }
        if view_ssn {
            self.session.patient_edit_view_ssn(e).map_err(|e| e.0)?;
        }
        if view_birth {
            self.session.patient_edit_view_birthdate(e).map_err(|e| e.0)?;
        }
        if pick_race {
            let w = self.session.race_window_open(&e.races).map_err(|e| e.0)?;
            st.race_win = Some(RaceWin { w, race_tree: None, eth_tree: None, race_rows: vec![], eth_rows: vec![] });
            return Ok(None);
        }
        if pick_resp {
            st.resp_pick = true;
            return Ok(None);
        }
        if clear_resp {
            self.session.patient_edit_clear_resp_party(e);
        }
        if pick_site {
            let sites = self.session.patient_edit_sites().map_err(|e| e.0)?;
            let sel = sites.iter().position(|x| x.site_num == e.pat.site_num);
            st.site_pick = Some((sites, sel));
            return Ok(None);
        }
        if add_guardian || edit_guardian.is_some() {
            st.guardian = Some(self.session.guardian_edit_open(e, edit_guardian).map_err(|e| e.0)?);
            st.guardian_pick = false;
            return Ok(None);
        }
        if defaults {
            if self.session.guardians_exist_for_family(e.pat.guarantor).map_err(|e| e.0)? {
                st.defaults_ask = true;
            } else {
                defaults_answer = Some(true);
            }
        }
        if let Some(a) = defaults_answer {
            st.defaults_ask = false;
            if a {
                if let Some(m) = self.session.guardian_defaults(e).map_err(|e| e.0)? {
                    st.edit_msg = Some(m);
                }
            }
        }
        if referred_from {
            self.session.require(EnumPermType::RefAttachAdd).map_err(|e| e.0)?;
            st.referral_ask = true;
        }
        if let Some(a) = referral_answer {
            st.referral_ask = false;
            if a {
                st.ref_pat_pick = Some((String::new(), vec![], None));
            } else {
                let rows = self.session.add_family_referrals().map_err(|e| e.0)?;
                st.edit_referrals = Some((rows, None));
            }
            return Ok(None);
        }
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
            // The Family module's Add: the module filled again for its patient.
            if self.patient_add.family_add_from.take().is_some() {
                self.family = None;
            }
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
                let is_new = e.is_new;
                self.patient_add.edit = None;
                self.patient_add.saved_pat = Some(n);
                if !is_new {
                    // GlobalFormOpenDental.PatientSelected and the module filled again.
                    if let Some(p) = self.session.db.select_one::<Patient>(n).map_err(|e| e.to_string())? {
                        self.select_patient(p)?;
                    }
                    return Ok(None);
                }
                if let Some(cur) = self.patient_add.family_add_from.take() {
                    // Joins the family once kept; then picked, as GlobalFormOpenDental.PatientSelected.
                    self.session.family_add_finish(n, cur).map_err(|e| e.0)?;
                }
                self.session.patient_added(n).map_err(|e| e.0)?;
                Ok(Some(n))
            }
        }
    }

    /// FrmGuardianEdit over the edit window, with FrmFamilyMemberSelect for Pick.
    fn guardian_window(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.patient_add;
        let (Some(w), Some(e)) = (st.guardian.as_mut(), st.edit.as_mut()) else { return Ok(()) };
        let (mut save, mut cancel, mut delete) = (false, false, false);
        let mut picked: Option<i64> = None;
        let names = relationship_names();
        egui::Modal::new(Id::unique("guardian_edit")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Family Relationship");
            if st.guardian_pick {
                ui.label("Select Family Member");
                for p in &e.family {
                    if ui.selectable_label(false, format!("{}, {}", p.l_name, p.f_name)).double_clicked() {
                        picked = Some(p.pat_num);
                    }
                }
                if ui.button("Cancel").clicked() {
                    st.guardian_pick = false;
                }
                return;
            }
            egui::Grid::new("ge").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                ui.label("Patient");
                ui.label(&w.patient);
                ui.end_row();
                ui.label("Family Member");
                ui.horizontal(|ui| {
                    ui.label(&w.member);
                    if ui.button("Pick").clicked() {
                        st.guardian_pick = true;
                    }
                });
                ui.end_row();
                ui.label("Relationship");
                let shown = w.relationship.map(|i| names[i]).unwrap_or("");
                ComboBox::from_id_salt("ge_rel").width(180.0).selected_text(shown).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        if ui.selectable_label(w.relationship == Some(i), *n).clicked() {
                            w.relationship = Some(i);
                        }
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut w.is_guardian, "Is Guardian");
                ui.end_row();
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Delete").clicked() {
                    delete = true;
                }
                if ui.button("Save").clicked() {
                    save = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if let Some(n) = picked {
            st.guardian_pick = false;
            self.session.guardian_pick(e, w, n).map_err(|e| e.0)?;
        }
        if save {
            self.session.guardian_save(e, w).map_err(|e| e.0)?;
            st.guardian = None;
        } else if delete {
            self.session.guardian_delete(e, w).map_err(|e| e.0)?;
            st.guardian = None;
        } else if cancel {
            st.guardian = None;
        }
        Ok(())
    }

    /// FrmReferralSelect (doctors and others) for the edit window's Referred From.
    fn edit_referral_window(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.patient_add;
        let Some((rows, sel)) = st.edit_referrals.as_mut() else { return Ok(()) };
        let (mut ok, mut cancel) = (false, false);
        egui::Modal::new(Id::unique("pe_referrals")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("Select Referral");
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (i, r) in rows.iter().enumerate() {
                    let r_ = ui.selectable_label(*sel == Some(i), format!("{}, {}", r.l_name, r.f_name));
                    if r_.clicked() {
                        *sel = Some(i);
                    }
                    if r_.double_clicked() {
                        ok = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    ok = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if ok {
            let Some(i) = *sel else {
                st.edit_msg = Some("Please select a referral first.".into());
                st.edit_referrals = None;
                return Ok(());
            };
            let num = rows[i].referral_num;
            st.edit_referrals = None;
            if let Some(e) = st.edit.as_mut() {
                self.session.patient_edit_attach_referral(e, num).map_err(|e| e.0)?;
            }
        } else if cancel {
            st.edit_referrals = None;
            if let Some(e) = st.edit.as_mut() {
                self.session.patient_edit_fill_referrals(e).map_err(|e| e.0)?;
            }
        }
        Ok(())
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

/// A SOGI combo: blank while nothing is picked, as 24.3's combo starts when the stored code isn't one of its items.
fn sogi_combo(ui: &mut egui::Ui, id: &str, v: &mut Option<usize>, items: &[(&str, &str)]) {
    let shown = v.and_then(|i| items.get(i)).map_or("", |x| x.0).to_string();
    ComboBox::from_id_salt(id).width(150.0).selected_text(shown).show_ui(ui, |ui| {
        for (i, (name, _)) in items.iter().enumerate() {
            if ui.selectable_label(*v == Some(i), *name).clicked() {
                *v = Some(i);
            }
        }
    });
}

/// One level of the race or ethnicity tree.
fn tree_nodes(ui: &mut egui::Ui, nodes: &[TreeNode], sel: &mut Option<usize>, dbl: &mut Option<usize>, id: &str) {
    for n in nodes {
        if n.children.is_empty() {
            let r = ui.selectable_label(*sel == Some(n.index), &n.text);
            if r.clicked() {
                *sel = Some(n.index);
            }
            if r.double_clicked() {
                *dbl = Some(n.index);
            }
        } else {
            egui::CollapsingHeader::new(&n.text).id_salt(format!("{id}_{}", n.index)).default_open(false).show(ui, |ui| {
                if ui.selectable_label(*sel == Some(n.index), "(this group)").clicked() {
                    *sel = Some(n.index);
                }
                tree_nodes(ui, &n.children, sel, dbl, id);
            });
        }
    }
}

fn race_grid(ui: &mut egui::Ui, id: &str, list: &[Cdcrec], sel: &mut Vec<usize>) {
    egui::ScrollArea::vertical().id_salt(id).max_height(140.0).show(ui, |ui| {
        egui::Grid::new(id).striped(true).num_columns(2).show(ui, |ui| {
            ui.strong("CDCREC Code");
            ui.strong("Description");
            ui.end_row();
            for (i, row) in health::race_grid_rows(list).iter().enumerate() {
                let on = sel.contains(&i);
                if ui.selectable_label(on, &row[0]).clicked() | ui.selectable_label(on, &row[1]).clicked() {
                    if on {
                        sel.retain(|x| *x != i);
                    } else {
                        sel.push(i);
                    }
                }
                ui.end_row();
            }
        });
    });
}

impl Main {
    /// The public health tab's windows and Referred From's patient path.
    fn public_health_windows(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.patient_add;
        let Some(e) = st.edit.as_mut() else { return Ok(()) };
        if let Some(m) = st.edit_msg.clone() {
            egui::Modal::new(Id::unique("pe_ph_msg")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(m);
                if ui.button("OK").clicked() {
                    st.edit_msg = None;
                }
            });
            return Ok(());
        }
        if let Some(rw) = st.race_win.as_mut() {
            let (mut left, mut right, mut save, mut cancel) = (false, false, false, false);
            let (mut dbl_race, mut dbl_eth) = (None, None);
            let race_tree = health::race_tree(&rw.w.race_all);
            let eth_tree = health::race_tree(&rw.w.eth_all);
            egui::Modal::new(Id::unique("pe_race_win")).show(ctx, |ui| {
                ui.set_width(760.0);
                ui.heading("Race and Ethnicity");
                if rw.w.need_codes {
                    ui.label(RichText::new("CDCREC codes need to be imported (Setup | Chart | EHR, Code System Importer: not built in this program).").weak());
                }
                ui.columns(3, |c| {
                    c[0].strong("Race");
                    race_grid(&mut c[0], "pe_race_grid", &rw.w.race_pat, &mut rw.race_rows);
                    c[0].strong("Ethnicity");
                    race_grid(&mut c[0], "pe_eth_grid", &rw.w.eth_pat, &mut rw.eth_rows);
                    c[1].add_space(80.0);
                    if c[1].button("<-- Add").clicked() {
                        left = true;
                    }
                    if c[1].button("Remove -->").clicked() {
                        right = true;
                    }
                    c[2].strong("Races");
                    egui::ScrollArea::vertical().id_salt("pe_race_tree").max_height(160.0).show(&mut c[2], |ui| tree_nodes(ui, &race_tree, &mut rw.race_tree, &mut dbl_race, "rt"));
                    c[2].strong("Ethnicities");
                    egui::ScrollArea::vertical().id_salt("pe_eth_tree").max_height(160.0).show(&mut c[2], |ui| tree_nodes(ui, &eth_tree, &mut rw.eth_tree, &mut dbl_eth, "et"));
                });
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
            if left {
                health::race_window_add(&mut rw.w, rw.race_tree, rw.eth_tree);
            }
            if dbl_race.is_some() {
                health::race_window_add(&mut rw.w, dbl_race, None);
            }
            if dbl_eth.is_some() {
                health::race_window_add(&mut rw.w, None, dbl_eth);
            }
            if right {
                health::race_window_remove(&mut rw.w, &rw.race_rows, &rw.eth_rows);
                rw.race_rows.clear();
                rw.eth_rows.clear();
            }
            if save {
                match health::race_window_save(&rw.w) {
                    Ok(races) => {
                        self.session.patient_edit_set_races(e, races);
                        st.race_win = None;
                    }
                    Err(x) => st.edit_msg = Some(x.0),
                }
            } else if cancel {
                st.race_win = None;
            }
            return Ok(());
        }
        if st.resp_pick {
            // FrmFamilyMemberSelect.
            let mut pick = None;
            let mut cancel = false;
            egui::Modal::new(Id::unique("pe_resp_pick")).show(ctx, |ui| {
                ui.set_width(320.0);
                ui.heading("Select Family Member");
                for p in &e.family {
                    if ui.selectable_label(false, cd_core::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)).double_clicked() {
                        pick = Some(p.pat_num);
                    }
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
            if let Some(n) = pick {
                self.session.patient_edit_pick_resp_party(e, n).map_err(|e| e.0)?;
                st.resp_pick = false;
            } else if cancel {
                st.resp_pick = false;
            }
            return Ok(());
        }
        if let Some((sites, sel)) = st.site_pick.as_mut() {
            let (mut ok, mut cancel) = (false, false);
            egui::Modal::new(Id::unique("pe_site_pick")).show(ctx, |ui| {
                ui.set_width(320.0);
                ui.heading("Sites");
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for (i, x) in sites.iter().enumerate() {
                        let r = ui.selectable_label(*sel == Some(i), &x.description);
                        if r.clicked() {
                            *sel = Some(i);
                        }
                        if r.double_clicked() {
                            ok = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ok = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
            if ok {
                if let Some(num) = sel.and_then(|i| sites.get(i)).map(|x| x.site_num) {
                    self.session.patient_edit_pick_site(e, num).map_err(|e| e.0)?;
                    st.site_pick = None;
                } else {
                    st.edit_msg = Some("Please select an item first.".into());
                }
            } else if cancel {
                st.site_pick = None;
            }
            return Ok(());
        }
        if let Some((search, rows, sel)) = st.ref_pat_pick.as_mut() {
            let (mut ok, mut cancel, mut find) = (false, false, false);
            egui::Modal::new(Id::unique("pe_ref_pat")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.heading("Select Patient");
                ui.horizontal(|ui| {
                    ui.label("Last Name");
                    find |= ui.add(TextEdit::singleline(search).desired_width(160.0)).changed();
                });
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (i, (_, name)) in rows.iter().enumerate() {
                        let r = ui.selectable_label(*sel == Some(i), name);
                        if r.clicked() {
                            *sel = Some(i);
                        }
                        if r.double_clicked() {
                            *sel = Some(i);
                            ok = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ok = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
            if find {
                *rows = self
                    .session
                    .db
                    .select::<Patient>("WHERE LName LIKE ? AND PatStatus <> 4 ORDER BY LName, FName LIMIT 40", (format!("{search}%"),))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|x| (x.pat_num, format!("{}, {}", x.l_name, x.f_name)))
                    .collect();
                *sel = None;
            }
            if ok {
                if let Some(num) = sel.and_then(|i| rows.get(i)).map(|r| r.0) {
                    st.ref_pat_pick = None;
                    st.ref_edit = Some(self.session.patient_edit_patient_referral(num).map_err(|e| e.0)?);
                }
            } else if cancel {
                st.ref_pat_pick = None;
            }
            return Ok(());
        }
        if let Some(r) = st.ref_edit.as_mut() {
            let (mut save, mut cancel) = (false, false);
            let mut answer = None;
            egui::Modal::new(Id::unique("pe_ref_edit")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.heading("Edit Referral");
                if st.ref_same_ask {
                    ui.label("Referral of same name exists. Add anyway?");
                    ui.horizontal(|ui| {
                        if ui.button("Yes").clicked() {
                            answer = Some(true);
                        }
                        if ui.button("No").clicked() {
                            answer = Some(false);
                        }
                    });
                    return;
                }
                egui::Grid::new("pe_ref_grid").num_columns(2).show(ui, |ui| {
                    ui.label("Last Name");
                    ui.add_enabled(!r.is_patient, TextEdit::singleline(&mut r.cur.l_name).desired_width(200.0));
                    ui.end_row();
                    ui.label("First Name");
                    ui.add_enabled(!r.is_patient, TextEdit::singleline(&mut r.cur.f_name).desired_width(200.0));
                    ui.end_row();
                    ui.label("Notes");
                    ui.add(TextEdit::multiline(&mut r.cur.note).desired_width(200.0).desired_rows(3));
                    ui.end_row();
                });
                ui.label(RichText::new("The rest of the referral window is in the patient's Referrals (Family module).").weak().small());
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
            let add_anyway = answer == Some(true);
            if answer == Some(false) {
                st.ref_same_ask = false;
                return Ok(());
            }
            if save || add_anyway {
                st.ref_same_ask = false;
                match self.session.referral_save(r, add_anyway) {
                    Ok(Some(_)) => st.ref_same_ask = true,
                    Ok(None) => {
                        let r = st.ref_edit.take().unwrap();
                        self.session.patient_edit_patient_referral_saved(e, &r).map_err(|e| e.0)?;
                    }
                    Err(x) => st.edit_msg = Some(x.0),
                }
            } else if cancel {
                let r = st.ref_edit.take().unwrap();
                self.session.referral_cancel(&r).map_err(|e| e.0)?;
                self.session.patient_edit_fill_referrals(e).map_err(|e| e.0)?;
            }
        }
        Ok(())
    }
}
