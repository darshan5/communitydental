//! Options windows for the Monthly reports (aging, insurance aging, claims, payment plans, write-offs, presented
//! treatment, unearned income and the rest); see reports.rs for how they plug in. Each window is a port of its FormRp*.
use super::reports::ReportDialog;
use cd_core::report::ReportOutput;
use cd_core::report_monthly::*;
use cd_core::Session;
use chrono::NaiveDate;
use eframe::egui::{self, vec2, Button, RichText, TextEdit};

/// A list with an "All" box, holding row numbers into `keys`.
struct Pick {
    label: &'static str,
    names: Vec<String>,
    keys: Vec<i64>,
    all: bool,
    chosen: Vec<usize>,
}

impl Pick {
    fn new(label: &'static str, names: Vec<String>, keys: Vec<i64>) -> Pick {
        Pick { label, names, keys, all: true, chosen: vec![] }
    }
    /// None when "All" is checked; the chosen keys otherwise.
    fn value(&self) -> Option<Vec<i64>> {
        if self.all { None } else { Some(self.chosen.iter().map(|i| self.keys[*i]).collect()) }
    }
    fn show(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.label(RichText::new(self.label).strong());
            if ui.checkbox(&mut self.all, "All").changed() && self.all {
                self.chosen.clear();
            }
            egui::ScrollArea::vertical().id_salt(self.label).max_height(140.0).show(ui, |ui| {
                for (i, t) in self.names.iter().enumerate() {
                    let on = self.chosen.contains(&i);
                    if ui.selectable_label(on, t).clicked() {
                        if on {
                            self.chosen.retain(|x| *x != i);
                        } else {
                            self.chosen.push(i);
                            self.chosen.sort();
                            self.all = false;
                        }
                    }
                }
            });
        });
    }
}

/// A date typed as text, as the date boxes take it.
struct DateBox(String);

impl DateBox {
    fn new(d: NaiveDate) -> DateBox {
        DateBox(cd_core::format::short_date_raw(d))
    }
    fn get(&self) -> Result<NaiveDate, String> {
        cd_core::format::parse_short_date(&self.0).ok_or_else(|| "Please fix data entry errors first.".to_string())
    }
    fn show(&mut self, ui: &mut egui::Ui, label: &str) {
        ui.label(label);
        ui.add(TextEdit::singleline(&mut self.0).desired_width(90.0));
    }
}

fn two_dates(ui: &mut egui::Ui, a: &mut DateBox, b: &mut DateBox) {
    ui.horizontal(|ui| {
        a.show(ui, "From");
        b.show(ui, "To");
    });
}

enum Form {
    Aging { o: AgingOpts, bill: Pick, prov: Pick },
    InsAging { o: InsAgingOpts, bill: Pick, prov: Pick },
    Capitation { o: CapitationOpts },
    Finance { o: FinanceChargeOpts, prov: Pick, bill: Pick },
    InsOverpaid { o: InsOverpaidOpts, from: DateBox, to: DateBox },
    Ppo { o: PpoOpts, from: DateBox, to: DateBox },
    ClaimsNotSent { o: ClaimsNotSentOpts, from: DateBox, to: DateBox },
    ProcNotBilled { o: ProcNotBilledOpts, from: DateBox, to: DateBox },
    PayPlans { o: PayPlansOpts, from: DateBox, to: DateBox, prov: Pick },
    Presented { o: PresentedOpts, stats: bool, from: DateBox, to: DateBox, users: Pick },
    Receivables { o: ReceivablesOpts, date: DateBox, prov: Pick },
    Unearned { o: UnearnedOpts, from: DateBox, to: DateBox, prov: Pick, types: Pick },
    Overpaid { o: ProcOverpaidOpts, dpp: bool, from: DateBox, to: DateBox, prov: Pick },
    InsPayPlans { o: InsPayPlansPastDueOpts, prov: Pick },
}

struct MonthlyDialog {
    title: String,
    form: Form,
}

/// The options window for the Monthly report with this internal name, if it belongs to this group and is built.
pub(super) fn open(name: &str, s: &mut Session) -> Option<Result<Box<dyn ReportDialog>, String>> {
    open_with(name, s, true)
}

/// The same window opened from elsewhere (Send Claims' Procs Not Billed): 24.3 logs the report run only when it is
/// chosen in the Standard Reports list.
pub(super) fn open_with(name: &str, s: &mut Session, log_run: bool) -> Option<Result<Box<dyn ReportDialog>, String>> {
    let log = monthly_log_text(name)?;
    if matches!(name, "ODCustomAging" | "ODOutstandingInsClaims") {
        // Built in reports_more.
        return None;
    }
    let r = (|| -> Result<Box<dyn ReportDialog>, String> {
        let e = |x: cd_core::Error| x.0;
        let provs = s.report_providers().map_err(e)?;
        let prov_keys: Vec<i64> = provs.iter().map(|p| p.prov_num).collect();
        let long = s.report_provider_names(&provs).map_err(e)?;
        let abbr: Vec<String> = provs.iter().map(|p| p.abbr.clone()).collect();
        let bills = s.rpt_billing_types().map_err(e)?;
        let bill = || Pick::new("Billing Types", bills.iter().map(|d| d.item_name.clone()).collect(), bills.iter().map(|d| d.def_num).collect());
        let prov_long = || Pick::new("Providers", long.clone(), prov_keys.clone());
        let today = s.today();
        let (title, form) = match name {
            "ODAgingAR" => ("Aging of Accounts Receivable Report", Form::Aging { o: s.rpt_aging_defaults().map_err(e)?, bill: bill(), prov: prov_long() }),
            "ODInsAging" => ("Insurance Aging Report", Form::InsAging { o: s.rpt_ins_aging_defaults().map_err(e)?, bill: bill(), prov: prov_long() }),
            "ODCapitation" => ("Capitation Utilization", Form::Capitation { o: s.rpt_capitation_defaults() }),
            "ODFinanceCharge" => ("Finance Charge Report", Form::Finance { o: s.rpt_finance_charge_defaults().map_err(e)?, prov: prov_long(), bill: bill() }),
            "ODInsuranceOverpaid" => {
                let o = s.rpt_ins_overpaid_defaults();
                ("Insurance Overpaid", Form::InsOverpaid { from: DateBox::new(o.date_start), to: DateBox::new(o.date_end), o })
            }
            "ODPPOWriteoffs" => {
                let o = s.rpt_ppo_defaults().map_err(e)?;
                ("PPO Writeoffs", Form::Ppo { from: DateBox::new(o.date1), to: DateBox::new(o.date2), o })
            }
            "ODClaimsNotSent" => {
                let o = s.rpt_claims_not_sent_defaults();
                ("Claims Not Sent", Form::ClaimsNotSent { from: DateBox::new(o.date_from), to: DateBox::new(o.date_to), o })
            }
            "ODProcsNotBilled" => {
                let o = s.rpt_proc_not_billed_defaults();
                ("Procedures Not Billed to Insurance", Form::ProcNotBilled { from: DateBox::new(o.date_from), to: DateBox::new(o.date_to), o })
            }
            "ODPaymentPlans" => {
                let o = s.rpt_pay_plans_defaults();
                ("Payment Plans", Form::PayPlans { from: DateBox::new(o.date_start), to: DateBox::new(o.date_end), o, prov: prov_long() })
            }
            "ODPresentedTreatmentProd" | "ODTreatmentPresentationStats" => {
                let stats = name == "ODTreatmentPresentationStats";
                let o = s.rpt_presented_defaults(stats);
                let u = s.rpt_presented_users().map_err(e)?;
                let users = Pick::new("Users", u.iter().map(|x| x.1.clone()).collect(), u.iter().map(|x| x.0).collect());
                let title = if stats { "Presented Procedure Totals" } else { "Presented Treatment Production" };
                (title, Form::Presented { from: DateBox::new(o.date1), to: DateBox::new(o.date2), o, stats, users })
            }
            "ODReceivablesBreakdown" => {
                let o = s.rpt_receivables_defaults();
                ("Receivables Breakdown", Form::Receivables { date: DateBox::new(o.date), o, prov: Pick::new("Providers (All: Practice)", long.clone(), prov_keys.clone()) })
            }
            "ODUnearnedIncome" => {
                let o = s.rpt_unearned_defaults(UnearnedKind::Allocation).map_err(e)?;
                let t = s.rpt_unearned_types().map_err(e)?;
                let types = Pick::new("Unearned Types", t.iter().map(|d| d.item_name.clone()).collect(), t.iter().map(|d| d.def_num).collect());
                (
                    "Unearned Income",
                    Form::Unearned { from: DateBox::new(o.date_from), to: DateBox::new(o.date_to), o, prov: Pick::new("Providers", abbr.clone(), prov_keys.clone()), types },
                )
            }
            "ODProcOverpaid" | "ODDynamicPayPlanOvercharged" => {
                let dpp = name == "ODDynamicPayPlanOvercharged";
                let o = if dpp { s.rpt_dpp_defaults() } else { s.rpt_proc_overpaid_defaults() };
                let title = if dpp { "Overcharged Payment Plans" } else { "Overpaid Procedures" };
                (title, Form::Overpaid { from: DateBox::new(o.date_from), to: DateBox::new(o.date_to), o, dpp, prov: prov_long() })
            }
            "ODInsurancePayPlansPastDue" => ("Insurance Payment Plans Past Due", Form::InsPayPlans { o: s.rpt_ins_pay_plans_defaults(), prov: Pick::new("Providers", abbr.clone(), prov_keys.clone()) }),
            _ => return Err("This report is not built yet.".into()),
        };
        let _ = today;
        if log_run {
            s.report_log(log).map_err(e)?;
        }
        Ok(Box::new(MonthlyDialog { title: title.into(), form }))
    })();
    Some(r)
}

fn age_radios(ui: &mut egui::Ui, age: &mut u8) {
    ui.label(RichText::new("Age of Account").strong());
    for (i, l) in ["Any Balance", "Over 30 Days", "Over 60 Days", "Over 90 Days"].iter().enumerate() {
        ui.radio_value(age, i as u8, *l);
    }
}

impl ReportDialog for MonthlyDialog {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, close: &mut bool) -> Option<Result<ReportOutput, String>> {
        match &mut self.form {
            Form::Aging { o, bill, prov } => {
                ui.horizontal(|ui| {
                    ui.label("Age as of Date");
                    ui.add(TextEdit::singleline(&mut o.date).desired_width(90.0));
                });
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        age_radios(ui, &mut o.age);
                        ui.radio_value(&mut o.group_by_fam, true, "Group by family");
                        ui.radio_value(&mut o.group_by_fam, false, "Individual");
                    });
                    ui.vertical(|ui| {
                        ui.checkbox(&mut o.wo_aged, "Age write-off estimates");
                        ui.checkbox(&mut o.has_date_last_pay, "Show last payment date");
                        ui.checkbox(&mut o.include_neg, "Include negative balances");
                        ui.checkbox(&mut o.only_neg, "Only show negative balances");
                        ui.checkbox(&mut o.include_ins_no_bal, "Include insurance estimates with no balance");
                        ui.checkbox(&mut o.only_ins_no_bal, "Only show insurance estimates with no balance");
                        ui.checkbox(&mut o.exclude_inactive, "Exclude inactive patients");
                        ui.checkbox(&mut o.exclude_archive, "Exclude archived patients");
                        ui.checkbox(&mut o.bad_address, "Exclude bad addresses (no zipcode)");
                        ui.checkbox(&mut o.exclude_income_transfers, "Exclude income transfers");
                    });
                });
                ui.horizontal_top(|ui| {
                    bill.show(ui);
                    prov.show(ui);
                    if o.clinics.enabled {
                        ui.vertical(|ui| super::reports_daily::clinic_list(ui, &mut o.clinics));
                    }
                });
            }
            Form::InsAging { o, bill, prov } => {
                ui.horizontal(|ui| {
                    ui.label("Age as of Date");
                    ui.add(TextEdit::singleline(&mut o.date).desired_width(90.0));
                });
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        age_radios(ui, &mut o.age);
                        ui.radio_value(&mut o.group_by_fam, true, "Group by family");
                        ui.radio_value(&mut o.group_by_fam, false, "Individual");
                        ui.checkbox(&mut o.detailed, "Detailed breakdown");
                    });
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label("Carrier");
                            ui.add(TextEdit::singleline(&mut o.carrier).desired_width(140.0));
                        });
                        ui.horizontal(|ui| {
                            ui.label("Group Name");
                            ui.add(TextEdit::singleline(&mut o.group_name).desired_width(140.0));
                        });
                    });
                });
                ui.horizontal_top(|ui| {
                    bill.show(ui);
                    prov.show(ui);
                    if o.clinics.enabled {
                        ui.vertical(|ui| super::reports_daily::clinic_list(ui, &mut o.clinics));
                    }
                });
            }
            Form::Capitation { o } => {
                ui.horizontal(|ui| {
                    ui.label("From");
                    ui.add(TextEdit::singleline(&mut o.date_start).desired_width(90.0));
                    ui.label("To");
                    ui.add(TextEdit::singleline(&mut o.date_end).desired_width(90.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Enter a few letters of the name of the insurance carrier");
                    ui.add(TextEdit::singleline(&mut o.carrier).desired_width(160.0));
                });
            }
            Form::Finance { o, prov, bill } => {
                ui.horizontal(|ui| {
                    ui.label("From");
                    ui.add(TextEdit::singleline(&mut o.date_from).desired_width(90.0));
                    ui.label("To");
                    ui.add(TextEdit::singleline(&mut o.date_to).desired_width(90.0));
                });
                ui.horizontal_top(|ui| {
                    prov.show(ui);
                    bill.show(ui);
                });
            }
            Form::InsOverpaid { o, from, to } => {
                two_dates(ui, from, to);
                ui.radio_value(&mut o.group_by_proc, true, "Filter results by procedure (default)");
                ui.radio_value(&mut o.group_by_proc, false, "Filter results by patient and date (will show different results, see manual)");
                super::reports_daily::clinics(ui, &mut o.clinics);
            }
            Form::Ppo { o, from, to } => {
                two_dates(ui, from, to);
                ui.radio_value(&mut o.individual, true, "Individual claims");
                ui.radio_value(&mut o.individual, false, "Group by carrier");
                ui.horizontal(|ui| {
                    ui.label("Carrier name contains");
                    ui.add(TextEdit::singleline(&mut o.carrier).desired_width(160.0));
                });
                ui.label(RichText::new("Write-off date").strong());
                ui.radio_value(&mut o.writeoff, 0, "Insurance payment date");
                ui.radio_value(&mut o.writeoff, 1, "Procedure date");
                ui.radio_value(&mut o.writeoff, 2, "Initial claim date / write-off adjustment date");
            }
            Form::ClaimsNotSent { o, from, to } => {
                two_dates(ui, from, to);
                ui.horizontal(|ui| {
                    ui.label("Claim filter");
                    egui::ComboBox::from_id_salt("rm_claimfilter").selected_text(CLAIMS_NOT_SENT_FILTERS[o.filter as usize]).show_ui(ui, |ui| {
                        for (i, f) in CLAIMS_NOT_SENT_FILTERS.iter().enumerate() {
                            ui.selectable_value(&mut o.filter, i as u8, *f);
                        }
                    });
                });
                if o.clinics.enabled {
                    ui.horizontal(|ui| {
                        ui.label("Clinics");
                        super::reports_daily::clinic_combo(ui, "rm_cns_clin", &mut o.clinics);
                    });
                }
            }
            Form::ProcNotBilled { o, from, to } => {
                two_dates(ui, from, to);
                for (i, l) in PROCS_BEFORE_INS.iter().enumerate() {
                    ui.radio_value(&mut o.before_ins, i as u8, *l);
                }
                ui.checkbox(&mut o.include_medical, "Include medical procedures");
                if o.clinics.enabled {
                    ui.horizontal(|ui| {
                        ui.label("Clinics");
                        super::reports_daily::clinic_combo(ui, "rm_pnb_clin", &mut o.clinics);
                    });
                }
                ui.checkbox(&mut o.show_in_process, "Show procedures in process");
                ui.horizontal(|ui| {
                    ui.label("Procedure codes");
                    ui.add(TextEdit::singleline(&mut o.proc_codes).desired_width(180.0));
                    if ui.checkbox(&mut o.only_codes, "Only").changed() && o.only_codes {
                        o.exclude_codes = false;
                    }
                    if ui.checkbox(&mut o.exclude_codes, "Exclude").changed() && o.exclude_codes {
                        o.only_codes = false;
                    }
                });
            }
            Form::PayPlans { o, from, to, prov } => {
                ui.checkbox(&mut o.has_date_range, "Use date range");
                if o.has_date_range {
                    two_dates(ui, from, to);
                }
                ui.horizontal(|ui| {
                    ui.radio_value(&mut o.display, 0, "Patient");
                    ui.radio_value(&mut o.display, 1, "Insurance");
                    ui.radio_value(&mut o.display, 2, "Both");
                });
                ui.checkbox(&mut o.hide_complete, "Hide completed payment plans");
                ui.checkbox(&mut o.show_family_balance, "Show family balance");
                ui.horizontal_top(|ui| {
                    prov.show(ui);
                    ui.vertical(|ui| super::reports_daily::clinics(ui, &mut o.clinics));
                });
            }
            Form::Presented { o, stats, from, to, users } => {
                two_dates(ui, from, to);
                ui.horizontal_top(|ui| {
                    users.show(ui);
                    ui.vertical(|ui| {
                        ui.radio_value(&mut o.first_presented, true, "First presented");
                        ui.radio_value(&mut o.first_presented, false, "Last presented");
                        ui.radio_value(&mut o.presenter, true, "Presenter");
                        ui.radio_value(&mut o.presenter, false, "Entry user");
                        if *stats {
                            ui.radio_value(&mut o.detailed_or_gross, true, "Gross");
                            ui.radio_value(&mut o.detailed_or_gross, false, "Net");
                        } else {
                            ui.radio_value(&mut o.detailed_or_gross, true, "Detailed");
                            ui.radio_value(&mut o.detailed_or_gross, false, "Totals");
                        }
                    });
                    ui.vertical(|ui| super::reports_daily::clinics(ui, &mut o.clinics));
                });
            }
            Form::Receivables { o, date, prov } => {
                ui.horizontal(|ui| date.show(ui, "Date"));
                ui.radio_value(&mut o.writeoff_pay, true, "Write-offs by insurance payment date");
                ui.radio_value(&mut o.writeoff_pay, false, "Write-offs by procedure date");
                prov.show(ui);
            }
            Form::Unearned { o, from, to, prov, types } => {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut o.kind, UnearnedKind::Allocation, "Unearned Allocation");
                    ui.selectable_value(&mut o.kind, UnearnedKind::Net, "Net Unearned Income");
                    ui.selectable_value(&mut o.kind, UnearnedKind::LineItem, "Line Item Unearned Income");
                    ui.selectable_value(&mut o.kind, UnearnedKind::Accounts, "Unearned Accounts");
                });
                match o.kind {
                    UnearnedKind::Allocation | UnearnedKind::Net => {
                        ui.horizontal_top(|ui| {
                            prov.show(ui);
                            types.show(ui);
                        });
                        ui.checkbox(&mut o.exclude_zero, "Exclude families with a net zero unearned");
                        if o.kind == UnearnedKind::Allocation {
                            ui.checkbox(&mut o.show_prov, "Show provider");
                        }
                    }
                    UnearnedKind::LineItem => {
                        two_dates(ui, from, to);
                        ui.checkbox(&mut o.show_prov, "Show provider");
                    }
                    UnearnedKind::Accounts => {}
                }
                super::reports_daily::clinic_list(ui, &mut o.clinics);
                // Checking All clears the list (the tabs' CheckedChanged).
                if o.clinics.all {
                    o.clinics.sel.clear();
                }
            }
            Form::Overpaid { o, from, to, prov, dpp } => {
                two_dates(ui, from, to);
                prov.show(ui);
                if !*dpp {
                    ui.checkbox(&mut o.only_ins_or_wo, "Only show overpayments with insurance payments or write-offs");
                }
                if o.clinics.enabled {
                    ui.horizontal(|ui| {
                        ui.label("Clinics");
                        super::reports_daily::clinic_combo(ui, "rm_po_clin", &mut o.clinics);
                    });
                }
            }
            Form::InsPayPlans { o, prov } => {
                ui.horizontal(|ui| {
                    ui.label("Days Past Due");
                    ui.add(TextEdit::singleline(&mut o.days_past_due).desired_width(60.0));
                    if o.clinics.enabled {
                        ui.label("Clinics");
                        super::reports_daily::clinic_combo(ui, "rm_ipp_clin", &mut o.clinics);
                    }
                });
                prov.show(ui);
            }
        }
        ui.separator();
        let mut run = false;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                *close = ui.add(Button::new("Cancel").min_size(vec2(80.0, 26.0))).clicked();
                run = ui.add(Button::new(RichText::new("OK").strong()).min_size(vec2(80.0, 26.0))).clicked();
            });
        });
        if !run {
            return None;
        }
        let e = |x: cd_core::Error| x.0;
        let r = (|| -> Result<ReportOutput, String> {
            match &mut self.form {
                Form::Aging { o, bill, prov } => {
                    o.bill_types = bill.value();
                    o.provs = prov.value();
                    s.rpt_aging(o).map_err(e)
                }
                Form::InsAging { o, bill, prov } => {
                    o.bill_types = bill.value();
                    o.provs = prov.value();
                    s.rpt_ins_aging(o).map_err(e)
                }
                Form::Capitation { o } => s.rpt_capitation(o).map_err(e),
                Form::Finance { o, prov, bill } => {
                    o.provs = prov.value();
                    o.bill_types = bill.value();
                    s.rpt_finance_charge(o).map_err(e)
                }
                Form::InsOverpaid { o, from, to } => {
                    o.date_start = from.get()?;
                    o.date_end = to.get()?;
                    s.rpt_ins_overpaid(o).map_err(e)
                }
                Form::Ppo { o, from, to } => {
                    o.date1 = from.get()?;
                    o.date2 = to.get()?;
                    s.rpt_ppo_writeoffs(o).map_err(e)
                }
                Form::ClaimsNotSent { o, from, to } => {
                    o.date_from = from.get()?;
                    o.date_to = to.get()?;
                    s.rpt_claims_not_sent(o).map_err(e)
                }
                Form::ProcNotBilled { o, from, to } => {
                    o.date_from = from.get()?;
                    o.date_to = to.get()?;
                    s.rpt_proc_not_billed(o).map_err(e)
                }
                Form::PayPlans { o, from, to, prov } => {
                    o.date_start = from.get()?;
                    o.date_end = to.get()?;
                    o.provs = prov.value();
                    s.rpt_pay_plans(o).map_err(e)
                }
                Form::Presented { o, stats, from, to, users } => {
                    o.date1 = from.get()?;
                    o.date2 = to.get()?;
                    o.users = users.value();
                    if *stats { s.rpt_presented_statistics(o) } else { s.rpt_presented_production(o) }.map_err(e)
                }
                Form::Receivables { o, date, prov } => {
                    o.date = date.get()?;
                    o.provs = prov.value();
                    s.rpt_receivables(o).map_err(e)
                }
                Form::Unearned { o, from, to, prov, types } => {
                    o.date_from = from.get()?;
                    o.date_to = to.get()?;
                    o.provs = prov.value();
                    o.types = types.value();
                    s.rpt_unearned(o).map_err(e)
                }
                Form::Overpaid { o, from, to, prov, dpp } => {
                    o.date_from = from.get()?;
                    o.date_to = to.get()?;
                    o.provs = prov.value();
                    if *dpp { s.rpt_dpp_overcharged(o) } else { s.rpt_proc_overpaid(o) }.map_err(e)
                }
                Form::InsPayPlans { o, prov } => {
                    o.provs = prov.value();
                    s.rpt_ins_pay_plans_past_due(o).map_err(e)
                }
            }
        })();
        Some(r)
    }
}
