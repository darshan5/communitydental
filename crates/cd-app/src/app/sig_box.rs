//! The signature box the procedure, group note, appended note, treatment plan and payment plan windows share (24.3's
//! SignatureBoxWrapper with its on-screen SignatureBox; Topaz pads are not built). A stored signature shows read-only
//! until Clear Signature (or a change to what it signed) clears it; a blank box takes a drawing straight away.
use cd_core::sheets_fill::sig;
use cd_core::signatures::SigShown;
use eframe::egui::{self, Color32, Pos2, Sense, Stroke};

#[derive(Clone, Debug, Default)]
pub struct SigBox {
    /// The strokes in box coordinates (pixels from the top left).
    pub strokes: Vec<Vec<(f32, f32)>>,
    cur: Vec<(f32, f32)>,
    /// "Invalid Signature": the stored one doesn't match what it signed.
    pub invalid: bool,
    /// SigChanged: cleared or drawn since the window opened.
    pub changed: bool,
    /// The box accepts drawing (SetTabletState(1)): a blank box, or one that was cleared.
    accepting: bool,
}

impl SigBox {
    /// FillSignature's result: the stored signature shown, not accepting input; a blank one accepts input.
    pub fn shown(s: &SigShown) -> Self {
        let strokes = sig::strokes(&s.points);
        let blank = strokes.iter().all(|x| x.is_empty()) && !s.invalid;
        SigBox { strokes: if blank { vec![] } else { strokes }, cur: vec![], invalid: s.invalid, changed: false, accepting: blank }
    }

    /// ClearSignature: empty, accepting input, changed.
    pub fn clear(&mut self) {
        self.strokes.clear();
        self.cur.clear();
        self.invalid = false;
        self.changed = true;
        self.accepting = true;
    }

    /// SigIsBlank.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_blank(&self) -> bool {
        self.strokes.iter().all(|s| s.is_empty())
    }

    /// The points as GetSigString writes them.
    pub fn points(&self) -> String {
        sig::points_text(&self.strokes)
    }

    /// For tests: sign as though drawn.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn sign_with(&mut self, strokes: Vec<Vec<(f32, f32)>>) {
        self.strokes = strokes;
        self.invalid = false;
        self.changed = true;
        self.accepting = true;
    }
}

/// Draws the box (`size` is the whole box) with its Clear Signature button in the top right corner, as 24.3's wrapper
/// does. Returns true when the signature changed this frame (SignatureChanged).
pub fn show(ui: &mut egui::Ui, b: &mut SigBox, enabled: bool, size: egui::Vec2) -> bool {
    let mut changed = false;
    let (rect, resp) = ui.allocate_exact_size(size, if enabled && b.accepting { Sense::drag() } else { Sense::hover() });
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::WHITE);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::GRAY), egui::StrokeKind::Inside);
    if enabled && b.accepting {
        if let Some(p) = resp.interact_pointer_pos() {
            if rect.contains(p) {
                let q = ((p.x - rect.left()).max(0.0), (p.y - rect.top()).max(0.0));
                if b.cur.last() != Some(&q) {
                    b.cur.push(q);
                }
            }
        }
        if resp.drag_stopped() && !b.cur.is_empty() {
            let s = std::mem::take(&mut b.cur);
            b.strokes.push(s);
            b.changed = true;
            b.invalid = false;
            changed = true;
        }
    }
    let pen = Stroke::new(2.0, Color32::BLACK);
    let to = |(x, y): (f32, f32)| Pos2::new(rect.left() + x, rect.top() + y);
    for s in b.strokes.iter().chain(std::iter::once(&b.cur)) {
        if s.len() == 1 {
            painter.circle_filled(to(s[0]), 1.0, Color32::BLACK);
        }
        for w in s.windows(2) {
            painter.line_segment([to(w[0]), to(w[1])], pen);
        }
    }
    if b.invalid {
        ui.put(rect, egui::Label::new(egui::RichText::new("Invalid Signature").color(Color32::RED).size(13.0)));
    }
    let btn = egui::Rect::from_min_size(Pos2::new(rect.right() - 22.0, rect.top() + 2.0), egui::vec2(20.0, 20.0));
    let tip = if enabled && !b.accepting { "Clear Signature (clear the signature to sign again)" } else { "Clear Signature" };
    let r = ui.add_enabled_ui(enabled, |ui| ui.put(btn, egui::Button::new("x").small())).inner.on_hover_text(tip).on_disabled_hover_text(tip);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, "Clear Signature"));
    if enabled && r.clicked() {
        b.clear();
        changed = true;
    }
    changed
}
