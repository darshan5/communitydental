//! The report preview window every ReportComplex report opens in (FormReportComplex): the pages drawn by the
//! report's page printer, a toolbar with Print, the page arrows and page number, Zoom In, Zoom Out and "100" (the
//! zoom that fits a page's height), Wrap Text (the ReportsWrapColumns default; the row heights recomputed) and
//! Export (the report as tab-separated text, OnExport_Click), and Close. Print logs "Report printed " and the
//! report's name.
use cd_core::report_complex::Report;
use cd_core::sheets_print::Doc;
use eframe::egui::{self, vec2, Button, Color32};

pub(super) struct ReportPreview {
    pub report: Report,
    pub doc: Doc,
    /// StartPage.
    pub page: usize,
    /// printPreviewControl2.Zoom: screen pixels per 1/100 inch; None until the window has a size (SetDefaultZoom).
    pub zoom: Option<f32>,
    /// _isWrappingText.
    pub wrap: bool,
    pub error: Option<String>,
    /// "File created successfully" (or the export's error) waiting for OK.
    pub notice: Option<String>,
    /// Where Export writes, in place of the save dialog (tests).
    pub export_to: Option<std::path::PathBuf>,
    texture: Option<((usize, u32), egui::TextureHandle)>,
    /// The preview area's height when last shown, for "100".
    view_h: f32,
    /// A window 24.3 prints as a grid: its printout (shown and printed in place of the report's pages) and the
    /// text the print is logged with; Wrap Text does not apply to it.
    pub grid: Option<(cd_core::grid_print::GridPrint, String)>,
}

impl ReportPreview {
    /// A report ready to preview, wrapped as the ReportsWrapColumns preference says.
    pub fn new(report: Report, wrap: bool) -> ReportPreview {
        let doc = report.doc(wrap);
        ReportPreview { report, doc, page: 0, zoom: None, wrap, error: None, notice: None, export_to: None, texture: None, view_h: 0.0, grid: None }
    }

    /// A report 24.3 prints as a grid (ReportOutput.grid): its pages are the grid printout.
    pub fn with_grid(report: Report, wrap: bool, grid: (cd_core::grid_print::GridPrint, String)) -> ReportPreview {
        let mut p = ReportPreview::new(report, wrap);
        p.doc = grid.0.doc();
        p.grid = Some(grid);
        p
    }

    fn landscape(&self) -> bool {
        self.grid.as_ref().map_or(self.report.landscape, |g| g.0.landscape)
    }

    fn paper_h(&self) -> f32 {
        // SetDefaultZoom: the paper's height, or its width when landscape (the paper size is the portrait one).
        if self.landscape() { 850.0 } else { 1100.0 }
    }

    /// OnWrapText_Click: wrap or not, the pages laid out again from the first.
    pub fn toggle_wrap(&mut self) {
        if self.grid.is_some() {
            return;
        }
        self.wrap = !self.wrap;
        self.doc = self.report.doc(self.wrap);
        self.page = 0;
        self.texture = None;
    }

    /// OnExport_Click's file: the report's text written to `path`; the message shown after.
    pub fn export(&mut self, path: &std::path::Path) {
        self.notice = Some(match std::fs::write(path, cd_core::report_print::export_text(&self.report)) {
            Ok(()) => "File created successfully".into(),
            Err(_) => "File in use by another program.  Close and try again.".into(),
        });
    }

    /// The window; false once it is closed.
    pub fn show(&mut self, ctx: &egui::Context, s: &mut cd_core::Session) -> bool {
        let mut open = true;
        let mut close = false;
        let pages = self.doc.pages.len().max(1);
        if let Some(m) = self.notice.clone() {
            egui::Modal::new(egui::Id::unique("report_preview_notice")).show(ctx, |ui| {
                ui.label(&m);
                if ui.button("OK").clicked() {
                    self.notice = None;
                }
            });
        }
        let screen = ctx.content_rect();
        let mut export = false;
        egui::Window::new("Report")
            .id(egui::Id::unique("report_preview"))
            .collapsible(false)
            .default_size([900.0, (screen.height() - 80.0).max(400.0)])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Print").clicked() {
                        let title = match &self.grid {
                            Some((_, log)) => log.clone(),
                            None => format!("Report printed {}", self.report.name),
                        };
                        self.error = super::printing::print_logged(s, &self.doc, &title, self.landscape(), 0).err();
                    }
                    ui.separator();
                    if ui.add(Button::new("<")).on_hover_text("Go Back One Page").clicked() && self.page > 0 {
                        self.page -= 1;
                    }
                    let mut n = self.page + 1;
                    ui.add(egui::DragValue::new(&mut n).range(1..=pages));
                    self.page = n.clamp(1, pages) - 1;
                    ui.label(format!("/ {pages}"));
                    if ui.add(Button::new(">")).on_hover_text("Go Forward One Page").clicked() && self.page + 1 < pages {
                        self.page += 1;
                    }
                    ui.separator();
                    if ui.button("Zoom In").clicked() {
                        self.zoom = self.zoom.map(|z| z * 2.0);
                    }
                    if ui.button("Zoom Out").clicked() {
                        self.zoom = self.zoom.map(|z| z / 2.0);
                    }
                    if ui.button("100").clicked() {
                        self.zoom = None;
                    }
                    ui.separator();
                    if self.grid.is_none() && ui.add(Button::new("Wrap Text").selected(self.wrap)).on_hover_text("Wrap Text In Columns").clicked() {
                        self.toggle_wrap();
                    }
                    export = ui.button("Export").clicked();
                    ui.separator();
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
                if let Some(e) = &self.error {
                    ui.colored_label(Color32::from_rgb(200, 40, 40), e);
                }
                ui.separator();
                let avail = ui.available_size();
                self.view_h = avail.y.max(100.0);
                let zoom = *self.zoom.get_or_insert(self.view_h / self.paper_h());
                let Some(pg) = self.doc.pages.get(self.page) else { return };
                // Points to screen pixels at this zoom (1/100 inch is `zoom` pixels), at most 4000 pixels tall.
                let scale = (zoom * 100.0 / 72.0).min(4000.0 / pg.height);
                let key = (self.page, (scale * 1000.0) as u32);
                if self.texture.as_ref().map(|t| t.0) != Some(key) {
                    let (w, h) = ((pg.width * scale).ceil() as u32, (pg.height * scale).ceil() as u32);
                    let img = cd_core::raster::render(pg, scale, w.max(1), h.max(1));
                    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                    self.texture = Some((key, ctx.load_texture("report_preview_page", ci, egui::TextureOptions::LINEAR)));
                }
                if let Some((_, t)) = &self.texture {
                    let size = vec2(pg.width * scale, pg.height * scale);
                    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add(egui::Image::new(t).fit_to_exact_size(size));
                        });
                    });
                }
            });
        if export {
            let path = match self.export_to.clone() {
                Some(p) => Some(p),
                None => {
                    // The ExportPath folder (made when missing) first, the report's name as the file name.
                    let folder = s.db.pref("ExportPath").ok().flatten().unwrap_or_default();
                    if !folder.is_empty() {
                        let _ = std::fs::create_dir_all(&folder);
                    }
                    let mut dlg = rfd::FileDialog::new()
                        .set_file_name(format!("{}.txt", self.report.name))
                        .add_filter("Text files", &["txt"])
                        .add_filter("Excel Files", &["xls"])
                        .add_filter("All files", &["*"]);
                    if std::path::Path::new(&folder).is_dir() {
                        dlg = dlg.set_directory(&folder);
                    }
                    dlg.save_file()
                }
            };
            if let Some(p) = path {
                self.export(&p);
            }
        }
        open && !close
    }
}
