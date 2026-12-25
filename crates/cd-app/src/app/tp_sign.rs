//! The Sign TP window (FormTPsign): the saved plan's patient signature box, the practice's box when the plan's sheet
//! has one, and the typed names when the sheet shows them. Save signs the plan and, with TreatPlanSaveSignedToPdf,
//! keeps the signed plan as a PDF in the patient's images.
use super::sig_box::{self, SigBox};
use cd_core::tp_sign::{TpSign, TpSignFields};
use cd_core::treat_plan_print::{TpPrintOpts, TpSheetPlan};
use cd_core::Session;
use cd_model::TreatPlan;
use eframe::egui::{self, vec2, Button, Color32, RichText, TextEdit};

pub(super) struct TpSignWindow {
    pub view: TpSign,
    pub sig: SigBox,
    pub practice: SigBox,
    pub typed: String,
    pub typed_practice: String,
    pub error: Option<String>,
    /// The module's print choices, for the PDF of the signed plan.
    pub opts: TpPrintOpts,
}

pub(super) enum TpSignDone {
    Open,
    Closed { saved: bool },
}

impl TpSignWindow {
    pub fn open(s: &mut Session, tp: &TpSheetPlan, opts: TpPrintOpts) -> cd_core::Result<TpSignWindow> {
        let view = s.tp_sign_open(tp)?;
        Ok(TpSignWindow {
            sig: SigBox::shown(&view.patient),
            practice: SigBox::shown(&view.practice),
            typed: view.plan.signature_text.clone(),
            typed_practice: view.plan.signature_practice_text.clone(),
            error: None,
            opts,
            view,
        })
    }

    pub fn fields(&self) -> TpSignFields {
        TpSignFields {
            patient: self.sig.changed.then(|| self.sig.points()),
            practice: self.practice.changed.then(|| self.practice.points()),
            typed_changed: self.typed != self.view.plan.signature_text,
            typed_practice_changed: self.typed_practice != self.view.plan.signature_practice_text,
            typed: self.typed.clone(),
            typed_practice: self.typed_practice.clone(),
        }
    }

    /// Save: the plan signed, with its PDF when the preference asks for one.
    pub fn save(&mut self, s: &mut Session) -> cd_core::Result<TreatPlan> {
        let f = self.fields();
        let opts = self.opts;
        let mut pdf = |s: &mut Session, plan: &TreatPlan| -> cd_core::Result<Vec<u8>> {
            let lines = s.db.select::<cd_model::ProcTP>("WHERE TreatPlanNum = ? ORDER BY ItemOrder", (plan.treat_plan_num,))?;
            let tp = TpSheetPlan { plan: plan.clone(), lines };
            let m = s.tp_module(plan.pat_num)?;
            let filled = s.tp_sheet(&tp)?;
            s.tp_pdf(&m, &tp, &filled, opts)
        };
        s.tp_sign_save(&self.view, &f, &mut pdf)
    }

    pub fn show(&mut self, ctx: &egui::Context, s: &mut Session) -> TpSignDone {
        let (mut save, mut cancel) = (false, false);
        let v = &self.view;
        let size = vec2(329.0, 77.0);
        egui::Modal::new(egui::Id::unique("tp_sign")).show(ctx, |ui| {
            ui.set_min_width(760.0);
            ui.label(RichText::new("Sign Treatment Plan").strong().size(15.0));
            ui.label(format!("{}  {}", v.plan.heading, cd_core::format::short_date(v.plan.date_tp)));
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(if v.label.is_empty() { "Please Sign Here --->" } else { &v.label });
                    sig_box::show(ui, &mut self.sig, v.can_sign && !v.patient_disabled, size);
                    if v.has_typed {
                        ui.horizontal(|ui| {
                            ui.label("Type Name");
                            ui.add_enabled(v.can_sign, TextEdit::singleline(&mut self.typed).desired_width(220.0));
                        });
                    }
                });
                if v.has_practice {
                    ui.vertical(|ui| {
                        ui.label(if v.label_practice.is_empty() { "Practice Sign Here --->" } else { &v.label_practice });
                        sig_box::show(ui, &mut self.practice, v.can_sign && !v.practice_disabled, size);
                        if v.has_typed_practice {
                            ui.horizontal(|ui| {
                                ui.label("Type Name");
                                ui.add_enabled(v.can_sign, TextEdit::singleline(&mut self.typed_practice).desired_width(220.0));
                            });
                        }
                    });
                }
            });
            ui.weak("Topaz signature pads are not built in this program.");
            if let Some(e) = &self.error {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.horizontal(|ui| {
                save = ui.add_enabled(v.can_sign, Button::new(RichText::new("Save").strong()).min_size(vec2(75.0, 24.0))).clicked();
                cancel = ui.add(Button::new("Cancel").min_size(vec2(75.0, 24.0))).clicked();
            });
        });
        if cancel {
            return TpSignDone::Closed { saved: false };
        }
        if save {
            if let Err(e) = s.db.ensure_connected() {
                self.error = Some(e.to_string());
                return TpSignDone::Open;
            }
            match self.save(s) {
                Ok(_) => return TpSignDone::Closed { saved: true },
                Err(e) => self.error = Some(e.0),
            }
        }
        TpSignDone::Open
    }
}
