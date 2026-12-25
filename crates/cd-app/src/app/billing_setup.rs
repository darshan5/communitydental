//! Setup Dunning Messages and its edit window, Billing Defaults, and the email address setup (Setup > Email and the
//! email window's Setup).
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::billing_setup::{BillingDefaults, DunningEdit, DunningSetup, EmailAddressEdit, EmailAddresses, EBILL_ADDRESSES, ELECT_BILLING};
use cd_core::grid::{cells, Grid};
use cd_model::{EnumPermType, OAuthType, Userod};
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[derive(Default)]
pub(crate) struct BillSetupState {
    pub(crate) dun: Option<(DunningSetup, Option<usize>)>,
    pub(crate) dun_edit: Option<DunningEdit>,
    /// Billing Defaults, and whether the billing options window opened it (then OK resets its defaults).
    pub(crate) defaults: Option<(BillingDefaults, bool)>,
    /// The email addresses window, the row selected, and whether Setup > Email opened it (the "Email" log entry).
    pub(crate) email: Option<(EmailAddresses, Option<usize>, bool)>,
    pub(crate) email_edit: Option<EmailAddressEdit>,
    pub(crate) pick_user: Option<(Vec<Userod>, Option<usize>)>,
    pub(crate) ask_delete_email: bool,
    pub(crate) ask_sign_out: bool,
    pub(crate) notice: Option<String>,
}

fn notice_modal(ctx: &egui::Context, id: &str, msg: &str) -> bool {
    let mut ok = false;
    egui::Modal::new(egui::Id::new(id)).show(ctx, |ui| {
        ui.set_max_width(440.0);
        ui.label(msg);
        if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
            ok = true;
        }
    });
    ok
}

impl Main {
    /// Setup Dunning Messages (FormBillingOptions' button).
    pub(super) fn open_dunning_setup(&mut self) -> Outcome<()> {
        let v = self.session.dunning_setup_open().map_err(|e| e.0)?;
        self.bill_setup.dun = Some((v, None));
        Ok(())
    }

    /// Billing Defaults: from the billing options window, or limited to the user name and password from the billing list.
    pub(super) fn open_billing_defaults(&mut self, limited: bool, from_options: bool) -> Outcome<()> {
        let v = self.session.billing_defaults_open(limited).map_err(|e| e.0)?;
        self.bill_setup.defaults = Some((v, from_options));
        Ok(())
    }

    /// The email addresses window (needs the Setup permission). `setup_menu`: Setup > Email, which logs "Email" on close.
    pub(super) fn open_email_addresses(&mut self, setup_menu: bool) -> Outcome<()> {
        if !self.session.has_permission(EnumPermType::Setup).map_err(|e| e.0)? {
            return Err("Not authorized for\r\nSetup".into());
        }
        let v = self.session.email_addresses_open().map_err(|e| e.0)?;
        self.bill_setup.email = Some((v, None, setup_menu));
        Ok(())
    }

    /// A message from these windows (shown over everything).
    pub(super) fn bill_setup_notice(&mut self, msg: String) {
        self.bill_setup.notice = Some(msg);
    }

    pub(super) fn show_bill_setup(&mut self, ctx: &egui::Context) -> Outcome<()> {
        if let Some(msg) = self.bill_setup.notice.clone() {
            if notice_modal(ctx, "bs_notice", &msg) {
                self.bill_setup.notice = None;
            }
            return Ok(());
        }
        self.show_dunning(ctx)?;
        self.show_defaults(ctx)?;
        self.show_email_setup(ctx)?;
        Ok(())
    }

    fn show_dunning(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.bill_setup;
        let s = &mut self.session;
        if let Some(e) = &mut st.dun_edit {
            let Some((v, _)) = &st.dun else {
                st.dun_edit = None;
                return Ok(());
            };
            let (mut save, mut delete, mut cancel) = (false, false, false);
            let mut open = true;
            egui::Window::new("Edit Dunning Message").id(egui::Id::new("dun_edit")).open(&mut open).collapsible(false).default_width(700.0).default_pos([200.0, 40.0]).max_height(640.0).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label("Billing Type");
                        egui::ScrollArea::vertical().id_salt("dun_e_bt").max_height(150.0).show(ui, |ui| {
                            if ui.selectable_label(e.bill_type == 0, "all").clicked() {
                                e.bill_type = 0;
                            }
                            for (i, t) in v.bill_types.iter().enumerate() {
                                if ui.selectable_label(e.bill_type == i + 1, &t.item_name).clicked() {
                                    e.bill_type = i + 1;
                                }
                            }
                        });
                    });
                    ui.vertical(|ui| {
                        ui.label("Age of Account");
                        for (i, t) in ["Any Balance", "Over 30 Days", "Over 60 Days", "Over 90 Days"].iter().enumerate() {
                            ui.radio_value(&mut e.age, i, *t);
                        }
                        if e.age != 0 {
                            ui.horizontal(|ui| {
                                ui.label("Days in advance");
                                ui.add(TextEdit::singleline(&mut e.days).desired_width(40.0));
                            });
                        }
                    });
                    ui.vertical(|ui| {
                        ui.label("Insurance Payment Pending");
                        for (i, t) in ["Doesn't Matter", "Yes", "No"].iter().enumerate() {
                            ui.radio_value(&mut e.ins, i, *t);
                        }
                        if v.super_fam {
                            ui.checkbox(&mut e.super_family, "Super Family");
                        }
                        if v.clinics_on {
                            ui.label("Clinic");
                            let name = v.clinic_choices.iter().find(|c| c.0 == e.clinic).map_or(String::new(), |c| c.1.clone());
                            ComboBox::from_id_salt("dun_e_clinic").selected_text(name).show_ui(ui, |ui| {
                                for (n, name) in &v.clinic_choices {
                                    ui.selectable_value(&mut e.clinic, *n, name);
                                }
                            });
                        }
                    });
                });
                ui.label("Message");
                super::spell::note(ui, &mut e.message, |t| t.desired_width(660.0).desired_rows(3));
                ui.label("Bold Message");
                super::spell::note(ui, &mut e.bold, |t| t.desired_width(660.0).desired_rows(2));
                ui.label("Email Subject");
                ui.add(TextEdit::singleline(&mut e.email_subject).desired_width(660.0));
                ui.label("Email Body");
                super::spell::note(ui, &mut e.email_body, |t| t.desired_width(660.0).desired_rows(3));
                ui.horizontal(|ui| {
                    delete = ui.button("Delete").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                    });
                });
            });
            if save {
                match s.dunning_edit_save(v, e) {
                    Ok(()) => {
                        st.dun_edit = None;
                        if let Some((v, _)) = &mut st.dun {
                            s.dunning_setup_refresh(v).map_err(|e| e.0)?;
                        }
                    }
                    Err(err) => st.notice = Some(err.0),
                }
            } else if delete {
                let was_new = e.is_new;
                s.dunning_edit_delete(e).map_err(|e| e.0)?;
                st.dun_edit = None;
                if !was_new {
                    if let Some((v, _)) = &mut st.dun {
                        s.dunning_setup_refresh(v).map_err(|e| e.0)?;
                    }
                }
            } else if cancel || !open {
                st.dun_edit = None;
            }
            return Ok(());
        }
        let Some((v, sel)) = &mut st.dun else { return Ok(()) };
        let rows = v.rows();
        let (mut add, mut dup, mut close) = (false, false, false);
        let mut edit_row = None;
        let mut open = true;
        egui::Window::new("Setup Dunning Messages").id(egui::Id::new("dun_setup")).open(&mut open).collapsible(false).default_size([880.0, 560.0]).default_pos([160.0, 30.0]).max_height(640.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label("Billing Type");
                    egui::ScrollArea::vertical().id_salt("dun_bt").max_height(110.0).show(ui, |ui| {
                        let mut toggle = |ui: &mut egui::Ui, i: usize, name: &str| {
                            let on = v.f_bill.contains(&i);
                            if ui.selectable_label(on, name).clicked() {
                                if on {
                                    v.f_bill.retain(|x| *x != i);
                                } else {
                                    v.f_bill.push(i);
                                }
                            }
                        };
                        toggle(ui, 0, "(all)");
                        for (i, t) in v.bill_types.clone().iter().enumerate() {
                            toggle(ui, i + 1, &t.item_name);
                        }
                    });
                });
                ui.vertical(|ui| {
                    ui.label("Age of Account");
                    for (i, t) in ["Any", "Over 30", "Over 60", "Over 90"].iter().enumerate() {
                        ui.radio_value(&mut v.f_age, i, *t);
                    }
                    ui.horizontal(|ui| {
                        ui.label("Days in Advance");
                        ui.add(TextEdit::singleline(&mut v.f_adv).desired_width(40.0));
                    });
                });
                ui.vertical(|ui| {
                    ui.label("Insurance Payment Pending");
                    for (i, t) in ["Any", "Yes", "No"].iter().enumerate() {
                        ui.radio_value(&mut v.f_ins, i, *t);
                    }
                    if v.clinics_on {
                        ui.label("Clinic");
                        let name = v.clinic_choices.iter().find(|c| c.0 == v.f_clinic).map_or(String::new(), |c| c.1.clone());
                        ComboBox::from_id_salt("dun_clinic").selected_text(name).show_ui(ui, |ui| {
                            for (n, name) in v.clinic_choices.clone() {
                                ui.selectable_value(&mut v.f_clinic, n, name);
                            }
                        });
                    }
                });
            });
            let mut g = Grid::new("Dunning Messages", &v.columns());
            for (_, r) in &rows {
                g.add(cells(r.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 300.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "dun_grid", &g, *sel);
            if let Some(i) = r.clicked {
                *sel = Some(i);
            }
            edit_row = r.double_clicked;
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                dup = ui.button("Duplicate").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if let Some(i) = edit_row {
            if let Some((d, _)) = rows.get(i) {
                st.dun_edit = Some(s.dunning_edit_open(v, d));
            }
        } else if add {
            st.dun_edit = Some(s.dunning_add(v).map_err(|e| e.0)?);
        } else if dup {
            let d = sel.and_then(|i| rows.get(i)).map(|r| r.0.clone());
            match s.dunning_duplicate(v, d.as_ref()) {
                Ok(num) => *sel = v.rows().iter().position(|(d, _)| d.dunning_num == num),
                Err(e) => st.notice = Some(e.0),
            }
        } else if close || !open {
            st.dun = None;
            // FillDunning in the billing options window.
            if let Some(b) = &mut self.billing {
                if let Some((o, lists)) = &mut b.options {
                    self.session.billing_refill_dunning(o, lists).map_err(|e| e.0)?;
                }
            }
        }
        Ok(())
    }

    fn show_defaults(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.bill_setup;
        let s = &mut self.session;
        let Some((v, from_options)) = &mut st.defaults else { return Ok(()) };
        let (mut save, mut cancel) = (false, false);
        let mut clinic_to = None;
        let mut open = true;
        let title = if v.user_password_only { "Billing Defaults - {Limited}" } else { "Billing Defaults" };
        let full = !v.user_password_only;
        egui::Window::new(title).id(egui::Id::new("bill_defaults")).open(&mut open).collapsible(false).default_width(760.0).default_pos([180.0, 30.0]).max_height(660.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                ui.add_enabled_ui(full, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Days");
                        ui.add(TextEdit::singleline(&mut v.days).desired_width(44.0));
                        ui.checkbox(&mut v.intermingled, "Intermingle family members");
                        ui.checkbox(&mut v.single_patient, "Single patient only");
                        ui.checkbox(&mut v.show_trans_since_zero, "Show transactions since zero balance");
                    });
                    ui.label("General Message (in addition to any dunning messages)");
                    super::spell::note(ui, &mut v.note, |t| t.desired_width(700.0).desired_rows(2));
                    ui.label("Invoice Note");
                    super::spell::note(ui, &mut v.invoice_note, |t| t.desired_width(700.0).desired_rows(2));
                    ui.label("Email Subject");
                    ui.add(TextEdit::singleline(&mut v.email_subject).desired_width(700.0));
                    ui.label("Email Body");
                    super::spell::note(ui, &mut v.email_body, |t| t.desired_width(700.0).desired_rows(3));
                    ui.checkbox(&mut v.email_autograph, "Include email autograph");
                    ui.horizontal(|ui| {
                        ui.label("Modes to text");
                        for m in cd_core::billing::modes() {
                            let on = v.modes_to_text.contains(&m.0);
                            if ui.selectable_label(on, cd_core::billing::mode_name(*m)).clicked() {
                                if on {
                                    v.modes_to_text.retain(|x| *x != m.0);
                                } else {
                                    v.modes_to_text.push(m.0);
                                }
                            }
                        }
                    });
                    ui.label("SMS Template");
                    ui.add(TextEdit::multiline(&mut v.sms_template).desired_width(700.0).desired_rows(2));
                });
                ui.separator();
                let group = if v.clinics_on { "Electronic Billing - Bolded fields are clinic specific" } else { "Electronic Billing" };
                ui.label(RichText::new(group).strong());
                ui.add_enabled_ui(full, |ui| {
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("bd_elect").selected_text(ELECT_BILLING[v.elect]).show_ui(ui, |ui| {
                            for (i, n) in ELECT_BILLING.iter().enumerate() {
                                ui.selectable_value(&mut v.elect, i, *n);
                            }
                        });
                        ui.label(if v.elect == 1 { "URL Override" } else { "Output Path" });
                        let e = v.elect;
                        ui.add_enabled(e != 0, TextEdit::singleline(&mut v.paths[e]).desired_width(340.0));
                    });
                    ui.horizontal(|ui| {
                        ui.add_enabled(v.create_pdf_enabled(), egui::Checkbox::new(&mut v.create_pdf, "Create PDF"));
                        ui.checkbox(&mut v.include_adjust, "Include adjustment descriptions");
                        if v.include_clinic_num_visible() {
                            ui.checkbox(&mut v.include_clinic_num, "Include clinic numbers");
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Vendor ID");
                        let ed = v.dxc_editable();
                        ui.add_enabled(ed, TextEdit::singleline(&mut v.vendor_id).desired_width(120.0));
                        ui.label("Vendor PMS Code");
                        ui.add_enabled(ed, TextEdit::singleline(&mut v.vendor_pms).desired_width(120.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Credit cards");
                        ui.checkbox(&mut v.mc, "MC");
                        ui.checkbox(&mut v.v, "V");
                        ui.checkbox(&mut v.d, "D");
                        ui.checkbox(&mut v.amex, "AmEx");
                    });
                });
                // The electronic billing credentials stay enabled in limited mode.
                if v.clinics_on {
                    ui.horizontal(|ui| {
                        ui.label("Clinic");
                        let name = v.clinic_choices.iter().find(|c| c.0 == v.clinic).map_or(String::new(), |c| c.1.clone());
                        ComboBox::from_id_salt("bd_clinic").selected_text(name).show_ui(ui, |ui| {
                            for (n, name) in v.clinic_choices.clone() {
                                if ui.selectable_label(v.clinic == n, name).clicked() && v.clinic != n {
                                    clinic_to = Some(n);
                                }
                            }
                        });
                    });
                }
                let ed = v.dxc_editable();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Client Account Number").strong());
                    ui.add_enabled(ed, TextEdit::singleline(&mut v.acct).desired_width(160.0));
                    ui.label(RichText::new("User Name").strong());
                    ui.add_enabled(ed, TextEdit::singleline(&mut v.user_name).desired_width(140.0));
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Password").strong());
                    ui.add_enabled(false, TextEdit::singleline(&mut String::from("********")).desired_width(140.0))
                        .on_disabled_hover_text("Stored encrypted with a library that isn't open source; kept as it is.");
                    if ed {
                        ui.label("(blank for default)");
                    }
                });
                let n = if v.clinics_on { 6 } else { 3 };
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Practice Address").strong());
                    ComboBox::from_id_salt("bd_pa").selected_text(EBILL_ADDRESSES[v.practice_addr.min(5)]).show_ui(ui, |ui| {
                        for (i, a) in EBILL_ADDRESSES.iter().take(n).enumerate() {
                            ui.selectable_value(&mut v.practice_addr, i, *a);
                        }
                    });
                    ui.label(RichText::new("Remit Address").strong());
                    ui.add_enabled_ui(ed, |ui| {
                        ComboBox::from_id_salt("bd_ra").selected_text(EBILL_ADDRESSES[v.remit_addr.min(5)]).show_ui(ui, |ui| {
                            for (i, a) in EBILL_ADDRESSES.iter().take(n).enumerate() {
                                ui.selectable_value(&mut v.remit_addr, i, *a);
                            }
                        });
                    });
                });
            });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if let Some(c) = clinic_to {
            s.billing_defaults_clinic(v, c);
        }
        if save {
            match s.billing_defaults_save(v) {
                Ok(()) => {
                    let from = *from_options;
                    st.defaults = None;
                    if from {
                        if let Some(b) = &mut self.billing {
                            if let Some((o, _)) = &mut b.options {
                                self.session.billing_set_defaults(o).map_err(|e| e.0)?;
                            }
                        }
                    }
                }
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            st.defaults = None;
        }
        Ok(())
    }

    fn show_email_setup(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.bill_setup;
        let s = &mut self.session;
        if let Some((users, sel)) = &mut st.pick_user {
            let (mut ok, mut cancel) = (false, false);
            egui::Window::new("Select User").id(egui::Id::new("bs_pick_user")).collapsible(false).default_size([300.0, 380.0]).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for (i, u) in users.iter().enumerate() {
                        if ui.selectable_label(*sel == Some(i), &u.user_name).clicked() {
                            *sel = Some(i);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ok = ui.button("OK").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if ok {
                let num = sel.and_then(|i| users.get(i)).map(|u| u.user_num);
                st.pick_user = None;
                if let (Some(num), Some(e)) = (num, &mut st.email_edit) {
                    if let Err(err) = s.email_address_pick_user(e, num) {
                        st.notice = Some(err.0);
                    }
                }
            } else if cancel {
                st.pick_user = None;
            }
            return Ok(());
        }
        if st.ask_delete_email || st.ask_sign_out {
            let mut answer = None;
            let q = if st.ask_delete_email { "Delete this email address?" } else { "Do you want to Sign Out?" };
            egui::Modal::new(egui::Id::new("bs_email_ask")).show(ctx, |ui| {
                ui.label(q);
                ui.horizontal(|ui| {
                    if ui.button(if st.ask_delete_email { "OK" } else { "Yes" }).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(if st.ask_delete_email { "Cancel" } else { "No" }).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                if st.ask_delete_email {
                    st.ask_delete_email = false;
                    if a {
                        if let Some(e) = st.email_edit.take() {
                            s.email_address_delete(&e).map_err(|e| e.0)?;
                            if let Some((v, _, _)) = &mut st.email {
                                v.changed = true;
                                s.email_addresses_refresh(v).map_err(|e| e.0)?;
                            }
                        }
                    }
                } else {
                    st.ask_sign_out = false;
                    if a {
                        if let Some(e) = &mut st.email_edit {
                            s.email_address_use_password(e);
                        }
                    }
                }
            }
            return Ok(());
        }
        if let Some(e) = &mut st.email_edit {
            if let Some(n) = e.notice.take() {
                st.notice = Some(n);
                return Ok(());
            }
            let (mut save, mut delete, mut cancel, mut pick, mut to_password) = (false, false, false, false, false);
            let mut open = true;
            egui::Window::new("Edit Email Address").id(egui::Id::new("bs_email_edit")).open(&mut open).collapsible(false).default_width(520.0).default_pos([260.0, 60.0]).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Authentication");
                    if ui.radio(e.auth == OAuthType::None, "Password").clicked() && e.auth != OAuthType::None {
                        to_password = true;
                    }
                    ui.add_enabled(false, egui::RadioButton::new(e.auth == OAuthType::Google, "Gmail")).on_disabled_hover_text("Signing in to Google needs a live connection, which is not built in this program.");
                    ui.add_enabled(false, egui::RadioButton::new(e.auth == OAuthType::Microsoft, "Microsoft")).on_disabled_hover_text("Signing in to Microsoft needs a live connection, which is not built in this program.");
                });
                let pw = e.auth == OAuthType::None;
                egui::Grid::new("bs_email_g").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("User Name (email address)");
                    ui.add(TextEdit::singleline(&mut e.username).desired_width(300.0));
                    ui.end_row();
                    if pw {
                        ui.label("Password");
                        ui.add(TextEdit::singleline(&mut e.password).password(true).desired_width(300.0));
                        ui.end_row();
                    }
                    ui.label("Outgoing SMTP Server");
                    ui.add_enabled(pw, TextEdit::singleline(&mut e.smtp).desired_width(300.0));
                    ui.end_row();
                    ui.label("Outgoing Port");
                    ui.add_enabled(pw, TextEdit::singleline(&mut e.port).desired_width(80.0));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.ssl, "Use SSL");
                    ui.end_row();
                    ui.label("Sender Address");
                    ui.add(TextEdit::singleline(&mut e.sender).desired_width(300.0));
                    ui.end_row();
                    ui.label("Incoming POP3 Server");
                    ui.add_enabled(pw, TextEdit::singleline(&mut e.pop3).desired_width(300.0));
                    ui.end_row();
                    ui.label("Incoming Port");
                    ui.add_enabled(pw, TextEdit::singleline(&mut e.port_in).desired_width(80.0));
                    ui.end_row();
                    if e.user_visible {
                        ui.label("User");
                        ui.horizontal(|ui| {
                            ui.label(e.user.as_ref().map_or(String::new(), |u| u.user_name.clone()));
                            if e.pick_user {
                                pick = ui.button("...").clicked();
                            }
                        });
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    delete = ui.button("Delete").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                        save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                    });
                });
            });
            if to_password {
                if e.address.access_token.is_empty() {
                    s.email_address_use_password(e);
                } else {
                    st.ask_sign_out = true;
                }
            } else if pick {
                let users = s.db.select::<Userod>("WHERE IsHidden = 0 ORDER BY UserName", ()).map_err(|e| e.to_string())?;
                let sel = e.user.as_ref().and_then(|u| users.iter().position(|x| x.user_num == u.user_num));
                st.pick_user = Some((users, sel));
            } else if save {
                match s.email_address_edit_save(e) {
                    Ok(()) => {
                        st.email_edit = None;
                        if let Some((v, _, _)) = &mut st.email {
                            v.changed = true;
                            s.email_addresses_refresh(v).map_err(|e| e.0)?;
                        }
                    }
                    Err(err) => st.notice = Some(err.0),
                }
            } else if delete {
                match s.email_address_delete_check(e) {
                    Ok(true) => st.ask_delete_email = true,
                    Ok(false) => st.email_edit = None,
                    Err(err) => st.notice = Some(err.0),
                }
            } else if cancel || !open {
                st.email_edit = None;
            }
            return Ok(());
        }
        let Some((v, sel, setup_menu)) = &mut st.email else { return Ok(()) };
        let (mut add, mut set_default, mut notify, mut save, mut cancel) = (false, false, false, false, false);
        let mut edit_row = None;
        let mut disclaimer_off = false;
        let mut open = true;
        egui::Window::new("Email Addresses").id(egui::Id::new("bs_email")).open(&mut open).collapsible(false).default_size([820.0, 460.0]).default_pos([200.0, 40.0]).max_height(600.0).show(ctx, |ui| {
            let mut g = Grid::new("", &[("User Name", 240.0), ("Sender Address", 270.0), ("User", 135.0), ("Default", 50.0), ("Notify", 50.0)]);
            for (_, r) in &v.rows {
                g.add(cells(r.clone()));
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 260.0), egui::Sense::hover());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            let r = widgets::grid(&mut child, "bs_email_grid", &g, *sel);
            if let Some(i) = r.clicked {
                *sel = Some(i);
            }
            edit_row = r.double_clicked;
            ui.horizontal(|ui| {
                add = ui.button("Add").clicked();
                set_default = ui.button("Set Default").clicked();
                notify = ui.button("WebMail Notify").clicked();
            });
            ui.horizontal(|ui| {
                ui.label("Inbox check interval");
                ui.add(TextEdit::singleline(&mut v.inbox_interval).desired_width(40.0));
                ui.label("minutes");
                if ui.checkbox(&mut v.disclaimer, "Include opt-out statement").changed() && !v.disclaimer {
                    disclaimer_off = true;
                }
            });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add(Button::new(RichText::new("Save").strong()).min_size(vec2(80.0, 26.0))).clicked();
                });
            });
        });
        if disclaimer_off {
            st.notice = Some("An opt-out statement is legally required in the US. We do not recommend removing this from your outgoing emails.".into());
        }
        if let Some(i) = edit_row {
            if let Some((a, _)) = v.rows.get(i) {
                let a = a.clone();
                st.email_edit = Some(s.email_address_edit_open(Some(&a)).map_err(|e| e.0)?);
            }
        } else if add {
            st.email_edit = Some(s.email_address_edit_open(None).map_err(|e| e.0)?);
        } else if set_default || notify {
            if let Err(e) = s.email_set_default(v, *sel, notify) {
                st.notice = Some(e.0);
            }
        } else if save {
            match s.email_addresses_save(v) {
                Ok(()) => {
                    let setup_menu = *setup_menu;
                    if let Some((v, _, _)) = st.email.take() {
                        s.email_addresses_closed(&v, setup_menu).map_err(|e| e.0)?;
                    }
                }
                Err(e) => st.notice = Some(e.0),
            }
        } else if cancel || !open {
            let setup_menu = *setup_menu;
            if let Some((v, _, _)) = st.email.take() {
                s.email_addresses_closed(&v, setup_menu).map_err(|e| e.0)?;
            }
        }
        // FillComboEmail: the email window's addresses refill when this window closes.
        if self.bill_setup.email.is_none() {
            if let Some(em) = &mut self.email {
                self.session.inbox_refresh(&mut em.v).map_err(|e| e.0)?;
            }
        }
        Ok(())
    }
}
