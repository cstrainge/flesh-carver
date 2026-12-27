//! Sliding whole limbs over the body.

use std::sync::Arc;

use flesh_creature::Slide;
use flesh_kernel::{Armature, Field, Pose, Quat, Scar, Vec3, mirrored, mirrored_turn};

use super::{
    Body, Studio, own_points,
    select::{SHAKE, length, minus, plus},
};
use crate::OrbitCamera;

/// A limb in the hand, by its first joint.
pub(super) struct LimbGrab {
    limb: Arc<str>,
    before: Body,
    pose: Pose,
    strokes: Vec<Vec<Scar>>,
    /// The scars in pieces, cut where they leave the limb.
    pieces: Vec<Vec<Piece>>,
    /// The creature's file when it was grabbed.
    text: String,
    /// The body without the limb, and without plates.
    skin: Field,
    /// Where the limb comes out of the resting skin, and where that is now.
    start: Vec3,
    at: Vec3,
    /// How it has turned with the skin.
    turn: Quat,
    from: [f32; 2],
    /// From the pointer to where the limb comes out.
    hold: [f32; 2],
    has_moved: bool,
}

/// A piece of a scar that is all on one side of where a limb starts.
enum Piece {
    /// It keeps its place on what it is on.
    Stays(Scar),
    /// It goes with the limb, or with its twin. These are its points at rest.
    Moves {
        width: f32,
        points: Vec<Vec3>,
        is_twin: bool,
    },
}

impl Studio {
    /// Whether a joint starts a limb that can slide over the body.
    pub fn starts_limb(&self, handle: usize) -> bool {
        let joint = self.handles[handle].joint;
        let host = self.armature.parent_of(joint);
        self.document.is_some()
            && host.is_some_and(|host| !self.armature.is_locked(host))
            && self.handle_name(handle).ends_with(".0")
    }

    /// Takes hold of a limb by its first joint. Returns false if it is not one.
    pub fn limb_press(&mut self, handle: usize, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        if !self.starts_limb(handle) {
            return false;
        }
        let Some(text) = self.document.as_ref().map(|document| document.text()) else {
            return false;
        };
        let joint = self.handles[handle].joint;
        let mut rest = self.armature.clone();
        if !rest.remove(joint) {
            return false;
        }
        let pose = self.pose.carried(&self.armature, &rest);
        let Ok(skin) = rest.compile_posed(&pose) else {
            return false;
        };
        let skin = skin.bare();
        let start = self.way_out(handle, &skin);
        let limb = self.handle_name(handle);
        let Some(pieces) = self.scars_in_pieces(limb) else {
            return false;
        };
        self.limb_grab = Some(LimbGrab {
            limb: limb.into(),
            before: self.body(),
            pose: self.pose.clone(),
            strokes: self.strokes.clone(),
            pieces,
            text,
            start,
            at: start,
            turn: Quat::IDENTITY,
            from: at,
            hold: minus(camera.locate(skin.in_pose(start)), at),
            has_moved: false,
            skin,
        });
        true
    }

    /// Cuts the scars where they cross onto a limb or its twin.
    fn scars_in_pieces(&self, limb: &str) -> Option<Vec<Vec<Piece>>> {
        let flesh = self.armature.compile().ok()?;
        let twin = self.other(limb);
        // `None` for what stays, or else whether it is on the twin.
        let side = |bone: &str| {
            if hangs_from(&self.armature, bone, limb) {
                return Some(false);
            }
            let twin = twin.as_deref()?;
            hangs_from(&self.armature, bone, twin).then_some(true)
        };
        let cut = |scar: &Scar| {
            // Sculpting is held by the bones of the limb, which take it along.
            if scar.brush().is_some() {
                return vec![Piece::Stays(scar.clone())];
            }
            let sides = scar.points().iter().map(|anchors| {
                let most = anchors.iter().max_by(|a, b| a.weight.total_cmp(&b.weight));
                most.and_then(|anchor| side(&anchor.bone))
            });
            let sides: Vec<_> = sides.collect();
            let strand = scar.strand(&flesh);
            if strand.points().len() != sides.len() || sides.iter().all(Option::is_none) {
                return vec![Piece::Stays(scar.clone())];
            }
            let mut points = strand.points().iter().map(|point| point.position);
            let runs = sides.chunk_by(|a, b| a == b).filter_map(|run| {
                let points: Vec<Vec3> = points.by_ref().take(run.len()).collect();
                if points.len() < 2 {
                    return None;
                }
                Some(match run[0] {
                    Some(is_twin) => Piece::Moves {
                        width: scar.width(),
                        points,
                        is_twin,
                    },
                    None => Piece::Stays(laid(&flesh, scar.width(), points)),
                })
            });
            runs.collect()
        };
        let strokes = self.strokes.iter();
        Some(
            strokes
                .map(|stroke| stroke.iter().flat_map(&cut).collect())
                .collect(),
        )
    }

    /// Where a limb comes out of the rest of the body, on the resting skin.
    pub(super) fn way_out(&self, handle: usize, skin: &Field) -> Vec3 {
        let name = self.handle_name(handle);
        let limb = name.strip_suffix(".0").unwrap_or(name);
        let points = (0..).map_while(|i| {
            let joint = self.armature.find(&format!("{limb}.{i}"))?;
            Some(self.armature.joint_at_rest(joint).position)
        });
        let points: Vec<Vec3> = points.collect();
        const STEPS: usize = 16;
        let along = points.windows(2).flat_map(|bone| {
            let [a, b] = [bone[0], bone[1]];
            (0..=STEPS).map(move |i| a.lerp(b, i as f32 / STEPS as f32))
        });
        let out = along.into_iter().find(|p| skin.body_at_rest(*p) > 0.0);
        let first = self
            .armature
            .joint_at_rest(self.handles[handle].joint)
            .position;
        skin.settle_at_rest(out.unwrap_or(first))
    }

    /// Slides the limb to the pointer. Returns false if none is in hand.
    pub fn limb_drag(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let Some(mut grab) = self.limb_grab.take() else {
            return false;
        };
        grab.has_moved |= length(minus(at, grab.from)) > SHAKE;
        let [x, y] = plus(at, grab.hold);
        if grab.has_moved {
            // Limbs come out right at the edge of what the camera sees, so with the pointer
            // off the body, this follows the edge.
            let hit = grab.skin.closest_on_ray(camera.eye(), camera.ray(x, y));
            self.slide_limb(&mut grab, hit);
        }
        self.limb_grab = Some(grab);
        true
    }

    fn slide_limb(&mut self, grab: &mut LimbGrab, hit: Vec3) {
        let before = &grab.before.armature;
        let skin = &grab.skin;
        let mut to = skin.at_rest(hit);
        let limb = before.find(&grab.limb);
        let stays = self.mirror && limb.is_some_and(|limb| before.is_in_middle(limb));
        if stays {
            to.x = before.middle();
            to = skin.settle_at_rest(to);
        }
        let outs = [grab.at, to].map(|p| skin.normal_at_rest(p));
        let mut turn = (Quat::from_rotation_arc(outs[0], outs[1]) * grab.turn).normalize();
        if stays {
            // It only nods, and does not lean to a side.
            turn = Quat::from_xyzw(turn.x, 0.0, 0.0, turn.w).normalize();
        }
        let Some((home, along)) = seat(before, skin, to) else {
            return;
        };
        let twin = self.other(&grab.limb);
        let Some(document) = &mut self.document else {
            return;
        };
        let slide = Slide {
            limb: &grab.limb,
            home: &home,
            along,
            from: grab.start,
            to,
            turn,
        };
        if !document.slide(&slide) {
            // It stays where it was put last.
            let Some((home, along)) = seat(before, skin, grab.at) else {
                return;
            };
            document.slide(&Slide {
                home: &home,
                along,
                to: grab.at,
                turn: grab.turn,
                ..slide
            });
        } else {
            (grab.at, grab.turn) = (to, turn);
        }
        if let Some(twin) = &twin {
            // What is in the middle is its own twin.
            let home = before.twin(&home).unwrap_or(home);
            let slide = Slide {
                limb: twin,
                home: &home,
                along,
                from: mirrored(grab.start),
                to: mirrored(grab.at),
                turn: mirrored_turn(grab.turn),
            };
            document.also(|document| document.slide(&slide));
        }
        let built = document.build();
        let points = own_points(&built);
        let Some(armature) = built.armature else {
            return;
        };
        self.pose = turned_pose(grab, &armature, twin.as_deref());
        if grab.pieces.iter().flatten().any(Piece::moves)
            && let Ok(flesh) = armature.compile()
        {
            let lay = |piece: &Piece| piece.lay(&flesh, grab);
            let strokes = grab.pieces.iter();
            self.strokes = strokes
                .map(|stroke| stroke.iter().map(lay).collect())
                .collect();
        }
        self.set_body(Body { armature, points });
        self.repose();
    }

    /// Lets go. Returns false if no limb was in hand.
    pub fn limb_release(&mut self) -> bool {
        let Some(grab) = self.limb_grab.take() else {
            return false;
        };
        if let Some(document) = &mut self.document {
            let has_changed = document.text() != grab.text;
            document.release();
            if has_changed {
                self.remember_bones(grab.before, grab.pose, grab.strokes);
            }
        }
        true
    }
}

impl Piece {
    fn moves(&self) -> bool {
        matches!(self, Self::Moves { .. })
    }

    /// The piece on the body with the limb where it is now.
    fn lay(&self, flesh: &Field, grab: &LimbGrab) -> Scar {
        match self {
            Self::Stays(scar) => scar.clone(),
            Self::Moves {
                width,
                points,
                is_twin,
            } => {
                let moved = |p: Vec3| grab.at + grab.turn * (p - grab.start);
                let points = points.iter().map(|p| match is_twin {
                    true => mirrored(moved(mirrored(*p))),
                    false => moved(*p),
                });
                laid(flesh, *width, points)
            }
        }
    }
}

fn laid(flesh: &Field, width: f32, points: impl IntoIterator<Item = Vec3>) -> Scar {
    let mut scar = Scar::new(width);
    for point in points {
        scar.push(flesh, point);
    }
    scar
}

/// Whether a joint is a limb's first, or hangs from it.
fn hangs_from(body: &Armature, joint: &str, limb: &str) -> bool {
    let Some(limb) = body.find(limb) else {
        return false;
    };
    std::iter::successors(body.find(joint), |joint| body.parent_of(*joint))
        .any(|joint| joint == limb)
}

/// The pose from before, with the bends of the limb turned along with it.
fn turned_pose(grab: &LimbGrab, armature: &Armature, twin: Option<&str>) -> Pose {
    let before = &grab.before.armature;
    let mut pose = grab.pose.carried(before, armature);
    for (joint, _) in armature.joints(&Pose::default()) {
        let name = armature.name(joint);
        let turn = if hangs_from(armature, name, &grab.limb) {
            grab.turn
        } else if twin.is_some_and(|twin| hangs_from(armature, name, twin)) {
            mirrored_turn(grab.turn)
        } else {
            continue;
        };
        let bend = pose.rotation(joint);
        pose.bend(joint, (turn * bend * turn.inverse()).normalize());
    }
    pose
}

/// The bone that a place on the skin belongs to, and how far along it is.
pub(super) fn seat(body: &Armature, skin: &Field, at: Vec3) -> Option<(Arc<str>, f32)> {
    let home = skin.bone_at_rest(at);
    let bone = skin.part(&home);
    let along = bone.map_or(0.0, |bone| bone.rest.coords(at).t.clamp(0.0, 1.0));
    if !home.ends_with(".0") {
        return Some((home, along));
    }
    // This bone only joins another limb to the body. Two limbs that start side by side
    // should not hang on each other.
    let parent = body.parent_of(body.find(&home)?);
    let parent = parent.unwrap_or(Armature::ROOT);
    Some((body.name(parent).into(), 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flesh_creature::Document;

    const BEAST: &str = "creature beast { anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
            radius = 0.12
        }
        bone arm_left {
            parent = body.points[1.5]
            points = [(0.1, 0, 0), (0.3, 0, 0), (0.5, 0, 0)]
            radius = 0.04
        }
        bone arm_right {
            parent = body.points[1.5]
            points = [(-0.1, 0, 0), (-0.3, 0, 0), (-0.5, 0, 0)]
            radius = 0.04
        }
    } }";

    fn place(studio: &Studio, name: &str) -> Vec3 {
        studio.handles[studio.handle_named(name).unwrap()].position
    }

    #[test]
    fn an_arm_slides_down_and_around_and_its_twin_does_too() {
        let file = format!("flesh-limbs-{}.flesh", std::process::id());
        let path = std::env::temp_dir().join(file);
        std::fs::write(&path, BEAST).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        studio.set_mirror(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.6, 0.0);
        let elbow = studio.armature.find("arm_left.1").unwrap();
        studio.pose.bend(elbow, Quat::from_rotation_z(0.5));
        studio.repose();

        let names = ["arm_left.0", "arm_left.1", "arm_left.2"];
        let old = names.map(|name| place(&studio, name));
        let press = |studio: &mut Studio| {
            let handle = studio.handle_named("arm_left.0").unwrap();
            let at = camera.locate(studio.handles[handle].position);
            assert!(studio.limb_press(handle, &camera, at));
            at
        };
        // A click changes nothing.
        press(&mut studio);
        assert!(studio.limb_release() && !studio.can_undo());

        // One scar on the arm, and one from the body onto it.
        let flesh = studio.armature.compile().unwrap();
        let scar = |from: Vec3, to: Vec3| {
            let points = (0..=10).map(|i| from.lerp(to, i as f32 / 10.0));
            laid(&flesh, 0.02, points)
        };
        studio.strokes = vec![vec![
            scar(Vec3::new(0.2, 0.6, 0.04), Vec3::new(0.3, 0.6, 0.04)),
            scar(Vec3::new(0.0, 0.6, 0.12), Vec3::new(0.25, 0.6, 0.04)),
        ]];
        let length = |scar: &Scar, flesh: &Field| -> f32 {
            let strand = scar.strand(flesh);
            let links = strand.points().windows(2);
            links.map(|l| l[0].position.distance(l[1].position)).sum()
        };
        let old_scars: f32 = studio.strokes[0].iter().map(|s| length(s, &flesh)).sum();

        // To the front of the body, and lower.
        let from = press(&mut studio);
        let to = camera.locate(Vec3::new(0.0, 0.3, 0.12));
        let start = camera.locate(Vec3::new(0.12, 0.6, 0.0));
        for i in 1..=20 {
            let by = minus(to, start).map(|side| side * i as f32 / 20.0);
            assert!(studio.limb_drag(&camera, plus(from, by)));
        }
        assert!(studio.limb_release());
        let now = names.map(|name| place(&studio, name));
        assert!(now[1].distance(Vec3::new(0.0, 0.3, 0.3)) < 0.02, "{now:?}");
        // Still as long, and still bent.
        for (a, b) in [(0, 1), (1, 2), (0, 2)] {
            let long = [old, now].map(|places| places[a].distance(places[b]));
            assert!((long[0] - long[1]).abs() < 2e-3, "{long:?}");
        }
        // The scar that crossed over is in two, and none is pulled long.
        let flesh = studio.armature.compile().unwrap();
        assert_eq!(studio.strokes[0].len(), 3);
        let scars: f32 = studio.strokes[0].iter().map(|s| length(s, &flesh)).sum();
        assert!(scars < old_scars * 1.05, "{scars} from {old_scars}");
        let twin = place(&studio, "arm_right.1");
        assert!(twin.distance(mirrored(now[1])) < 2e-3);
        studio.undo();
        assert_eq!(studio.strokes[0].len(), 2);
        for (name, old) in names.iter().zip(old) {
            assert!(place(&studio, name).distance(old) < 1e-4);
        }
        // Only the scars are left to undo.
        studio.undo();
        assert!(!studio.can_undo());
        let body = studio.handle_named("body.0").unwrap();
        assert!(!studio.limb_press(body, &camera, from));
    }

    #[test]
    fn an_arm_follows_the_edge_of_the_body() {
        let file = format!("flesh-limb-edge-{}.flesh", std::process::id());
        let path = std::env::temp_dir().join(file);
        std::fs::write(&path, BEAST).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let handle = studio.handle_named("arm_left.0").unwrap();
        let old = studio.handles[handle].position;
        let from = camera.locate(old);
        assert!(studio.limb_press(handle, &camera, from));
        // Down, and well outside of the body.
        let to = camera.locate(old + Vec3::new(0.1, -0.3, 0.0));
        assert!(studio.limb_drag(&camera, to));
        assert!(studio.limb_release());
        let now = place(&studio, "arm_left.0");
        assert!((old.y - now.y - 0.3).abs() < 0.03, "{old} {now}");
    }
}
