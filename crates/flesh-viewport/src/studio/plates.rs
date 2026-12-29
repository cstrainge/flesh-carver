use std::sync::Arc;

use flesh_creature::Called;
use flesh_kernel::{Plate, PosedPlate, Scar, Strand, Vec3};

use super::{Body, Change, Studio};
use crate::{Dial, OrbitCamera, settings::FLOPPY};

/// The share of a joint's turn that a new plate over it takes: as a kneecap does.
const RIDE: f32 = 0.5;

/// How far a plate goes for a drag as long as the window is high, in thicknesses.
pub(super) const PUSH: f32 = 14.0;
/// How far under the skin a plate can still be grabbed, in thicknesses.
pub(super) const FEEL: f32 = 7.0;
/// As thick as the slider makes a plate, in meters. Half of it, to be exact.
const THICKEST: f32 = 0.03;
/// Width of the line that shows where a plate is being drawn, in meters.
const LINE: f32 = 0.0022;

/// A plate in the hand, or one that is being drawn.
pub(super) struct PlateGrab {
    before: Body,
    work: Work,
}

enum Work {
    Draw {
        stroke: Vec<Vec3>,
        line: Scar,
    },
    Push {
        name: Arc<str>,
        /// Where the pointer and the plate were at first.
        from: f32,
        depth: f32,
    },
    /// Its look changes, not its place.
    Tune,
}

impl Studio {
    /// Puts the plate tool down on the creature. On a plate, even one under the skin,
    /// this takes hold of it. Anywhere else on the body it starts to draw a new one.
    /// Returns false off the body.
    pub fn plate_press(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        self.picked = self.plate_near(camera, at);
        let Some(name) = self.picked.clone() else {
            return false;
        };
        let depth = self.plate_named(&name).map_or(0.0, |plate| plate.depth);
        let from = at[1];
        self.take_hold(PlateGrab {
            before: self.body(),
            work: Work::Push { name, from, depth },
        });
        true
    }

    /// Starts to draw a new plate or rib, also on top of another. Returns false off the body.
    pub fn plate_draw(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let ray = camera.ray(at[0], at[1]);
        let Some(hit) = self.seen().raycast(camera.eye(), ray) else {
            return false;
        };
        let mut line = Scar::new(LINE);
        line.push(self.flesh(), hit);
        self.picked = None;
        self.take_hold(PlateGrab {
            before: self.body(),
            work: Work::Draw {
                stroke: vec![hit],
                line,
            },
        });
        true
    }

    pub fn draws_ribs(&self) -> bool {
        self.draws_ribs
    }

    /// Whether to draw ribs from now on, or plates. Lets go of the plate picked last,
    /// which this does not change.
    pub fn draw_ribs(&mut self, ribs: bool) {
        self.draws_ribs = ribs;
        self.picked = None;
    }

    /// The edge that the plate being drawn would get if it was let go now. Empty if it
    /// would be a rib.
    pub fn plate_edge(&self) -> &[Vec3] {
        match self.in_hand.get::<PlateGrab>().map(|grab| &grab.work) {
            Some(Work::Draw { stroke, .. }) if !self.draws_ribs => {
                Plate::edge(self.flesh(), stroke).unwrap_or_default()
            }
            _ => &[],
        }
    }

    /// Whether a new plate is being drawn. Its line needs every point of the way.
    pub fn is_drawing_plate(&self) -> bool {
        let grab = self.in_hand.get::<PlateGrab>();
        grab.is_some_and(|grab| matches!(grab.work, Work::Draw { .. }))
    }

    /// Goes on drawing, or pushes the plate in hand: up is out of the body and down is
    /// under the skin.
    pub fn plate_drag(&mut self, camera: &OrbitCamera, at: [f32; 2]) {
        let Some(mut grab) = self.in_hand.take::<PlateGrab>() else {
            return;
        };
        match &mut grab.work {
            Work::Draw { stroke, line } => {
                // Off the edge of the body the line waits for the pointer to return.
                let hit = self
                    .flesh
                    .raycast(camera.eye(), camera.ray(at[0], at[1]))
                    .filter(|hit| stroke.last().is_none_or(|p| p.distance(*hit) > LINE));
                if let Some(hit) = hit {
                    stroke.push(hit);
                    line.push(self.flesh(), hit);
                    self.sketch = Some(line.strand(self.flesh()));
                    self.reflect(std::slice::from_ref(line));
                    self.settle();
                }
            }
            Work::Push { name, from, depth } => {
                if let Some(mut plate) = self.plate_named(name).cloned() {
                    let [deepest, highest] = plate.depths();
                    plate.depth = (*depth + (at[1] - *from) * PUSH).clamp(deepest, highest);
                    self.set_plate(&plate);
                }
            }
            Work::Tune => {}
        }
        self.take_hold(grab);
    }

    /// Lets go of a plate, or makes one of what was drawn. A line makes a rib.
    pub fn plate_release(&mut self) {
        let Some(grab) = self.in_hand.take::<PlateGrab>() else {
            return;
        };
        if let Work::Draw { stroke, .. } = &grab.work {
            self.sketch = None;
            self.reflection.clear();
            let plate = if self.draws_ribs {
                Plate::rod("new", self.flesh(), stroke)
            } else {
                Plate::drawn("new", self.flesh(), stroke)
            };
            let plate = plate.map(|mut plate| {
                if !plate.is_rod && self.armature.can_ride(self.flesh(), &plate) {
                    plate.ride = Some(RIDE);
                }
                plate
            });
            let added = plate.and_then(|plate| self.add_plate(plate));
            self.repose();
            if added.is_none() {
                return;
            }
            self.picked = added;
        } else if let Work::Push { name, .. } = &grab.work {
            self.close_skin(&grab.before, name);
        }
        self.keep_plates(grab.before);
    }

    /// Skin that has closed over a plate stays closed when it comes up again.
    pub(super) fn close_skin(&mut self, before: &Body, name: &str) {
        let mut plates = before.armature.plates().iter();
        let was_buried = plates.any(|plate| &*plate.name == name && plate.is_buried());
        if let Some(mut plate) = self.plate_named(name).cloned()
            && !was_buried
            && plate.is_buried()
        {
            plate.stretches = true;
            self.set_plate(&plate);
        }
    }

    /// Makes what happened to plates one step to undo. Nothing may have happened.
    pub(super) fn keep_plates(&mut self, before: Body) {
        if self.armature.plates() == before.armature.plates() {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            return;
        }
        self.changes
            .push((self.strokes.len(), Change::Shape(before)));
        self.undone.clear();
        if let Some(document) = &mut self.document {
            document.release();
        }
    }

    /// Takes a plate out of the creature, with what is cut into it. Returns false if
    /// there is none by that name, or if the creature's file inherits it.
    pub fn plate_delete(&mut self, name: &str) -> bool {
        if self.plate_named(name).is_none() {
            return false;
        }
        let before = self.body();
        let twin = self.other(name);
        if let Some(document) = &mut self.document {
            if !document.delete_plate(name) {
                document.cancel();
                return false;
            }
            if let Some(twin) = &twin {
                document.also(|document| document.delete_plate(twin));
            }
            document.release();
        }
        self.armature.remove_plate(name);
        if let Some(twin) = &twin {
            self.armature.remove_plate(twin);
        }
        let change = Change::Bones(before, self.pose.clone(), self.strokes.clone());
        self.changes.push((self.strokes.len(), change));
        self.undone.clear();
        let rest = self.armature.compile_posed(&self.pose);
        let flesh = rest.expect("taking a plate out keeps an armature valid");
        for scar in self.strokes.iter_mut().flatten() {
            scar.prune(&flesh);
        }
        self.repose();
        true
    }

    /// The plate that the pointer is on. It counts from above the skin too, as long as
    /// it is not deep inside or on the far side.
    pub fn plate_near(&self, camera: &OrbitCamera, at: [f32; 2]) -> Option<Arc<str>> {
        self.plate_hit(camera, at).map(|(name, _)| name)
    }

    /// The same, with the point of the plate that is there.
    pub(super) fn plate_hit(&self, camera: &OrbitCamera, at: [f32; 2]) -> Option<(Arc<str>, Vec3)> {
        let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
        let hit = self.seen().raycast(eye, ray)?;
        let skin = eye.distance(hit);
        let reach = |plate: &PosedPlate| {
            let mut t = (skin - 2.0 * plate.thickness).max(0.0);
            for _ in 0..64 {
                let gap = plate.distance(eye + ray * t);
                if gap < 1e-4 {
                    return Some(t);
                }
                t += gap;
                if t > skin + FEEL * plate.thickness {
                    return None;
                }
            }
            None
        };
        let plates = self.seen().plates().iter().filter(|plate| !plate.is_limb);
        let plates = plates.filter_map(|plate| Some((reach(plate)?, &plate.name)));
        let nearest = plates.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map(|(t, name)| (name.clone(), eye + ray * t))
    }

    /// A few points along the edge of a plate, and of the one that a cut takes out with
    /// it on the other side.
    pub fn plate_outline(&self, name: &str) -> Vec<Vec3> {
        let twin = self.other(name);
        let twin = twin.map(|twin| self.edge_of(&twin));
        let mut points = self.edge_of(name);
        points.extend(twin.into_iter().flatten());
        points
    }

    fn edge_of(&self, name: &str) -> Vec<Vec3> {
        let Some(plate) = self.flesh().plate(name) else {
            return Vec::new();
        };
        let rim = plate.holes.first().copied().unwrap_or(plate.path.len());
        let few = rim.div_ceil(6);
        let points = plate.path[..rim].iter().step_by(few);
        points.map(|p| plate.outside(plate.on_sheet(*p))).collect()
    }

    /// The plate that was in hand last, as long as it is there to see: not on a hidden edit
    /// layer, and not sliced off with the flesh under it.
    pub fn picked(&self) -> Option<&Arc<str>> {
        self.picked_plate().map(|plate| &plate.name)
    }

    pub(super) fn picked_plate(&self) -> Option<&Plate> {
        let name = self.picked.as_deref()?;
        self.flesh().plate(name)?;
        let mut shown = self.shown_armature().plates().iter();
        shown.find(|plate| &*plate.name == name)
    }

    /// Whether the skin stretches over the plate that was in hand last, or tears.
    pub fn skin_stretches(&self) -> Option<bool> {
        self.picked_plate().map(|plate| plate.stretches)
    }

    /// Lets the skin over the plate that was in hand last stretch, or tear. Finish with
    /// [`finish_dial`](Self::finish_dial).
    pub fn stretch_skin(&mut self, stretches: bool) {
        self.tune(|plate| {
            plate.stretches = stretches;
            let [deepest, highest] = plate.depths();
            plate.depth = plate.depth.clamp(deepest, highest);
        });
    }

    /// Whether the plate that was in hand last rides over a joint. `None` if there is no
    /// joint under it.
    pub fn rides(&self) -> Option<bool> {
        let plate = self.picked_plate()?;
        let can_ride = plate.ride.is_some() || self.armature.can_ride(self.flesh(), plate);
        can_ride.then_some(plate.ride.is_some())
    }

    /// Lets it ride over the joint, or fixes it to its bone. Finish with
    /// [`finish_dial`](Self::finish_dial).
    pub fn ride(&mut self, rides: bool) {
        self.tune(|plate| plate.ride = rides.then_some(RIDE));
    }

    /// What can be tuned about the plate that was drawn or pushed last.
    pub fn dials(&self) -> Vec<Dial> {
        let Some(plate) = self.picked_plate() else {
            return Vec::new();
        };
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        let thickest = plate.thickness.max(THICKEST);
        let mut dials = vec![
            dial("Thickness", plate.thickness, [0.001, thickest]),
            dial(
                if plate.is_rod { "Arch" } else { "Dome" },
                plate.dome,
                [-1.0, 1.0],
            ),
            dial("Swollen skin", plate.swell, [0.0, Plate::FULLEST]),
            dial(FLOPPY, plate.loose, [0.0, 1.0]),
        ];
        if let Some(ride) = plate.ride {
            dials.push(dial("Goes with the joint", ride, [0.0, 1.0]));
            dials.push(dial("Sinks in the bend", plate.sink, Plate::SINKS));
        }
        if !plate.stretches {
            dials.insert(1, dial("Torn skin", plate.raw, [0.0, 1.0]));
        }
        dials
    }

    /// Turns a dial. Finish with [`finish_dial`](Self::finish_dial).
    pub fn set_dial(&mut self, index: usize, value: f32) {
        let dials = self.dials();
        let Some(dial) = dials.get(index) else {
            return;
        };
        self.tune(|plate| match &*dial.label {
            "Thickness" => plate.thickness = value.max(0.001),
            "Torn skin" => plate.raw = value.clamp(0.0, 1.0),
            "Dome" | "Arch" => plate.dome = value.clamp(-1.0, 1.0),
            "Goes with the joint" => plate.ride = Some(value.clamp(0.0, 1.0)),
            "Sinks in the bend" => plate.sink = value,
            "Swollen skin" => plate.swell = value.clamp(0.0, Plate::FULLEST),
            _ => plate.loose = value.clamp(0.0, 1.0),
        });
    }

    /// Makes what a dial did one step to undo.
    pub fn finish_dial(&mut self) {
        self.plate_release();
    }

    fn tune(&mut self, change: impl FnOnce(&mut Plate)) {
        let Some(mut plate) = self.picked_plate().cloned() else {
            return;
        };
        if !self.in_hand.has::<PlateGrab>() {
            self.take_hold(PlateGrab {
                before: self.body(),
                work: Work::Tune,
            });
        }
        change(&mut plate);
        self.set_plate(&plate);
    }

    /// The line that shows where a plate is being drawn.
    pub(super) fn sketch(&self) -> Option<&Strand> {
        self.sketch.as_ref()
    }

    pub(super) fn plate_named(&self, name: &str) -> Option<&Plate> {
        let mut plates = self.armature.plates().iter();
        plates.find(|plate| &*plate.name == name)
    }

    pub(super) fn set_plate(&mut self, plate: &Plate) {
        self.set_plates(vec![plate.clone()]);
    }

    /// Brings the body up to date with changed plates, and does the same on the other
    /// side.
    pub(super) fn set_plates(&mut self, plates: Vec<Plate>) {
        self.write_plates(plates, false);
    }

    /// The same, on top of what the drag that goes on did to the creature's file.
    pub(super) fn set_plates_too(&mut self, plates: Vec<Plate>) {
        self.write_plates(plates, true);
    }

    fn write_plates(&mut self, mut plates: Vec<Plate>, too: bool) {
        for i in 0..plates.len() {
            if let Some(twin) = self.twin_of_changed(&plates[i])
                && plates.iter().all(|plate| plate.name != twin.name)
            {
                plates.push(twin);
            }
        }
        if let Some(document) = &mut self.document {
            let is_set = if too {
                document.also(|document| document.set_plates(&plates))
            } else {
                document.set_plates(&plates)
            };
            if !is_set {
                return;
            }
            let Some(armature) = document.build().armature else {
                return;
            };
            self.armature = armature;
        } else {
            for plate in plates {
                if let Some(old) = self.armature.plate_mut(&plate.name) {
                    *old = plate;
                }
            }
        }
        self.repose();
    }

    /// Puts a new plate in the body under a name of its own.
    fn add_plate(&mut self, plate: Plate) -> Option<Arc<str>> {
        if let Some(document) = &mut self.document {
            document.cancel();
        }
        self.add_plate_too(plate)
    }

    /// The same, on top of what the drag that goes on did to the creature's file.
    pub(super) fn add_plate_too(&mut self, mut plate: Plate) -> Option<Arc<str>> {
        let (called, twin) = self.plate_and_twin(&plate);
        if let Some(document) = &mut self.document {
            let name = document.also(|document| document.add_plate(&plate, called))?;
            if let Some(twin) = twin {
                document.also(|document| document.add_plate(&twin, Called::TwinOf(&name)));
            }
            self.armature = document.build().armature?;
            return Some(name.into());
        }
        let kind = if plate.is_rod { "rod" } else { "plate" };
        plate.name = (1..)
            .map(|i| format!("{kind}{i}"))
            .find(|name| self.plate_named(name).is_none())?
            .into();
        let name = plate.name.clone();
        self.armature.add_plate(plate);
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;
    use crate::clawed_arm;
    use std::path::Path;

    fn camera(studio: &Studio) -> OrbitCamera {
        OrbitCamera::framing(studio.flesh().bounding_sphere())
    }

    /// Draws an oval around a point of the image, and lets go.
    fn oval(studio: &mut Studio, [x, y]: [f32; 2], [wide, high]: [f32; 2]) {
        let camera = camera(studio);
        let at = |i: usize| {
            let (sin, cos) = (i as f32 * 0.063).sin_cos();
            [x + wide * cos, y + high * sin]
        };
        assert!(studio.plate_draw(&camera, at(0)));
        (1..100).for_each(|i| studio.plate_drag(&camera, at(i)));
        studio.plate_release();
    }

    #[test]
    fn it_shows_what_letting_go_would_make() {
        let arm = clawed_arm();
        let mut studio = Studio::new(arm);
        let camera = camera(&studio);
        let eye = studio.flesh().bounding_sphere().0;
        let [x, y] = camera.locate(eye);
        let mut draw = |ribs: bool| {
            studio.draw_ribs(ribs);
            let mut press = None;
            // The first spot around the middle of the picture that is on the body.
            for i in 0..100 {
                let at = [x, y - 0.3 + 0.006 * i as f32];
                if studio.plate_near(&camera, at).is_none() && studio.plate_draw(&camera, at) {
                    press = Some(at);
                    break;
                }
            }
            let [x, y] = press.unwrap();
            let mut filled = Vec::new();
            for i in 1..=60 {
                let (sin, cos) = (i as f32 * 0.08).sin_cos();
                studio.plate_drag(&camera, [x + 0.03 * sin, y + 0.03 * (1.0 - cos)]);
                filled.push(!studio.plate_edge().is_empty());
            }
            studio.plate_release();
            assert!(studio.plate_edge().is_empty());
            (filled, studio.armature.plates().last().unwrap().is_rod)
        };
        let (filled, is_rod) = draw(false);
        assert!(!filled[1] && filled[59] && !is_rod);
        let (filled, is_rod) = draw(true);
        assert!(!filled[59] && is_rod);
    }

    fn push(studio: &mut Studio, at: [f32; 2], by: f32) {
        let camera = camera(studio);
        assert!(studio.plate_press(&camera, at));
        for i in 1..=10 {
            studio.plate_drag(&camera, [at[0], at[1] + by * i as f32 / 10.0]);
        }
        studio.plate_release();
    }

    fn demo() -> (Studio, [f32; 2]) {
        let arm = clawed_arm();
        let studio = Studio::new(arm);
        let shoulder = camera(&studio).locate(Vec3::new(-0.36, 0.14, -0.03));
        (studio, shoulder)
    }

    fn depths(studio: &Studio) -> Vec<f32> {
        let plates = studio.armature.plates().iter();
        plates.map(|plate| plate.depth).collect()
    }

    #[test]
    fn a_plate_can_be_drawn_pushed_and_cut_out_again() {
        let (mut studio, at) = demo();
        oval(&mut studio, at, [0.035, 0.03]);
        assert_eq!(depths(&studio), [1.5]);
        assert!(!studio.picked_plate().unwrap().is_rod);
        assert!(studio.scars().points().is_empty(), "the line is gone");
        push(&mut studio, at, -0.2);
        assert!((depths(&studio)[0] - (1.5 - 0.2 * PUSH)).abs() < 1e-3);
        // Under the skin it can still be felt. The skin that closed over it stretches.
        assert_eq!(studio.skin_stretches(), Some(true));
        push(&mut studio, at, 1.0);
        assert_eq!(depths(&studio), [Plate::HIGHEST]);
        let labels = |studio: &Studio| -> Vec<String> {
            studio.dials().into_iter().map(|dial| dial.label).collect()
        };
        assert!(!labels(&studio).contains(&"Torn skin".to_owned()));
        // Until it is told to tear.
        studio.stretch_skin(false);
        studio.finish_dial();
        assert_eq!(depths(&studio), [1.5]);
        assert_eq!(labels(&studio)[1], "Torn skin");
        // A dip in the middle of a drag closes nothing.
        let view = camera(&studio);
        assert!(studio.plate_press(&view, at));
        for y in [-0.2, 0.0, 0.01] {
            studio.plate_drag(&view, [at[0], at[1] + y]);
        }
        studio.plate_release();
        assert_eq!(studio.skin_stretches(), Some(false));

        for stretches in [true, true, false] {
            studio.undo();
            assert_eq!(studio.armature.plates()[0].stretches, stretches);
        }
        assert_eq!(depths(&studio), [1.5]);
        studio.undo();
        assert!(studio.armature.plates().is_empty());
        studio.redo();
        studio.set_dial(1, 0.5);
        studio.set_dial(1, 0.0);
        studio.finish_dial();
        assert_eq!(studio.picked_plate().unwrap().raw, 0.0);
        studio.undo();
        assert_eq!(studio.armature.plates()[0].raw, 1.0);

        let camera = camera(&studio);
        let plate = studio.plate_near(&camera, at).unwrap();
        assert!(studio.plate_delete(&plate));
        assert!(!studio.plate_delete(&plate));
        assert!(studio.armature.plates().is_empty());
        studio.undo();
        assert_eq!(studio.armature.plates().len(), 1);
    }

    #[test]
    fn a_dab_makes_nothing_and_a_line_makes_a_rod() {
        let (mut studio, at) = demo();
        oval(&mut studio, at, [0.001, 0.001]);
        assert!(studio.armature.plates().is_empty() && studio.changes.is_empty());
        let camera = camera(&studio);
        studio.plate_draw(&camera, [at[0] - 0.04, at[1] + 0.03]);
        for i in 0..40 {
            let along = i as f32 * 0.002 - 0.04;
            studio.plate_drag(&camera, [at[0] + along, at[1] - along * 0.8]);
        }
        studio.plate_release();
        assert!(studio.armature.plates()[0].is_rod);
    }

    #[test]
    fn a_scar_across_a_plate_marks_the_skin_and_the_plate() {
        let (mut studio, at) = demo();
        oval(&mut studio, at, [0.03, 0.03]);
        let camera = camera(&studio);
        let ray = |i: usize| camera.ray(at[0] - 0.06 + i as f32 * 0.001, at[1]);
        assert!(studio.press(camera.eye(), ray(0)));
        (1..120).for_each(|i| studio.drag(camera.eye(), ray(i)));
        studio.release();
        let marks = |studio: &Studio| -> Vec<bool> {
            studio.strands[0].iter().map(Strand::on_plate).collect()
        };
        assert_eq!(marks(&studio), [false, true, false]);
        assert!(studio.plate_delete("plate1"));
        assert_eq!(
            studio
                .scars()
                .chunks()
                .iter()
                .filter(|c| c.on_plate)
                .count(),
            0
        );
        studio.undo();
        assert_eq!(marks(&studio), [false, true, false]);
    }

    fn reopen(path: &Path) -> Studio {
        Studio::open(Document::open(path).unwrap()).unwrap()
    }

    #[test]
    fn plates_and_their_gouges_are_there_after_reopening() {
        let folder = std::env::temp_dir().join(format!("flesh-plates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("ball.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        // On a ball of clay with nothing on it yet, and on the limb it grows.
        oval(&mut studio, [0.0, 0.0], [0.1, 0.1]);
        let camera = camera(&studio);
        let ray = |i: usize| camera.ray(-0.05 + i as f32 * 0.002, 0.0);
        assert!(studio.press(camera.eye(), ray(0)));
        (1..50).for_each(|i| studio.drag(camera.eye(), ray(i)));
        studio.release();
        push(&mut studio, [0.0, 0.05], -0.04);

        let assert_same = |a: &Studio, b: &Studio| {
            let (a, b) = (a.flesh().plates(), b.flesh().plates());
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().zip(b) {
                assert_eq!(a.name, b.name);
                assert!(a.origin.distance(b.origin) < 3e-4);
                assert!((a.peel - b.peel).abs() < 1e-5);
            }
        };
        studio.save().unwrap();
        let again = reopen(&path);
        assert_same(&studio, &again);
        assert!(again.scars().chunks().iter().all(|chunk| chunk.on_plate));
        assert!(again.scars().points().len() > 3);

        studio.undo();
        studio.undo();
        studio.undo();
        studio.save().unwrap();
        assert!(reopen(&path).flesh().plates().is_empty());
        for _ in 0..3 {
            studio.redo();
        }
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));
        studio.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("plate plate1 {"), "{text}");
    }

    #[test]
    fn joints_without_a_file_keep_their_plates() {
        let arm = clawed_arm();
        let mut studio = Studio::new(arm);
        let at = camera(&studio).locate(Vec3::new(-0.36, 0.14, -0.03));
        oval(&mut studio, at, [0.03, 0.03]);
        let joint = studio.armature.find("index.tip").unwrap();
        let handle = studio.handles().iter().position(|h| h.joint == joint);
        assert!(studio.delete(handle.unwrap()));
        assert_eq!(studio.flesh().plates().len(), 1);
    }

    #[test]
    fn a_plate_stays_put_when_its_limb_gets_a_muscle() {
        let folder = std::env::temp_dir().join(format!("flesh-muscled-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("arm.flesh");
        std::fs::write(
            &path,
            "creature arm { anatomy { bone limb {
                points = [(0, 0, 0), (0.4, 0, 0), (0.5, 0.3, 0)]
                radius = 0.06
            } } }",
        )
        .unwrap();
        let mut studio = reopen(&path);
        let camera = camera(&studio);
        let at = |x: f32| camera.locate(Vec3::new(x, 0.0, 0.0));
        oval(&mut studio, at(0.28), [0.02, 0.02]);
        let origin = |studio: &Studio, i: usize| studio.flesh().plates()[i].origin;
        let first = origin(&studio, 0);
        let end = studio.handle_named("limb.1").unwrap();
        studio.set_limb_muscle(end, 1.25);
        studio.release_muscle();
        assert!(studio.flesh().parts().iter().any(|part| part.is_muscle));
        // It rides on the skin, which is a little thinner there now.
        assert!(origin(&studio, 0).distance(first) < 0.01);
        // One on each half of the bone that the muscle divided.
        for x in [0.1, 0.36] {
            let hit = studio
                .flesh()
                .raycast(camera.eye(), camera.ray(at(x)[0], at(x)[1]));
            oval(&mut studio, at(x), [0.02, 0.02]);
            let last = studio.flesh().plates().last().unwrap();
            assert!(last.center.distance(hit.unwrap()) < 0.04, "{x}");
        }
        assert_eq!(studio.flesh().plates().len(), 3);
        studio.save().unwrap();
        let again = reopen(&path);
        for i in 0..3 {
            assert!(origin(&again, i).distance(origin(&studio, i)) < 5e-4);
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
