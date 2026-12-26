//! Setup > Security (the users list with its filters, the user groups, the permission tree with Set All / Set None,
//! date-limited permissions, adjustment types denied, the user window with its password window, Copy User, the user
//! group window) and Setup > Global Security Settings with the global lock date.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::grid::{cells, Grid};
use cd_core::setup_security::{password_strength, GlobalSecurity, PermClick, SecurityView, UserEdit};
use cd_model::{Def, GroupPermission, UserGroup};
use eframe::egui::{self, vec2, Button, ComboBox, RichText, TextEdit};

/// The date window (FormGroupPermEdit).
pub(super) struct DatesEdit {
    perm: GroupPermission,
    date: String,
    days: String,
}

/// The password window, for the user window or for Copy User.
pub(super) struct PasswordEdit {
    text: String,
    show: bool,
    for_copy: Option<i64>,
}

/// The adjustment types picker.
pub(super) struct AdjPick {
    group: i64,
    defs: Vec<Def>,
    chosen: Vec<bool>,
}

/// The global lock date window.
pub(super) struct LockEdit {
    date: String,
    days: String,
    admin: bool,
    ask_years: bool,
}

/// The group's open windows.
#[derive(Default)]
pub(super) struct State {
    pub(super) view: Option<SecurityView>,
    /// 0 Users, 1 User Groups.
    pub(super) tab: usize,
    pub(super) dates: Option<DatesEdit>,
    pub(super) adj: Option<AdjPick>,
    pub(super) group: Option<(UserGroup, bool)>,
    pub(super) user: Option<UserEdit>,
    pub(super) password: Option<PasswordEdit>,
    pub(super) ask_unlock: bool,
    pub(super) global: Option<GlobalSecurity>,
    pub(super) ask_weak: bool,
    pub(super) lock: Option<LockEdit>,
    pub(super) notice: Option<String>,
}

fn glyph(status: u8) -> &'static str {
    match status {
        2 => "[x]",
        3 => "[-]",
        _ => "[  ]",
    }
}

impl Main {
    pub(super) fn setup_security_menu(&mut self, ui: &mut egui::Ui, lists: bool) {
        if lists {
            return;
        }
        if ui.button("Security").clicked() {
            ui.close();
            match self.session.security_open() {
                Ok(v) => self.setup_security.view = Some(v),
                Err(e) => self.info = Some(e.0),
            }
        }
    }

    pub(super) fn setup_security_show(&mut self, ctx: &egui::Context) -> Outcome<()> {
        let st = &mut self.setup_security;
        let s = &mut self.session;
        if let Some(m) = st.notice.clone() {
            egui::Modal::new(egui::Id::unique("ss_notice")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(&m);
                if ui.button("OK").clicked() {
                    st.notice = None;
                }
            });
            return Ok(());
        }
        // Add User and Global Security Settings also open on their own (Setup > Security > Add User).
        if st.view.is_none() && st.user.is_none() && st.password.is_none() && !st.ask_unlock && st.global.is_none() && st.lock.is_none() {
            return Ok(());
        }
        let max = ctx.content_rect().size() - vec2(20.0, 40.0);

        // The password window.
        if let Some(p) = &mut st.password {
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            egui::Window::new("Change Password").id(egui::Id::unique("ss_pw")).resizable(false).collapsible(false).open(&mut open).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("New Password");
                    ui.add(TextEdit::singleline(&mut p.text).password(!p.show).desired_width(200.0));
                });
                ui.checkbox(&mut p.show, "Show");
                let why = password_strength(&p.text, false);
                ui.label(RichText::new(if why.is_empty() { "Strong password".to_string() } else { why }).small().weak());
                ui.horizontal(|ui| {
                    save = ui.button("Save").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if save {
                let text = p.text.clone();
                match p.for_copy {
                    Some(from) => match st.view.as_mut().map(|v| s.security_user_copy(v, from, &text)) {
                        Some(Err(e)) => st.notice = Some(e.0),
                        _ => st.password = None,
                    },
                    None => {
                        if let Some(u) = &mut st.user {
                            match s.security_password_set(u, &text) {
                                Ok(()) => st.password = None,
                                Err(e) => st.notice = Some(e.0),
                            }
                        }
                    }
                }
            } else if cancel || !open {
                st.password = None;
            }
            return Ok(());
        }
        if st.ask_unlock {
            let mut answer = None;
            egui::Modal::new(egui::Id::unique("ss_unlock")).show(ctx, |ui| {
                ui.label("Users can become locked when invalid credentials have been entered several times in a row.\nUnlock this user so that more log in attempts can be made?");
                ui.horizontal(|ui| {
                    if ui.button("Yes").clicked() {
                        answer = Some(true);
                    }
                    if ui.button("No").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(a) = answer {
                st.ask_unlock = false;
                if a {
                    if let Some(u) = &mut st.user {
                        st.notice = Some(match s.security_user_unlock(u) {
                            Ok(()) => "User has been unlocked.".into(),
                            Err(e) => e.0,
                        });
                    }
                }
            }
            return Ok(());
        }
        // The user window.
        if let Some(u) = &mut st.user {
            let mut open = true;
            let (mut save, mut cancel, mut pw, mut unlock) = (false, false, false, false);
            let title = if u.is_new { "Add User" } else { "Edit User" };
            egui::Window::new(title).id(egui::Id::unique("ss_user")).default_size([720.0, 560.0]).max_size(max).open(&mut open).show(ctx, |ui| {
                egui::Grid::new("ss_user_f").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("User Name");
                    ui.add(TextEdit::singleline(&mut u.user.user_name).desired_width(220.0));
                    ui.end_row();
                    ui.label("Password");
                    // Add User without SecurityAdmin: no password or unlock button, and a reset is required.
                    let limited = u.from_add_user && !u.add_user_admin;
                    ui.horizontal(|ui| {
                        let set = !u.user.password.is_empty() || u.password_typed.is_some();
                        if !limited {
                            pw = ui.button(if set { "Change Password" } else { "Create Password" }).clicked();
                        }
                        if !limited && (u.user.failed_attempts > 0 || u.user.date_t_fail.and_utc().timestamp() > 0) {
                            unlock = ui.add_enabled(!u.is_new, Button::new("Unlock")).clicked();
                        }
                    });
                    ui.end_row();
                    ui.label("Logoff after minutes");
                    ui.add(TextEdit::singleline(&mut u.logoff).desired_width(60.0));
                    ui.end_row();
                    ui.label("Badge ID");
                    ui.add(TextEdit::singleline(&mut u.user.badge_id).desired_width(120.0));
                    ui.end_row();
                    ui.label("");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut u.user.is_hidden, "Is Hidden");
                        ui.add_enabled(!limited, egui::Checkbox::new(&mut u.user.is_password_reset_required, "Require password reset"));
                    });
                    ui.end_row();
                    ui.label("Clinic");
                    ui.add_enabled(false, egui::Label::new("Clinics are off"));
                    ui.end_row();
                });
                ui.separator();
                ui.columns(4, |c| {
                    c[0].label("User Group");
                    egui::ScrollArea::vertical().id_salt("ss_ug").max_height(220.0).show(&mut c[0], |ui| {
                        for g in &u.groups {
                            let mut on = u.selected_groups.contains(&g.user_group_num);
                            if ui.selectable_label(on, &g.description).clicked() {
                                on = !on;
                                if on {
                                    u.selected_groups.push(g.user_group_num);
                                } else {
                                    u.selected_groups.retain(|x| *x != g.user_group_num);
                                }
                            }
                        }
                    });
                    c[1].label("Employee");
                    egui::ScrollArea::vertical().id_salt("ss_ue").max_height(220.0).show(&mut c[1], |ui| {
                        if ui.selectable_label(u.emp_index == 0, "none").clicked() {
                            u.emp_index = 0;
                        }
                        for (i, e) in u.emps.iter().enumerate() {
                            if ui.selectable_label(u.emp_index == i + 1, format!("{} {}", e.f_name, e.l_name)).clicked() {
                                u.emp_index = i + 1;
                            }
                        }
                    });
                    c[2].label("Provider");
                    egui::ScrollArea::vertical().id_salt("ss_up").max_height(220.0).show(&mut c[2], |ui| {
                        if ui.selectable_label(u.prov_index == 0, "none").clicked() {
                            u.prov_index = 0;
                        }
                        for (i, p) in u.provs.iter().enumerate() {
                            if ui.selectable_label(u.prov_index == i + 1, &p.abbr).clicked() {
                                u.prov_index = i + 1;
                            }
                        }
                    });
                    c[3].label("Alert Subscriptions");
                    egui::ScrollArea::vertical().id_salt("ss_ua").max_height(220.0).show(&mut c[3], |ui| {
                        for (i, a) in u.alert_cats.iter().enumerate() {
                            ui.checkbox(&mut u.alert_selected[i], &a.description);
                        }
                    });
                });
                if u.clinics_on {
                    // The Clinics tab: User Default Clinic (All or one), the clinics the user is restricted to (only
                    // with a clinic picked), and the alert clinics.
                    ui.separator();
                    ui.columns(3, |c| {
                        c[0].label("User Default Clinic");
                        egui::ScrollArea::vertical().id_salt("ss_ucd").max_height(140.0).show(&mut c[0], |ui| {
                            if ui.selectable_label(u.clinic_default == Some(0), "All").clicked() {
                                u.clinic_default = Some(0);
                                u.clinic_multi.iter_mut().for_each(|x| *x = false);
                            }
                            for (i, cl) in u.clinics.iter().enumerate() {
                                if ui.selectable_label(u.clinic_default == Some(i + 1), &cl.abbr).clicked() {
                                    u.clinic_default = Some(i + 1);
                                }
                            }
                        });
                        c[1].label("User Restricted to these Clinics");
                        let multi_on = u.clinic_default.is_some_and(|d| d != 0);
                        egui::ScrollArea::vertical().id_salt("ss_ucm").max_height(140.0).show(&mut c[1], |ui| {
                            ui.add_enabled_ui(multi_on, |ui| {
                                for (i, cl) in u.clinics.iter().enumerate() {
                                    ui.checkbox(&mut u.clinic_multi[i], &cl.abbr);
                                }
                            });
                        });
                        c[2].label("Alert Clinics");
                        egui::ScrollArea::vertical().id_salt("ss_uac").max_height(140.0).show(&mut c[2], |ui| {
                            ui.checkbox(&mut u.alert_clinics[0], "All");
                            ui.checkbox(&mut u.alert_clinics[1], "Headquarters");
                            for (i, cl) in u.clinics.iter().enumerate() {
                                ui.checkbox(&mut u.alert_clinics[i + 2], &cl.abbr);
                            }
                        });
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add(Button::new("Save").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
            if pw {
                st.password = Some(PasswordEdit { text: String::new(), show: false, for_copy: None });
            } else if unlock {
                st.ask_unlock = true;
            } else if save {
                match s.security_user_save(u) {
                    Ok(()) => {
                        st.user = None;
                        if let Some(Err(e)) = st.view.as_mut().map(|v| s.security_refresh(v)) {
                            st.notice = Some(e.0);
                        }
                    }
                    Err(e) => st.notice = Some(e.0),
                }
            } else if cancel || !open {
                st.user = None;
            }
            return Ok(());
        }
        // The user group window.
        if let (Some((g, is_new)), Some(v)) = (&mut st.group, st.view.as_mut()) {
            let mut open = true;
            let (mut save, mut delete, mut cancel) = (false, false, false);
            egui::Window::new("User Group").id(egui::Id::unique("ss_grp")).resizable(false).open(&mut open).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Description");
                    ui.add(TextEdit::singleline(&mut g.description).desired_width(260.0));
                });
                ui.horizontal(|ui| {
                    delete = ui.add_enabled(!*is_new, Button::new("Delete")).clicked();
                    save = ui.button("Save").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            let r = if save {
                Some(s.security_group_save(v, g, *is_new))
            } else if delete {
                Some(s.security_group_delete(v, g))
            } else {
                None
            };
            match r {
                Some(Ok(())) => st.group = None,
                Some(Err(e)) => st.notice = Some(e.0),
                None if cancel || !open => st.group = None,
                None => {}
            }
            return Ok(());
        }
        // The date window.
        if let (Some(d), Some(v)) = (&mut st.dates, st.view.as_mut()) {
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            egui::Window::new("Edit Permissions").id(egui::Id::unique("ss_dates")).resizable(false).open(&mut open).show(ctx, |ui| {
                ui.label(cd_core::setup_security::tree::perm_desc(d.perm.perm_type.0));
                egui::Grid::new("ss_dates_f").num_columns(2).show(ui, |ui| {
                    ui.label("Date");
                    if ui.add(TextEdit::singleline(&mut d.date).desired_width(100.0)).changed() {
                        d.days.clear();
                    }
                    ui.end_row();
                    ui.label("Days");
                    if ui.add(TextEdit::singleline(&mut d.days).desired_width(60.0)).changed() {
                        d.date.clear();
                    }
                    ui.end_row();
                });
                ui.label(RichText::new("Only allow changes to items newer than the date or days above.  Leave both blank for no limit.").small().weak());
                ui.horizontal(|ui| {
                    save = ui.button("Save").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if save {
                match s.security_perm_dates(v, d.perm.clone(), &d.date, &d.days) {
                    Ok(()) => st.dates = None,
                    Err(e) => st.notice = Some(e.0),
                }
            } else if cancel || !open {
                st.dates = None;
            }
            return Ok(());
        }
        // The adjustment types picker.
        if let (Some(a), Some(v)) = (&mut st.adj, st.view.as_mut()) {
            let mut open = true;
            let (mut ok, mut cancel) = (false, false);
            egui::Window::new("Adjustment Types Denied").id(egui::Id::unique("ss_adj")).max_size(max).open(&mut open).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (i, d) in a.defs.iter().enumerate() {
                        ui.checkbox(&mut a.chosen[i], &d.item_name);
                    }
                });
                ui.horizontal(|ui| {
                    ok = ui.button("OK").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if ok {
                let chosen: Vec<i64> = a.defs.iter().zip(&a.chosen).filter(|(_, c)| **c).map(|(d, _)| d.def_num).collect();
                match s.security_adj_types_save(v, a.group, &chosen) {
                    Ok(()) => st.adj = None,
                    Err(e) => st.notice = Some(e.0),
                }
            } else if cancel || !open {
                st.adj = None;
            }
            return Ok(());
        }
        // The lock date window.
        if let Some(l) = &mut st.lock {
            if l.ask_years {
                let mut answer: Option<Option<bool>> = None;
                egui::Modal::new(egui::Id::unique("ss_years")).show(ctx, |ui| {
                    ui.label("Lock days set to greater than ten years, would you like to disable lock days instead?");
                    ui.horizontal(|ui| {
                        if ui.button("Yes").clicked() {
                            answer = Some(Some(true));
                        }
                        if ui.button("No").clicked() {
                            answer = Some(Some(false));
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(None);
                        }
                    });
                });
                if let Some(a) = answer {
                    l.ask_years = false;
                    if let Some(yes) = a {
                        match s.security_lock_save(&l.date, &l.days, l.admin, Some(yes)) {
                            Ok(()) => st.lock = None,
                            Err(e) => st.notice = Some(e.0),
                        }
                    }
                }
                return Ok(());
            }
            let mut open = true;
            let (mut save, mut cancel) = (false, false);
            egui::Window::new("Security Lock").id(egui::Id::unique("ss_lock")).resizable(false).open(&mut open).show(ctx, |ui| {
                ui.label("Lock all transactions before the date, or older than the days.");
                egui::Grid::new("ss_lock_f").num_columns(2).show(ui, |ui| {
                    ui.label("Date");
                    if ui.add(TextEdit::singleline(&mut l.date).desired_width(100.0)).changed() {
                        l.days.clear();
                    }
                    ui.end_row();
                    ui.label("Days");
                    if ui.add(TextEdit::singleline(&mut l.days).desired_width(60.0)).changed() {
                        l.date.clear();
                    }
                    ui.end_row();
                });
                ui.checkbox(&mut l.admin, "Lock includes administrators");
                ui.horizontal(|ui| {
                    save = ui.button("Save").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if save {
                if l.days.trim().parse::<i64>().is_ok_and(|d| d > 3650) {
                    l.ask_years = true;
                } else {
                    match s.security_lock_save(&l.date, &l.days, l.admin, Some(true)) {
                        Ok(()) => st.lock = None,
                        Err(e) => st.notice = Some(e.0),
                    }
                }
            } else if cancel || !open {
                st.lock = None;
            }
            return Ok(());
        }
        // Global Security Settings.
        if let Some(g) = &mut st.global {
            if st.ask_weak {
                let mut answer = None;
                egui::Modal::new(egui::Id::unique("ss_weak")).show(ctx, |ui| {
                    ui.label("Warning: If this setting is re-enabled, all users with weak passwords will be required to change their password.");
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
                    st.ask_weak = false;
                    if !a {
                        g.must_be_strong = true;
                    }
                }
                return Ok(());
            }
            let mut open = true;
            let (mut save, mut cancel, mut lock) = (false, false, false);
            let was_strong = g.must_be_strong;
            egui::Window::new("Global Security Settings").id(egui::Id::unique("ss_global")).default_size([560.0, 560.0]).max_size(max).open(&mut open).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height((max.y - 120.0).max(200.0)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Automatic logoff time in minutes (0 to disable)");
                        ui.add(TextEdit::singleline(&mut g.logoff_minutes).desired_width(50.0));
                    });
                    ui.checkbox(&mut g.allow_override, "Allow user override for automatic logoff");
                    ui.checkbox(&mut g.logoff_windows, "Log off when Windows logs off");
                    ui.checkbox(&mut g.must_be_strong, "Passwords must be strong");
                    ui.checkbox(&mut g.include_special, "Strong passwords require a special character");
                    ui.checkbox(&mut g.weak_to_strong, "Force password change if not strong");
                    ui.checkbox(&mut g.manual_user_name, "Manually enter log on credentials");
                    ui.checkbox(&mut g.badge_password, "Require password with badge log on");
                    ui.separator();
                    ui.checkbox(&mut g.timecard_security, "Time card security enabled");
                    ui.add_enabled_ui(g.timecard_security, |ui| {
                        if ui.checkbox(&mut g.cant_edit_past, "Users cannot edit their own time card for past pay periods").changed() && g.cant_edit_past {
                            g.cant_edit_own = false;
                        }
                        if ui.checkbox(&mut g.cant_edit_own, "Users cannot edit their own time card").changed() && g.cant_edit_own {
                            g.cant_edit_past = false;
                        }
                    });
                    ui.separator();
                    ui.add_enabled_ui(false, |ui| {
                        ui.checkbox(&mut g.domain_enabled, "Domain log on (not built yet in this program)");
                    });
                    ui.checkbox(&mut g.disable_backup_reminder, "Disable monthly backup reminder");
                    ui.horizontal(|ui| {
                        ui.label("Default user group for new users");
                        let label = g.default_group.and_then(|i| g.groups.get(i)).map_or(String::new(), |x| x.description.clone());
                        ComboBox::from_id_salt("ss_defgrp").selected_text(label).show_ui(ui, |ui| {
                            if ui.selectable_label(g.default_group.is_none(), "").clicked() {
                                g.default_group = None;
                            }
                            for (i, x) in g.groups.iter().enumerate() {
                                if ui.selectable_label(g.default_group == Some(i), &x.description).clicked() {
                                    g.default_group = Some(i);
                                }
                            }
                        });
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        let shown = if !g.lock_date.is_empty() { format!("Date: {}", g.lock_date) } else if !g.lock_days.is_empty() { format!("Days: {}", g.lock_days) } else { "None".into() };
                        ui.label(format!("Global lock: {shown}"));
                        lock = ui.add_enabled(!g.lock_locked, Button::new("Change")).clicked();
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                    save = ui.add(Button::new("Save").min_size(vec2(80.0, 26.0))).clicked();
                });
            });
            if was_strong && !g.must_be_strong {
                st.ask_weak = true;
            }
            if lock {
                st.lock = Some(LockEdit { date: g.lock_date.clone(), days: g.lock_days.clone(), admin: false, ask_years: false });
                if let Ok(x) = s.global_security_open() {
                    if let Some(l) = &mut st.lock {
                        l.admin = s.db.pref("SecurityLockIncludesAdmin").ok().flatten().as_deref() == Some("1");
                        l.date = x.lock_date;
                        l.days = x.lock_days;
                    }
                }
            } else if save {
                match s.global_security_save(g) {
                    Ok(()) => st.global = None,
                    Err(e) => st.notice = Some(e.0),
                }
            } else if cancel || !open {
                st.global = None;
            }
            // After the lock window, the label shows the saved values.
            if st.lock.is_none() && st.global.is_some() && lock {
                if let (Ok(x), Some(g)) = (s.global_security_open(), &mut st.global) {
                    g.lock_date = x.lock_date;
                    g.lock_days = x.lock_days;
                }
            }
            return Ok(());
        }

        // The Security window.
        let Some(v) = &mut st.view else { return Ok(()) };
        let mut open = true;
        let mut close = false;
        let mut action: Option<Action> = None;
        egui::Window::new("Security").id(egui::Id::unique("ss_main")).default_size([1180.0, 700.0]).max_size(max).resizable(false).open(&mut open).show(ctx, |ui| {
            let h = (ui.available_height() - 80.0).max(240.0);
            let full_w = ui.available_width();
            let tree_w = (max.x - 720.0).clamp(300.0, 520.0);
            ui.horizontal(|ui| {
                if ui.selectable_label(st.tab == 0, "Users").clicked() {
                    st.tab = 0;
                }
                if ui.selectable_label(st.tab == 1, "User Groups").clicked() {
                    st.tab = 1;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Global Security Settings").clicked() {
                        action = Some(Action::Global);
                    }
                });
            });
            ui.separator();
            let groups_for_tree: Vec<i64> = if st.tab == 0 { v.selected_user.map(|u| v.groups_of(u)).unwrap_or_default() } else { v.selected_group.into_iter().collect() };
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(660.0);
                    if st.tab == 0 {
                        ui.horizontal(|ui| {
                            ui.label("Show");
                            let cur = cd_core::setup_security::FILTERS[v.filter];
                            ComboBox::from_id_salt("ss_show").selected_text(cur).show_ui(ui, |ui| {
                                for (i, f) in v.filters() {
                                    ui.selectable_value(&mut v.filter, i, f);
                                }
                            });
                            ui.label("Group");
                            let gl = v.group_filter.and_then(|n| v.groups.iter().find(|g| g.user_group_num == n)).map_or("All".to_string(), |g| g.description.clone());
                            ComboBox::from_id_salt("ss_grpf").selected_text(gl).width(140.0).show_ui(ui, |ui| {
                                ui.selectable_value(&mut v.group_filter, None, "All");
                                for g in v.groups.clone() {
                                    ui.selectable_value(&mut v.group_filter, Some(g.user_group_num), g.description);
                                }
                            });
                            ui.label("Search");
                            ui.add(TextEdit::singleline(&mut v.search).desired_width(110.0));
                            ui.checkbox(&mut v.show_hidden, "Show Hidden");
                            if v.clinics_on {
                                ui.label("Clinic");
                                let cl = if v.clinic_filter == 0 { "All Clinics".to_string() } else { v.clinics.get(v.clinic_filter - 1).map(|c| c.1.clone()).unwrap_or_default() };
                                ComboBox::from_id_salt("ss_clinicf").selected_text(cl).width(110.0).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut v.clinic_filter, 0, "All Clinics");
                                    for (i, c) in v.clinics.clone().into_iter().enumerate() {
                                        ui.selectable_value(&mut v.clinic_filter, i + 1, c.1);
                                    }
                                });
                            }
                        });
                        let rows = v.user_rows();
                        let mut cols: Vec<(&str, f32)> = vec![("Username", 130.0), ("Employee", 150.0), ("Provider", 190.0)];
                        if v.clinics_on {
                            cols.push(("Clinic", 80.0));
                            cols.push(("Clinic Restr", 50.0));
                        }
                        cols.push(("Strong Pwd", 70.0));
                        let mut g = Grid::new("Users", &cols);
                        for (_, c) in &rows {
                            g.add(cells(c.clone()));
                        }
                        let sel = v.selected_user.and_then(|u| rows.iter().position(|r| r.0 == u));
                        let (rect, _) = ui.allocate_exact_size(vec2(520.0, h - 70.0), egui::Sense::hover());
                        ui.horizontal(|ui| {
                            if ui.button("Add User").clicked() {
                                action = Some(Action::AddUser);
                            }
                            if ui.add_enabled(v.selected_user.is_some(), Button::new("Copy User")).clicked() {
                                action = Some(Action::CopyUser);
                            }
                        });
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
                        let r = widgets::grid(&mut child, "ss_users", &g, sel);
                        if let Some(i) = r.clicked {
                            v.selected_user = rows.get(i).map(|x| x.0);
                        }
                        if let Some(i) = r.double_clicked {
                            action = rows.get(i).map(|x| Action::EditUser(x.0));
                        }
                    } else {
                        ui.horizontal(|ui| {
                            if ui.button("Add Group").clicked() {
                                action = Some(Action::AddGroup);
                            }
                            if ui.add_enabled(v.selected_group.is_some(), Button::new("Edit Group")).clicked() {
                                action = Some(Action::EditGroup);
                            }
                        });
                        ui.label("User Groups");
                        egui::ScrollArea::vertical().id_salt("ss_glist").max_height((h - 220.0).max(120.0)).show(ui, |ui| {
                            for g in v.groups.clone() {
                                let r = ui.selectable_label(v.selected_group == Some(g.user_group_num), &g.description);
                                if r.clicked() {
                                    v.selected_group = Some(g.user_group_num);
                                }
                                if r.double_clicked() {
                                    action = Some(Action::EditGroup);
                                }
                            }
                        });
                        ui.separator();
                        ui.label("Users currently associated");
                        egui::ScrollArea::vertical().id_salt("ss_assoc").max_height(140.0).show(ui, |ui| {
                            if let Some(g) = v.selected_group {
                                for n in v.associated(g) {
                                    ui.label(n);
                                }
                            }
                        });
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(tree_w);
                    let editable = st.tab == 1 && groups_for_tree.len() == 1;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Permissions").strong());
                        if editable {
                            if ui.button("Set All").clicked() {
                                action = Some(Action::SetAll(groups_for_tree[0]));
                            }
                            if ui.button("Set None").clicked() {
                                action = Some(Action::SetNone(groups_for_tree[0]));
                            }
                        }
                    });
                    egui::ScrollArea::vertical().id_salt("ss_tree").max_height(h - 30.0).max_width(tree_w).auto_shrink([false, false]).show(ui, |ui| {
                        for row in v.tree(&groups_for_tree) {
                            ui.horizontal(|ui| {
                                ui.add_space(row.depth as f32 * 18.0);
                                if row.perm < 0 {
                                    ui.label(RichText::new(&row.text).strong());
                                    return;
                                }
                                let b = ui.add_enabled(editable, Button::new(RichText::new(glyph(row.status)).monospace()).small().frame(false));
                                if b.clicked() {
                                    action = Some(Action::Click(groups_for_tree[0], row.clone()));
                                }
                                let l = ui.add(egui::Label::new(&row.text).sense(egui::Sense::click()));
                                if editable && l.double_clicked() && row.status == 2 {
                                    action = Some(Action::Dates(groups_for_tree[0], row.perm));
                                }
                            });
                        }
                    });
                });
            });
            ui.allocate_ui_with_layout(vec2(full_w, 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Button::new("Close").min_size(vec2(80.0, 26.0))).clicked();
            });
        });
        let r: cd_core::Result<()> = (|| {
            match action {
                Some(Action::Global) => st.global = Some(s.global_security_open()?),
                Some(Action::AddUser) => st.user = Some(s.security_user_open(None)?),
                Some(Action::EditUser(u)) => st.user = Some(s.security_user_open(Some(u))?),
                Some(Action::CopyUser) => st.password = Some(PasswordEdit { text: String::new(), show: false, for_copy: v.selected_user }),
                Some(Action::AddGroup) => st.group = Some((UserGroup::default(), true)),
                Some(Action::EditGroup) => st.group = v.selected_group.and_then(|n| v.groups.iter().find(|g| g.user_group_num == n).cloned()).map(|g| (g, false)),
                Some(Action::SetAll(g)) => s.security_set_all(v, g)?,
                Some(Action::SetNone(g)) => s.security_set_none(v, g)?,
                Some(Action::Dates(g, p)) => {
                    if let Some(perm) = s.security_perm_for_dates(g, p)? {
                        st.dates = Some(DatesEdit {
                            date: if perm.newer_date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() > -2_524_608_000 { cd_core::format::short_date_raw(perm.newer_date) } else { String::new() },
                            days: if perm.newer_days > 0 { perm.newer_days.to_string() } else { String::new() },
                            perm,
                        });
                    }
                }
                Some(Action::Click(g, row)) => match s.security_perm_click(v, g, &row)? {
                    PermClick::Done => {}
                    PermClick::Dates(perm) => st.dates = Some(DatesEdit { perm, date: String::new(), days: String::new() }),
                    PermClick::AdjTypes => {
                        let (defs, chosen) = s.security_adj_types(g)?;
                        let chosen = defs.iter().map(|d| chosen.contains(&d.def_num)).collect();
                        st.adj = Some(AdjPick { group: g, defs, chosen });
                    }
                    PermClick::Reports => st.notice = Some("The report permissions window (Reports Setup) is not built yet in this program.".into()),
                },
                None => {}
            }
            Ok(())
        })();
        if let Err(e) = r {
            st.notice = Some(e.0);
        }
        if close || !open {
            let r = s.security_close();
            st.view = None;
            if let Err(e) = r {
                st.notice = Some(e.0);
            }
        }
        Ok(())
    }
}

enum Action {
    Global,
    AddUser,
    EditUser(i64),
    CopyUser,
    AddGroup,
    EditGroup,
    SetAll(i64),
    SetNone(i64),
    Dates(i64, i64),
    Click(i64, cd_core::setup_security::TreeRow),
}

