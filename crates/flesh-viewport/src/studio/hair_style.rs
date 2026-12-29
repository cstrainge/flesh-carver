//! What hair is like: waves, clumps and colors, for one lock or all that a brush goes over.

use flesh_kernel::{HairLook, Scar, Vec2, Vec3};

use super::{
    Change, Studio,
    combing::Comb,
    locks::{Grab, HairWay, Which},
};
use crate::{Dial, OrbitCamera};

const STEP: f32 = 0.5;
const MOST_STEPS: f32 = 32.0;

/// Hair while it gets another look.
pub(super) struct Styling {
    last: Vec2,
    /// All strokes as they were.
    before: Vec<Vec<Scar>>,
}

impl Studio {
    /// Whether a drag gives hair the look that is set.
    pub fn styles_hair(&self) -> bool {
        self.hair.way == HairWay::Style
    }

    /// Puts the brush down that gives hair its look. Returns false if there is neither hair nor
    /// skin.
    pub fn style_press(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        self.drop_lock();
        if self.comb_place(camera, at).is_none() {
            return false;
        }
        self.hair.grab = Some(Grab::Styling(Box::new(Styling {
            last: at.into(),
            before: self.strokes.clone(),
        })));
        self.style_under(camera, at.into());
        true
    }

    pub(super) fn style_on(&mut self, styling: &mut Styling, camera: &OrbitCamera, at: [f32; 2]) {
        let (from, to) = (styling.last, Vec2::from(at));
        let Some(place) = self.comb_place(camera, at) else {
            styling.last = to;
            return;
        };
        let edge = place + camera.axes()[0] * self.comb_width();
        let [a, b] = [place, edge].map(|p| Vec2::from(camera.locate(p)));
        let step = (STEP * a.distance(b)).max(1e-5);
        let steps = (from.distance(to) / step).ceil().clamp(1.0, MOST_STEPS);
        for i in 1..=steps as usize {
            self.style_under(camera, from.lerp(to, i as f32 / steps));
        }
        styling.last = to;
    }

    fn style_under(&mut self, camera: &OrbitCamera, at: Vec2) {
        let comb = Comb::new(self, camera, at, self.comb_width());
        let all = self.hair.which.iter().zip(&self.hair.shown);
        let under =
            all.filter(|(_, lock)| lock.points().iter().any(|(p, _)| comb.off(*p).is_some()));
        let under = under.map(|(which, _)| *which).collect();
        self.style(under);
    }

    /// Gives these locks the look that is set, and with the mirror on their other sides too.
    fn style(&mut self, locks: Vec<Which>) {
        let look = self.hair.look;
        for (stroke, side) in locks {
            let sides = &mut self.strokes[stroke];
            for (i, lock) in sides.iter_mut().enumerate() {
                if (i == side || self.mirror) && lock.look() != look {
                    *lock = lock.with_look(look);
                }
            }
        }
        // Only their looks are different, so none of them has to be laid again.
        for (which, lock) in self.hair.which.iter().zip(&mut self.hair.shown) {
            lock.set_look(self.strokes[which.0][which.1].look());
        }
    }

    pub(super) fn style_lift(&mut self, styling: Styling) {
        if styling.before != self.strokes {
            let change = Change::Scars(styling.before);
            self.changes.push((self.strokes.len(), change));
            self.undone.clear();
            self.courses.take();
        }
    }

    /// Gives all hair the look that is set, as one step to undo.
    pub fn style_all(&mut self) {
        self.drop_lock();
        let before = self.strokes.clone();
        self.style(self.hair.which.clone());
        self.style_lift(Styling {
            last: Vec2::ZERO,
            before,
        });
    }

    /// The look of the picked lock, or the one that the next hair gets.
    pub(super) fn hair_look(&self) -> HairLook {
        self.picked_lock().map_or(self.hair.look, Scar::look)
    }

    pub(super) fn look_dials(&self) -> Vec<Dial> {
        let look = self.hair_look();
        let parts = [
            ("Waves", look.wave),
            ("Tightness", look.tight),
            ("Clumps", look.clump),
            ("Frizz", look.frizz),
            ("Flyaways", look.stray),
            ("Fur", look.fur),
        ];
        let dial = |(label, value): (&str, f32)| Dial {
            label: label.to_owned(),
            value,
            range: [0.0, 1.0],
        };
        parts.map(dial).into()
    }

    pub(super) fn set_look_dial(&mut self, index: usize, value: f32) {
        let mut look = self.hair_look();
        let part = match index {
            0 => &mut look.wave,
            1 => &mut look.tight,
            2 => &mut look.clump,
            3 => &mut look.frizz,
            4 => &mut look.stray,
            _ => &mut look.fur,
        };
        *part = value;
        self.set_hair_look(look);
    }

    /// The colors of hair at the skin and at its tips.
    pub fn hair_colors(&self) -> [Vec3; 2] {
        let look = self.hair_look();
        [look.root, look.tip]
    }

    /// Changes both, as part of what [`lock_release`](Self::lock_release) ends.
    pub fn set_hair_colors(&mut self, [root, tip]: [Vec3; 2]) {
        self.set_hair_look(HairLook {
            root,
            tip,
            ..self.hair_look()
        });
    }

    /// The picked lock gets it, and so does the next hair.
    fn set_hair_look(&mut self, look: HairLook) {
        self.hair.look = look.tamed();
        self.tune_lock(|lock| lock.with_look(look));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::sculpt::tests::beast;

    const PURPLE: Vec3 = Vec3::new(0.2, 0.04, 0.4);

    fn painted(name: &str) -> (Studio, OrbitCamera, std::path::PathBuf) {
        let (mut studio, camera, path) = beast(name);
        studio.set_hair_way(HairWay::Paint);
        let at = [-0.05, 0.0, 0.05].map(|x| camera.locate(Vec3::new(x, 0.0, 0.1)));
        assert!(studio.hair_press(&camera, at[0], false));
        studio.lock_drag(&camera, at[1]);
        studio.lock_drag(&camera, at[2]);
        studio.lock_release();
        assert!(studio.locks_of_hair().len() > 5);
        (studio, camera, path)
    }

    fn looks(studio: &Studio) -> Vec<HairLook> {
        studio.strokes.iter().flatten().map(Scar::look).collect()
    }

    #[test]
    fn a_brush_gives_hair_its_look_and_the_file_keeps_it() {
        let (mut studio, camera, path) = painted("style");
        let first = looks(&studio);
        let runs: Vec<_> = studio
            .locks_of_hair()
            .iter()
            .map(|l| l.points().to_vec())
            .collect();
        studio.set_hair_way(HairWay::Style);
        studio.set_lock_dial(0, 0.05);
        studio.set_lock_dial(1, 0.6);
        studio.set_lock_dial(5, 0.3);
        studio.set_hair_colors([Vec3::ZERO, PURPLE]);
        assert_eq!(looks(&studio), first, "nothing was brushed yet");
        assert!(studio.style_press(&camera, camera.locate(Vec3::new(0.03, 0.0, 0.1))));
        studio.lock_release();
        let is_new = |look: &HairLook| look.tip == PURPLE && look.wave == 0.6;
        let brushed = looks(&studio);
        let count = brushed.iter().filter(|look| is_new(look)).count();
        assert!(
            count > 0 && count < first.len(),
            "{count} of {}",
            first.len()
        );
        // It lies as it did.
        let now: Vec<_> = studio
            .locks_of_hair()
            .iter()
            .map(|l| l.points().to_vec())
            .collect();
        assert_eq!(now, runs);

        studio.undo();
        assert_eq!(looks(&studio), first);
        studio.style_all();
        assert!(looks(&studio).iter().all(is_new));
        studio.save().unwrap();
        let opened = flesh_creature::Document::open(&path).unwrap();
        assert_eq!(looks(&Studio::open(opened).unwrap()), looks(&studio));
        studio.undo();
        assert_eq!(looks(&studio), first);
    }

    #[test]
    fn the_picked_lock_changes_and_the_next_hair_is_like_it() {
        let (mut studio, _, _) = painted("style-pick");
        let first = looks(&studio);
        studio.set_hair_way(HairWay::Pull);
        studio.hair.set_picked((studio.strokes.len() - 1, 0));
        studio.set_lock_dial(3, 0.7);
        studio.set_hair_colors([Vec3::ZERO, PURPLE]);
        studio.lock_release();
        assert_eq!(studio.hair.look.wave, 0.7);
        let now = looks(&studio);
        assert_eq!(now.last().map(|look| look.tip), Some(PURPLE));
        assert_eq!(now[0], first[0]);
        studio.undo();
        assert_eq!(looks(&studio), first);
    }
}
