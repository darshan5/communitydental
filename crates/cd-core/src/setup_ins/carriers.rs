//! Lists > Insurance Carriers (FormCarriers: the list with its phone and hidden filters, Add, Combine with its
//! picker and mismatch warning) and the carrier window (FormCarrierEdit: Save with 24.3's insurance edit log and audit
//! text, Delete with its in-use refusals); Lists > Insurance Plans (FormInsPlans: the search list, Hide Unused).
use crate::format::{compare_codes, short_date_raw};
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// A row of the carriers list (Carriers.GetBigList).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CarrierRow {
    pub carrier_num: i64,
    /// Carrier Name, Phone, Address, City, ST, Zip, ElectID, Hidden, Plans.
    pub cells: Vec<String>,
}

/// The carriers window's filters.
#[derive(Clone, Debug, Default)]
pub struct CarrierFilter {
    /// 24.3 passes the name and ElectID boxes to its query but does not filter on them; only the phone digits and the
    /// hidden box narrow the list.
    pub name: String,
    pub elect_id: String,
    pub phone: String,
    pub show_hidden: bool,
}

/// The carrier window.
#[derive(Clone, Debug, Default)]
pub struct CarrierEdit {
    pub carrier: Carrier,
    pub old: Carrier,
    pub is_new: bool,
    /// The carrier came from the window's defaults rather than the database, so its color is .NET's named Black.
    pub color_named_black: bool,
    pub can_edit: bool,
    pub group_names: Vec<Def>,
    pub dependent_plans: Vec<String>,
}

/// .NET's Color.ToString for a color read from the database (FromArgb), or the named Black of a new carrier.
pub(super) fn color_text(argb: i32, named_black: bool) -> String {
    if named_black {
        return "Color [Black]".into();
    }
    let v = argb as u32;
    format!("Color [A={}, R={}, G={}, B={}]", v >> 24, (v >> 16) & 255, (v >> 8) & 255, v & 255)
}

pub(super) fn tf(b: bool) -> String {
    if b { "True" } else { "False" }.into()
}

fn can_sup_text(t: CanSupTransTypes) -> String {
    let n = t.name();
    if n.is_empty() {
        t.0.to_string()
    } else {
        n.into()
    }
}

pub(super) fn trusted_text(t: TrustedEtransTypes) -> String {
    match t.0 {
        0 => "None".into(),
        1 => "RealTimeEligibility".into(),
        x => x.to_string(),
    }
}

/// Carrier's logged fields in 24.3's declaration order, as their ToString (InsEditLogs skips the entry and time stamp
/// columns).
pub(super) fn carrier_fields(c: &Carrier, named_black: bool) -> Vec<(&'static str, String)> {
    vec![
        ("CarrierNum", c.carrier_num.to_string()),
        ("CarrierName", c.carrier_name.clone()),
        ("Address", c.address.clone()),
        ("Address2", c.address2.clone()),
        ("City", c.city.clone()),
        ("State", c.state.clone()),
        ("Zip", c.zip.clone()),
        ("Phone", c.phone.clone()),
        ("ElectID", c.elect_id.clone()),
        ("NoSendElect", c.no_send_elect.name().into()),
        ("IsCDA", tf(c.is_cda)),
        ("CDAnetVersion", c.cd_anet_version.clone()),
        ("CanadianNetworkNum", c.canadian_network_num.to_string()),
        ("IsHidden", tf(c.is_hidden)),
        ("CanadianEncryptionMethod", c.canadian_encryption_method.to_string()),
        ("CanadianSupportedTypes", can_sup_text(c.canadian_supported_types)),
        ("TIN", c.tin.clone()),
        ("CarrierGroupName", c.carrier_group_name.to_string()),
        ("ApptTextBackColor", color_text(c.appt_text_back_color, named_black)),
        ("IsCoinsuranceInverted", tf(c.is_coinsurance_inverted)),
        ("TrustedEtransFlags", trusted_text(c.trusted_etrans_flags)),
        ("CobInsPaidBehaviorOverride", c.cob_ins_paid_behavior_override.name().into()),
        ("EraAutomationOverride", c.era_automation_override.name().into()),
        ("OrthoInsPayConsolidate", c.ortho_ins_pay_consolidate.name().into()),
    ]
}

const BLACK: i32 = -16777216;

impl Session {
    pub(super) fn ins_edit_log(&mut self, field: &str, old: &str, new: &str, log_type: InsEditLogType, f_key: i64, parent: i64, descript: &str) -> Result<()> {
        let mut l = InsEditLog {
            f_key,
            log_type,
            field_name: field.into(),
            old_value: old.into(),
            new_value: new.into(),
            user_num: self.user.user_num,
            parent_key: parent,
            description: descript.into(),
            ..Default::default()
        };
        self.db.insert(&mut l)?;
        Ok(())
    }

    /// InsEditLogs.MakeLogEntry for a carrier: NEW for an insert, every field DELETED for a delete, the changed fields
    /// for an update.
    fn carrier_edit_log(&mut self, new: Option<&Carrier>, old: Option<&Carrier>, old_named_black: bool) -> Result<()> {
        let key = new.or(old).unwrap();
        let descript = format!("{} - {}", key.carrier_num, key.carrier_name);
        let t = InsEditLogType::Carrier;
        match (new, old) {
            (Some(n), None) => self.ins_edit_log("CarrierNum", "NEW", &n.carrier_num.to_string(), t, n.carrier_num, 0, &descript),
            (None, Some(o)) => {
                for (f, v) in carrier_fields(o, false) {
                    self.ins_edit_log(f, &v, "DELETED", t, o.carrier_num, 0, &descript)?;
                }
                Ok(())
            }
            (Some(n), Some(o)) => {
                let (nf, of) = (carrier_fields(n, false), carrier_fields(o, old_named_black));
                for ((f, nv), (_, ov)) in nf.iter().zip(&of) {
                    if nv != ov {
                        self.ins_edit_log(f, ov, nv, t, n.carrier_num, 0, &descript)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Carriers.GetBigList: the carriers by name, with their plan counts; the phone box matches its digits in order.
    pub fn carriers_list(&mut self, f: &CarrierFilter) -> Result<Vec<CarrierRow>> {
        let digits: Vec<char> = f.phone.chars().filter(|c| c.is_ascii_digit()).collect();
        let regexp = digits.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("[^0-9]*");
        let mut sql = "SELECT Address,Address2,canadiannetwork.Abbrev,carrier.CarrierNum,CarrierName,CDAnetVersion,City,ElectID,\
            COUNT(insplan.PlanNum) insPlanCount,IsCDA,carrier.IsHidden,Phone,State,Zip \
            FROM carrier LEFT JOIN canadiannetwork ON canadiannetwork.CanadianNetworkNum=carrier.CanadianNetworkNum \
            LEFT JOIN insplan ON insplan.CarrierNum=carrier.CarrierNum WHERE 1 "
            .to_string();
        if !regexp.is_empty() {
            sql += &format!("AND Phone REGEXP '{regexp}' ");
        }
        if !f.show_hidden {
            sql += "AND carrier.IsHidden=0 ";
        }
        sql += "GROUP BY carrier.CarrierNum ORDER BY CarrierName";
        Ok(self
            .db
            .rows_text(&sql)?
            .into_iter()
            .map(|r| CarrierRow {
                carrier_num: r[3].as_i64(),
                cells: vec![
                    r[4].as_str(),
                    r[11].as_str(),
                    r[0].as_str(),
                    r[6].as_str(),
                    r[12].as_str(),
                    r[13].as_str(),
                    r[7].as_str(),
                    if r[10].as_i64() != 0 { "X".into() } else { String::new() },
                    r[8].as_str(),
                ],
            })
            .collect())
    }

    /// Lists > Insurance Carriers: whether Add is allowed (CarrierCreate).
    pub fn carriers_can_add(&mut self) -> Result<bool> {
        self.has_permission(EnumPermType::CarrierCreate)
    }

    fn carrier_window(&mut self, carrier: Carrier, is_new: bool, named_black: bool) -> Result<CarrierEdit> {
        let can_edit = if is_new { self.has_permission(EnumPermType::CarrierCreate)? } else { self.has_permission(EnumPermType::CarrierEdit)? };
        let group_names = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::CarrierGroupNames.0,))?;
        let dependent_plans = self
            .db
            .rows_text(&format!(
                "SELECT CONCAT(CONCAT(LName,', '),FName) FROM patient,insplan,inssub WHERE patient.PatNum=inssub.Subscriber AND insplan.PlanNum=inssub.PlanNum AND insplan.CarrierNum = '{}' ORDER BY LName,FName",
                carrier.carrier_num
            ))?
            .into_iter()
            .map(|r| r[0].as_str())
            .collect();
        Ok(CarrierEdit { old: carrier.clone(), carrier, is_new, color_named_black: named_black, can_edit, group_names, dependent_plans })
    }

    /// Double-click: the carrier as stored.
    pub fn carrier_open(&mut self, num: i64) -> Result<CarrierEdit> {
        let Some(c) = self.db.select_one::<Carrier>(num)? else { return fail("The carrier was deleted by another user.") };
        self.carrier_window(c, false, false)
    }

    /// Add: a new carrier named and phoned from the filter boxes (the phone reformatted), black text background.
    pub fn carrier_new(&mut self, f: &CarrierFilter) -> Result<CarrierEdit> {
        let c = Carrier { carrier_name: f.name.clone(), phone: crate::setup_provs::phone_reformat(&f.phone), appt_text_back_color: BLACK, ..Default::default() };
        self.carrier_window(c, true, true)
    }

    /// Save (butSave_Click).
    pub fn carrier_save(&mut self, e: &mut CarrierEdit) -> Result<()> {
        if e.carrier.carrier_name.is_empty() {
            return fail("Carrier Name cannot be blank.");
        }
        // The picker keeps .NET's named Black until another color is chosen.
        let named_black_now = e.color_named_black && e.carrier.appt_text_back_color == BLACK;
        let old = e.old.clone();
        let user = self.user.clone();
        if e.is_new {
            e.carrier.sec_user_num_entry = user.user_num;
            self.db.insert(&mut e.carrier)?;
            self.carrier_edit_log(Some(&e.carrier.clone()), None, false)?;
            security_log::write(&mut self.db, &user, EnumPermType::CarrierCreate, 0, &format!("Carrier {} manually created.", e.carrier.carrier_name), 0)?;
        } else {
            self.db.update(&e.carrier, &old)?;
            let mut logged_new = e.carrier.clone();
            if named_black_now {
                logged_new.appt_text_back_color = BLACK;
            }
            self.carrier_edit_log(Some(&logged_new), Some(&old), false)?;
            if old.carrier_name != e.carrier.carrier_name {
                let text = format!("Carrier name changed in Edit Carrier window from {} to {}", old.carrier_name, e.carrier.carrier_name);
                security_log::write(&mut self.db, &user, EnumPermType::InsPlanChangeCarrierName, 0, &text, 0)?;
            }
        }
        // GetSecurityLogMessage.
        let c = &e.carrier;
        let new_vals = [
            ("phone", c.phone.clone(), old.phone.clone()),
            ("address", c.address.clone(), old.address.clone()),
            ("address2", c.address2.clone(), old.address2.clone()),
            ("city", c.city.clone(), old.city.clone()),
            ("state", c.state.clone(), old.state.clone()),
            ("zip", c.zip.clone(), old.zip.clone()),
            ("electID", c.elect_id.clone(), old.elect_id.clone()),
            ("send electronically", c.no_send_elect.name().into(), old.no_send_elect.name().into()),
            ("send paid by other insurance", c.cob_ins_paid_behavior_override.name().into(), old.cob_ins_paid_behavior_override.name().into()),
            ("ERA automation", c.era_automation_override.name().into(), old.era_automation_override.name().into()),
            ("consolidate ortho ins payments", c.ortho_ins_pay_consolidate.name().into(), old.ortho_ins_pay_consolidate.name().into()),
            ("carrier group", c.carrier_group_name.to_string(), old.carrier_group_name.to_string()),
            ("is hidden", tf(c.is_hidden), tf(old.is_hidden)),
            ("is trusted", trusted_text(c.trusted_etrans_flags), trusted_text(old.trusted_etrans_flags)),
            ("is CDA", tf(c.is_cda), tf(old.is_cda)),
            ("text back color", color_text(c.appt_text_back_color, named_black_now), color_text(old.appt_text_back_color, e.color_named_black)),
            ("import benefit coinsurance inverted", tf(c.is_coinsurance_inverted), tf(old.is_coinsurance_inverted)),
        ];
        let mut msg = String::new();
        if e.is_new {
            msg += &format!("Carrier {}:\r\n", c.carrier_name);
        } else if c.carrier_name != old.carrier_name {
            msg += &format!("Carrier name changed from '{}' to '{}'\r\n", old.carrier_name, c.carrier_name);
        }
        for (label, n, o) in new_vals {
            if e.is_new {
                msg += &format!("{label} initialized with value '{n}'\r\n");
            } else if n != o {
                msg += &format!("Carrier {label} changed from '{o}' to '{n}'\r\n");
            }
        }
        if !msg.is_empty() {
            let perm = if e.is_new { EnumPermType::CarrierCreate } else { EnumPermType::CarrierEdit };
            security_log::write(&mut self.db, &user, perm, 0, &msg, 0)?;
        }
        self.carriers_signal()?;
        e.is_new = false;
        e.old = e.carrier.clone();
        Ok(())
    }

    fn carriers_signal(&mut self) -> Result<()> {
        let mut sig = Signalod { i_type: InvalidType::Carriers, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// Delete after "Delete Carrier?" (Carriers.Delete): refused while plans or the claim history use it.
    pub fn carrier_delete(&mut self, e: &CarrierEdit) -> Result<()> {
        let c = &e.carrier;
        let users = self.db.rows_text(&format!(
            "SELECT insplan.PlanNum,CONCAT(CONCAT(LName,', '),FName) FROM insplan LEFT JOIN inssub ON insplan.PlanNum=inssub.PlanNum \
             LEFT JOIN patient ON inssub.Subscriber=patient.PatNum WHERE insplan.CarrierNum = {} ORDER BY LName,FName",
            c.carrier_num
        ))?;
        if !users.is_empty() {
            let names: Vec<String> = users.iter().map(|r| r[1].as_str()).collect();
            return fail(format!("Not allowed to delete carrier because it is in use.  Subscribers using this carrier include {}", names.join("; ")));
        }
        let dates = self.db.rows_text(&format!("SELECT DateTimeTrans FROM etrans WHERE CarrierNum={0} OR CarrierNum2={0}", c.carrier_num))?;
        if !dates.is_empty() {
            let d: Vec<String> = dates
                .iter()
                .map(|r| chrono::NaiveDateTime::parse_from_str(&r[0].as_str(), "%Y-%m-%d %H:%M:%S").map(|t| short_date_raw(t.date())).unwrap_or_else(|_| short_date_raw(r[0].as_date())))
                .collect();
            return fail(format!("Not allowed to delete carrier because it is in use in the etrans table.  Dates of claim sent history include {}", d.join(", ")));
        }
        self.db.execute("DELETE from carrier WHERE CarrierNum = ?", (c.carrier_num,))?;
        let stored = c.clone();
        self.carrier_edit_log(None, Some(&stored), false)?;
        self.carriers_signal()
    }

    /// Combine's checks before its picker: InsCarrierCombine and two or more chosen.
    pub fn carrier_combine_check(&mut self, nums: &[i64]) -> Result<()> {
        self.require(EnumPermType::InsCarrierCombine)?;
        if nums.len() < 2 {
            return fail("Please select multiple items first while holding down the control key.");
        }
        Ok(())
    }

    /// The carriers chosen, in the cache's order (by name).
    pub fn carriers_by_nums(&mut self, nums: &[i64]) -> Result<Vec<Carrier>> {
        let mut all: Vec<Carrier> = self.db.select::<Carrier>("ORDER BY CarrierName", ())?.into_iter().filter(|c| nums.contains(&c.carrier_num)).collect();
        all.retain(|c| nums.contains(&c.carrier_num));
        Ok(all)
    }

    /// VerifyCarrierCombineData: the mismatch warning (asked Yes/No) when the carriers differ from the one kept.
    pub fn carrier_combine_warning(&mut self, nums: &[i64], keep: i64) -> Result<Option<String>> {
        let list = self.carriers_by_nums(nums)?;
        let Some(k) = list.iter().find(|c| c.carrier_num == keep).cloned().or(self.db.select_one::<Carrier>(keep)?) else { return Ok(None) };
        let differs = |f: &dyn Fn(&Carrier) -> &str| list.iter().any(|x| f(x) != f(&k) && !f(x).trim().is_empty());
        let mut w = vec![];
        if differs(&|c| &c.carrier_name) {
            w.push("Carrier Name");
        }
        if differs(&|c| &c.address) || differs(&|c| &c.address2) || differs(&|c| &c.city) || differs(&|c| &c.state) || differs(&|c| &c.zip) {
            w.push("Carrier Address");
        }
        if differs(&|c| &c.phone) {
            w.push("Carrier Phone");
        }
        if differs(&|c| &c.elect_id) {
            w.push("Carrier ElectID");
        }
        if differs(&|c| &c.tin) {
            w.push("Carrier TIN");
        }
        if differs(&|c| &c.cd_anet_version) {
            w.push("Carrier CDAnet Version");
        }
        if list.iter().any(|x| x.is_cda != k.is_cda) {
            w.push("Carrier Is CDA");
        }
        if list.iter().any(|x| x.canadian_network_num != k.canadian_network_num) {
            w.push("Canadian Network");
        }
        if list.iter().any(|x| x.no_send_elect != k.no_send_elect) {
            w.push("Send Elect");
        }
        if list.iter().any(|x| x.is_hidden != k.is_hidden) {
            w.push("Is Hidden");
        }
        if list.iter().any(|x| x.canadian_encryption_method != k.canadian_encryption_method) {
            w.push("Canadian Encryption Method");
        }
        if list.iter().any(|x| x.canadian_supported_types != k.canadian_supported_types) {
            w.push("Canadian Supported Types");
        }
        if w.is_empty() {
            return Ok(None);
        }
        Ok(Some(format!(
            "WARNING! Mismatched data has been detected between selected carriers:\r\n\r\n{}\r\n\r\nWould you like to continue combining carriers anyway?",
            w.join("\r\n")
        )))
    }

    /// Carriers.Combine into the one kept, then the InsCarrierCombine entry.
    pub fn carrier_combine(&mut self, nums: &[i64], keep: i64) -> Result<()> {
        let list = self.carriers_by_nums(nums)?;
        let name = list.iter().find(|c| c.carrier_num == keep).map(|c| c.carrier_name.clone()).unwrap_or_default();
        let others = list.iter().filter(|c| c.carrier_num != keep).map(|c| format!("'{}'", c.carrier_name)).collect::<Vec<_>>().join(", ");
        let combine: Vec<i64> = nums.iter().copied().filter(|n| *n != keep).collect();
        if nums.len() > 1 && !combine.is_empty() {
            let list_sql = combine.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            let plans = self.db.select::<InsPlan>(&format!("WHERE CarrierNum IN({list_sql})"), ())?;
            for (sql, _) in [
                (format!("UPDATE insplan SET CarrierNum = {keep} WHERE CarrierNum IN({list_sql})"), 0),
                (format!("UPDATE insbluebook SET insbluebook.CarrierNum = {keep} WHERE insbluebook.CarrierNum IN({list_sql})"), 0),
                (format!("UPDATE etrans SET CarrierNum = {keep} WHERE CarrierNum IN({list_sql})"), 0),
                (format!("UPDATE etrans SET CarrierNum2 = {keep} WHERE CarrierNum2 IN({list_sql})"), 0),
            ] {
                self.db.execute(&sql, ())?;
            }
            for p in &plans {
                self.ins_edit_log("CarrierNum", &p.carrier_num.to_string(), &keep.to_string(), InsEditLogType::InsPlan, p.plan_num, 0, &format!("{} - {}", p.group_num, p.group_name))?;
            }
            let gone = self.carriers_by_nums(&combine)?;
            self.db.execute(&format!("DELETE FROM carrier WHERE CarrierNum IN({list_sql})"), ())?;
            for c in &gone {
                self.carrier_edit_log(None, Some(c), false)?;
            }
        }
        self.carriers_signal()?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::InsCarrierCombine, 0, &format!("The following carriers were combined into '{name}': {others}"), 0)
    }
}

/// A row of the insurance plans list (InsPlans.GetBigList).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanRow {
    pub plan_num: i64,
    /// Employer, Carrier, Phone, Address, City, ST, Zip, Group#, Group Name, noE, ElectID, Subs.
    pub cells: Vec<String>,
}

/// The plans window's search boxes.
#[derive(Clone, Debug, Default)]
pub struct PlanFilter {
    pub by_employer: bool,
    pub employer: String,
    pub carrier: String,
    pub group_name: String,
    pub group_num: String,
    pub plan_num: String,
    pub trojan_id: String,
    pub show_hidden: bool,
    /// Get All (no 200-row limit).
    pub all: bool,
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

impl Session {
    pub fn ins_plans_list(&mut self, f: &PlanFilter) -> Result<Vec<PlanRow>> {
        let mut sql = format!(
            "SELECT carrier.Address,carrier.City,CarrierName,ElectID,EmpName,GroupName,GroupNum,NoSendElect,carrier.Phone,PlanNum,insplan.IsHidden,\
             (SELECT COUNT(DISTINCT Subscriber) FROM inssub WHERE insplan.PlanNum=inssub.PlanNum) subscribers,carrier.State,TrojanID,carrier.Zip, \
             CASE WHEN (EmpName IS NULL) THEN 1 ELSE 0 END as haveName,carrier.IsCDA \
             FROM insplan LEFT JOIN employer ON employer.EmployerNum = insplan.EmployerNum LEFT JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum \
             WHERE CarrierName LIKE '%{}%' ",
            esc(&f.carrier)
        );
        for (v, col) in [(&f.employer, "EmpName"), (&f.group_name, "GroupName"), (&f.group_num, "GroupNum"), (&f.plan_num, "PlanNum"), (&f.trojan_id, "TrojanID")] {
            if !v.is_empty() {
                sql += &format!("AND {col} LIKE '%{}%' ", esc(v));
            }
        }
        if !f.show_hidden {
            sql += "AND insplan.IsHidden=0 ";
        }
        if !f.all {
            sql += "LIMIT 200";
        }
        let mut rows = self.db.rows_text(&sql)?;
        // LINQ OrderBy (stable), culture string order.
        if f.by_employer {
            rows.sort_by(|a, b| compare_codes(&a[15].as_str(), &b[15].as_str()).then(compare_codes(&a[4].as_str(), &b[4].as_str())).then(compare_codes(&a[2].as_str(), &b[2].as_str())));
        } else {
            rows.sort_by(|a, b| compare_codes(&a[2].as_str(), &b[2].as_str()));
        }
        Ok(rows
            .into_iter()
            .map(|r| PlanRow {
                plan_num: r[9].as_i64(),
                cells: vec![
                    r[4].as_str(),
                    r[2].as_str(),
                    r[8].as_str(),
                    r[0].as_str(),
                    r[1].as_str(),
                    r[12].as_str(),
                    r[14].as_str(),
                    r[6].as_str(),
                    r[5].as_str(),
                    if r[7].as_str() == "1" { "X".into() } else { String::new() },
                    r[3].as_str(),
                    r[11].as_str(),
                ],
            })
            .collect())
    }

    /// Hide Unused: the count first (refused at zero, else asked Yes/No).
    pub fn ins_plans_unused_count(&mut self) -> Result<i64> {
        Ok(self.db.rows("SELECT COUNT(*) FROM insplan WHERE IsHidden=0 AND NOT EXISTS (SELECT * FROM inssub WHERE inssub.PlanNum=insplan.PlanNum)", ())?[0][0].as_i64())
    }

    /// InsPlans.UnusedHideAll after Yes, with an IsHidden insurance edit log for each.
    pub fn ins_plans_hide_unused(&mut self) -> Result<()> {
        let plans = self.db.select::<InsPlan>("WHERE IsHidden=0 AND NOT EXISTS (SELECT * FROM inssub WHERE inssub.PlanNum=insplan.PlanNum)", ())?;
        if plans.is_empty() {
            return Ok(());
        }
        let list = plans.iter().map(|p| p.plan_num.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(&format!("UPDATE insplan SET IsHidden=1 WHERE PlanNum IN ({list})"), ())?;
        for p in &plans {
            self.ins_edit_log("IsHidden", "0", "1", InsEditLogType::InsPlan, p.plan_num, 0, &format!("{} - {}", p.group_num, p.group_name))?;
        }
        Ok(())
    }
}

/// TelephoneNumbers.AutoFormat, which 24.3's phone box applies to every change of its text.
pub fn phone_auto_format(p: &str) -> String {
    let m = |pat: &str| regex::Regex::new(pat).unwrap().is_match(p);
    if m(r"^[2-9]$") {
        return format!("({p}");
    }
    if m(r"^1\d$") {
        return format!("1({}", &p[1..]);
    }
    if m(r"^\(\d\d\d\d$") {
        return format!("{}){}", &p[..4], &p[4..]);
    }
    if m(r"^1\(\d\d\d\d$") {
        return format!("{}){}", &p[..5], &p[5..]);
    }
    if m(r"^\(\d\d\d\)\d\d\d\d$") {
        return format!("{}-{}", &p[..8], &p[8..]);
    }
    if m(r"^1\(\d\d\d\)\d\d\d\d$") {
        return format!("{}-{}", &p[..9], &p[9..]);
    }
    if m(r"^1\d{10}$") {
        return format!("{}({}){}-{}", &p[..1], &p[1..4], &p[4..7], &p[7..]);
    }
    if m(r"^\d{10}$") {
        return format!("({}){}-{}", &p[..3], &p[3..6], &p[6..]);
    }
    crate::setup_provs::phone_reformat(p)
}

/// The carrier window's text boxes as 24.3 changes them while typing: a first letter is capitalized in the name,
/// address, address 2, city and state boxes, and the state's second letter too (US).
pub fn carrier_typed(field: &str, text: &str) -> String {
    let n = text.chars().count();
    let cap = match field {
        "name" | "address" | "address2" | "city" => n == 1,
        "state" => n == 1 || n == 2,
        _ => false,
    };
    if cap {
        text.to_uppercase()
    } else {
        text.to_string()
    }
}
