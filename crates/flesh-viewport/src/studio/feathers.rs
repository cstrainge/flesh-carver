//! Rows of feathers that the artist pulls out of a limb.

use std::borrow::Cow;

use flesh_kernel::{Feather, Field, MOST_FEATHERS, Quill, Scar, Vec2, Vec3};
use rayon::prelude::*;

use super::{
    Studio,
    locks::{Grab, HairWay, Which, seed},
};
use crate::{Dial, Lock, OrbitCamera, hair::evenly};

/// How many places along a row are held by the limb.
const HOLDS: usize = 12;
/// How wide a new feather is from its shaft to its edge, compared with its length, and how
/// much of that is between it and the next.
const SLIM: f32 = 0.11;
const APART: f32 = 0.8;
/// How far the last feather of a new row turns toward the end of the limb.
const FAN: f32 = 0.65;
/// The widest and the longest, relative to the size of the creature, and the most in a row that
/// a slider gives.
const WIDEST: f32 = 0.2;
const LONGEST: f32 = 1.5;
const MANY: f32 = 80.0;

/// What the next row is like.
#[derive(Clone, Copy)]
pub(super) struct Plumage {
    pub slim: f32,
    pub zipped: f32,
}

impl Default for Plumage {
    fn default() -> Self {
        Self {
            slim: SLIM,
            zipped: 0.9,
        }
    }
}

/// A row that is being pulled out.
pub(super) struct Pulling {
    from: Vec3,
    /// Along the limb, on its skin, and which way that goes at its end.
    line: Vec<Vec3>,
    end: Vec3,
    pub row: Vec<Scar>,
}

impl Studio {
    /// Whether a drag pulls rows of feathers.
    pub fn pulls_feathers(&self) -> bool {
        self.hair.way == HairWay::Feathers
    }

    /// All that grows out of the skin, where it is in this pose: locks of hair, and then
    /// feathers.
    pub fn all_hair(&self) -> Cow<'_, [Lock]> {
        let (locks, plumes) = (self.locks_of_hair(), &self.hair.plumes);
        match plumes.is_empty() {
            true => locks.into(),
            false => [locks, plumes].concat().into(),
        }
    }

    /// Brings all feathers up to date with the body and the strokes.
    pub(super) fn preen(&mut self) {
        let strokes = self.strokes.iter().enumerate();
        let rows = strokes.flat_map(|(i, stroke)| {
            let rows = stroke.iter().enumerate();
            rows.filter(|(_, scar)| scar.row().is_some())
                .map(move |(side, _)| (i, side))
        });
        let rows: Vec<Which> = rows.collect();
        let (flesh, strokes) = (self.flesh(), &self.strokes);
        let shown = rows.par_iter().map(|which| {
            let row = &strokes[which.0][which.1];
            (*which, hung_feathers(flesh, row, *which))
        });
        let shown: Vec<(Which, Vec<Lock>)> = shown.collect();
        self.hair.plume_of.clear();
        self.hair.plumes.clear();
        for (which, feathers) in shown {
            let count = feathers.len();
            self.hair.plume_of.extend(std::iter::repeat_n(which, count));
            self.hair.plumes.extend(feathers);
        }
    }

    /// Takes hold of the first or the last feather of the picked row, or starts to pull a new
    /// row out of a limb. Returns false if there is neither.
    pub(super) fn feathers_press(
        &mut self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> bool {
        if let Some(end) = self.lock_dot_near(camera, at, reach)
            && let Some(row) = self.picked_lock()
        {
            let row = row.plumes(self.flesh());
            let ends = [row.first(), row.last()].map(|feather| feather.copied());
            if let [Some(first), Some(last)] = ends {
                self.hair.grab = Some(Grab::Feather(end, [first, last]));
                return true;
            }
        }
        let pulling = self.pulling_from(camera, at);
        let is_there = pulling.is_some();
        self.hair.grab = pulling.map(|pulling| Grab::Feathers(Box::new(pulling)));
        is_there
    }

    fn pulling_from(&self, camera: &OrbitCamera, at: [f32; 2]) -> Option<Pulling> {
        let from = self
            .flesh()
            .raycast(camera.eye(), camera.ray(at[0], at[1]))?;
        if self.flesh().is_hard_at(from) {
            return None;
        }
        // Any chain of bones will do, so that a back can have a crest.
        let handle = self.handle_under(camera.eye(), camera.ray(at[0], at[1]), false)?;
        let (limb, _) = self.handle_name(handle).rsplit_once('.')?;
        let first = self.armature.find(&format!("{limb}.0"))?;
        let bones: Vec<Vec3> = self.limb_line(first).into_iter().map(|(_, p)| p).collect();
        let before_last = bones.len().checked_sub(2)?;
        // The side of the limb that the pointer is on, all along it.
        let nearest = bones.windows(2).map(|bone| {
            let way = bone[1] - bone[0];
            let t = (from - bone[0]).dot(way) / way.length_squared().max(1e-12);
            bone[0] + way * t.clamp(0.0, 1.0)
        });
        let nearest = nearest.min_by(|a, b| a.distance(from).total_cmp(&b.distance(from)))?;
        let out = from - nearest;
        let line = evenly(&bones, HOLDS);
        let line = (0..HOLDS).map(|i| {
            let along = line[(i + 1).min(HOLDS - 1)] - line[i.saturating_sub(1)];
            let along = along.normalize_or(Vec3::Y);
            let out = out.reject_from_normalized(along);
            let out = out.normalize_or(along.any_orthonormal_vector());
            let mut p = line[i];
            for _ in 0..48 {
                let deep = -self.flesh().distance(p).value;
                if deep < 1e-4 {
                    break;
                }
                p += out * deep.max(1e-3 * self.size);
            }
            p
        });
        Some(Pulling {
            from,
            line: line.collect(),
            end: (bones[before_last + 1] - bones[before_last]).normalize_or(Vec3::Y),
            row: Vec::new(),
        })
    }

    pub(super) fn pull_feathers(
        &mut self,
        pulling: &mut Pulling,
        camera: &OrbitCamera,
        at: [f32; 2],
    ) {
        let way = beside(camera, at, pulling.from) - pulling.from;
        let long = way.length();
        pulling.row.clear();
        if long > 0.02 * self.size {
            let first = way / long;
            let last = first.lerp(pulling.end, FAN).normalize_or(first) * long;
            let toward = -camera.axes()[2];
            let flat = first.cross(pulling.end).normalize_or(toward);
            let flat = if flat.dot(toward) < 0.0 { -flat } else { flat };
            let width = self.hair.plumage.slim * long;
            let line = &pulling.line;
            let run: f32 = line.windows(2).map(|p| p[0].distance(p[1])).sum();
            let count = (run / (APART * width)).clamp(3.0, MANY) as u32;
            let ends = [way, last].map(|way| Quill { way, flat });
            let zipped = self.hair.plumage.zipped;
            let row = Scar::feathers(width, zipped, count, self.flesh(), line, ends);
            let row = row.map(|row| row.with_look(self.hair.look));
            pulling.row.extend(row);
            let twins = self.twin_scars(&pulling.row);
            pulling.row.extend(twins);
        }
        self.show_pulled(&pulling.row);
    }

    /// Shows a row that is not a stroke yet after those that are.
    fn show_pulled(&mut self, row: &[Scar]) {
        let stroke = self.strokes.len();
        let new = row.iter().enumerate();
        let new: Vec<Lock> = new
            .flat_map(|(side, row)| hung_feathers(self.flesh(), row, (stroke, side)))
            .collect();
        self.hair.plumes.truncate(self.hair.plume_of.len());
        self.hair.plumes.extend(new);
    }

    /// Lets the tip of the first or the last feather go where the pointer is.
    pub(super) fn turn_feather(
        &mut self,
        end: usize,
        ends: &[Feather; 2],
        camera: &OrbitCamera,
        at: [f32; 2],
    ) {
        let feather = ends[end];
        let tip = beside(camera, at, feather.root + feather.quill.way);
        let mut quills = ends.map(|feather| feather.quill);
        quills[end].way = tip - feather.root;
        if quills[end].way.length() > 0.02 * self.size {
            self.refan(quills);
        }
    }

    fn refan(&mut self, ends: [Quill; 2]) {
        let row = self.picked_lock();
        let row = row.and_then(|row| row.fanned(self.flesh(), ends));
        if let Some(row) = row {
            self.change_picked(row);
        }
    }

    /// The tips of the first and the last feather of the picked row.
    pub(super) fn feather_dots(&self) -> Vec<Vec3> {
        let row = self.picked_lock().map(|row| row.plumes(self.flesh()));
        let row = row.unwrap_or_default();
        let ends = [row.first(), row.last()].into_iter().flatten();
        ends.map(|feather| feather.root + feather.quill.way)
            .collect()
    }

    /// The outside of a row: along its first feather, its tips and back along the last.
    pub(super) fn feather_lines(&self, which: Which) -> Vec<Vec<Vec3>> {
        let row = self.strokes.get(which.0).and_then(|row| row.get(which.1));
        let row = row.map(|row| row.plumes(self.flesh())).unwrap_or_default();
        let (Some(first), Some(last)) = (row.first(), row.last()) else {
            return Vec::new();
        };
        let tips = row.iter().map(|feather| feather.root + feather.quill.way);
        let line = std::iter::once(first.root).chain(tips);
        vec![line.chain([last.root]).collect()]
    }

    /// The row with a feather at a place of the image.
    pub(super) fn feathers_near(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<Which> {
        let ([right, _, forward], eye) = (camera.axes(), camera.eye());
        let away = |p: Vec3| (p - eye).dot(forward);
        let skin = self.seen().raycast(eye, camera.ray(at[0], at[1]));
        let skin = skin.map_or(f32::INFINITY, away);
        let all = self.hair.plume_of.iter().zip(&self.hair.plumes);
        let seen = all.filter(|(which, _)| self.shows_lock(**which));
        let hits = seen.filter_map(|(which, feather)| {
            let links = feather.points().windows(2).filter_map(|link| {
                let [a, b] = [link[0].0, link[1].0].map(|p| Vec2::from(camera.locate(p)));
                let (from, way) = (Vec2::from(at) - a, b - a);
                let t = (from.dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0);
                let (p, wide) = (link[0].0.lerp(link[1].0, t), link[0].1);
                let edge = Vec2::from(camera.locate(p + right * wide));
                let edge = edge.distance(Vec2::from(camera.locate(p)));
                let is_hit = (from - way * t).length() < edge + 0.3 * reach;
                (is_hit && away(p) > 0.0 && away(p) < skin + wide).then(|| away(p))
            });
            Some((*which, links.min_by(f32::total_cmp)?))
        });
        let nearest = hits.min_by(|a, b| a.1.total_cmp(&b.1));
        nearest.map(|(which, _)| which)
    }

    /// Whether there is a feather at a place of the image.
    pub fn feather_under(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.feathers_near(camera, at, reach).is_some()
    }

    pub(super) fn feather_dials(&self) -> Vec<Dial> {
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        let Some((scar, row)) = self
            .picked_lock()
            .and_then(|scar| Some((scar, scar.row()?)))
        else {
            let plumage = self.hair.plumage;
            return vec![
                dial("Width", plumage.slim.sqrt(), [0.1, 1.0]),
                dial("Zipped", plumage.zipped, [0.0, 1.0]),
            ];
        };
        let ends = scar.plumes(self.flesh());
        let long = ends.first().map_or(0.0, |first| first.quill.way.length());
        let long = long / self.size;
        let wide = (scar.width() / (WIDEST * self.size)).sqrt();
        let zipped = scar.brush().map_or(1.0, |(_, zipped)| zipped);
        vec![
            dial("Width", wide, [0.05, wide.max(1.0)]),
            dial("Zipped", zipped, [0.0, 1.0]),
            dial(
                "How many",
                row.count as f32,
                [1.0, MANY.max(row.count as f32)],
            ),
            dial("Length", long, [0.02, long.max(LONGEST)]),
        ]
    }

    pub(super) fn set_feather_dial(&mut self, index: usize, value: f32) {
        let picked = self.picked_lock().filter(|scar| scar.row().is_some());
        let Some(scar) = picked.cloned() else {
            match index {
                0 => self.hair.plumage.slim = value.clamp(0.1, 1.0).powi(2),
                _ => self.hair.plumage.zipped = value.clamp(0.0, 1.0),
            }
            return;
        };
        let ends = scar.plumes(self.flesh());
        let long = ends.first().map_or(1.0, |first| first.quill.way.length());
        let tuned = match index {
            0 => {
                let width = WIDEST * self.size * value.max(0.05).powi(2);
                self.hair.plumage.slim = (width / long.max(1e-6)).clamp(0.01, 1.0);
                scar.with_width(width)
            }
            1 => {
                self.hair.plumage.zipped = value.clamp(0.0, 1.0);
                scar.with_brush(flesh_kernel::Brush::Feathers, value.clamp(0.0, 1.0))
            }
            2 => scar.with_count(value.round().max(1.0) as u32),
            _ => {
                let by = value.max(0.02) * self.size / long.max(1e-6);
                let row = scar.row().map(|row| {
                    row.each(|quill| Quill {
                        way: quill.way * by,
                        ..quill
                    })
                });
                row.map_or(scar.clone(), |row| scar.with_row(row))
            }
        };
        self.change_picked(tuned);
    }
}

/// Where the pointer is, as far from the camera as `p`.
fn beside(camera: &OrbitCamera, at: [f32; 2], p: Vec3) -> Vec3 {
    let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
    let forward = camera.axes()[2];
    eye + ray * ((p - eye).dot(forward) / ray.dot(forward))
}

/// Every feather of a row in the pose of `flesh`.
pub(crate) fn hung_feathers(flesh: &Field, row: &Scar, (stroke, side): Which) -> Vec<Lock> {
    let zipped = row.brush().map_or(1.0, |(_, zipped)| zipped);
    let feathers = row.plumes(flesh);
    // From the middle of the first one to that of the last.
    let middle = |feather: &Feather| feather.root + 0.5 * feather.quill.way;
    let next = match &feathers[..] {
        [first, .., last] => middle(last) - middle(first),
        _ => Vec3::ZERO,
    };
    let feathers = feathers.into_iter().enumerate();
    let first = seed(stroke, side).wrapping_mul(MOST_FEATHERS);
    feathers
        .map(|(i, feather)| {
            let seed = first.wrapping_add(i as u32);
            Lock::feather(&feather, next, zipped, row.look(), seed)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use flesh_kernel::{Follow, mirrored};

    use flesh_mesh::StripBone;

    use super::*;
    use crate::hair_strips::{feather_bones, strips};
    use crate::studio::sculpt::tests::beast;

    const REACH: f32 = 0.013;

    fn drag(studio: &mut Studio, camera: &OrbitCamera, from: Vec3, to: Vec3) {
        let [a, b] = [from, to].map(|p| Vec2::from(camera.locate(p)));
        assert!(studio.lock_press(camera, a.to_array(), REACH));
        for i in 1..=5 {
            studio.lock_drag(camera, a.lerp(b, i as f32 / 5.0).to_array());
        }
        studio.lock_release();
    }

    fn feathers(studio: &Studio) -> Vec<[Vec3; 2]> {
        let row = studio.strokes[0].iter();
        let all = row.flat_map(|row| row.plumes(&studio.flesh));
        all.map(|f| [f.root, f.root + f.quill.way]).collect()
    }

    /// A row down from the arm on the right of the image.
    fn winged(name: &str) -> (Studio, OrbitCamera, std::path::PathBuf, Vec3) {
        let (mut studio, camera, path) = beast(name);
        studio.set_hair_way(HairWay::Feathers);
        let arm = studio.handles().iter().map(|handle| handle.position);
        let arm = arm.max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        let from = arm * 0.8;
        drag(&mut studio, &camera, from, from - Vec3::Y * 0.3);
        (studio, camera, path, arm)
    }

    #[test]
    fn feathers_hide_with_the_limb_they_grow_on() {
        let (mut studio, camera, _, _) = winged("hidden-feathers");
        let row = feathers(&studio);
        let half = row.len() / 2;
        let middle = camera.locate(row[half / 2][0].lerp(row[half / 2][1], 0.7));
        let limb = |name: &str| studio.armature.find(name).unwrap();
        let [left, right] = ["limb_left.1", "limb_right.1"].map(limb);
        assert!(studio.feather_under(&camera, middle, REACH));
        let is_left = row[half / 2][0].x > 0.0;
        assert!(studio.isolate(&[if is_left { left } else { right }]));
        assert_eq!(studio.seen_hair().len(), half);
        assert!(studio.feather_under(&camera, middle, REACH));
        assert!(studio.isolate(&[if is_left { right } else { left }]));
        assert_eq!(studio.seen_hair().len(), half);
        assert!(!studio.feather_under(&camera, middle, REACH));
        studio.show_all();
        assert_eq!(studio.seen_hair().len(), row.len());
    }

    #[test]
    fn hair_and_feathers_turn_into_strips_that_fit_any_budget() {
        use flesh_mesh::Hold;

        let (mut studio, ..) = winged("strips");
        let flesh = studio.resting_flesh();
        let skin = |i: usize| {
            let angle = i as f32 * 2.4;
            let up = Vec3::new(angle.cos(), 0.0, angle.sin());
            flesh.settle(up * 0.1 + Vec3::Y * (0.05 - 0.0005 * i as f32))
        };
        for i in 0..200 {
            let root = skin(i);
            let run: Vec<_> = (0..5).map(|k| root * (1.0 + 0.3 * k as f32)).collect();
            let lock = Scar::lock(0.01, if i % 9 == 0 { 0.0 } else { 0.5 }, &flesh, &run);
            studio.strokes.push(vec![lock.unwrap()]);
        }
        let budgets = [900, 300, 90];
        let growth = strips(studio.armature(), &flesh, &studio.strokes, budgets, 256);
        assert_eq!(growth.pictures.len(), 3);
        for picture in &growth.pictures {
            assert_eq!(picture.pixels.len(), 256 * 256 * picture.channels);
        }
        let [hair, plumes] = &growth.strips[..] else {
            panic!("there are both");
        };
        for (mesh, budget) in hair.versions.iter().zip(budgets) {
            let count = mesh.quads.len();
            assert!(count <= budget && count > budget / 3, "{count} of {budget}");
        }
        for (all, mesh) in growth
            .strips
            .iter()
            .flat_map(|all| all.versions.iter().map(move |mesh| (all, mesh)))
        {
            let count = mesh.points.len();
            assert_eq!((mesh.normals.len(), mesh.holds.len()), (count, count));
            assert_eq!(mesh.uvs.len(), mesh.quads.len());
            assert!(mesh.quads.iter().flatten().all(|i| (*i as usize) < count));
            let inside = |uv: &Vec2| uv.min_element() >= 0.0 && uv.max_element() <= 1.0;
            assert!(mesh.uvs.iter().flatten().all(inside));
            assert!(mesh.normals.iter().all(|n| n.is_normalized()));
            assert!(mesh.points.iter().all(|p| p.length() < 2.0));
            for hold in &mesh.holds {
                match hold {
                    Hold::Skin(root) | Hold::Part(root, _) => {
                        assert!(flesh.distance(*root).value.abs() < 2e-3)
                    }
                    Hold::Bone(i) => assert!(*i < all.bones.len()),
                }
            }
        }

        // The bones go where the feathers do, and are the same ones in every pose and with
        // every slider.
        let names = |bones: &[StripBone]| -> Vec<String> {
            bones.iter().map(|bone| bone.name.clone()).collect()
        };
        assert!(plumes.bones.len() > 2);
        let limb = studio.armature.find("limb_right.1").unwrap();
        let shoulder = studio.armature.parent_of(limb).unwrap_or(limb);
        for joint in [shoulder, limb] {
            let turn = flesh_kernel::Quat::from_rotation_z(0.7);
            studio.pose.bend(joint, turn);
        }
        studio.repose();
        let posed = feather_bones(&studio.flesh, &studio.strokes);
        assert_eq!(names(&posed), names(&plumes.bones));
        let far = posed.iter().zip(&plumes.bones);
        let far = far.map(|(a, b)| a.root.distance(b.root) + a.turn.angle_between(b.turn));
        assert!(far.fold(0.0, f32::max) > 0.3);
        for row in &mut studio.strokes[0] {
            row.set_dose(0.0);
        }
        let hidden = strips(studio.armature(), &flesh, &studio.strokes, budgets, 64);
        assert_eq!(names(&hidden.strips[1].bones), names(&plumes.bones));
        assert!(hidden.strips[1].versions[0].quads.is_empty());
        assert!(
            strips(studio.armature(), &flesh, &[], budgets, 64)
                .strips
                .is_empty()
        );
    }

    #[test]
    fn a_row_comes_out_of_both_arms_and_its_ends_can_be_turned() {
        let (mut studio, camera, _, _) = winged("feathers");
        let row = feathers(&studio);
        assert!(
            row.len() > 5 && row.len().is_multiple_of(2),
            "{}",
            row.len()
        );
        assert_eq!(studio.all_hair().len(), row.len());
        assert!(studio.locks_of_hair().is_empty());
        let half = row.len() / 2;
        let assert_even = |studio: &Studio| {
            let row = feathers(studio);
            for (a, b) in row[..half].iter().zip(&row[half..]) {
                assert!((0..2).all(|i| mirrored(a[i]).distance(b[i]) < 2e-3));
            }
        };
        assert_even(&studio);

        let dots = studio.lock_dots();
        assert_eq!(dots.len(), 2);
        let to = dots[1] + Vec3::new(0.05, 0.15, 0.0);
        drag(&mut studio, &camera, dots[1], to);
        assert!(studio.lock_dots()[1].distance(to) < 1e-2);
        assert!(studio.lock_dots()[0].distance(dots[0]) < 1e-3);
        assert_even(&studio);
        studio.undo();
        assert!(feathers(&studio)[half - 1][1].distance(dots[1]) < 1e-3);
        studio.undo();
        assert!(studio.all_hair().is_empty());
        studio.redo();
        assert_eq!(feathers(&studio), row);

        // A click on one picks its row again.
        let middle = camera.locate(row[half / 2][0].lerp(row[half / 2][1], 0.7));
        assert!(studio.pick_lock(&camera, middle, REACH));
        assert_eq!(studio.lock_dials().len(), 4);
        studio.set_lock_dial(2, 9.0);
        studio.lock_release();
        assert_eq!(feathers(&studio).len(), 18);
        assert!(studio.lock_delete());
        assert!(studio.all_hair().is_empty());
        studio.undo();
        assert_eq!(feathers(&studio).len(), 18);
    }

    #[test]
    fn feathers_go_along_with_the_pose_and_are_saved() {
        let (mut studio, camera, path, arm) = winged("feathers-save");
        let before = feathers(&studio);
        let handle = studio.handles().iter().position(|h| h.position == arm);
        let at = camera.locate(arm);
        let ray = camera.ray(at[0], at[1]);
        studio.grab(handle.unwrap(), &camera, ray, crate::Tool::Stretch);
        for i in 1..=5 {
            let ray = camera.ray(at[0], at[1] - 0.02 * i as f32);
            studio.pull(camera.eye(), ray, Follow::Limb);
        }
        studio.drop_joint();
        let after = feathers(&studio);
        assert_eq!(after.len(), before.len());
        assert!(
            before
                .iter()
                .zip(&after)
                .any(|(a, b)| a[1].distance(b[1]) > 0.02)
        );
        studio.save().unwrap();
        let opened = flesh_creature::Document::open(&path).unwrap();
        let opened = Studio::open(opened).unwrap();
        for (a, b) in feathers(&opened).iter().zip(&after) {
            assert!((0..2).all(|i| a[i].distance(b[i]) < 3e-3));
        }
    }
    #[test]
    fn feathers_fold_with_the_wing_in_exported_moves() {
        let (mut studio, ..) = winged("feathers-move");
        let flesh = studio.resting_flesh();
        let growth = strips(
            studio.armature(),
            &flesh,
            &studio.strokes,
            [300, 90, 30],
            64,
        );
        let armature = studio.armature().clone();
        let mut pose = flesh_kernel::Pose::default();
        let limb = armature.find("limb_right.1").unwrap();
        let shoulder = armature.parent_of(limb).unwrap_or(limb);
        for joint in [shoulder, limb] {
            pose.bend(joint, flesh_kernel::Quat::from_rotation_z(0.7));
        }
        let mut fold = flesh_kernel::Move::new("fold", 4, false);
        let stance = |pose: &_| flesh_kernel::Stance::of(&armature, pose);
        fold.set_key(0, stance(&flesh_kernel::Pose::default()));
        fold.set_key(4, stance(&pose));

        let mut model = flesh_mesh::Model::new("wing", &armature, &flesh).unwrap();
        model.add_strips(&growth.strips);
        let strokes = studio.strokes.clone();
        let find = |posed: &Field| feather_bones(posed, &strokes);
        model.add_moves_with(&armature, None, &flesh, &[fold], None, Some(&find));
        // As a game puts the bones together at the last frame.
        let mut placed: Vec<(flesh_kernel::Quat, Vec3)> = Vec::new();
        for (i, joint) in model.joints.iter().enumerate() {
            let on = joint.parent.map(|parent| (parent, placed[parent]));
            let rest = |i: usize| (model.joints[i].turn, model.joints[i].position);
            let (mut turn, mut place) = match on {
                Some((parent, _)) => {
                    let (on, from) = rest(parent);
                    let back = on.inverse();
                    (back * joint.turn, back * (joint.position - from))
                }
                None => rest(i),
            };
            if let Some(track) = model.clips[0].tracks.iter().find(|track| track.joint == i) {
                turn = track.turns[4];
                place = track.places.get(4).copied().unwrap_or(place);
            }
            placed.push(match on {
                Some((_, (on, from))) => (on * turn, from + on * place),
                None => (turn, place),
            });
        }
        studio.pose = pose;
        studio.repose();
        let bones = find(&studio.flesh);
        assert!(bones.len() > 2);
        for bone in bones {
            let joint = model.joints.iter().position(|j| j.name == bone.name);
            let (turn, place) = placed[joint.unwrap()];
            let far = place.distance(bone.root);
            assert!(far < 2e-3, "{} is {far} off", bone.name);
            assert!(turn.angle_between(bone.turn) < 0.02, "{}", bone.name);
        }

        // A creature whose slider hides them has the same bones.
        for row in &mut studio.strokes[0] {
            row.set_dose(0.0);
        }
        let hidden = strips(
            studio.armature(),
            &flesh,
            &studio.strokes,
            [300, 90, 30],
            64,
        );
        let mut bald = flesh_mesh::Model::new("wing", &armature, &flesh).unwrap();
        bald.add_strips(&hidden.strips);
        let names = |model: &flesh_mesh::Model| -> Vec<String> {
            model
                .joints
                .iter()
                .map(|joint| joint.name.clone())
                .collect()
        };
        assert_eq!(names(&bald), names(&model));
    }
}
