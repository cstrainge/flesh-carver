use std::sync::Arc;

use flesh_kernel::{Brush, Clay, Coat, Scar, Vec3};

use super::Studio;
use crate::OrbitCamera;

/// The brushes, and how wide and how strong each of them is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brushes {
    pub picked: Brush,
    /// Relative to the size of the whole creature.
    widths: [f32; 4],
    strengths: [f32; 4],
}

impl Brushes {
    pub const ALL: [Brush; 4] = [Brush::Clay, Brush::Crease, Brush::Smooth, Brush::Move];
    /// The narrowest and the widest, relative to the size of the creature.
    pub const WIDTHS: [f32; 2] = [0.006, 0.12];

    pub fn width(&self) -> f32 {
        self.widths[self.picked as usize]
    }

    pub fn set_width(&mut self, width: f32) {
        let [narrow, wide] = Self::WIDTHS;
        self.widths[self.picked as usize] = width.clamp(narrow, wide);
    }

    pub fn strength(&self) -> f32 {
        self.strengths[self.picked as usize]
    }

    pub fn set_strength(&mut self, strength: f32) {
        self.strengths[self.picked as usize] = strength.clamp(0.0, 1.0);
    }
}

impl Default for Brushes {
    fn default() -> Self {
        Self {
            picked: Brush::Clay,
            widths: [0.035, 0.03, 0.045, 0.08],
            strengths: [0.5; 4],
        }
    }
}

/// A brush on the skin.
pub(super) struct Sculpting {
    /// What it is doing, to start another stretch with.
    blank: Scar,
    /// Where the pointer last touched the flesh, the smoothed tip behind it, and the last
    /// point of the stroke.
    touch: Option<[Vec3; 3]>,
    /// How many points of the stretch in hand are in the clay.
    done: usize,
    /// Whether all of it was done on the other side too.
    is_mirrored: bool,
    /// For [`Brush::Move`]: where it took hold, there and on the mold, and the way the
    /// camera faced.
    hold: Option<[Vec3; 3]>,
}

impl Studio {
    pub fn brushes(&self) -> Brushes {
        self.brushes
    }

    pub fn set_brushes(&mut self, brushes: Brushes) {
        self.brushes = brushes;
    }

    /// How wide the brush in hand is.
    pub fn sculpt_width(&self) -> f32 {
        self.brushes.width() * self.size
    }

    /// Puts the brush on the skin. `smooths` takes the smooth brush for this one stroke,
    /// and `digs` takes away instead of adding. Returns false if the ray misses, or if it
    /// hits a bare plate.
    pub fn sculpt_press(
        &mut self,
        camera: &OrbitCamera,
        ray: Vec3,
        smooths: bool,
        digs: bool,
    ) -> bool {
        let hit = self.flesh.raycast(camera.eye(), ray);
        let Some(hit) = hit.filter(|hit| self.flesh.plate_at(*hit).is_none()) else {
            return false;
        };
        let rest = self.armature.compile().expect("the armature is valid");
        if !self.clay.fits(&rest) || self.clay.is_bare() {
            self.shape_clay(|clay, strokes| clay.follow(&rest, strokes));
        }
        let Some(q) = self.on_mold(hit) else {
            return false;
        };
        let width = self.sculpt_width();
        let (brush, strength) = if smooths {
            let smooth = Brush::Smooth as usize;
            (Brush::Smooth, self.brushes.strengths[smooth])
        } else {
            (self.brushes.picked, self.brushes.strength())
        };
        let blank = Scar::sculpting(brush, width, if digs { -strength } else { strength });
        let [_, _, facing] = camera.axes();
        self.strokes.push(Vec::new());
        self.strands.push(Vec::new());
        self.shape_clay(|clay, _| clay.begin());
        self.sculpting = Some(Sculpting {
            blank,
            touch: None,
            done: 0,
            is_mirrored: self.mirror,
            hold: (brush == Brush::Move).then_some([hit, q, facing]),
        });
        if brush != Brush::Move {
            self.sculpt_land(hit);
        }
        true
    }

    /// Whether something is being sculpted.
    pub fn is_sculpting(&self) -> bool {
        self.sculpting.is_some()
    }

    /// Whether a lump is in hand, which only cares where the pointer is and not how it
    /// got there.
    pub fn is_moving_lump(&self) -> bool {
        let sculpting = self.sculpting.as_ref();
        sculpting.is_some_and(|sculpting| sculpting.hold.is_some())
    }

    /// Drags the brush to where a ray meets the skin. Call it every few pixels of pointer
    /// travel.
    pub fn sculpt_drag(&mut self, origin: Vec3, ray: Vec3) {
        let Some(sculpting) = &self.sculpting else {
            return;
        };
        if let Some([from, q, facing]) = sculpting.hold {
            let t = (from - origin).dot(facing) / ray.dot(facing);
            if t.is_finite() && t > 0.0 {
                self.move_lump(q, origin + ray * t - from);
            }
            return;
        }
        let width = sculpting.blank.width();
        let touch = sculpting.touch;
        // The clay of this stroke would lift the brush, and that would lift the clay.
        self.flesh.look_back(true);
        let hit = self.flesh.raycast(origin, ray);
        let hit = hit.filter(|hit| self.flesh.plate_at(*hit).is_none());
        self.flesh.look_back(false);
        match (hit, touch) {
            (None, _) => self.sculpt_lift(),
            // A leap means the brush slid past an edge onto something behind it.
            (Some(hit), Some([last, tip, end])) if last.distance(hit) < 3.0 * width => {
                // Trailing behind the pointer takes the shake out of the hand.
                let tip = tip.lerp(hit, 0.35);
                self.sculpt_to(hit, tip, end);
                self.spread_clay(false);
            }
            (Some(hit), _) => {
                self.sculpt_lift();
                self.sculpt_land(hit);
            }
        }
    }

    /// Takes the brush off the skin.
    pub fn sculpt_release(&mut self) {
        self.sculpt_lift();
        let Some(sculpting) = self.sculpting.take() else {
            return;
        };
        let mut stroke = self.strokes.pop().unwrap_or_default();
        self.strands.pop();
        stroke.retain(Scar::is_visible);
        if stroke.is_empty() {
            self.shape_clay(|clay, _| clay.take_back());
            return;
        }
        let count = stroke.len();
        let twins = self.twin_scars(&stroke);
        stroke.extend(twins);
        // Along the middle only one of the two counts.
        let twins = if sculpting.is_mirrored { count } else { 0 };
        let is_as_shown = stroke.len() == count + twins;
        self.shape_clay(|clay, _| {
            if !is_as_shown {
                clay.redo(&stroke);
            }
            clay.finish(&stroke);
        });
        self.strokes.push(stroke);
        self.undone.clear();
        // Scars lie on top of it.
        self.repose();
    }

    /// Starts another stretch of the stroke.
    fn sculpt_land(&mut self, hit: Vec3) {
        let Some(sculpting) = &mut self.sculpting else {
            return;
        };
        sculpting.done = 0;
        sculpting.touch = Some([hit; 3]);
        let blank = sculpting.blank.clone();
        if let Some(stroke) = self.strokes.last_mut() {
            stroke.push(blank);
        }
        self.sculpt_point(hit);
    }

    /// Lets the tip catch up with the pointer and leaves the skin.
    fn sculpt_lift(&mut self) {
        let sculpting = self.sculpting.as_mut();
        let Some([hit, _, end]) = sculpting.and_then(|sculpting| sculpting.touch.take()) else {
            return;
        };
        self.sculpt_to(hit, hit, end);
        self.spread_clay(true);
        if let Some(sculpting) = &mut self.sculpting {
            sculpting.touch = None;
        }
    }

    /// Adds points up to the tip.
    fn sculpt_to(&mut self, hit: Vec3, tip: Vec3, mut end: Vec3) {
        let Some(sculpting) = &self.sculpting else {
            return;
        };
        let spacing = Clay::spacing(sculpting.blank.width());
        while end.distance(tip) >= spacing {
            end += (tip - end).normalize() * spacing;
            self.sculpt_point(end);
        }
        if let Some(sculpting) = &mut self.sculpting {
            sculpting.touch = Some([hit, tip, end]);
        }
    }

    fn sculpt_point(&mut self, p: Vec3) {
        if let Some(q) = self.on_mold(p) {
            let anchors = self.clay.bind(q);
            if let Some(scar) = self.strokes.last_mut().and_then(|stroke| stroke.last_mut()) {
                scar.extend(anchors);
            }
        }
    }

    /// Puts the points that are new in the clay. The last one waits until it is known
    /// where the brush goes from there.
    fn spread_clay(&mut self, is_end: bool) {
        let scar = self
            .strokes
            .last()
            .and_then(|stroke| stroke.last())
            .cloned();
        let (Some(sculpting), Some(scar)) = (&mut self.sculpting, scar) else {
            return;
        };
        let count = scar.points().len();
        let new = sculpting.done..if is_end { count } else { count.max(1) - 1 };
        if new.is_empty() {
            return;
        }
        sculpting.done = new.end;
        let twin = scar.twin(&self.armature).filter(|_| self.mirror);
        // Without all of its points, the other side has to wait for the end.
        let twin = twin.filter(|twin| twin.points().len() == count);
        sculpting.is_mirrored &= twin.is_some();
        self.shape_clay(|clay, _| {
            clay.sculpt(&scar, new.clone());
            if let Some(twin) = twin {
                clay.sculpt(&twin, new);
            }
        });
    }

    /// Pulls what is in hand this far from where it was.
    fn move_lump(&mut self, q: Vec3, way: Vec3) {
        let way = Coat::new(self.clay.clone(), &self.flesh).turn_to_mold(q, way);
        let (Some(sculpting), Some(stroke)) = (&mut self.sculpting, self.strokes.last_mut()) else {
            return;
        };
        let mut scar = sculpting.blank.clone();
        scar.extend(self.clay.bind(q));
        scar.extend(self.clay.bind(q + way));
        *stroke = vec![scar.clone()];
        let twin = scar.twin(&self.armature).filter(|_| self.mirror);
        sculpting.is_mirrored = twin.is_some();
        let both: Vec<_> = [Some(scar), twin].into_iter().flatten().collect();
        self.shape_clay(|clay, _| clay.redo(&both));
    }

    /// Where a point near the skin is on the body that the clay was put on.
    fn on_mold(&self, p: Vec3) -> Option<Vec3> {
        let coat = Coat::new(self.clay.clone(), &self.flesh);
        coat.to_mold(p, self.flesh.bare_skin(p))
    }

    /// Changes the clay on the creature.
    fn shape_clay(&mut self, work: impl FnOnce(&mut Clay, &[Vec<Scar>])) {
        // Nobody else may hold it, or all of it would be copied.
        self.flesh.set_clay(None);
        work(Arc::make_mut(&mut self.clay), &self.strokes);
        self.flesh.set_clay(Some(self.clay.clone()));
    }

    /// Puts the clay on flesh that has just been made, after bringing it up to date with
    /// the strokes that there are.
    pub(super) fn wear_clay(&mut self) {
        if self.sculpting.is_none() && !self.clay.holds(&self.strokes) {
            let rest = self.armature.compile().expect("the armature is valid");
            self.shape_clay(|clay, strokes| clay.follow(&rest, strokes));
        } else {
            self.flesh.set_clay(Some(self.clay.clone()));
        }
    }
}
