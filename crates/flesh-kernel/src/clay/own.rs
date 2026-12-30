//! Brushes that a plugin brings along. What they do is in their [`Recipe`], and this shows that
//! the clay around a dab.

use std::sync::Arc;

use glam::{Quat, Vec3};

use super::{Clay, Dab, EMPTY, FINER, NODES, Page, SIDE, children};
use crate::{
    Here, OUT, Recipe, Scar, TURN, TaperedCapsule,
    recipe::{COVER, Mixed, SIZE},
};

/// How far off [`Here::Hollow`] looks, in widths.
const AROUND: f32 = 0.35;

/// What the dab in hand of such a brush does.
#[derive(Clone, Debug)]
pub(super) struct Own {
    pub recipe: Arc<Recipe>,
    mixed: Mixed,
    is_flipped: bool,
    /// What it asks for of the flesh below.
    muscles: Vec<TaperedCapsule>,
}

/// The numbers of a dab that the clay goes by.
pub(super) fn number(scar: &Scar, i: usize, name: &str) -> Option<f32> {
    let names = scar.recipe()?.names();
    let place = names.iter().position(|own| **own == *name)?;
    scar.numbers(i).get(place).copied()
}

/// How wide a dab is.
pub(super) fn width(scar: &Scar, i: usize) -> f32 {
    let size = number(scar, i, SIZE).unwrap_or(1.0);
    scar.width() * size.clamp(0.05, 1.0)
}

/// Which way a dab faces, from the way that the stroke goes there.
pub(super) fn turned(scar: &Scar, i: usize, along: Vec3, out: Vec3) -> Vec3 {
    let Some(turn) = number(scar, i, TURN) else {
        return along;
    };
    let turn = if scar.is_flipped() { -turn } else { turn };
    Quat::from_axis_angle(out, turn.to_radians()) * along
}

impl Clay {
    /// Gets ready for a dab of the `i`th point.
    pub(super) fn own_dab(&self, scar: &Scar, i: usize, dab: &Dab) -> Option<Own> {
        let recipe = scar.recipe()?;
        let grain = self.step(self.grid_for(dab.width, super::BROAD / dab.detail));
        let mut given = vec![
            scar.press(i),
            dab.strength,
            i as f32,
            grain / dab.width,
            dab.steep,
            dab.gape,
        ];
        given.extend_from_slice(scar.numbers(i));
        let mut muscles = Vec::new();
        if let (true, Some(body)) = (recipe.looks_at(Here::Muscle), self.mold.body()) {
            let near = body.parts().iter().filter(|part| {
                let reach = part.rest.distance(dab.spot.at).value;
                part.is_muscle && reach < 2.0 * dab.width
            });
            muscles.extend(near.map(|part| part.rest.clone()));
        }
        Some(Own {
            mixed: recipe.mix(&given),
            recipe: recipe.clone(),
            is_flipped: scar.is_flipped(),
            muscles,
        })
    }

    /// Whether the dab in hand looks at this at all.
    pub(super) fn own_looks_at(&self, here: Here) -> bool {
        self.own
            .as_ref()
            .is_some_and(|own| own.mixed.looks_at(here))
    }

    /// Whether the dab in hand only carries clay along, and how far at most.
    pub(super) fn own_carries(&self) -> Option<f32> {
        let own = self.own.as_ref()?;
        let recipe = &own.recipe;
        recipe.only_drags().then(|| recipe.furthest(&own.mixed))
    }

    /// Whether a dab does nothing to a page for sure.
    pub(super) fn own_skips(&self, own: &Own, dab: &Dab, corner: Vec3, voxel: f32) -> bool {
        let half = 0.5 * SIDE as f32 * voxel / dab.width;
        let middle = (corner - dab.spot.at) / dab.width + half;
        let nearest = (middle.abs() - half).max(Vec3::ZERO).length();
        let furthest = (middle.abs() + half).length();
        let across = dab.spot.across() * if own.is_flipped { -1.0 } else { 1.0 };
        let along = |way: Vec3| {
            // A bit more, because the numbers of the nodes are rounded.
            let reach = half * way.abs().element_sum() + 1e-4;
            let at = middle.dot(way);
            Some([at - reach, at + reach])
        };
        let mut wants = [!dab.evens; OUT.len()];
        wants[1] = dab.evens;
        nearest >= 1.0
            || own.recipe.is_nothing(&own.mixed, wants, |here| match here {
                Here::Side => along(across),
                Here::Ahead => along(dab.spot.ahead()),
                Here::Up => along(dab.spot.out),
                Here::Away => Some([nearest - 1e-4, furthest + 1e-4]),
                Here::Body => {
                    let body = self.rough_base(dab.spot.at + middle * dab.width) / dab.width;
                    // Half the diagonal, and some more because it is not measured exactly.
                    let reach = 1.5 * 1.74 * half;
                    Some([body - reach, body + reach])
                }
                _ => None,
            })
    }

    /// How much of the way a dab goes to being even, at each node of a page.
    pub(super) fn own_evens(&self, own: &Own, dab: &Dab, corner: Vec3, voxel: f32) -> Box<Page> {
        let mut wants = [false; OUT.len()];
        wants[1] = true;
        let shows = |here: Here, page: &mut Page| {
            // Here all grids get the same, so it is not about one of them.
            self.show(own, dab, corner, voxel, here, page, None);
        };
        let [_, evens, ..] = own.recipe.run(&own.mixed, wants, shows);
        let mut evens = evens.unwrap_or_else(|| Box::new(EMPTY));
        for (i, share) in evens.iter_mut().enumerate() {
            let away = (corner + node(i) * voxel - dab.spot.at).length() / dab.width;
            *share = if away < 1.0 { share.max(0.0) } else { 0.0 };
        }
        evens
    }

    /// How much of a mask a dab covers, at each node of a page.
    pub(super) fn own_cover(&self, own: &Own, dab: &Dab, corner: Vec3, voxel: f32) -> Box<Page> {
        let mut wants = [false; OUT.len()];
        wants[COVER] = true;
        let shows = |here: Here, page: &mut Page| {
            self.show(own, dab, corner, voxel, here, page, None);
        };
        let [.., cover] = own.recipe.run(&own.mixed, wants, shows);
        cover.unwrap_or_else(|| Box::new(EMPTY))
    }

    /// One page after a dab, or `None` if that changes nothing.
    #[expect(clippy::too_many_arguments)]
    pub(super) fn own_shape(
        &self,
        own: &Own,
        dab: &Dab,
        grid: usize,
        corner: Vec3,
        old: &Page,
        base: Option<&Page>,
        folds: Option<&Page>,
    ) -> Option<Box<Page>> {
        let voxel = self.step(grid);
        let recipe = &own.recipe;
        let carries = recipe.only_drags();
        // One of the grids brings the skin of the body itself.
        let brings_body = !carries || self.is_own(dab, grid);
        let brick = ((corner - self.low) / (SIDE as f32 * voxel)).round();
        let brick = brick.to_array().map(|x| x as i32);
        let is_plain = grid == 1
            && children(brick)
                .iter()
                .all(|at| self.page_at(*at, 2).is_none());
        let looks = |here: &[Here]| here.iter().any(|here| own.mixed.looks_at(*here));
        let others = (looks(&[Here::Depth, Here::Clay]) || recipe.drags() && !carries).then(|| {
            if is_plain {
                return self.coarse_height(brick, false);
            }
            Box::new(std::array::from_fn(|i| {
                self.others(corner + node(i) * voxel, grid)
            }))
        });
        let before = looks(&[Here::Before]).then(|| {
            if !is_plain {
                return Box::new(std::array::from_fn(|i| {
                    self.lookup(corner + node(i) * voxel, true)
                }));
            }
            let mut before = self.coarse_height(brick, true);
            let own = self.page_at(brick, grid);
            if let Some(own) = own.and_then(|page| self.values(page, true)) {
                before
                    .iter_mut()
                    .zip(own)
                    .for_each(|(sum, own)| *sum += own);
            }
            before
        });
        let known = Known {
            old,
            base,
            folds,
            others: others.as_deref(),
            before: before.as_deref(),
        };
        let mut wants = [true; OUT.len()];
        (wants[1], wants[COVER]) = (false, false);
        let shows = |here: Here, page: &mut Page| {
            self.show(own, dab, corner, voxel, here, page, Some(&known));
        };
        let [rise, _, side, ahead, up, _] = recipe.run(&own.mixed, wants, shows);
        let ways = [
            (
                side,
                dab.spot.across() * if own.is_flipped { -1.0 } else { 1.0 },
            ),
            (ahead, dab.spot.ahead()),
            (up, dab.spot.out),
        ];
        // Paint goes from nothing to all, however wide the brush is.
        let unit = if self.mask.is_some() { 1.0 } else { dab.width };
        let mut spared = self.spared_near(dab, corner, voxel);
        let mouths = self.mouths_near(dab);
        let mut new: Option<Box<Page>> = None;
        for (i, &before) in old.iter().enumerate() {
            let q = corner + node(i) * voxel;
            if q.distance_squared(dab.spot.at) >= dab.width * dab.width {
                continue;
            }
            let mut change = rise.as_ref().map_or(0.0, |rise| rise[i] * unit);
            let way: Vec3 = ways
                .iter()
                .filter_map(|(page, way)| Some(*way * page.as_ref()?[i]))
                .sum();
            if way != Vec3::ZERO {
                let source = q + way * dab.width;
                if brings_body {
                    change += self.rough_base(q) - self.rough_base(source);
                }
                change += if carries {
                    self.sample(source, grid, false) - before
                } else {
                    let others = others.as_ref().map_or(0.0, |others| others[i]);
                    self.lookup(source, false) - others - before
                };
            }
            if change == 0.0 {
                continue;
            }
            if !spared.is_empty() {
                change *= spared.share(q);
            }
            // What swells a lip stays out of the mouth.
            if change > 0.0 && !mouths.is_empty() {
                let inside = mouths.iter().map(|head| head.within_lips(q));
                change *= 1.0 - inside.fold(0.0, f32::max);
            }
            let mut after = before + change;
            if self.mask.is_some() {
                after = after.clamp(0.0, 1.0);
            }
            if after != before {
                new.get_or_insert_with(|| Box::new(*old))[i] = after;
            }
        }
        new
    }

    /// Tells a recipe about each place of a page.
    #[expect(
        clippy::too_many_arguments,
        reason = "it is all that is known about the page"
    )]
    fn show(
        &self,
        own: &Own,
        dab: &Dab,
        corner: Vec3,
        voxel: f32,
        here: Here,
        page: &mut Page,
        known: Option<&Known<'_>>,
    ) {
        let (at, width) = (dab.spot.at, dab.width);
        let start = (corner - at) / width;
        let step = voxel / width;
        // Straight across a page these go in even steps.
        let along = |page: &mut Page, way: Vec3| {
            let [x, y, z] = (way * step).to_array();
            let first = start.dot(way);
            for (row, values) in page.as_chunks_mut::<NODES>().0.iter_mut().enumerate() {
                let from = first + (row % NODES) as f32 * y + (row / NODES) as f32 * z;
                for (i, value) in values.iter_mut().enumerate() {
                    *value = from + i as f32 * x;
                }
            }
        };
        let place = |i: usize| corner + node(i) * voxel;
        // Paint is no height, and the skin that it is on is all there is.
        let is_paint = self.mask.is_some();
        let height = |q: Vec3| if is_paint { 0.0 } else { self.lookup(q, false) };
        // How far the body is, and what is known of that already.
        let body = |i: usize| match known.and_then(|known| known.base) {
            Some(base) => base[i],
            None => self.rough_base(place(i)),
        };
        let clay = |i: usize| match known.and_then(|known| Some((known.old, known.others?))) {
            Some((old, others)) => old[i] + others[i],
            None => self.lookup(place(i), false),
        };
        let less = width.recip();
        let as_paint = if is_paint { 1.0 } else { less };
        match here {
            Here::Side => {
                let across = dab.spot.across();
                along(page, if own.is_flipped { -across } else { across });
            }
            Here::Ahead => along(page, dab.spot.ahead()),
            Here::Up => along(page, dab.spot.out),
            Here::Away => {
                for (row, values) in page.as_chunks_mut::<NODES>().0.iter_mut().enumerate() {
                    let y = start.y + (row % NODES) as f32 * step;
                    let z = start.z + (row / NODES) as f32 * step;
                    for (i, value) in values.iter_mut().enumerate() {
                        let x = start.x + i as f32 * step;
                        *value = (x * x + (y * y + z * z)).sqrt();
                    }
                }
            }
            Here::Body => fill(page, less, body),
            Here::Clay => fill(page, as_paint, clay),
            Here::Depth if is_paint => fill(page, less, body),
            Here::Depth => match known {
                Some(&Known {
                    old,
                    base: Some(base),
                    others: Some(others),
                    ..
                }) => {
                    let from = base.iter().zip(old).zip(others);
                    for (depth, ((base, old), others)) in page.iter_mut().zip(from) {
                        *depth = (base - old - others) * less;
                    }
                }
                _ => fill(page, less, |i| body(i) - clay(i)),
            },
            Here::Before => match known.and_then(|known| known.before) {
                Some(before) => fill(page, as_paint, |i| before[i]),
                None => fill(page, as_paint, |i| self.lookup(place(i), true)),
            },
            Here::Level => {
                let (at, out) = dab.flanks[0];
                fill(page, less, |i| (place(i) - at).dot(out));
            }
            Here::Hollow => {
                let depth = |q: Vec3| self.rough_base(q) - height(q);
                let ways = [dab.spot.across(), dab.spot.ahead()];
                let ways = [ways[0], -ways[0], ways[1], -ways[1]];
                between(page, corner, voxel, &|q| {
                    let near = ways.map(|way| depth(q + way * AROUND * width));
                    // Inside of what stands out, the skin around is further off.
                    (depth(q) - near.iter().sum::<f32>() / 4.0) / width
                });
            }
            Here::Muscle => between(page, corner, voxel, &|q| {
                let near = own.muscles.iter().map(|muscle| muscle.distance(q).value);
                near.fold(2.0 * width, f32::min) / width
            }),
            Here::Bony => match &self.shown {
                // It takes long, and nothing further out gets changed.
                Some(shown) => fill(page, less, |i| {
                    let q = place(i);
                    let is_in = q.distance_squared(at) < width * width;
                    if is_in { shown.height(q) } else { 0.0 }
                }),
                None => page.fill(0.0),
            },
            Here::Folds => match known.and_then(|known| known.folds) {
                Some(folds) => fill(page, less, |i| folds[i]),
                None => page.fill(0.0),
            },
            Here::X | Here::Y | Here::Z => {
                let axis = here as usize - Here::X as usize;
                for (i, value) in page.iter_mut().enumerate() {
                    *value = place(i)[axis];
                }
            }
        }
    }
}

fn fill(page: &mut Page, less: f32, value: impl Fn(usize) -> f32) {
    for (i, page) in page.iter_mut().enumerate() {
        *page = value(i) * less;
    }
}

/// What is known about a page already.
struct Known<'a> {
    old: &'a Page,
    base: Option<&'a Page>,
    folds: Option<&'a Page>,
    others: Option<&'a Page>,
    before: Option<&'a Page>,
}

fn node(i: usize) -> Vec3 {
    Vec3::new(
        (i % NODES) as f32,
        (i / NODES % NODES) as f32,
        (i / NODES / NODES) as f32,
    )
}

/// Something that takes long to find out and changes slowly: only at a few nodes, and in even
/// steps between those.
fn between(page: &mut Page, corner: Vec3, voxel: f32, value: &dyn Fn(Vec3) -> f32) {
    const FEW: usize = SIDE / FINER + 1;
    let known: [f32; FEW * FEW * FEW] = std::array::from_fn(|i| {
        let node = [i % FEW, i / FEW % FEW, i / FEW / FEW].map(|i| (i * FINER) as f32);
        value(corner + Vec3::from_array(node) * voxel)
    });
    let shares: [(usize, f32); NODES] = std::array::from_fn(|i| {
        let from = (i / FINER).min(FEW - 2);
        (from, (i - from * FINER) as f32 / FINER as f32)
    });
    let mix = |a: f32, b: f32, share: f32| a + (b - a) * share;
    for (i, value) in page.iter_mut().enumerate() {
        let [(x, dx), (y, dy), (z, dz)] =
            [i % NODES, i / NODES % NODES, i / NODES / NODES].map(|i| shares[i]);
        let line = |y: usize, z: usize| {
            let from = x + FEW * (y + FEW * z);
            mix(known[from], known[from + 1], dx)
        };
        let near = mix(line(y, z), line(y + 1, z), dy);
        *value = mix(near, mix(line(y, z + 1), line(y + 1, z + 1), dy), dz);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::{Anchor, Armature, Bone, Brush, Field, Joint, Mask};

    const NEAR: &str = "much = strength * press\nflat = fade((abs(up) - 0.2) / 0.4)\n\
        by_body = fade(abs(body) / 0.45 - 0.4)\n";

    /// Our own brushes as a plugin would write them, and how far they may be from those in Rust,
    /// in parts of what those do.
    const SAME: [(Brush, f32, &str); 9] = [
        (
            Brush::Clay,
            0.01,
            "lift = 1.25 * (0.05 * min(10 * abs(much), 1) + 0.3 * abs(much))
             near = 0.35 * fade((abs(side) - 0.2) / 0.65) * fade((abs(ahead) - 0.3) / 0.6)
             near_too = near * fade((away - 0.7) / 0.3) * flat
             missing = max(sign(much) * (depth - up) + lift * fade(abs(ahead)), 0)
             thick = 0.6
             rise = sign(much) * near_too * missing * missing / (missing + 0.3 * lift)",
        ),
        (
            Brush::Inflate,
            0.01,
            "near = fade(away) * fade((-up - 0.2) / 0.4) / 7.1111
             piled = pick(steep - 1.3, depth * (1 - 1 / steep), 0)
             rise = near * (0.35 * much + piled)",
        ),
        (
            Brush::Crease,
            0.01,
            "detail = 0.25
             thick = 0.6
             near = fade(away) * fade(abs(side) * 2) * flat / 7.1111
             round = 3 * grain
             edge = sqrt(side * side + round * round) - round
             from_side = 0.4 * abs(much) * side * near
             rise = -0.35 * much * exp(-4.5 * edge) * near",
        ),
        (
            Brush::Pinch,
            0.01,
            "detail = 0.5
             thick = 0.6
             from_side = 0.9 * much * side * fade(away) * flat / 7.1111",
        ),
        (
            Brush::Flat,
            0.02,
            "thick = 0.6
             beside = pick(max(up, 0) * much, (up - 0.2) / 0.3, (abs(up) - 0.45) / 0.4)
             near = 0.4 * abs(much) * fade(away) * fade(beside)
             wanted = pick(much, max(depth, level), min(depth, level))
             far = max(min(depth, wanted), -max(depth, wanted))
             rise = (depth - wanted) * near * fade((far - 0.05) / 0.15)",
        ),
        (
            Brush::Folds,
            0.01,
            "detail = 0.5
             thick = 0.6
             rise = folds * fade(away) * by_body * much / 7.1111",
        ),
        (
            Brush::Bone,
            0.01,
            "detail = 0.5
             thick = 0.6
             rise = bony * fade(away) * by_body * much / 7.1111",
        ),
        (
            Brush::Scar,
            0.01,
            "detail = 0.25
             thick = 0.6
             run = count * 0.15 + ahead
             ragged = 1 + 0.2 * sin(run * 4.3) + 0.13 * sin(run * 9.7 + 1)
             half = (0.06 + 0.1 * gape) * ragged
             off = side + 0.03 * sin(run * 3.1)
             far = abs(off)
             lips = fade(abs((far - 1.35 * half) / (0.09 + 0.6 * half)))
             row = run / 0.3 + 0.25 * sign(off) + 0.5 * far * sin(run * 2)
             line = floor(row + 0.5)
             long = 0.24 + 0.16 * sin(line * 2.7 + sign(off)) + 0.16 * gape
             ridge = 1 - 2 * abs(row - line)
             inner = min(far / half, 1)
             shown = fade((far - half) / long) * inner * inner
             pucker = (0.045 + 0.04 * gape) * ridge * ridge * ridge * shown
             high = 0.075 * lips - 0.085 * fade(far / half) - pucker - 0.03 * fade(far / 0.8)
             rise = high * fade(away) * flat * abs(much) / 7.1111",
        ),
        (
            Brush::Smooth,
            0.01,
            "evens = 0.7 * abs(much) * fade(away) * flat",
        ),
    ];

    fn arm() -> Field {
        let mut arm = Armature::new("shoulder", Joint::new(Vec3::ZERO, 0.25, 0.05));
        let shoulder = arm.find("shoulder").unwrap();
        let elbow = Joint::new(Vec3::Y, 0.2, 0.05);
        let elbow = arm.grow(shoulder, "elbow", elbow, Bone::default());
        let wrist = Joint::new(Vec3::new(0.3, 1.8, 0.0), 0.15, 0.05);
        arm.grow(elbow, "wrist", wrist, Bone::default());
        arm.compile().unwrap()
    }

    fn line(clay: &Clay, blank: &Scar) -> Scar {
        let mut scar = blank.clone();
        let mut y: f32 = 0.35;
        while y < 0.6 {
            let q = Vec3::new(0.05 * (9.0 * y).sin(), y, 0.23);
            let anchors: Vec<Anchor> = clay.bind(clay.land(q, 0.02).0);
            scar.extend_with(anchors, 0.8, &[]);
            y += 0.15 * scar.width();
        }
        scar
    }

    fn heights(clay: &Clay) -> Vec<f32> {
        let places = (0..60_000).map(|i| {
            let (y, turn) = (
                0.3 + 0.4 * (i / 300) as f32 / 200.0,
                (i % 300) as f32 / 300.0,
            );
            let turn = (turn - 0.5) * 2.0;
            let q = Vec3::new(0.2 * turn.sin(), y, 0.2 * turn.cos());
            clay.lookup(clay.land(q, 0.02).0, false)
        });
        places.collect()
    }

    #[test]
    fn a_recipe_paints_a_mask_as_the_round_brush_does() {
        let text = "cover = abs(strength) * press * fade((away - 0.2) / 0.8)";
        let recipe = Arc::new(Recipe::new("round", text, &[]).unwrap());
        let body = arm();
        let clay = Clay::new(body.clone());
        let name: Arc<str> = "dirt".into();
        let painted = |strokes: &[Scar]| {
            let mut mask = Mask::new(name.clone(), &body);
            let strokes: Vec<_> = strokes.iter().map(|scar| vec![scar.clone()]).collect();
            mask.follow(&body, &strokes);
            let places = (0..6000).map(|i| {
                let turn = (i % 100) as f32 * std::f32::consts::TAU / 100.0;
                let q = Vec3::new(
                    0.2 * turn.sin(),
                    0.3 + 0.006 * (i / 100) as f32,
                    0.2 * turn.cos(),
                );
                let paint = mask.clay(None).unwrap();
                paint.lookup(clay.land(q, 0.02).0, false)
            });
            places.collect::<Vec<_>>()
        };
        for width in [0.03, 0.12] {
            let round = |strength| line(&clay, &Scar::painting(name.clone(), width, strength));
            let own = |strength| {
                let blank = Scar::own(recipe.clone(), width, strength).on_mask(name.clone());
                line(&clay, &blank)
            };
            // What is painted, and what is left where it gets wiped off again.
            let theirs = [painted(&[round(0.8)]), painted(&[round(0.8), round(-0.5)])];
            let ours = [painted(&[own(0.8)]), painted(&[own(0.8), own(-0.5)])];
            for (a, b) in theirs.iter().zip(&ours) {
                let most = a.iter().copied().fold(0.0, f32::max);
                assert!(most > 0.2, "{width}: {most}");
                let both = a.iter().zip(b).map(|(a, b)| (a - b).abs());
                let off = both.fold(0.0, f32::max);
                assert!(off < 1e-3, "{width}: {off}");
            }
        }
    }

    /// The brushes that come with the app can be written as recipes, which do the same and
    /// take about as long.
    #[test]
    fn recipes_do_what_our_own_brushes_do() {
        let body = arm();
        for (brush, most, text) in SAME {
            let recipe = Recipe::new("same", &format!("{NEAR}{text}"), &[]).unwrap();
            let recipe = Arc::new(recipe);
            for (width, strength) in [(0.05, 0.7), (0.1, -0.5)] {
                // It only knows how to heal.
                let strength = if brush == Brush::Scar {
                    0.7f32
                } else {
                    strength
                };
                let mut start = Clay::new(body.clone());
                let lump = line(&start, &Scar::sculpting(Brush::Clay, 0.08, 0.9));
                start.add(&[lump]);
                start.fill_in(&|| false);
                let before = heights(&start);
                let once = |blank: Scar| {
                    let mut clay = start.clone();
                    let scar = line(&clay, &blank);
                    clay.begin();
                    let time = Instant::now();
                    for i in 0..scar.points().len() {
                        clay.sculpt(&scar, i..i + 1);
                    }
                    let each = time.elapsed().as_secs_f32() * 1e3 / scar.points().len() as f32;
                    clay.finish(&[scar]);
                    (heights(&clay), each)
                };
                // The first time it still has to find out how far the body is.
                let does = |blank: Scar| {
                    let (heights, _) = once(blank.clone());
                    let times = (0..3).map(|_| once(blank.clone()).1);
                    (heights, times.fold(f32::INFINITY, f32::min))
                };
                let (ours, time) = does(Scar::sculpting(brush, width, strength));
                let (own, own_time) = does(Scar::own(recipe.clone(), width, strength));
                let furthest = |a: &[f32], b: &[f32]| {
                    let both = a.iter().zip(b);
                    both.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
                };
                let did = furthest(&ours, &before);
                let off = furthest(&ours, &own);
                println!(
                    "{brush:?} {width}: does {did:.4}, off by {:.2}%, {time:.2} ms a dab, as a \
                     recipe {own_time:.2} ms",
                    100.0 * off / did
                );
                // Some of them do next to nothing here. Nobody sees a twentieth of a millimeter.
                assert!(did > 5e-5, "{brush:?} {width}");
                assert!(off < (most * did).max(5e-5), "{brush:?} {width}");
            }
        }
    }
}
