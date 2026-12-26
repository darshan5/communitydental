//! Manage > Emails: the email client for mail in the database (address, Inbox and Sent Messages, the preview, Mark
//! Read/Unread, Change Patient, Show In, Delete, Refresh, the source filters, Show Hidden/Failed, search), and the
//! compose window (FormEmailMessageEdit: Compose, Reply, Reply All, Forward, templates, autographs, attachments, Save).
//! Sending needs a live mail connection, which is not built: Send stops at 24.3's checks.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::email::{Compose, EditHtml, EmailDisplay, InboxView, SHOW_IN};
use cd_core::grid::{cells, Grid};
use cd_model::{EmailAutograph, EmailMessage, EmailTemplate, Patient};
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
    /// How the previewed message shows (DisplayEmail): its HTML, or its text.
    pub(super) display: Option<EmailDisplay>,
    /// Show Images: the pictures of the previewed message, whether they were asked for, and the remote pictures
    /// still coming in.
    pub(super) imgs: super::email_tools::HtmlImages,
    images_shown: bool,
    remote: Option<std::sync::mpsc::Receiver<(String, Vec<u8>)>>,
    pick: Option<PatPick>,
    search_pat_name: String,
    ask_delete: bool,
    pub(super) notice: Option<String>,
    pub(super) compose: Option<Box<ComposeState>>,
}

/// A question the compose window is asking.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    ReplaceWithTemplate,
    DeleteTemplate,
    DeleteAutograph,
    /// An HTML autograph, or an HTML message: "Would you like to open the Edit HTML window?"
    OpenEditHtml,
}

/// The Edit HTML window (FormEmailEdit).
pub(super) struct EditHtmlState {
    pub(super) e: EditHtml,
    /// The text the preview was made from (24.3 refreshes it half a second after typing stops).
    shown: String,
    /// The selection in the markup box, in characters.
    sel: (usize, usize),
    /// Where to put the cursor on the next frame after a button changed the text.
    pub(super) put_cursor: Option<usize>,
    link: Option<(String, String)>,
    pub(super) notice: Option<String>,
    /// Setup: the master template window.
    pub(super) master: Option<super::email_tools::MasterState>,
    /// Image: the image picker.
    pub(super) picker: Option<super::email_tools::PickerState>,
    /// Table (or a double click in a table): the table editor.
    pub(super) table: Option<super::email_tools::TableState>,
    /// The email images the preview draws.
    imgs: super::email_tools::HtmlImages,
}

/// The compose window (FormEmailMessageEdit for a new message).
pub(super) struct ComposeState {
    pub(super) c: Compose,
    pub(super) template: Option<usize>,
    pub(super) autograph: Option<usize>,
    attach: Option<usize>,
    ask: Option<Ask>,
    pub(super) notice: Option<String>,
    template_edit: Option<EmailTemplate>,
    autograph_edit: Option<EmailAutograph>,
    pub(super) edit_html: Option<EditHtmlState>,
}

impl ComposeState {
    #[cfg(test)]
    pub(super) fn new_for_test(c: Compose) -> Self {
        Self::new(c)
    }
    /// A compose window opened from outside the inbox (the main window's E-mail button).
    pub(super) fn open(c: Compose) -> Self {
        Self::new(c)
    }
    fn new(c: Compose) -> Self {
        let notice = c.load_error.clone();
        Self { c, template: None, autograph: None, attach: None, ask: None, notice, template_edit: None, autograph_edit: None, edit_html: None }
    }
}

impl Main {
    pub(super) fn open_email(&mut self) -> Outcome<()> {
        if self.email.is_some() {
            return Ok(());
        }
        self.session.db.ensure_connected().map_err(|e| e.to_string())?;
        let v = self.session.inbox_open().map_err(|e| e.0)?;
        self.email = Some(Box::new(EmailState { v, selected: vec![], preview: None, display: None, imgs: Default::default(), images_shown: false, remote: None, pick: None, search_pat_name: String::new(), ask_delete: false, notice: None, compose: None }));
        Ok(())
    }

    pub(super) fn show_email(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let Some(st) = &mut self.email else { return Ok(()) };
        let s = &mut self.session;
        if st.compose.is_some() {
            let refresh = show_compose(ctx, s, st.compose.as_mut().unwrap());
            if refresh.is_some() {
                let changed = refresh == Some(true);
                st.compose = None;
                if changed {
                    if let Err(e) = s.inbox_refresh(&mut st.v) {
                        st.notice = Some(e.0);
                    }
                }
            }
        }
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
        let mut compose: Option<usize> = None;
        let mut address: Option<usize> = None;
        let mut clicked: Option<(i64, bool)> = None;
        let mut show_in_click: Option<usize> = None;
        let mut link_click: Option<String> = None;
        let mut show_images = false;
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
                for (i, b) in ["Compose", "Reply", "Reply All", "Forward"].into_iter().enumerate() {
                    if ui.add_enabled(st.compose.is_none(), Button::new(b)).clicked() {
                        compose = Some(i);
                    }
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
                let shown = st.display.as_ref();
                // butShowImages: offered when the message has picture parts (or, here, remote pictures, which are
                // never fetched before the button is pressed).
                let can_show = !st.images_shown && shown.and_then(|d| d.html.as_ref()).is_some_and(|h| shown.is_some_and(|d| d.has_images) || !cd_core::email::remote_image_srcs(h).is_empty());
                if can_show && ui.button("Show Images").clicked() {
                    show_images = true;
                }
                let imgs = &mut st.imgs;
                egui::ScrollArea::vertical().id_salt("email_body").show(ui, |ui| match shown.and_then(|d| d.html.as_ref()) {
                    Some(h) => {
                        if let Some(url) = super::email_tools::show_html_images(ui, h, Some(imgs)) {
                            link_click = Some(url);
                        }
                    }
                    None => {
                        let text = shown.map(|d| d.body.clone()).unwrap_or_else(|| m.body_text.clone());
                        let mut body = text.replace("\r\n", "\n");
                        ui.add(TextEdit::multiline(&mut body).desired_width(f32::INFINITY).interactive(false));
                    }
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
                        Ok(p) => {
                            st.display = p.as_ref().map(|(m, _)| s.email_display(m));
                            st.imgs.clear();
                            st.images_shown = false;
                            st.remote = None;
                            if let Some(err) = st.display.as_ref().and_then(|d| d.error.clone()) {
                                st.notice = Some(err);
                            }
                            st.preview = p;
                        }
                        Err(e) => st.notice = Some(e.0),
                    }
                }
            }
        }
        if let Some(url) = link_click {
            if let Err(e) = super::printing::open_file(&url) {
                st.notice = Some(e);
            }
        }
        if show_images {
            show_message_images(s, st);
        }
        if let Some(rx) = &st.remote {
            let mut done = false;
            loop {
                match rx.try_recv() {
                    Ok((src, b)) => st.imgs.add(&src, b),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        done = true;
                        break;
                    }
                }
            }
            if done {
                st.remote = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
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
        if let Some(k) = compose {
            let sender = st.v.address().address.clone();
            if st.v.address().is_webmail() {
                st.notice = Some("Composing web mail (the patient portal's secure messages) is not built yet in this program.".into());
            } else if k == 0 {
                match s.compose_new(&sender, 0) {
                    Ok(c) => st.compose = Some(Box::new(ComposeState::new(c))),
                    Err(e) => st.notice = Some(e.0),
                }
            } else {
                let inbox: Vec<i64> = if st.v.sent_tab { vec![] } else { shown.clone() };
                match inbox.first() {
                    None if k == 3 => st.notice = Some("You must select an email to forward.".into()),
                    None => st.notice = Some("You must select an email before replying.".into()),
                    Some(&n) => {
                        let r = if k == 3 { s.compose_forward(n, &sender) } else { s.compose_reply(n, &sender, k == 2) };
                        match r {
                            Ok(c) => st.compose = Some(Box::new(ComposeState::new(c))),
                            Err(e) => st.notice = Some(e.0),
                        }
                    }
                }
            }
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

/// The compose window. Returns Some(saved) when it closed.
pub(super) fn show_compose(ctx: &egui::Context, s: &mut cd_core::Session, cs: &mut ComposeState) -> Option<bool> {
    if let Some(msg) = cs.notice.clone() {
        egui::Modal::new(egui::Id::unique("compose_notice")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(&msg);
            if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                cs.notice = None;
            }
        });
        return None;
    }
    if cs.edit_html.is_some() {
        show_edit_html(ctx, s, cs);
        return None;
    }
    if let Some(ask) = cs.ask {
        let text = match ask {
            Ask::ReplaceWithTemplate => "Replace existing e-mail text with text from the template?  Existing attachments will not be deleted.",
            Ask::DeleteTemplate => "Delete e-mail template?",
            Ask::DeleteAutograph => "Delete autograph?",
            Ask::OpenEditHtml => "Adding an autograph to an email with images or HTML tags must be done from the Edit HTML window.\r\n\r\nWould you like to open the Edit HTML window?",
        };
        let (yes, no) = if ask == Ask::OpenEditHtml { ("Yes", "No") } else { ("OK", "Cancel") };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("compose_ask")).show(ctx, |ui| {
            ui.set_max_width(460.0);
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
        if let Some(a) = answer {
            cs.ask = None;
            if a {
                let r = match ask {
                    Ask::OpenEditHtml => {
                        open_edit_html(s, cs);
                        Ok(())
                    }
                    Ask::ReplaceWithTemplate => s.compose_insert_template(&mut cs.c, cs.template.unwrap_or(usize::MAX)),
                    Ask::DeleteTemplate => {
                        let n = cs.template.and_then(|i| cs.c.templates.get(i)).map(|t| t.email_template_num).unwrap_or(0);
                        cs.template = None;
                        s.email_template_delete(n).and_then(|_| s.compose_refresh_lists(&mut cs.c))
                    }
                    Ask::DeleteAutograph => {
                        let n = cs.autograph.and_then(|i| cs.c.autographs.get(i)).map(|t| t.email_autograph_num).unwrap_or(0);
                        cs.autograph = None;
                        s.email_autograph_delete(n).and_then(|_| s.compose_refresh_lists(&mut cs.c))
                    }
                };
                if let Err(e) = r {
                    cs.notice = Some(e.0);
                }
            }
        }
        return None;
    }
    if let Some(t) = &mut cs.template_edit {
        let (mut save, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("compose_tpl")).show(ctx, |ui| {
            ui.label(RichText::new("Edit Email Template").strong());
            egui::Grid::new("tpl_grid").num_columns(2).show(ui, |ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut t.description).desired_width(400.0));
                ui.end_row();
                ui.label("Subject");
                ui.add(TextEdit::singleline(&mut t.subject).desired_width(400.0));
                ui.end_row();
            });
            ui.add(TextEdit::multiline(&mut t.body_text).desired_width(480.0).desired_rows(10));
            ui.horizontal(|ui| {
                save = ui.button("Save").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if save {
            let mut t = t.clone();
            t.body_text = t.body_text.replace("\r\n", "\n").replace('\n', "\r\n");
            match s.email_template_save(&mut t).and_then(|_| s.compose_refresh_lists(&mut cs.c)) {
                Ok(()) => cs.template_edit = None,
                Err(e) => cs.notice = Some(e.0),
            }
        } else if cancel {
            cs.template_edit = None;
        }
        return None;
    }
    if let Some(a) = &mut cs.autograph_edit {
        let (mut save, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("compose_ag")).show(ctx, |ui| {
            ui.label(RichText::new("Edit Email Autograph").strong());
            egui::Grid::new("ag_grid").num_columns(2).show(ui, |ui| {
                ui.label("Description");
                ui.add(TextEdit::singleline(&mut a.description).desired_width(360.0));
                ui.end_row();
                ui.label("Email Address");
                ui.add(TextEdit::singleline(&mut a.email_address).desired_width(360.0));
                ui.end_row();
            });
            ui.add(TextEdit::multiline(&mut a.autograph_text).desired_width(440.0).desired_rows(6));
            ui.horizontal(|ui| {
                save = ui.button("Save").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if save {
            let mut a = a.clone();
            a.autograph_text = a.autograph_text.replace("\r\n", "\n").replace('\n', "\r\n");
            match s.email_autograph_save(&mut a).and_then(|_| s.compose_refresh_lists(&mut cs.c)) {
                Ok(()) => cs.autograph_edit = None,
                Err(e) => cs.notice = Some(e.0),
            }
        } else if cancel {
            cs.autograph_edit = None;
        }
        return None;
    }
    let mut open = true;
    let (mut send, mut save, mut cancel) = (false, false, false);
    let (mut tpl_insert, mut tpl_add, mut tpl_edit, mut tpl_delete) = (false, false, false, false);
    let (mut ag_insert, mut ag_add, mut ag_edit, mut ag_delete) = (false, false, false, false);
    let (mut add_file, mut open_att, mut remove_att) = (false, false, false);
    let (mut edit_html, mut edit_text) = (false, false);
    let mut link_click: Option<String> = None;
    let title = if cs.c.is_composing() { "Email Message" } else { "Email Message (read only)" };
    egui::Window::new(title).id(egui::Id::unique("email_compose")).default_size([980.0, 640.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(200.0);
                ui.label(RichText::new("E-mail Template").strong());
                egui::ScrollArea::vertical().id_salt("tpl_list").max_height(180.0).show(ui, |ui| {
                    for (i, t) in cs.c.templates.iter().enumerate() {
                        let r = ui.selectable_label(cs.template == Some(i), &t.description);
                        if r.clicked() {
                            cs.template = Some(i);
                        }
                        if r.double_clicked() {
                            tpl_edit = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    tpl_insert = ui.button("Insert").clicked();
                    tpl_add = ui.button("Add").clicked();
                    tpl_edit |= ui.button("Edit").clicked();
                    tpl_delete = ui.button("Delete").clicked();
                });
                ui.add_space(10.0);
                ui.label(RichText::new("Autograph").strong());
                egui::ScrollArea::vertical().id_salt("ag_list").max_height(160.0).show(ui, |ui| {
                    for (i, a) in cs.c.autographs.iter().enumerate() {
                        let r = ui.selectable_label(cs.autograph == Some(i), &a.description);
                        if r.clicked() {
                            cs.autograph = Some(i);
                        }
                        if r.double_clicked() {
                            ag_edit = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ag_insert = ui.button("Insert").clicked();
                    ag_add = ui.button("Add").clicked();
                    ag_edit |= ui.button("Edit").clicked();
                    ag_delete = ui.button("Delete").clicked();
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                let composing = cs.c.is_composing();
                let secure = cs.c.replying_to_secure;
                egui::Grid::new("compose_head").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                    for (k, val) in [("From:", &mut cs.c.msg.from_address), ("To:", &mut cs.c.msg.to_address), ("Cc:", &mut cs.c.msg.cc_address), ("Bcc:", &mut cs.c.msg.bcc_address)] {
                        ui.label(k);
                        ui.add_enabled(composing && !secure, TextEdit::singleline(val).desired_width(560.0));
                        ui.end_row();
                    }
                    ui.label("Subject:");
                    ui.add_enabled(composing, TextEdit::singleline(&mut cs.c.msg.subject).desired_width(560.0));
                    ui.end_row();
                    if let Some(p) = &cs.c.patient {
                        ui.label("Patient:");
                        ui.label(cd_core::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i));
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Attachments").strong());
                    add_file = ui.add_enabled(composing, Button::new("Add File")).clicked();
                    open_att = ui.add_enabled(cs.attach.is_some(), Button::new("Open")).clicked();
                    remove_att = ui.add_enabled(composing && cs.attach.is_some(), Button::new("Remove")).clicked();
                    for (i, a) in cs.c.attachments.iter().enumerate().filter(|(_, a)| a.displayed_file_name.to_lowercase() != "smime.p7s") {
                        let r = ui.selectable_label(cs.attach == Some(i), &a.displayed_file_name);
                        if r.clicked() {
                            cs.attach = Some(i);
                        }
                        if r.double_clicked() {
                            open_att = true;
                        }
                    }
                });
                let h = ui.available_height() - 34.0;
                egui::ScrollArea::vertical().id_salt("compose_body").max_height(h.max(120.0)).show(ui, |ui| {
                    if cs.c.is_html {
                        // The web browser view (InitializeHtmlEmail): the HTML shown as text.
                        egui::Frame::new().fill(ui.visuals().extreme_bg_color).inner_margin(6.0).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if let Some(u) = show_html(ui, &cs.c.html_text) {
                                link_click = Some(u);
                            }
                        });
                    } else {
                        let mut body = cs.c.msg.body_text.replace("\r\n", "\n");
                        if ui.add_enabled(composing, TextEdit::multiline(&mut body).desired_width(f32::INFINITY).desired_rows(18)).changed() {
                            cs.c.msg.body_text = body.replace('\n', "\r\n");
                        }
                    }
                });
                ui.horizontal(|ui| {
                    edit_html = ui.add_enabled(composing, Button::new("Edit HTML")).clicked();
                    edit_text = ui.add_enabled(composing && cs.c.is_html, Button::new("Edit Text")).on_hover_text("Show the message as text").clicked();
                    ui.separator();
                    send = ui.add_enabled(composing, Button::new("Send").min_size(vec2(75.0, 24.0))).clicked();
                    save = ui.add_enabled(composing && cs.c.can_save(), Button::new("Save").min_size(vec2(75.0, 24.0))).clicked();
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                });
            });
        });
    });
    let pick = |n: Option<usize>| -> Result<usize, String> { n.ok_or_else(|| "Please select an item first.".to_string()) };
    if tpl_insert {
        match pick(cs.template) {
            Err(e) => cs.notice = Some(e),
            Ok(i) => {
                if !cs.c.msg.body_text.is_empty() || !cs.c.msg.subject.is_empty() || !cs.c.attachments.is_empty() {
                    cs.ask = Some(Ask::ReplaceWithTemplate);
                } else if let Err(e) = s.compose_insert_template(&mut cs.c, i) {
                    cs.notice = Some(e.0);
                }
            }
        }
    }
    if tpl_add || tpl_edit || tpl_delete {
        if let Err(e) = s.require(cd_model::EnumPermType::Setup) {
            cs.notice = Some(e.0);
        } else if tpl_add {
            cs.template_edit = Some(EmailTemplate::default());
        } else {
            match pick(cs.template) {
                Err(e) => cs.notice = Some(e),
                Ok(i) if tpl_edit => cs.template_edit = cs.c.templates.get(i).cloned(),
                Ok(_) => cs.ask = Some(Ask::DeleteTemplate),
            }
        }
    }
    if ag_insert {
        match cs.autograph {
            None => cs.notice = Some("Please select an autograph before inserting.".into()),
            Some(i) => match cd_core::Session::compose_insert_autograph(&mut cs.c, i) {
                Ok(Some(_)) => cs.ask = Some(Ask::OpenEditHtml),
                Ok(None) => {}
                Err(e) => cs.notice = Some(e.0),
            },
        }
    }
    if ag_add {
        cs.autograph_edit = Some(EmailAutograph::default());
    }
    if ag_edit || ag_delete {
        match pick(cs.autograph) {
            Err(e) => cs.notice = Some(e),
            Ok(i) if ag_edit => cs.autograph_edit = cs.c.autographs.get(i).cloned(),
            Ok(_) => cs.ask = Some(Ask::DeleteAutograph),
        }
    }
    if add_file {
        if let Some(files) = rfd::FileDialog::new().pick_files() {
            for f in files {
                if let Err(e) = s.compose_add_file(&mut cs.c, &f.to_string_lossy()) {
                    cs.notice = Some(e.0);
                    break;
                }
            }
        }
    }
    if open_att {
        if let Some(a) = cs.attach.and_then(|i| cs.c.attachments.get(i)).cloned() {
            match s.attach_file_path(&a) {
                Ok(p) => {
                    if let Err(e) = super::printing::open_file(&p) {
                        cs.notice = Some(e);
                    }
                }
                Err(e) => cs.notice = Some(e.0),
            }
        }
    }
    if remove_att {
        if let Some(i) = cs.attach.take() {
            if i < cs.c.attachments.len() {
                cs.c.attachments.remove(i);
            }
        }
    }
    if edit_html {
        open_edit_html(s, cs);
    }
    if edit_text {
        // ChangeViewToPlainText.
        cs.c.is_html = false;
    }
    if let Some(u) = link_click {
        if let Err(e) = super::printing::open_file(&u) {
            cs.notice = Some(e);
        }
    }
    if send {
        if let Err(e) = s.compose_send(&cs.c) {
            cs.notice = Some(e.0);
        }
    }
    if save {
        match s.compose_save(&mut cs.c) {
            Ok(()) => cancel = true,
            Err(e) => cs.notice = Some(e.0),
        }
    }
    if cancel || !open {
        if let Err(e) = s.compose_close(&cs.c) {
            cs.notice = Some(e.0);
            return None;
        }
        return Some(cs.c.changed);
    }
    None
}

/// HTML shown as text (the program has no browser): headings and bold kept, links clickable, images as
/// placeholders. Returns a link clicked.
pub(super) fn show_html(ui: &mut egui::Ui, html: &str) -> Option<String> {
    super::email_tools::show_html_images(ui, html, None)
}

/// Show Images (butShowImages_Click): the message's picture parts put beside its HTML (inline ones linked by name),
/// a warning for parts that are not pictures, and its remote pictures fetched in the background.
fn show_message_images(s: &mut cd_core::Session, st: &mut EmailState) {
    let (Some((m, _)), Some(d)) = (&st.preview, &mut st.display) else { return };
    let Some(html) = d.html.clone() else { return };
    st.images_shown = true;
    if d.has_images {
        match s.email_show_images(m, &html) {
            Ok(shown) => {
                d.html = Some(shown.html);
                for (name, b) in shown.images {
                    st.imgs.add(&name, b);
                }
                if shown.unsafe_parts {
                    st.notice = Some(cd_core::email::UNSAFE_PARTS.into());
                }
            }
            Err(e) => {
                st.notice = Some(e.0);
                return;
            }
        }
    }
    let remote: Vec<String> = cd_core::email::remote_image_srcs(d.html.as_deref().unwrap_or("")).into_iter().filter(|u| !st.imgs.has(u)).collect();
    if !remote.is_empty() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for u in remote.into_iter().take(50) {
                if let Ok(b) = cd_core::email::fetch_remote_image(&u) {
                    if tx.send((u, b)).is_err() {
                        break;
                    }
                }
            }
        });
        st.remote = Some(rx);
    }
}

/// The selection (characters a..b) replaced by text; the cursor after it.
fn replace_sel(text: &str, a: usize, b: usize, ins: &str) -> (String, usize) {
    let c: Vec<char> = text.chars().collect();
    let (a, b) = (a.min(c.len()), b.min(c.len()));
    (c[..a].iter().collect::<String>() + ins + &c[b..].iter().collect::<String>(), a + ins.chars().count())
}

/// OpenEditHtmlWindow.
fn open_edit_html(s: &mut cd_core::Session, cs: &mut ComposeState) {
    let e = s.edit_html_open(&cs.c);
    let n = e.markup.chars().count();
    cs.edit_html = Some(EditHtmlState { shown: e.markup.clone(), e, sel: (n, n), put_cursor: None, link: None, notice: None, master: None, picker: None, table: None, imgs: super::email_tools::HtmlImages::local() });
}

/// The Edit HTML window (FormEmailEdit): the markup on the left, its preview on the right, the markup buttons, the
/// autographs, Raw HTML, Save and Cancel.
fn show_edit_html(ctx: &egui::Context, s: &mut cd_core::Session, cs: &mut ComposeState) {
    let autographs = cs.c.autographs.clone();
    let st = cs.edit_html.as_mut().unwrap();
    if let Some(msg) = st.notice.clone() {
        egui::Modal::new(egui::Id::unique("edit_html_notice")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(&msg);
            if ui.add(Button::new("OK").min_size(vec2(75.0, 24.0))).clicked() {
                st.notice = None;
            }
        });
        return;
    }
    if let Some((url, text)) = &mut st.link {
        let (mut ok, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("edit_html_link")).show(ctx, |ui| {
            ui.label(RichText::new("External Link").strong());
            egui::Grid::new("ext_link").num_columns(2).show(ui, |ui| {
                ui.label("URL");
                ui.add(TextEdit::singleline(url).desired_width(360.0));
                ui.end_row();
                ui.label("Display Text");
                ui.add(TextEdit::singleline(text).desired_width(360.0));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ok = ui.button("OK").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if ok {
            // Ext_Link_Click: the link replaces the selection; with both boxes blank the cursor goes inside href's quotes.
            let ins = format!("<a href=\"{url}\">{text}</a>");
            let blank = url.is_empty() && text.is_empty();
            let (a, b) = st.sel;
            let (out, _) = cd_core::markup::add_tag(&st.e.markup, a, b - a, &ins, "");
            let after = a + ins.chars().count();
            st.e.markup = out;
            st.put_cursor = Some(if blank { a + 11 } else { after });
            st.link = None;
        } else if cancel {
            st.link = None;
        }
        return;
    }
    if let Some(m) = &mut st.master {
        let mut notice = None;
        let r = super::email_tools::show_master(ctx, s, m, &mut notice);
        if notice.is_some() {
            st.notice = notice;
        }
        if r.is_some() {
            st.master = None;
        }
        return;
    }
    if let Some(p) = &mut st.picker {
        if let Some(r) = super::email_tools::show_picker(ctx, p) {
            st.picker = None;
            if let Some(name) = r {
                // Image_Click: the image goes in at the cursor, replacing nothing.
                let ins = cd_core::email::image_insert_text(&name, st.e.is_raw);
                let (a, _) = st.sel;
                let (out, cur) = cd_core::markup::add_tag(&st.e.markup, a, 0, &ins, "");
                st.e.markup = out;
                st.put_cursor = Some(cur);
            }
        }
        return;
    }
    if let Some(t) = &mut st.table {
        if let Some(done) = super::email_tools::show_table(ctx, t) {
            let at = t.at;
            st.table = None;
            if let super::email_tools::TableDone::Ok(m) = done {
                match at {
                    // TableOrDoubleClick: the table replaced, or removed.
                    Some(at) => {
                        st.e.markup = cd_core::markup_table::replace_table(&st.e.markup, at, m.map(|x| x.replace("\r\n", "\n")).as_deref());
                        st.put_cursor = Some(at.0.min(st.e.markup.chars().count()));
                    }
                    None => {
                        if let Some(m) = m {
                            let (a, _) = st.sel;
                            let (out, cur) = cd_core::markup::add_tag(&st.e.markup, a, 0, &m.replace("\r\n", "\n"), "");
                            st.e.markup = out;
                            st.put_cursor = Some(cur);
                        }
                    }
                }
            }
        }
        return;
    }
    let mut open = true;
    let (mut save, mut cancel) = (false, false);
    let mut tag: Option<(&str, &str)> = None;
    let mut insert: Option<String> = None;
    let (mut setup, mut image) = (false, false);
    // The cursor, and whether the Table button (not a double click) asked.
    let mut table_click: Option<(usize, bool)> = None;
    let mut clip: Option<&str> = None;
    let raw = st.e.is_raw;
    egui::Window::new("Edit HTML Email").id(egui::Id::unique("edit_html")).default_size([1100.0, 680.0]).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            if ui.button("Setup").clicked() {
                setup = true;
            }
            if ui.button("Link").on_hover_text("External link").clicked() {
                st.link = Some((String::new(), String::new()));
            }
            if ui.add_enabled(!raw, Button::new("Table")).clicked() {
                table_click = Some((st.sel.0, true));
            }
            if ui.button("Image").clicked() {
                image = true;
            }
            ui.menu_button("Autograph", |ui| {
                for a in &autographs {
                    if ui.button(&a.description).clicked() {
                        insert = Some(a.autograph_text.clone());
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui.button(RichText::new("B").strong()).clicked() {
                tag = Some(("<b>", "</b>"));
            }
            if ui.button(RichText::new("I").italics()).clicked() {
                tag = Some(("<i>", "</i>"));
            }
            if ui.add_enabled(!raw, Button::new("Color")).clicked() {
                tag = Some(("[[color:red|", "]]"));
            }
            if ui.add_enabled(!raw, Button::new("Font")).clicked() {
                tag = Some(("[[font:courier|", "]]"));
            }
            for (l, o, c) in [("H1", "<h1>", "</h1>"), ("H2", "<h2>", "</h2>"), ("H3", "<h3>", "</h3>")] {
                if ui.button(l).clicked() {
                    tag = Some((o, c));
                }
            }
            ui.separator();
            if ui.checkbox(&mut st.e.is_raw, "Raw HTML").changed() {
                s.edit_html_refresh(&mut st.e);
                st.shown = st.e.markup.clone();
            }
        });
        ui.separator();
        let h = ui.available_height() - 36.0;
        ui.columns(2, |cols| {
            egui::ScrollArea::vertical().id_salt("edit_html_text").max_height(h).show(&mut cols[0], |ui| {
                let id = egui::Id::unique("edit_html_markup");
                if ui.memory(|m| m.has_focus(id)) {
                    // textContentEmail_KeyPress: no typing inside a table; a tab is three spaces.
                    let blocked = cd_core::markup_table::typing_blocked(&st.e.markup, st.sel.0);
                    let mut refused = false;
                    ui.input_mut(|i| {
                        let mut out = Vec::with_capacity(i.events.len());
                        for ev in i.events.drain(..) {
                            let typing = matches!(&ev, egui::Event::Text(_) | egui::Event::Paste(_))
                                || matches!(&ev, egui::Event::Key { key: egui::Key::Enter | egui::Key::Backspace | egui::Key::Tab, pressed: true, .. });
                            if blocked && typing {
                                refused = true;
                                continue;
                            }
                            if matches!(&ev, egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. } if !modifiers.any()) {
                                out.push(egui::Event::Text("   ".into()));
                                continue;
                            }
                            if matches!(&ev, egui::Event::Key { key: egui::Key::Tab, .. }) {
                                continue;
                            }
                            out.push(ev);
                        }
                        i.events = out;
                    });
                    if refused {
                        st.notice = Some(cd_core::markup_table::NO_DIRECT_EDIT.into());
                    }
                }
                let out = TextEdit::multiline(&mut st.e.markup).id(id).code_editor().lock_focus(true).desired_width(f32::INFINITY).desired_rows(30).show(ui);
                if out.response.double_clicked() {
                    if let Some(r) = out.cursor_range {
                        table_click = Some((r.primary.index.into(), false));
                    }
                }
                if let Some(at) = st.put_cursor.take() {
                    let mut state = out.state.clone();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at))));
                    state.store(ui.ctx(), id);
                    out.response.request_focus();
                    st.sel = (at, at);
                } else if let Some(r) = out.cursor_range {
                    let (a, b) = (r.primary.index.min(r.secondary.index), r.primary.index.max(r.secondary.index));
                    st.sel = (a.into(), b.into());
                }
            });
            egui::ScrollArea::vertical().id_salt("edit_html_preview").max_height(h).show(&mut cols[1], |ui| match &st.e.preview {
                Some(p) => {
                    super::email_tools::show_html_images(ui, p, Some(&mut st.imgs));
                }
                None => {
                    ui.label(RichText::new("The markup cannot be shown as HTML yet.").weak());
                }
            });
        });
        ui.horizontal(|ui| {
            for l in ["Cut", "Copy", "Paste", "Undo"] {
                if ui.button(l).clicked() {
                    clip = Some(l);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
                save = ui.add(Button::new("Save").min_size(vec2(75.0, 24.0))).clicked();
            });
        });
    });
    if setup {
        // Setup_Click.
        match s.email_master_template() {
            Ok(text) => st.master = Some(super::email_tools::MasterState { text }),
            Err(e) => st.notice = Some(e.0),
        }
    }
    if image {
        // Image_Click: the email images folder, then the picker.
        match s.email_image_path().and_then(super::email_tools::PickerState::new) {
            Ok(p) => st.picker = Some(p),
            Err(e) => st.notice = Some(format!("Unable to find Email Images folder\r\n{e}")),
        }
    }
    if let Some((idx, from_button)) = table_click {
        // Table_Click / a double click: the table at the cursor, else (from the button) a new one.
        match cd_core::markup_table::table_at(&st.e.markup, idx) {
            Some(at) => {
                let text: String = st.e.markup.chars().skip(at.0).take(at.1).collect();
                st.table = Some(super::email_tools::TableState::open(&text, Some(at)));
            }
            None if from_button => {
                st.table = Some(super::email_tools::TableState::open(cd_core::markup::NEW_TABLE, None));
            }
            None => {}
        }
    }
    if let Some(l) = clip {
        let id = egui::Id::unique("edit_html_markup");
        let (a, b) = st.sel;
        let chars: Vec<char> = st.e.markup.chars().collect();
        let selected: String = chars[a.min(chars.len())..b.min(chars.len())].iter().collect();
        match l {
            "Copy" => ctx.copy_text(selected),
            "Cut" => {
                ctx.copy_text(selected);
                let (out, cur) = replace_sel(&st.e.markup, a, b, "");
                st.e.markup = out;
                st.put_cursor = Some(cur);
            }
            "Paste" => {
                if let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                    let t = t.replace("\r\n", "\n");
                    let (out, cur) = replace_sel(&st.e.markup, a, b, &t);
                    st.e.markup = out;
                    st.put_cursor = Some(cur);
                }
            }
            _ => {
                if let Some(mut state) = TextEdit::load_state(ctx, id) {
                    let mut undoer = state.undoer();
                    let range = state.cursor.char_range().unwrap_or_default();
                    if let Some((r, text)) = undoer.undo(&(range, st.e.markup.clone())) {
                        st.e.markup = text.clone();
                        st.put_cursor = Some(r.primary.index.into());
                    }
                    state.set_undoer(undoer);
                    state.store(ctx, id);
                }
            }
        }
    }
    if let Some((o, c)) = tag {
        let (a, b) = st.sel;
        let (out, cur) = cd_core::markup::add_tag(&st.e.markup, a, b - a, o, c);
        st.e.markup = out;
        st.put_cursor = Some(cur);
    }
    if let Some(t) = insert {
        // InsertAutograph / a new table: the text goes in at the cursor.
        let (a, b) = st.sel;
        let (out, cur) = cd_core::markup::add_tag(&st.e.markup, a, b - a, &t, "");
        st.e.markup = out;
        st.put_cursor = Some(cur);
    }
    if st.e.markup != st.shown {
        s.edit_html_refresh(&mut st.e);
        st.shown = st.e.markup.clone();
    }
    if save {
        let mut e = st.e.clone();
        match s.edit_html_save(&mut e, &mut cs.c) {
            Ok(()) => cs.edit_html = None,
            Err(err) => st.notice = Some(err.0),
        }
        return;
    }
    if cancel || !open {
        cs.edit_html = None;
    }
}
