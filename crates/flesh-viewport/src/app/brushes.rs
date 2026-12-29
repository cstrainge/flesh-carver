//! The size and the strength of brushes.

use super::*;

impl App {
    /// Makes the brush wider or narrower, or with Shift stronger or weaker.
    pub(super) fn tune_brush(&mut self, amount: f32) {
        if !self.modifiers.shift_key() {
            return self.resize(amount.exp());
        }
        self.strengthen(0.5 * amount);
    }

    /// Makes the brush this much stronger, or weaker below zero.
    pub(super) fn strengthen(&mut self, by: f32) {
        if self.tool == Tool::Sculpt {
            let mut brushes = self.brushes();
            let deed = Deed::new(brushes.picked, brushes.strength() < 0.0);
            let strength = (brushes.strength().abs() + by).max(0.0);
            brushes.set_strength(deed.signed(strength));
            self.set_brushes(brushes);
        } else if self.paints() {
            let brush = self.studio.mask_brush();
            self.studio.set_mask_brush(MaskBrush {
                strength: brush.strength + by,
                ..brush
            });
        }
    }

    /// The brush in hand, or the one that the stroke in hand was made with.
    pub(super) fn brushes(&self) -> Brushes {
        let brushes = self.studio.brushes();
        let look = self.studio.stroke_look();
        look.map_or(brushes, |(brush, width, strength)| {
            brushes.with(brush, width, strength)
        })
    }

    pub(super) fn set_brushes(&mut self, brushes: Brushes) {
        if self.studio.has_stroke() {
            let (brush, width) = (brushes.picked, brushes.width());
            self.studio.stroke_tune(brush, width, brushes.strength());
            self.studio.stroke_release();
            self.changed = true;
        } else {
            self.studio.set_brushes(brushes);
        }
    }

    /// Makes what the tool works with bigger or smaller.
    pub(super) fn resize(&mut self, factor: f32) {
        if matches!(self.drag, Some((_, Drag::Joint))) && self.tool != Tool::Fan {
            self.studio.thicken(factor);
        } else if matches!(self.drag, Some((_, Drag::Eye))) {
            self.studio.eye_wheel(factor);
        } else if matches!(self.drag, Some((_, Drag::Tug))) {
            self.studio.tug_wheel(factor);
        } else if matches!(self.drag, Some((_, Drag::Fan))) {
            self.studio.fan_wheel(factor - 1.0);
        } else if matches!(self.drag, Some((_, Drag::Line))) {
            self.studio.web_wheel(factor);
        } else if self.tool == Tool::Scar {
            self.studio.set_brush(self.studio.brush() * factor);
        } else if self.tool == Tool::Sculpt {
            let mut brushes = self.brushes();
            brushes.set_width(brushes.width() * factor);
            self.set_brushes(brushes);
        } else if self.paints() {
            let brush = self.studio.mask_brush();
            self.studio.set_mask_brush(MaskBrush {
                width: brush.width * factor,
                ..brush
            });
        } else if self.tool == Tool::Hair {
            self.studio.thicken_lock(factor);
            self.changed = true;
        } else if let Some(handle) = self.selected().filter(|_| self.sets_thickness()) {
            let thickness = self.studio.thickness(handle) * factor;
            self.studio.set_thickness(handle, thickness);
            self.studio.drop_joint();
        }
    }
}
