//! Linked limbs: what is sculpted on one of them is sculpted on all.
//!
//! Every copy is a stroke of its own. So when the link is released, each limb keeps what it
//! has, and can be changed alone.

use std::{ops::Range, sync::Arc};

use flesh_kernel::{Alike, Armature, Clay, Echo, JointId, Pose, Scar, Vec3};

use super::Studio;

/// The stroke in hand on another limb, which goes along with it.
pub(super) struct Follower {
    alike: Arc<Alike>,
    /// The stretches that are over.
    past: Vec<Scar>,
    echo: Echo,
    /// How many points of the stretch in hand are in the clay.
    done: usize,
    /// Whether all of it was done on the other side too, if it should be.
    pub is_whole: bool,
}

impl Follower {
    fn new(alike: Alike) -> Self {
        let alike = Arc::new(alike);
        Self {
            echo: Echo::new(alike.clone()),
            alike,
            past: Vec::new(),
            done: 0,
            is_whole: true,
        }
    }

    /// Starts another stretch.
    pub fn land(&mut self) {
        self.past.extend(self.echo.scar().cloned());
        self.echo = Echo::new(self.alike.clone());
        self.done = 0;
    }

    /// Goes along with the stretch in hand. Returns what to sculpt, and which points of it,
    /// also on the other side of the body that `mirror` tells.
    pub fn follow(
        &mut self,
        clay: &Clay,
        scar: &Scar,
        is_end: bool,
        mirror: Option<&Armature>,
    ) -> Vec<(Scar, Range<usize>)> {
        self.echo.follow(clay, scar);
        let Some(echo) = self.echo.scar() else {
            return Vec::new();
        };
        let count = echo.points().len();
        let new = self.done..if is_end { count } else { count.max(1) - 1 };
        if new.is_empty() {
            return Vec::new();
        }
        self.done = new.end;
        let twin = mirror.and_then(|body| echo.twin(body));
        let twin = twin.filter(|twin| twin.points().len() == count);
        self.is_whole &= mirror.is_none() || twin.is_some();
        let all = [Some(echo.clone()), twin].into_iter().flatten();
        all.map(|scar| (scar, new.clone())).collect()
    }

    /// Pulls a lump along.
    pub fn pull(&mut self, clay: &Clay, scar: &Scar, mirror: Option<&Armature>) -> Vec<Scar> {
        self.echo.follow(clay, scar);
        let echo = self.echo.scar().cloned();
        let twin = echo.as_ref().zip(mirror);
        let twin = twin.and_then(|(echo, body)| echo.twin(body));
        [echo, twin].into_iter().flatten().collect()
    }

    pub fn into_stroke(mut self) -> Vec<Scar> {
        self.land();
        self.past.retain(Scar::is_visible);
        self.past
    }
}

impl Studio {
    /// Links these limbs, each by the joint that it starts at, with those that are linked
    /// already.
    pub fn link(&mut self, limbs: &[JointId]) {
        for limb in limbs {
            let name = self.armature.name(*limb);
            if self.linked.iter().all(|other| **other != *name) {
                self.linked.push(name.into());
            }
        }
    }

    /// From now on each limb is sculpted alone. All keep what they have.
    pub fn release_link(&mut self) {
        self.linked.clear();
    }

    /// Whether what is sculpted on one segment of a bone goes on all of them. Only the bones
    /// show those.
    pub fn sculpts_all_segments(&self) -> bool {
        self.all_segments && self.is_in_bones()
    }

    /// Changes that. Each segment keeps what it has.
    pub fn sculpt_all_segments(&mut self, all: bool) {
        self.all_segments = all;
    }

    /// Whether any bone has segments that can be sculpted now.
    pub fn has_segments(&self) -> bool {
        self.is_in_bones()
            && self
                .flesh
                .parts()
                .iter()
                .any(|part| part.name.contains('/'))
    }

    /// The limbs that are linked and still there, by the joints that they start at.
    pub fn linked(&self) -> Vec<JointId> {
        let names = self.linked.iter();
        names.filter_map(|name| self.armature.find(name)).collect()
    }

    /// All limbs like this one, and this one: those with as many joints that hang on the same
    /// limb, or on limbs that are alike themselves.
    pub fn limbs_like(&self, first: JointId) -> Vec<JointId> {
        let joints = self.armature.joints(&Pose::default()).into_iter();
        let starts = joints.map(|(joint, _)| joint);
        starts.filter(|joint| self.is_like(first, *joint)).collect()
    }

    fn is_like(&self, a: JointId, b: JointId) -> bool {
        let body = &self.armature;
        let limb = |joint: JointId| body.name(joint).rsplit_once('.').map(|(limb, _)| limb);
        let count = |first: JointId| {
            let limb = limb(first)?;
            let on = |i: &usize| body.find(&format!("{limb}.{i}")).is_some();
            Some((1..).take_while(on).count())
        };
        let home = |first: JointId| {
            let home = body.parent_of(first).filter(|_| body.is_sprout(first))?;
            body.find(&format!("{}.0", limb(home)?))
        };
        if a == b {
            return true;
        }
        let is_start = |joint: JointId| body.name(joint).ends_with(".0");
        is_start(b)
            && count(a) == count(b)
            && match [home(a), home(b)] {
                [Some(a), Some(b)] => self.is_like(a, b),
                _ => false,
            }
    }

    /// Where a brush at this place on the skin works too, and how much bigger it is there.
    pub fn linked_places(&self, p: Vec3) -> Vec<(Vec3, f32)> {
        let is_linked = self.linked.len() > 1 || self.sculpts_all_segments();
        if !is_linked || self.flesh().is_hard_at(p) {
            return Vec::new();
        }
        let Some(q) = self.on_mold(None, None, p) else {
            return Vec::new();
        };
        let anchors = self.clay.bind(q);
        let copies = self.copies_from(q).into_iter().filter_map(|copy| {
            let (at, bigger) = copy.alike.counterpart(&self.clay, &anchors)?;
            let there = Scar::from_points(1.0, vec![self.clay.bind(at)]);
            Some(((*there.places(self.flesh()).first()?)?, bigger))
        });
        copies.collect()
    }

    /// The bones of the linked limbs, to show which ones they are.
    pub fn linked_lines(&self) -> Vec<Vec<Vec3>> {
        let limbs = self.linked().into_iter();
        let lines = limbs.map(|first| self.limb_line(first).into_iter().map(|(_, p)| p).collect());
        lines.collect()
    }

    /// What goes along with a stroke that starts at this place on the skin at rest.
    pub(super) fn copies_from(&self, q: Vec3) -> Vec<Follower> {
        let linked = self.linked();
        let all_segments = self.sculpts_all_segments();
        if linked.len() < 2 && !all_segments {
            return Vec::new();
        }
        let anchors = self.clay.bind(q);
        let holder = anchors.iter().max_by(|a, b| a.weight.total_cmp(&b.weight));
        let Some(holder) = holder else {
            return Vec::new();
        };
        if all_segments
            && let Some((limb, number)) = holder.bone.split_once('/')
            && let Ok(number) = number.parse::<usize>()
        {
            let boxes = self.armature.segment_boxes(limb);
            let Some(from) = boxes.get(number) else {
                return Vec::new();
            };
            let others = boxes.iter().enumerate().filter(|(i, _)| *i != number);
            let alike = others.map(|(_, to)| Alike::segments(&holder.bone, *from, *to));
            return alike.map(Follower::new).collect();
        }
        let body = &self.armature;
        let twin = |joint: JointId| {
            body.twin(body.name(joint))
                .and_then(|name| body.find(&name))
        };
        let others = |from: JointId| {
            let others = linked.iter().filter(move |to| **to != from);
            others.filter_map(move |to| Some((*to, Alike::new(body, from, *to)?)))
        };
        let from = linked.iter().copied().find(|from| {
            let first = others(*from).next();
            first.is_some_and(|(_, alike)| alike.has(&holder.bone))
        });
        let Some(from) = from else {
            return Vec::new();
        };
        // With the mirror on, a limb gets it from its twin.
        let mut served = vec![from];
        let mut copies = Vec::new();
        for (to, alike) in others(from) {
            if self.mirror && twin(to).is_some_and(|twin| served.contains(&twin)) {
                continue;
            }
            served.push(to);
            copies.push(Follower::new(alike));
        }
        copies
    }

    /// Remembers that all strokes from this one on were made at once.
    pub(super) fn bundle(&mut self, from: usize) {
        // What was undone is about to be forgotten.
        self.bundles.retain(|bundle| bundle.end <= from);
        if self.strokes.len() > from + 1 {
            self.bundles.push(from..self.strokes.len());
        }
    }

    /// Whether the strokes before and after this many belong together.
    pub(super) fn is_bundled(&self, count: usize) -> bool {
        let mut bundles = self.bundles.iter();
        bundles.any(|bundle| bundle.start < count && count < bundle.end)
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::{Brush, Coords};

    use super::*;
    use crate::{OrbitCamera, shelf::Creature};

    /// How far the skin stands out over the bone of a finger, next to its thickness, from the
    /// root to the tip.
    fn swell(studio: &Studio, bare: &Studio, limb: &str) -> Vec<f32> {
        let bones = [1, 2, 3].map(|i| format!("{limb}.{i}"));
        let spots = bones.iter().flat_map(|bone| {
            let part = bare.flesh().part(bone).expect("it is there");
            let front = |t: f32| {
                let [a, b] = part.posed.radii();
                let thick = a + (b - a) * t;
                let direction = Vec3::Z;
                let out = part.posed.point(Coords {
                    t,
                    direction,
                    height: 6.0 * thick,
                });
                let on = part.posed.point(Coords {
                    t,
                    direction,
                    height: 0.0,
                });
                let ray = (on - out).normalize();
                let hits = [studio, bare].map(|studio| studio.flesh().raycast(out, ray));
                let [with, without] = hits.map(|hit| hit.map_or(0.0, |hit| hit.distance(on)));
                (with - without) / thick
            };
            [0.2, 0.4, 0.5, 0.6, 0.8].map(front)
        });
        spots.collect()
    }

    fn stroke_on(studio: &mut Studio, limb: &str, bone: usize, brush: Brush) {
        let part = studio.flesh().part(&format!("{limb}.{bone}")).cloned();
        let bone = part.expect("it is there").posed;
        let front = bone.frame()[2];
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.yaw = front.x.atan2(front.z);
        camera.pitch = front.y.clamp(-1.0, 1.0).asin();
        let mut brushes = studio.brushes();
        brushes.picked = brush;
        brushes.set_width(0.02);
        studio.set_brushes(brushes);
        let toward = |t: f32| {
            let [x, y] = camera.locate(bone.start().lerp(bone.end(), t));
            camera.ray(x, y)
        };
        assert!(studio.sculpt_press(&camera, toward(0.3), false, false));
        let rays: Vec<_> = (1..=20)
            .map(|i| (toward(0.3 + 0.02 * i as f32), 1.0))
            .collect();
        studio.sculpt_along(camera.eye(), &rays);
        studio.sculpt_release();
    }

    /// Pulls a lump straight out of the middle of a bone.
    fn pull_out(studio: &mut Studio, bone: &str, brush: Brush) {
        let part = studio.armature.compile().unwrap().part(bone).cloned();
        let rest = part.expect("it is there").rest;
        let middle = rest.start().midpoint(rest.end());
        let width = 0.8 * rest.radii()[0];
        let (at, out) = studio
            .clay
            .surface(middle + rest.frame()[2] * rest.radii()[0], 0.0);
        let mut scar = Scar::sculpting(brush, width, 1.0);
        for q in [at, at + 0.5 * width * out] {
            scar.extend(studio.clay.bind(q));
        }
        let scar = studio.clay.measured(&scar);
        studio.strokes.push(vec![scar]);
        studio.repose();
    }

    /// Whether they are, but for what a ray misses the skin by.
    fn is_same(a: Vec<f32>, b: Vec<f32>) -> bool {
        a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 2e-3)
    }

    #[test]
    fn all_linked_fingers_get_a_stroke_until_they_are_released() {
        let bare = Creature::demo().studio;
        let mut studio = Creature::demo().studio;
        let index = studio.armature.find("index.0").unwrap();
        let like = studio.limbs_like(index);
        let mut names: Vec<_> = like.iter().map(|j| studio.armature.name(*j)).collect();
        names.sort_unstable();
        assert_eq!(names, ["index.0", "middle.0", "pinky.0", "ring.0"]);
        studio.link(&[index]);
        studio.link(&like);
        assert_eq!(studio.linked().len(), 4);

        let count = studio.strokes.len();
        for brush in [Brush::Inflate, Brush::Move, Brush::Tug] {
            let before = studio.strokes.len();
            stroke_on(&mut studio, "index", 2, brush);
            assert_eq!(studio.strokes.len(), before + 4);
            let own = swell(&studio, &bare, "index");
            let most = own.iter().copied().fold(0.0, f32::max);
            assert!(most > 0.05, "{brush:?}: {own:?}");
            for other in ["middle", "ring", "pinky"] {
                let there = swell(&studio, &bare, other);
                let off = own.iter().zip(&there).map(|(a, b)| (a - b).abs());
                let off = off.fold(0.0, f32::max);
                assert!(off < 0.5 * most, "{brush:?} {other}: {own:?} {there:?}");
            }
            // One step takes all of them back, and one brings all of them again.
            studio.undo();
            assert_eq!(studio.strokes.len(), before);
            assert!(is_same(swell(&studio, &bare, "ring"), vec![0.0; 15]));
            studio.redo();
            assert_eq!(studio.strokes.len(), before + 4);
            studio.undo();
        }

        stroke_on(&mut studio, "index", 2, Brush::Inflate);
        let [kept, others] = ["ring", "middle"].map(|limb| swell(&studio, &bare, limb));
        studio.release_link();
        stroke_on(&mut studio, "ring", 2, Brush::Inflate);
        assert_eq!(studio.strokes.len(), count + 5);
        assert!(!is_same(swell(&studio, &bare, "ring"), kept.clone()));
        assert!(is_same(swell(&studio, &bare, "middle"), others));
        studio.undo();
        assert!(is_same(swell(&studio, &bare, "ring"), kept));
    }

    /// A creature with five fingers on each side.
    fn beast(test: &str) -> Studio {
        let folder = std::env::temp_dir().join(format!("links-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        std::fs::write(&path, include_str!("../../tests/fixtures/beast.flesh")).unwrap();
        let document = flesh_creature::Document::open(&path).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        Studio::open(document).unwrap()
    }

    #[test]
    fn linked_fingers_and_the_mirror_go_together() {
        let bare = beast("mirror");
        let sides = |i: usize| ["left", "right"].map(|side| format!("ray{i}_{side}"));
        let most = |studio: &Studio, limb: &str| {
            let all = swell(studio, &bare, limb).into_iter();
            all.fold(
                0.0,
                |most: f32, v| if v.abs() > most.abs() { v } else { most },
            )
        };
        let all = |studio: &Studio| -> Vec<[f32; 2]> {
            let both = (2..=5).map(|i| sides(i).map(|limb| most(studio, &limb)));
            both.collect()
        };
        for links_both in [false, true] {
            let mut studio = beast("mirror");
            studio.set_mirror(true);
            for limb in (2..=5).flat_map(sides) {
                if links_both || limb.ends_with("left") {
                    let first = studio.armature.find(&format!("{limb}.0")).unwrap();
                    studio.link(&[first]);
                }
            }
            stroke_on(&mut studio, "ray3_left", 2, Brush::Inflate);
            let linked = all(&studio);
            let own = linked[1][0];
            assert!(own > 0.05);
            for [left, right] in &linked {
                assert!((left - own).abs() < 0.45 * own, "{linked:?}");
                assert!((right - left).abs() < 0.05 * own, "{linked:?}");
            }

            // Released, and with the mirror off, one side goes its own way.
            studio.release_link();
            studio.set_mirror(false);
            stroke_on(&mut studio, "ray3_left", 2, Brush::Inflate);
            let uneven = all(&studio);
            let same = |a: f32, b: f32| (a - b).abs() < 2e-3;
            assert!(uneven[1][0] > 1.3 * own, "{uneven:?}");
            for (was, is) in linked.iter().zip(&uneven).enumerate().map(|(i, both)| {
                let from = usize::from(i == 1);
                (both.0[from..].to_vec(), both.1[from..].to_vec())
            }) {
                assert!(was.iter().zip(&is).all(|(a, b)| same(*a, *b)));
            }

            // The mirror only does what is new on both sides.
            studio.set_mirror(true);
            let still = all(&studio);
            assert_eq!(still, uneven);
            stroke_on(&mut studio, "ray5_right", 2, Brush::Inflate);
            let now = all(&studio);
            for k in [0, 1] {
                assert!(now[3][k] > uneven[3][k] + 0.05, "{now:?}");
                assert!((0..3).all(|i| same(now[i][k], uneven[i][k])), "{now:?}");
            }
        }
    }

    #[test]
    fn what_shows_while_linked_limbs_are_sculpted_is_what_stays() {
        [false, true].into_iter().for_each(keeps_what_shows);
    }

    fn keeps_what_shows(in_background: bool) {
        let mut studio = beast("live");
        studio.in_background = in_background;
        studio.set_mirror(true);
        for i in 2..=5 {
            let first = studio.armature.find(&format!("ray{i}_left.0")).unwrap();
            studio.link(&[first]);
        }
        for brush in [Brush::Clay, Brush::Crease] {
            stroke_on(&mut studio, "ray3_left", 2, brush);
        }
        let rest = studio.armature.compile().unwrap();
        // Something shows at once.
        assert!(!studio.clay.is_bare());
        let settle = |studio: &mut Studio| {
            while studio.tend_clay() || studio.is_remaking() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        settle(&mut studio);
        assert_eq!(studio.clay.is_behind(&rest, &studio.strokes), Some(0));
        // Once more from the file, and with one of them gone.
        let compare = |studio: &Studio| {
            let mut anew = Clay::new(rest.clone());
            anew.follow(&rest, &studio.strokes);
            let [a, b] = [&*studio.clay, &anew].map(|clay| {
                let mut body = rest.clone();
                body.set_clay(Some(Arc::new(clay.clone())));
                body
            });
            for i in 2..=5 {
                for side in ["left", "right"] {
                    let bone = &rest.part(&format!("ray{i}_{side}.2")).unwrap().rest;
                    for k in 0..200 {
                        let turn = k as f32 * 2.4;
                        let direction = Vec3::new(turn.sin(), 0.0, turn.cos());
                        let t = k as f32 / 200.0;
                        let height = 1.05 * bone.radii()[0];
                        let p = bone.point(Coords {
                            t,
                            direction,
                            height,
                        });
                        let [a, b] = [&a, &b].map(|body| body.distance(p).value);
                        assert!((a - b).abs() < 1e-5, "ray{i}_{side} at {t}: {a} {b}");
                    }
                }
            }
        };
        compare(&studio);
        let last = studio.strokes.len() - 2;
        studio.strokes.remove(last);
        studio.bundles.clear();
        studio.repose();
        settle(&mut studio);
        compare(&studio);
    }

    #[test]
    fn linked_limbs_are_sculpted_with_the_rest_hidden() {
        let mut studio = beast("alone");
        studio.set_mirror(false);
        let limbs = ["ray1_left.0", "ray2_left.0", "ray3_left.0"];
        let limbs = limbs.map(|name| studio.armature.find(name).unwrap());
        studio.link(&limbs);
        assert!(studio.isolate(&limbs));
        let clay = Arc::as_ptr(&studio.clay);
        // The window looks at what shows all the time.
        studio.seen();
        stroke_on(&mut studio, "ray1_left", 2, Brush::Inflate);
        assert_eq!(studio.strokes.len(), 3);
        assert_eq!(
            Arc::as_ptr(&studio.clay),
            clay,
            "all of the clay was copied"
        );
        assert_eq!(studio.isolated().map(<[_]>::len), Some(3));
        let shown = studio.seen().coat().expect("the clay shows").clay();
        assert!(Arc::ptr_eq(shown, &studio.clay));
    }

    #[test]
    fn details_grow_and_shrink_with_their_limb() {
        let mut studio = beast("size");
        studio.set_mirror(false);
        let first = studio.armature.find("ray3_left.0").unwrap();
        // How far it stands out next to how thick the limb is.
        let profile = |studio: &Studio| {
            let mut bare = beast("size");
            bare.set_body(studio.body());
            bare.repose();
            swell(studio, &bare, "ray3_left")
        };
        let peak = |profile: &[f32]| profile.iter().copied().fold(0.0, f32::max);
        for brush in [Brush::Inflate, Brush::Clay, Brush::Move, Brush::Tug] {
            if brush.grabs() {
                pull_out(&mut studio, "ray3_left.2", brush);
            } else {
                stroke_on(&mut studio, "ray3_left", 2, brush);
            }
            let before = profile(&studio);
            let most = peak(&before);
            assert!(most > 0.05, "{brush:?} {before:?}");
            // Longer and thicker, or only thicker.
            for (dials, bigger) in [(0..2, 1.8), (0..2, 0.55), (1..2, 1.8), (1..2, 0.55)] {
                let is_whole = dials.len() == 2;
                let steps = studio.changes.len();
                for dial in dials {
                    let value = studio.whole_limb_dials(first)[dial].value;
                    assert!(studio.set_whole_limb_dial(first, dial, bigger * value));
                    studio.limb_release();
                    studio.drop_joint();
                }
                // The window does this on the side.
                studio.finish_clay();
                studio.repose();
                let after = profile(&studio);
                let ratio = peak(&after) / most;
                if is_whole {
                    assert!((0.7..1.3).contains(&ratio), "{brush:?} {bigger}: {ratio}");
                } else {
                    assert!((0.6..1.6).contains(&ratio), "{brush:?} {bigger}: {ratio}");
                }
                while studio.changes.len() > steps {
                    studio.undo();
                }
                studio.finish_clay();
                studio.repose();
                assert!(is_same(profile(&studio), before.clone()));
            }
            studio.undo();
        }
    }

    /// A starved back that bends.
    const BACK: &str = "creature back {
  anatomy {
    layer fat { tight = 0.9 }
    bone spine {
      points = [(0, 0, 0), (0, 0.3, 0.03), (0, 0.6, 0), (0, 0.9, -0.05)]
      radius = [0.1, 0.07, 0.09, 0.04]
      core = 0.5
      segments = [1, 1, 1, 2, 1, 1, 1, 1]
    }
  }
}
";

    #[test]
    fn one_vertebra_is_sculpted_and_all_get_it() {
        let folder = std::env::temp_dir().join(format!("flesh_spine_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("back.flesh");
        std::fs::write(&path, BACK).unwrap();
        let mut studio = Studio::open(flesh_creature::Document::open(&path).unwrap()).unwrap();
        assert!(!studio.has_segments());
        studio.set_depth(crate::Anatomy::Bones);
        assert!(studio.has_segments());
        // From behind.
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (std::f32::consts::PI, 0.0);
        let middles = studio.armature.segment_ends("spine", &studio.pose);
        let middles: Vec<_> = middles.iter().map(|[a, b]| a.midpoint(*b)).collect();
        let backs = |studio: &Studio| -> Vec<f32> {
            let away = |at: &Vec3| {
                let from = *at - Vec3::Z;
                let hit = studio.flesh().raycast(from, Vec3::Z);
                let off = hit.map_or(0.0, |hit| studio.flesh().distance(hit).value);
                assert!(off.abs() < 1e-4, "it goes on into the clay: {off}");
                hit.map_or(0.0, |hit| at.z - hit.z)
            };
            middles.iter().map(away).collect()
        };
        let sculpt = |studio: &mut Studio, on: usize| {
            studio.brushes.picked = Brush::Inflate;
            let to = |p: Vec3| {
                let [x, y] = camera.locate(p);
                camera.ray(x, y)
            };
            let [a, b] = [0.0, 0.012].map(|x| to(middles[on] + Vec3::X * x));
            assert!(studio.sculpt_press(&camera, a, false, false));
            for i in 1..=4 {
                studio.sculpt_drag(camera.eye(), a.lerp(b, i as f32 / 4.0));
            }
            studio.sculpt_release();
            studio.finish_clay();
        };
        let bare = backs(&studio);
        let before = studio.strokes().len();
        studio.sculpt_all_segments(true);
        sculpt(&mut studio, 2);
        let all = backs(&studio);
        let grown: Vec<f32> = all.iter().zip(&bare).map(|(a, b)| a - b).collect();
        assert!(grown.iter().all(|by| *by > 0.3 * grown[2]), "{grown:?}");
        assert_eq!(studio.strokes().len(), before + 8);

        // Each is what the same stroke by hand would be, as big as the segment is.
        studio.undo();
        studio.finish_clay();
        studio.sculpt_all_segments(false);
        for (on, sizes) in [(0, 1.0..1.6), (7, 0.2..0.8)] {
            sculpt(&mut studio, on);
            let by = grown[on] / (backs(&studio)[on] - bare[on]);
            assert!(sizes.contains(&by), "segment {on}: {by}");
            studio.undo();
            studio.finish_clay();
        }
        studio.sculpt_all_segments(true);
        sculpt(&mut studio, 2);

        // Then a single one on its own.
        studio.sculpt_all_segments(false);
        sculpt(&mut studio, 5);
        let rough = backs(&studio);
        assert!(rough[5] > all[5] + 1e-4);
        // The clay is sampled anew, which moves it by a few hundredths of a millimeter.
        assert!((rough[1] - all[1]).abs() < 1e-4);
        studio.undo();
        studio.undo();
        studio.finish_clay();
        assert_eq!(studio.strokes().len(), before);
        studio.redo();
        studio.redo();
        studio.finish_clay();

        // The skin over it shows where they are.
        studio.set_depth(crate::Anatomy::Clothes);
        studio.finish_clay();
        studio.save().unwrap();
        if let Some(to) = std::env::var_os("FLESH_KEEP_SPINE") {
            std::fs::copy(&path, to).unwrap();
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A chest with three ribs on each side.
    fn chest() -> String {
        let mut text = String::from(
            "creature chest { anatomy {
                layer fat { tight = 1 }
                bone torso {
                    points = [(0, 0, 0), (0, 0.2, 0), (0, 0.5, 0)]
                    radius = 0.14
                    core = 0.15
                }\n",
        );
        for (side, name) in [(1.0, "left"), (-1.0, "right")] {
            for i in 0..3 {
                let place = |k: i32| {
                    let around = (172.0 - 24.0 * k as f32).to_radians();
                    let x = side * 0.14 * around.sin();
                    let y = 0.08 * i as f32 - 0.012 * k as f32;
                    format!("({x:.4}, {y:.4}, {:.4})", 0.14 * around.cos())
                };
                let places: Vec<_> = (0..7).map(place).collect();
                text += &format!(
                    "bone rib{i}_{name} {{
                        parent = torso.points[1]
                        points = [{}]
                        radius = 0.02
                        core = 0.7
                        secondary = true
                    }}\n",
                    places.join(", ")
                );
            }
        }
        text + "} }\n"
    }

    #[test]
    fn one_rib_is_carved_and_all_get_it() {
        let folder = std::env::temp_dir().join(format!("flesh_ribs_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("chest.flesh");
        std::fs::write(&path, chest()).unwrap();
        let mut studio = Studio::open(flesh_creature::Document::open(&path).unwrap()).unwrap();
        studio.set_depth(crate::Anatomy::Bones);
        // Nothing runs from a rib through the inside of the chest.
        let bones = studio.flesh().parts().iter();
        let ribs = bones.filter(|part| part.name.starts_with("rib")).count();
        assert_eq!(ribs, 6 * 6);

        let first = studio.armature.find("rib1_left.0").unwrap();
        let alike = studio.limbs_like(first);
        assert_eq!(alike.len(), 6);
        studio.link(&alike);
        // On the side of the chest, seen from there.
        let middle = |studio: &Studio, rib: &str| {
            let at = |i: i32| {
                let joint = studio.armature.find(&format!("{rib}.{i}")).unwrap();
                studio.armature.joint_at_rest(joint).position
            };
            at(3).midpoint(at(4))
        };
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (std::f32::consts::FRAC_PI_2, 0.0);
        if middle(&studio, "rib1_left").dot(camera.eye()) < 0.0 {
            camera.yaw = -camera.yaw;
        }
        let heights = |studio: &Studio| -> Vec<f32> {
            let of = |rib: &str| {
                let at = middle(studio, rib);
                let out = Vec3::new(at.x, 0.0, at.z).normalize();
                let hit = studio.flesh().raycast(at + 0.2 * out, -out).unwrap();
                (hit - at).dot(out)
            };
            [
                "rib0_left",
                "rib1_left",
                "rib2_left",
                "rib0_right",
                "rib1_right",
                "rib2_right",
            ]
            .map(of)
            .to_vec()
        };
        let bare = heights(&studio);
        studio.brushes.picked = Brush::Inflate;
        let on = middle(&studio, "rib1_left");
        let to = |p: Vec3| {
            let [x, y] = camera.locate(p);
            camera.ray(x, y)
        };
        assert!(studio.sculpt_press(&camera, to(on), false, false));
        for i in 1..=4 {
            studio.sculpt_drag(camera.eye(), to(on + Vec3::Z * (0.003 * i as f32)));
        }
        studio.sculpt_release();
        studio.finish_clay();
        let carved = heights(&studio);
        let grown: Vec<f32> = carved.iter().zip(&bare).map(|(a, b)| a - b).collect();
        let most = grown[1];
        assert!(most > 1e-3, "{grown:?}");
        let is_like = |by: &f32| (0.7..1.4).contains(&(by / most));
        assert!(grown.iter().all(is_like), "{grown:?}");
        studio.undo();
        studio.finish_clay();
        let back = heights(&studio);
        assert!(back.iter().zip(&bare).all(|(a, b)| (a - b).abs() < 1e-4));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
