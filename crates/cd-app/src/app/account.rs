//! The Account module (ControlAccount in 24.3): the aging panel, the ledger, the family's balances, the financial
//! notes, the date range and proc breakdown options. Adjustments open the Edit Adjustment window; the other toolbar
//! windows (payments, claims, payment plans, statements) are not built yet and say so.
use super::shell::Main;
use super::widgets;
use super::Outcome;
use cd_core::account::{account_grid, family_grid, AccountData, AgingPanel};
use cd_core::format::parse_short_date;
use cd_core::grid::Grid;
use cd_core::Session;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

pub(super) struct AccountView {
    pub pat_num: i64,
    /// The whole family in one ledger ("Entire Family" chosen).
    pub intermingled: bool,
    pub show_detail: bool,
    pub date_start: String,
    pub date_end: String,
    pub data: AccountData,
    pub panel: AgingPanel,
    pub grid: Grid,
    pub fam_grid: Grid,
    pub selected: Vec<usize>,
    pub urgent: String,
    pub urgent_saved: String,
    pub fin: String,
    pub fin_saved: String,
    pub error: Option<String>,
    /// The patient information grid (gridPatInfo): None when its display fields are empty, as 24.3 hides it then.
    /// Whether the patient edit window it opened is still open (the module is filled again when it closes).
    pub pat_info: Option<Grid>,
    pub pat_info_waiting: bool,
    /// The statement window (More Options, or a statement double-clicked).
    pub stmt: Option<super::statement_options::StmtWindow>,
    /// The Limited (Custom) picker, while open.
    pub pick: Option<super::limited_custom::PickWindow>,
    /// The Ortho Cases grid (shown when Setup has ortho case codes) and Add Ortho Case's state; Hide Inactive.
    pub ortho: Option<(Vec<cd_core::ortho_case::OrthoCaseRow>, bool)>,
    pub ortho_hide: bool,
    pub ortho_sel: Option<usize>,
    pub ortho_win: Option<Box<super::ortho_case::OrthoCaseWindow>>,
    /// The Repeat Charges grid (gridRepeat), shown when the patient has repeating charges.
    pub repeat: cd_core::repeat_charges::RepeatGrid,
    /// EasyHideRepeatCharges is off: the toolbar's Repeating Charge button shows.
    pub repeat_button: bool,
    /// The Payment Plans grid (gridPayPlan), when 24.3 shows it, and Show Completed Pay Plans.
    pub pay_plans: Option<cd_core::account_more2::PayPlanGrid>,
    pub show_complete_plans: bool,
    /// The Communications Log (gridComm) with Show Family Comm Entries and Show Automated Commlogs.
    pub comm_rows: Vec<cd_core::acct_ins::CommRow>,
    pub show_fam_comm: bool,
    pub show_auto_comm: bool,
    /// The Ins Rem / DPlan Rem boxes (FillSummary).
    pub ins_box: cd_core::acct_ins::InsBox,
    /// A commlog double clicked in the Communications Log, for the shell to open.
    pub open_comm: Option<i64>,
}

impl AccountView {
    pub fn open(s: &mut Session, pat_num: i64) -> cd_core::Result<AccountView> {
        let mut v = AccountView {
            pat_num,
            intermingled: false,
            show_detail: true,
            date_start: String::new(),
            date_end: String::new(),
            data: AccountData { family: vec![], rows: vec![], patients: vec![] },
            panel: AgingPanel::default(),
            grid: Grid::default(),
            fam_grid: Grid::default(),
            selected: vec![],
            urgent: String::new(),
            urgent_saved: String::new(),
            fin: String::new(),
            fin_saved: String::new(),
            error: None,
            pat_info: None,
            pat_info_waiting: false,
            stmt: None,
            pick: None,
            ortho: None,
            ortho_hide: false,
            ortho_sel: None,
            ortho_win: None,
            repeat: Default::default(),
            repeat_button: false,
            pay_plans: None,
            show_complete_plans: false,
            comm_rows: vec![],
            show_fam_comm: true,
            show_auto_comm: true,
            ins_box: Default::default(),
            open_comm: None,
        };
        (v.show_fam_comm, v.show_auto_comm) = s.account_comm_options()?;
        v.fill(s)?;
        // Opening the module is logged as 24.3 does when the patient changes.
        let user = s.user.clone();
        cd_core::security_log::write(&mut s.db, &user, cd_model::EnumPermType::AccountModule, pat_num, "", 0)?;
        Ok(v)
    }

    /// RefreshModuleData and the Fill methods.
    pub fn fill(&mut self, s: &mut Session) -> cd_core::Result<()> {
        let date = |t: &str| if t.trim().is_empty() { None } else { parse_short_date(t) };
        self.data = s.account(self.pat_num, self.intermingled, self.show_detail, date(&self.date_start), date(&self.date_end))?;
        self.panel = s.aging_panel(&self.data, self.pat_num, self.intermingled)?;
        let columns = s.account_columns()?;
        self.grid = account_grid(&self.data.rows, &columns);
        self.fam_grid = family_grid(&self.data.patients);
        let guarantor = self.data.family[0].pat_num;
        let (urgent, fin) = s.fin_notes(guarantor)?;
        self.urgent = urgent.replace("\r\n", "\n");
        self.urgent_saved = self.urgent.clone();
        self.fin = fin.replace("\r\n", "\n");
        self.fin_saved = self.fin.clone();
        self.pat_info = s.account_pt_info(self.pat_num)?;
        self.fill_ortho(s)?;
        self.repeat = s.repeat_grid(self.pat_num)?;
        self.repeat_button = s.db.pref("EasyHideRepeatCharges")?.as_deref() != Some("1");
        self.show_complete_plans = s.show_completed_pay_plans()?;
        self.pay_plans = s.pay_plan_grid(self.pat_num, self.intermingled, self.show_complete_plans)?;
        self.comm_rows = s.account_comm_rows(self.pat_num)?;
        self.ins_box = s.account_ins_box(self.pat_num)?;
        self.selected.clear();
        Ok(())
    }

    /// FillOrthoCasesGrid (when ortho cases are on); empty with the family selected, as 24.3 shows it.
    pub fn fill_ortho(&mut self, s: &mut Session) -> cd_core::Result<()> {
        self.ortho = if s.ortho_cases_enabled()? {
            Some(if self.intermingled { (vec![], true) } else { s.ortho_case_rows(self.pat_num, self.ortho_hide)? })
        } else {
            None
        };
        self.ortho_sel = None;
        Ok(())
    }

    /// The notes are saved as their boxes are left (UpdateUrgFinNote, UpdateFinNote).
    pub fn save_notes(&mut self, s: &mut Session) -> cd_core::Result<()> {
        let Some(g) = self.data.family.first().map(|p| p.pat_num) else { return Ok(()) };
        if self.urgent != self.urgent_saved {
            s.save_urgent_fin_note(g, &self.urgent)?;
            self.urgent_saved = self.urgent.clone();
        }
        if self.fin != self.fin_saved {
            s.save_fin_note(g, &self.fin)?;
            self.fin_saved = self.fin.clone();
        }
        Ok(())
    }
}

/// The Statement drop-down's items that are built.
#[derive(Clone, Copy)]
enum StmtItem {
    Walkout,
    Receipt,
    Invoice,
    Limited,
    LimitedCustom,
    More,
}

fn money(x: f64) -> String {
    cd_core::account::f2(x)
}

impl Main {
    pub(super) fn show_account(&mut self, ui: &mut egui::Ui) -> Outcome<()> {
        let Some(patient) = self.patient.clone() else {
            ui.vertical_centered(|ui| {
                ui.add_space(120.0);
                ui.label("Select a patient to see their account.");
            });
            return Ok(());
        };
        if self.account.as_ref().is_none_or(|a| a.data.family.iter().all(|p| p.pat_num != patient.pat_num) || (!a.intermingled && a.pat_num != patient.pat_num)) {
            self.session.db.ensure_connected().map_err(|e| e.to_string())?;
            match AccountView::open(&mut self.session, patient.pat_num) {
                Ok(v) => self.account = Some(Box::new(v)),
                Err(e) => {
                    self.module = super::shell::Module::Appointments;
                    return Err(e.to_string());
                }
            }
        }
        // The patient edit window opened from the patient information grid has closed: ModuleSelected.
        if self.account.as_ref().is_some_and(|a| a.pat_info_waiting) && self.patient_add.edit.is_none() {
            if let Some(v) = self.account.as_mut() {
                v.pat_info_waiting = false;
                self.session.db.ensure_connected().map_err(|e| e.to_string())?;
                v.fill(&mut self.session).map_err(|e| e.to_string())?;
            }
        }
        let mut quick_text = self.acct_more.quick_text.take();
        let session = &mut self.session;
        let Some(v) = self.account.as_mut() else { return Ok(()) };
        let mut refill = false;
        let mut edit_patient = false;
        let mut pat_field: Option<(String, i64)> = None;
        let mut choose: Option<(i64, bool)> = None;
        let mut adjustment = false;
        let mut adj_multi = false;
        let mut income_transfer = false;
        let mut payment = false;
        let mut edit_pay: Option<i64> = None;
        let mut edit_adj: Option<i64> = None;
        let mut new_claim = false;
        let mut new_med_claim = false;
        let mut statement = false;
        let mut stmt_item: Option<StmtItem> = None;
        let mut edit_stmt: Option<i64> = None;
        let mut edit_claim: Option<i64> = None;
        let mut new_ins_plan = false;
        let mut new_dyn_plan = false;
        let mut edit_plan: Option<i64> = None;
        let mut repeat_new = false;
        let mut repeat_open: Option<i64> = None;
        let mut allocate = false;
        let mut installment = false;
        let mut plan_open: Option<(i64, i64)> = None;
        let mut quick_click = false;
        let mut quick_codes: Option<(String, bool)> = None;
        // Toolbar, as in 24.3.
        ui.horizontal(|ui| {
            payment = ui.add(Button::new("Payment").small()).on_hover_text("Make Payment").clicked();
            // The Payment button's drop-down (contextMenuPayment).
            ui.menu_button(RichText::new("v").small(), |ui| {
                if ui.button("Allocate Unearned").clicked() {
                    allocate = true;
                    ui.close();
                }
                if ui.button("Income Transfer").clicked() {
                    income_transfer = true;
                    ui.close();
                }
                // Prepayment (FormPrepaymentTool) shows only at the headquarters, as in 24.3.
            });
            adjustment = ui.add(Button::new("Adjustment").small()).on_hover_text("Add Adjustment").clicked();
            // The Adjustment button's drop-down (menuItemAddAdj, menuItemAddMultAdj).
            ui.menu_button(RichText::new("v").small(), |ui| {
                if ui.button("Add Adjustment").clicked() {
                    adjustment = true;
                    ui.close();
                }
                if ui.button("Add Multiple").clicked() {
                    adj_multi = true;
                    ui.close();
                }
            });
            new_claim = ui.add(Button::new("New Claim").small()).on_hover_text("Create New Claim").clicked();
            // The Insurance button's drop-down: Medical (menuInsMedical).
            ui.menu_button(RichText::new("v").small(), |ui| {
                if ui.button("Medical").clicked() {
                    new_med_claim = true;
                    ui.close();
                }
            });
            ui.menu_button(RichText::new("Payment Plan").small(), |ui| {
                if ui.button("Dynamic Payment Plan").clicked() {
                    new_dyn_plan = true;
                    ui.close();
                }
                if ui.button("Insurance Payment Plan").clicked() {
                    new_ins_plan = true;
                    ui.close();
                }
            });
            installment = ui.add(Button::new("Installment Plan").small()).clicked();
            if v.repeat_button && ui.add(Button::new("Repeating Charge").small()).clicked() {
                repeat_new = true;
            }
            // The Statement button prints a statement for the family; its drop-down holds the other kinds.
            statement = ui.add(Button::new("Statement").small()).on_hover_text("Print a statement for this family").clicked();
            ui.menu_button(RichText::new("More").small(), |ui| {
                if ui.button("Walkout").clicked() {
                    stmt_item = Some(StmtItem::Walkout);
                    ui.close();
                }
                ui.add_enabled(false, Button::new("Email")).on_disabled_hover_text("Emailing statements is not built yet in this program.");
                if ui.button("Receipt").clicked() {
                    stmt_item = Some(StmtItem::Receipt);
                    ui.close();
                }
                if ui.button("Invoice").clicked() {
                    stmt_item = Some(StmtItem::Invoice);
                    ui.close();
                }
                if ui.button("Limited").clicked() {
                    stmt_item = Some(StmtItem::Limited);
                    ui.close();
                }
                if ui.button("Limited (Custom)").clicked() {
                    stmt_item = Some(StmtItem::LimitedCustom);
                    ui.close();
                }
                if ui.button("More Options").clicked() {
                    stmt_item = Some(StmtItem::More);
                    ui.close();
                }
            })
            .response
            .on_hover_text("Other statements");
            let (c, picked, typed) = super::account_more2::quick_procs_toolbar(ui, session, &mut quick_text);
            quick_click = c;
            quick_codes = picked.map(|x| (x, false)).or(typed.map(|x| (x, true)));
        });
        self.acct_more.quick_text = quick_text;
        ui.add_space(2.0);
        // The aging panel.
        let p = v.panel.clone();
        egui::Frame::new().fill(Color32::WHITE).stroke(egui::Stroke::new(1.0, widgets::BORDER)).corner_radius(8).inner_margin(6).show(ui, |ui| {
            ui.horizontal(|ui| {
                let cell = |ui: &mut egui::Ui, label: &str, value: String, strong: bool| {
                    ui.vertical(|ui| {
                        ui.set_width(66.0);
                        ui.label(RichText::new(label).small());
                        let t = RichText::new(value);
                        ui.label(if strong { t.strong().color(Color32::from_rgb(0xB2, 0x22, 0x22)).size(15.0) } else { t });
                    });
                };
                cell(ui, "0-30", money(p.b0_30), false);
                cell(ui, "31-60", money(p.b31_60), false);
                cell(ui, "61-90", money(p.b61_90), false);
                cell(ui, "over 90", money(p.over90), false);
                ui.separator();
                if p.dont_subtract_ins {
                    cell(ui, "Balance", money(p.total), true);
                    cell(ui, "Ins Pending", money(p.ins_est), false);
                    cell(ui, "After Ins", money(p.balance), false);
                } else {
                    cell(ui, "Total", money(p.total), false);
                    cell(ui, "- InsEst", money(p.ins_est), false);
                    cell(ui, "= Balance", money(p.balance), true);
                }
                cell(ui, "Pat Est Bal", p.pat_est_bal.map(money).unwrap_or_default(), false);
                ui.vertical(|ui| {
                    ui.set_width(66.0);
                    ui.label(RichText::new("Unearned").small());
                    let t = RichText::new(money(p.unearned));
                    ui.label(if p.unearned > 0.0 { t.strong().color(Color32::from_rgb(0xB2, 0x22, 0x22)) } else { t });
                });
                super::acct_ins::ins_rem_label(ui, &v.ins_box);
            });
        });
        ui.add_space(4.0);
        let avail = ui.available_size();
        let side = 196.0;
        // 24.3's patient information grid is a column of its own at the right, 182 wide, when it has fields.
        let info_w = if v.pat_info.is_some() { 182.0 + 10.0 } else { 0.0 };
        ui.horizontal_top(|ui| {
            // The ledger.
            ui.allocate_ui_with_layout(vec2(avail.x - side - 10.0 - info_w, avail.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Date range");
                    let r1 = ui.add(TextEdit::singleline(&mut v.date_start).desired_width(80.0).hint_text("start"));
                    ui.label("to");
                    let r2 = ui.add(TextEdit::singleline(&mut v.date_end).desired_width(80.0).hint_text("end"));
                    if ui.button("Refresh").clicked() || ((r1.lost_focus() || r2.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        refill = true;
                    }
                    if ui.checkbox(&mut v.show_detail, "Show Proc Breakdowns").changed() {
                        refill = true;
                    }
                });
                // The Repeat Charges grid over the ledger, when the patient has repeating charges.
                if !v.repeat.rows.is_empty() {
                    let mut g = Grid::new(&v.repeat.title, &[("Description", 150.0), ("Amount", 60.0), ("Start Date", 70.0), ("Stop Date", 70.0), ("Enabled", 55.0), ("Note", 355.0)]);
                    for r in &v.repeat.rows {
                        g.add(cd_core::grid::cells(r.iter().cloned()));
                    }
                    let h = (24.0 + 20.0 * v.repeat.rows.len() as f32).min(140.0);
                    ui.allocate_ui(vec2(ui.available_width(), h + 24.0), |ui| {
                        let r = widgets::grid(ui, "acct_repeat", &g, None);
                        if let Some(i) = r.double_clicked {
                            repeat_open = v.repeat.charges.get(i).map(|c| c.repeat_charge_num);
                        }
                    });
                }
                // The Payment Plans grid, with Show Completed Pay Plans.
                if let Some(pp) = &v.pay_plans {
                    let g = super::account_more2::pay_plan_grid(pp);
                    let h = (24.0 + 20.0 * pp.rows.len() as f32).min(140.0);
                    ui.allocate_ui(vec2(ui.available_width(), h + 24.0), |ui| {
                        let r = widgets::grid(ui, "acct_payplans", &g, None);
                        if let Some(i) = r.double_clicked {
                            plan_open = Some((pp.rows[i].pay_plan_num, pp.rows[i].installment_plan_num));
                        }
                    });
                }
                if ui.checkbox(&mut v.show_complete_plans, "Show Completed Pay Plans").changed() {
                    if let Err(e) = session.set_show_completed_pay_plans(v.show_complete_plans) {
                        v.error = Some(e.0);
                    }
                    refill = true;
                }
                // The ledger above the Communications Log (gridComm).
                let comm_h = 170.0;
                let main_h = (ui.available_height() - comm_h - 8.0).max(120.0);
                let r = ui.allocate_ui(vec2(ui.available_width(), main_h), |ui| widgets::grid_with(ui, "acct_main", &v.grid, |i| v.selected.contains(&i))).inner;
                ui.horizontal(|ui| {
                    ui.checkbox(&mut v.show_fam_comm, "Show Family Comm Entries");
                    if ui.checkbox(&mut v.show_auto_comm, "Show Automated Commlogs").changed() {
                        if let Err(e) = session.account_set_show_auto_comm(v.show_auto_comm) {
                            v.error = Some(e.0);
                        }
                    }
                });
                let (cg, index) = cd_core::acct_ins::account_comm_grid(&v.comm_rows, v.pat_num, v.intermingled, v.show_fam_comm, v.show_auto_comm);
                let cr = ui.allocate_ui(vec2(ui.available_width(), ui.available_height()), |ui| widgets::grid(ui, "acct_comm", &cg, None)).inner;
                if let Some(i) = cr.double_clicked {
                    if let Some(row) = index.get(i).and_then(|k| v.comm_rows.get(*k)) {
                        if row.commlog_num != 0 {
                            v.open_comm = Some(row.commlog_num);
                        } else {
                            v.error = Some("The window for this entry is not built yet in this program.".to_string());
                        }
                    }
                }
                if let Some(i) = r.clicked {
                    let ctrl = ui.input(|x| x.modifiers.command);
                    if ctrl {
                        match v.selected.iter().position(|x| *x == i) {
                            Some(k) => {
                                v.selected.remove(k);
                            }
                            None => v.selected.push(i),
                        }
                    } else {
                        v.selected = vec![i];
                    }
                }
                if let Some(i) = r.double_clicked {
                    let row = &v.data.rows[i];
                    if row.proc_num == 0 && row.adj_num != 0 {
                        edit_adj = Some(row.adj_num);
                    } else if row.proc_num == 0 && row.pay_num != 0 {
                        edit_pay = Some(row.pay_num);
                    } else if row.proc_num == 0 && row.claim_num != 0 {
                        edit_claim = Some(row.claim_num);
                    } else if row.statement_num != 0 {
                        edit_stmt = Some(row.statement_num);
                    } else if row.pay_plan_num != 0 && row.pay_plan_charge_num == 0 {
                        edit_plan = Some(row.pay_plan_num);
                    } else {
                        v.error = Some("The window for this entry is not built yet in this program.".to_string());
                    }
                }
            });
            // The family, then the notes (and the Ortho Cases grid); the column scrolls when it runs past the bottom.
            ui.vertical(|ui| {
                ui.set_width(side);
                egui::ScrollArea::vertical().id_salt("acct_side").max_height(avail.y).auto_shrink([true, false]).show(ui, |ui| {
                ui.set_width(side);
                ui.label(RichText::new("Fam Urgent Fin Note").small().strong());
                let r = super::spell::note_colored(ui, &mut v.urgent, Some(Color32::from_rgb(0xB2, 0x22, 0x22)), |t| t.desired_rows(4).desired_width(side));
                if r.lost_focus() {
                    if let Err(e) = v.save_notes(session) {
                        v.error = Some(e.to_string());
                    }
                }
                ui.add_space(4.0);
                ui.allocate_ui(vec2(side, 200.0), |ui| {
                    let selected = if v.intermingled { v.fam_grid.rows.len().checked_sub(1) } else { v.fam_grid.rows.iter().position(|r| r.key == v.pat_num) };
                    let r = widgets::grid(ui, "acct_fam", &v.fam_grid, selected);
                    if let Some(i) = r.clicked {
                        let last = v.fam_grid.rows.len() - 1;
                        choose = Some((v.fam_grid.rows[i].key, i == last));
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new("Fin Note").small().strong());
                let r = super::spell::note_qp(ui, &mut v.fin, super::note_box::NoteOpts::qp(20), |t| t.desired_rows(6).desired_width(side));
                if r.lost_focus() {
                    if let Err(e) = v.save_notes(session) {
                        v.error = Some(e.to_string());
                    }
                }
                // The Ortho Cases grid (gridOrthoCases) with its buttons.
                if let Some((rows, add_on)) = v.ortho.clone() {
                    ui.add_space(4.0);
                    let mut g = Grid::new("Ortho Cases", &[("Is Active", 60.0), ("Is Transfer", 60.0), ("Start Date", 110.0), ("Completion Date", 110.0)]);
                    for r in &rows {
                        g.add(cd_core::grid::cells(r.cells.iter().cloned()));
                    }
                    ui.allocate_ui(vec2(side, 120.0), |ui| {
                        let r = widgets::grid(ui, "acct_ortho", &g, v.ortho_sel);
                        if let Some(i) = r.clicked {
                            v.ortho_sel = Some(i);
                        }
                        if let Some(i) = r.double_clicked {
                            match session.ortho_case_open(v.pat_num, Some(rows[i].case.ortho_case_num)) {
                                Ok(e) => v.ortho_win = Some(Box::new(super::ortho_case::OrthoCaseWindow::new(e))),
                                Err(e) => v.error = Some(e.0),
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.add_enabled(add_on, Button::new("Add Ortho Case").small()).clicked() {
                            match session.ortho_case_open(v.pat_num, None) {
                                Ok(e) => v.ortho_win = Some(Box::new(super::ortho_case::OrthoCaseWindow::new(e))),
                                Err(e) => v.error = Some(e.0),
                            }
                        }
                        if ui.add(Button::new("Make Active").small()).clicked() {
                            if let Some(i) = v.ortho_sel {
                                let num = rows[i].case.ortho_case_num;
                                match session.ortho_case_activate(num, v.pat_num) {
                                    Ok(m) => {
                                        let _ = v.fill_ortho(session);
                                        v.error = m.map(|x| x.to_string());
                                    }
                                    Err(e) => v.error = Some(e.0),
                                }
                            }
                        }
                    });
                    if ui.checkbox(&mut v.ortho_hide, "Hide Inactive Ortho Cases").changed() {
                        let _ = v.fill_ortho(session);
                    }
                }
                });
            });
            // The patient information grid (gridPatInfo).
            if let Some(g) = &v.pat_info {
                ui.allocate_ui(vec2(182.0, avail.y), |ui| {
                    let r = widgets::grid(ui, "acct_pat_info", g, None);
                    if let Some(i) = r.double_clicked {
                        match g.rows[i].tag.as_str() {
                            cd_core::pt_info::tag::PAT_FIELD_DEF | cd_core::pt_info::tag::PAT_FIELD => {
                                pat_field = Some((g.rows[i].tag.clone(), g.rows[i].key));
                            }
                            _ => edit_patient = true,
                        }
                    }
                });
            }
        });
        // The Ortho Case window; closing it with Save, Close Ortho Case or Delete fills the module again.
        if let Some(w) = v.ortho_win.as_mut() {
            match w.show(ui.ctx(), session) {
                super::ortho_case::Closed::Open => {}
                super::ortho_case::Closed::Cancel => v.ortho_win = None,
                super::ortho_case::Closed::Done => {
                    v.ortho_win = None;
                    refill = true;
                }
            }
        }
        // The statement window, while open.
        if let Some(w) = v.stmt.as_mut() {
            if let super::statement_options::Closed::Done(msg) = w.show(ui.ctx(), session) {
                // The Invoice and Limited items: a statement not saved or printed is deleted.
                if let Some(st) = w.from_menu.clone() {
                    if let Err(e) = session.statement_menu_closed(&st, w.ok) {
                        v.error = Some(e.0);
                    }
                }
                v.stmt = None;
                v.fill(session).map_err(|e| e.to_string())?;
                if let Some(m) = msg {
                    v.error = Some(m);
                }
            }
        }
        // The Limited (Custom) picker; OK makes the statement and opens its window (deleted unless saved or printed).
        if let Some(w) = v.pick.as_mut() {
            match w.show(ui.ctx(), session) {
                super::limited_custom::Closed::Open => {
                    if let Some(m) = w.message.take() {
                        v.error = Some(m);
                    }
                }
                super::limited_custom::Closed::Cancel => v.pick = None,
                super::limited_custom::Closed::Ok(o) => {
                    v.pick = None;
                    v.stmt = Some(super::statement_options::StmtWindow::from_menu(*o));
                }
            }
        }
        if let Some(e) = v.error.take() {
            return Err(e);
        }
        if allocate {
            let rows: Vec<(i64, i64, i64)> = v.selected.iter().map(|&i| (v.data.rows[i].proc_num, v.data.rows[i].pay_plan_charge_num, v.data.rows[i].adj_num)).collect();
            return self.allocate_unearned(patient.pat_num, rows);
        }
        if installment {
            return self.installment_new(patient.pat_num);
        }
        if let Some((pp, ip)) = plan_open {
            return self.pay_plan_grid_open(pp, ip);
        }
        if quick_click {
            self.quick_procs_clicked()?;
            return Ok(());
        }
        if let Some((codes, typed)) = quick_codes {
            return self.quick_procs_run(patient.pat_num, &codes, typed);
        }
        if repeat_new {
            self.tools_repeat_new(patient.pat_num);
            return Ok(());
        }
        if let Some(n) = repeat_open {
            self.tools_repeat_open(n);
            return Ok(());
        }
        if let Some(n) = edit_stmt {
            // gridAccount_CellDoubleClick on a statement.
            match session.statement_options_for(n) {
                Ok(o) => v.stmt = Some(super::statement_options::StmtWindow::new(o)),
                Err(_) => {
                    v.fill(session).map_err(|e| e.to_string())?;
                    return Err("The statement has been deleted".into());
                }
            }
            return Ok(());
        }
        if let Some(item) = stmt_item {
            let date = |t: &str| if t.trim().is_empty() { None } else { parse_short_date(t) };
            let r = match item {
                StmtItem::More => session.statement_more_new(patient.pat_num, date(&v.date_start), date(&v.date_end)).map(|o| {
                    v.stmt = Some(super::statement_options::StmtWindow::new(o));
                }).map_err(|e| e.0),
                StmtItem::Invoice | StmtItem::Limited => {
                    // menuItemInvoice_Click / menuItemLimited_Click: the selected rows (or today's), then the window.
                    let rows = v.data.rows.clone();
                    let mut sel = v.selected.clone();
                    let made = if matches!(item, StmtItem::Invoice) { session.statement_invoice_new(patient.pat_num, &rows, &mut sel) } else { session.statement_limited_new(patient.pat_num, &rows, &mut sel) };
                    v.selected = sel;
                    match made {
                        Ok(o) => {
                            v.stmt = Some(super::statement_options::StmtWindow::from_menu(o));
                            Ok(())
                        }
                        Err(e) => {
                            // A failure after the invoice was made (a future procedure) leaves it, as 24.3 does.
                            v.fill(session).map_err(|e| e.to_string())?;
                            Err(e.0)
                        }
                    }
                }
                StmtItem::LimitedCustom => {
                    // menuItemLimitedCustom_Click: the selected rows (or today's procedures), then the picker.
                    let rows = v.data.rows.clone();
                    let mut sel = v.selected.clone();
                    let r = session.statement_limited_custom_open(patient.pat_num, &rows, &mut sel);
                    v.selected = sel;
                    r.map(|p| v.pick = Some(super::limited_custom::PickWindow::new(p))).map_err(|e| e.0)
                }
                StmtItem::Walkout | StmtItem::Receipt => {
                    // menuItemStatementWalkout_Click / menuItemReceipt_Click: PrintStatement, then ModuleSelected.
                    let st = if matches!(item, StmtItem::Walkout) { session.statement_walkout_new(patient.pat_num) } else { session.statement_receipt_new(patient.pat_num) };
                    let r = st.and_then(|st| session.statement_print_now(st)).map_err(|e| e.0).and_then(|p| print_statement(session, &p.st, &p.sheet, &p.data));
                    v.fill(session).map_err(|e| e.to_string())?;
                    r
                }
            };
            return r;
        }
        if let Some((tag, key)) = pat_field {
            // gridPatInfo_CellDoubleClick: the reception terminal check, then PatFieldL.OpenPatField.
            match self.session.pat_in_use_at_terminal(patient.pat_num) {
                Ok(true) => self.info = Some("Patient is currently entering info at a reception terminal.  Please try again later.".into()),
                Ok(false) => self.note_tools_open_pat_field(&tag, key, patient.pat_num, false),
                Err(e) => self.info = Some(e.0),
            }
            return Ok(());
        }
        if let Some(n) = v.open_comm.take() {
            // gridComm_CellDoubleClick: the commlog's window; the module is filled again when it closes with OK.
            match self.session.db.select_one::<cd_model::Commlog>(n) {
                Ok(Some(c)) => match super::commlog_edit::CommWin::open(&mut self.session, c, false) {
                    Ok(w) => self.comm_saved_win = Some(Box::new(w)),
                    Err(e) => self.info = Some(e),
                },
                _ => {
                    self.info = Some("This commlog has been deleted by another user.".into());
                    if let Some(v) = self.account.as_mut() {
                        let _ = v.fill(&mut self.session);
                    }
                }
            }
            return Ok(());
        }
        if edit_patient {
            // gridPatInfo_CellDoubleClick: the patient edit window (with the reception terminal check).
            v.pat_info_waiting = true;
            return self.patient_edit_existing(patient.pat_num, true);
        }
        if income_transfer {
            return self.start_income_transfer(patient.pat_num);
        }
        if adjustment || adj_multi {
            // AddAdjustmentToSelectedProcsHelper: only procedures may be selected; several, or Add Multiple, open the
            // Add Multiple Adjustments window.
            let procs: Vec<i64> = v.selected.iter().map(|&i| v.data.rows[i].proc_num).collect();
            if procs.contains(&0) {
                return Err("You can only select procedures.".into());
            }
            if procs.len() > 1 || adj_multi {
                return self.start_adj_multi(patient.pat_num, &procs);
            }
            return self.start_adjustment(patient.pat_num, &procs);
        }
        if payment {
            let rows: Vec<(i64, i64)> = v.selected.iter().map(|&i| (v.data.rows[i].proc_num, v.data.rows[i].adj_num)).collect();
            return self.start_payment(patient.pat_num, rows);
        }
        if new_claim {
            let procs: Vec<i64> = v.selected.iter().map(|&i| v.data.rows[i].proc_num).collect();
            return self.new_claim(patient.pat_num, procs);
        }
        if new_med_claim {
            let procs: Vec<i64> = v.selected.iter().map(|&i| v.data.rows[i].proc_num).collect();
            return self.new_medical_claim(patient.pat_num, procs);
        }
        if statement {
            // toolBarButStatement_Click: the date boxes when they hold valid dates, then ModuleSelected.
            let date = |t: &str| if t.trim().is_empty() { None } else { parse_short_date(t) };
            let (start, end) = (date(&v.date_start), date(&v.date_end));
            if let Err(e) = print_statement_from_account(session, patient.pat_num, start, end) {
                v.error = Some(e);
            }
            v.fill(session).map_err(|e| e.to_string())?;
            return Ok(());
        }
        if let Some(claim_num) = edit_claim {
            return self.edit_claim(claim_num);
        }
        if new_ins_plan {
            return self.new_ins_pay_plan(patient.pat_num);
        }
        if new_dyn_plan {
            return self.new_dyn_plan(patient.pat_num);
        }
        if let Some(n) = edit_plan {
            return self.edit_pay_plan(n);
        }
        if let Some(pay_num) = edit_pay {
            return self.edit_payment(pay_num, patient.pat_num);
        }
        if let Some(adj_num) = edit_adj {
            return self.edit_adjustment(adj_num, patient.pat_num);
        }
        if let Some((pat_num, family)) = choose {
            v.save_notes(session).map_err(|e| e.to_string())?;
            v.intermingled = family;
            v.pat_num = pat_num;
            refill = true;
            if !family {
                let pat = session.db.select_one::<cd_model::Patient>(pat_num).map_err(|e| e.to_string())?;
                if let Some(pat) = pat {
                    // Choosing a family member makes them the current patient, as in 24.3.
                    let v = self.account.take();
                    let r = self.select_patient(pat);
                    self.account = v;
                    r?;
                }
            }
        }
        if refill {
            let session = &mut self.session;
            if let Some(v) = self.account.as_mut() {
                session.db.ensure_connected().map_err(|e| e.to_string())?;
                v.fill(session).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}

/// ControlAccount.PrintStatement after GenerateStatement: the statement saved with its PDF in the patient's images,
/// then printed on the statement printer ("Statement sheet from ... printed" in the audit trail).
pub(super) fn print_statement_from_account(s: &mut Session, pat_num: i64, start: Option<chrono::NaiveDate>, end: Option<chrono::NaiveDate>) -> Result<(), String> {
    let (st, f, data, _pdf) = s.statement_from_account(pat_num, start, end).map_err(|e| e.0)?;
    print_statement(s, &st, &f, &data)
}

/// A saved statement on the statement printer (SheetPrinting.Print with its data set).
pub(super) fn print_statement(s: &mut Session, st: &cd_model::Statement, f: &cd_core::sheets_fill::Filled, data: &cd_core::statements::StmtData) -> Result<(), String> {
    use cd_core::sheets_print::{self, Mode};
    let (st, f, data) = (st.clone(), f.clone(), data.clone());
    super::printing::check()?;
    let doc = s.statement_layout(&st, &f, &data, Mode::Print).map_err(|e| e.0)?;
    let target = s.print_target(sheets_print::print_situation(f.sheet.sheet_type, false), &super::printing::installed()).map_err(|e| e.0)?;
    let paper = super::printing::Paper { size: sheets_print::paper_size(&f.sheet), landscape: f.sheet.is_landscape };
    let title = format!("{} sheet from {} printed", f.sheet.description, cd_core::format::short_date_raw(f.sheet.date_time_sheet.date()));
    let audit_pat = f.sheet.pat_num;
    let text = title.clone();
    let mut log = || s.print_log(audit_pat, &text).map_err(|e| e.0);
    super::printing::print(&doc, &title, 1, &target, paper, &mut log)?;
    Ok(())
}
