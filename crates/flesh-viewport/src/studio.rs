use flesh_creature::{Document, SaveError};
use flesh_kernel::{
    Armature, Field, Follow, Hinge, JointId, Joints, Pose, Quat, Scar, ScarRelief, Strand, Vec3,
};

use crate::OrbitCamera;

/// What pulling a joint does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Poses the creature: the limb turns at its joints, like a real one.
    Move,
    /// Reshapes the body: the bones at the joint grow and shrink.
    #[default]
    Stretch,
}

/// A joint that can be grabbed, and where it is in the current pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handle {
    pub joint: JointId,
    pub position: Vec3,
}

/// Something that was undone.
enum Edit {
    Stroke(Vec<Scar>),
    Change(Change),
}

/// What to put back to undo or redo a pull on a joint.
enum Change {
    Shape(Armature),
    Pose(Pose),
}

/// A joint in the hand.
struct Grab {
    joint: JointId,
    mode: Mode,
    /// The body and pose when it was grabbed. Every pull starts over from here, so the
    /// result depends on where the joint is and not on the way there.
    before: Armature,
    pose: Pose,
    /// Where the joint was, and the way the camera faced. The joint slides in the
    /// plane these make.
    from: Vec3,
    facing: Vec3,
    /// From where the pointer took hold to the joint.
    offset: Vec3,
    moved: bool,
    /// The creature's file when it was grabbed, if it has one.
    text: Option<String>,
}

/// A creature on the table: its body, its pose, its scars, and the hand that
/// changes them.
pub struct Studio {
    armature: Armature,
    /// The creature's file. It takes the same moves as the armature.
    document: Option<Document>,
    /// The joints that can be grabbed.
    points: Vec<JointId>,
    joints: Joints,
    pose: Pose,
    flesh: Field,
    /// One entry per stroke. A stroke that slips off the flesh and lands
    /// elsewhere leaves several scars.
    strokes: Vec<Vec<Scar>>,
    /// What each pull on a joint replaced, with the number of strokes there were by
    /// then.
    changes: Vec<(usize, Change)>,
    undone: Vec<Edit>,
    handles: Vec<Handle>,
    grab: Option<Grab>,
    /// The strokes in the current pose.
    strands: Vec<Vec<Strand>>,
    scars: ScarRelief,
    brush: f32,
    /// Where the pointer last touched the flesh, and the smoothed tip behind it.
    touch: Option<(Vec3, Vec3)>,
}

impl Studio {
    const BRUSH: f32 = 0.0065;

    /// # Panics
    ///
    /// If the armature is not valid.
    pub fn new(armature: Armature, joints: Joints) -> Self {
        let flesh = armature.compile().expect("the armature is valid");
        let points = armature
            .joints(&Pose::default())
            .into_iter()
            .map(|(joint, _)| joint)
            .collect();
        let mut studio = Self {
            armature,
            document: None,
            points,
            joints,
            pose: Pose::default(),
            flesh,
            strokes: Vec::new(),
            changes: Vec::new(),
            undone: Vec::new(),
            handles: Vec::new(),
            grab: None,
            strands: Vec::new(),
            scars: ScarRelief::default(),
            brush: Self::BRUSH,
            touch: None,
        };
        studio.handles = studio.find_handles(&Pose::default());
        studio
    }

    /// Puts a creature from a file on the table. Moving its joints changes the
    /// file. Returns `None` if it has nothing to draw.
    pub fn open(document: Document) -> Option<Self> {
        let body = document.build();
        let mut studio = Self::new(body.armature?, Joints::default());
        // Only the artist's own points, not the bones that fill in the curves.
        let names = body.points.iter().map(|point| &point.joint);
        studio.points = names
            .filter_map(|name| studio.armature.find(name))
            .collect();
        studio.handles = studio.find_handles(&Pose::default());
        studio.document = Some(document);
        Some(studio)
    }

    /// The creature in its current pose, without scars.
    pub fn flesh(&self) -> &Field {
        &self.flesh
    }

    pub fn scars(&self) -> &ScarRelief {
        &self.scars
    }

    pub fn handles(&self) -> &[Handle] {
        &self.handles
    }

    /// The handle that shows up closest to a point of the image, if any is within
    /// `reach`. All in window heights, as for [`OrbitCamera::ray`].
    pub fn handle_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<usize> {
        let [_, _, forward] = camera.axes();
        let eye = camera.eye();
        self.handles
            .iter()
            .enumerate()
            .filter(|(_, handle)| (handle.position - eye).dot(forward) > 0.0)
            .map(|(i, handle)| {
                let [x, y] = camera.locate(handle.position);
                (i, (x - at[0]).hypot(y - at[1]))
            })
            .filter(|(_, away)| *away <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Takes hold of a handle with the pointer at `ray`.
    pub fn grab(&mut self, handle: usize, camera: &OrbitCamera, ray: Vec3, mode: Mode) {
        let Handle { joint, position } = self.handles[handle];
        let [_, _, facing] = camera.axes();
        let mut grab = Grab {
            joint,
            mode,
            before: self.armature.clone(),
            pose: self.pose.clone(),
            from: position,
            facing,
            offset: Vec3::ZERO,
            moved: false,
            text: self.document.as_ref().map(Document::text),
        };
        grab.offset = position - grab.under(camera.eye(), ray).unwrap_or(position);
        self.grab = Some(grab);
    }

    /// Moves the joint in hand to follow the pointer. The flesh and its scars come
    /// along. `follow` only matters when stretching.
    pub fn pull(&mut self, origin: Vec3, ray: Vec3, follow: Follow) {
        let Some(grab) = &mut self.grab else {
            return;
        };
        let Some(under) = grab.under(origin, ray) else {
            return;
        };
        let to = under + grab.offset;
        // Nothing holds the root, so moving it moves the whole creature.
        let (mode, follow) = match grab.mode {
            Mode::Move if grab.joint == Armature::ROOT => (Mode::Stretch, Follow::Limb),
            mode => (mode, follow),
        };
        if mode == Mode::Move {
            self.pose = grab
                .before
                .reach(&grab.pose, grab.joint, to, &self.joints, grab.facing);
        } else if let Some(document) = &mut self.document {
            let Some(armature) = stretch_file(document, grab, to, follow) else {
                return;
            };
            self.armature = armature;
        } else {
            self.armature = grab.before.clone();
            self.armature.move_joint(&grab.pose, grab.joint, to, follow);
        }
        grab.moved = true;
        self.repose();
    }

    /// Lets go of the joint in hand, and saves the creature if it has a file.
    ///
    /// The move stands even if saving fails, and the next save includes it.
    pub fn drop_joint(&mut self) -> Result<(), SaveError> {
        let Some(grab) = self.grab.take() else {
            return Ok(());
        };
        let mut saved = Ok(());
        let mut changed = grab.moved;
        let posed = grab.mode == Mode::Move && grab.joint != Armature::ROOT;
        if let Some(document) = &mut self.document
            && !posed
        {
            changed = grab.text != Some(document.text());
            saved = document.release();
        }
        if changed {
            let change = if posed {
                Change::Pose(grab.pose)
            } else {
                Change::Shape(grab.before)
            };
            self.changes.push((self.strokes.len(), change));
            self.undone.clear();
        } else if grab.moved {
            // It ended up back where it was.
            self.armature = grab.before;
            self.repose();
        }
        saved
    }

    fn hinge(&self) -> Option<Hinge> {
        self.joints.hinges.first().copied()
    }

    /// The angle of the hinge from rest.
    pub fn bend(&self) -> f32 {
        self.hinge()
            .map_or(0.0, |hinge| hinge.angle(self.pose.rotation(hinge.joint)))
    }

    /// Bends the hinge to an angle from rest, as far as it goes. Does nothing to
    /// a creature without one.
    pub fn set_bend(&mut self, angle: f32) {
        let Some(hinge) = self.hinge() else {
            return;
        };
        let [open, closed] = hinge.range;
        let turn = Quat::from_axis_angle(hinge.axis, angle.clamp(open, closed));
        self.pose.bend(hinge.joint, turn);
        self.repose();
    }

    /// Brings everything up to date with the body and its pose.
    fn repose(&mut self) {
        self.flesh = self
            .armature
            .compile_posed(&self.pose)
            .expect("moving joints keeps an armature valid");
        self.handles = self.find_handles(&self.pose);
        self.strands = self.strokes.iter().map(|s| self.trace(s)).collect();
        self.settle();
    }

    /// Bends the hinge to a point in its range: 0 is open and 1 is closed.
    pub fn set_flex(&mut self, amount: f32) {
        if let Some(hinge) = self.hinge() {
            let [open, closed] = hinge.range;
            self.set_bend(open + (closed - open) * amount);
        }
    }

    /// Where the hinge is in its range: 0 is open and 1 is closed.
    pub fn flex(&self) -> f32 {
        self.hinge().map_or(0.0, |hinge| {
            let [open, closed] = hinge.range;
            (self.bend() - open) / (closed - open)
        })
    }

    /// Makes the next stroke wider or narrower.
    pub fn resize_brush(&mut self, factor: f32) {
        self.brush = (self.brush * factor).clamp(0.002, 0.02);
    }

    /// Puts the brush down. Returns false if the ray misses the flesh.
    pub fn press(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let Some(hit) = self.flesh.raycast(origin, ray) else {
            return false;
        };
        self.strokes.push(Vec::new());
        self.strands.push(Vec::new());
        self.land(hit);
        true
    }

    /// Drags the brush to where a ray meets the flesh. Call it every few pixels
    /// of pointer travel, so the scar follows the surface in between.
    pub fn drag(&mut self, origin: Vec3, ray: Vec3) {
        if self.strokes.is_empty() {
            return;
        }
        let Some(hit) = self.flesh.raycast(origin, ray) else {
            self.lift();
            return;
        };
        match self.touch {
            // A leap means the brush slid past an edge onto something behind it.
            Some((last, tip)) if last.distance(hit) < 4.0 * self.brush => {
                // Trailing behind the pointer takes the shake out of the hand.
                let tip = tip.lerp(hit, 0.35);
                self.touch = Some((hit, tip));
                self.draw_to(tip);
            }
            Some(_) => {
                self.lift();
                self.land(hit);
            }
            None => self.land(hit),
        }
    }

    /// Finishes the stroke. One that never left its first spot leaves no scar.
    pub fn release(&mut self) {
        self.lift();
        if let Some(stroke) = self.strokes.last_mut() {
            stroke.retain(Scar::is_visible);
            if stroke.is_empty() {
                self.strokes.pop();
            } else {
                self.undone.clear();
            }
        }
        self.strands = self.strokes.iter().map(|s| self.trace(s)).collect();
        self.settle();
    }

    /// Takes back the latest scar or pull on a joint. A stretch also goes back in
    /// the creature's file, and stands even if saving that fails.
    pub fn undo(&mut self) -> Result<(), SaveError> {
        // A pull with as many strokes before it as there are now came last.
        let strokes = self.strokes.len();
        if let Some((_, before)) = self.changes.pop_if(|(then, _)| *then == strokes) {
            let reshaped = matches!(before, Change::Shape(_));
            let after = self.swap(before);
            self.undone.push(Edit::Change(after));
            if let Some(document) = &mut self.document
                && reshaped
            {
                document.undo()?;
            }
        } else if let Some(stroke) = self.strokes.pop() {
            self.undone.push(Edit::Stroke(stroke));
            self.strands.pop();
            self.settle();
        }
        Ok(())
    }

    /// Repeats what was undone last, like [`undo`](Self::undo).
    pub fn redo(&mut self) -> Result<(), SaveError> {
        match self.undone.pop() {
            Some(Edit::Stroke(stroke)) => {
                self.strands.push(self.trace(&stroke));
                self.strokes.push(stroke);
                self.settle();
            }
            Some(Edit::Change(after)) => {
                let reshaped = matches!(after, Change::Shape(_));
                let before = self.swap(after);
                self.changes.push((self.strokes.len(), before));
                if let Some(document) = &mut self.document
                    && reshaped
                {
                    document.redo()?;
                }
            }
            None => {}
        }
        Ok(())
    }

    /// Puts back an earlier or later body or pose, and returns the current one.
    fn swap(&mut self, change: Change) -> Change {
        let replaced = match change {
            Change::Shape(armature) => {
                Change::Shape(std::mem::replace(&mut self.armature, armature))
            }
            Change::Pose(pose) => Change::Pose(std::mem::replace(&mut self.pose, pose)),
        };
        self.repose();
        replaced
    }

    fn land(&mut self, hit: Vec3) {
        self.touch = Some((hit, hit));
        let mut scar = Scar::new(self.brush);
        scar.push(&self.flesh, hit);
        if let Some(stroke) = self.strokes.last_mut() {
            stroke.push(scar);
        }
        self.retrace();
    }

    /// Lets the tip catch up with the pointer and leaves the surface.
    fn lift(&mut self) {
        let Some((hit, tip)) = self.touch.take() else {
            return;
        };
        let steps = (tip.distance(hit) / Scar::spacing(self.brush)).ceil();
        for i in 1..=steps as usize {
            self.draw_to(tip.lerp(hit, i as f32 / steps));
        }
    }

    fn draw_to(&mut self, p: Vec3) {
        let spacing = Scar::spacing(self.brush);
        let (Some(stroke), Some(strands)) = (self.strokes.last_mut(), self.strands.last()) else {
            return;
        };
        let end = strands
            .last()
            .and_then(|strand| strand.points().last())
            .map(|point| point.position);
        if let (Some(scar), Some(end)) = (stroke.last_mut(), end)
            && end.distance(p) >= spacing
        {
            scar.push(&self.flesh, p);
            self.retrace();
        }
    }

    fn find_handles(&self, pose: &Pose) -> Vec<Handle> {
        self.armature
            .joints(pose)
            .into_iter()
            .filter(|(joint, _)| self.points.contains(joint))
            .map(|(joint, position)| Handle { joint, position })
            .collect()
    }

    fn trace(&self, stroke: &[Scar]) -> Vec<Strand> {
        stroke.iter().map(|scar| scar.strand(&self.flesh)).collect()
    }

    /// Updates the scar being painted, leaving the others alone.
    fn retrace(&mut self) {
        let (Some(stroke), Some(strands)) = (self.strokes.last(), self.strands.last_mut()) else {
            return;
        };
        if let Some(scar) = stroke.last() {
            strands.truncate(stroke.len() - 1);
            strands.push(scar.strand(&self.flesh));
        }
        self.settle();
    }

    fn settle(&mut self) {
        self.scars = ScarRelief::new(self.strands.iter().flatten());
    }
}

impl Grab {
    /// Where a ray meets the plane that the joint slides in.
    fn under(&self, origin: Vec3, ray: Vec3) -> Option<Vec3> {
        let t = (self.from - origin).dot(self.facing) / ray.dot(self.facing);
        (t.is_finite() && t > 0.0).then(|| origin + ray * t)
    }
}

/// Pulls a point in the creature's file so that it gets to `to` in the pose.
fn stretch_file(
    document: &mut Document,
    grab: &Grab,
    to: Vec3,
    follow: Follow,
) -> Option<Armature> {
    let name = grab.before.name(grab.joint);
    let mut goal = grab.before.rest_position(&grab.pose, grab.joint, to);
    let mut armature = None;
    // Bent curves change shape along the way, so see where the point lands and
    // correct. At rest the first try is right.
    for _ in 0..4 {
        if !document.drag(name, goal, follow == Follow::Limb) {
            break;
        }
        let built = document.build().armature?;
        let mut joints = built.joints(&grab.pose).into_iter();
        let (_, landed) = joints.find(|(joint, _)| *joint == grab.joint)?;
        let missed = to - landed;
        goal += built.rest_position(&grab.pose, grab.joint, to)
            - built.rest_position(&grab.pose, grab.joint, landed);
        armature = Some(built);
        if missed.length() < 3e-4 {
            break;
        }
    }
    armature
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OrbitCamera, clawed_arm};

    /// Drags in a straight line across the image, in window heights from its
    /// center.
    fn stroke(studio: &mut Studio, from: [f32; 2], to: [f32; 2]) -> bool {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let ray = |t: f32| {
            camera.ray(
                from[0] + (to[0] - from[0]) * t,
                from[1] + (to[1] - from[1]) * t,
            )
        };
        if !studio.press(camera.eye(), ray(0.0)) {
            return false;
        }
        for i in 1..=100 {
            studio.drag(camera.eye(), ray(i as f32 / 100.0));
        }
        studio.release();
        true
    }

    fn studio() -> Studio {
        let (arm, joints) = clawed_arm();
        Studio::new(arm, joints)
    }

    /// A stroke that runs through the elbow in the opening view.
    fn over_the_elbow(studio: &mut Studio) -> bool {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let [x, y] = camera.locate(Vec3::new(-0.06, -0.10, 0.0));
        stroke(studio, [x - 0.07, y + 0.035], [x + 0.07, y + 0.035])
    }

    #[test]
    fn a_drag_leaves_a_scar_that_survives_bending() {
        let mut studio = studio();
        assert!(over_the_elbow(&mut studio));
        let painted = studio.scars().points().len();
        assert!(painted > 15, "{painted} points");
        for flex in [0.0, 0.3, 0.7, 1.0] {
            studio.set_flex(flex);
            let widest = studio.strands[0][0]
                .points()
                .windows(2)
                .map(|link| link[0].position.distance(link[1].position))
                .fold(0.0, f32::max);
            assert!(widest < 0.012, "{widest} apart at {flex}");
        }
    }

    #[test]
    fn undo_and_redo_go_stroke_by_stroke() {
        let mut studio = studio();
        assert!(over_the_elbow(&mut studio));
        let scars = studio.scars().points().to_vec();
        studio.undo().unwrap();
        assert!(studio.scars().points().is_empty());
        studio.undo().unwrap();
        studio.redo().unwrap();
        assert_eq!(studio.scars().points(), scars);
        studio.redo().unwrap();
        assert_eq!(studio.scars().points(), scars);
    }

    #[test]
    fn clicks_and_misses_leave_nothing() {
        let mut studio = studio();
        assert!(!stroke(&mut studio, [-0.49, 0.49], [0.0, 0.0]));
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let [x, y] = camera.locate(Vec3::new(-0.06, -0.10, 0.0));
        assert!(studio.press(camera.eye(), camera.ray(x, y)));
        studio.release();
        assert!(studio.scars().points().is_empty());
        assert!(studio.strokes.is_empty());
    }

    fn handle(studio: &Studio, name: &str) -> usize {
        let joint = studio.armature.find(name).unwrap();
        studio
            .handles()
            .iter()
            .position(|h| h.joint == joint)
            .unwrap()
    }

    /// Drags a joint across the image, in window heights.
    fn haul(studio: &mut Studio, name: &str, by: [f32; 2], follow: Follow) {
        haul_in(studio, name, by, follow, Mode::Stretch);
    }

    /// Pulls a joint without stretching anything.
    fn swing(studio: &mut Studio, name: &str, by: [f32; 2]) {
        haul_in(studio, name, by, Follow::Limb, Mode::Move);
    }

    fn haul_in(studio: &mut Studio, name: &str, by: [f32; 2], follow: Follow, mode: Mode) {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let grabbed = handle(studio, name);
        let [x, y] = camera.locate(studio.handles()[grabbed].position);
        // Nobody hits the exact middle.
        let [x, y] = [x + 0.004, y - 0.003];
        assert_eq!(studio.handle_near(&camera, [x, y], 0.013), Some(grabbed));
        studio.grab(grabbed, &camera, camera.ray(x, y), mode);
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let ray = camera.ray(x + by[0] * t, y + by[1] * t);
            studio.pull(camera.eye(), ray, follow);
        }
        studio.drop_joint().unwrap();
    }

    #[test]
    fn a_grabbed_joint_stays_under_the_pointer() {
        for (flex, follow) in [(0.3, Follow::Limb), (1.0, Follow::Nothing)] {
            let mut studio = studio();
            studio.set_flex(flex);
            let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
            let wrist = handle(&studio, "wrist");
            let from = camera.locate(studio.handles()[wrist].position);
            haul(&mut studio, "wrist", [0.1, 0.07], follow);
            let to = camera.locate(studio.handles()[wrist].position);
            assert!((to[0] - from[0] - 0.1).abs() < 1e-4, "{from:?} {to:?}");
            assert!((to[1] - from[1] - 0.07).abs() < 1e-4, "{from:?} {to:?}");
        }
    }

    #[test]
    fn a_scar_holds_together_when_its_joint_moves() {
        let mut studio = studio();
        assert!(over_the_elbow(&mut studio));
        haul(&mut studio, "elbow", [0.0, -0.08], Follow::Nothing);
        let points = studio.strands[0][0].points();
        assert!(points.len() > 15);
        for link in points.windows(2) {
            assert!(link[0].position.distance(link[1].position) < 0.012);
        }
        for point in points {
            assert!(studio.flesh().distance(point.position).value.abs() < 1e-3);
        }
    }

    #[test]
    fn undo_takes_back_scars_and_moves_in_order() {
        let mut studio = studio();
        let look = |studio: &Studio| (studio.handles().to_vec(), studio.scars().points().to_vec());
        let mut history = vec![look(&studio)];
        haul(&mut studio, "thumb.tip", [-0.02, 0.0], Follow::Limb);
        history.push(look(&studio));
        assert!(over_the_elbow(&mut studio));
        history.push(look(&studio));
        haul(&mut studio, "elbow", [0.0, -0.05], Follow::Limb);
        history.push(look(&studio));
        haul(&mut studio, "index.tip", [0.05, 0.05], Follow::Limb);
        history.push(look(&studio));
        swing(&mut studio, "wrist", [0.0, 0.1]);
        history.push(look(&studio));
        haul(&mut studio, "wrist", [0.0, 0.1], Follow::Nothing);
        history.push(look(&studio));
        for past in history.iter().rev().skip(1) {
            studio.undo().unwrap();
            assert!(look(&studio) == *past);
        }
        for next in &history[1..] {
            studio.redo().unwrap();
            assert!(look(&studio) == *next);
        }
    }

    #[test]
    fn a_click_on_a_joint_changes_nothing() {
        let mut studio = studio();
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        studio.grab(3, &camera, camera.ray(0.0, 0.0), Mode::Stretch);
        studio.drop_joint().unwrap();
        assert!(studio.changes.is_empty());
    }

    #[test]
    fn moving_a_point_of_a_creature_changes_its_file() {
        let path = std::env::temp_dir().join(format!("studio-{}.flesh", std::process::id()));
        let source = include_str!("../../flesh-syntax/tests/fixtures/gaunt_stalker.flesh");
        std::fs::write(&path, source).unwrap();
        let read = || std::fs::read_to_string(&path).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(studio.handles().len() < studio.armature.joints(&Pose::default()).len());
        assert!(over_the_middle(&mut studio));

        let name = studio.armature.name(studio.points[1]).to_owned();
        let look = |studio: &Studio| (studio.handles().to_vec(), studio.scars().points().to_vec());
        let before = look(&studio);
        haul(&mut studio, &name, [0.06, 0.02], Follow::Limb);
        let after = look(&studio);
        let edited = read();
        assert!(before != after && edited != source);
        let reopened = Studio::open(Document::open(&path).unwrap()).unwrap();
        for (a, b) in reopened.handles().iter().zip(studio.handles()) {
            assert!(a.position.distance(b.position) < 1e-5);
        }

        // A pose is not part of the body, so the file stays as it is.
        let top = studio
            .armature
            .name(*studio.points.last().unwrap())
            .to_owned();
        swing(&mut studio, &top, [0.12, -0.05]);
        let posed = look(&studio);
        assert!(posed != after && read() == edited);
        // A bent creature still stretches to where the pointer is.
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let from = camera.locate(studio.handles()[1].position);
        haul(&mut studio, &name, [0.04, 0.03], Follow::Limb);
        let to = camera.locate(studio.handles()[1].position);
        assert!((to[0] - from[0] - 0.04).hypot(to[1] - from[1] - 0.03) < 1e-3);
        assert!(read() != edited);
        studio.undo().unwrap();
        assert!(look(&studio) == posed && read() == edited);
        studio.undo().unwrap();
        assert!(look(&studio) == after && read() == edited);

        studio.undo().unwrap();
        assert!(look(&studio) == before && read() == source);
        studio.redo().unwrap();
        assert!(look(&studio) == after && read() == edited);
        std::fs::remove_file(&path).unwrap();
    }

    fn over_the_middle(studio: &mut Studio) -> bool {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let [a, b] = [1, 2].map(|i| camera.locate(studio.handles()[i].position));
        let mix = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        stroke(studio, mix(0.2), mix(0.8))
    }
}
