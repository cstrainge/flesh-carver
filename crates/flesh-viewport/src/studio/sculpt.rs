use std::sync::Arc;

use flesh_kernel::{Brush, Clay, Coat, Scar, Vec3};

use super::Studio;
use crate::OrbitCamera;

/// The puckered skin around a scar reaches this much further than the scar.
pub(super) const WOUND: f32 = 5.0;

/// The brushes, and how wide and how strong each of them is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brushes {
    pub picked: Brush,
    /// Relative to the size of the whole creature.
    widths: [f32; 6],
    strengths: [f32; 6],
}

impl Brushes {
    pub const ALL: [Brush; 6] = [
        Brush::Clay,
        Brush::Crease,
        Brush::Smooth,
        Brush::Move,
        Brush::Folds,
        Brush::Edge,
    ];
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
            widths: [0.035, 0.03, 0.045, 0.08, 0.07, 0.05],
            strengths: [0.5; 6],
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
        let (brush, strength) = if smooths {
            let smooth = Brush::Smooth as usize;
            (Brush::Smooth, self.brushes.strengths[smooth])
        } else {
            (self.brushes.picked, self.brushes.strength())
        };
        let strength = if digs { -strength } else { strength };
        let blank = Scar::sculpting(brush, self.sculpt_width(), strength);
        self.sculpt_with(blank, camera, ray)
    }

    /// Starts a scar in the skin, or a fresh wound. Returns false if the ray misses, or if
    /// it hits a bare plate, which [`press`](Self::press) gouges.
    pub fn wound_press(&mut self, camera: &OrbitCamera, ray: Vec3, is_fresh: bool) -> bool {
        let strength = if is_fresh { -1.0 } else { 1.0 };
        let blank = Scar::sculpting(Brush::Scar, self.wound_width(), strength);
        self.sculpt_with(blank, camera, ray)
    }

    /// How far the Scar tool reaches in skin.
    pub fn wound_width(&self) -> f32 {
        WOUND * self.brush
    }

    fn sculpt_with(&mut self, blank: Scar, camera: &OrbitCamera, ray: Vec3) -> bool {
        let hit = self.flesh.raycast(camera.eye(), ray);
        let Some(hit) = hit
            .filter(|hit| self.flesh.plate_at(*hit).is_none() && self.flesh.eye_at(*hit).is_none())
        else {
            return false;
        };
        let rest = self.armature.compile().expect("the armature is valid");
        if !self.clay.fits(&rest) || self.clay.is_bare() {
            self.shape_clay(|clay, strokes| clay.follow(&rest, strokes));
        }
        let Some(q) = self.on_mold(hit) else {
            return false;
        };
        let is_move = blank.brush().is_some_and(|(brush, _)| brush == Brush::Move);
        let [_, _, facing] = camera.axes();
        self.strokes.push(Vec::new());
        self.strands.push(Vec::new());
        self.shape_clay(|clay, _| clay.begin());
        self.sculpting = Some(Sculpting {
            blank,
            touch: None,
            done: 0,
            is_mirrored: self.mirror,
            hold: is_move.then_some([hit, q, facing]),
        });
        if !is_move {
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use flesh_creature::Document;
    use flesh_kernel::{Field, Follow, mirrored};

    use super::*;
    use crate::{Tool, clawed_arm};

    /// A ball of clay with an arm on either side, seen from the front.
    fn beast(name: &str) -> (Studio, OrbitCamera, PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.zoom(-1.0);
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let [x, y] = camera.locate(Vec3::X * 0.1);
        assert!(studio.grab_flesh(&camera, camera.ray(x, y)));
        for i in 1..=10 {
            let ray = camera.ray(x + 0.02 * i as f32, y);
            studio.pull(camera.eye(), ray, Follow::Limb);
        }
        studio.drop_joint();
        (studio, camera, path)
    }

    fn stroke(studio: &mut Studio, camera: &OrbitCamera, from: Vec3, to: Vec3, digs: bool) {
        let [a, b] = [from, to].map(|p| camera.locate(p));
        let ray = |t: f32| camera.ray(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
        assert!(studio.sculpt_press(camera, ray(0.0), false, digs));
        for i in 1..=40 {
            studio.sculpt_drag(camera.eye(), ray(i as f32 / 40.0));
        }
        studio.sculpt_release();
    }

    /// Where the skin is, looking from the front.
    fn depths(flesh: &Field) -> Vec<Option<f32>> {
        let (center, radius) = flesh.bounding_sphere();
        let place = |i: i32| (i as f32 / 20.0 - 1.0) * 0.9 * radius;
        let places = (0..41 * 41).map(|i| center + Vec3::new(place(i % 41), place(i / 41), 0.0));
        let hits = places.map(|p| flesh.raycast(p + Vec3::Z * 2.0 * radius, -Vec3::Z));
        hits.map(|hit| Some(hit?.z)).collect()
    }

    /// The most that the skin of two bodies differs.
    fn gap(a: &Field, b: &Field) -> f32 {
        let places = a.parts().iter().flat_map(|part| {
            (0..400).filter_map(|i| {
                let turn = i as f32 * 2.4;
                let along = part.posed.start().lerp(part.posed.end(), i as f32 / 400.0);
                let out = Vec3::new(turn.cos(), turn.sin(), 0.5 * (turn * 1.7).sin()).normalize();
                a.raycast(along + out, -out)
            })
        });
        places
            .map(|p| b.distance(p).value.abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn strokes_show_and_come_undone() {
        let (mut studio, camera, path) = beast("sculpt-undo");
        let bare = studio.flesh().clone();
        stroke(&mut studio, &camera, Vec3::X * 0.02, Vec3::X * 0.08, false);
        let raised = studio.flesh().clone();
        let lift = raised.coat().unwrap().clay().high();
        assert!(lift > 0.05 * studio.sculpt_width(), "{lift}");
        stroke(&mut studio, &camera, Vec3::Y * 0.05, Vec3::Y * -0.05, true);
        assert!(studio.flesh().coat().unwrap().clay().depth() > 0.0);
        let both = studio.flesh().clone();
        studio.undo();
        assert!(gap(studio.flesh(), &raised) < 1e-4);
        let front = |flesh: &Field| flesh.raycast(Vec3::Z * 5.0, -Vec3::Z).unwrap().z;
        assert!(front(studio.flesh()) > front(&both) + 0.05 * studio.sculpt_width());
        studio.redo();
        assert!(gap(studio.flesh(), &both) < 1e-4);
        studio.undo();
        studio.undo();
        assert!(gap(studio.flesh(), &bare) < 1e-4);
        assert!(studio.flesh().coat().is_none());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn both_sides_are_sculpted_and_saved() {
        let (mut studio, camera, path) = beast("sculpt-save");
        for brush in Brushes::ALL {
            let mut brushes = studio.brushes();
            brushes.picked = brush;
            studio.set_brushes(brushes);
            let from = Vec3::new(0.04, 0.02, 0.0);
            stroke(
                &mut studio,
                &camera,
                from,
                Vec3::new(0.14, 0.01, 0.0),
                false,
            );
            // A narrow brush leaps over the lump that was moved, in two stretches.
            let stretches = studio.strokes.last().unwrap().len();
            assert!(matches!(stretches, 2 | 4), "{brush:?} {stretches}");
        }
        // One along the middle is there once.
        stroke(&mut studio, &camera, Vec3::Y * 0.05, Vec3::Y * -0.05, false);
        assert_eq!(studio.strokes.last().unwrap().len(), 1);
        let flesh = studio.flesh();
        let front = |x: f32| flesh.raycast(Vec3::new(x, 0.015, 5.0), -Vec3::Z);
        for i in 1..40 {
            let x = i as f32 * 0.004;
            let (Some(a), Some(b)) = (front(x), front(-x)) else {
                continue;
            };
            assert!(a.distance(mirrored(b)) < 2e-3, "{a} {b}");
        }
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.strokes.len(), 7);
        assert!(!again.is_unsaved());
        // Numbers in the file are rounded.
        let gap = gap(studio.flesh(), again.flesh());
        assert!(gap < 2e-3, "{gap}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn scars_in_skin_can_be_wiped_off() {
        let (mut studio, camera, path) = beast("sculpt-wound");
        let bare = studio.flesh().clone();
        let [a, b] = [Vec3::Y * 0.05, Vec3::Y * -0.05].map(|p| camera.locate(p));
        let ray = |t: f32| camera.ray(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
        assert!(studio.wound_press(&camera, ray(0.0), false));
        for i in 1..=40 {
            studio.sculpt_drag(camera.eye(), ray(i as f32 / 40.0));
        }
        studio.sculpt_release();
        let scarred = studio.flesh().clone();
        assert!(scarred.coat().unwrap().clay().depth() > 0.1 * studio.brush());
        // It is in the clay and not drawn twice.
        assert!(studio.scars().chunks().is_empty());
        assert!(!studio.scar_at(camera.eye(), ray(0.5)).is_empty());
        assert!(studio.erase(camera.eye(), ray(0.5)));
        assert!(gap(studio.flesh(), &bare) < 1e-4);
        studio.undo();
        assert!(gap(studio.flesh(), &scarred) < 1e-4);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn clay_goes_along_with_the_flesh() {
        let (armature, joints) = clawed_arm();
        let mut studio = Studio::new(armature, joints);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let part = |studio: &Studio, name: &str| studio.flesh().part(name).unwrap().posed;
        let elbow = part(&studio, "elbow").end();
        // Over the elbow, while it is shut.
        studio.set_flex(0.7);
        let made_at = part(&studio, "elbow").end();
        assert!(made_at.distance(elbow) < 1e-4);
        stroke(
            &mut studio,
            &camera,
            made_at - Vec3::X * 0.1 + Vec3::Y * 0.06,
            made_at,
            false,
        );
        let clay = studio.flesh().coat().unwrap().clay().clone();
        assert!(clay.high() > 0.003);
        let made = clay.made();
        for flex in [0.0, 0.3, 1.0] {
            studio.set_flex(flex);
            assert!(depths(studio.flesh()).iter().flatten().count() > 20);
        }
        // Posing and pulling on it a little never starts it over.
        let hand = studio.handle_named("wrist").unwrap();
        let [x, y] = camera.locate(studio.handles()[hand].position);
        studio.grab(hand, &camera, camera.ray(x, y), Tool::Stretch);
        studio.pull(camera.eye(), camera.ray(x + 0.01, y), Follow::Limb);
        studio.drop_joint();
        assert_eq!(studio.flesh().coat().unwrap().clay().made(), made);
    }
}
