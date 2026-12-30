//! Pulling the flesh of a limb out or in on one side of it.

use std::{f32::consts::TAU, sync::Arc};

use flesh_kernel::{Contour, Part, Root, Shaped, TaperedCapsule, Vec3, mirrored};

use crate::{
    OrbitCamera, Studio,
    shape::{FACING, pulled},
};

/// How many numbers go around a limb that never was pulled before.
const SPOKES: usize = 16;
/// How far apart the rows of one are, relative to how thick it is.
const STEP: f32 = 0.4;
/// A pull reaches at least this far around, relative to how thick the limb is there.
const LEAST_REACH: f32 = 0.35;
/// How far off the skin of the chosen limb can be, relative to how thick that is there.
const NEAR: f32 = 1.0;
/// A pull goes no further than this in either direction, relative to how far around it
/// reaches out, and to how thick the limb is there going in.
const FURTHEST: [f32; 2] = [0.7, 2.5];

/// How much more skin comes along, relative to how far a pull goes out or in, and to how far
/// it slides. With less for that, the skin ahead of it would fold.
const FLOW: [f32; 2] = [0.6, 1.4];
/// How far skin can go to the side while it comes out, relative to how much comes along and
/// to how thick the limb is.
const STRAIGHT: f32 = 0.6;
/// Muscles whose ends go less far than this stay as they are.
const LEAST_MOVE: f32 = 1e-4;

/// The side of a limb in the hand.
pub(crate) struct SidePull {
    hit: Vec3,
    facing: Vec3,
    /// The way out of the limb there.
    out: Vec3,
    /// The way on the screen that brings skin closer that faces the camera.
    up: Option<Vec3>,
    /// How far around it a small pull reaches.
    reach: f32,
    /// How far the skin of the limb is below the place that was taken hold of.
    gap: f32,
    limits: [f32; 2],
    /// The limb itself, and then the ones that make up the skin around the place with it.
    sheets: Vec<Sheet>,
    /// The muscles on any of them.
    muscles: Vec<Held>,
    /// The bone of the limb with the place, and where on it that is.
    place: Place,
}

/// A muscle as it was when the pull began.
struct Held {
    name: Arc<str>,
    /// Where its ends are written down to be, from their bones.
    offsets: [Vec3; 2],
    /// Where they are, and which way the side, the length and the front of their bones go.
    ends: [(Vec3, [Vec3; 3]); 2],
    /// Which of them is the one on the other side.
    twin: Option<usize>,
}

/// Which way everything around a pull goes. It is the same for all that is at a place, be it
/// the skin of one limb or another or the end of a muscle, or one would come out through the
/// other.
struct Push {
    hit: Vec3,
    middle: Vec3,
    reach: f32,
    out: Vec3,
    away: f32,
    by: f32,
    slide: Vec3,
}

impl Push {
    /// How much of the push there is at a place, from 0 to 1.
    fn at(&self, p: Vec3) -> f32 {
        let far = p.distance(self.middle) / self.reach;
        // The other side of a thin limb is close too, but it stays.
        let behind = (self.hit - p).dot(self.out);
        let same_side = (1.0 - behind / self.away).clamp(0.0, 1.0);
        (-0.5 * far * far).exp() * same_side
    }
}

/// The skin of a limb after a pull.
type Pulled = (Arc<str>, Arc<Contour>);

struct Place {
    bone: TaperedCapsule,
    span: [f32; 2],
    along: f32,
    around: f32,
    /// How far the place can go around without meeting its mirror image, to either side.
    room: [f32; 2],
}

/// The skin of a limb as it was when the pull began.
struct Sheet {
    limb: Arc<str>,
    contour: Arc<Contour>,
    knots: Vec<Knot>,
    /// Adds up with a number's own to the one on the other side of a limb in the middle.
    mirror: Option<usize>,
}

/// One number of a skin, in the pose that is seen.
struct Knot {
    /// On the skin.
    at: Vec3,
    /// The way out, along the limb and around it.
    ways: [Vec3; 3],
    /// How far out the skin is.
    away: f32,
    /// How far apart the rows are.
    step: f32,
}

/// What a pull does to one number.
#[derive(Clone, Copy, Default)]
struct Moved {
    bump: f32,
    out: f32,
    /// How many rows and how many numbers around the skin comes from.
    slid: [f32; 2],
}

impl Sheet {
    /// How far out the skin is between the numbers.
    fn away(&self, row: f32, spoke: f32) -> f32 {
        let spokes = self.contour.spokes();
        let rows = self.knots.len() / spokes;
        let row = row.clamp(0.0, (rows - 1) as f32);
        let spoke = spoke.rem_euclid(spokes as f32);
        let [i, j] = [row, spoke].map(|at| at.floor());
        let [down, across] = [through(row - i), through(spoke - j)];
        let knot = |k: usize, l: usize| {
            let row = (i as usize + k).saturating_sub(1).min(rows - 1);
            self.knots[row * spokes + (j as usize + l + spokes - 1) % spokes].away
        };
        (0..16)
            .map(|k| down[k / 4] * across[k % 4] * knot(k / 4, k % 4))
            .sum()
    }

    /// The skin after a pull that does this to each number.
    fn pulled(&self, moved: impl Fn(&Knot) -> Moved) -> Option<Arc<Contour>> {
        let spokes = self.contour.spokes();
        let moves: Vec<Moved> = self.knots.iter().map(moved).collect();
        self.contour.with(|i| {
            let (row, spoke) = (i / spokes, i % spokes);
            let own = moves[i];
            let twin = self.mirror.map_or(Moved::default(), |turn| {
                moves[row * spokes + (turn + spokes - spoke) % spokes]
            });
            // Where both sides pull, they share the skin.
            let level = (own.bump + twin.bump).max(1.0);
            let out = (own.out + twin.out) / level;
            let along = (own.slid[0] + twin.slid[0]) / level;
            let around = (own.slid[1] - twin.slid[1]) / level;
            let away = self.knots[i].away;
            let from = self.away(row as f32 - along, spoke as f32 - around);
            self.contour.numbers()[i] * (from - away + out) / away.max(1e-5)
        })
    }
}

/// How much each of four numbers in a row counts for a line that runs through them.
fn through(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        -t3 + 2.0 * t2 - t,
        3.0 * t3 - 5.0 * t2 + 2.0,
        -3.0 * t3 + 4.0 * t2 + t,
        t3 - t2,
    ]
    .map(|share| 0.5 * share)
}

/// The bones of a limb from its first point to its last.
struct Limb<'a> {
    name: Arc<str>,
    bones: Vec<&'a Part>,
    contour: Option<Arc<Contour>>,
}

impl Limb<'_> {
    /// The bone that has a row, and where on it.
    fn row(&self, row: usize, rows: usize) -> (usize, f32) {
        let at = row as f32 / (rows - 1) as f32 * self.bones.len() as f32;
        let bone = (at as usize).min(self.bones.len() - 1);
        (bone, at - bone as f32)
    }

    /// The skin of a limb that has none of its own, in the shape that it has. `level` is
    /// how thick its bones would be with one that is the same all over.
    fn level(&self, level: &[TaperedCapsule]) -> Option<Arc<Contour>> {
        let steps = self.bones.iter().map(|part| {
            let [a, b] = part.rest.radii();
            part.rest.length() / (STEP * a.min(b)).max(1e-4)
        });
        let steps = steps.fold(2.0, f32::max).ceil() as usize;
        let steps = steps.min((Contour::ROWS[1] - 1) / self.bones.len()).max(1);
        let rows = steps * self.bones.len() + 1;
        let numbers = (0..rows).flat_map(|row| {
            let (bone, t) = self.row(row, rows);
            let is = self.bones[bone].rest.radius(t);
            [is / level[bone].radius(t).max(1e-6); SPOKES]
        });
        Contour::new(numbers.collect(), SPOKES)
    }
}

impl SidePull {
    /// The skins of the limbs after a pull. The skin goes where the hand goes: out, in and to
    /// the side, and the further it goes, the more comes along.
    fn skins(&self, pull: Vec3) -> Option<(Vec<Pulled>, Push)> {
        // Only skin that faces the camera comes closer with a pull up, because nothing else
        // could bring it out.
        let pull = self.up.map_or(pull, |up| {
            let closer = pull.dot(up);
            // Which way is closer does not depend on how the camera looks at it.
            let way = self.facing * self.facing.dot(self.out).signum();
            pull + closer * (way - up)
        });
        let by = pull.dot(self.out);
        let slide = pull.reject_from_normalized(self.out);
        // What is under other flesh has to come out of that first.
        let by = by + by.clamp(0.0, self.gap);
        let [least, most] = self.limits;
        let by = by.clamp(least, most + self.gap);
        let place = &self.place;
        let own = &self.sheets[0];
        let bone = &place.bone;
        let away = bone.skin_at(place.along, place.around).1.max(1e-5);
        // In numbers of the skin, so that it goes around a round limb and not past it.
        let nearest = own.knots.iter();
        let nearest = nearest.min_by(|a, b| {
            let far = |knot: &Knot| knot.at.distance_squared(self.hit);
            far(a).total_cmp(&far(b))
        })?;
        let [_, along, across] = nearest.ways;
        let turn = (slide.dot(across) / away).clamp(-place.room[0], place.room[1]);
        let turn = turn.clamp(-1.0, 1.0);
        let slide = along * slide.dot(along) + across * turn * away;
        let reach = self
            .reach
            .hypot(FLOW[0] * by)
            .hypot(FLOW[1] * slide.length());
        let middle = self.hit - self.out * self.gap + slide;
        let mut push = Push {
            hit: self.hit - self.out * self.gap,
            middle,
            reach,
            out: self.out,
            away,
            by,
            slide,
        };
        // So that the skin at the place itself goes all the way.
        let went = {
            let out = 0.1 * away;
            let to = own.pulled(|knot| Moved {
                bump: 0.0,
                out: out * push.at(knot.at),
                slid: [0.0; 2],
            })?;
            let at = place.around + turn;
            let step = along.dot(slide) / bone.length().max(1e-5);
            let at = |contour: &Arc<Contour>| {
                let span = place.span;
                let bone = bone.clone().shaped(Some(Shaped {
                    contour: contour.clone(),
                    span,
                }));
                bone.skin_at((place.along + step).clamp(0.0, 1.0), at).1
            };
            (at(&to) - at(&own.contour)) / out
        };
        if went < 1e-3 {
            return None;
        }
        let by = by / went.clamp(0.25, 1.0);
        push.by = by;
        let skins = self.sheets.iter().enumerate().map(|(i, sheet)| {
            let around = sheet.contour.spokes() as f32 / TAU;
            let skin = sheet.pulled(|knot| {
                let bump = push.at(knot.at);
                let [out, along, across] = knot.ways;
                let away = knot.away.max(1e-5);
                // Its own skin goes around it, however round it is.
                let (slide_out, turn) = match i {
                    0 => (0.0, turn),
                    _ => (slide.dot(out), slide.dot(across) / away),
                };
                // With more than this, skin would run into itself.
                let most = STRAIGHT * reach.min(away);
                let turn = turn + by.clamp(-most, most) * self.out.dot(across) / away;
                let most = STRAIGHT * reach;
                let far = slide.dot(along) + by.clamp(-most, most) * self.out.dot(along);
                Moved {
                    bump,
                    out: bump * (by * self.out.dot(out) + slide_out),
                    slid: [bump * far / knot.step.max(1e-5), bump * turn * around],
                }
            })?;
            Some((sheet.limb.clone(), skin))
        });
        let skins = skins.collect::<Option<_>>()?;
        Some((skins, push))
    }

    /// The muscles that go along, with where their ends are from their bones then.
    fn strung(&self, push: &Push) -> Vec<(&str, [Vec3; 2])> {
        // How much of the push each end gets, and how far that takes it in its bone's frame.
        let moves = self.muscles.iter().map(|muscle| {
            muscle.ends.map(|(at, ways)| {
                let share = push.at(at);
                // Skin that comes out or goes in takes them along by itself.
                let by = share * push.slide;
                (share, Vec3::from(ways.map(|way| by.dot(way))))
            })
        });
        let moves: Vec<_> = moves.collect();
        let own = self.muscles.iter().zip(&moves);
        let strung = own.map(|(muscle, own)| {
            let twin = muscle.twin.map_or([(0.0, Vec3::ZERO); 2], |i| moves[i]);
            let by = [0, 1].map(|end| {
                let ((share, own), (other, twin)) = (own[end], twin[end]);
                // Where both sides pull, they share it, like the skin.
                (own + twin * Vec3::new(-1.0, 1.0, 1.0)) / (share + other).max(1.0)
            });
            let is_moved = by.iter().any(|by| by.length() > LEAST_MOVE);
            let offsets = [0, 1].map(|end| muscle.offsets[end] + by[end]);
            is_moved.then_some((&*muscle.name, offsets))
        });
        strung.flatten().collect()
    }
}

impl Studio {
    /// The limb that a part of the flesh belongs to, if it is one that can have a skin.
    fn limb_of(&self, part: &str) -> Option<Limb<'_>> {
        let (name, _) = part.rsplit_once('.')?;
        let bones: Vec<_> = (1..)
            .map_while(|i| self.flesh().part(&format!("{name}.{i}")))
            .collect();
        let is_soft = |part: &&Part| part.rest.length() > 0.0;
        if bones.is_empty() || !bones.iter().all(is_soft) {
            return None;
        }
        let contour = bones[0].rest.shape().map(|shaped| shaped.contour.clone());
        Some(Limb {
            name: name.into(),
            bones,
            contour,
        })
    }

    /// The skin of a limb, and for each of its numbers the place on the bone and the one on
    /// the skin.
    pub(crate) fn skin_places(&self, name: &str) -> Option<(String, Arc<Contour>, Vec<[Vec3; 2]>)> {
        let limb = self.limb_of(&format!("{name}.1"))?;
        let contour = limb.contour.clone()?;
        if !self.can_have_skin(&limb.name) {
            return None;
        }
        let [rows, spokes] = [contour.means().len(), contour.spokes()];
        let places = (0..rows * spokes).map(|i| {
            let (bone, t) = limb.row(i / spokes, rows);
            let around = (i % spokes) as f32 / spokes as f32 * TAU;
            let bone = &limb.bones[bone].posed;
            let on = bone.start().lerp(bone.end(), t);
            [on, bone.skin_at(t, around).0]
        });
        Some((limb.name.to_string(), contour, places.collect()))
    }

    /// Takes hold of the side of the limb under a ray. `None` if it cannot have a skin of
    /// its own.
    pub(crate) fn take_side(
        &self,
        camera: &OrbitCamera,
        ray: Vec3,
        chosen: Option<usize>,
    ) -> Option<SidePull> {
        self.document.as_ref()?;
        let hit = self.seen().raycast(camera.eye(), ray)?;
        let closest = |limb: &Limb<'_>| {
            let bones = limb.bones.iter().enumerate();
            let heights = bones.map(|(i, part)| (i, part.posed.coords(hit)));
            heights.min_by(|a, b| a.1.height.total_cmp(&b.1.height))
        };
        let chosen = chosen.and_then(|joint| self.limb_of(self.handle_name(joint)));
        let chosen = chosen.filter(|limb| {
            closest(limb).is_some_and(|(bone, at)| {
                let [a, b] = limb.bones[bone].posed.radii();
                at.height < NEAR * a.max(b)
            })
        });
        let is_chosen = chosen.is_some();
        let limb = chosen.or_else(|| {
            let weights = self.flesh().weights(hit, 0.0);
            let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
            // The end of a limb without a skin gets that of a head, which can have a mouth.
            let limb = self.limb_of(&part.name)?;
            let is_end = limb.bones.last().is_some_and(|last| last.name == part.name);
            (limb.contour.is_some() || !is_end).then_some(limb)
        })?;
        if !self.can_have_skin(&limb.name) {
            return None;
        }
        let contour = limb
            .contour
            .clone()
            .or_else(|| limb.level(&self.leveled(&limb)?))?;
        let (bone, at) = closest(&limb)?;
        let around = at.direction.x.atan2(at.direction.z);
        let posed = &limb.bones[bone].posed;
        let away = posed.skin_at(at.t, around).1;
        let long: f32 = limb.bones.iter().map(|part| part.rest.length()).sum();
        let reach = (self.pinch_size * long).max(LEAST_REACH * away);
        let on = posed.start().lerp(posed.end(), at.t);
        let out = (hit - on).reject_from_normalized(posed.frame()[1]);
        let out = out.normalize_or(posed.frame()[2]);
        let [_, up, facing] = camera.axes();
        let is_facing = out.reject_from_normalized(facing).length() < FACING;
        let name = limb.name.clone();
        let own = self.sheet(&limb, contour);
        let room = own.mirror.map_or([TAU; 2], |turn| {
            let mirrored = turn as f32 / own.contour.spokes() as f32 * TAU - around;
            let ahead = (mirrored - around).rem_euclid(TAU);
            [TAU - ahead, ahead].map(|gap| 0.25 * gap)
        });
        let mut sheets = vec![own];
        // Where limbs run into each other, the skin is that of all of them.
        if !is_chosen {
            sheets.extend(self.sheets_near(&name, hit, 2.0 * reach));
        }
        let muscles = self.muscles_on(&sheets);
        Some(SidePull {
            hit,
            facing,
            out,
            up: is_facing.then_some(up),
            reach,
            gap: at.height.max(0.0),
            limits: [-FURTHEST[0] * away, FURTHEST[1] * reach],
            sheets,
            muscles,
            place: Place {
                bone: limb.bones[bone].rest.clone(),
                span: [bone as f32, bone as f32 + 1.0].map(|at| at / limb.bones.len() as f32),
                along: at.t,
                around,
                room,
            },
        })
    }

    fn sheet(&self, limb: &Limb<'_>, contour: Arc<Contour>) -> Sheet {
        let [rows, spokes] = [contour.means().len(), contour.spokes()];
        let knots = (0..rows * spokes).map(|i| {
            let (bone, t) = limb.row(i / spokes, rows);
            let (sin, cos) = ((i % spokes) as f32 / spokes as f32 * TAU).sin_cos();
            let bone = &limb.bones[bone].posed;
            let [side, axis, front] = bone.frame_at(t);
            let (at, away) = bone.skin_at(t, sin.atan2(cos));
            Knot {
                at,
                ways: [side * sin + front * cos, axis, side * cos - front * sin],
                away,
                step: bone.length() * limb.bones.len() as f32 / (rows - 1) as f32,
            }
        });
        // A limb in the middle stays the same on both sides.
        let is_middle = self.is_mirrored() && self.other(&limb.bones[0].name).is_none();
        let mirror = is_middle.then(|| {
            let [side, _, front] = limb.bones[0].rest.frame();
            let other = mirrored(front);
            let turn = other.dot(side).atan2(other.dot(front)) / TAU;
            (turn.rem_euclid(1.0) * spokes as f32).round() as usize % spokes
        });
        Sheet {
            limb: limb.name.clone(),
            knots: knots.collect(),
            contour,
            mirror,
        }
    }

    /// The muscles with an end on one of these limbs or its twin.
    fn muscles_on(&self, sheets: &[Sheet]) -> Vec<Held> {
        let Some(document) = &self.document else {
            return Vec::new();
        };
        let twins = sheets
            .iter()
            .filter_map(|sheet| self.limb_across(&sheet.limb));
        let twins: Vec<_> = twins.collect();
        let is_on = |home: &str| {
            let limb = home.rsplit_once('.').map(|(limb, _)| limb);
            let mut limbs = sheets.iter().map(|sheet| &*sheet.limb);
            limb.is_some_and(|limb| limbs.any(|own| own == limb) || twins.iter().any(|t| t == limb))
        };
        let straps = self.armature.straps().iter();
        let straps = straps.filter(|strap| strap.ends.iter().any(|end| is_on(&end.home)));
        let held = straps.filter_map(|strap| {
            let end = |root: &Root| {
                let home = self.flesh().part(&root.home)?;
                Some((home.to_posed(root.place(self.flesh())?), home.posed.frame()))
            };
            let [from, to] = &strap.ends;
            Some(Held {
                name: strap.name.clone(),
                offsets: document.muscle_offsets(&strap.name)?,
                ends: [end(from)?, end(to)?],
                twin: None,
            })
        });
        let mut held: Vec<_> = held.collect();
        for i in 0..held.len() {
            let twin = self.other_strap(&held[i].name);
            held[i].twin = twin.and_then(|twin| held.iter().position(|own| own.name == twin));
        }
        held
    }

    fn limb_across(&self, limb: &str) -> Option<String> {
        let twin = self.other(&format!("{limb}.0"))?;
        twin.strip_suffix(".0").map(str::to_owned)
    }

    /// Whether skin goes on from one limb to another near a place, because one grows out of
    /// the other, or both grow out of a third right there. A hand that hangs beside a thigh
    /// has nothing to do with it.
    fn is_joined(&self, one: &str, other: &str, hit: Vec3, reach: f32) -> bool {
        let home = |limb: &str| {
            let joint = self.armature.find(&format!("{limb}.0"))?;
            let home = self.armature.name(self.armature.parent_of(joint)?);
            home.rsplit_once('.').map(|(limb, _)| limb.to_owned())
        };
        let homes = [home(one), home(other)];
        if homes[0].as_deref() == Some(other) || homes[1].as_deref() == Some(one) {
            return true;
        }
        let start = self.flesh().part(&format!("{other}.1"));
        let is_near = start.is_some_and(|part| part.posed.start().distance(hit) < 1.5 * reach);
        homes[0].is_some() && homes[0] == homes[1] && is_near
    }

    /// The other limbs with a skin of their own that can be seen around a place.
    fn sheets_near(&self, but: &str, hit: Vec3, reach: f32) -> Vec<Sheet> {
        let twin = self.limb_across(but);
        let firsts = self.flesh().parts().iter().filter_map(|part| {
            let name = part.name.strip_suffix(".1")?;
            (name != but
                && Some(name) != twin.as_deref()
                && self.can_have_skin(name)
                && self.is_joined(but, name, hit, 0.5 * reach))
            .then_some(&part.name)
        });
        let mut sheets: Vec<Sheet> = Vec::new();
        for limb in firsts.filter_map(|name| self.limb_of(name)) {
            let Some(contour) = limb.contour.clone() else {
                continue;
            };
            let is_near = |part: &&Part| {
                let at = part.posed.coords(hit);
                at.height < reach
            };
            // Its twin follows it and cannot also go its own way.
            let twin = self.limb_across(&limb.name);
            if !limb.bones.iter().any(is_near)
                || sheets.iter().any(|own| Some(&*own.limb) == twin.as_deref())
            {
                continue;
            }
            sheets.push(self.sheet(&limb, contour));
        }
        sheets
    }

    /// The bones of a limb at rest as they are once it has a skin. That is when their
    /// thickness goes on smoothly from one to the next.
    fn leveled(&self, limb: &Limb<'_>) -> Option<Vec<TaperedCapsule>> {
        let mut armature = self.armature.clone();
        for bone in &limb.bones {
            let joint = armature.find(&bone.name)?;
            armature.set_aspect(joint, armature.aspect(joint));
        }
        let field = armature.compile().ok()?;
        let bones = limb.bones.iter();
        bones
            .map(|bone| Some(field.part(&bone.name)?.rest.clone()))
            .collect()
    }

    fn can_have_skin(&self, limb: &str) -> bool {
        let document = self.document.as_ref();
        document.is_some_and(|document| document.is_bone(limb))
    }

    /// Pulls the side of a limb in hand, and its twin if the mirror is on.
    pub(crate) fn pull_side(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let Some(side_pull) = &self.side_pull else {
            return true;
        };
        let Some(pull) = pulled([side_pull.hit, side_pull.facing], origin, ray) else {
            return true;
        };
        let Some((skins, push)) = side_pull.skins(pull) else {
            return true;
        };
        let skins = skins.into_iter().flat_map(|(limb, skin)| {
            let twin = self.limb_across(&limb).zip(skin.mirrored());
            [Some((limb.to_string(), skin)), twin]
        });
        let skins: Vec<_> = skins.flatten().collect();
        let strung = side_pull.strung(&push).into_iter();
        let strung: Vec<_> = strung.map(|(name, ends)| (name.to_owned(), ends)).collect();
        self.hold_all();
        let Some(document) = &mut self.document else {
            return false;
        };
        if !document.set_skins(&skins, &strung) {
            return false;
        }
        let Some(armature) = document.build().armature else {
            return false;
        };
        self.armature = armature;
        self.reshaped();
        true
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    const HAND: &str = "creature hand {
        anatomy {
            bone palm {
                points = [(0, 0, 0), (0, 0.2, 0)]
                radius = 0.06
            }
            bone thumb_left {
                parent = palm.points[0.2]
                points = [(0.04, 0, 0), (0.12, 0.06, 0), (0.18, 0.12, 0)]
                radius = [0.03, 0.025, 0.02]
            }
            bone thumb_right {
                parent = palm.points[0.2]
                points = [(-0.04, 0, 0), (-0.12, 0.06, 0), (-0.18, 0.12, 0)]
                radius = [0.03, 0.025, 0.02]
            }
        }
    }";

    fn open(name: &str, source: &str) -> (Studio, OrbitCamera, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("hand.flesh");
        std::fs::write(&path, source).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.shape_spot(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        // Straight at the front, where the creature's left is on the right.
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        (studio, camera, path)
    }

    /// Pulls the skin at a place that far to the camera's right and up.
    fn pull(studio: &mut Studio, camera: &OrbitCamera, at: Vec3, by: [f32; 2], limb: Option<&str>) {
        let from = camera.locate(at);
        let ray = |t: f32| camera.ray(from[0] + by[0] * t, from[1] + by[1] * t);
        let chosen = limb.map(|limb| studio.handle_named(limb).unwrap());
        assert!(studio.press_shape(camera, ray(0.0), chosen));
        for t in [0.3, 0.7, 1.0] {
            assert!(studio.pull_shape(camera.eye(), ray(t)));
        }
        studio.release_shape();
    }

    /// How far out the skin of a bone is around its middle: front, left, back, right.
    fn around(studio: &Studio, bone: &str) -> [f32; 4] {
        let bone = &studio.flesh().part(bone).unwrap().rest;
        [0.0, 0.25, 0.5, 0.75].map(|turn| bone.skin_at(0.5, turn * TAU).1)
    }

    #[test]
    fn a_pull_swells_one_side_of_a_limb_and_its_twin() {
        let (mut studio, camera, path) = open("one-side", HAND);
        studio.set_mirror(true);
        let was = around(&studio, "thumb_left.1");
        let source = studio.contents().unwrap();
        let thumb = &studio.flesh().part("thumb_left.1").unwrap().posed;
        let middle = thumb.start().lerp(thumb.end(), 0.5);
        // It faces the camera, so up is out.
        pull(&mut studio, &camera, middle, [0.0, 0.04], None);
        let now = around(&studio, "thumb_left.1");
        assert!(now[0] > 1.3 * was[0], "{was:?} {now:?}");
        assert!((now[2] - was[2]).abs() < 0.02 * was[2], "{was:?} {now:?}");
        let twin = around(&studio, "thumb_right.1");
        for (i, j) in [(0, 0), (1, 3), (2, 2), (3, 1)] {
            assert!((now[i] - twin[j]).abs() < 2e-3 * was[0], "{now:?} {twin:?}");
        }
        // It is one step, and in the file.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!((around(&again, "thumb_left.1")[0] - now[0]).abs() < 1e-5);
        studio.undo();
        assert!(studio.contents().unwrap() == source && !studio.can_undo());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Two limbs with skins of their own that lie against each other, such as a shoulder.
    fn shoulder() -> String {
        let skin = |rows: usize| {
            let row = format!("[{}]", vec!["1"; 32].join(","));
            format!("[{}]", vec![row; rows].join(", "))
        };
        let arm = |side: &str, x: &str| {
            format!(
                "bone arm_{side} {{
                    parent = chest.points[1]
                    points = [({x}0.1, -0.08, 0.02), ({x}0.4, -0.12, 0.02)]
                    radius = 0.07
                    skin = {}
                }}",
                skin(16)
            )
        };
        format!(
            "creature shoulder {{
                anatomy {{
                    bone chest {{
                        points = [(0, 0, 0), (0, 0.5, 0)]
                        radius = 0.12
                        fuse = 0.02
                        skin = {}
                    }}
                    {}
                    {}
                }}
            }}",
            skin(24),
            arm("left", ""),
            arm("right", "-")
        )
    }

    /// Where the skin is that the camera sees at a place.
    fn seen_at(studio: &Studio, camera: &OrbitCamera, at: Vec3) -> Vec3 {
        let [x, y] = camera.locate(at);
        studio
            .flesh()
            .raycast(camera.eye(), camera.ray(x, y))
            .unwrap()
    }

    #[test]
    fn a_lump_on_a_limb_goes_along_with_the_hand() {
        let (mut studio, camera, path) = open("one-side-slide", &shoulder());
        let at = Vec3::new(0.0, 0.12, 0.12);
        pull(&mut studio, &camera, at, [0.0, 0.06], None);
        let depth = |studio: &Studio, y: f32| seen_at(studio, &camera, Vec3::new(0.0, y, 0.2)).z;
        let top = |studio: &Studio| {
            let heights = (0..60).map(|i| 0.02 + 0.006 * i as f32);
            heights
                .max_by(|a, b| depth(studio, *a).total_cmp(&depth(studio, *b)))
                .unwrap()
        };
        let (was, high) = (top(&studio), depth(&studio, 0.12));
        assert!(high > 0.15, "{high}");
        // Seen from the side, a pull up only slides the lump up.
        let mut side = camera.clone();
        side.yaw = std::f32::consts::FRAC_PI_2;
        let flip = side.eye().z.abs() > side.eye().x.abs();
        assert!(!flip, "{:?}", side.eye());
        let lump = Vec3::new(0.0, 0.12, high - 0.002);
        let [x, y] = side.locate(lump);
        let per = side.locate(lump + 0.1 * Vec3::Y)[1] - y;
        pull(&mut studio, &side, lump, [0.0, 0.8 * per], None);
        assert!(x.is_finite());
        let now = top(&studio);
        assert!((now - was - 0.08).abs() < 0.03, "{was} {now}");
        let now = depth(&studio, now);
        assert!((now - high).abs() < 0.2 * (high - 0.12), "{high} {now}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_bigger_pull_takes_more_skin_along() {
        let wide = |by: f32| {
            let (mut studio, camera, path) = open("one-side-wide", &shoulder());
            pull(
                &mut studio,
                &camera,
                Vec3::new(0.0, 0.12, 0.12),
                [0.0, by],
                None,
            );
            let bone = &studio.flesh().part("chest.1").unwrap().rest;
            let out = [0.24, 0.6].map(|t| bone.skin_at(t, 0.0).1 - 0.12);
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
            out[1] / out[0]
        };
        let [small, big] = [0.01, 0.2].map(wide);
        assert!(big > 1.5 * small, "{small} {big}");
    }

    #[test]
    fn where_two_skins_meet_a_pull_moves_both() {
        let (mut studio, camera, path) = open("one-side-meet", &shoulder());
        studio.set_mirror(true);
        // In the crease in front of the shoulder.
        let at = Vec3::new(0.115, 0.42, 0.0);
        let line = |studio: &Studio| -> Vec<f32> {
            let places = (0..81).map(|i| at + Vec3::X * (0.002 * i as f32 - 0.08));
            places.map(|at| seen_at(studio, &camera, at).z).collect()
        };
        let was = line(&studio);
        pull(&mut studio, &camera, at, [0.0, 0.03], None);
        let now = line(&studio);
        let went: Vec<f32> = now.iter().zip(&was).map(|(now, was)| now - was).collect();
        // All of it comes out, and no skin stands still next to skin that moves.
        assert!(went[40] > 0.008, "{went:?}");
        assert!(went.iter().all(|by| *by > -1e-3), "{went:?}");
        let jump = went
            .windows(4)
            .map(|by| (by[3] - by[0]).abs())
            .fold(0.0, f32::max);
        assert!(jump < 0.4 * went[40], "{jump} {went:?}");
        // The other side is the same, and it is all one step.
        for part in ["chest.1", "arm_left.1"] {
            let twin = part.replace("left", "right");
            for t in [0.1, 0.5, 0.8] {
                let out = |part: &str, around: f32| {
                    studio.flesh().part(part).unwrap().rest.skin_at(t, around).1
                };
                for i in 0..12 {
                    let around = i as f32 / 12.0 * TAU;
                    let [a, b] = [out(part, around), out(&twin, -around)];
                    assert!((a - b).abs() < 1e-4, "{part} {t} {around} {a} {b}");
                }
            }
        }
        studio.undo();
        assert_eq!(line(&studio), was);
        assert!(!studio.can_undo());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_muscle_slides_along_with_the_skin_that_it_ends_on() {
        let muscle = |side: &str, x: &str| {
            format!(
                "muscle pec_{side} {{
                    from = chest.points[0.4]
                    from_offset = ({x}0.05, 0, 0.12)
                    to = arm_{side}.points[0.5]
                    to_offset = (0, 0, 0.07)
                    thickness = 0.01
                }}"
            )
        };
        let source = shoulder();
        let end = source.rfind("bone arm_left").unwrap();
        let both = muscle("left", "") + "\n" + &muscle("right", "-");
        // After the arms, which they need.
        let close = source[..source.rfind('}').unwrap()].rfind('}').unwrap();
        assert!(end < close);
        let source = format!("{}{both}{}", &source[..close], &source[close..]);
        let (mut studio, camera, path) = open("one-side-muscle", &source);
        studio.set_mirror(true);
        let ends = |studio: &Studio| {
            ["pec_left", "pec_right"].map(|name| {
                let mut straps = studio.armature.straps().iter();
                let strap = straps.find(|strap| &*strap.name == name).unwrap();
                strap.ends.clone().map(|end| end.offset)
            })
        };
        let was = ends(&studio);
        // The place on the side of the chest is seen from the side, so up slides it up.
        let mut side = camera.clone();
        side.yaw = std::f32::consts::FRAC_PI_2;
        let lump = seen_at(&studio, &camera, Vec3::new(0.05, 0.2, 0.2));
        let per = side.locate(lump + 0.1 * Vec3::Y)[1] - side.locate(lump)[1];
        pull(&mut studio, &side, lump, [0.0, 0.4 * per], None);
        let now = ends(&studio);
        let went = now[0][0] - was[0][0];
        assert!((0.02..0.045).contains(&went.y), "{went}");
        for end in 0..2 {
            let [left, right] = [now[0][end], now[1][end]];
            assert!(
                (left * Vec3::new(-1.0, 1.0, 1.0)).distance(right) < 2e-5,
                "{left} {right}"
            );
        }
        studio.undo();
        assert_eq!(ends(&studio), was);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_limb_that_only_hangs_beside_the_skin_stays() {
        // The second half of the arm hangs down beside the chest, and a tail hangs there from
        // the arm's end, which the chest does not touch.
        let source = shoulder().replace("arm_right", "tail");
        let source = source.replacen("parent = chest.points[1]", "parent = chest.points[0]", 1);
        let source = source.replacen(
            "(0.1, -0.08, 0.02), (0.4, -0.12, 0.02)",
            "(0.3, 0, 0), (0.3, 0.4, 0)",
            1,
        );
        let at = source.rfind("parent = chest.points[1]").unwrap();
        let (head, tail) = source.split_at(at);
        let tail = tail.replacen("parent = chest.points[1]", "parent = arm_left.points[1]", 1);
        let tail = tail.replacen(
            "(-0.1, -0.08, 0.02), (-0.4, -0.12, 0.02)",
            "(-0.11, 0, 0.05), (-0.11, -0.3, 0.05)",
            1,
        );
        let (mut studio, camera, path) = open("one-side-beside", &format!("{head}{tail}"));
        let tail = around(&studio, "tail.1");
        let chest = around(&studio, "chest.1");
        pull(
            &mut studio,
            &camera,
            Vec3::new(0.02, 0.25, 0.12),
            [0.0, 0.05],
            None,
        );
        assert_ne!(around(&studio, "chest.1"), chest);
        assert_eq!(around(&studio, "tail.1"), tail);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_first_pull_does_not_change_the_rest_of_the_limb() {
        let (mut studio, camera, path) = open("one-side-level", HAND);
        let bones = ["thumb_left.1", "thumb_left.2"];
        let looks = |studio: &Studio| {
            let parts = bones.map(|bone| studio.flesh().part(bone).unwrap().rest.clone());
            let out = |i: usize| parts[i / 20].skin_at((i % 20) as f32 / 19.0, 2.0).1;
            (0..40).map(out).collect::<Vec<_>>()
        };
        let was = looks(&studio);
        let thumb = &studio.flesh().part("thumb_left.1").unwrap().posed;
        let middle = thumb.start().lerp(thumb.end(), 0.5);
        pull(&mut studio, &camera, middle, [0.0, -1e-4], None);
        for (was, now) in was.iter().zip(looks(&studio)) {
            assert!((was - now).abs() < 0.02 * was, "{was} {now}");
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn where_limbs_meet_the_selected_one_swells() {
        let (mut studio, camera, path) = open("one-side-chosen", HAND);
        let at = studio.handles()[studio.handle_named("thumb_left.0").unwrap()].position;
        let palm = around(&studio, "palm.1");
        let thumb = &studio.flesh().part("thumb_left.1").unwrap().rest;
        let was = thumb.skin_at(0.1, 0.0).1;
        pull(&mut studio, &camera, at, [0.0, 0.08], Some("thumb_left.2"));
        assert_eq!(around(&studio, "palm.1"), palm);
        let thumb = &studio.flesh().part("thumb_left.1").unwrap().rest;
        assert!(thumb.skin_at(0.1, 0.0).1 > 1.5 * was);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_limb_can_be_thicker_where_it_starts_than_what_it_grows_from() {
        let (mut studio, camera, path) = open("one-side-start", HAND);
        let radius =
            |studio: &Studio, joint: &str| studio.thickness(studio.handle_named(joint).unwrap());
        let joints = ["palm.0", "palm.1", "thumb_right.0", "thumb_left.1"];
        let was = joints.map(|joint| radius(&studio, joint));
        let tip = studio.handle_named("thumb_left.2").unwrap();
        let first = studio.whole_limb(tip).unwrap();
        let start = studio.whole_limb_dials(first)[2].value;
        assert!(studio.set_whole_limb_dial(first, 2, 1.6 * start));
        studio.limb_release();
        studio.drop_joint();
        assert!((radius(&studio, "thumb_left.0") - 0.048).abs() < 1e-3);
        for (joint, was) in joints.iter().zip(was) {
            assert!((radius(&studio, joint) - was).abs() < 1e-6, "{joint}");
        }
        // Its own joints are the ones to click once it is selected.
        let palm = camera.locate(studio.handles()[0].position);
        assert_eq!(studio.handle_near(&camera, palm, 1.0), Some(0));
        let own = studio.handle_near_on(Some(tip), &camera, palm, 1.0);
        assert_eq!(own, studio.handle_named("thumb_left.0"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
