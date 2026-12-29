//! Putting guts in a creature: soft things that hold its skin out from inside.

use std::{f32::consts::TAU, sync::Arc};

use flesh_creature::Called;
use flesh_kernel::{PosedSac, Sac, Side, Vec3, twin_name};

use super::Studio;
use crate::OrbitCamera;

/// This close to the middle of a limb in the middle, one is meant to be in both halves.
const MIDDLE: f32 = 0.25;
/// Points around an outline.
const ROUND: usize = 48;

/// One in hand.
pub(super) struct SacGrab {
    /// As it was when it was taken hold of.
    sac: Sac,
    hit: Vec3,
    facing: Vec3,
    has_moved: bool,
}

impl Studio {
    /// Whether the Fat tool puts guts in instead of making flesh plumper.
    pub fn stuffs(&self) -> bool {
        self.stuffs
    }

    pub fn stuff(&mut self, stuffs: bool) {
        self.stuffs = stuffs;
    }

    /// The one that was in hand last.
    pub fn picked_sac(&self) -> Option<&Sac> {
        let picked = self.sac_in_hand.as_ref()?;
        let mut sacs = self.armature.sacs().iter();
        sacs.find(|sac| sac.name == *picked)
    }

    /// Where one would be if it were full, which is easier to take hold of when it is not.
    fn room_of(&self, sac: &Sac) -> Option<PosedSac> {
        let full = sac.full.max(1.0);
        Sac {
            full,
            ..sac.clone()
        }
        .place(&self.flesh)
    }

    /// Takes hold of the one under a ray, or puts a new one below the skin there. Returns false
    /// if there is no flesh.
    pub fn sac_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let eye = camera.eye();
        let Some(hit) = self.seen().raycast(eye, ray) else {
            return false;
        };
        let under = self.armature.sacs().iter().filter_map(|sac| {
            let away = self.room_of(sac)?.raycast(eye, ray)?;
            Some((sac, away))
        });
        let under = under.min_by(|a, b| a.1.total_cmp(&b.1));
        // Not one on the far side of the body.
        let (_, size) = self.flesh.bounding_sphere();
        let is_near = |away: f32| away < hit.distance(eye) + 0.1 * size;
        let under = under.filter(|(_, away)| is_near(*away));
        let sac = match under.map(|(sac, _)| sac.clone()) {
            Some(sac) => sac,
            None => {
                let Some(sac) = Sac::below("sac", &self.flesh, hit) else {
                    return false;
                };
                let Some(sac) = self.put_in(sac) else {
                    return false;
                };
                sac
            }
        };
        self.sac_in_hand = Some(sac.name.clone());
        let [_, _, facing] = camera.axes();
        self.sac_grab = Some(SacGrab {
            sac,
            hit,
            facing,
            has_moved: false,
        });
        true
    }

    /// In the middle of a limb in the middle, unless it is clearly on one side.
    fn centered(&self, mut sac: Sac) -> Sac {
        let home = self.armature.find(&sac.home);
        let is_middle = home.is_some_and(|home| self.armature.is_in_middle(home));
        if self.mirror && is_middle && sac.at.x.abs() < MIDDLE {
            sac.at.x = 0.0;
        }
        sac
    }

    /// Adds one, and its twin if the mirror is on, as one step to undo.
    fn put_in(&mut self, sac: Sac) -> Option<Sac> {
        let sac = self.centered(sac);
        let twin = sac.twin(&self.armature).filter(|_| self.mirror);
        self.hold_all();
        let name: Arc<str> = if let Some(document) = &mut self.document {
            let side = Side::of(&sac.home).unwrap_or(match sac.at.x > 0.0 {
                true => Side::Left,
                false => Side::Right,
            });
            let called = match twin {
                Some(_) => Called::On(side),
                None => Called::Alone,
            };
            let added = document.add_sac(&sac, called);
            if let Some((twin, name)) = twin.zip(added.as_ref()) {
                document.also(|document| document.add_sac(&twin, Called::TwinOf(name)));
            }
            let armature = document.build().armature;
            let Some((name, armature)) = added.zip(armature) else {
                self.drop_joint();
                return None;
            };
            self.armature = armature;
            name.into()
        } else {
            let is_free = |name: &str| self.armature.sacs().iter().all(|sac| *sac.name != *name);
            let mut names = (1..).map(|i| format!("sac{i}"));
            let name: Arc<str> = names.find(|name| is_free(name))?.into();
            let sac = Sac {
                name: name.clone(),
                ..sac
            };
            self.armature.add_sac(sac);
            name
        };
        self.reshaped();
        self.drop_joint();
        let mut sacs = self.armature.sacs().iter();
        sacs.find(|sac| sac.name == name).cloned()
    }

    /// Changes one, and its twin if the mirror is on. Returns false if the creature's file
    /// keeps that from changing. Finish with [`sac_release`](Self::sac_release).
    pub fn set_sac(&mut self, sac: Sac) -> bool {
        let other = twin_name(&sac.name).filter(|_| self.mirror);
        let other = other.and_then(|name| {
            let mut sacs = self.armature.sacs().iter();
            sacs.find(|sac| *sac.name == *name)
                .map(|sac| sac.name.clone())
        });
        let sac = match other {
            // It must not lose its twin on the way across.
            Some(_) => sac,
            None => self.centered(sac),
        };
        let twin = other.and_then(|name| {
            let twin = sac.twin(&self.armature)?;
            Some(Sac { name, ..twin })
        });
        self.hold_all();
        if let Some(document) = &mut self.document {
            if !document.set_sac(&sac) {
                return false;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_sac(&twin));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        } else {
            self.armature.set_sac(sac);
            if let Some(twin) = twin {
                self.armature.set_sac(twin);
            }
        }
        self.reshaped();
        true
    }

    /// Moves the one in hand along with the pointer.
    pub fn sac_drag(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let Some(mut grab) = self.sac_grab.take() else {
            return true;
        };
        let ahead = (grab.hit - origin).dot(grab.facing) / ray.dot(grab.facing);
        let mut is_done = true;
        if ahead > 0.0 && ahead.is_finite() {
            let by = origin + ray * ahead - grab.hit;
            let (_, size) = self.flesh.bounding_sphere();
            // A click that shakes a little changes nothing.
            grab.has_moved |= by.length() > 0.004 * size;
            let moved = grab.sac.moved(&self.flesh, by).filter(|_| grab.has_moved);
            is_done = moved.is_none_or(|sac| self.set_sac(sac));
        }
        self.sac_grab = Some(grab);
        is_done
    }

    /// Lets go of it, as one step to undo.
    pub fn sac_release(&mut self) {
        self.sac_grab = None;
        self.drop_joint();
    }

    /// Takes out the one that was in hand last, on both sides if the mirror is on. Returns
    /// false if there is none, or if it comes from another creature.
    pub fn delete_sac(&mut self) -> bool {
        let Some(name) = self.picked_sac().map(|sac| sac.name.clone()) else {
            return false;
        };
        let twin = twin_name(&name).filter(|_| self.mirror);
        self.hold_all();
        let is_gone = if let Some(document) = &mut self.document {
            let is_gone = document.delete_sac(&name);
            if let Some(twin) = twin.filter(|_| is_gone) {
                document.also(|document| document.delete_sac(&twin));
            }
            if let Some(armature) = document.build().armature.filter(|_| is_gone) {
                self.armature = armature;
            }
            is_gone
        } else {
            twin.map(|twin| self.armature.remove_sac(&twin));
            self.armature.remove_sac(&name)
        };
        if is_gone {
            self.sac_in_hand = None;
            self.reshaped();
        }
        self.drop_joint();
        is_gone
    }

    /// Lines around the guts, to see where they are below the skin.
    pub fn sac_lines(&self) -> Vec<Vec<Vec3>> {
        let lumps = self.armature.sacs().iter().flat_map(|sac| {
            let is_picked = self.sac_in_hand.as_ref() == Some(&sac.name);
            // What is empty still has to be found again.
            let least = Sac {
                full: sac.full.max(0.15),
                ..sac.clone()
            };
            let room = self.room_of(sac).filter(|_| is_picked && sac.full < 1.0);
            least.place(&self.flesh).into_iter().chain(room)
        });
        let around = |lump: PosedSac| {
            [[Vec3::X, Vec3::Y], [Vec3::Y, Vec3::Z], [Vec3::Z, Vec3::X]].map(|[a, b]| {
                (0..=ROUND)
                    .map(|i| {
                        let (sin, cos) = (i as f32 / ROUND as f32 * TAU).sin_cos();
                        lump.center + lump.turn * (lump.size * (a * cos + b * sin))
                    })
                    .collect()
            })
        };
        lumps.flat_map(around).collect()
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::{Sac, Vec3};

    use crate::{OrbitCamera, Studio, clawed_arm};

    /// Where the skin is under a ray, as far as it is known by now.
    fn skin(studio: &mut Studio, eye: Vec3, ray: Vec3) -> f32 {
        studio.finish_clay();
        let hit = studio.flesh().raycast(eye, ray).unwrap();
        hit.distance(eye)
    }

    #[test]
    fn a_click_puts_guts_in_and_undo_takes_them_out() {
        let mut studio = Studio::new(clawed_arm());
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let eye = camera.eye();
        let joints = studio.handles();
        let at = joints[0].position.lerp(joints[1].position, 0.5);
        let ray = (at - eye).normalize();
        let bare = skin(&mut studio, eye, ray);
        assert!(!studio.sac_press(&camera, -ray), "there is nothing");
        assert!(studio.sac_press(&camera, ray));
        studio.sac_release();
        assert_eq!(studio.armature().sacs().len(), 1);
        let full = skin(&mut studio, eye, ray);
        assert!(full < bare - 1e-3, "the skin is held out: {bare} {full}");
        assert!(!studio.sac_lines().is_empty());

        // The same one is taken again, moved and filled.
        let was = studio.picked_sac().unwrap().clone();
        assert!(studio.sac_press(&camera, ray));
        let [side, ..] = camera.axes();
        let to = (at + side * 0.05 - eye).normalize();
        assert!(studio.sac_drag(eye, to));
        studio.sac_release();
        assert_eq!(studio.armature().sacs().len(), 1);
        assert_ne!(studio.picked_sac().unwrap().at, was.at);
        studio.undo();
        assert_eq!(studio.picked_sac(), Some(&was));
        assert!(studio.set_sac(Sac {
            full: 0.0,
            ..was.clone()
        }));
        studio.sac_release();
        assert!((skin(&mut studio, eye, ray) - bare).abs() < 1e-4);
        studio.undo();
        assert!((skin(&mut studio, eye, ray) - full).abs() < 1e-4);

        assert!(studio.delete_sac());
        assert!(studio.armature().sacs().is_empty());
        studio.undo();
        assert_eq!(studio.armature().sacs(), [was]);
        studio.undo();
        assert!(studio.armature().sacs().is_empty());
        assert!((skin(&mut studio, eye, ray) - bare).abs() < 1e-4);
    }
}
