//! Setup > Letters (FormLetters / FormLetterEdit) and Setup > Program Links (FormProgramLinks / FormProgramLinkEdit).
use super::{setup_log, signal};
use crate::{fail, security_log, Result, Session};
use cd_model::{EnumPermType, EnumToolBar, InvalidType, Letter, Program, ProgramProperty, ToolButItem};

// ---------- Letters ----------

impl Session {
    /// The letters, by description (24.3's cache order). Setup > Letters checks no permission and logs nothing.
    pub fn letters(&mut self) -> Result<Vec<Letter>> {
        Ok(self.db.select::<Letter>("ORDER BY Description", ())?)
    }

    /// FormLetterEdit's Save.
    pub fn letter_save(&mut self, l: &mut Letter, description: &str, body: &str) -> Result<()> {
        let old = l.clone();
        l.description = description.into();
        l.body_text = body.into();
        if l.letter_num == 0 {
            self.db.insert(l)?;
        } else {
            self.db.update(l, &old)?;
        }
        Ok(())
    }

    /// Delete (after "Delete letter permanently for all patients?").
    pub fn letter_delete(&mut self, l: &Letter) -> Result<()> {
        self.db.execute("DELETE FROM letter WHERE LetterNum = ?", (l.letter_num,))?;
        Ok(())
    }

    /// The preview 24.3 builds when a letter is clicked in Setup (no patient: the patient lines are blank).
    pub fn letter_preview(&mut self, l: &Letter, today: chrono::NaiveDate) -> Result<String> {
        let p = |s: &mut Session, n: &str| -> Result<String> { Ok(s.db.pref(n)?.unwrap_or_default()) };
        let title = p(self, "PracticeTitle")?;
        let mut s = format!("{title}\r\n{}\r\n", p(self, "PracticeAddress")?);
        let a2 = p(self, "PracticeAddress2")?;
        if !a2.is_empty() {
            s += &format!("{a2}\r\n");
        }
        s += &format!("{}, {}  {}\r\n", p(self, "PracticeCity")?, p(self, "PracticeST")?, p(self, "PracticeZip")?);
        s += "\r\n\r\n";
        // The blank patient's fields are null in 24.3: its "Address2 != \"\"" test passes, adding an empty line.
        s += "  \r\n\r\n\r\n,   ";
        s += "\r\n\r\n\r\n\r\n";
        s += &format!("{}\r\n", today.format("%A, %B %-d, %Y"));
        s += "\r\n";
        s += "Dear ";
        s += ",\r\n\r\n";
        s += &l.body_text;
        s += "\r\n\r\nSincerely,\r\n\r\n\r\n\r\n";
        s += &title;
        Ok(s)
    }
}

// ---------- Program Links ----------

/// The toolbars a link's button can go on, in the list's order.
pub const TOOLBARS: [&str; 9] =
    ["AccountModule", "ApptModule", "ChartModule", "ImagingModule", "FamilyModule", "TreatmentPlanModule", "ClaimsSend", "MainToolbar", "ReportsMenu"];

/// Programs that open their own setup window in 24.3 instead of the generic one.
pub const OWN_SETUP: [&str; 16] = [
    "eClinicalWorks",
    "eRx",
    "Mountainside",
    "PayConnect",
    "Podium",
    "Xcharge",
    "FHIR",
    "Transworld",
    "PaySimple",
    "AvaTax",
    "XDR",
    "TrojanExpressCollect",
    "BencoPracticeManagement",
    "CareCredit",
    "EdgeExpress",
    "QuickBooksOnline",
];

const HIDDEN_PROPS: [&str; 3] = ["Disable Advertising", "Disable Advertising HQ", "ClinicHideButton"];

#[derive(Clone, Debug, Default)]
pub struct LinksWindow {
    pub programs: Vec<Program>,
    pub changed: bool,
}

impl LinksWindow {
    /// The grid: Enabled ("X"), Description.
    pub fn rows(&self) -> Vec<[String; 2]> {
        self.programs.iter().map(|p| [if p.enabled { "X".into() } else { String::new() }, p.prog_desc.clone()]).collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct LinkEdit {
    pub is_new: bool,
    pub program: Program,
    pub prog_name: String,
    pub prog_desc: String,
    pub enabled: bool,
    pub path: String,
    pub path_override: String,
    pub path_override_old: String,
    pub command_line: String,
    pub plugin_dll: String,
    pub note: String,
    /// The button image as stored (base64 PNG), or a newly imported one.
    pub button_image: String,
    pub toolbars: Vec<bool>,
    pub toolbars_enabled: bool,
    pub button_text: String,
    pub delete_enabled: bool,
    /// The grid's properties (hidden ones left out).
    pub props: Vec<ProgramProperty>,
    /// "Disable Advertising" exists and the link is off: the hide-buttons box shows.
    pub hide_buttons_visible: bool,
    pub hide_buttons: bool,
}

impl LinkEdit {
    /// The grid: Property, Value (masked values as stars).
    pub fn prop_rows(&self) -> Vec<[String; 2]> {
        self.props
            .iter()
            .map(|p| [p.property_desc.clone(), if p.is_masked { "*".repeat(p.property_value.chars().count()) } else { p.property_value.clone() }])
            .collect()
    }

    /// checkEnabled_CheckedChanged (SetAdvertising).
    pub fn set_enabled(&mut self, on: bool, has_advertising: bool) {
        self.enabled = on;
        self.hide_buttons_visible = has_advertising && !on;
    }
}

/// POut.Bitmap of an imported PNG: the bytes as base64. (24.3 re-encodes the image with .NET's encoder, so the text
/// can differ from 24.3's for the same picture.)
pub fn image_text(png: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(png)
}

/// The property window (FormProgramProperty) for one value.
#[derive(Clone, Debug, Default)]
pub struct PropEdit {
    pub prop: ProgramProperty,
    pub prog_name: String,
    pub value: String,
    pub old_value: String,
}

fn computer_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default().to_uppercase()
}

impl Session {
    /// Setup > Program Links: needs Setup.
    pub fn links_open(&mut self) -> Result<LinksWindow> {
        self.require(EnumPermType::Setup)?;
        let mut w = LinksWindow::default();
        self.links_fill(&mut w)?;
        Ok(w)
    }

    pub fn links_fill(&mut self, w: &mut LinksWindow) -> Result<()> {
        let mut list = self.db.select::<Program>("ORDER BY ProgDesc", ())?;
        list.retain(|p| p.prog_name != "AvaTax" && !p.is_disabled_by_hq);
        w.programs = list;
        Ok(())
    }

    fn props_for(&mut self, program_num: i64) -> Result<Vec<ProgramProperty>> {
        Ok(self.db.select::<ProgramProperty>("WHERE ProgramNum = ? AND PropertyDesc != '' ORDER BY ClinicNum, ProgramPropertyNum", (program_num,))?)
    }

    fn props_shown(&mut self, p: &Program) -> Result<Vec<ProgramProperty>> {
        let mut list = self.props_for(p.program_num)?;
        // PDMP.FilterAndSortProperties.
        const LICENSE: &str = "PDMP Provider License Field";
        if p.prog_name == "PDMP" || p.prog_name == "Bamboo" {
            let mut out: Vec<ProgramProperty> = list.iter().filter(|x| x.property_desc == LICENSE).take(1).cloned().collect();
            let mut rest: Vec<ProgramProperty> = list
                .iter()
                .filter(|x| !x.property_desc.contains("Url") && x.property_desc != LICENSE && (p.prog_name == "PDMP" || !x.property_desc.contains("Client")))
                .cloned()
                .collect();
            if p.prog_name == "PDMP" {
                // LINQ OrderBy (stable) with the culture's comparison: case-insensitive first.
                rest.sort_by(|a, b| a.property_desc.to_lowercase().cmp(&b.property_desc.to_lowercase()).then_with(|| b.property_desc.cmp(&a.property_desc)));
            }
            out.extend(rest);
            list = out;
        }
        list.retain(|x| !HIDDEN_PROPS.contains(&x.property_desc.as_str()));
        Ok(list)
    }

    /// The edit window for a row (24.3's generic window), or a new link. Programs with their own setup window give
    /// a "not built" message.
    pub fn link_edit(&mut self, w: &LinksWindow, row: Option<usize>) -> Result<LinkEdit> {
        let p = match row {
            Some(i) => w.programs.get(i).cloned().unwrap_or_default(),
            None => Program::default(),
        };
        if row.is_some() && OWN_SETUP.contains(&p.prog_name.as_str()) {
            if p.prog_name == "eClinicalWorks" {
                self.require(EnumPermType::SecurityAdmin)?;
            }
            return fail(format!("The {} setup window is not built yet in this program.", p.prog_desc));
        }
        let over = self
            .db
            .select::<ProgramProperty>("WHERE ProgramNum = ? AND PropertyDesc = '' AND UPPER(ComputerName) = ?", (p.program_num, computer_name()))?
            .first()
            .map(|x| x.property_value.clone())
            .unwrap_or_default();
        let items = self.db.select::<ToolButItem>("WHERE ProgramNum = ? ORDER BY ToolButItemNum", (p.program_num,))?;
        let static_link = p.prog_name == "RapidCall";
        let mut toolbars = vec![false; TOOLBARS.len()];
        if !static_link {
            for t in &items {
                if let Some(b) = toolbars.get_mut(t.tool_bar.0 as usize) {
                    *b = true;
                }
            }
        }
        let all = self.props_for(p.program_num)?;
        let adv = all.iter().find(|x| x.property_desc == "Disable Advertising");
        let props = self.props_shown(&p)?;
        Ok(LinkEdit {
            is_new: row.is_none(),
            prog_name: p.prog_name.clone(),
            prog_desc: p.prog_desc.clone(),
            enabled: p.enabled,
            path: p.path.clone(),
            path_override: over.clone(),
            path_override_old: over,
            command_line: p.command_line.clone(),
            plugin_dll: p.plugin_dll_name.clone(),
            note: p.note.clone(),
            button_image: p.button_image.clone(),
            toolbars,
            toolbars_enabled: !static_link,
            button_text: items.first().map(|t| t.button_text.clone()).unwrap_or_default(),
            // A new link's name is null in 24.3, so its ProgName!="" test disables Delete too.
            delete_enabled: row.is_some() && p.prog_name.is_empty(),
            props,
            hide_buttons_visible: adv.is_some() && !p.enabled,
            hide_buttons: adv.is_some_and(|x| x.property_value == "1"),
            program: p,
        })
    }

    /// Whether the link has a "Disable Advertising" property.
    pub fn link_has_advertising(&mut self, e: &LinkEdit) -> Result<bool> {
        Ok(self.props_for(e.program.program_num)?.iter().any(|x| x.property_desc == "Disable Advertising"))
    }

    /// checkHideButtons_CheckedChanged: written at once.
    pub fn link_set_hide_buttons(&mut self, e: &mut LinkEdit, on: bool) -> Result<()> {
        e.hide_buttons = on;
        if let Some(p) = self.props_for(e.program.program_num)?.into_iter().find(|x| x.property_desc == "Disable Advertising") {
            let mut n = p.clone();
            n.property_value = if on { "1" } else { "0" }.into();
            self.db.update(&n, &p)?;
        }
        Ok(())
    }

    /// The checks of Save before its question. Ok(true) when the path-and-plug-in question is due.
    pub fn link_save_check(&mut self, e: &LinkEdit) -> Result<bool> {
        if e.enabled && e.program.is_disabled_by_hq {
            let err = if e.program.cust_err.trim().is_empty() { "You must be on support to use this program.".to_string() } else { e.program.cust_err.clone() };
            return fail(err);
        }
        // 24.3 also checks that an enabled plug-in's file is next to its program; this program loads no plug-ins and
        // can't see a 24.3 workstation's folder, so that check is left to 24.3.
        Ok(!e.plugin_dll.is_empty() && !e.path.is_empty())
    }

    /// Save (after the checks and question).
    pub fn link_save(&mut self, w: &mut LinksWindow, e: &mut LinkEdit) -> Result<()> {
        let old = e.program.clone();
        let p = &mut e.program;
        p.prog_name = e.prog_name.clone();
        p.prog_desc = e.prog_desc.clone();
        p.enabled = e.enabled;
        p.path = e.path.clone();
        p.command_line = e.command_line.clone();
        p.plugin_dll_name = e.plugin_dll.clone();
        p.note = e.note.clone();
        p.button_image = e.button_image.clone();
        if e.path_override_old != e.path_override {
            // InsertOrUpdateLocalOverridePath (with the program's number before an insert, as 24.3 does).
            let num = e.program.program_num;
            match self.db.select::<ProgramProperty>("WHERE ProgramNum = ? AND PropertyDesc = '' AND UPPER(ComputerName) = ?", (num, computer_name()))?.into_iter().next() {
                Some(o) => {
                    let mut n = o.clone();
                    n.property_value = e.path_override.clone();
                    self.db.update(&n, &o)?;
                }
                None => {
                    let mut n = ProgramProperty { program_num: num, property_value: e.path_override.clone(), computer_name: computer_name(), ..Default::default() };
                    self.db.insert(&mut n)?;
                }
            }
        }
        if e.is_new {
            self.db.insert(&mut e.program)?;
        } else {
            self.db.update(&e.program, &old)?;
        }
        let num = e.program.program_num;
        self.db.execute("DELETE FROM toolbutitem WHERE ProgramNum = ?", (num,))?;
        for (i, on) in e.toolbars.iter().enumerate() {
            if *on && e.toolbars_enabled {
                let mut t = ToolButItem { program_num: num, button_text: e.button_text.clone(), tool_bar: EnumToolBar(i as i64), ..Default::default() };
                self.db.insert(&mut t)?;
            }
        }
        w.changed = true;
        self.links_fill(w)
    }

    /// Delete. Fails for links with an internal name; otherwise (after "Delete this program link?") deletes.
    pub fn link_delete_check(&self, e: &LinkEdit) -> Result<()> {
        if !e.program.prog_name.is_empty() {
            return fail("Not allowed to delete a program link with an internal name.");
        }
        Ok(())
    }

    pub fn link_delete(&mut self, w: &mut LinksWindow, e: &LinkEdit) -> Result<()> {
        if !e.is_new {
            self.link_delete_rows(e.program.program_num)?;
        }
        w.changed = true;
        self.links_fill(w)
    }

    fn link_delete_rows(&mut self, num: i64) -> Result<()> {
        self.db.execute("DELETE FROM toolbutitem WHERE ProgramNum = ?", (num,))?;
        self.db.execute("DELETE FROM program WHERE ProgramNum = ?", (num,))?;
        Ok(())
    }

    /// Cancel on a new link: 24.3 deletes the program it never inserted (number 0) and its toolbar buttons.
    pub fn link_cancel(&mut self, w: &mut LinksWindow, e: &LinkEdit) -> Result<()> {
        if e.is_new {
            self.link_delete_rows(e.program.program_num)?;
            w.changed = true;
            self.links_fill(w)?;
        }
        Ok(())
    }

    /// The property window for a grid row. Passwords are stored encrypted by 24.3's closed library, so they
    /// can't be edited here; high-security properties need ManageHighSecurityProgProperties.
    pub fn link_prop_edit(&mut self, e: &LinkEdit, row: usize) -> Result<PropEdit> {
        let Some(p) = e.props.get(row).cloned() else { return fail("Please select a property first.") };
        if p.is_high_security {
            self.require(EnumPermType::ManageHighSecurityProgProperties)?;
        }
        if p.property_desc.contains("Password") {
            return fail("Passwords are stored encrypted by the other program and can't be changed here.");
        }
        let v = p.property_value.clone();
        Ok(PropEdit { prop: p, prog_name: e.program.prog_name.clone(), old_value: v.clone(), value: v })
    }

    /// FormProgramProperty's Save (not a password: the high-security box is hidden and so unchecked).
    pub fn link_prop_save(&mut self, e: &mut LinkEdit, pe: &PropEdit) -> Result<()> {
        let old = pe.prop.clone();
        let mut n = pe.prop.clone();
        n.property_value = pe.value.clone();
        let user = self.user.clone();
        let now = chrono::Local::now().naive_local();
        let now = now.with_nanosecond(0).unwrap_or(now);
        if n.is_high_security {
            security_log::write_full(
                &mut self.db,
                &user,
                EnumPermType::ManageHighSecurityProgProperties,
                0,
                &format!("Security level for {}'s {} was altered.", pe.prog_name, n.property_desc),
                n.program_num,
                now,
            )?;
        }
        n.is_high_security = false;
        self.db.update(&n, &old)?;
        e.props = self.props_shown(&e.program.clone())?;
        Ok(())
    }

    /// Closing: when anything may have changed, the Programs and ToolButsAndMounts signals; then the menu's log.
    pub fn links_close(&mut self, w: &LinksWindow) -> Result<()> {
        if w.changed {
            signal(self, InvalidType::Programs)?;
            signal(self, InvalidType::ToolButsAndMounts)?;
        }
        setup_log(self, "Program Links")
    }
}

use chrono::Timelike;
