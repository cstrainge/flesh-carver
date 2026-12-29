//! Which joints move each point of a skin, and how much.
//!
//! Every point asks the flesh which bones it belongs to. Where many limbs overlap, as in a
//! palm, the answer can jump from one point to the next, and the skin would tear there once a
//! joint bends. So the shares are evened out along the skin first. Along it, and not through
//! the air, so that fingers next to each other stay apart.

use flesh_kernel::{Field, Vec3};
use rayon::prelude::*;

use crate::{Mesh, Role, maps::HashMap, model::Skeleton};

/// The joints that a point follows, with their shares.
pub(crate) type Shares = Vec<(usize, f32)>;

/// How many joints a game engine has room for at each point.
const MOST: usize = 4;
/// How far shares spread along the skin, for a bone of radius 1.
const SPREAD: f32 = 0.8;
/// In how many steps they do.
const ROUNDS: usize = 48;
/// How much of the difference to its neighbors a point makes up for at most in each.
const QUICKEST: f32 = 0.8;
/// Rounds of evening out where joints trade places.
const SOFTER: usize = 12;
/// How much of the strongest joint that has no room is taken off those that have.
pub(crate) const LESS: f32 = 0.95;
/// The same for skin that hangs between limbs, which would lean too much on a single one.
const LESS_HANGING: f32 = 0.5;

impl Skeleton {
    /// The joints that move every point of a skin.
    pub(crate) fn weights(&self, field: &Field, mesh: &Mesh) -> Vec<Shares> {
        let points = mesh.points.par_iter();
        let (mut limbs, thick): (Vec<Shares>, Vec<f32>) =
            points.map(|p| self.limb_shares(field, *p)).unzip();
        // Skin stretches evenly from limb to limb.
        let mut known: HashMap<[u32; 3], Shares> = HashMap::default();
        for hung in &mesh.hung {
            let mut all = Shares::new();
            for (place, part) in &hung.holds {
                let shares = known
                    .entry(place.to_array().map(f32::to_bits))
                    .or_insert_with(|| self.limb_shares(field, *place).0);
                mix(&mut all, shares, *part);
            }
            limbs[hung.point as usize] = all;
        }
        let limbs = evened(mesh, limbs, &thick, self.joints.len());
        let mut less = vec![LESS; limbs.len()];
        for hung in mesh.hung.iter().filter(|hung| hung.panel.is_some()) {
            less[hung.point as usize] = LESS_HANGING;
        }
        let few = limbs.into_iter().zip(&less);
        let few = few.map(|(limbs, less)| self.fitted(limbs, *less)).collect();
        let few = self.softened(mesh, few);
        let points = mesh.points.par_iter().zip(few).zip(less);
        points
            .map(|((p, limbs), less)| self.fitted(self.with_details(field, *p, limbs), less))
            .collect()
    }

    /// Where one of the few joints that a point has room for takes the place of another, skin
    /// would crumple between the two. This spreads the change over some more of it. Skin that
    /// hangs between limbs stays as it is: near a joint it would go along with the wrong one,
    /// and it has shapes of its own to fold by.
    fn softened(&self, mesh: &Mesh, mut shares: Vec<Shares>) -> Vec<Shares> {
        let near = mesh.neighbors();
        let mut hangs = vec![false; shares.len()];
        for hung in mesh.hung.iter().filter(|hung| hung.panel.is_some()) {
            hangs[hung.point as usize] = true;
        }
        let all = |shares: &Shares| shares.iter().map(|(joint, _)| *joint).collect::<Vec<_>>();
        for _ in 0..SOFTER {
            let next = shares.par_iter().enumerate().map(|(i, own)| {
                if hangs[i] {
                    return own.clone();
                }
                let around = near[i].iter().map(|n| &shares[*n as usize]);
                let here = all(own);
                let is_same = |other: &Shares| {
                    other.len() == own.len() && other.iter().all(|(joint, _)| here.contains(joint))
                };
                if around.clone().all(is_same) {
                    return own.clone();
                }
                let mut mixed = Shares::new();
                mix(&mut mixed, own, 0.5);
                for other in around {
                    mix(&mut mixed, other, 0.5 / near[i].len() as f32);
                }
                self.fitted(mixed, LESS)
            });
            shares = next.collect();
        }
        shares
    }

    /// The [`strongest`]. Where there are too many, flesh first stops jiggling on its own and
    /// goes with what hangs on the same joint, so that skin bends as if nothing jiggled.
    fn fitted(&self, mut shares: Shares, less: f32) -> Shares {
        let base = |joint: usize| match self.joints[joint].role {
            Role::Jiggle => self.joints[joint].parent.unwrap_or(joint),
            _ => joint,
        };
        while shares.len() > MOST {
            let same = |i: usize| {
                let others = (0..shares.len()).filter(move |j| *j != i);
                let others = others.filter(|j| base(shares[*j].0) == base(shares[i].0));
                others.max_by(|a, b| shares[*a].1.total_cmp(&shares[*b].1))
            };
            let pairs = (0..shares.len()).filter_map(|i| Some((i, same(i)?)));
            let Some((i, j)) = pairs.min_by(|a, b| shares[a.0].1.total_cmp(&shares[b.0].1)) else {
                break;
            };
            shares[j].1 += shares[i].1;
            shares.remove(i);
        }
        strongest(shares, less)
    }
}

/// Adds some shares to others.
pub(crate) fn mix(all: &mut Shares, more: &[(usize, f32)], part: f32) {
    for (joint, share) in more {
        match all.iter_mut().find(|(other, _)| other == joint) {
            Some((_, sum)) => *sum += share * part,
            None => all.push((*joint, share * part)),
        }
    }
}

/// Evens shares out over a distance that goes with how `thick` the flesh is.
fn evened(mesh: &Mesh, shares: Vec<Shares>, thick: &[f32], joints: usize) -> Vec<Shares> {
    let mut near = mesh.neighbors();
    // At the edge of an open mesh each neighbor may only know of one way.
    let known: Vec<Vec<u32>> = near.clone();
    for (i, around) in known.iter().enumerate() {
        for n in around {
            let back = &mut near[*n as usize];
            if !back.contains(&(i as u32)) {
                back.push(i as u32);
            }
        }
    }
    // Close neighbors count more, or what is long and narrow would spread sideways too far.
    let links = near.par_iter().enumerate().map(|(i, around)| {
        let p = mesh.points[i];
        let lengths = around.iter().map(|n| mesh.points[*n as usize].distance(p));
        let lengths: Vec<f32> = lengths.map(|length| length.max(1e-7)).collect();
        let total: f32 = lengths.iter().map(|length| 1.0 / length).sum();
        let far = lengths.iter().sum::<f32>() / total.max(1e-12);
        let wanted = (SPREAD * thick[i]).powi(2);
        let quick = (2.0 * wanted / (ROUNDS as f32 * far.max(1e-14))).min(QUICKEST);
        let parts = around.iter().zip(lengths);
        parts
            .map(|(n, length)| (*n, quick / (length * total)))
            .collect::<Vec<(u32, f32)>>()
    });
    let links: Vec<Vec<(u32, f32)>> = links.collect();
    let spread = (0..joints).into_par_iter().map(|joint| {
        let mut now = vec![0.0f32; shares.len()];
        for (i, shares) in shares.iter().enumerate() {
            let own = shares.iter().filter(|(other, _)| *other == joint);
            now[i] = own.map(|(_, share)| share).sum();
        }
        if now.iter().all(|share| *share == now[0]) {
            return now;
        }
        let mut next = now.clone();
        for _ in 0..ROUNDS {
            for (i, links) in links.iter().enumerate() {
                let own = now[i];
                let change = links
                    .iter()
                    .map(|(n, part)| part * (now[*n as usize] - own));
                next[i] = own + change.sum::<f32>();
            }
            std::mem::swap(&mut now, &mut next);
        }
        now
    });
    let spread: Vec<Vec<f32>> = spread.collect();
    let all = (0..shares.len()).into_par_iter().map(|i| {
        let all = spread.iter().enumerate().map(|(joint, of)| (joint, of[i]));
        all.filter(|(_, share)| *share > 1e-4).collect()
    });
    all.collect()
}

/// The few that a game engine has room for, made to add up to 1 again.
pub(crate) fn strongest(mut shares: Shares, less: f32) -> Shares {
    shares.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    // Taking some of the next one off all others makes for a smaller jump where two trade places.
    // Nearly all of it: where five weigh the same, something has to be left.
    let next = less * shares.get(MOST).map_or(0.0, |(_, share)| *share);
    shares.truncate(MOST);
    shares.iter_mut().for_each(|(_, share)| *share -= next);
    shares.retain(|(_, share)| *share > 0.005);
    let sum: f32 = shares.iter().map(|(_, share)| share).sum();
    if shares.is_empty() {
        return vec![(0, 1.0)];
    }
    shares.iter_mut().for_each(|(_, share)| *share /= sum);
    shares
}

/// Where a point is held by solid clay, and how firmly.
pub(crate) fn held(field: &Field, p: Vec3) -> Vec<(Vec3, f32)> {
    let patches = field.stiff().map_or(&[][..], |stiff| stiff.patches());
    let held = patches.iter().filter_map(|patch| {
        let is_near = p.distance_squared(patch.center) < patch.radius * patch.radius;
        let share = if is_near { patch.at(p) } else { 0.0 };
        (share > 0.0).then_some((patch.center, share))
    });
    held.collect()
}
