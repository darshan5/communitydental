//! Lists > Employees (FormEmployeeSelect / FormEmployeeEdit), Setup > Practice (FormPractice) and Lists > Providers.
mod providers;
pub use providers::*;
use crate::{fail, security_log, Result, Session};
use cd_model::*;

/// The Employees list.
#[derive(Clone, Debug, Default)]
pub struct EmployeeList {
    pub all: Vec<Employee>,
    pub search: String,
    pub show_hidden: bool,
    pub show_furloughed: bool,
    pub show_non_furloughed: bool,
    pub show_home: bool,
    pub show_office: bool,
    pub changed: bool,
}

impl EmployeeList {
    /// FillGrid's filter.
    pub fn showing(&self) -> Vec<&Employee> {
        let t = self.search.to_lowercase();
        self.all
            .iter()
            .filter(|e| {
                if !self.search.is_empty()
                    && !e.l_name.to_lowercase().contains(&t)
                    && !e.f_name.to_lowercase().contains(&t)
                    && !e.email_work.to_lowercase().contains(&t)
                    && !e.email_personal.to_lowercase().contains(&t)
                    && !e.wireless_phone.replace(['-', '(', ')'], "").contains(&self.search)
                {
                    return false;
                }
                (self.show_hidden || !e.is_hidden)
                    && (self.show_furloughed || !e.is_furloughed)
                    && (self.show_non_furloughed || e.is_furloughed)
                    && (self.show_home || !e.is_working_home)
                    && (self.show_office || e.is_working_home)
            })
            .collect()
    }

    /// FName, LName, MI, Hid, Reports To, Wireless, Email Work, Email Personal, Furlo.
    pub fn rows(&self) -> Vec<(i64, Vec<String>)> {
        let x = |b: bool| if b { "X".to_string() } else { String::new() };
        self.showing()
            .into_iter()
            .map(|e| {
                let to = self.all.iter().find(|o| o.employee_num == e.reports_to).map(|o| o.f_name.clone()).unwrap_or_default();
                (
                    e.employee_num,
                    vec![e.f_name.clone(), e.l_name.clone(), e.middle_i.clone(), x(e.is_hidden), to, e.wireless_phone.clone(), e.email_work.clone(), e.email_personal.clone(), x(e.is_furloughed)],
                )
            })
            .collect()
    }
}

/// The Employee window.
#[derive(Clone, Debug, Default)]
pub struct EmployeeEdit {
    pub emp: Employee,
    pub is_new: bool,
    pub phone_ext: String,
    /// Reports To choices (visible employees), "None" being 0.
    pub reports_to_choices: Vec<(i64, String)>,
}

pub(crate) fn signal(s: &mut Session, t: InvalidType) -> Result<()> {
    let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
    s.db.insert(&mut sig)?;
    Ok(())
}

impl Session {
    fn employees_cache(&mut self) -> Result<Vec<Employee>> {
        Ok(self.db.select::<Employee>("ORDER BY IsHidden,FName,LName", ())?)
    }

    /// Lists > Employees: Setup permission.
    pub fn employees_open(&mut self) -> Result<EmployeeList> {
        self.require(EnumPermType::Setup)?;
        Ok(EmployeeList { all: self.employees_cache()?, show_non_furloughed: true, show_office: true, show_furloughed: true, show_home: true, ..Default::default() })
    }

    pub fn employees_refresh(&mut self, v: &mut EmployeeList) -> Result<()> {
        v.all = self.employees_cache()?;
        Ok(())
    }

    /// Closing: the Employees signal when something changed, and 24.3's "Employees" Setup entry.
    pub fn employees_close(&mut self, v: &EmployeeList) -> Result<()> {
        if v.changed {
            signal(self, InvalidType::Employees)?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Employees", 0)
    }

    /// Add (None) or double-click.
    pub fn employee_edit_open(&mut self, v: &EmployeeList, num: Option<i64>) -> Result<EmployeeEdit> {
        let emp = match num {
            Some(n) => v.all.iter().find(|e| e.employee_num == n).cloned().ok_or_else(|| crate::Error("The employee was not found.".into()))?,
            None => Employee::default(),
        };
        let reports_to_choices = v.all.iter().filter(|e| !e.is_hidden).map(|e| (e.employee_num, format!("{} {}", e.f_name, e.l_name))).collect();
        Ok(EmployeeEdit { phone_ext: emp.phone_ext.to_string(), emp, is_new: num.is_none(), reports_to_choices })
    }

    /// Save.
    pub fn employee_save(&mut self, v: &mut EmployeeList, e: &mut EmployeeEdit) -> Result<()> {
        let old = e.emp.clone();
        let mut n = e.emp.clone();
        n.l_name = n.l_name.trim().to_string();
        n.f_name = n.f_name.trim().to_string();
        n.phone_ext = e.phone_ext.trim().parse().unwrap_or(0);
        if n.l_name.is_empty() && n.f_name.is_empty() {
            return fail("Must include either first name or last name");
        }
        if e.is_new {
            self.db.insert(&mut n)?;
        } else {
            let db_old = self.db.select_one::<Employee>(old.employee_num)?.unwrap_or(old);
            self.db.update(&n, &db_old)?;
        }
        e.emp = n;
        v.changed = true;
        self.employees_refresh(v)
    }

    /// Employees.Delete: refused with clock events, time adjustments or a user; the employee's schedules, assistant
    /// links and time card rules go with it.
    pub fn employee_delete(&mut self, num: i64) -> Result<()> {
        let count = |s: &mut Session, sql: &str| -> Result<i64> { Ok(s.db.rows(sql, (num,))?[0][0].as_i64()) };
        if count(self, "SELECT COUNT(*) FROM clockevent WHERE EmployeeNum=?")? != 0 {
            return fail("Not allowed to delete employee because of attached clock events.");
        }
        if count(self, "SELECT COUNT(*) FROM timeadjust WHERE EmployeeNum=?")? != 0 {
            return fail("Not allowed to delete employee because of attached time adjustments.");
        }
        if count(self, "SELECT COUNT(*) FROM userod WHERE EmployeeNum=?")? != 0 {
            return fail("Not allowed to delete employee because of attached user.");
        }
        self.db.execute("UPDATE appointment SET Assistant=0 WHERE Assistant=?", (num,))?;
        let scheds: Vec<String> = self.db.rows("SELECT ScheduleNum FROM schedule WHERE EmployeeNum=?", (num,))?.iter().map(|r| r[0].as_i64().to_string()).collect();
        if !scheds.is_empty() {
            self.db.execute(&format!("DELETE FROM scheduleop WHERE ScheduleNum IN({})", scheds.join(",")), ())?;
        }
        self.db.execute("DELETE FROM schedule WHERE EmployeeNum=?", (num,))?;
        self.db.execute("DELETE FROM employee WHERE EmployeeNum =?", (num,))?;
        self.db.execute("DELETE FROM timecardrule WHERE EmployeeNum=?", (num,))?;
        Ok(())
    }

    /// The window's Delete (a new one just closes).
    pub fn employee_edit_delete(&mut self, v: &mut EmployeeList, e: &EmployeeEdit) -> Result<()> {
        if e.is_new {
            return Ok(());
        }
        self.employee_delete(e.emp.employee_num)?;
        v.changed = true;
        self.employees_refresh(v)
    }

    /// The list's Delete after "Schedules may be lost.  Continue?": every employee shown, those refused skipped.
    pub fn employees_delete_shown(&mut self, v: &mut EmployeeList) -> Result<()> {
        let nums: Vec<i64> = v.showing().iter().map(|e| e.employee_num).collect();
        for n in nums {
            let _ = self.employee_delete(n);
        }
        self.employees_refresh(v)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Practice

/// TelephoneNumbers.ReFormat.
pub fn phone_reformat(p: &str) -> String {
    if p.is_empty() {
        return String::new();
    }
    let re = |pat: &str| regex::Regex::new(pat).unwrap().is_match(p);
    let s = |a: usize, b: usize| p.get(a..b).unwrap_or("").to_string();
    let from = |a: usize| p.get(a..).unwrap_or("").to_string();
    if re(r"^\d{10}$") {
        return format!("({}){}-{}", s(0, 3), s(3, 6), from(6));
    }
    if re(r"^\d{11}$") {
        return format!("{}({}){}-{}", s(0, 1), s(1, 4), s(4, 7), from(7));
    }
    if re(r"^\d{3}-\d{3}-\d{4}") {
        return format!("({}){}", s(0, 3), from(4));
    }
    if re(r"^\d-\d{3}-\d{3}-\d{4}") {
        return format!("{}({}){}", s(0, 1), s(2, 5), from(6));
    }
    if re(r"^\d{3} \d{3}-\d{4}") {
        return format!("({}){}", s(0, 3), from(4));
    }
    if re(r"^\d{3} \d{3} \d{4}") {
        return format!("({}){}-{}", s(0, 3), s(4, 7), from(8));
    }
    if re(r"^\(\d{3}\) \d{3} \d{4}") || re(r"^\(\d{3}\) \d{3}-\d{4}") {
        return format!("({}){}-{}", s(1, 4), s(6, 9), from(10));
    }
    if re(r"^\d{7}") {
        return format!("{}-{}", s(0, 3), from(3));
    }
    if re(r"^\(\d{3}-\d{3}-\d{4}") {
        return format!("({}){}-{}", s(1, 4), s(5, 8), from(9));
    }
    if re(r"^\d{3}\)\d{3}-\d{4}") {
        return format!("({}){}-{}", s(0, 3), s(4, 7), from(8));
    }
    if re(r"^\d{6}-\d{4}") {
        return format!("({}){}-{}", s(0, 3), s(3, 6), from(7));
    }
    p.to_string()
}

/// TelephoneNumbers.FormatNumbersExactTen: the first ten digits (a leading 1 skipped), or "" when fewer.
pub fn phone_exact_ten(p: &str) -> String {
    let mut out = String::new();
    for c in p.chars() {
        if c.is_numeric() {
            if out.is_empty() && c == '1' {
                continue;
            }
            out.push(c);
        }
        if out.chars().count() == 10 {
            return out;
        }
    }
    String::new()
}

/// TelephoneNumbers.IsNumberValidTenDigit.
pub fn phone_valid_ten(p: &str) -> bool {
    let n = p.replace(['(', ')', ' ', '-'], "");
    n.is_empty() || n.chars().count() == 10
}

pub const PLACES_OF_SERVICE: [&str; 18] = [
    "Office", "PatientsHome", "InpatHospital", "OutpatHospital", "SkilledNursFac", "CustodialCareFacility", "OtherLocation", "MobileUnit", "School", "MilitaryTreatFac",
    "FederalHealthCenter", "PublicHealthClinic", "RuralHealthClinic", "EmergencyRoomHospital", "AmbulatorySurgicalCenter", "TelehealthOutsideHome", "TelehealthInHome",
    "OutreachSiteOrStreet",
];

/// The Practice window's boxes.
#[derive(Clone, Debug, Default)]
pub struct PracticeEdit {
    pub medical_only: bool,
    pub title: String,
    pub address: String,
    pub address2: String,
    pub city: String,
    pub st: String,
    pub zip: String,
    pub phone: String,
    pub fax: String,
    pub use_billing_on_claims: bool,
    pub bill_address: String,
    pub bill_address2: String,
    pub bill_city: String,
    pub bill_st: String,
    pub bill_zip: String,
    pub bill_phone: String,
    pub pay_address: String,
    pub pay_address2: String,
    pub pay_city: String,
    pub pay_st: String,
    pub pay_zip: String,
    pub pay_phone: String,
    pub bank_number: String,
    /// Default provider (visible providers, "Abbr - LName, FName").
    pub provs: Vec<(i64, String)>,
    pub default_prov: Option<i64>,
    pub bill_types: Vec<Def>,
    pub bill_type: Option<usize>,
    pub place_service: usize,
    pub show_place_service: bool,
    /// 0 default, -1 treating, else a provider.
    pub ins_billing: i64,
    pub ins_billing_prov: Option<i64>,
}

impl Session {
    fn p(&mut self, n: &str) -> Result<String> {
        Ok(self.db.pref(n)?.unwrap_or_default())
    }

    /// Setup > Practice: Setup permission, then the boxes as 24.3 fills them.
    pub fn practice_open(&mut self) -> Result<PracticeEdit> {
        self.require(EnumPermType::Setup)?;
        let provs: Vec<Provider> = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
        let num = |x: String| x.trim().parse::<i64>().unwrap_or(0);
        let default_prov = num(self.p("PracticeDefaultProv")?);
        let bill_types = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?;
        let dbt = num(self.p("PracticeDefaultBillType")?);
        let ins = num(self.p("InsBillingProv")?);
        let pr = |s: &mut Session, n: &str| -> Result<String> { Ok(phone_reformat(&s.p(n)?)) };
        Ok(PracticeEdit {
            medical_only: self.p("PracticeIsMedicalOnly")? == "1",
            title: self.p("PracticeTitle")?,
            address: self.p("PracticeAddress")?,
            address2: self.p("PracticeAddress2")?,
            city: self.p("PracticeCity")?,
            st: self.p("PracticeST")?,
            zip: self.p("PracticeZip")?,
            phone: pr(self, "PracticePhone")?,
            fax: pr(self, "PracticeFax")?,
            use_billing_on_claims: self.p("UseBillingAddressOnClaims")? == "1",
            bill_address: self.p("PracticeBillingAddress")?,
            bill_address2: self.p("PracticeBillingAddress2")?,
            bill_city: self.p("PracticeBillingCity")?,
            bill_st: self.p("PracticeBillingST")?,
            bill_zip: self.p("PracticeBillingZip")?,
            bill_phone: pr(self, "PracticeBillingPhone")?,
            pay_address: self.p("PracticePayToAddress")?,
            pay_address2: self.p("PracticePayToAddress2")?,
            pay_city: self.p("PracticePayToCity")?,
            pay_st: self.p("PracticePayToST")?,
            pay_zip: self.p("PracticePayToZip")?,
            pay_phone: pr(self, "PracticePayToPhone")?,
            bank_number: self.p("PracticeBankNumber")?,
            default_prov: provs.iter().any(|p| p.prov_num == default_prov).then_some(default_prov),
            provs: provs.iter().map(|p| (p.prov_num, format!("{} - {}, {}", p.abbr, p.l_name, p.f_name))).collect(),
            bill_type: bill_types.iter().position(|d| d.def_num == dbt),
            bill_types,
            place_service: num(self.p("DefaultProcedurePlaceService")?) as usize,
            show_place_service: self.p("EasyHidePublicHealth")? != "1",
            ins_billing: if ins > 0 { 1 } else { ins },
            ins_billing_prov: (ins > 0 && provs.iter().any(|p| p.prov_num == ins)).then_some(ins),
        })
    }

    /// Save: 24.3's checks, then each preference written when it changed, and the Prefs signal; the Setup entry
    /// "Practice Info" is written when the window closes either way (`practice_close`).
    pub fn practice_save(&mut self, e: &mut PracticeEdit) -> Result<()> {
        let phone = phone_exact_ten(&e.phone);
        let bill_phone = phone_exact_ten(&e.bill_phone);
        let pay_phone = phone_exact_ten(&e.pay_phone);
        if !phone_valid_ten(&phone) {
            return fail("Invalid Phone number. Must contain exactly ten digits.");
        }
        if !phone_valid_ten(&bill_phone) {
            return fail("Invalid Billing section Phone number. Must contain exactly ten digits.");
        }
        if !phone_valid_ten(&pay_phone) {
            return fail("Invalid Pay To section Phone number. Must contain exactly ten digits.");
        }
        let fax = phone_exact_ten(&e.fax);
        if !phone_valid_ten(&fax) {
            return fail("Invalid Fax. Must contain exactly ten digits.");
        }
        if e.ins_billing == 1 && e.ins_billing_prov.is_none() {
            return fail("You must select a provider.");
        }
        if e.provs.is_empty() {
            return fail("Database must have at least one provider entered, first.");
        }
        if e.default_prov.is_none() {
            e.default_prov = Some(e.provs[0].0);
        }
        let dp = e.default_prov.unwrap();
        if self.db.select_one::<Provider>(dp)?.map_or(0, |p| p.fee_sched) == 0 {
            return fail("The selected provider must have a fee schedule set before they can be the default provider.");
        }
        let b = |x: bool| if x { "1" } else { "0" }.to_string();
        let mut list: Vec<(&str, String)> = vec![
            ("PracticeIsMedicalOnly", b(e.medical_only)),
            ("PracticeTitle", e.title.clone()),
            ("PracticeAddress", e.address.clone()),
            ("PracticeAddress2", e.address2.clone()),
            ("PracticeCity", e.city.clone()),
            ("PracticeST", e.st.clone()),
            ("PracticeZip", e.zip.clone()),
            ("PracticePhone", phone),
            ("PracticeFax", fax),
            ("UseBillingAddressOnClaims", b(e.use_billing_on_claims)),
            ("PracticeBillingAddress", e.bill_address.clone()),
            ("PracticeBillingAddress2", e.bill_address2.clone()),
            ("PracticeBillingCity", e.bill_city.clone()),
            ("PracticeBillingST", e.bill_st.clone()),
            ("PracticeBillingZip", e.bill_zip.clone()),
            ("PracticeBillingPhone", bill_phone),
            ("PracticePayToAddress", e.pay_address.clone()),
            ("PracticePayToAddress2", e.pay_address2.clone()),
            ("PracticePayToCity", e.pay_city.clone()),
            ("PracticePayToST", e.pay_st.clone()),
            ("PracticePayToZip", e.pay_zip.clone()),
            ("PracticePayToPhone", pay_phone),
            ("PracticeBankNumber", e.bank_number.clone()),
            ("PracticeDefaultProv", dp.to_string()),
        ];
        if let Some(i) = e.bill_type {
            list.push(("PracticeDefaultBillType", e.bill_types[i].def_num.to_string()));
        }
        list.push(("DefaultProcedurePlaceService", e.place_service.to_string()));
        list.push(("InsBillingProv", match e.ins_billing { 0 => "0".to_string(), -1 => "-1".to_string(), _ => e.ins_billing_prov.unwrap_or(0).to_string() }));
        let mut changed = false;
        for (name, value) in list {
            let cur = self.db.pref(name)?;
            if cur.as_deref() != Some(value.as_str()) {
                self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = ?", (value, name.to_string()))?;
                changed = true;
            }
        }
        if changed {
            signal(self, InvalidType::Prefs)?;
        }
        Ok(())
    }

    /// The window closing (OK or Cancel): 24.3's "Practice Info" Setup entry.
    pub fn practice_close(&mut self) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Practice Info", 0)
    }
}
