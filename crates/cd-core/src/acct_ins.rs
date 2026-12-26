//! The Account module's Communications Log grid (AccountModules.GetCommLog, ControlAccount.FillComm), its insurance
//! and discount plan boxes (ControlAccount.FillSummary, DashIndividualDiscount.RefreshDiscountPlan), and the Family
//! module's Add Insurance (ControlFamily.ToolButIns_Click) with the patient plan and subscriber part of the insurance
//! plan window (FormInsPlan opened from a patient: its Save and its closing when cancelled).
use crate::discount::{annual_eff, annual_term, seg_eff, seg_term};
use crate::grid::{cells, Grid};
use crate::setup_ins::{PlanAsk, PlanEdit, PlanSave};
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};

// ---------------------------------------------------------------------------------------------------------------
// Communications Log
// ---------------------------------------------------------------------------------------------------------------

/// One row of GetCommLog's table (only the columns the grid and its double click use).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommRow {
    pub date_time: NaiveDateTime,
    pub date: String,
    pub time: String,
    pub commlog_num: i64,
    /// CommSource as its number ("" for the rows that aren't commlogs).
    pub source: String,
    pub name: String,
    pub comm_type: String,
    /// The commlog type's color (ARGB), when it has one.
    pub color: Option<i64>,
    pub email_num: i64,
    pub form_pat_num: i64,
    pub mode: String,
    pub note: String,
    pub pat_name: String,
    pub pat_num: i64,
    pub sheet_num: i64,
    pub email_hide_in: i64,
}

/// DateTime.ToString("h:mm")+ToString("%t").ToLower(), or blank at midnight.
fn comm_time(d: NaiveDateTime) -> String {
    if d.time() == chrono::NaiveTime::MIN {
        return String::new();
    }
    let h = d.hour() % 12;
    format!("{}:{:02}{}", if h == 0 { 12 } else { h }, d.minute(), if d.hour() < 12 { "a" } else { "p" })
}

/// CommItemMode's name as the enum shows it.
fn mode_name(m: i64) -> &'static str {
    match m {
        1 => "Email",
        2 => "Mail",
        3 => "Phone",
        4 => "InPerson",
        5 => "Text",
        6 => "EmailAndText",
        7 => "PhoneAndText",
        _ => "",
    }
}

impl Session {
    /// AccountModules.GetCommLog for the patient's family (no web chats: those are the headquarters' own).
    pub fn account_comm_rows(&mut self, pat_num: i64) -> Result<Vec<CommRow>> {
        let Some(pat) = self.db.select_one::<Patient>(pat_num)? else { return Ok(vec![]) };
        let fam: Vec<Patient> = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY PatNum", (pat.guarantor,))?;
        let (fam_nums, names): (String, Vec<(i64, String)>) = if fam.is_empty() {
            (pat.pat_num.to_string(), vec![(pat.pat_num, pat.f_name.clone())])
        } else {
            (fam.iter().map(|p| p.pat_num.to_string()).collect::<Vec<_>>().join(","), fam.iter().map(|p| (p.pat_num, p.f_name.clone())).collect())
        };
        let fname = |n: i64| names.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap_or_default();
        let defs: Vec<Def> = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::CommLogTypes.0,))?;
        // Podium's commlogs are left out unless its program says to show them.
        let podium = self.db.select::<Program>("WHERE ProgName = 'Podium'", ())?.pop();
        let podium_num = podium.as_ref().map_or(0, |p| p.program_num);
        let show_podium = match &podium {
            Some(pg) => self
                .db
                .select::<ProgramProperty>("WHERE ProgramNum = ? AND PropertyDesc = 'Show Commlogs in Chart and Account'", (pg.program_num,))?
                .first()
                .is_some_and(|x| x.property_value == "1"),
            None => false,
        };
        let mut sql = format!("SELECT CommDateTime,CommType,Mode_,SentOrReceived,Note,CommlogNum,commlog.PatNum,CommSource FROM commlog WHERE PatNum IN ({fam_nums})");
        if !show_podium {
            sql += &format!(" AND (commlog.CommSource!={} OR commlog.ProgramNum!={podium_num})", CommItemSource::ProgramLink.0);
        }
        let mut rows = vec![];
        for r in self.db.rows(&sql, ())? {
            let dt = r[0].as_date_time();
            let type_num = r[1].as_i64();
            let def = defs.iter().find(|d| d.def_num == type_num);
            let mode = r[2].as_i64();
            rows.push(CommRow {
                date_time: dt,
                date: dt.format("%m/%d/%Y").to_string(),
                time: comm_time(dt),
                commlog_num: r[5].as_i64(),
                source: r[7].as_i64().to_string(),
                name: def.map_or(String::new(), |d| d.item_name.clone()),
                comm_type: def.map_or(String::new(), |d| d.item_value.clone()),
                color: def.filter(|d| d.item_color != 0).map(|d| d.item_color as i64),
                mode: if mode != 0 { mode_name(mode).to_string() } else { String::new() },
                note: r[4].as_str(),
                pat_name: fname(r[6].as_i64()),
                pat_num: r[6].as_i64(),
                ..Default::default()
            });
        }
        // E-mails (not Direct acknowledgements).
        let sql = format!(
            "SELECT emailmessage.MsgDateTime,emailmessage.SentOrReceived,emailmessage.Subject,emailmessage.EmailMessageNum, emailmessage.PatNum,emailmessage.RecipientAddress,emailmessage.HideIn FROM emailmessage WHERE emailmessage.PatNum IN ({fam_nums}) AND emailmessage.SentOrReceived NOT IN (13,12) "
        );
        for r in self.db.rows(&sql, ())? {
            let dt = r[0].as_date_time();
            let unsent = if r[1].as_i64() == 0 { "(Unsent) " } else { "" };
            rows.push(CommRow {
                date_time: dt,
                date: crate::format::short_date(dt.date()),
                time: comm_time(dt),
                email_num: r[3].as_i64(),
                mode: "Email".into(),
                note: format!("{unsent}{}", r[2].as_str()),
                pat_name: fname(r[4].as_i64()),
                pat_num: r[4].as_i64(),
                email_hide_in: r[6].as_i64(),
                ..Default::default()
            });
        }
        // Questionnaires (the patient's own; PatNum left 0 so they show for anyone).
        for r in self.db.rows(&format!("SELECT FormDateTime,FormPatNum FROM formpat WHERE PatNum ={}", pat.pat_num), ())? {
            let dt = r[0].as_date_time();
            rows.push(CommRow { date_time: dt, date: crate::format::short_date(dt.date()), time: comm_time(dt), comm_type: "Questionnaire".into(), form_pat_num: r[1].as_i64(), ..Default::default() });
        }
        // Sheets (not deleted, not prescriptions).
        let sql = format!("SELECT DateTimeSheet,SheetNum,SheetType,Description,PatNum FROM sheet WHERE IsDeleted=0 AND SheetType!={} AND PatNum IN ({fam_nums})", SheetTypeEnum::Rx.0);
        for r in self.db.rows(&sql, ())? {
            let dt = r[0].as_date_time();
            rows.push(CommRow {
                date_time: dt,
                date: crate::format::short_date(dt.date()),
                time: comm_time(dt),
                comm_type: "Sheet".into(),
                note: r[3].as_str(),
                pat_name: fname(r[4].as_i64()),
                pat_num: r[4].as_i64(),
                sheet_num: r[1].as_i64(),
                ..Default::default()
            });
        }
        // DataView.Sort = "CommDateTime".
        rows.sort_by_key(|r| r.date_time);
        Ok(rows)
    }

    /// The Show tab's two boxes: Show Family Comm Entries (ShowAccountFamilyCommEntries, on when missing) and Show
    /// Automated Commlogs (this user's ShowAutomatedCommlog, on when the user has none).
    pub fn account_comm_options(&mut self) -> Result<(bool, bool)> {
        let fam = self.db.pref("ShowAccountFamilyCommEntries")?.is_none_or(|v| v == "1");
        let auto = self
            .db
            .select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ? ORDER BY UserOdPrefNum", (self.user.user_num, UserOdFkeyType::ShowAutomatedCommlog.0))?
            .first()
            .is_none_or(|p| p.value_string == "1" || p.value_string.eq_ignore_ascii_case("true"));
        Ok((fam, auto))
    }
}

/// FillComm: the grid and, for each grid row, its row in `rows`.
pub fn account_comm_grid(rows: &[CommRow], pat_num: i64, family_selected: bool, show_family: bool, show_auto: bool) -> (Grid, Vec<usize>) {
    let mut g = Grid::new("Communications Log", &[("Date", 70.0), ("Time", 42.0), ("Name", 80.0), ("Type", 80.0), ("Mode", 55.0), ("Note", 455.0)]);
    let mut index = vec![];
    for (i, r) in rows.iter().enumerate() {
        let auto = crate::prog_notes::is_automated(&r.comm_type, &r.source);
        if !show_auto && auto {
            continue;
        }
        if !show_family && !family_selected && r.pat_num != pat_num && r.form_pat_num == 0 {
            continue;
        } else if r.email_num != 0 && r.email_hide_in & HideInFlags::AccountCommLog.0 != 0 {
            continue;
        }
        let name = if family_selected || r.pat_num != pat_num { r.pat_name.clone() } else { String::new() };
        let note = if auto { crate::prog_notes::note_first_line(&r.note) } else { r.note.clone() };
        let row = g.add(cells([r.date.clone(), r.time.clone(), name, r.name.clone(), r.mode.clone(), note]));
        row.text_color = r.color.map(|c| (c & 0xFFFFFF) as u32);
        row.key = r.commlog_num;
        index.push(i);
    }
    (g, index)
}

// ---------------------------------------------------------------------------------------------------------------
// The insurance and discount plan boxes
// ---------------------------------------------------------------------------------------------------------------

/// FillSummary's text boxes ([primary, secondary]) and the discount plan box when the patient has a discount plan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InsBox {
    /// Family Maximum, Family Deductible.
    pub family: Vec<[String; 3]>,
    /// Annual Maximum, Deductible, Deductible Remaining, Insurance Used, Pending, Remaining.
    pub individual: Vec<[String; 3]>,
    /// Annual Max, Adj Used, Adj Remaining (DashIndividualDiscount), shown instead of the insurance boxes.
    pub discount: Option<[String; 3]>,
}

impl Session {
    /// ControlAccount.FillSummary and SetDiscountPlanOrInsurancePlanDash for the patient.
    pub fn account_ins_box(&mut self, pat_num: i64) -> Result<InsBox> {
        let mut b = InsBox { family: self.tp_benefits_table(pat_num, true)?, individual: self.tp_benefits_table(pat_num, false)?, discount: None };
        if let Some(sub) = self.dp_sub_for_pat(pat_num)? {
            let plan = self.db.select_one::<DiscountPlan>(sub.discount_plan_num)?;
            let mut d = [String::new(), String::new(), String::new()];
            if let Some(plan) = plan {
                let now = chrono::Local::now().naive_local();
                let today = now.date();
                let eff = annual_eff(sub.date_effective, today.year());
                let term = annual_term(sub.date_term);
                // DateTime.Now against the dates' midnights.
                let after_term = now > term.and_hms_opt(0, 0, 0).unwrap_or_default();
                if now >= eff.and_hms_opt(0, 0, 0).unwrap_or_default() && !after_term {
                    let (s, e) = (seg_eff(today, eff, term), seg_term(today, eff, term));
                    let used = self.dp_total_by_type_pub(sub.pat_num, plan.def_num, s, e)?;
                    if plan.annual_max != -1.0 {
                        d[0] = format!("{:.2}", plan.annual_max);
                        d[2] = format!("{:.2}", plan.annual_max - used);
                    }
                    d[1] = format!("{:.2}", used);
                }
            }
            b.discount = Some(d);
        }
        Ok(b)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Add Insurance and the patient plan window
// ---------------------------------------------------------------------------------------------------------------

/// The patient plan and subscriber part of the insurance plan window, around the plan window's own state.
#[derive(Clone, Debug, Default)]
pub struct PatPlanEdit {
    pub plan: PlanEdit,
    pub pat_plan: PatPlan,
    pat_plan_old: PatPlan,
    pub sub: InsSub,
    sub_old: InsSub,
    /// The plan as it was when the window opened (_insPlanOld), for Cancel.
    plan_opened: InsPlan,
    pub is_new_plan: bool,
    pub is_new_pat_plan: bool,
    pub subscriber_name: String,
    pub ordinal: String,
    /// comboRelationship (None: nothing picked).
    pub relationship: Option<i64>,
    pub pat_id: String,
    pub pending: bool,
    pub subscriber_id: String,
    pub date_effective: String,
    pub date_term: String,
    pub release: bool,
    pub assign: bool,
    pub subsc_note: String,
    /// Other subscribers of the plan (textLinkedNum) and radioChangeAll (InsurancePlansShared checks it).
    pub others: i64,
    pub change_all: bool,
}

/// FrmInsSelectSubscr's list: the subscriber's subscriptions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubChoice {
    pub ins_sub_num: i64,
    pub text: String,
}

fn date_box(d: NaiveDate) -> String {
    if d.year() < 1880 {
        String::new()
    } else {
        crate::format::short_date(d)
    }
}

/// DateTime.ToString() in en-US, as the log values show dates.
fn net_dt(d: NaiveDate) -> String {
    format!("{}/{}/{:04} 12:00:00 AM", d.month(), d.day(), d.year())
}

fn tf(b: bool) -> String {
    if b { "True" } else { "False" }.into()
}

impl Session {
    /// The checks before Add Insurance asks "Is this patient the subscriber?".
    pub fn fam_add_ins_check(&mut self, pat_num: i64) -> Result<()> {
        if self.dp_sub_for_pat(pat_num)?.is_some() {
            return fail("Cannot add insurance if patient has a discount plan.");
        }
        Ok(())
    }

    /// FormSubscriberSelect's list: the family's members (number and name).
    pub fn fam_subscriber_choices(&mut self, pat_num: i64) -> Result<Vec<(i64, String)>> {
        let g = self.db.select_one::<Patient>(pat_num)?.map_or(pat_num, |p| p.guarantor);
        Ok(self
            .db
            .select::<Patient>("WHERE Guarantor = ? ORDER BY PatNum", (g,))?
            .into_iter()
            .map(|p| (p.pat_num, crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)))
            .collect())
    }

    /// The subscriber's subscriptions for FrmInsSelectSubscr (empty: a new plan is made without asking).
    pub fn fam_sub_choices(&mut self, subscriber: i64) -> Result<Vec<SubChoice>> {
        let subs: Vec<InsSub> = self.db.query_text(&format!("SELECT * FROM inssub WHERE Subscriber={subscriber}"))?;
        let mut out = vec![];
        for s in subs {
            let plan = self.db.select_one::<InsPlan>(s.plan_num)?.unwrap_or_default();
            let mut text = self.db.select_one::<Carrier>(plan.carrier_num)?.map(|c| c.carrier_name).unwrap_or_default();
            if !plan.group_num.is_empty() {
                text += &format!(" group:{}", plan.group_num);
            }
            if self.db.rows("SELECT COUNT(*) FROM patplan WHERE InsSubNum=?", (s.ins_sub_num,))?[0][0].as_i64() == 0 {
                text += " (not in use)";
            }
            out.push(SubChoice { ins_sub_num: s.ins_sub_num, text });
        }
        Ok(out)
    }

    /// FrmInsSelectSubscr's OK on a subscription: refused when the patient already has it.
    pub fn fam_sub_pick_check(&mut self, ins_sub_num: i64, pat_num: i64) -> Result<()> {
        if self.db.rows("SELECT COUNT(*) FROM patplan WHERE InsSubNum=? AND PatNum=?", (ins_sub_num, pat_num))?[0][0].as_i64() != 0 {
            return fail("This patient already has this plan attached.  If you would like to add a new plan for the same subscriber and insurance carrier, click new plan.");
        }
        let sub = self.db.select_one::<InsSub>(ins_sub_num)?.unwrap_or_default();
        if self.db.select_one::<InsPlan>(sub.plan_num)?.is_none() {
            return fail("Insurance plan selected no longer exists.");
        }
        Ok(())
    }

    /// ToolButIns_Click after the subscriber and plan are chosen (`ins_sub_num` None: a new plan): the new plan with its
    /// subscription and default benefits when new, then the patient plan, then the plan window opened on them.
    pub fn fam_add_ins(&mut self, pat_num: i64, subscriber: i64, ins_sub_num: Option<i64>) -> Result<PatPlanEdit> {
        let (plan, sub, is_new_plan) = match ins_sub_num {
            Some(n) => {
                let sub = self.db.select_one::<InsSub>(n)?.unwrap_or_default();
                let plan = self.db.select_one::<InsPlan>(sub.plan_num)?.unwrap_or_default();
                (plan, sub, false)
            }
            None => {
                let subscr = self.db.select_one::<Patient>(subscriber)?.unwrap_or_default();
                let mut plan = InsPlan { employer_num: subscr.employer_num, has_ppo_subst_writeoffs: true, is_blue_book_enabled: true, sec_user_num_entry: self.user.user_num, ..Default::default() };
                self.db.insert(&mut plan)?;
                let descript = format!("{} - {}", plan.group_num, plan.group_name);
                self.ins_edit_log_pub("PlanNum", "NEW", &plan.plan_num.to_string(), InsEditLogType::InsPlan, plan.plan_num, 0, &descript)?;
                self.ai_verify_upsert(plan.plan_num, VerifyTypes::InsuranceBenefit)?;
                let mut sub = InsSub {
                    plan_num: plan.plan_num,
                    subscriber,
                    subscriber_id: subscr.medicaid_id.clone(),
                    release_info: true,
                    assign_ben: self.db.pref("InsDefaultAssignBen")?.as_deref() == Some("1"),
                    sec_user_num_entry: self.user.user_num,
                    ..Default::default()
                };
                self.db.insert(&mut sub)?;
                self.ai_pat_log_new("InsSubNum", sub.ins_sub_num, InsEditPatLogType::Subscriber)?;
                let cats: Vec<CovCat> = self.db.select::<CovCat>("WHERE IsHidden=0 ORDER BY CovOrder", ())?;
                for c in cats.iter().filter(|c| c.default_percent != -1) {
                    let mut b = Benefit {
                        benefit_type: InsBenefitType::CoInsurance,
                        cov_cat_num: c.cov_cat_num,
                        plan_num: plan.plan_num,
                        percent: c.default_percent,
                        monetary_amt: -1.0,
                        time_period: BenefitTimePeriod::CalendarYear,
                        ..Default::default()
                    };
                    self.ai_benefit_insert(&mut b)?;
                }
                for cat in [EbenefitCategory::Diagnostic, EbenefitCategory::RoutinePreventive] {
                    if let Some(c) = cats.iter().find(|c| c.ebenefit_cat == cat) {
                        let mut b = Benefit {
                            benefit_type: InsBenefitType::Deductible,
                            cov_cat_num: c.cov_cat_num,
                            plan_num: plan.plan_num,
                            time_period: BenefitTimePeriod::CalendarYear,
                            monetary_amt: 0.0,
                            percent: -1,
                            coverage_level: BenefitCoverageLevel::Individual,
                            ..Default::default()
                        };
                        self.ai_benefit_insert(&mut b)?;
                    }
                }
                (plan, sub, true)
            }
        };
        let count = self.db.rows("SELECT COUNT(*) FROM patplan WHERE PatNum=?", (pat_num,))?[0][0].as_i64();
        let mut pp = PatPlan { ordinal: (count + 1) as u8, pat_num, ins_sub_num: sub.ins_sub_num, relationship: Relat::Self_, ortho_auto_fee_billed_override: -1.0, ..Default::default() };
        self.db.insert(&mut pp)?;
        self.ai_verify_upsert(pp.pat_plan_num, VerifyTypes::PatientEnrollment)?;
        self.ai_pat_log_new("PatPlanNum", pp.pat_plan_num, InsEditPatLogType::PatPlan)?;
        self.pat_plan_window(plan, pp, sub, is_new_plan, true)
    }

    /// The insurance plan window opened from the Family module's insurance grid on one of the patient's plans.
    pub fn pat_plan_open(&mut self, pat_plan_num: i64) -> Result<PatPlanEdit> {
        let Some(pp) = self.db.select_one::<PatPlan>(pat_plan_num)? else { return fail("This plan was removed by another user and no longer exists.") };
        let sub = self.db.select_one::<InsSub>(pp.ins_sub_num)?.unwrap_or_default();
        let Some(plan) = self.db.select_one::<InsPlan>(sub.plan_num)? else { return fail("Insurance plan selected no longer exists.") };
        self.pat_plan_window(plan, pp, sub, false, false)
    }

    /// The window on a patient plan with FormInsPlan's IsNewPlan and IsNewPatPlan given (for the comparisons).
    pub fn pat_plan_open_as(&mut self, pat_plan_num: i64, is_new_plan: bool, is_new_pat_plan: bool) -> Result<PatPlanEdit> {
        let Some(pp) = self.db.select_one::<PatPlan>(pat_plan_num)? else { return fail("This plan was removed by another user and no longer exists.") };
        let sub = self.db.select_one::<InsSub>(pp.ins_sub_num)?.unwrap_or_default();
        let plan = self.db.select_one::<InsPlan>(sub.plan_num)?.unwrap_or_default();
        self.pat_plan_window(plan, pp, sub, is_new_plan, is_new_pat_plan)
    }

    /// FormInsPlan_Load with a patient plan.
    fn pat_plan_window(&mut self, plan: InsPlan, pp: PatPlan, sub: InsSub, is_new_plan: bool, is_new_pat_plan: bool) -> Result<PatPlanEdit> {
        let mut e = self.ins_plan_open(plan.plan_num)?;
        e.pat_num = pp.pat_num;
        // Benefits.GetForPlanOrPatPlan.
        let mut bens = self.db.select::<Benefit>("WHERE PlanNum=? OR PatPlanNum=?", (plan.plan_num, pp.pat_plan_num))?;
        e.lists.sort(&mut bens);
        e.set_benefits(bens);
        if is_new_plan {
            if self.db.pref("InsDefaultPPOpercent")?.as_deref() == Some("1") {
                e.plan.plan_type = "p".into();
                e.plan_type = crate::setup_ins::PT_PPO;
            }
            e.plan.cob_rule = EnumCobRule(self.db.pref("InsDefaultCobRule")?.unwrap_or_default().trim().parse().unwrap_or(0));
            e.date_verified = String::new();
            if e.plan.plan_type.is_empty() && self.db.pref("InsDefaultShowUCRonClaims")?.as_deref() == Some("1") {
                e.plan.claims_use_ucr = true;
            }
        }
        let others = (self.db.rows("SELECT COUNT(inssub.InsSubNum) FROM inssub WHERE inssub.PlanNum=?", (plan.plan_num,))?[0][0].as_i64() - 1).max(0);
        e.linked = others;
        e.linked_names = self
            .db
            .rows_text(&format!(
                "SELECT CONCAT(CONCAT(LName,', '),FName) FROM inssub LEFT JOIN patient ON patient.PatNum=inssub.Subscriber WHERE inssub.PlanNum={} AND inssub.InsSubNum !={}  ORDER BY LName,FName",
                plan.plan_num, sub.ins_sub_num
            ))?
            .into_iter()
            .map(|r| r[0].as_str())
            .collect();
        let subscr = self.db.select_one::<Patient>(sub.subscriber)?.unwrap_or_default();
        let mut relationship = Some(pp.relationship.0);
        if is_new_pat_plan && pp.relationship == Relat::Self_ && sub.subscriber != pp.pat_num {
            relationship = None;
        }
        let mut assign = sub.assign_ben;
        if is_new_plan && self.db.pref("InsDefaultAssignBen")?.as_deref() != Some("1") {
            assign = false;
        }
        Ok(PatPlanEdit {
            subscriber_name: crate::format::name_lf(&subscr.l_name, &subscr.f_name, &subscr.preferred, &subscr.middle_i),
            ordinal: pp.ordinal.to_string(),
            relationship,
            pat_id: pp.pat_id.clone(),
            pending: pp.is_pending,
            subscriber_id: sub.subscriber_id.clone(),
            date_effective: date_box(sub.date_effective),
            date_term: date_box(sub.date_term),
            release: sub.release_info,
            assign,
            subsc_note: sub.subsc_note.clone(),
            change_all: self.db.pref("InsurancePlansShared")?.as_deref() == Some("1"),
            others,
            plan_opened: plan,
            plan: e,
            pat_plan_old: pp.clone(),
            pat_plan: pp,
            sub_old: sub.clone(),
            sub,
            is_new_plan,
            is_new_pat_plan,
        })
    }

    /// butSave_Click with a patient plan; then FormInsPlan_Closing with OK and, for Add Insurance, the PatPlanCreate
    /// entry and TreatPlans.UpdateTreatmentPlanType.
    pub fn pat_plan_save(&mut self, w: &mut PatPlanEdit, yes: &[PlanAsk]) -> Result<PlanSave> {
        if self.db.select_one::<PatPlan>(w.pat_plan.pat_plan_num)?.is_none() {
            return fail("This plan was removed by another user and no longer exists.");
        }
        if self.db.select_one::<InsPlan>(w.sub.plan_num)?.is_none() {
            return fail("The subscriber's insurance plan was merged by another user and no longer exists.  Open insurance plan again to edit.");
        }
        // FillPlanCurFromForm's own boxes (the plan's boxes are checked by the plan window's Save below).
        let date = |t: &str| -> Option<NaiveDate> {
            if t.trim().is_empty() {
                Some(cd_model::table::MIN_DATE)
            } else {
                crate::format::parse_short_date(t)
            }
        };
        let (Some(eff), Some(term)) = (date(&w.date_effective), date(&w.date_term)) else { return fail("Please fix data entry errors first.") };
        if w.subscriber_id.is_empty() {
            return fail("Subscriber ID not allowed to be blank.");
        }
        if w.plan.car.name.is_empty() {
            return fail("Carrier not allowed to be blank.");
        }
        let Ok(ordinal) = w.ordinal.trim().parse::<i64>() else { return fail("Please fix data entry errors first.") };
        if !(1..=10).contains(&ordinal) {
            return fail("Please fix data entry errors first.");
        }
        let Some(relat) = w.relationship else { return fail("Relationship to Subscriber is not allowed to be blank.") };
        w.sub.subscriber_id = w.subscriber_id.clone();
        w.sub.date_effective = eff;
        w.sub.date_term = term;
        w.sub.release_info = w.release;
        w.sub.assign_ben = w.assign;
        w.sub.subsc_note = w.subsc_note.clone();
        // Region 2: the assignment of benefits (an existing subscription only).
        if !w.is_new_plan && w.sub_old.assign_ben != w.assign {
            if !self.has_permission(EnumPermType::InsPlanChangeAssign)? {
                return fail("Not authorized for InsPlanChangeAssign.");
            }
        }
        // The plan's own checks and questions, its update (or a copy), benefit sync and carrier entries.
        w.plan.insert_copy = !w.is_new_plan && !w.change_all && w.others != 0;
        if !w.is_new_plan && w.sub_old.assign_ben != w.assign {
            let ck = |b: bool| if b { "checked" } else { "unchecked" };
            w.plan.assign_log = Some((w.sub.subscriber, format!("Assignment of Benefits (pay dentist) changed from {} to {} for plan ", ck(w.sub_old.assign_ben), ck(w.assign))));
        }
        match self.ins_plan_save(&mut w.plan, yes)? {
            PlanSave::Saved => {}
            ask => return Ok(ask),
        }
        let user = self.user.clone();
        // Region 3: the patient plan.
        if ordinal != w.pat_plan.ordinal as i64 {
            w.pat_plan.ordinal = self.pat_plan_set_ordinal(w.pat_plan.pat_plan_num, ordinal)? as u8;
        } else if let Some(db) = self.db.select_one::<PatPlan>(w.pat_plan.pat_plan_num)? {
            if db.ordinal as i64 != ordinal {
                w.pat_plan.ordinal = db.ordinal;
            }
        }
        let ordinal_changed = w.pat_plan.ordinal != w.pat_plan_old.ordinal;
        w.pat_plan.is_pending = w.pending;
        w.pat_plan.relationship = Relat(relat);
        w.pat_plan.pat_id = w.pat_id.clone();
        let db_pp = self.db.select_one::<PatPlan>(w.pat_plan.pat_plan_num)?.unwrap_or_default();
        self.db.update(&w.pat_plan, &db_pp)?;
        if !w.is_new_pat_plan {
            self.ai_pat_plan_log(&w.pat_plan, &w.pat_plan_old)?;
        }
        w.sub.plan_num = w.plan.plan.plan_num;
        // The subscription.
        let db_sub = self.db.select_one::<InsSub>(w.sub.ins_sub_num)?.unwrap_or_default();
        self.db.update(&w.sub, &db_sub)?;
        // SynchPlanNumsForNewPlan.
        let (sn, pn) = (w.sub.ins_sub_num, w.sub.plan_num);
        self.db.execute(&format!("UPDATE claim INNER JOIN insbluebook ON claim.ClaimNum=insbluebook.ClaimNum SET insbluebook.PlanNum={pn} WHERE claim.InsSubNum={sn} AND claim.PlanNum!={pn}"), ())?;
        self.db.execute(&format!("UPDATE claim SET claim.PlanNum={pn} WHERE claim.InsSubNum={sn} AND claim.PlanNum!={pn}"), ())?;
        self.db.execute(&format!("UPDATE claim SET claim.PlanNum2={pn} WHERE claim.InsSubNum2={sn} AND claim.PlanNum2!={pn}"), ())?;
        self.db.execute(&format!("UPDATE claimproc SET claimproc.PlanNum={pn} WHERE claimproc.InsSubNum={sn} AND claimproc.PlanNum!={pn}"), ())?;
        self.db.execute(&format!("UPDATE payplan SET payplan.PlanNum={pn} WHERE payplan.InsSubNum={sn} AND payplan.PlanNum!={pn}"), ())?;
        self.db.execute(&format!("UPDATE etrans SET etrans.PlanNum={pn} WHERE etrans.InsSubNum!=0 AND etrans.InsSubNum={sn} AND etrans.PlanNum!={pn}"), ())?;
        // ComputeEstimatesForSubscriber.
        let pats: Vec<i64> = self
            .db
            .rows(&format!("SELECT DISTINCT PatNum FROM patplan,inssub WHERE Subscriber={} AND patplan.InsSubNum=inssub.InsSubNum", w.sub.subscriber), ())?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        for p in pats {
            self.ai_estimates(p, false)?;
        }
        self.ai_sub_log(&w.sub, &w.sub_old)?;
        // FormInsPlan_Closing with OK.
        let carrier_changed = w.plan.plan.carrier_num != w.plan.original_carrier();
        if ordinal_changed || carrier_changed || w.is_new_pat_plan || w.is_new_plan || w.plan.plan.is_medical != w.plan_opened.is_medical {
            self.ai_appt_ins_plans(w.pat_plan.pat_num)?;
        }
        if w.is_new_pat_plan
            && w.pat_plan.ordinal == 1
            && w.plan.plan.billing_type != 0
            && self.has_permission(EnumPermType::PatientBillingEdit)?
            && self.db.pref("PatInitBillingTypeFromPriInsPlan")?.as_deref() == Some("1")
        {
            let pat = self.db.select_one::<Patient>(w.pat_plan.pat_num)?.unwrap_or_default();
            if pat.billing_type != w.plan.plan.billing_type {
                let mut n = pat.clone();
                n.billing_type = w.plan.plan.billing_type;
                self.db.update(&n, &pat)?;
                let name = |s: &mut Session, d: i64| -> Result<String> { Ok(s.db.select_one::<Def>(d)?.map(|x| x.item_name).unwrap_or_default()) };
                let text = format!("Patient billing type changed from '{}' to '{}'.", name(self, pat.billing_type)?, name(self, n.billing_type)?);
                security_log::write(&mut self.db, &user, EnumPermType::PatientBillingEdit, n.pat_num, &text, 0)?;
            }
        }
        if w.is_new_pat_plan {
            let text = format!("Inserted new PatPlan for patient. InsPlanNum: {}", w.plan.plan.plan_num);
            security_log::write(&mut self.db, &user, EnumPermType::PatPlanCreate, w.pat_plan.pat_num, &text, 0)?;
            self.dp_update_tp_type(w.pat_plan.pat_num)?;
        }
        Ok(PlanSave::Saved)
    }

    /// FormInsPlan_Closing when cancelled: a new plan, its subscription and its entries removed; a new patient plan
    /// deleted (the patient's other plans move up and the estimates are computed again).
    pub fn pat_plan_cancel(&mut self, w: &PatPlanEdit) -> Result<()> {
        if w.is_new_plan {
            let plan_num = w.plan_opened.plan_num;
            // InsSubs.Delete: the subscription's patient plans, its estimates, then the row.
            let pps: Vec<i64> = self.db.rows("SELECT PatPlanNum FROM patplan WHERE InsSubNum = ?", (w.sub.ins_sub_num,))?.iter().map(|r| r[0].as_i64()).collect();
            for pp in pps {
                self.ins834_pat_plan_delete(pp)?;
            }
            self.db.execute(&format!("DELETE FROM claimproc WHERE InsSubNum = {}", w.sub.ins_sub_num), ())?;
            self.db.execute(&format!("DELETE FROM inssub WHERE InsSubNum = {}", w.sub.ins_sub_num), ())?;
            // InsPlans.Delete without the subscription or edit entries.
            if self.db.rows(&format!("SELECT 1 FROM claim WHERE PlanNum={plan_num} LIMIT 1"), ())?.is_empty() {
                self.db.execute(&format!("DELETE FROM benefit WHERE PlanNum={plan_num}"), ())?;
                self.db.execute(&format!("UPDATE securitylog SET FKey=0 WHERE FKey={plan_num} AND PermType IN (65)"), ())?;
                self.db.execute(&format!("DELETE FROM insplan WHERE PlanNum={plan_num}"), ())?;
                self.db.execute("DELETE FROM insverify WHERE FKey=? AND VerifyType=?", (plan_num, VerifyTypes::InsuranceBenefit.0))?;
            }
            self.db.execute(&format!("DELETE FROM inseditlog WHERE LogType={} AND ParentKey={plan_num}", InsEditLogType::Benefit.0), ())?;
            self.db.execute(&format!("DELETE FROM inseditlog WHERE LogType={} AND FKey={plan_num}", InsEditLogType::InsPlan.0), ())?;
        }
        if w.is_new_pat_plan {
            self.ins834_pat_plan_delete(w.pat_plan.pat_plan_num)?;
        }
        Ok(())
    }

    // ---- helpers ----

    fn ai_verify_upsert(&mut self, f_key: i64, t: VerifyTypes) -> Result<()> {
        if self.db.select::<InsVerify>("WHERE FKey = ? AND VerifyType = ?", (f_key, t.0))?.is_empty() {
            self.db.insert(&mut InsVerify { verify_type: t, f_key, ..Default::default() })?;
        }
        Ok(())
    }

    fn ai_pat_log_new(&mut self, field: &str, key: i64, t: InsEditPatLogType) -> Result<()> {
        self.db.insert(&mut InsEditPatLog { field_name: field.into(), user_num: self.user.user_num, old_value: "NEW".into(), new_value: key.to_string(), log_type: t, f_key: key, ..Default::default() })?;
        Ok(())
    }

    fn ai_pat_log(&mut self, key: i64, t: InsEditPatLogType, fields: &[(&str, String, String)]) -> Result<()> {
        for (f, old, new) in fields {
            if old != new {
                self.db.insert(&mut InsEditPatLog { field_name: f.to_string(), user_num: self.user.user_num, old_value: old.clone(), new_value: new.clone(), log_type: t, f_key: key, ..Default::default() })?;
            }
        }
        Ok(())
    }

    /// InsEditPatLogs.MakeLogEntry for an updated patient plan (the class's field order).
    fn ai_pat_plan_log(&mut self, n: &PatPlan, o: &PatPlan) -> Result<()> {
        let fields = [
            ("Ordinal", o.ordinal.to_string(), n.ordinal.to_string()),
            ("IsPending", tf(o.is_pending), tf(n.is_pending)),
            ("Relationship", o.relationship.name().to_string(), n.relationship.name().to_string()),
            ("PatID", o.pat_id.clone(), n.pat_id.clone()),
        ];
        self.ai_pat_log(n.pat_plan_num, InsEditPatLogType::PatPlan, &fields)
    }

    /// InsEditPatLogs.MakeLogEntry for an updated subscription (the class's field order).
    fn ai_sub_log(&mut self, n: &InsSub, o: &InsSub) -> Result<()> {
        let fields = [
            ("DateEffective", net_dt(o.date_effective), net_dt(n.date_effective)),
            ("DateTerm", net_dt(o.date_term), net_dt(n.date_term)),
            ("ReleaseInfo", tf(o.release_info), tf(n.release_info)),
            ("AssignBen", tf(o.assign_ben), tf(n.assign_ben)),
            ("SubscriberID", o.subscriber_id.clone(), n.subscriber_id.clone()),
            ("SubscNote", o.subsc_note.clone(), n.subsc_note.clone()),
        ];
        self.ai_pat_log(n.ins_sub_num, InsEditPatLogType::Subscriber, &fields)
    }

    fn ai_benefit_insert(&mut self, b: &mut Benefit) -> Result<()> {
        self.db.insert(b)?;
        if self.db.has_column("benefit", "ToothRange") {
            self.db.execute("UPDATE benefit SET ToothRange=NULL WHERE BenefitNum=?", (b.benefit_num,))?;
        }
        let descript = self.benefit_category_pub(b)?;
        self.ins_edit_log_pub("BenefitNum", "NEW", &b.benefit_num.to_string(), InsEditLogType::Benefit, b.benefit_num, b.plan_num, &descript)
    }

    /// Appointments.UpdateInsPlansForPat.
    fn ai_appt_ins_plans(&mut self, pat_num: i64) -> Result<()> {
        let (p1, p2) = self.current_plans(pat_num)?;
        let days: i64 = self.db.pref("ApptAutoRefreshRange")?.and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let wh = format!("WHERE appointment.AptStatus NOT IN ({},{},{},{}) AND appointment.PatNum={pat_num}", ApptStatus::Complete.0, ApptStatus::Broken.0, ApptStatus::PtNote.0, ApptStatus::PtNoteCompleted.0);
        let mut signal = true;
        if days > -1 {
            let today = self.today();
            let to = today + chrono::Duration::days(days);
            let n = self.db.rows(
                &format!("SELECT COUNT(AptNum) FROM appointment {wh} AND AptDateTime >= {} AND AptDateTime < {}", format!("'{}'", today.format("%Y-%m-%d")), format!("'{}'", (to + chrono::Duration::days(1)).format("%Y-%m-%d"))),
                (),
            )?[0][0]
                .as_i64();
            signal = n != 0;
        }
        self.db.execute(&format!("UPDATE appointment SET appointment.InsPlan1={p1},appointment.InsPlan2={p2} {wh}"), ())?;
        if signal {
            self.prefs_signal_type(InvalidType::Appointment)?;
        }
        Ok(())
    }

    /// InsPlans.ComputeEstimatesForPatNums for one patient, then Patients.SetHasIns.
    fn ai_estimates(&mut self, pat_num: i64, completed: bool) -> Result<()> {
        let mut procs: Vec<Procedure> = self.db.query_text(&format!("SELECT * FROM procedurelog WHERE PatNum={pat_num} AND ProcStatus !={} ORDER BY ProcDate", ProcStat::D.0))?;
        procs.retain(|p| p.proc_status != ProcStat::D);
        if !completed {
            procs.retain(|p| p.proc_status != ProcStat::C);
        }
        let mut cps: Vec<ClaimProc> = if procs.is_empty() {
            vec![]
        } else {
            self.db.query_text(&format!("SELECT * FROM claimproc WHERE ProcNum IN({})", procs.iter().map(|p| p.proc_num.to_string()).collect::<Vec<_>>().join(",")))?
        };
        cps.sort_by_key(|c| c.line_number);
        let data = self.ins_data(pat_num)?;
        for p in &procs {
            self.compute_estimates(p, &mut cps, false, &data, None, true)?;
        }
        let rows = self.db.rows(
            "SELECT patient.HasIns,COUNT(patplan.PatNum) FROM patient LEFT JOIN patplan ON patplan.PatNum=patient.PatNum WHERE patient.PatNum=? GROUP BY patplan.PatNum,patient.HasIns",
            (pat_num,),
        )?;
        if let Some(r) = rows.first() {
            let new = if r[1].as_i64() != 0 { "I" } else { "" };
            if new != r[0].as_str() {
                self.db.execute("UPDATE patient SET HasIns=? WHERE PatNum=?", (new.to_string(), pat_num))?;
            }
        }
        Ok(())
    }
}

impl Session {
    /// checkShowAutoComm_Click: this user's ShowAutomatedCommlog saved (UserOdPrefs.Upsert) with a UserOdPrefs signal.
    pub fn account_set_show_auto_comm(&mut self, on: bool) -> Result<()> {
        let v = if on { "1" } else { "0" };
        let first = self
            .db
            .select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ? ORDER BY UserOdPrefNum", (self.user.user_num, UserOdFkeyType::ShowAutomatedCommlog.0))?
            .into_iter()
            .next();
        match first {
            Some(p) => {
                let mut n = p.clone();
                n.value_string = v.into();
                self.db.update(&n, &p)?;
            }
            None => {
                let mut p = UserOdPref { user_num: self.user.user_num, fkey_type: UserOdFkeyType::ShowAutomatedCommlog, value_string: v.into(), ..Default::default() };
                self.db.insert(&mut p)?;
            }
        }
        self.prefs_signal_type(InvalidType::UserOdPrefs)
    }
}
