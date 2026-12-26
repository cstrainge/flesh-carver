//! Rows of the same thing along a line: armor, ribs, spines, teeth.

use std::sync::Arc;

use flesh_creature::{LimbCopy, New, Slide, Twin};
use flesh_kernel::{Field, Joints, Pattern, Plate, Pose, Scar, Side, Spacing, Vec3};

use super::{
    Body, Dial, Studio,
    group::Part,
    limbs::seat,
    own_points,
    select::{SHAKE, length, minus, plus},
};
use crate::OrbitCamera;

/// How much of a new row's plates lies over the next, and how much room is between other
/// things, compared with how long they are.
const OVERLAP: f32 = 0.3;
const GAP: f32 = 1.2;
/// How far beside the body the pointer still leads a row, compared with the body.
const BESIDE: f32 = 0.1;

/// A row in the hand, or the last one, while its dials still work.
pub(super) struct Row {
    before: Body,
    pose: Pose,
    strokes: Vec<Vec<Scar>>,
    base: Base,
    line: flesh_kernel::Row,
    spacing: Spacing,
    /// The body without plates, and without the limb that is repeated.
    skin: Field,
    /// The line stays in the middle of the body.
    in_middle: bool,
    from: [f32; 2],
    hold: [f32; 2],
    has_moved: bool,
    /// The parts it was made of when it was let go, and how many steps there were to undo.
    made: Option<(Vec<Part>, usize)>,
    /// Whether a dial is changing it.
    is_tuned: bool,
}

/// What is repeated.
enum Base {
    Plate(Box<Plate>, Box<Pattern>),
    /// The first joint of a limb, and where that comes out of the skin.
    Limb(Arc<str>, Vec3),
}

impl Studio {
    /// Whether the next drag with Select pulls out a row.
    pub fn pulls_row(&self) -> bool {
        self.pulls_row
    }

    pub fn pull_row(&mut self, pulls: bool) {
        self.pulls_row = pulls;
    }

    /// Starts a row from the limb whose first joint this is, or else from the plate that is
    /// selected. `is_on_limb` tells whether that joint is under the pointer. Returns false
    /// if there is nothing to repeat.
    pub fn row_press(
        &mut self,
        limb: Option<usize>,
        is_on_limb: bool,
        camera: &OrbitCamera,
        at: [f32; 2],
    ) -> bool {
        self.pulls_row = false;
        let mut bones = self.armature.clone();
        let limb = limb.filter(|limb| self.starts_limb(*limb));
        let (base, start, size, skin);
        // Taken by itself, it keeps its distance from the pointer.
        let is_on_it;
        if let Some(limb) = limb {
            let joint = self.handles[limb].joint;
            if !bones.remove(joint) {
                return false;
            }
            let pose = self.pose.carried(&self.armature, &bones);
            let Ok(rest) = bones.compile_posed(&pose) else {
                return false;
            };
            skin = rest.bare();
            start = self.way_out(limb, &skin);
            is_on_it = is_on_limb;
            size = 2.0 * self.armature.joint_at_rest(joint).radius;
            base = Base::Limb(self.handle_name(limb).into(), start);
        } else {
            let Some(plate) = self.picked().and_then(|name| self.plate_named(name)) else {
                return false;
            };
            let under = self.plate_near(camera, at);
            is_on_it = under.is_some_and(|name| *name == *plate.name);
            let Some(pattern) = Pattern::of(&self.armature, &self.flesh, plate) else {
                return false;
            };
            skin = self.flesh.bare();
            start = pattern.middle();
            size = pattern.extent(pattern.ways(&skin)[0]);
            base = Base::Plate(Box::new(plate.clone()), Box::new(pattern));
        }
        let middle = self.armature.middle();
        let overlaps = matches!(&base, Base::Plate(plate, _) if !plate.is_rod);
        // Spines are thin themselves, and a plate takes up much of what it lies on.
        let thin = match &base {
            Base::Plate(..) => 0.7 * size,
            Base::Limb(..) => 5.0 * size,
        };
        self.row = Some(Row {
            before: self.body(),
            pose: self.pose.clone(),
            strokes: self.strokes.clone(),
            base,
            line: flesh_kernel::Row::new(start, size / 8.0).thin_below(thin),
            spacing: Spacing {
                length: size,
                overlap: if overlaps { OVERLAP } else { -GAP },
                end: 1.0,
            },
            in_middle: self.mirror && (start.x - middle).abs() < 0.02 * size,
            from: at,
            hold: match is_on_it {
                true => minus(camera.locate(skin.in_pose(start)), at),
                false => [0.0; 2],
            },
            skin,
            has_moved: false,
            made: None,
            is_tuned: false,
        });
        true
    }

    /// Leads the row to a point of the image. Going back makes it shorter.
    pub fn row_drag(&mut self, camera: &OrbitCamera, at: [f32; 2]) {
        let Some(mut row) = self.row.take() else {
            return;
        };
        row.has_moved |= length(minus(at, row.from)) > SHAKE;
        let [x, y] = plus(at, row.hold);
        let hit = || {
            let last = row.skin.in_pose(row.line.end());
            skin_beside(&row.skin, camera.eye(), camera.ray(x, y), last)
        };
        if row.has_moved
            && row.made.is_none()
            && let Some(hit) = hit()
        {
            let mut to = row.skin.at_rest(hit);
            if row.in_middle {
                to.x = row.before.armature.middle();
            }
            row.line.draw(&row.skin, to);
            row.measure();
            self.lay_row(&row);
        }
        self.row = Some(row);
    }

    /// Whether what is selected can be repeated: a plate, or the limb that this joint starts.
    pub fn can_row(&self, joint: Option<usize>) -> bool {
        self.picked().is_some() || joint.is_some_and(|joint| self.starts_limb(joint))
    }

    /// Whether the dials are for the row that was pulled out last.
    pub fn tunes_row(&self) -> bool {
        self.row.as_ref().is_some_and(|row| self.can_tune(row))
    }

    /// Lets go of the row. All of it is one step to undo, and is selected.
    pub fn row_release(&mut self) {
        if let Some(row) = self.row.take_if(|row| row.made.is_none()) {
            self.keep_row(row);
        }
    }

    /// The dials of the row that was pulled out last, as long as nothing else was done.
    pub fn row_dials(&self) -> Vec<Dial> {
        let Some(row) = self.row.as_ref().filter(|row| self.can_tune(row)) else {
            return Vec::new();
        };
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        let spacing = match row.overlaps() {
            true => dial("Overlap", row.spacing.overlap, [-1.0, 0.7]),
            false => dial("Gap", -row.spacing.overlap, [0.0, 15.0]),
        };
        vec![spacing, dial("Last size", row.spacing.end, [0.1, 2.0])]
    }

    pub fn set_row_dial(&mut self, index: usize, value: f32) {
        let Some(mut row) = self.row.take() else {
            return;
        };
        if self.can_tune(&row) {
            let old = row.spacing;
            match index {
                0 if row.overlaps() => row.spacing.overlap = value,
                0 => row.spacing.overlap = -value,
                _ => row.spacing.end = value,
            }
            // One alone is not a row.
            if row.line.spots(&row.skin, row.spacing).len() < 2 {
                row.spacing = old;
            } else {
                if row.made.take().is_some() {
                    self.undo();
                    self.undone.clear();
                }
                row.is_tuned = true;
                self.lay_row(&row);
            }
        }
        self.row = Some(row);
    }

    /// Keeps what the dials did. The row is still one step to undo.
    pub fn finish_row_dial(&mut self) {
        if let Some(row) = self.row.take_if(|row| row.is_tuned) {
            self.keep_row(row);
        }
    }

    fn can_tune(&self, row: &Row) -> bool {
        let is_last = |(parts, changes): &(Vec<Part>, usize)| {
            *parts == self.group && *changes == self.changes.len()
        };
        row.is_tuned || row.made.as_ref().is_some_and(is_last)
    }

    /// Puts the row on the body as it was before. Returns its parts, or nothing if there is
    /// no room for two.
    fn lay_row(&mut self, row: &Row) -> Vec<Part> {
        if let Some(document) = &mut self.document {
            document.cancel();
        }
        self.set_body(row.before.clone());
        let parts = match &row.base {
            Base::Plate(..) => self.lay_plates(row),
            Base::Limb(limb, start) => self.lay_limbs(row, limb, *start),
        };
        let built = self.document.as_ref().map(|document| document.build());
        if let Some(built) = built.filter(|_| parts.is_some()) {
            let points = own_points(&built);
            if let Some(armature) = built.armature {
                self.set_body(Body {
                    armature,
                    points,
                    joints: Joints::default(),
                });
            }
        }
        self.pose = row.pose.carried(&row.before.armature, &self.armature);
        self.repose();
        parts.unwrap_or_default()
    }

    fn keep_row(&mut self, mut row: Row) {
        let parts = self.lay_row(&row);
        if parts.is_empty() {
            return;
        }
        if let Some(document) = &mut self.document {
            document.release();
        }
        self.remember_bones(row.before.clone(), row.pose.clone(), row.strokes.clone());
        self.deselect();
        self.group = parts.clone();
        row.made = Some((parts, self.changes.len()));
        row.is_tuned = false;
        self.row = Some(row);
    }

    fn lay_plates(&mut self, row: &Row) -> Option<Vec<Part>> {
        let plates = row.plates();
        let [first, copies @ ..] = &*plates else {
            return None;
        };
        if copies.is_empty() {
            return None;
        }
        let mut changed = vec![first.clone()];
        changed.extend(self.twin_of_changed(first));
        let twins: Vec<_> = copies.iter().map(|p| self.plate_and_twin(p).1).collect();
        let mut names = vec![first.name.clone()];
        if let Some(document) = &mut self.document {
            document.set_plates(&changed);
            let parts = copies.iter().zip(&twins).map(|(plate, twin)| {
                let twin = twin.as_ref();
                let side = twin.map(|_| self.side_of(plate));
                (New::Plate(plate), side.zip(twin.map(Twin::Plate)))
            });
            let parts: Vec<_> = parts.collect();
            let document = self.document.as_mut()?;
            let added = document.also(|document| document.add_all(&parts))?;
            names.extend(added.into_iter().map(Arc::from));
        } else {
            *self.armature.plate_mut(&first.name)? = first.clone();
            for plate in copies {
                names.extend(self.add_plate_too(plate.clone()));
            }
        }
        Some(names.into_iter().map(Part::Plate).collect())
    }

    fn lay_limbs(&mut self, row: &Row, limb: &Arc<str>, start: Vec3) -> Option<Vec<Part>> {
        let spots = row.line.spots(&row.skin, row.spacing);
        let [first, copies @ ..] = &*spots else {
            return None;
        };
        let middle = self.armature.middle();
        let seats = copies.iter().map(|spot| {
            let (home, along) = seat(&row.before.armature, &row.skin, spot.at)?;
            let twin = self.armature.twin(&home).unwrap_or_else(|| home.clone());
            let off = spot.at.x - middle;
            let has_twin = self.mirror && (twin != home || off.abs() > 1e-3);
            let side = Side::of(&home).unwrap_or(Side::at(off));
            Some((home, along, has_twin.then_some((side, twin))))
        });
        let seats = seats.collect::<Option<Vec<_>>>()?;
        let parts = copies
            .iter()
            .zip(&seats)
            .map(|(spot, (home, along, twin))| {
                let slide = Slide {
                    limb,
                    home,
                    along: *along,
                    from: start,
                    to: spot.at,
                    turn: (spot.turn * first.turn.inverse()).normalize(),
                };
                let copy = New::Limb(LimbCopy {
                    slide,
                    size: spot.size,
                });
                let twin = twin.as_ref();
                (copy, twin.map(|(side, home)| (*side, Twin::LimbOn(home))))
            });
        let parts: Vec<_> = parts.collect();
        if parts.is_empty() {
            return None;
        }
        let names = self.document.as_mut()?.add_all(&parts)?;
        let names = names.iter().map(|name| format!("{name}.0").into());
        let all = [limb.clone()].into_iter().chain(names);
        Some(all.map(Part::Joint).collect())
    }
}

impl Row {
    /// Whether its parts lie on each other like shingles.
    fn overlaps(&self) -> bool {
        matches!(&self.base, Base::Plate(plate, _) if !plate.is_rod)
    }

    /// Finds how long a plate is in the direction that the row takes.
    fn measure(&mut self) {
        if let Base::Plate(_, pattern) = &self.base
            && let Some(first) = self.line.spots(&self.skin, self.spacing).first()
        {
            self.spacing.length = pattern.extent(first.turn * Vec3::Y);
        }
    }

    /// The plates of the row. The first is the one it is made from.
    fn plates(&self) -> Vec<Plate> {
        let Base::Plate(plate, pattern) = &self.base else {
            return Vec::new();
        };
        let spots = self.line.spots(&self.skin, self.spacing);
        let Some(first) = spots.first() else {
            return Vec::new();
        };
        let lift = match self.overlaps() {
            true => self.spacing.lift(plate.thickness),
            false => 0.0,
        };
        let laid = spots.iter().map(|spot| {
            let pattern = pattern.repeated(first, spot, lift);
            pattern.laid(&self.before.armature, &self.skin)
        });
        laid.flatten().collect()
    }
}

/// Where a ray meets the skin, or where it passes close beside it, whichever is nearer to
/// the end of the row. The pointer is often off the edge of a thin limb, and then what lies
/// behind that is not what is meant.
fn skin_beside(skin: &Field, eye: Vec3, ray: Vec3, last: Vec3) -> Option<Vec3> {
    let (center, radius) = skin.bounding_sphere();
    let middle = (center - eye).dot(ray);
    let hit = skin.raycast(eye, ray);
    let far = hit.map_or(middle + radius, |hit| hit.distance(eye));
    let mut places: Vec<(f32, Vec3)> = hit.map(|hit| (0.0, hit)).into_iter().collect();
    let mut t = (middle - radius).max(0.0);
    let mut before = [f32::INFINITY; 2];
    let mut p = eye;
    while t < far {
        let next = eye + ray * t;
        let away = skin.distance(next).value;
        // It came closer and now goes away again.
        if before[1] < before[0] && before[1] <= away && before[1] < BESIDE * radius {
            places.push((before[1], p));
        }
        (before, p) = ([before[1], away], next);
        t += (0.5 * away).max(1e-3 * radius);
    }
    let detour = |(away, p): &(f32, Vec3)| 2.0 * away + p.distance(last);
    let nearest = places
        .into_iter()
        .min_by(|a, b| detour(a).total_cmp(&detour(b)));
    nearest.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::{Armature, Bone, Joint, mirrored};

    use super::*;

    const BEAST: &str = "creature beast { anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
            radius = 0.12
        }
        bone arm_left {
            parent = body.points[1.5]
            points = [(0.1, 0, 0), (0.3, 0, 0), (0.6, 0, 0)]
            radius = 0.04
        }
        bone arm_right {
            parent = body.points[1.5]
            points = [(-0.1, 0, 0), (-0.3, 0, 0), (-0.6, 0, 0)]
            radius = 0.04
        }
        bone spine {
            parent = body.points[0.2]
            points = [(0, 0, 0.1), (0, 0, 0.2)]
            radius = [0.02, 0.004]
            softness = 0.01
        }
        bone barb_left {
            parent = arm_left.points[0.5]
            points = [(0, 0, 0.03), (0, 0.02, 0.09)]
            radius = [0.01, 0.002]
        }
        bone barb_right {
            parent = arm_right.points[0.5]
            points = [(0, 0, 0.03), (0, 0.02, 0.09)]
            radius = [0.01, 0.002]
        }
        plate shield {
            parent = body.points[0.3]
            outline = [(-0.05, -0.05, 0.12), (0.05, -0.05, 0.12), (0.05, 0.05, 0.12), (-0.05, 0.05, 0.12)]
            thickness = 0.005
        }
    } }";

    fn beast(test: &str) -> Studio {
        let name = format!("flesh-rows-{test}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        std::fs::write(&path, BEAST).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        studio
    }

    fn camera(studio: &Studio) -> OrbitCamera {
        OrbitCamera::framing(studio.flesh().bounding_sphere())
    }

    /// Drags a row from what is selected to a place on the skin.
    fn pull(studio: &mut Studio, limb: Option<&str>, from: Vec3, to: Vec3) {
        let camera = camera(studio);
        let limb = limb.map(|name| studio.handle_named(name).unwrap());
        let [a, b] = [from, to].map(|p| camera.locate(p));
        assert!(studio.can_row(limb));
        assert!(studio.row_press(limb, false, &camera, a));
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let at = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            studio.row_drag(&camera, at);
        }
        studio.row_release();
    }

    fn place(studio: &Studio, name: &str) -> Vec3 {
        let joint = studio.armature.find(name).expect(name);
        studio.armature.joint_at_rest(joint).position
    }

    #[test]
    fn a_shield_becomes_a_row_of_shingles_that_is_one_step() {
        let mut studio = beast("shield");
        let text = studio.document.as_ref().unwrap().text();
        studio.picked = Some("shield".into());
        let start = Vec3::new(0.0, 0.12, 0.12);
        pull(&mut studio, None, start, Vec3::new(0.0, 0.6, 0.12));
        let count = studio.armature.plates().len();
        assert!((5..=9).contains(&count), "{count}");
        assert_eq!(studio.group().len(), count);
        // All in the middle, and all leaning the same way.
        for plate in studio.armature.plates() {
            assert!(
                plate.twin(&studio.armature).is_none() && plate.lift.length() > 0.05,
                "{plate:?}"
            );
        }

        assert!(studio.tunes_row());
        studio.set_row_dial(1, 0.4);
        studio.set_row_dial(0, 0.0);
        studio.finish_row_dial();
        let fewer = studio.armature.plates().len();
        assert!((2..count + 3).contains(&fewer));
        assert!(studio.tunes_row());
        assert_eq!(studio.changes.len(), 1);

        studio.undo();
        assert!(!studio.tunes_row());
        assert_eq!(studio.document.as_ref().unwrap().text(), text);
        assert_eq!(studio.armature.plates().len(), 1);
        studio.redo();
        assert_eq!(studio.armature.plates().len(), fewer);
    }

    #[test]
    fn a_spine_becomes_a_crest_that_gets_smaller() {
        let mut studio = beast("crest");
        let start = Vec3::new(0.0, 0.08, 0.12);
        let end = Vec3::new(0.0, 0.6, 0.12);
        pull(&mut studio, Some("spine.0"), start, end);
        studio.set_row_dial(1, 0.3);
        studio.finish_row_dial();
        let names: Vec<Arc<str>> = studio
            .group
            .iter()
            .map(|part| match part {
                Part::Joint(name) => name.clone(),
                part => panic!("{part:?}"),
            })
            .collect();
        assert!(names.len() > 3, "{names:?}");
        let sizes = names.iter().map(|name| {
            let [base, tip] =
                [name.to_string(), name.replace(".0", ".1")].map(|n| place(&studio, &n));
            assert!(
                base.x.abs() < 1e-3 && (tip - base).normalize().z > 0.9,
                "{name} {base} {tip}"
            );
            tip.distance(base)
        });
        let sizes: Vec<f32> = sizes.collect();
        assert!(sizes.is_sorted_by(|a, b| a > b), "{sizes:?}");
        assert!((sizes[0] - 0.1).abs() < 1e-3);
        // No twins for what is in the middle.
        let text = studio.document.as_ref().unwrap().text();
        assert!(!text.contains("limb_left"), "{text}");
    }

    #[test]
    fn barbs_on_one_arm_grow_on_the_other_too() {
        let mut studio = beast("barbs");
        let start = Vec3::new(0.2, 0.6, 0.04);
        pull(
            &mut studio,
            Some("barb_left.0"),
            start,
            Vec3::new(0.58, 0.6, 0.04),
        );
        let names: Vec<_> = studio.group.iter().skip(1).cloned().collect();
        assert!(names.len() > 2, "{names:?}");
        for part in names {
            let Part::Joint(name) = part else { panic!() };
            for name in [name.to_string(), name.replace(".0", ".1")] {
                let [left, right] =
                    [name.clone(), name.replace("_left", "_right")].map(|n| place(&studio, &n));
                assert!(name.contains("_left"), "{name}");
                assert!(
                    mirrored(left).distance(right) < 1e-3,
                    "{name} {left} {right}"
                );
            }
        }
    }

    #[test]
    fn spines_stay_under_a_thin_arm_when_the_pointer_shakes() {
        let mut studio = beast("shaky");
        studio.set_mirror(false);
        let camera = camera(&studio);
        let limb = studio.handle_named("barb_left.0").unwrap();
        // The barb stands out of the front, which is what the camera sees, and the pointer
        // goes along the lower edge of the arm and off it.
        let from = camera.locate(Vec3::new(0.2, 0.6, 0.04));
        assert!(studio.row_press(Some(limb), true, &camera, from));
        for i in 1..=40 {
            let x = 0.2 + 0.36 * i as f32 / 40.0;
            let y = 0.6 - 0.035 + 0.02 * (i as f32).sin();
            studio.row_drag(&camera, camera.locate(Vec3::new(x, y, 0.0)));
        }
        studio.row_release();
        let names: Vec<Arc<str>> = studio
            .group
            .iter()
            .map(|part| match part {
                Part::Joint(name) => name.clone(),
                part => panic!("{part:?}"),
            })
            .collect();
        assert!((6..=12).contains(&names.len()), "{names:?}");
        let lean = |name: &str| place(&studio, &name.replace(".0", ".1")) - place(&studio, name);
        let first = lean(&names[0]);
        for pair in names.windows(2) {
            let [a, b] = [&pair[0], &pair[1]].map(|name| place(&studio, name));
            assert!((0.02..0.06).contains(&(b.x - a.x)), "{a} {b}");
            assert!(
                lean(&pair[1]).angle_between(first) < 0.05,
                "{}",
                lean(&pair[1])
            );
        }
    }

    #[test]
    fn off_the_edge_of_a_leg_it_does_not_jump_to_the_one_behind() {
        let joint = |x: f32, y: f32, r| Joint::new(Vec3::new(x, y, 0.0), r, 0.0);
        let mut body = Armature::new("hips", joint(0.0, 0.0, 0.05));
        for (x, r) in [(-0.2, 0.03), (0.2, 0.05)] {
            let bone = Bone::default;
            let hip = body.grow(Armature::ROOT, format!("hip{x}"), joint(x, 0.0, r), bone());
            body.grow(hip, format!("foot{x}"), joint(x, -0.6, r), bone());
        }
        let skin = body.compile().unwrap();
        // Past the front edge of the thin leg, there is still the thick one behind it.
        let eye = Vec3::new(-2.0, -0.3, 0.04);
        let last = Vec3::new(-0.2, -0.28, 0.03);
        let place = skin_beside(&skin, eye, Vec3::X, last).unwrap();
        assert!((place.x + 0.2).abs() < 0.02, "{place}");
        // Someone who is on the thick one stays there.
        let last = Vec3::new(0.17, -0.28, 0.04);
        let place = skin_beside(&skin, eye, Vec3::X, last).unwrap();
        assert!((place.x - 0.17).abs() < 0.02, "{place}");
    }
}
