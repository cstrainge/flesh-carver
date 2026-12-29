//! Combing: a drag over the locks of hair lays them along the way of the hand.

use flesh_kernel::{Field, Scar, Vec2, Vec3, mirrored};
use rayon::prelude::*;

use super::{
    Change, Studio,
    locks::{Grab, HairWay, PLACES, Which, hung, seed},
};
use crate::{
    OrbitCamera,
    hair::{evenly, pushed_out, thickness},
};

/// How far the comb goes at once, relative to its size.
const STEP: f32 = 0.25;
/// How far beside the hair it can start, next to its size.
const BESIDE: f32 = 4.0;
const MOST_STEPS: f32 = 64.0;
/// How much of a kink one round takes out of the hair under the comb.
const SMOOTHS: f32 = 0.1;

/// The hair while a comb goes through it.
pub(super) struct Combing {
    last: Vec2,
    /// How big it is in the image.
    radius: f32,
    /// All strokes as they were.
    before: Vec<Vec<Scar>>,
    /// The body at rest, where both sides are the same.
    rest: Option<Field>,
    threads: Vec<Thread>,
    has_changed: bool,
}

/// Where a lock is in the comb.
#[derive(Clone, Copy)]
struct Hold {
    /// How far that is from the root, along the hair.
    along: f32,
    /// How far from the middle of the comb, in the image.
    aside: Vec2,
}

/// A thread on its way.
struct Held {
    run: Vec<Vec3>,
    hold: Option<Hold>,
}

/// The middle of a lock.
#[derive(Clone)]
struct Thread {
    which: Which,
    run: Vec<Vec3>,
    /// How far apart its places are, which a comb does not change.
    links: Vec<f32>,
    /// Where the comb has it, if it does.
    hold: Option<Hold>,
    /// How far away from the body they stay.
    thick: Vec<f32>,
    pair: Pair,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pair {
    Alone,
    /// It stays in the middle of the body.
    Middle,
    /// The thread on the other side.
    With(usize),
}

impl Thread {
    /// The link at some way from the root, and how far along that it is.
    fn link_at(&self, along: f32) -> (usize, f32) {
        let mut left = along;
        for (i, link) in self.links.iter().enumerate() {
            if left <= *link {
                return (i, left / link.max(1e-9));
            }
            left -= link;
        }
        (self.links.len() - 1, 1.0)
    }
}

impl Studio {
    /// Whether a drag combs hair instead of pulling out more.
    pub fn combs(&self) -> bool {
        self.hair.way == HairWay::Comb
    }

    pub fn hair_way(&self) -> HairWay {
        self.hair.way
    }

    pub fn set_hair_way(&mut self, way: HairWay) {
        self.drop_lock();
        self.hair.way = way;
    }

    /// How far it is from the middle of the comb to its edge.
    pub fn comb_width(&self) -> f32 {
        self.hair.comb * self.size
    }

    /// Where the comb is on the hair or the skin under a place of the image, or `None` if
    /// nothing is there.
    pub fn comb_place(&self, camera: &OrbitCamera, at: [f32; 2]) -> Option<Vec3> {
        let ray = camera.ray(at[0], at[1]);
        let comb = Comb::new(self, camera, at.into(), self.comb_width());
        // Hair in front of the skin comes first.
        let points = self.hair.shown.iter().flat_map(|lock| lock.points());
        let under = points.filter(|(p, _)| comb.off(*p).is_some());
        let hair = under.map(|(p, _)| comb.away(*p));
        let far = hair.fold(comb.skin, f32::min);
        far.is_finite()
            .then(|| comb.eye + ray * (far / ray.dot(comb.axes[2])))
    }

    /// Hair close to a place of the image. A hand that combs often starts beside it.
    fn hair_beside(&self, camera: &OrbitCamera, at: [f32; 2]) -> Option<Vec3> {
        let comb = Comb::new(self, camera, at.into(), self.comb_width());
        let points = self.hair.shown.iter().flat_map(|lock| lock.points());
        let points = points.map(|(p, _)| *p).filter(|p| comb.away(*p) > 0.0);
        let near = points.map(|p| (comb.gap(p), p));
        let near = near.filter(|(gap, _)| *gap < BESIDE);
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, p)| p)
    }

    /// Puts the comb down. Returns false if there is neither hair nor skin.
    pub fn comb_press(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        self.drop_lock();
        let place = self.comb_place(camera, at);
        let Some(place) = place.or_else(|| self.hair_beside(camera, at)) else {
            return false;
        };
        let rest = self.mirror.then(|| self.armature.compile().ok()).flatten();
        let mut threads: Vec<Thread> = Vec::new();
        for (i, which) in self.hair.which.iter().enumerate() {
            let (lock, shown) = (&self.strokes[which.0][which.1], self.hair.shown[i].points());
            let Some(&root) = lock.run(self.flesh()).first() else {
                continue;
            };
            // What the artist sees, which can be beside where it would be without the body.
            let seen = shown.iter().skip(1).map(|(p, _)| *p);
            let seen: Vec<Vec3> = std::iter::once(root).chain(seen).collect();
            let run = evenly(&seen, PLACES);
            let width = lock.dose() * lock.width();
            let along = |i: usize| i as f32 / (PLACES - 1) as f32;
            threads.push(Thread {
                which: *which,
                links: run.windows(2).map(|p| p[0].distance(p[1])).collect(),
                thick: (0..PLACES)
                    .map(|i| 0.8 * width * thickness(along(i)))
                    .collect(),
                run,
                hold: None,
                pair: Pair::Alone,
            });
        }
        for i in 0..threads.len() {
            let (stroke, side) = threads[i].which;
            let is_even = |rest| self.is_even_hair_at(rest, &self.strokes[stroke]);
            if side > 0 || !rest.as_ref().is_some_and(is_even) {
                continue;
            }
            if self.strokes[stroke].len() == 1 {
                threads[i].pair = Pair::Middle;
            } else if let Some(other) = threads.iter().position(|it| it.which == (stroke, 1)) {
                threads[i].pair = Pair::With(other);
                threads[other].pair = Pair::With(i);
            }
        }
        self.hair.grab = Some(Grab::Comb(Box::new(Combing {
            last: at.into(),
            radius: self.comb_radius(camera, place),
            before: self.strokes.clone(),
            rest,
            threads,
            has_changed: false,
        })));
        true
    }

    /// How big the comb is in the image, at some place.
    fn comb_radius(&self, camera: &OrbitCamera, place: Vec3) -> f32 {
        let edge = place + camera.axes()[0] * self.comb_width();
        let [middle, edge] = [place, edge].map(|p| Vec2::from(camera.locate(p)));
        middle.distance(edge)
    }

    /// Takes the comb through the hair to another place of the image.
    pub(super) fn comb_on(&mut self, combing: &mut Combing, camera: &OrbitCamera, at: [f32; 2]) {
        let (from, to) = (combing.last, Vec2::from(at));
        combing.last = to;
        // Where there is nothing under it, it is as big as it was.
        if let Some(place) = self.comb_place(camera, at) {
            combing.radius = self.comb_radius(camera, place);
        }
        self.comb_steps(combing, camera, from, to, STEP * combing.radius);
    }

    fn comb_steps(
        &mut self,
        combing: &mut Combing,
        camera: &OrbitCamera,
        from: Vec2,
        to: Vec2,
        step: f32,
    ) {
        let steps = (from.distance(to) / step.max(1e-5))
            .ceil()
            .clamp(1.0, MOST_STEPS);
        let way = (to - from) / steps;
        let width = self.comb_width();
        let combs: Vec<Comb> = (1..=steps as usize)
            .map(|i| Comb {
                way,
                ..Comb::new(self, camera, from.lerp(to, i as f32 / steps), width)
            })
            .collect();
        // How far one step goes in the creature.
        let far = self.comb_width() * way.length() / combing.radius.max(1e-9);
        let flesh = self.flesh();
        let moved: Vec<(f32, Held)> = combing
            .threads
            .par_iter()
            .map(|thread| {
                let mut now = Held {
                    run: thread.run.clone(),
                    hold: thread.hold,
                };
                for comb in &combs {
                    comb.pull(flesh, thread, &mut now, far);
                }
                let gaps = now.run.iter().zip(&thread.run);
                let gaps = gaps.map(|(a, b)| a.distance(*b));
                (gaps.fold(0.0, f32::max), now)
            })
            .collect();
        let far = |i: usize| moved[i].0;
        for (i, (_, now)) in moved.iter().enumerate() {
            let is_led = match combing.threads[i].pair {
                Pair::With(other) => (far(other), i) > (far(i), other),
                _ => false,
            };
            combing.threads[i].hold = now.hold.filter(|_| !is_led);
            if far(i) > 0.0 && !is_led {
                self.lay_thread(combing, i, &now.run);
            }
        }
    }

    /// Puts a lock where the comb took it, and its other side along with it.
    fn lay_thread(&mut self, combing: &mut Combing, i: usize, run: &[Vec3]) {
        let Thread { which, pair, .. } = combing.threads[i];
        let Some(mut lock) = self.strokes[which.0][which.1].bent(self.flesh(), run) else {
            return;
        };
        let rest = combing.rest.as_ref();
        if pair == Pair::Middle
            && let Some(rest) = rest
        {
            let mut even = lock.run(rest);
            let middle = even.first().map_or(0.0, |root| root.x);
            even.iter_mut().for_each(|p| p.x = middle);
            lock = lock.bent(rest, &even).unwrap_or(lock);
        }
        let mut laid = vec![(i, lock)];
        if let Pair::With(other) = pair
            && let Some(rest) = rest
        {
            let run: Vec<_> = laid[0].1.run(rest).into_iter().map(mirrored).collect();
            let (stroke, side) = combing.threads[other].which;
            let twin = self.strokes[stroke][side].bent(rest, &run);
            laid.extend(twin.map(|twin| (other, twin)));
        }
        for (i, lock) in laid {
            let thread = &mut combing.threads[i];
            thread.run = lock.run(self.flesh());
            let (stroke, side) = thread.which;
            let shown = self.hair.which.iter().position(|it| *it == thread.which);
            if let (Some(shown), Some(hung)) =
                (shown, hung(self.flesh(), &lock, seed(stroke, side)))
            {
                self.hair.shown[shown] = hung;
            }
            self.strokes[stroke][side] = lock;
        }
        combing.has_changed = true;
    }

    /// Lifts the comb, which makes one step to undo of the whole drag.
    pub(super) fn comb_lift(&mut self, combing: Combing) {
        if combing.has_changed {
            let change = Change::Scars(combing.before);
            self.changes.push((self.strokes.len(), change));
            self.undone.clear();
            self.courses.take();
        }
    }
}

/// The comb at one place of the image.
pub(super) struct Comb<'a> {
    camera: &'a OrbitCamera,
    axes: [Vec3; 3],
    eye: Vec3,
    at: Vec2,
    /// How far it went to get there.
    way: Vec2,
    width: f32,
    /// How far away the skin in its middle is, if there is any.
    skin: f32,
    /// What is farther away is behind the body.
    behind: f32,
}

impl<'a> Comb<'a> {
    pub fn new(studio: &Studio, camera: &'a OrbitCamera, at: Vec2, width: f32) -> Self {
        let (axes, eye) = (camera.axes(), camera.eye());
        let skin = studio.flesh.raycast(eye, camera.ray(at.x, at.y));
        let mut comb = Self {
            camera,
            axes,
            eye,
            at,
            way: Vec2::ZERO,
            width,
            skin: f32::INFINITY,
            behind: f32::INFINITY,
        };
        comb.skin = skin.map_or(f32::INFINITY, |skin| comb.away(skin));
        comb.behind = match skin {
            Some(_) => comb.skin + width,
            None => {
                let points = studio.hair.shown.iter().flat_map(|lock| lock.points());
                let under = points.filter(|(p, _)| comb.off(*p).is_some());
                let near = under.map(|(p, _)| comb.away(*p));
                near.fold(f32::INFINITY, f32::min) + 2.0 * width
            }
        };
        comb
    }

    fn away(&self, p: Vec3) -> f32 {
        (p - self.eye).dot(self.axes[2])
    }

    /// How far from the middle of the comb to its edge a place is, or `None` if it is not
    /// under it.
    pub fn off(&self, p: Vec3) -> Option<f32> {
        let away = self.away(p);
        if away <= 0.0 || away > self.behind {
            return None;
        }
        let off = self.gap(p);
        (off < 1.0).then_some(off)
    }

    /// How far a place is from the middle of the comb in the image, next to how big that is.
    fn gap(&self, p: Vec3) -> f32 {
        let at = Vec2::from(self.camera.locate(p));
        let edge = Vec2::from(self.camera.locate(p + self.axes[0] * self.width));
        at.distance(self.at) / at.distance(edge).max(1e-9)
    }

    /// Takes a lock along that has got into the comb. It stays as long as it is, and out of the
    /// body. When it is taut, it slips through the comb until its tip is out.
    fn pull(&self, flesh: &Field, thread: &Thread, now: &mut Held, step: f32) {
        let run = &mut now.run;
        let long: f32 = thread.links.iter().sum();
        let hold = now.hold.or_else(|| {
            let places = run.iter().enumerate().skip(1);
            let under = places.filter_map(|(i, p)| Some((i, self.off(*p)?)));
            let (i, _) = under.min_by(|a, b| a.1.total_cmp(&b.1))?;
            // The hair goes along from where it is now.
            let aside = Vec2::from(self.camera.locate(run[i])) - self.at;
            Some(Hold {
                along: thread.links[..i].iter().sum(),
                aside: aside + self.way,
            })
        });
        let Some(mut hold) = hold else {
            return;
        };
        let (i, part) = thread.link_at(hold.along);
        let held = run[i].lerp(run[i + 1], part);
        let thick = thread.thick[i];
        let to = self.at + hold.aside;
        let to = self.over(flesh, held, to, thick, step);
        for _ in 0..3 {
            let (i, part) = thread.link_at(hold.along);
            let link = thread.links[i];
            // The hair in the comb pulls what is before it along, down to the root.
            run[i + 1] = to + (run[i + 1] - to).normalize_or(self.axes[1]) * link * (1.0 - part);
            if i > 0 {
                run[i] = to + (run[i] - to).normalize_or(-self.axes[1]) * link * part;
            }
            for k in (1..i).rev() {
                let after = run[k + 1];
                run[k] = after + (run[k] - after).normalize_or(-self.axes[1]) * thread.links[k];
            }
            for k in 1..run.len() - 1 {
                if self.off(run[k]).is_some() {
                    let even = 0.5 * (run[k - 1] + run[k + 1]);
                    run[k] = run[k].lerp(even, SMOOTHS);
                }
            }
            // Then from the root on, because that stays. The rest trails behind.
            for k in 1..run.len() {
                let before = run[k - 1];
                let link = |p: Vec3| {
                    before + (p - before).normalize_or(self.axes[1]) * thread.links[k - 1]
                };
                run[k] = link(pushed_out(flesh, link(run[k]), thread.thick[k]));
            }
        }
        // As far as it did not get there, it slipped.
        let (i, part) = thread.link_at(hold.along);
        hold.along += run[i].lerp(run[i + 1], part).distance(to);
        now.hold = (hold.along < long).then_some(hold);
    }

    /// Where a bit of hair at `from` goes that the comb takes to a place of the image: over the
    /// skin if it lies on that, and else as far from the camera as it is.
    fn over(&self, flesh: &Field, from: Vec3, to: Vec2, thick: f32, step: f32) -> Vec3 {
        let ray = self.camera.ray(to.x, to.y);
        let free = self.eye + ray * (self.away(from) / ray.dot(self.axes[2]));
        let Some(hit) = flesh.raycast(self.eye, ray) else {
            return free;
        };
        let lifted = pushed_out(flesh, hit, thick);
        let is_beside = self.away(lifted) - self.away(free) < 2.0 * step;
        if is_beside { lifted } else { free }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::sculpt::tests::beast;

    const REACH: f32 = 0.013;

    fn furry(name: &str, roots: &[f32]) -> (Studio, OrbitCamera) {
        let (mut studio, camera, _) = beast(name);
        for x in roots {
            let root = Vec3::new(*x, 0.03, 0.1);
            let [a, b] = [root, root + Vec3::Y * 0.25].map(|p| Vec2::from(camera.locate(p)));
            assert!(studio.lock_press(&camera, a.to_array(), REACH));
            for i in 1..=20 {
                studio.lock_drag(&camera, a.lerp(b, i as f32 / 20.0).to_array());
            }
            studio.lock_release();
            studio.drop_lock();
        }
        (studio, camera)
    }

    fn comb(studio: &mut Studio, camera: &OrbitCamera, from: Vec3, to: Vec3) {
        let [a, b] = [from, to].map(|p| Vec2::from(camera.locate(p)));
        assert!(studio.comb_press(camera, a.to_array()));
        for i in 1..=10 {
            studio.lock_drag(camera, a.lerp(b, i as f32 / 10.0).to_array());
        }
        studio.lock_release();
    }

    fn lines(studio: &Studio) -> Vec<Vec<Vec3>> {
        let strokes = studio.strokes.iter().flatten();
        strokes.map(|lock| lock.run(&studio.flesh)).collect()
    }

    fn long(line: &[Vec3]) -> f32 {
        line.windows(2).map(|p| p[0].distance(p[1])).sum()
    }

    #[test]
    fn hair_goes_with_the_comb_and_stays_as_long() {
        let (mut studio, camera) = furry("comb", &[0.05]);
        let before = lines(&studio);
        assert_eq!(before.len(), 2);
        let middle = before[0][5];
        comb(&mut studio, &camera, middle, middle + Vec3::X * 0.2);
        let after = lines(&studio);
        assert!(after[0][9].x > before[0][9].x + 0.03, "{after:?}");
        assert!(after[0][0].distance(before[0][0]) < 1e-4);
        assert!((long(&after[0]) / long(&before[0]) - 1.0).abs() < 0.03);
        // Both sides, as one step.
        for (a, b) in after[0].iter().zip(&after[1]) {
            assert!(mirrored(*a).distance(*b) < 2e-3, "{a} and {b}");
        }
        studio.undo();
        assert_eq!(lines(&studio), before);
        studio.redo();
        assert_eq!(lines(&studio), after);

        studio.set_mirror(false);
        let middle = after[0][5];
        comb(&mut studio, &camera, middle, middle - Vec3::Y * 0.2);
        // One can start beside it, and far away the view turns.
        let tip = lines(&studio)[0][9];
        assert!(studio.comb_press(&camera, camera.locate(tip + Vec3::X * 0.08)));
        studio.lock_release();
        assert!(!studio.comb_press(&camera, camera.locate(tip + Vec3::X * 0.6)));
        assert_eq!(lines(&studio)[1], after[1]);
        assert_ne!(lines(&studio)[0], after[0]);
    }

    #[test]
    fn a_lock_in_the_middle_stays_there_while_the_mirror_is_on() {
        let (mut studio, camera) = furry("comb-middle", &[0.0]);
        let before = lines(&studio);
        assert_eq!(before.len(), 1);
        let middle = before[0][5];
        comb(&mut studio, &camera, middle, middle + Vec3::X * 0.2);
        assert!(lines(&studio)[0].iter().all(|p| p.x.abs() < 2e-3));
        studio.set_mirror(false);
        comb(&mut studio, &camera, middle, middle + Vec3::X * 0.2);
        assert_eq!(lines(&studio).len(), 1);
        assert!(lines(&studio)[0][9].x > 0.03);
    }

    /// Not a test: `cargo test --release -p flesh-viewport comb_costs -- --ignored --nocapture`.
    #[test]
    #[ignore = "it only measures"]
    fn comb_costs() {
        let (mut studio, camera) = furry("comb-costs", &[0.05]);
        studio.set_mirror(false);
        let lock = studio.strokes.iter().flatten().next().unwrap().clone();
        for count in [100, 1000] {
            studio.strokes = vec![vec![lock.clone()]; count];
            studio.comb();
            let middle = lines(&studio)[0][5];
            let at = |x: f32| camera.locate(middle + Vec3::X * x);
            assert!(studio.comb_press(&camera, at(0.0)));
            let start = std::time::Instant::now();
            for i in 1..=20 {
                studio.lock_drag(&camera, at(0.01 * i as f32));
            }
            println!("{count} locks: {:?} a step", start.elapsed() / 20);
            studio.lock_release();
        }
    }

    #[test]
    fn a_comb_along_a_lock_lays_it_that_way() {
        let (mut studio, camera) = furry("comb-down", &[0.05]);
        studio.set_mirror(false);
        let line = lines(&studio)[0].clone();
        // From the root down over the body and past where it ends.
        comb(&mut studio, &camera, line[1], line[0] - Vec3::Y * 0.4);
        let after = lines(&studio)[0].clone();
        assert!(after[9].y < after[0].y - 0.6 * long(&line), "{after:?}");
        assert!((long(&after) / long(&line) - 1.0).abs() < 0.03);
        for p in &after[2..] {
            assert!(studio.flesh.distance(*p).value > 0.0, "{p} is in the body");
        }
    }

    #[test]
    fn hair_behind_the_body_is_left_alone() {
        let (mut studio, mut camera) = furry("comb-behind", &[0.05]);
        studio.set_mirror(false);
        let before = lines(&studio);
        camera.yaw += std::f32::consts::PI;
        // Close to the root, where the body is in the way.
        let near = before[0][1];
        assert!(studio.comb_press(&camera, camera.locate(near)));
        let to = camera.locate(near - Vec3::X * 0.03);
        studio.lock_drag(&camera, to);
        studio.lock_release();
        assert!(lines(&studio)[0][1].distance(before[0][1]) < 1e-4);
    }
}
