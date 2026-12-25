//! Printing claims on claim forms (FormClaimPrint): printing on the claim printer, and the preview with its Print
//! button. The preview shows the claim as a PDF in the system's viewer beside a small window holding Print.
use cd_core::claim_print::Prepared;
use cd_core::Session;
use eframe::egui::{self, vec2, Button, RichText};

/// PrintSituation.Claim.
const CLAIM_SITUATION: i32 = 3;

/// PrintImmediate: the claim's pages on the printer chosen for claims, with the Printing log entry `title` for
/// patient `pat` (0 for none). Ok(false) when the print dialog was cancelled.
pub(super) fn print_claim(s: &mut Session, p: &Prepared, title: &str, pat: i64) -> Result<bool, String> {
    super::printing::check()?;
    let doc = s.claim_print_doc(p);
    let target = s.print_target(CLAIM_SITUATION, &super::printing::installed()).map_err(|e| e.0)?;
    let text = title.to_string();
    let mut log = || s.print_log(pat, &text).map_err(|e| e.0);
    match super::printing::print(&doc, title, 1, &target, super::printing::Paper::default(), &mut log)? {
        super::printing::Outcome::Printed => Ok(true),
        super::printing::Outcome::Cancelled => Ok(false),
    }
}

/// The claim preview: the claim's PDF opened for viewing, and Print (which marks the claim sent) or Close.
pub(super) struct Preview {
    pub claim_num: i64,
    pub pages: usize,
    /// Printed from the preview (24.3's WasSent).
    pub was_sent: bool,
    pub error: Option<String>,
}

/// What the preview window's buttons asked for.
#[derive(PartialEq)]
pub(super) enum PreviewDone {
    Open,
    Closed,
}

/// Opens the preview for a claim: its PDF written to the temp folder and opened.
pub(super) fn open_preview(s: &mut Session, claim_num: i64) -> Result<Preview, String> {
    let p = s.claim_print_prepare(claim_num, None).map_err(|e| e.0)?;
    let pdf = s.claim_print_pdf(&p);
    let path = std::env::temp_dir().join(format!("claim_{claim_num}.pdf"));
    std::fs::write(&path, pdf).map_err(|e| e.to_string())?;
    super::printing::open_file(&path.to_string_lossy())?;
    Ok(Preview { claim_num, pages: p.page_count(), was_sent: false, error: None })
}

/// The preview window. Print (butPrint_Click): the claim printed with "Claim from {date} printed", then sent or
/// printed and its log entry, and the preview closes.
pub(super) fn show_preview(ctx: &egui::Context, s: &mut Session, pv: &mut Preview) -> PreviewDone {
    let mut print = false;
    let mut close = false;
    let mut open = true;
    egui::Window::new("Claim Preview").id(egui::Id::unique(("claim_preview", pv.claim_num))).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        ui.label(format!("The claim is open in your PDF viewer ({} page{}).", pv.pages, if pv.pages == 1 { "" } else { "s" }));
        if let Some(e) = &pv.error {
            ui.colored_label(egui::Color32::DARK_RED, e);
        }
        ui.horizontal(|ui| {
            print = ui.add(Button::new(RichText::new("Print").strong()).min_size(vec2(75.0, 24.0))).clicked();
            close = ui.add(Button::new("Close").min_size(vec2(75.0, 24.0))).clicked();
        });
    });
    if print {
        pv.error = None;
        let r = (|| -> Result<bool, String> {
            let p = s.claim_print_prepare(pv.claim_num, None).map_err(|e| e.0)?;
            let title = Session::claim_print_text(&p);
            if !print_claim(s, &p, &title, p.claim().pat_num)? {
                return Ok(false);
            }
            s.claim_printed_from_preview(pv.claim_num).map_err(|e| e.0)?;
            Ok(true)
        })();
        match r {
            Ok(true) => {
                pv.was_sent = true;
                return PreviewDone::Closed;
            }
            Ok(false) => return PreviewDone::Closed,
            Err(e) => pv.error = Some(e),
        }
    }
    if close || !open {
        return PreviewDone::Closed;
    }
    PreviewDone::Open
}
