//! Manage > Emails: the email client for mail in the database (address, Inbox and Sent Messages, the preview, Mark
//! Read/Unread, Change Patient, Show In, Delete, Refresh, the source filters, Show Hidden/Failed, search). Composing
//! and sending need a live mail connection and are greyed out.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::email::{InboxView, SHOW_IN};
use cd_core::grid::{cells, Grid};
use cd_model::{EmailMessage, Patient};
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

#[derive(Default)]
struct PatPick {
    text: String,
    found: Vec<Patient>,
    selected: Option<usize>,
    /// true: Change Patient, false: the search's patient.
    change: bool,
}

pub(super) struct EmailState {
    pub(super) v: InboxView,
    pub(super) selected: Vec<i64>,
    preview: Option<(EmailMessage, Vec<String>)>,
    pick: Option<PatPick>,
    search_pat_name: String,
    ask_delete: bool,
    pub(super) notice: Option<String>,
}

impl Main {
    pub(super) fn open_email(&mut self) -> Outcome<()> {
        if self.email.is_some() {
            return Ok(());
        }
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let v = self.session.inbox_open().map_err(|e| e.0)?;
        self.email = Some(Box::new(EmailState { v, selected: vec![], preview: None, pick: None, search_pat_name: String::new(), ask_delete: false, notice: None }));
        Ok(())
    }

    pub(super) fn show_email(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.email else { return Ok(()) };
        let s = &mut self.session;
        if let Some(msg) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("email_notice")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&msg);
                if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        if st.ask_delete {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("email_del")).show(ctx, |ui| {
                ui.label("Permanently delete or hide selected email(s)?");
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                st.ask_delete = false;
                if a {
                    let sel = st.selected.clone();
                    match s.inbox_delete(&mut st.v, &sel) {
                        Ok(()) => {
                            st.selected.clear();
                            st.preview = None;
                        }
                        Err(e) => st.notice = Some(e.0),
                    }
                }
            }
            return Ok(());
        }
        if let Some(pk) = &mut st.pick {
            let mut search = false;
            let mut chosen: Option<i64> = None;
            let mut close = false;
            egui::Modal::new(egui::Id::unique("email_pick")).show(ctx, |ui| {
                ui.label(RichText::new("Select Patient").strong().size(15.0));
                search = ui.add(TextEdit::singleline(&mut pk.text).hint_text("Last name, first name or patient number").desired_width(300.0)).changed();
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (i, p) in pk.found.iter().enumerate() {
                        let r = ui.selectable_label(pk.selected == Some(i), format!("{}, {}  ({})", p.l_name, p.f_name, p.pat_num));
                        if r.clicked() {
                            pk.selected = Some(i);
                        }
                        if r.double_clicked() {
                            chosen = Some(p.pat_num);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(pk.selected.is_some(), Button::new("OK")).clicked() {
                        chosen = Some(pk.found[pk.selected.unwrap()].pat_num);
                    }
                    close = ui.button("Cancel").clicked();
                });
            });
            if search {
                if let Ok(f) = s.find_patients(&pk.text.clone()) {
                    pk.selected = (!f.is_empty()).then_some(0);
                    pk.found = f;
                }
            }
            if let Some(p) = chosen {
                let change = pk.change;
                let name = pk.found.iter().find(|x| x.pat_num == p).map(|x| cd_core::format::name_lf(&x.l_name, &x.f_name, &x.preferred, &x.middle_i)).unwrap_or_default();
                st.pick = None;
                if change {
                    let sel = st.selected.clone();
                    match s.inbox_change_patient(&mut st.v, &sel, p) {
                        Ok(m) => st.notice = Some(m),
                        Err(e) => st.notice = Some(e.0),
                    }
                } else {
                    st.v.search_pat = p;
                    st.search_pat_name = name;
                }
            } else if close {
                st.pick = None;
            }
            return Ok(());
        }
        let mut open = true;
        let (mut refresh, mut read, mut unread, mut change, mut delete, mut do_search, mut clear, mut pick_pat, mut close) = (false, false, false, false, false, false, false, false, false);
        let mut setup = false;
        let mut address: Option<usize> = None;
        let mut clicked: Option<(i64, bool)> = None;
        let mut show_in_click: Option<usize> = None;
        let rows = if st.v.sent_tab { st.v.sent_rows() } else { st.v.inbox_rows() };
        let title = format!("Email Client for {}", st.v.address().address.email_username);
        egui::Window::new(title).id(egui::Id::unique("email_client")).default_size([1150.0, 720.0]).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Email Address");
                ComboBox::from_id_salt("email_addr").width(260.0).selected_text(st.v.address().label.clone()).show_ui(ui, |ui| {
                    for (i, a) in st.v.addresses.iter().enumerate() {
                        if ui.selectable_label(i == st.v.address_index, &a.label).clicked() {
                            address = Some(i);
                        }
                    }
                });
                ui.separator();
                let live = "Sending email needs a live mail server connection, which is not built in this program.";
                for b in ["Compose", "Reply", "Reply All", "Forward"] {
                    ui.add_enabled(false, Button::new(b)).on_disabled_hover_text(live);
                }
                ui.separator();
                read = ui.add_enabled(!st.v.sent_tab, Button::new("Mark Read")).clicked();
                unread = ui.add_enabled(!st.v.sent_tab, Button::new("Mark Unread")).clicked();
                change = ui.button("Change Patient").clicked();
                delete = ui.button("Delete").clicked();
                refresh = ui.button("Refresh").clicked();
                setup = ui.button("Setup").clicked();
                close = ui.button("Close").clicked();
            });
            ui.horizontal(|ui| {
                if ui.selectable_label(!st.v.sent_tab, RichText::new("Inbox").strong()).clicked() && st.v.sent_tab {
                    st.v.sent_tab = false;
                    st.selected.clear();
                    st.preview = None;
                }
                if ui.selectable_label(st.v.sent_tab, RichText::new("Sent Messages").strong()).clicked() && !st.v.sent_tab {
                    st.v.sent_tab = true;
                    st.selected.clear();
                    st.preview = None;
                }
                ui.separator();
                ui.checkbox(&mut st.v.show_hidden, "Show Hidden Emails");
                if st.v.sent_tab {
                    ui.checkbox(&mut st.v.show_failed, "Show Failed");
                    let webmail = st.v.address().is_webmail();
                    for (label, list) in [("Manual", &mut st.v.manual_sources), ("Automated", &mut st.v.automated_sources)] {
                        let n = list.iter().filter(|x| x.1).count();
                        ui.add_enabled_ui(!webmail, |ui| {
                            ComboBox::from_id_salt(label).selected_text(format!("{label}: {n}")).show_ui(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui.button("All").clicked() {
                                        list.iter_mut().for_each(|x| x.1 = true);
                                    }
                                    if ui.button("None").clicked() {
                                        list.iter_mut().for_each(|x| x.1 = false);
                                    }
                                });
                                for x in list.iter_mut() {
                                    if ui.selectable_label(x.1, x.0).clicked() {
                                        x.1 = !x.1;
                                    }
                                }
                            });
                        });
                    }
                }
            });
            // Search.
            let frame = if st.v.searching { egui::Frame::group(ui.style()).fill(egui::Color32::from_rgb(255, 255, 192)) } else { egui::Frame::group(ui.style()) };
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Subject/Body");
                    ui.add(TextEdit::singleline(&mut st.v.search_body).desired_width(140.0));
                    ui.label("Email");
                    ui.add(TextEdit::singleline(&mut st.v.search_email).desired_width(120.0));
                    ui.label("Patient");
                    ui.add_enabled(false, TextEdit::singleline(&mut st.search_pat_name).desired_width(120.0));
                    pick_pat = ui.button("...").clicked();
                    ui.checkbox(&mut st.v.search_attach, "Has Attachments");
                    ui.label("From");
                    ui.add(TextEdit::singleline(&mut st.v.date_from).desired_width(80.0));
                    ui.label("To");
                    ui.add(TextEdit::singleline(&mut st.v.date_to).desired_width(80.0));
                    do_search = ui.button("Search").clicked();
                    clear = ui.add_enabled(st.v.searching, Button::new("Clear")).clicked();
                });
            });
            let cols: Vec<(&str, f32)> = if st.v.sent_tab {
                let mut c = vec![("Sent From", 180.0), ("Sent To", 180.0), ("Subject", 160.0), ("Date Sent", 120.0), ("MsgType", 95.0), ("MsgSource", 95.0), ("IsAutomated", 40.0), ("Sig", 40.0), ("Patient", 140.0)];
                if st.v.show_failed {
                    c.push(("FailReason", 150.0));
                }
                c
            } else {
                vec![("From", 200.0), ("Subject", 220.0), ("Date Received", 140.0), ("MessageType", 120.0), ("Sig", 40.0), ("Patient", 140.0)]
            };
            let mut g = Grid::new("", &cols);
            for r in &rows {
                g.add(cells(r.cells.clone())).bold = r.bold;
            }
            ui.horizontal_top(|ui| {
                let h = ui.available_height();
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 190.0, if st.preview.is_some() { h * 0.55 } else { h }), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                let sel = st.selected.clone();
                let r = widgets::grid_with(&mut child, "email_rows", &g, |i| rows.get(i).is_some_and(|x| sel.contains(&x.email_message_num)));
                let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
                if let Some(i) = r.clicked {
                    clicked = rows.get(i).map(|x| (x.email_message_num, ctrl));
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new("Show In").strong());
                    let flags = st.v.show_in(&st.selected);
                    ui.add_enabled_ui(flags.is_some(), |ui| {
                        for (i, (_, name)) in SHOW_IN.iter().enumerate() {
                            let (on, varies) = flags.as_ref().map_or((false, false), |f| f[i]);
                            let text = if varies { format!("{name} *Settings Vary") } else { name.to_string() };
                            if ui.selectable_label(on, text).clicked() {
                                show_in_click = Some(i);
                            }
                        }
                    });
                });
            });
            if let Some((m, att)) = &st.preview {
                ui.separator();
                egui::Grid::new("email_preview").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                    for (k, val) in [("From:", &m.from_address), ("To:", &m.to_address), ("Cc:", &m.cc_address), ("Bcc:", &m.bcc_address), ("Subject:", &m.subject)] {
                        ui.label(RichText::new(k).strong());
                        ui.label(val);
                        ui.end_row();
                    }
                    ui.label(RichText::new("Date:").strong());
                    ui.label(cd_core::format::date_time(m.msg_date_time));
                    ui.end_row();
                    if !att.is_empty() {
                        ui.label(RichText::new("Attachments:").strong());
                        ui.label(att.join(", "));
                        ui.end_row();
                    }
                });
                egui::ScrollArea::vertical().id_salt("email_body").show(ui, |ui| {
                    let mut body = m.body_text.replace("\r\n", "\n");
                    ui.add(TextEdit::multiline(&mut body).desired_width(f32::INFINITY).interactive(false));
                });
            }
        });
        if let Some(i) = address {
            st.selected.clear();
            st.preview = None;
            if let Err(e) = s.inbox_set_address(&mut st.v, i) {
                st.notice = Some(e.0);
            }
        }
        if let Some((n, add)) = clicked {
            if add {
                if let Some(k) = st.selected.iter().position(|x| *x == n) {
                    st.selected.remove(k);
                } else {
                    st.selected.push(n);
                }
            } else {
                st.selected = vec![n];
            }
            st.preview = None;
            if st.selected.len() == 1 {
                let is_web = st.v.inbox.iter().chain(&st.v.sent).find(|m| m.msg.email_message_num == n).is_some_and(|m| cd_core::email::is_secure_webmail(m.msg.sent_or_received.0));
                if !is_web {
                    let one = st.selected[0];
                    match s.inbox_open_message(&mut st.v, one) {
                        Ok(p) => st.preview = p,
                        Err(e) => st.notice = Some(e.0),
                    }
                }
            }
        }
        if let Some(i) = show_in_click {
            let mut showing: Vec<bool> = st.v.show_in(&st.selected).map(|f| f.iter().map(|x| x.0).collect()).unwrap_or_default();
            if let Some(x) = showing.get_mut(i) {
                *x = !*x;
                let sel = st.selected.clone();
                if let Err(e) = s.inbox_set_show_in(&mut st.v, &sel, &showing) {
                    st.notice = Some(e.0);
                }
            }
        }
        let shown: Vec<i64> = rows.iter().map(|r| r.email_message_num).filter(|n| st.selected.contains(n)).collect();
        if read || unread {
            if let Err(e) = s.inbox_mark(&mut st.v, &shown, read) {
                st.notice = Some(e.0);
            }
        }
        if change {
            if shown.is_empty() {
                st.notice = Some("Please select an email message.".into());
            } else {
                st.pick = Some(PatPick { change: true, ..Default::default() });
            }
        }
        if pick_pat {
            st.pick = Some(PatPick { change: false, ..Default::default() });
        }
        if delete {
            if shown.is_empty() {
                st.notice = Some("Please select email to delete or hide.".into());
            } else {
                st.selected = shown.clone();
                st.ask_delete = true;
            }
        }
        if refresh {
            if let Err(e) = s.inbox_refresh(&mut st.v) {
                st.notice = Some(e.0);
            }
        }
        if do_search {
            if let Err(e) = s.inbox_search_start(&mut st.v) {
                st.notice = Some(e.0);
            }
        }
        if clear {
            s.inbox_search_clear(&mut st.v);
            st.search_pat_name.clear();
        }
        if !open || close {
            self.email = None;
            return Ok(());
        }
        // menuItemSetup_Click: the email addresses window (Setup permission).
        if setup {
            if let Err(e) = self.open_email_addresses(false) {
                if let Some(st) = &mut self.email {
                    st.notice = Some(e);
                }
            }
        }
        Ok(())
    }
}
