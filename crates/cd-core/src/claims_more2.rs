//! Claims leftovers: EOB scans on an insurance check (ImageStore's EOB attach routines used by the images window
//! opened from the batch window), the claim window's insurance payments grid (ClaimPayments.GetForClaim), and the
//! batch window's double-click on an outstanding claim.

use crate::images::Storage;
use crate::{fail, Result, Session};
use cd_model::*;

/// A row of the claim window's insurance payments grid (gridPay): Date, Type, Amount, Check Num, Bank/Branch, Note.
#[derive(Clone, Debug, PartialEq)]
pub struct ClaimCheckRow {
    pub claim_payment_num: i64,
    pub cells: Vec<String>,
}

/// Where the EOB files are: "" for the database, else the A to Z folder's EOBs folder (created when missing).
fn eob_folder(storage: &Storage) -> Result<String> {
    match storage {
        Storage::InDatabase => Ok(String::new()),
        Storage::LocalAtoZ(path) => {
            let atoz = path.clone().unwrap_or_default();
            let folder = std::path::Path::new(&atoz).join("EOBs");
            if !folder.is_dir() && std::fs::create_dir_all(&folder).is_err() {
                return fail(format!("Could not create folder {}", folder.display()));
            }
            Ok(folder.to_string_lossy().into_owned())
        }
    }
}

impl Session {
    /// EobAttaches.Refresh: the check's EOB scans, oldest first.
    pub fn eob_list(&mut self, claim_payment_num: i64) -> Result<Vec<EobAttach>> {
        Ok(self.db.select::<EobAttach>("WHERE ClaimPaymentNum = ? ORDER BY DateTCreated", (claim_payment_num,))?)
    }

    /// EobAttaches.Exists: the batch window's "EOB Scanned" Yes/No and its View EOB / Scan EOB button.
    pub fn eob_exists(&mut self, claim_payment_num: i64) -> Result<bool> {
        Ok(!self.eob_list(claim_payment_num)?.is_empty())
    }

    /// ImageStore.ImportEobAttach(path): the row inserted with the file's extension as its name (".jpg" when it has
    /// none) and the file's last write time, renamed to now's stamp and its key (EobAttaches.Insert), then the file
    /// copied to the EOBs folder or its bytes kept in the row. A failed copy deletes the row.
    pub fn eob_import(&mut self, claim_payment_num: i64, path: &str) -> Result<EobAttach> {
        let storage = self.image_storage()?;
        let folder = eob_folder(&storage)?;
        let p = std::path::Path::new(path);
        let ext = match p.extension().and_then(|e| e.to_str()) {
            Some(e) if !e.is_empty() => format!(".{e}"),
            _ => ".jpg".to_string(),
        };
        let modified = std::fs::metadata(p)
            .and_then(|m| m.modified())
            .map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local())
            .unwrap_or_else(|_| chrono::Local::now().naive_local());
        let mut eob = EobAttach { claim_payment_num, date_t_created: modified.with_nanosecond_zero(), file_name: ext.clone(), ..Default::default() };
        self.db.insert(&mut eob)?;
        let old = eob.clone();
        eob.file_name = format!("{}{}{}", chrono::Local::now().format("%Y%m%d_%H%M%S_"), eob.eob_attach_num, ext);
        self.db.update(&eob, &old)?;
        let copied = (|| -> std::result::Result<(), String> {
            if folder.is_empty() {
                let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
                let old = eob.clone();
                eob.raw_base64 = base64_encode(&bytes);
                self.db.update(&eob, &old).map_err(|e| e.to_string())?;
            } else {
                std::fs::copy(p, std::path::Path::new(&folder).join(&eob.file_name)).map_err(|e| e.to_string())?;
            }
            Ok(())
        })();
        if let Err(e) = copied {
            self.db.execute("DELETE FROM eobattach WHERE EobAttachNum = ?", (eob.eob_attach_num,))?;
            return fail(format!("Unable to copy file, May be in use: {e}: {path}"));
        }
        Ok(eob)
    }

    /// ImageStore.DeleteEobAttach: the file (A to Z) then the row; no log entry, as in 24.3.
    pub fn eob_delete(&mut self, eob: &EobAttach) -> Result<()> {
        let storage = self.image_storage()?;
        if let Storage::LocalAtoZ(_) = storage {
            let folder = eob_folder(&storage)?;
            let path = std::path::Path::new(&folder).join(&eob.file_name);
            if path.is_file() {
                let _ = std::fs::remove_file(path);
            }
        }
        self.db.execute("DELETE FROM eobattach WHERE EobAttachNum = ?", (eob.eob_attach_num,))?;
        Ok(())
    }

    /// The EOB's bytes, for showing it: from the row (database storage) or the EOBs folder.
    pub fn eob_bytes(&mut self, eob: &EobAttach) -> Result<Vec<u8>> {
        let storage = self.image_storage()?;
        if storage == Storage::InDatabase {
            return base64_decode(&eob.raw_base64).ok_or_else(|| crate::Error("The EOB could not be read.".into()));
        }
        let folder = eob_folder(&storage)?;
        std::fs::read(std::path::Path::new(&folder).join(&eob.file_name)).map_err(|e| crate::Error(format!("The EOB could not be read: {e}")))
    }

    /// ClaimPayments.GetForClaim: the checks a claim's lines are attached to, with the claim's paid total on each.
    pub fn claim_checks(&mut self, claim_num: i64) -> Result<Vec<ClaimCheckRow>> {
        let rows = self.db.rows_text(&format!(
            "SELECT BankBranch,claimpayment.ClaimPaymentNum,CheckNum,CheckDate,SUM(claimproc.InsPayAmt) amount,Note,PayType \
             FROM claimpayment,claimproc WHERE claimpayment.ClaimPaymentNum = claimproc.ClaimPaymentNum AND claimproc.ClaimNum = '{claim_num}' \
             GROUP BY claimpayment.ClaimPaymentNum, BankBranch, CheckDate, CheckNum, Note, PayType"
        ))?;
        let mut out = vec![];
        for r in rows {
            let pay_type = r[6].as_i64();
            let type_name = if pay_type == 0 {
                String::new()
            } else {
                self.db.rows("SELECT ItemName FROM definition WHERE DefNum = ? AND Category = 32", (pay_type,))?.first().map(|x| x[0].as_str()).unwrap_or_default()
            };
            out.push(ClaimCheckRow {
                claim_payment_num: r[1].as_i64(),
                cells: vec![crate::format::short_date_raw(chrono::NaiveDate::parse_from_str(r[3].as_str().get(..10).unwrap_or(""), "%Y-%m-%d").unwrap_or(cd_model::table::MIN_DATE)), type_name, format!("{:.2}", r[4].as_f64()), r[2].as_str(), r[0].as_str(), r[5].as_str()],
            });
        }
        Ok(out)
    }

    /// butDepositEdit_Click after the deposit window's OK: the deposit read again; a deleted one leaves the check
    /// without a deposit and hides the box (_isAutoDepositDeleted); otherwise its values fill the boxes.
    pub fn check_deposit_reload(&mut self, c: &mut crate::claims::CheckView, f: &mut crate::claims::CheckFields) -> Result<()> {
        c.deposit_old = if c.payment.deposit_num == 0 { None } else { self.db.select_one::<Deposit>(c.payment.deposit_num)? };
        match &c.deposit_old {
            None => {
                c.payment.deposit_num = 0;
                c.deposit_deleted = true;
            }
            Some(d) => {
                f.deposit_date = crate::format::short_date_raw(d.date_deposit);
                f.deposit_amount = crate::report_daily::dotnet_double(d.amount);
                f.deposit_batch = d.batch.clone();
                f.deposit_account = d.deposit_account_num;
            }
        }
        Ok(())
    }

    /// Send Claims' Labels (LabelSingle.PrintCarriers): one carrier label per claim chosen, on the first custom
    /// Label Carrier sheet or the internal one, each filled with its carrier (SheetFiller.FillFieldsForLabelCarrier).
    pub fn carrier_label_sheets(&mut self, claim_nums: &[i64]) -> Result<Vec<crate::sheets_fill::Filled>> {
        if claim_nums.is_empty() {
            return fail("Please select a claim first.");
        }
        let custom = self.db.select::<SheetDef>("WHERE SheetType = ? ORDER BY Description, SheetDefNum", (SheetTypeEnum::LabelCarrier.0,))?;
        let def = match custom.first() {
            Some(d) => self.sheet_load(d.sheet_def_num)?,
            None => {
                let hq = self.sheets_hq()?;
                crate::setup_sheets::internal_sheet("LabelCarrier", hq)
            }
        };
        let Some(def) = def else { return fail("The carrier label sheet is missing.") };
        let mut out = vec![];
        for n in claim_nums {
            let carrier: Carrier = match self.db.rows("SELECT insplan.CarrierNum FROM claim JOIN insplan ON insplan.PlanNum = claim.PlanNum WHERE claim.ClaimNum = ?", (*n,))?.first() {
                Some(r) => self.db.select_one::<Carrier>(r[0].as_i64())?.unwrap_or_default(),
                None => Carrier::default(),
            };
            out.push(carrier_label_filled(&def, &carrier));
        }
        Ok(out)
    }

    /// gridOut_CellDoubleClick after the claim window's OK: the claim's received lines attached to the check at the
    /// row after the attached ones (ClaimProcs.AttachToPayment with the count plus one). Err with 24.3's message when
    /// none were.
    pub fn batch_attach_after_edit(&mut self, cp: &ClaimPayment, claim_num: i64, attached_count: usize) -> Result<()> {
        if self.batch_attach(cp, &[claim_num], attached_count + 1)? {
            return fail("There are no valid received payments for this claim.");
        }
        Ok(())
    }
}

trait NoNanos {
    fn with_nanosecond_zero(self) -> Self;
}
impl NoNanos for chrono::NaiveDateTime {
    fn with_nanosecond_zero(self) -> Self {
        chrono::Timelike::with_nanosecond(&self, 0).unwrap_or(self)
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(s.trim()).ok()
}

/// SheetFiller.FillFieldsForLabelCarrier on a new sheet of the carrier label definition.
pub(crate) fn carrier_label_filled(def: &crate::setup_sheets::Sheet, carrier: &Carrier) -> crate::sheets_fill::Filled {
    let mut fields: Vec<SheetField> = def.fields.iter().filter(|f| f.language.trim().is_empty()).map(crate::sheets_fill::field_from_def).collect();
    for f in fields.iter_mut() {
        match f.field_name.as_str() {
            "CarrierName" => f.field_value = carrier.carrier_name.clone(),
            "address" => {
                f.field_value = carrier.address.clone();
                if !carrier.address2.is_empty() {
                    f.field_value += &format!("\r\n{}", carrier.address2);
                }
            }
            "cityStateZip" => f.field_value = format!("{}, {} {}", carrier.city, carrier.state, carrier.zip),
            _ => {}
        }
    }
    let d = &def.def;
    let now = chrono::Local::now().naive_local();
    let sheet = Sheet {
        date_time_sheet: now.with_nanosecond_zero(),
        font_name: d.font_name.clone(),
        font_size: d.font_size,
        height: d.height,
        sheet_type: d.sheet_type,
        width: d.width,
        is_landscape: d.is_landscape,
        description: d.description.clone(),
        ..Default::default()
    };
    crate::sheets_fill::Filled { sheet, fields, params: vec![("CarrierNum".into(), carrier.carrier_num.to_string())], is_new: true, ..Default::default() }
}
