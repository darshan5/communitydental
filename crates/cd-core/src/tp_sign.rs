//! Sign TP (the Treatment Plan module's Sign TP button and its signing window): a saved plan signed by the patient
//! and, when the plan's sheet has a practice signature box, by the practice. Signatures are 24.3's key-string kind,
//! keyed by the plan's note, date, typed names and its procedures' descriptions and patient portions.

use crate::signatures::{self, SigShown};
use crate::treat_plan_print::TpSheetPlan;
use crate::{fail, Result, Session};
use cd_model::*;

/// The signing window's state.
#[derive(Clone, Debug, Default)]
pub struct TpSign {
    pub plan: TreatPlan,
    /// The plan's procedures in ItemOrder, the signature key's lines.
    pub lines: Vec<ProcTP>,
    pub patient: SigShown,
    pub practice: SigShown,
    /// The sheet has a practice signature box (_hasSigPractice), and typed name boxes (SignatureText fields).
    pub has_practice: bool,
    pub has_typed: bool,
    pub has_typed_practice: bool,
    /// "{FieldName} sign here --->" from the boxes' field names, when named.
    pub label: String,
    pub label_practice: String,
    /// TreatPlanSign for the plan's date: without it nothing can be changed.
    pub can_sign: bool,
    /// Each box is restricted to providers (IsSigProvRestricted) and this user isn't one.
    pub patient_disabled: bool,
    pub practice_disabled: bool,
}

/// What was entered: each box None while its stored signature still shows, else its points ("" when cleared); the
/// typed names, and whether each was changed (textTypeSig_TextChanged marks its box changed).
#[derive(Clone, Debug, Default)]
pub struct TpSignFields {
    pub patient: Option<String>,
    pub practice: Option<String>,
    pub typed: String,
    pub typed_practice: String,
    pub typed_changed: bool,
    pub typed_practice_changed: bool,
}

impl TpSign {
    fn key(&self, plan: &TreatPlan) -> String {
        let lines: Vec<(String, f64)> = self.lines.iter().map(|l| (l.descript.clone(), l.pat_amt)).collect();
        signatures::tp_key(&plan.note, plan.date_tp, &plan.signature_text, &plan.signature_practice_text, &lines)
    }
}

impl Session {
    /// ToolBarMainSign_Click's checks, then FormTPsign_Load. `tp` is the plan as the module prints it (its sheet's
    /// boxes decide the practice box and typed names).
    pub fn tp_sign_open(&mut self, tp: &TpSheetPlan) -> Result<TpSign> {
        if tp.plan.tp_status != TreatPlanStatus::Saved {
            return fail("You may only sign a saved TP, not an Active or Inactive TP.");
        }
        let plan = self.db.select_one::<TreatPlan>(tp.plan.treat_plan_num)?.unwrap_or_else(|| tp.plan.clone());
        if self.db.pref("TreatPlanSaveSignedToPdf")?.as_deref() == Some("1") && !plan.signature.is_empty() && plan.doc_num != 0 {
            if self.db.select_one::<Document>(plan.doc_num)?.is_some() {
                return fail("Document already signed and saved to PDF. Unsign treatment plan from edit window to enable resigning.");
            }
        }
        let lines = self.db.select::<ProcTP>("WHERE TreatPlanNum = ? ORDER BY ItemOrder", (plan.treat_plan_num,))?;
        let f = self.tp_sheet(&TpSheetPlan { plan: plan.clone(), lines: lines.clone() })?;
        let sig_field = f.fields.iter().find(|x| x.field_type == SheetFieldType::SigBox).cloned();
        let prac_field = f.fields.iter().find(|x| x.field_type == SheetFieldType::SigBoxPractice).cloned();
        let has_typed = f.fields.iter().any(|x| x.field_name == "SignatureText");
        let has_typed_practice = f.fields.iter().any(|x| x.field_name == "SignaturePracticeText");
        let can_sign = self.require_dated(EnumPermType::TreatPlanSign, plan.date_tp, 0, -1.0).is_ok();
        let not_prov = self.user.user_num < 1 || self.user.prov_num < 1;
        let label = |x: &Option<SheetField>| x.as_ref().filter(|x| !x.field_name.is_empty()).map(|x| format!("{} sign here --->", x.field_name)).unwrap_or_default();
        let mut v = TpSign {
            label: label(&sig_field),
            label_practice: label(&prac_field),
            has_practice: prac_field.is_some(),
            has_typed,
            has_typed_practice,
            can_sign,
            patient_disabled: sig_field.as_ref().is_some_and(|x| x.is_sig_prov_restricted) && not_prov,
            practice_disabled: prac_field.as_ref().is_some_and(|x| x.is_sig_prov_restricted) && not_prov,
            plan,
            lines,
            ..Default::default()
        };
        let key = v.key(&v.plan);
        v.patient = signatures::fill_key_string(&key, &v.plan.signature);
        if v.has_practice {
            v.practice = signatures::fill_key_string(&key, &v.plan.signature_practice);
        }
        Ok(v)
    }

    /// Save (SaveSignature, TreatPlans.Update and the "Sign TP" entry). With TreatPlanSaveSignedToPdf, a newly signed
    /// plan is kept as a PDF in the patient's images (`pdf` makes it from the plan as signed) and attached to the plan.
    pub fn tp_sign_save(&mut self, v: &TpSign, f: &TpSignFields, pdf: &mut dyn FnMut(&mut Session, &TreatPlan) -> Result<Vec<u8>>) -> Result<TreatPlan> {
        if !v.can_sign {
            return fail("Not authorized for Sign Treatment Plan.");
        }
        let old = self.db.select_one::<TreatPlan>(v.plan.treat_plan_num)?.unwrap_or_else(|| v.plan.clone());
        let mut p = v.plan.clone();
        // The typed names are part of the key, so they're set first.
        p.signature_text = if v.has_typed { f.typed.clone() } else { p.signature_text.clone() };
        p.signature_practice_text = if v.has_typed_practice { f.typed_practice.clone() } else { p.signature_practice_text.clone() };
        let shown = |s: &SigShown| if s.invalid { String::new() } else { s.points.clone() };
        let now = self.db.rows("SELECT NOW()", ())?.first().map(|r| r[0].as_date_time()).unwrap_or_else(crate::tasks_edit::client_now);
        let mut sig_changed = f.patient.is_some() || (v.has_typed && f.typed_changed);
        let mut prac_changed = v.has_practice && (f.practice.is_some() || (v.has_typed_practice && f.typed_practice_changed));
        if sig_changed {
            let points = f.patient.clone().unwrap_or_else(|| shown(&v.patient));
            p.signature = signatures::sign_key_string(&v.key(&p), &points);
            p.sig_is_topaz = false;
            p.date_t_signed = now;
        }
        if prac_changed {
            let points = f.practice.clone().unwrap_or_else(|| shown(&v.practice));
            p.signature_practice = signatures::sign_key_string(&v.key(&p), &points);
            p.sig_is_topaz = false;
            p.date_t_practice_signed = now;
        }
        self.db.update(&p, &old)?;
        // butSave_Click: an unsaved PDF of a signed plan is made now.
        let to_pdf = self.db.pref("TreatPlanSaveSignedToPdf")?.as_deref() == Some("1");
        if to_pdf && p.doc_num == 0 {
            sig_changed |= !p.signature.is_empty();
            prac_changed |= !p.signature_practice.is_empty();
        }
        if to_pdf && ((sig_changed && !p.signature.is_empty()) || (prac_changed && !p.signature_practice.is_empty())) {
            let bytes = pdf(self, &p)?;
            let docs = self.tp_save_signed_document(p.pat_num, &bytes)?;
            if let Some(d) = docs.first() {
                let before = p.clone();
                p.doc_num = d.doc_num;
                self.db.update(&p, &before)?;
            }
        }
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, EnumPermType::TreatPlanEdit, p.pat_num, "Sign TP", 0)?;
        Ok(p)
    }

    /// The signed plan's saved PDF (Documents.OpenDoc), when it still exists: (file name, bytes).
    pub fn tp_signed_pdf(&mut self, plan: &TreatPlan) -> Result<Option<(String, Vec<u8>)>> {
        if plan.doc_num == 0 {
            return Ok(None);
        }
        let Some(d) = self.db.select_one::<Document>(plan.doc_num)? else { return Ok(None) };
        let Some(pat) = self.db.select_one::<Patient>(plan.pat_num)? else { return Ok(None) };
        let v = self.images_view_for(&pat)?;
        Ok(Some((d.file_name.clone(), self.image_bytes(&v, &d)?)))
    }

    /// SaveTPAsDocument for a signature save: the treatment plan categories, else the first shown image category.
    fn tp_save_signed_document(&mut self, pat_num: i64, pdf: &[u8]) -> Result<Vec<Document>> {
        let cats = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ImageCats.0,))?;
        if cats.is_empty() {
            return fail("Unable to save treatment plan because all image categories are hidden.");
        }
        if cats.iter().any(|d| d.item_value.contains('R')) {
            return self.tp_save_document(pat_num, pdf);
        }
        self.tp_save_document_in(pat_num, pdf, &[cats[0].def_num])
    }
}

/// The plan's signature boxes as the sheet draws them (GetSigTPHelper): each box's strokes, made at the default
/// box size (362 by 79) and scaled to the field less its border. Empty when unsigned or invalid.
pub fn tp_sheet_strokes(plan: &TreatPlan, lines: &[ProcTP], field: &SheetField) -> Vec<Vec<(f32, f32)>> {
    let stored = match field.field_type {
        SheetFieldType::SigBox => &plan.signature,
        SheetFieldType::SigBoxPractice => &plan.signature_practice,
        _ => return vec![],
    };
    if stored.is_empty() {
        return vec![];
    }
    let l: Vec<(String, f64)> = lines.iter().map(|l| (l.descript.clone(), l.pat_amt)).collect();
    let key = signatures::tp_key(&plan.note, plan.date_tp, &plan.signature_text, &plan.signature_practice_text, &l);
    let shown = signatures::fill_key_string(&key, stored);
    if shown.invalid {
        return vec![];
    }
    let (sx, sy) = ((field.width - 2) as f32 / 362.0, (field.height - 2) as f32 / 79.0);
    crate::sheets_fill::sig::strokes(&shown.points).into_iter().map(|s| s.into_iter().map(|(x, y)| (x * sx, y * sy)).collect()).collect()
}
