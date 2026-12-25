//! 24.3's Rx Manage window (FormRxManage, from the Chart's Rx button menu): the patient's prescriptions newest first,
//! printing the selected ones (one on the Rx sheet, several on the RxMulti sheet) with the send status and log
//! entries 24.3 writes; and the RxNorm list (FormRxNorms) for picking an RxNorm code.
use crate::format::short_date_raw;
use crate::security_log;
use crate::{fail, Result, Session};
use cd_model::*;

pub struct RxManage {
    pub pat_num: i64,
    /// Newest first (RxDate, then RxNum, both descending).
    pub rxs: Vec<RxPat>,
    /// Date, Drug, Sig, Disp, Refills, Provider, Notes, Missing Info.
    pub rows: Vec<Vec<String>>,
}

/// What Print Selected prints.
pub enum RxPrint {
    One(RxPat),
    Many(Vec<RxPat>),
}

impl Session {
    pub fn rx_manage_open(&mut self, pat_num: i64) -> Result<RxManage> {
        let mut v = RxManage { pat_num, rxs: vec![], rows: vec![] };
        self.rx_manage_fill(&mut v)?;
        Ok(v)
    }

    /// FillGrid.
    pub fn rx_manage_fill(&mut self, v: &mut RxManage) -> Result<()> {
        let mut rxs = self.db.select::<RxPat>("WHERE PatNum = ?", (v.pat_num,))?;
        rxs.sort_by(|a, b| b.rx_date.cmp(&a.rx_date).then(b.rx_num.cmp(&a.rx_num)));
        let mut rows = vec![];
        for rx in &rxs {
            let abbr = self.db.rows("SELECT Abbr FROM provider WHERE ProvNum = ?", (rx.prov_num,))?.first().map(|r| r[0].as_str().to_string()).unwrap_or_default();
            let missing = self.rx_print_missing(rx)?;
            rows.push(vec![short_date_raw(rx.rx_date), rx.drug.clone(), rx.sig.clone(), rx.disp.clone(), rx.refills.clone(), abbr, rx.notes.clone(), missing]);
        }
        v.rxs = rxs;
        v.rows = rows;
        Ok(())
    }

    /// Print Selected's choice (butPrintSelect_Click): prescriptions without a provider are left out (the message
    /// listing them is returned), and at least one must remain.
    pub fn rx_manage_print_pick(&mut self, v: &RxManage, selected: &[usize]) -> Result<(RxPrint, Option<String>)> {
        let mut list = vec![];
        let mut skipped = String::new();
        for i in selected {
            let Some(rx) = v.rxs.get(*i) else { continue };
            if rx.prov_num == 0 {
                skipped += &format!("{}    {}\r\n", short_date_raw(rx.rx_date), rx.drug);
                continue;
            }
            list.push(rx.clone());
        }
        if list.is_empty() {
            return fail("At least one prescription with a provider must be selected");
        }
        let msg = (!skipped.is_empty()).then(|| format!("The following prescription(s) were not printed because they do not have a provider: \r\n{skipped}"));
        Ok((if list.len() == 1 { RxPrint::One(list.remove(0)) } else { RxPrint::Many(list) }, msg))
    }

    /// What 24.3 writes after Print Selected, whether or not the printing went through: the send status set to
    /// Printed (with its log entry) unless sent electronically, and the "Printed as" entry. For one prescription the
    /// status comes first, for several the "Printed as" entry does.
    pub fn rx_manage_printed(&mut self, what: &RxPrint) -> Result<()> {
        let user = self.user.clone();
        let status = |s: &mut Session, rx: &RxPat| -> Result<()> {
            if rx.send_status == RxSendStatus::InElectQueue || rx.send_status == RxSendStatus::SentElect {
                return Ok(());
            }
            if rx.send_status != RxSendStatus::Printed {
                let text = format!("Send Status of Rx {} changed from {} to Printed", rx.drug, rx.send_status.name());
                security_log::write_full(&mut s.db, &user, EnumPermType::RxEdit, rx.pat_num, &text, rx.rx_num, rx.date_t_stamp)?;
            }
            let mut n = rx.clone();
            n.send_status = RxSendStatus::Printed;
            s.db.update(&n, rx)?;
            Ok(())
        };
        match what {
            RxPrint::One(rx) => {
                status(self, rx)?;
                self.rx_printed_log(rx)?;
            }
            RxPrint::Many(list) => {
                for rx in list {
                    self.rx_printed_log(rx)?;
                    status(self, rx)?;
                }
            }
        }
        Ok(())
    }

    /// New Rx's log entry after the prescription was made (butNewRx_Click).
    pub fn rx_manage_created_log(&mut self, pat_num: i64) -> Result<()> {
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::RxCreate, pat_num, "Created prescription.", 0)
    }

    /// RxNorms.GetListByCodeOrDesc with the grid's InMedList and MedCount columns: (RxCui, Description, in the
    /// medication list, how many patient medications use it).
    pub fn rx_norms(&mut self, text: &str, exact: bool, ignore_numbers: bool) -> Result<Vec<(RxNorm, bool, usize)>> {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('\'', "\\'");
        let mut sql = "SELECT * FROM rxnorm WHERE MmslCode='' ".to_string();
        if exact {
            sql += &format!("AND (RxCui = '{0}' OR Description = '{0}')", esc(text));
        } else {
            let words: Vec<&str> = text.split([' ', '\t', '\r', '\n']).filter(|w| !w.is_empty()).collect();
            if !words.is_empty() {
                sql += &format!(
                    "AND (RxCui LIKE '%{}%'  OR ({}) )",
                    esc(text),
                    words.iter().map(|w| format!("Description LIKE '%{}%'", esc(w))).collect::<Vec<_>>().join(" AND ")
                );
            }
        }
        if ignore_numbers {
            sql += "AND Description NOT REGEXP '.*[0-9]+.*' ";
        }
        sql += " ORDER BY Description";
        let list = self.db.query::<RxNorm>(&sql, ())?;
        let meds: std::collections::HashSet<String> = self.db.rows("SELECT DISTINCT RxCui FROM medication WHERE RxCui != 0", ())?.iter().map(|r| r[0].as_i64().to_string()).collect();
        let mut out = vec![];
        for n in list {
            let cui: i64 = n.rx_cui.trim().parse().unwrap_or(0);
            let count = self.db.rows("SELECT COUNT(*) FROM medicationpat WHERE RxCui = ?", (cui,))?[0][0].as_i64() as usize;
            let in_list = meds.contains(&n.rx_cui);
            out.push((n, in_list, count));
        }
        Ok(out)
    }

    /// FormRxDefEdit.FillRxCui: "RxCui - description" (RxNorms.GetDescByRxCui), blank for none.
    pub fn rx_cui_text(&mut self, cui: i64) -> Result<String> {
        if cui == 0 {
            return Ok(String::new());
        }
        let desc = self.db.rows("SELECT Description FROM rxnorm WHERE MmslCode='' AND RxCui=?", (cui.to_string(),))?.first().map(|r| r[0].as_str().to_string()).unwrap_or_default();
        Ok(format!("{cui} - {desc}"))
    }

    /// The RxNorm picked for a prescription template (butRxNormSelect_Click): its RxCui (0 for None).
    pub fn rx_def_set_norm(&mut self, e: &mut crate::rx::RxDefEdit, n: &RxNorm) -> Result<()> {
        e.def.rx_cui = n.rx_cui.trim().parse().unwrap_or(0);
        e.rx_norm = self.rx_cui_text(e.def.rx_cui)?;
        Ok(())
    }

    /// RxNorms.IsRxNormTableSmall: fewer than 50 rows (24.3 then offers to download the list).
    pub fn rx_norm_table_small(&mut self) -> Result<bool> {
        Ok(self.db.rows("SELECT COUNT(*) FROM rxnorm", ())?[0][0].as_i64() < 50)
    }
}
