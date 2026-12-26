//! The appointment toolbar's Lists (FrmApptLists) and two of its lists: the Confirmation List (FormConfirmList with
//! Appointments.GetConfirmList / GetAddrTable, Set Status, Label and Postcard Preview with their commlogs, Print
//! List, Run Report (FormRpConfirm)) and the ASAP List (FormASAP's appointments and recalls tabs, with Appointments
//! .RefreshASAP and Recalls.GetRecallList for ASAP). Sending e-mail and texts, and Web Sched, need live services.
use crate::format::{date_time, parse_short_date, short_date_raw};
use crate::sheets_print::{draw_text, p, Align, Doc, Mode, Op, Page};
use crate::{fail, security_log, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Weekday};

/// The Lists window's choices (ApptListSelection), in its order.
pub const LIST_CHOICES: [(&str, &str); 7] = [
    ("Recall", "A list of due dates for patients who have previously been in for an exam or cleaning."),
    ("Confirmations", "A list of scheduled appointments.  These patients need to be reminded about their appointments."),
    ("Planned Tracker", "Planned appointments are created in the Chart module.  Every patient should have one or be marked done.  This list is work that has been planned but never scheduled."),
    ("Unscheduled", "A short list of appointments that need to be followed up on.   Keep this list short by deleting any that don't get scheduled quickly.  You would then track them using the Planned Appointment Tracker."),
    ("ASAP", "The short call list. A list of appointments and unscheduled recalls where the patient is available on short notice. To show this list, the \"ASAP\" checkbox must be checked on the appointment or on the Recalls for Patient."),
    ("Radiology", "A list of radiology orders associated to appointments that have not been marked as CPOE.  This list allows providers to quickly approve radiology orders which will help meet EHR measures."),
    ("Ins Verify", "A list of insurance verifications for upcoming appointments."),
];

/// The Confirmation List's show-recall choices (comboShowRecall).
pub const SHOW_RECALL: [&str; 4] = ["All", "Recall Only", "Exclude Recall", "Hygiene Prescheduled"];

/// The Confirmation List grid's columns (FillMain).
pub const CONFIRM_COLUMNS: [(&str, i32); 10] =
    [("Date Time", 70), ("DateSched", 80), ("Patient", 80), ("Age", 30), ("Contact", 150), ("Addr/Ph Note", 100), ("Status", 80), ("Procs", 110), ("Medical", 80), ("Appt Note", 124)];

/// The Confirmation List's boxes.
#[derive(Clone, Debug, Default)]
pub struct ConfirmFilter {
    pub date_from: String,
    pub date_to: String,
    /// 0: All providers.
    pub prov_num: i64,
    /// comboClinic (clinics on): Some(clinic), 0 being Unassigned; None is All (-1).
    pub clinic: Option<i64>,
    /// Index into SHOW_RECALL.
    pub show_recall: usize,
    /// comboViewStatus: 0 None (any status).
    pub view_status: i64,
    pub group_families: bool,
}

/// A row of Appointments.GetConfirmList, with the cells the grid shows.
#[derive(Clone, Debug, Default)]
pub struct ConfirmRow {
    pub apt_num: i64,
    pub pat_num: i64,
    pub guarantor: i64,
    pub clinic_num: i64,
    pub apt_date_time: NaiveDateTime,
    pub f_name: String,
    pub preferred: String,
    pub l_name: String,
    pub prefer_confirm_method: i64,
    pub guar_prefer_confirm_method: i64,
    pub email: String,
    pub guar_email: String,
    pub confirmed: String,
    pub contact: String,
    pub cells: Vec<String>,
}

/// FormConfirmList as loaded.
#[derive(Clone, Debug, Default)]
pub struct ConfirmView {
    pub filter: ConfirmFilter,
    pub providers: Vec<(i64, String)>,
    /// The ApptConfirmed definitions (short list), for Set Status and the View status box.
    pub statuses: Vec<Def>,
    pub clinics: Option<Vec<(i64, String)>>,
    pub clinic_all_allowed: bool,
    /// comboStatus is disabled without ApptConfirmStatusEdit.
    pub can_set_status: bool,
    pub rows: Vec<ConfirmRow>,
}

/// A row of Appointments.GetAddrTable.
#[derive(Clone, Debug, Default)]
pub struct ConfirmAddr {
    pub address: String,
    pub address2: String,
    pub apt_num: i64,
    pub city: String,
    pub clinic_num: i64,
    pub email: String,
    pub fam_list: String,
    pub guar_l_name: String,
    pub f_name: String,
    pub l_name: String,
    pub middle_i: String,
    pub pat_nums: String,
    pub pat_num: i64,
    pub preferred: String,
    pub state: String,
    pub zip: String,
}

/// A datetime as the text protocol returns it.
fn dt(v: &Val) -> NaiveDateTime {
    match v {
        Val::DateTime(d) => *d,
        Val::Date(d) => d.and_hms_opt(0, 0, 0).unwrap(),
        _ => NaiveDateTime::parse_from_str(v.as_str().trim(), "%Y-%m-%d %H:%M:%S")
            .or_else(|_| NaiveDate::parse_from_str(v.as_str().trim(), "%Y-%m-%d").map(|d| d.and_hms_opt(0, 0, 0).unwrap()))
            .unwrap_or(cd_model::table::MIN_DATETIME),
    }
}

/// POut.Date: 'yyyy-MM-dd'.
fn qd(d: NaiveDate) -> String {
    format!("'{}'", d.format("%Y-%m-%d"))
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

/// FormConfirmList.AddWorkDays: days ahead, skipping Saturdays and Sundays.
pub fn add_work_days(days: i32, date: NaiveDate) -> NaiveDate {
    let mut d = date;
    for _ in 0..days {
        d += Duration::days(1);
        while matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
            d += Duration::days(1);
        }
    }
    d
}

impl Session {
    fn al_pref(&mut self, name: &str) -> Result<String> {
        Ok(self.db.pref(name)?.unwrap_or_default())
    }

    fn al_pref_i64(&mut self, name: &str) -> Result<i64> {
        Ok(self.al_pref(name)?.trim().parse().unwrap_or(0))
    }

    /// Defs.GetName for a category (hidden included); blank when not found.
    fn al_def_name(&mut self, cat: DefCat, num: i64) -> Result<String> {
        if num == 0 {
            return Ok(String::new());
        }
        Ok(self.db.select::<Def>("WHERE Category = ? AND DefNum = ?", (cat.0, num))?.into_iter().next().map(|d| d.item_name).unwrap_or_default())
    }

    /// FormConfirmList_Load: the boxes as 24.3 fills them, then the list (FormConfirmList_Shown).
    pub fn confirm_list_open(&mut self) -> Result<ConfirmView> {
        let today = self.today();
        let mut v = ConfirmView {
            filter: ConfirmFilter {
                date_from: short_date_raw(add_work_days(1, today)),
                date_to: short_date_raw(add_work_days(2, today)),
                group_families: self.al_pref("ConfirmGroupByFamily")? == "1",
                ..Default::default()
            },
            providers: self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.iter().map(|p| (p.prov_num, crate::recall_list::long_desc(p))).collect(),
            statuses: self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ApptConfirmed.0,))?,
            can_set_status: self.has_permission(EnumPermType::ApptConfirmStatusEdit)?,
            ..Default::default()
        };
        if crate::clinics::enabled(&mut self.db)? {
            let user = self.user.clone();
            let mut list = vec![(0, "Unassigned".to_string())];
            for c in crate::clinics::for_user(&mut self.db, &user, false)? {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            v.clinics = Some(list);
            v.clinic_all_allowed = self.al_pref("EnterpriseApptList")? != "1";
            let cur = crate::clinics::current();
            v.filter.clinic = if cur == 0 && v.clinic_all_allowed { None } else { Some(cur) };
        }
        self.confirm_list_fill(&mut v)?;
        Ok(v)
    }

    /// FillMain: Appointments.GetConfirmList with the boxes, and the grid's cells.
    pub fn confirm_list_fill(&mut self, v: &mut ConfirmView) -> Result<()> {
        let f = v.filter.clone();
        // PIn.Date: what does not read is the empty date.
        let min = NaiveDate::from_ymd_opt(1, 1, 1).unwrap();
        let from = parse_short_date(&f.date_from).unwrap_or(min);
        let to = parse_short_date(&f.date_to).unwrap_or(min);
        let (recalls, non_recalls, hyg) = (matches!(f.show_recall, 0 | 1), matches!(f.show_recall, 0 | 2), matches!(f.show_recall, 0 | 3));
        let clinic = if v.clinics.is_some() { f.clinic.unwrap_or(-1) } else { -1 };
        v.rows = self.confirm_list_table(from, to, f.prov_num, clinic, recalls, non_recalls, hyg, f.view_status, f.group_families)?;
        Ok(())
    }

    /// Appointments.GetConfirmList.
    #[allow(clippy::too_many_arguments)]
    pub fn confirm_list_table(&mut self, from: NaiveDate, to: NaiveDate, prov: i64, clinic: i64, show_recall: bool, show_non_recall: bool, show_hyg: bool, status: i64, group: bool) -> Result<Vec<ConfirmRow>> {
        let to1 = to + Duration::days(1);
        let mut sql = format!(
            "SELECT patient.PatNum,patient.LName,patient.FName,patient.Preferred,patient.LName,patient.Guarantor,\
            AptDateTime,patient.Birthdate,patient.ClinicNum,patient.HmPhone,patient.TxtMsgOk,patient.WkPhone,patient.PriProv,\
            patient.WirelessPhone,appointment.ProcDescript,appointment.Confirmed,appointment.Note,patient.AddrNote,appointment.AptNum,patient.MedUrgNote,\
            patient.PreferConfirmMethod,guar.Email guarEmail,guar.WirelessPhone guarWirelessPhone,guar.TxtMsgOK guarTxtMsgOK,guar.ClinicNum guarClinicNum,\
            guar.PreferConfirmMethod guarPreferConfirmMethod,patient.Email,patient.Premed,securitylog.LogDateTime,guar.FName AS guarNameF \
            FROM patient \
            INNER JOIN appointment ON appointment.PatNum=patient.PatNum \
            INNER JOIN patient guar ON guar.PatNum=patient.Guarantor \
            LEFT JOIN securitylog ON securitylog.PatNum=appointment.PatNum AND securitylog.PermType={} \
            AND securitylog.FKey=appointment.AptNum ",
            EnumPermType::AppointmentCreate.0
        );
        if group {
            sql += &format!(
                "INNER JOIN (SELECT patient.Guarantor,MAX(appointment.AptDateTime) LastAptDateTime \
                FROM patient INNER JOIN appointment ON patient.PatNum=appointment.PatNum \
                WHERE AptDateTime > {} AND AptDateTime < {} AND AptStatus IN(1,4) \
                GROUP BY patient.Guarantor) t ON t.Guarantor=patient.Guarantor ",
                qd(from),
                qd(to1)
            );
        }
        sql += &format!("WHERE AptDateTime > {} AND AptDateTime < {} AND AptStatus IN(1,4) ", qd(from), qd(to1));
        if status > 0 {
            sql += &format!(" AND appointment.Confirmed={status} ");
        }
        if prov > 0 {
            sql += &format!("AND ((appointment.ProvNum={prov} AND appointment.IsHygiene=0)  OR (appointment.ProvHyg={prov} AND appointment.IsHygiene=1)) ");
        }
        if clinic >= 0 {
            sql += &format!("AND appointment.ClinicNum={clinic} ");
        }
        if show_recall && !show_non_recall && !show_hyg {
            sql += "AND appointment.AptNum IN (SELECT DISTINCT procedurelog.AptNum FROM procedurelog \
                INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum AND procedurecode.IsHygiene=1) \
                AND patient.PatNum IN (SELECT DISTINCT procedurelog.PatNum FROM procedurelog WHERE procedurelog.ProcStatus=2) ";
        } else if !show_recall && show_non_recall && !show_hyg {
            sql += "AND (appointment.AptNum NOT IN (SELECT DISTINCT AptNum FROM procedurelog \
                INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum AND procedurecode.IsHygiene=1) \
                OR patient.PatNum NOT IN (SELECT DISTINCT procedurelog.PatNum FROM procedurelog WHERE procedurelog.ProcStatus=2)) ";
        } else if !show_recall && !show_non_recall && show_hyg {
            sql += "AND (securitylog.PatNum IS NULL OR securitylog.LogDateTime < DATE(appointment.AptDateTime-INTERVAL 2 MONTH)) \
                AND (appointment.IsHygiene=1 OR appointment.AptNum IN (SELECT DISTINCT procedurelog.AptNum FROM procedurelog \
                INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum AND procedurecode.IsHygiene=1)) ";
        }
        sql += if group { "ORDER BY LastAptDateTime, Guarantor" } else { "ORDER BY AptDateTime" };
        // Columns: 0 PatNum,1 LName,2 FName,3 Preferred,4 LName,5 Guarantor,6 AptDateTime,7 Birthdate,8 ClinicNum,9 HmPhone,
        // 10 TxtMsgOk,11 WkPhone,12 PriProv,13 WirelessPhone,14 ProcDescript,15 Confirmed,16 Note,17 AddrNote,18 AptNum,
        // 19 MedUrgNote,20 PreferConfirmMethod,21 guarEmail,22 guarWirelessPhone,23 guarTxtMsgOK,24 guarClinicNum,
        // 25 guarPreferConfirmMethod,26 Email,27 Premed,28 LogDateTime,29 guarNameF
        let raw = self.db.rows_text(&sql)?;
        let today = self.today();
        let mut rows = vec![];
        for r in raw {
            let s = |i: usize| r[i].as_str();
            let method = r[20].as_i64();
            // ContactMethod: 0 None, 1 DoNotCall, 2 HmPhone, 3 WkPhone, 4 WirelessPh, 5 Email, 6 SeeNotes, 7 Mail, 8 TextMessage.
            let mut contact = match method {
                0 | 2 => format!("Hm:{}", s(9)),
                3 => format!("Wk:{}", s(11)),
                4 => format!("Cell:{}", s(13)),
                8 => format!("Text:{}", s(13)),
                5 => s(26),
                1 => "DoNotCall".to_string(),
                6 => "SeeNotes".to_string(),
                7 => "Mail".to_string(),
                _ => String::new(),
            };
            if group {
                match r[25].as_i64() {
                    4 => contact = format!("Cell:{}", s(22)),
                    8 => contact = format!("Text:{}", s(22)),
                    5 => contact = s(21),
                    _ => {}
                }
            }
            let date_sched = if s(28).is_empty() { "Unknown".to_string() } else { date_time(dt(&r[28])) };
            let email = if s(26).is_empty() && !s(21).is_empty() { s(21) } else { s(26) };
            let mut med = if s(27) == "1" { "Premedicate".to_string() } else { String::new() };
            if !s(19).is_empty() {
                if !med.is_empty() {
                    med += "\r\n";
                }
                med += &s(19);
            }
            let birth = dt(&r[7]).date();
            let age = crate::report_lists::date_to_age(birth, today);
            let confirmed = self.al_def_name(DefCat::ApptConfirmed, r[15].as_i64())?;
            let apt_dt = dt(&r[6]);
            let cells = vec![date_time(apt_dt), date_sched, name_lf_null_mi(&s(1), &s(2), &s(3)), age.to_string(), contact.clone(), s(17), confirmed.clone(), s(14), med, s(16)];
            rows.push(ConfirmRow {
                apt_num: r[18].as_i64(),
                pat_num: r[0].as_i64(),
                guarantor: r[5].as_i64(),
                clinic_num: r[8].as_i64(),
                apt_date_time: apt_dt,
                f_name: s(2),
                preferred: s(3),
                l_name: s(1),
                prefer_confirm_method: method,
                guar_prefer_confirm_method: r[25].as_i64(),
                email,
                guar_email: s(21),
                confirmed,
                contact,
                cells,
            });
        }
        Ok(rows)
    }

    /// The Set Status box (comboStatus_SelectionChangeCommitted): each selected appointment's Confirmed set, with its
    /// log entry when it changed.
    pub fn confirm_set_status(&mut self, apt_nums: &[i64], def_num: i64) -> Result<()> {
        let user = self.user.clone();
        for n in apt_nums {
            let Some(old) = self.db.select_one::<Appointment>(*n)? else { continue };
            let mut a = old.clone();
            a.confirmed = def_num;
            self.appt_update(&a, &old)?;
            if a.confirmed != old.confirmed {
                let text = format!(
                    "Appointment confirmation status changed from {} to {} from the confirmation list.",
                    self.al_def_name(DefCat::ApptConfirmed, old.confirmed)?,
                    self.al_def_name(DefCat::ApptConfirmed, a.confirmed)?
                );
                security_log::write_full(&mut self.db, &user, EnumPermType::ApptConfirmStatusEdit, a.pat_num, &text, a.apt_num, old.date_t_stamp)?;
            }
        }
        Ok(())
    }

    /// Patients.BuildAppointmentMessage (the TagReplacer tags, then [date] and [time]).
    pub fn build_appointment_message(&mut self, f_name: &str, preferred: &str, pat_clinic: i64, appt: &Appointment, template: &str) -> Result<String> {
        let at = if appt.date_time_asked_to_arrive.year() > 1880 { appt.date_time_asked_to_arrive } else { appt.apt_date_time };
        let mut t = template.to_string();
        if !t.is_empty() {
            let name = if preferred.trim().is_empty() { f_name.to_string() } else { preferred.to_string() };
            let clinic_num = if appt.clinic_num > 0 { appt.clinic_num } else { pat_clinic };
            let clinic = if clinic_num > 0 { self.db.select_one::<Clinic>(clinic_num)? } else { None };
            let title = self.al_pref("PracticeTitle")?;
            let office_name = clinic.as_ref().map(|c| c.description.clone()).filter(|d| !d.is_empty()).unwrap_or_else(|| title.clone());
            let practice_phone = self.al_pref("PracticePhone")?;
            let office_phone = crate::setup_provs::phone_reformat(&clinic.as_ref().map(|c| c.phone.clone()).filter(|p| !p.is_empty()).unwrap_or_else(|| practice_phone.clone()));
            let prov = self.formal_name(appt.prov_num)?;
            let abbr = self.db.select_one::<Provider>(appt.prov_num)?.map(|p| p.abbr).unwrap_or_default();
            let disclaimer = self.email_disclaimer(clinic.as_ref())?;
            for (tag, val) in [
                ("[NameF]", f_name.to_string()),
                ("[NameFL]", f_name.to_string()),
                ("[NamePreferredOrFirst]", name),
                ("[ClinicName]", office_name.clone()),
                ("[ClinicPhone]", office_phone.clone()),
                ("[OfficePhone]", office_phone.clone()),
                ("[OfficeName]", office_name),
                ("[PracticeName]", title),
                ("[PracticePhone]", crate::setup_provs::phone_reformat(&practice_phone)),
                ("[ProvName]", prov),
                ("[ProvAbbr]", abbr),
                ("[EmailDisclaimer]", disclaimer),
            ] {
                t = replace_ci(&t, tag, &val);
            }
        }
        let fmt = self.al_pref("PatientCommunicationDateFormat")?;
        let fmt = if fmt.is_empty() { "d".to_string() } else { fmt };
        t = t.replace("[date]", &crate::claim_print::netfmt::date(at.date(), &fmt));
        t = t.replace("[time]", &crate::format::short_time(at));
        Ok(t)
    }

    /// EmailMessages.GetEmailDisclaimer.
    fn email_disclaimer(&mut self, clinic: Option<&Clinic>) -> Result<String> {
        if self.al_pref("EmailDisclaimerIsOn")? != "1" {
            return Ok(String::new());
        }
        let d = self.al_pref("EmailDisclaimerTemplate")?;
        if d.is_empty() {
            return Ok(String::new());
        }
        let full = |a: &str, a2: &str, c: &str, s: &str, z: &str| -> String {
            // Patients.GetAddressFull.
            let mut r = a.to_string();
            if !a2.is_empty() {
                r += &format!("\r\n{a2}");
            }
            r + &format!("\r\n{c}, {s} {z}")
        };
        let mut postal = format!(
            "{}\r\n{}",
            self.al_pref("PracticeTitle")?,
            full(&self.al_pref("PracticeAddress")?, &self.al_pref("PracticeAddress2")?, &self.al_pref("PracticeCity")?, &self.al_pref("PracticeST")?, &self.al_pref("PracticeZip")?)
        );
        if crate::clinics::enabled(&mut self.db)? {
            if let Some(c) = clinic {
                let cp = full(&c.address, &c.address2, &c.city, &c.state, &c.zip);
                if !cp.replace(' ', "").replace("\r\n", "").replace(',', "").trim().is_empty() {
                    postal = format!("{}\r\n{}", c.description, cp);
                }
            }
        }
        Ok(replace_ci(&d, "[PostalAddress]", &postal))
    }

    /// Patients.BuildConfirmMessage for mail: the ConfirmPostcardMessage template.
    fn confirm_postcard_message(&mut self, a: &ConfirmAddr, appt: &Appointment) -> Result<String> {
        let template = self.al_pref("ConfirmPostcardMessage")?;
        self.build_appointment_message(&a.f_name, &a.preferred, a.clinic_num, appt, &template)
    }

    /// Appointments.GetAddrTable.
    pub fn confirm_addr_table(&mut self, apt_nums: &[i64], group: bool) -> Result<Vec<ConfirmAddr>> {
        if apt_nums.is_empty() {
            return Ok(vec![]);
        }
        let list = apt_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT patient.LName,patient.FName,patient.MiddleI,patient.Preferred, patient.Address,patient.Address2,patient.City,\
            patient.State,patient.Zip,patient.Guarantor,patient.Email,appointment.AptNum,patient.PatNum,patient.ClinicNum,\
            guar.Address AS guarAddress,guar.Address2 AS guarAddress2,\
            guar.ClinicNum AS guarClinicNum,guar.FName AS guarFName,guar.LName AS guarLName,guar.State AS guarState,\
            guar.Zip AS guarZip, guar.City AS guarCity, guar.Email as guarEmail \
            FROM appointment INNER JOIN patient ON patient.PatNum=appointment.PatNum \
            INNER JOIN patient guar ON patient.Guarantor=guar.PatNum \
            WHERE appointment.AptNum IN ({list}) ORDER BY {}appointment.AptDateTime",
            if group { "Guarantor," } else { "" }
        );
        // 0 LName,1 FName,2 MiddleI,3 Preferred,4 Address,5 Address2,6 City,7 State,8 Zip,9 Guarantor,10 Email,11 AptNum,
        // 12 PatNum,13 ClinicNum,14 guarAddress,15 guarAddress2,16 guarClinicNum,17 guarFName,18 guarLName,19 guarState,
        // 20 guarZip,21 guarCity,22 guarEmail
        let raw = self.db.rows_text(&sql)?;
        let mut out = vec![];
        let mut fam_list = String::new();
        let mut pat_nums = String::new();
        for (i, r) in raw.iter().enumerate() {
            let s = |k: usize| r[k].as_str();
            let apt_num = r[11].as_i64();
            let Some(appt) = self.db.select_one::<Appointment>(apt_num)? else { continue };
            let base = ConfirmAddr {
                apt_num,
                guar_l_name: s(18),
                f_name: s(1),
                l_name: s(0),
                middle_i: s(2),
                pat_num: r[12].as_i64(),
                preferred: s(3),
                ..Default::default()
            };
            let last_of_family = i == raw.len() - 1 || raw[i][9].as_str() != raw[i + 1][9].as_str();
            if !group {
                out.push(ConfirmAddr { address: s(4), address2: s(5), city: s(6), clinic_num: r[13].as_i64(), email: s(10), pat_nums: s(12), state: s(7), zip: s(8), ..base });
                continue;
            }
            if fam_list.is_empty() {
                if last_of_family {
                    out.push(ConfirmAddr { address: s(4), address2: s(5), city: s(6), state: s(7), zip: s(8), clinic_num: r[13].as_i64(), email: s(22), pat_nums: s(12), ..base });
                    continue;
                }
                fam_list = self.build_appointment_message(&s(1), &s(3), 0, &appt, "[NameF]:  [date] at [time]")?;
                pat_nums = s(12);
                continue;
            }
            fam_list += &format!("\r\n{}", self.build_appointment_message(&s(1), &s(3), 0, &appt, "[NameF]:  [date] at [time]")?);
            pat_nums += &format!(",{}", s(12));
            if last_of_family {
                out.push(ConfirmAddr {
                    address: s(14),
                    address2: s(15),
                    city: s(21),
                    state: s(19),
                    zip: s(20),
                    clinic_num: r[16].as_i64(),
                    email: s(22),
                    fam_list: std::mem::take(&mut fam_list),
                    pat_nums: pat_nums.clone(),
                    ..base
                });
            }
        }
        Ok(out)
    }

    /// pdLabels_PrintPage: 3 across, 10 down, from 50,75.
    pub fn confirm_labels(rows: &[ConfirmAddr], group: bool) -> Doc {
        let total = ((rows.len() as f64) / 30.0).ceil() as usize;
        let mut doc = Doc { pages: vec![] };
        let mut i = 0;
        for _ in 0..total {
            let mut ops: Vec<Op> = vec![];
            let (mut x, mut y) = (50, 75);
            while y < 1000 && i < rows.len() {
                let t = addr_text(&rows[i], group);
                let size = crate::recall_print::fit_text_old_size(&t, 11.0, 275.0);
                draw_text(&mut ops, Mode::Pdf, &t, "Microsoft Sans Serif", size, false, [0, 0, 0], (p(x as f32), p(y as f32), p(275.0), p(100.0)), Align::Left);
                x += 275;
                if x > 850 {
                    x = 50;
                    y += 100;
                }
                i += 1;
            }
            doc.pages.push(Page { width: p(850.0), height: p(1100.0), ops });
        }
        doc
    }

    /// pdCards_PrintPage: (pages, paper size in hundredths of an inch, landscape).
    pub fn confirm_postcards(&mut self, rows: &[ConfirmAddr], group: bool) -> Result<(Doc, (i32, i32), bool)> {
        let per_sheet = self.al_pref_i64("RecallPostcardsPerSheet")?;
        let (paper, landscape) = match per_sheet {
            1 => ((500, 700), true),
            3 => ((850, 1100), false),
            _ => ((850, 1100), true),
        };
        let (pw, ph) = if landscape { (paper.1, paper.0) } else { paper };
        let y_adj = (self.al_pref("RecallAdjustDown")?.trim().parse::<f64>().unwrap_or(0.0) * 100.0) as i32;
        let x_adj = (self.al_pref("RecallAdjustRight")?.trim().parse::<f64>().unwrap_or(0.0) * 100.0) as i32;
        let show_return = self.al_pref("RecallCardsShowReturnAdd")? == "1";
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let font = "Microsoft Sans Serif";
        let black = [0, 0, 0];
        let total = ((rows.len() as f64) / per_sheet.max(1) as f64).ceil() as usize;
        let mut doc = Doc { pages: vec![] };
        let mut i = 0;
        for _ in 0..total {
            let mut ops: Vec<Op> = vec![];
            let (mut x, mut y) = (x_adj, y_adj);
            while y < ph - 100 && i < rows.len() {
                let r = &rows[i];
                let at = |ops: &mut Vec<Op>, t: &str, size: f32, bold: bool, rx: i32, ry: i32, w: i32, h: i32| {
                    draw_text(ops, Mode::Pdf, t, font, size, bold, black, (p(rx as f32), p(ry as f32), p(w as f32), p(h as f32)), Align::Left);
                };
                if show_return {
                    let (head, body) = if !clinics_on || r.clinic_num == 0 {
                        let mut b = self.al_pref("PracticeAddress")? + "\r\n";
                        let a2 = self.al_pref("PracticeAddress2")?;
                        if !a2.is_empty() {
                            b += &(a2 + "\r\n");
                        }
                        b += &format!("{},  {}  {}\r\n", self.al_pref("PracticeCity")?, self.al_pref("PracticeST")?, self.al_pref("PracticeZip")?);
                        let phone = self.al_pref("PracticePhone")?;
                        b += &if phone.len() == 10 { crate::setup_provs::phone_reformat(&phone) } else { phone };
                        (format!("{}\r\n", self.al_pref("PracticeTitle")?), b)
                    } else {
                        let c = self.db.select_one::<Clinic>(r.clinic_num)?.unwrap_or_default();
                        let mut b = format!("{}\r\n", c.address);
                        if !c.address2.is_empty() {
                            b += &format!("{}\r\n", c.address2);
                        }
                        b += &format!("{},  {}  {}\r\n", c.city, c.state, c.zip);
                        b += &if c.phone.len() == 10 { crate::setup_provs::phone_reformat(&c.phone) } else { c.phone.clone() };
                        (format!("{}\r\n", c.description), b)
                    };
                    at(&mut ops, &head, 9.0, true, x + 45, y + 60, 2000, 2000);
                    at(&mut ops, &body, 8.0, false, x + 45, y + 75, 2000, 2000);
                }
                let fam = group && !r.fam_list.is_empty();
                let message = if fam {
                    self.al_pref("ConfirmPostcardFamMessage")?.replace("[FamilyApptList]", &r.fam_list)
                } else {
                    match self.db.select_one::<Appointment>(r.apt_num)? {
                        Some(a) => self.confirm_postcard_message(r, &a)?,
                        None => {
                            // 24.3 skips the card without moving on (a deleted appointment); stop here instead of looping.
                            i += 1;
                            continue;
                        }
                    }
                };
                at(&mut ops, &message, 10.0, false, x + 45, y + 180, 250, 190);
                at(&mut ops, &addr_text(r, group), 11.0, false, x + 320, y + 240, 2000, 2000);
                match per_sheet {
                    1 => y = ph - 100,
                    3 => y += 366,
                    _ => {
                        x += 550;
                        if x > 1000 {
                            x = x_adj;
                            y += 425;
                        }
                    }
                }
                i += 1;
            }
            doc.pages.push(Page { width: p(pw as f32), height: p(ph as f32), ops });
        }
        Ok((doc, paper, landscape))
    }

    /// After the postcards print: a mail commlog for each address row ("Confirmation postcard printed for ...").
    pub fn confirm_postcard_commlogs(&mut self, rows: &[ConfirmAddr]) -> Result<()> {
        let ty = self.comm_type_auto("MISC")?;
        for r in rows {
            let mut note = format!("Confirmation postcard printed for {}, {}\r\n{}\r\n", r.l_name, r.f_name, r.address);
            if !r.address2.is_empty() {
                note += &format!("{}\r\n", r.address2);
            }
            note += &format!("{}, {}   {}\r\n", r.city, r.state, r.zip);
            let mut c = Commlog {
                comm_date_time: crate::tasks_edit::client_now(),
                mode: CommItemMode::Mail,
                note,
                pat_num: r.pat_num,
                comm_type: ty,
                sent_or_received: CommSentOrReceived::Sent,
                user_num: self.user.user_num,
                ..Default::default()
            };
            self.db.insert(&mut c)?;
        }
        Ok(())
    }

    /// butPostcards_Click's choice when nothing is selected: the rows whose contact method is Mail or None.
    pub fn confirm_postcard_pick(v: &ConfirmView) -> Vec<usize> {
        v.rows.iter().enumerate().filter(|(_, r)| matches!(r.prefer_confirm_method, 0 | 7)).map(|(i, _)| i).collect()
    }

    /// butEmail_Click's checks before it sends (sending needs a live mail connection, which is not built).
    pub fn confirm_email_check(&mut self, v: &ConfirmView, selected: &[usize]) -> Result<()> {
        self.require(EnumPermType::EmailSend)?;
        if v.rows.is_empty() {
            return fail("There are no Patients in the table.  Must have at least one.");
        }
        let valid = self.db.rows("SELECT COUNT(*) FROM emailaddress WHERE SMTPserver != ''", ())?.first().map_or(0, |r| r[0].as_i64());
        if valid == 0 {
            return fail("You need to enter an SMTP server name in e-mail setup before you can send e-mail.");
        }
        if self.al_pref_i64("ConfirmStatusEmailed")? == 0 {
            return fail("No 'Status for e-mailed confirmation' set in the Setup Confirmation window.");
        }
        let group = v.filter.group_families;
        let emailed = self.al_pref_i64("ConfirmStatusEmailed")?;
        let emailed_name = self.al_def_name(DefCat::ApptConfirmed, emailed)?;
        let picked: Vec<usize> = if selected.is_empty() {
            let list: Vec<usize> = v
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    let method = if group { r.guar_prefer_confirm_method } else { r.prefer_confirm_method };
                    let email = if group { &r.guar_email } else { &r.email };
                    method == 5 && r.confirmed != emailed_name && !email.is_empty()
                })
                .map(|(i, _)| i)
                .collect();
            if list.is_empty() {
                return fail("Confirmations have been sent to all patients of email type who also have an email address entered.");
            }
            list
        } else {
            let list: Vec<usize> = selected.iter().copied().filter(|i| v.rows.get(*i).is_some_and(|r| !(if group { &r.guar_email } else { &r.email }).is_empty())).collect();
            if list.is_empty() {
                return fail("None of the selected patients had email addresses entered.");
            }
            list
        };
        fail(format!("Sending e-mail needs a live mail connection, which is not built in this program. ({} confirmations would be sent.)", picked.len()))
    }

    /// The grid printed (butPrint_Click / pd_PrintPage, landscape): "Confirmation List" and the dates as typed.
    pub fn confirm_list_print_doc(v: &ConfirmView) -> Doc {
        crate::grid_print::GridPrint {
            headings: vec![("Confirmation List".into(), 13.0, true), (format!("{} to {}", v.filter.date_from, v.filter.date_to), 10.0, true)],
            gap: 20 - crate::grid_print::print_height("Arial", 10.0, true, 1),
            columns: CONFIRM_COLUMNS.iter().map(|(h, w)| (h.to_string(), *w, crate::grid_print::ColAlign::Left)).collect(),
            rows: v.rows.iter().map(|r| r.cells.clone()).collect(),
            landscape: true,
            ..Default::default()
        }
        .doc()
    }
}

/// Patients.ReplaceTags' one tag, without regard to case.
fn replace_ci(text: &str, tag: &str, val: &str) -> String {
    let lower = text.to_lowercase();
    let t = tag.to_lowercase();
    if !lower.contains(&t) || lower.len() != text.len() {
        return text.replace(tag, val);
    }
    let mut out = String::new();
    let mut i = 0;
    while let Some(k) = lower[i..].find(&t) {
        out += &text[i..i + k];
        out += val;
        i += k + t.len();
    }
    out + &text[i..]
}

/// Patient.GetNameLF() on the Patient FillMain makes (LName, FName and Preferred set; MiddleI left null, which counts
/// as not blank): the comma always, and a space at the end.
fn name_lf_null_mi(l: &str, f: &str, preferred: &str) -> String {
    let mut n = l.to_string() + ",";
    if !preferred.is_empty() {
        n += &format!(" '{preferred}'");
    }
    if !f.is_empty() {
        if !n.is_empty() && !n.ends_with(' ') {
            n.push(' ');
        }
        n += f;
    }
    if !n.is_empty() && !n.ends_with(' ') {
        n.push(' ');
    }
    n
}

/// The name and address block of a label or card.
fn addr_text(r: &ConfirmAddr, group: bool) -> String {
    let mut t = if group && !r.fam_list.is_empty() { format!("{} Household\r\n", r.guar_l_name) } else { format!("{} {} {}\r\n", r.f_name, r.middle_i, r.l_name) };
    t += &format!("{}\r\n", r.address);
    if !r.address2.is_empty() {
        t += &format!("{}\r\n", r.address2);
    }
    t += &format!("{}, {}   {}\r\n", r.city, r.state, r.zip);
    t
}

/// FormRpConfirm's two field lists.
pub const RP_CONFIRM_FIELDS1: [&str; 15] =
    ["LName", "FName", "MiddleI", "Preferred", "Salutation", "Address", "Address2", "City", "State", "Zip", "HmPhone", "WkPhone", "WirelessPhone", "Birthdate", "AptDateTime"];
pub const RP_CONFIRM_FIELDS2: [&str; 29] = [
    "BillingType", "CreditType", "SSN", "ChartNumber", "FeeSched", "Position", "Gender", "PatStatus", "PatNum", "Email", "EstBalance", "AddrNote", "FamFinUrgNote", "MedUrgNote", "ApptModNote", "PriCarrier",
    "PriRelationship", "SecCarrier", "SecRelationship", "StudentStatus", "SchoolName", "PriProv", "SecProv", "Guarantor", "ImageFolder",
    "", "", "", "",
];

/// FormRpConfirm.butOK_Click's query; None when no field is chosen ("At least one field must be selected.").
pub fn rp_confirm_sql(sel1: &[bool], sel2: &[bool], apt_nums: &[i64]) -> Option<String> {
    let mut fields: Vec<&str> = RP_CONFIRM_FIELDS1.iter().zip(sel1).filter(|(_, s)| **s).map(|(f, _)| *f).collect();
    fields.extend(RP_CONFIRM_FIELDS2.iter().zip(sel2).filter(|(f, s)| **s && !f.is_empty()).map(|(f, _)| *f));
    if fields.is_empty() {
        return None;
    }
    let carrier = |ord: i32, alias: &str| {
        format!(
            "(SELECT carrier.CarrierName FROM patplan,inssub,insplan,carrier WHERE patplan.PatNum=patient.PatNum \
            AND patplan.InsSubNum=inssub.InsSubNum AND inssub.PlanNum=insplan.PlanNum AND insplan.CarrierNum=carrier.CarrierNum AND patplan.Ordinal={ord} LIMIT 1) {alias}"
        )
    };
    let rel = |ord: i32, alias: &str| format!("(SELECT Relationship FROM patplan WHERE patplan.PatNum=patient.PatNum AND patplan.Ordinal={ord} LIMIT 1) {alias}");
    let cols: Vec<String> = fields
        .iter()
        .map(|f| match *f {
            "AptDateTime" => "appointment.AptDateTime".to_string(),
            "PriCarrier" => carrier(1, "PriCarrier"),
            "PriRelationship" => rel(1, "PriRelationship"),
            "SecCarrier" => carrier(2, "SecCarrier"),
            "SecRelationship" => rel(2, "SecRelationship"),
            f => format!("patient.{f}"),
        })
        .collect();
    let mut sql = format!("SELECT {} FROM patient,appointment WHERE patient.PatNum=appointment.PatNum AND(", cols.join(","));
    for (i, n) in apt_nums.iter().enumerate() {
        if i > 0 {
            sql += " OR";
        }
        sql += &format!(" appointment.AptNum='{n}'");
    }
    Some(sql + ")")
}

// ---------------------------------------------------------------------------------------------------------------
// The ASAP List.

/// FormASAP's appointment statuses (comboAptStatus).
pub const ASAP_STATUSES: [(ApptStatus, &str); 4] =
    [(ApptStatus::Scheduled, "Scheduled"), (ApptStatus::Planned, "Planned"), (ApptStatus::UnschedList, "UnschedList"), (ApptStatus::Broken, "Broken")];
/// comboShowHygiene (FromASAPShowAppointment descriptions).
pub const ASAP_SHOW: [&str; 3] = ["All", "Non-Hygiene", "Hygiene"];
/// The appointments grid's columns.
pub const ASAP_COLUMNS: [(&str, f32); 8] = [("Patient", 140.0), ("Date", 65.0), ("Unsched Status", 110.0), ("Apt Status", 75.0), ("Prov", 50.0), ("Procedures", 150.0), ("Length", 60.0), ("Notes", 160.0)];

/// FormASAP's boxes.
#[derive(Clone, Debug, Default)]
pub struct AsapFilter {
    /// 0: All.
    pub prov_num: i64,
    pub site_num: i64,
    pub clinic: Option<i64>,
    /// The statuses chosen (none: all four).
    pub statuses: Vec<ApptStatus>,
    pub show: usize,
    pub code_start: String,
    pub code_end: String,
    // The recalls tab.
    pub date_start: String,
    pub date_end: String,
    pub group_families: bool,
    pub reminders: usize,
}

/// An ASAP appointment row.
#[derive(Clone, Debug, Default)]
pub struct AsapRow {
    pub appt: Appointment,
    pub cells: Vec<String>,
}

/// FormASAP as loaded.
#[derive(Clone, Debug, Default)]
pub struct AsapView {
    pub filter: AsapFilter,
    pub providers: Vec<(i64, String)>,
    pub sites: Option<Vec<(i64, String)>>,
    pub clinics: Option<Vec<(i64, String)>>,
    pub clinic_all_allowed: bool,
    pub rows: Vec<AsapRow>,
    /// The recalls tab: the display fields' headings and widths, and the rows (recall, patient, cells).
    pub recall_fields: Vec<(String, String, i32)>,
    pub recalls: Vec<(i64, i64, Vec<String>)>,
}

impl Session {
    /// FormASAP_Load and the appointments grid.
    pub fn asap_open(&mut self) -> Result<AsapView> {
        let today = self.today();
        let past = self.al_pref_i64("RecallDaysPast")?;
        let future = self.al_pref_i64("RecallDaysFuture")?;
        let mut v = AsapView {
            filter: AsapFilter {
                group_families: self.al_pref("RecallGroupByFamily")? == "1",
                date_start: if past == -1 { String::new() } else { short_date_raw(today - Duration::days(past)) },
                date_end: if future == -1 { String::new() } else { short_date_raw(today + Duration::days(future)) },
                ..Default::default()
            },
            providers: self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.iter().map(|p| (p.prov_num, crate::recall_list::long_desc(p))).collect(),
            ..Default::default()
        };
        if self.al_pref("EasyHidePublicHealth")? != "1" {
            v.sites = Some(self.db.select::<Site>("ORDER BY Description", ())?.into_iter().map(|s| (s.site_num, s.description)).collect());
        }
        if crate::clinics::enabled(&mut self.db)? {
            let user = self.user.clone();
            let mut list = vec![(0, "Unassigned".to_string())];
            for c in crate::clinics::for_user(&mut self.db, &user, false)? {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            v.clinics = Some(list);
            v.clinic_all_allowed = self.al_pref("EnterpriseApptList")? != "1";
            let cur = crate::clinics::current();
            v.filter.clinic = if cur == 0 && v.clinic_all_allowed { None } else { Some(cur) };
        }
        let fields = self.db.select::<DisplayField>("WHERE Category = ? ORDER BY ItemOrder", (DisplayFieldCategory::RecallList.0,))?;
        v.recall_fields = if fields.is_empty() {
            [("Due Date", 75), ("Patient", 120), ("Age", 30), ("Type", 60), ("Interval", 50), ("#Remind", 55), ("LastRemind", 75), ("Contact", 120), ("Status", 130), ("Note", 215)]
                .iter()
                .map(|(n, w)| (n.to_string(), n.to_string(), *w))
                .collect()
        } else {
            fields.into_iter().map(|d| (d.internal_name.clone(), if d.description.is_empty() { d.internal_name } else { d.description }, d.column_width)).collect()
        };
        self.asap_fill(&mut v)?;
        Ok(v)
    }

    /// FillGridAppts: Appointments.RefreshASAP and the rows (the hygiene filter applied).
    pub fn asap_fill(&mut self, v: &mut AsapView) -> Result<()> {
        let f = v.filter.clone();
        let clinic = if v.clinics.is_some() { f.clinic.unwrap_or(-1) } else { -1 };
        let site = if v.sites.is_some() { f.site_num } else { 0 };
        let appts = self.refresh_asap(f.prov_num, site, clinic, &f.statuses, &f.code_start, &f.code_end)?;
        let defs = self.db.select::<Def>("WHERE Category = ?", (DefCat::RecallUnschedStatus.0,))?;
        v.rows.clear();
        for a in appts {
            if (f.show == 2 && !a.is_hygiene) || (f.show == 1 && a.is_hygiene) {
                continue;
            }
            let pat = self.db.select_one::<Patient>(a.pat_num)?;
            // Patients.GetPatientNameList: LName, 'Preferred' FName MiddleI.
            let name = pat.map(|p| crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i)).unwrap_or_else(|| "UNKNOWN".into());
            let date = if a.apt_date_time.year() < 1880 { String::new() } else { short_date_raw(a.apt_date_time.date()) };
            let unsched = defs.iter().find(|d| d.def_num == a.unsched_status && a.unsched_status != 0).map(|d| d.item_name.clone()).unwrap_or_default();
            let prov = if a.is_hygiene { a.prov_hyg } else { a.prov_num };
            let abbr = self.db.select_one::<Provider>(prov)?.map(|p| p.abbr).unwrap_or_default();
            let status = ["", "Scheduled", "Complete", "UnschedList", "ASAP", "Broken", "Planned", "PtNote", "PtNoteCompleted"].get(a.apt_status.0 as usize).copied().unwrap_or("").to_string();
            let cells = vec![name, date, unsched, status, abbr, a.proc_descript.clone(), (a.pattern.chars().count() * 5).to_string(), a.note.clone()];
            v.rows.push(AsapRow { appt: a, cells });
        }
        Ok(())
    }

    /// Appointments.RefreshASAP.
    pub fn refresh_asap(&mut self, prov: i64, site: i64, clinic: i64, statuses: &[ApptStatus], start: &str, end: &str) -> Result<Vec<Appointment>> {
        let mut codes: Vec<i64> = vec![];
        if !start.is_empty() {
            codes = self.db.rows_text(&format!("SELECT CodeNum FROM procedurecode WHERE ProcCode BETWEEN '{}' AND '{}' ", esc(start), esc(end)))?.iter().map(|r| r[0].as_i64()).collect();
            if codes.is_empty() {
                return Ok(vec![]);
            }
        }
        let mut sql = "SELECT appointment.* FROM appointment ".to_string();
        if site > 0 {
            sql += "LEFT JOIN patient ON patient.PatNum=appointment.PatNum ";
        }
        sql += &format!("WHERE appointment.Priority={} ", ApptPriority::ASAP.0);
        if prov > 0 {
            sql += &format!("AND (appointment.ProvNum={prov} OR appointment.ProvHyg={prov}) ");
        }
        if site > 0 {
            sql += &format!("AND patient.SiteNum={site} ");
        }
        if clinic >= 0 {
            sql += &format!("AND appointment.ClinicNum={clinic} ");
        }
        if !statuses.is_empty() {
            sql += &format!("AND appointment.AptStatus IN ({}) ", statuses.iter().map(|s| s.0.to_string()).collect::<Vec<_>>().join(","));
        } else {
            sql += "AND appointment.AptStatus IN(1,3,5,6) ";
        }
        sql += "AND NOT EXISTS(SELECT * FROM appointment a2 WHERE a2.NextAptNum=appointment.AptNum AND appointment.AptStatus=6) GROUP BY appointment.AptNum ORDER BY appointment.AptDateTime";
        let mut list = self.db.query_text::<Appointment>(&sql)?;
        if !codes.is_empty() && !list.is_empty() {
            let nums = list.iter().map(|a| a.apt_num.to_string()).collect::<Vec<_>>().join(",");
            let keep: Vec<i64> = self
                .db
                .rows_text(&format!(
                    "SELECT procedurelog.AptNum,procedurelog.PlannedAptNum,procedurelog.CodeNum FROM procedurelog WHERE procedurelog.AptNum IN({nums}) OR procedurelog.PlannedAptNum IN({nums}) GROUP BY procedurelog.AptNum,procedurelog.PlannedAptNum,procedurelog.CodeNum"
                ))?
                .iter()
                .filter(|r| codes.contains(&r[2].as_i64()))
                .map(|r| if r[0].as_i64() > 0 { r[0].as_i64() } else { r[1].as_i64() })
                .collect();
            list.retain(|a| keep.contains(&a.apt_num));
        }
        Ok(list)
    }

    /// RemoveAppts_Click: each selected appointment's priority set to normal, with its log entry.
    pub fn asap_remove_appts(&mut self, apt_nums: &[i64]) -> Result<()> {
        self.require(EnumPermType::AppointmentEdit)?;
        let user = self.user.clone();
        for n in apt_nums {
            let Some(old) = self.db.select_one::<Appointment>(*n)? else { continue };
            // Appointments.SetPriority.
            self.db.execute("UPDATE appointment SET Priority = ? WHERE AptNum = ?", (ApptPriority::Normal.0, *n))?;
            self.set_invalid_appt(&old, &old)?;
            self.history_entry_for(old.apt_num, HistAppointmentAction::Changed)?;
            security_log::write_full(&mut self.db, &user, EnumPermType::AppointmentEdit, old.pat_num, "Appointment priority set from ASAP to normal from ASAP list.", old.apt_num, old.date_t_stamp)?;
        }
        Ok(())
    }

    /// SendPinboard_Click's checks: the appointments that may go to the pinboard, and the message 24.3 shows (if any).
    pub fn asap_pinboard(&mut self, apt_nums: &[i64]) -> Result<(Vec<i64>, Option<String>)> {
        if apt_nums.is_empty() {
            return fail("Please select an appointment first.");
        }
        let mut out = vec![];
        let mut skipped = 0;
        for n in apt_nums {
            let Some(a) = self.db.select_one::<Appointment>(*n)? else { continue };
            let pat = self.db.select_one::<Patient>(a.pat_num)?;
            if pat.is_some_and(|p| p.pat_status == PatientStatus::Archived || p.pat_status == PatientStatus::Deceased) {
                skipped += 1;
                continue;
            }
            if a.apt_status == ApptStatus::Planned && !self.db.select::<Procedure>("WHERE PlannedAptNum = ? AND ProcStatus = ?", (a.apt_num, ProcStat::C.0))?.is_empty() {
                return fail("Not allowed to send a planned appointment to the pinboard if completed procedures are attached. Edit the planned appointment first.");
            }
            out.push(a.apt_num);
        }
        let mut msgs = vec![];
        if skipped > 0 {
            msgs.push(format!("Appointments skipped because patient status is archived or deceased: {skipped}."));
        }
        if out.is_empty() {
            msgs.push("There are no appointments to send to the pinboard.".into());
        }
        Ok((out, if msgs.is_empty() { None } else { Some(msgs.join("\r\n")) }))
    }

    /// FillGridRecalls: Recalls.GetRecallList for ASAP (sorted by due date) with the recall list's display fields.
    pub fn asap_fill_recalls(&mut self, v: &mut AsapView) -> Result<()> {
        let f = v.filter.clone();
        let min = NaiveDate::from_ymd_opt(1, 1, 1).unwrap();
        let from = if f.date_start.is_empty() { min } else { parse_short_date(&f.date_start).unwrap_or(min) };
        let to = if f.date_end.is_empty() { NaiveDate::from_ymd_opt(9999, 12, 31).unwrap() } else { parse_short_date(&f.date_end).unwrap_or(min) };
        let clinic = if v.clinics.is_some() { f.clinic } else { None };
        let site = if v.sites.is_some() { f.site_num } else { 0 };
        let codes = if f.code_start.is_empty() { None } else { Some((f.code_start.clone(), f.code_end.clone())) };
        let rows = self.recall_list_rows_asap(from, to, f.group_families, f.prov_num, clinic, site, f.reminders, codes)?;
        v.recalls = rows
            .into_iter()
            .map(|r| {
                let cells = v
                    .recall_fields
                    .iter()
                    .map(|(n, _, _)| match n.as_str() {
                        "Due Date" => r.due_text.clone(),
                        "Patient" => r.patient_name.clone(),
                        "Age" => r.age.to_string(),
                        "Type" => r.recall_type.clone(),
                        "Interval" => r.interval.clone(),
                        "#Remind" => r.reminders_text.clone(),
                        "LastRemind" => r.last_remind.clone(),
                        "Contact" => r.contact.clone(),
                        "Status" => r.status_text.clone(),
                        "Note" => r.note.clone(),
                        "BillingType" => r.billing_type.clone(),
                        "WebSched" => r.web_sched_desc.clone(),
                        _ => String::new(),
                    })
                    .collect();
                (r.recall_num, r.pat_num, cells)
            })
            .collect();
        Ok(())
    }

    /// RemoveRecalls_Click: each selected recall's priority set to normal, with its log entry.
    pub fn asap_remove_recalls(&mut self, recall_nums: &[i64]) -> Result<()> {
        let user = self.user.clone();
        for n in recall_nums {
            let Some(old) = self.db.select_one::<Recall>(*n)? else { continue };
            let mut r = old.clone();
            r.priority = RecallPriority::Normal;
            self.db.update(&r, &old)?;
            security_log::write(&mut self.db, &user, EnumPermType::RecallEdit, r.pat_num, "Recall priority set to Normal from the ASAP List.", 0)?;
        }
        Ok(())
    }
}

impl Session {
    /// MakeAppointment_Click (recalls tab): a recall appointment for each selected recall, each going to the pinboard.
    /// Returns (appointment, patient) pairs.
    pub fn asap_make_appointments(&mut self, recall_nums: &[i64]) -> Result<Vec<(i64, i64)>> {
        if recall_nums.is_empty() || !self.has_permission(EnumPermType::AppointmentCreate)? {
            self.require(EnumPermType::AppointmentCreate)?;
            return Ok(vec![]);
        }
        let mut out = vec![];
        for n in recall_nums {
            let Some(r) = self.db.select_one::<Recall>(*n)? else { continue };
            let Some(pat) = self.db.select_one::<Patient>(r.pat_num)? else { continue };
            if pat.pat_status == PatientStatus::Archived || pat.pat_status == PatientStatus::Deceased {
                let st = if pat.pat_status == PatientStatus::Archived { "archived" } else { "deceased" };
                return fail(format!("Appointments cannot be scheduled for {st} patients."));
            }
            let apt = self.create_recall_apt(&pat, r.recall_num)?;
            out.push((apt, pat.pat_num));
        }
        Ok(out)
    }
}
