//! Tools > Setup Wizard (FormSetupWizard and the SetupWizard classes' statuses and descriptions).
use crate::grid::{cells, Grid};
use crate::{Result, Session};
use cd_model::*;

/// ODSetupStatus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WizStatus {
    NotStarted,
    NeedsAttention,
    Complete,
    Optional,
}

impl WizStatus {
    /// The status's description.
    pub fn text(self) -> &'static str {
        match self {
            WizStatus::NotStarted | WizStatus::NeedsAttention => "Needs Input",
            WizStatus::Complete => "OK",
            WizStatus::Optional => "Optional",
        }
    }

    /// SetupWizard.GetColor (0xRRGGBB).
    pub fn color(self) -> u32 {
        match self {
            WizStatus::NotStarted | WizStatus::NeedsAttention => 0xFFCCCC,
            WizStatus::Complete | WizStatus::Optional => 0xCCFFCC,
        }
    }
}

/// One setup item (a SetupWizClass) with its category ("Pre-Setup" or "Basic Setup").
#[derive(Clone, Debug)]
pub struct WizItem {
    pub name: &'static str,
    pub category: &'static str,
    pub status: WizStatus,
    pub descript: String,
}

/// The items of FillListSetupItems with their statuses.
#[derive(Clone, Debug, Default)]
pub struct Wizard {
    pub items: Vec<WizItem>,
}

impl Wizard {
    /// ConstructGridRows: a bold category row (OK when every item in it is OK or Optional) then its items, the last
    /// with a dark line under it. Category rows carry key -1 - index of the category; item rows the item's index.
    pub fn grid(&self) -> Grid {
        let mut g = Grid::new("", &[("Setup Item", 250.0), ("Status", 100.0), ("?", 35.0)]);
        let mut cats: Vec<&str> = vec![];
        for it in &self.items {
            if !cats.contains(&it.category) {
                cats.push(it.category);
            }
        }
        for (ci, cat) in cats.iter().enumerate() {
            let ok = self.items.iter().filter(|i| i.category == *cat).all(|i| matches!(i.status, WizStatus::Complete | WizStatus::Optional));
            let st = if ok { WizStatus::Complete } else { WizStatus::NeedsAttention };
            let mut c = cells([format!("\r\n{cat}\r\n"), format!("\r\n{}", st.text()), String::new()]);
            c[1].color = None;
            let r = g.add(c);
            r.bold = true;
            r.key = -1 - ci as i64;
            r.tag = format!("status:{:06X}", st.color());
            let idxs: Vec<usize> = self.items.iter().enumerate().filter(|(_, i)| i.category == *cat).map(|(k, _)| k).collect();
            for (n, k) in idxs.iter().enumerate() {
                let it = &self.items[*k];
                let r = g.add(cells([format!("     {}", it.name), it.status.text().to_string(), "0".to_string()]));
                r.key = *k as i64;
                r.tag = format!("status:{:06X}", it.status.color());
                r.line_below = n + 1 == idxs.len();
            }
        }
        g
    }

    /// The items of a category (double click on a category row, by its key).
    pub fn category_items(&self, key: i64) -> Vec<usize> {
        let mut cats: Vec<&str> = vec![];
        for it in &self.items {
            if !cats.contains(&it.category) {
                cats.push(it.category);
            }
        }
        let Some(cat) = cats.get((-1 - key) as usize) else { return vec![] };
        self.items.iter().enumerate().filter(|(_, i)| i.category == *cat).map(|(k, _)| k).collect()
    }
}

/// ProvSetup.IsPrimary.
fn is_primary(p: &Provider, specialty: &str) -> bool {
    if p.is_secondary {
        return false;
    }
    if ["hygienist", "assistant", "labtech", "other", "notes", "none"].contains(&specialty.to_lowercase().as_str()) {
        return false;
    }
    !p.is_not_person
}

impl Session {
    /// FormSetupWizard FillListSetupItems with each item's GetStatus.
    pub fn setup_wizard(&mut self) -> Result<Wizard> {
        let reg = self.db.pref("RegistrationKey")?.unwrap_or_default();
        let reg_status = if reg.is_empty() { WizStatus::NotStarted } else { WizStatus::Complete };
        let mut reg_desc = String::from(
            "Some items need to be set up before the program can be used effectively. \r\nThis wizard's purpose is to help you quickly set those items up so that you can get started using the program.",
        );
        if reg_status != WizStatus::Complete {
            reg_desc += "\r\n\r\nIt looks like you have yet to enter your Registration Key. ";
        }
        reg_desc += "\r\nEntering your Registration Key is a necessary first step in order for the program to function.";
        let mut items = vec![
            WizItem { name: "Registration Key", category: "Pre-Setup", status: reg_status, descript: reg_desc },
            WizItem {
                name: "Basic Features",
                category: "Basic Setup",
                status: WizStatus::Optional,
                descript: "Turn features that your office uses on/off. Settings will affect all computers using the same database.".into(),
            },
        ];
        // Providers.
        let provs = self.db.select::<Provider>("WHERE IsHidden = 0", ())?;
        let specs = self.db.select::<Def>("WHERE Category = ?", (DefCat::ProviderSpecialties.0,))?;
        let prov_status = if provs.is_empty() {
            WizStatus::NotStarted
        } else if provs.iter().any(|p| {
            let spec = specs.iter().find(|d| d.def_num == p.specialty).map_or("", |d| d.item_name.as_str());
            let dentist = is_primary(p, spec);
            let hyg = p.is_secondary;
            ((dentist || hyg) && (p.abbr.is_empty() || p.l_name.is_empty() || p.f_name.is_empty())) || (dentist && (p.suffix.is_empty() || p.ssn.is_empty() || p.national_prov_id.is_empty()))
        }) {
            WizStatus::NeedsAttention
        } else {
            WizStatus::Complete
        };
        items.push(WizItem {
            name: "Providers",
            category: "Basic Setup",
            status: prov_status,
            descript: "Providers will show up in almost every part of the program. It is important that all provider information is up-to-date so that claims, reports, procedures, fee schedules, and estimates will function correctly.".into(),
        });
        // Employees.
        let emps = self.db.select::<Employee>("WHERE IsHidden = 0", ())?;
        let emp_status = if emps.is_empty() {
            WizStatus::NotStarted
        } else if emps.iter().any(|e| e.f_name.is_empty() || e.l_name.is_empty()) {
            WizStatus::NeedsAttention
        } else {
            WizStatus::Complete
        };
        items.push(WizItem {
            name: "Employees",
            category: "Basic Setup",
            status: emp_status,
            descript: "The Employee list is used to set up User profiles in Security and to set up Schedules.\u{FFFD} This list also determines who can use the Time Clock.".into(),
        });
        // Fee schedules.
        let scheds = self.db.select::<FeeSched>("WHERE IsHidden = 0", ())?;
        let mut fee_status = if scheds.is_empty() { WizStatus::NotStarted } else { WizStatus::Complete };
        for f in &scheds {
            let n = self.db.rows("SELECT COUNT(*) FROM fee WHERE FeeSched = ?", (f.fee_sched_num,))?;
            if n.first().map_or(0, |r| r[0].as_i64()) <= 0 {
                fee_status = WizStatus::NeedsAttention;
                break;
            }
        }
        items.push(WizItem { name: "Fee Schedules", category: "Basic Setup", status: fee_status, descript: "Fee Schedules determine the fees billed for each procedure.".into() });
        // Clinics, when clinics are on.
        if crate::clinics::enabled(&mut self.db)? {
            let clinics = self.db.select::<Clinic>("WHERE IsHidden = 0", ())?;
            let st = if clinics.is_empty() {
                WizStatus::NotStarted
            } else if clinics.iter().any(|c| c.abbr.is_empty() || c.description.is_empty() || c.phone.is_empty() || c.address.is_empty()) {
                WizStatus::NeedsAttention
            } else {
                WizStatus::Complete
            };
            items.push(WizItem {
                name: "Clinics",
                category: "Basic Setup",
                status: st,
                descript: "You have indicated that you will be using the Clinics feature. Clinics can be used when you have multiple locations. Once clinics are set up, you can assign clinics throughout the program. If you follow basic guidelines, default clinic assignments for patient information should be accurate, thus reducing data entry.".into(),
            });
        }
        // Operatories.
        let ops = self.db.select::<Operatory>("WHERE IsHidden = 0", ())?;
        let op_status = if ops.is_empty() {
            WizStatus::NotStarted
        } else if ops.iter().any(|o| o.op_name.is_empty() || o.abbrev.is_empty()) {
            WizStatus::NeedsAttention
        } else {
            WizStatus::Complete
        };
        items.push(WizItem {
            name: "Operatories",
            category: "Basic Setup",
            status: op_status,
            descript: "Operatories define locations in which appointments take place, and are used to organize appointment columns. Normally, every chair in your office will have an unique operatory. ".into(),
        });
        items.push(WizItem {
            name: "Practice Info",
            category: "Basic Setup",
            status: WizStatus::Complete,
            descript: "Practice information includes general contact information, billing and pay-to addresses, and default providers. This information will appear on most reports, claims, statements, and letters.".into(),
        });
        items.push(WizItem {
            name: "Printer/Scanner",
            category: "Basic Setup",
            status: WizStatus::Optional,
            descript: "Set up print and scan options for the current workstation. You can leave all settings to the default, or you can control where specific items are are printed.".into(),
        });
        items.push(WizItem {
            name: "Definitions",
            category: "Basic Setup",
            status: WizStatus::Optional,
            descript: "Definitions are an easy way to customize your software experience. Setup the colors, categories, and other customizable areas within the program from this window.\r\n We've selected some of the definitions you may be interested in customizing for this Setup Wizard. You may view the entire list of definitions by going to Setup -> Definitions from the main tool bar.".into(),
        });
        Ok(Wizard { items })
    }

    /// RemoveUnauthorizedWizClasses: the names the user may not set up, with the message 24.3 shows (None when all
    /// are allowed).
    pub fn setup_wizard_unauthorized(&mut self, names: &[&str]) -> (Vec<&'static str>, Option<String>) {
        let mut removed = vec![];
        let mut msg = String::from("Not authorized for\r\n");
        let checks: [(&'static str, EnumPermType, &str); 4] = [
            ("Basic Features", EnumPermType::ShowFeatures, "Show Features"),
            ("Providers", EnumPermType::ProviderEdit, "Provider Edit"),
            ("Clinics", EnumPermType::ClinicEdit, "Clinic Edit"),
            ("Printer/Scanner", EnumPermType::PrinterSetup, "Printer Setup"),
        ];
        for (name, perm, desc) in checks {
            if names.contains(&name) && self.require(perm).is_err() {
                removed.push(name);
                msg += &format!("\r\n{desc}");
            }
        }
        let m = (!removed.is_empty()).then_some(msg);
        (removed, m)
    }
}
