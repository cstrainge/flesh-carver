use std::f32::consts::TAU;

use glam::{Vec2, Vec3};

use crate::{PosedPlate, Stuff};

/// How much further than the limb a window is wide, how high its rim is and how far out,
/// how deep the soft skin lies in it, and how high its folds are, in radii of the limb.
const GAP: f32 = 0.55;
const RIM: f32 = 0.2;
const BAND: f32 = 0.5;
const SUNK: f32 = 0.3;
const FOLD: f32 = 0.1;
/// How much higher the folds get where the limb leans over them.
const PRESSED: f32 = 1.2;
/// How much the folds differ around the limb: in how far out they are, and in how high.
const UNEVEN: f32 = 1.3;
const DEEPER: f32 = 0.5;
/// How many folds there are across a radius of the limb.
const FOLDS: f32 = 1.7;
/// How much wider it gets further out, since a limb swings further there.
const SPREAD: f32 = 0.18;
/// Where soft skin starts inside of the limb, and how far it goes on under the rim, for a mesh.
const INNER: f32 = 0.6;
const UNDER: f32 = 0.4;
/// How much further than that its color goes, so that no edge of it shows.
const PAINTED: f32 = 0.2;
/// How much of what it is cut into stays at least, and how far the surface may fall away
/// around it on average, in radii of the limb. Otherwise it opens less, and not at all below
/// the last of these.
const CORE: f32 = 0.5;
const FALLS: f32 = 0.5;
const LEAST: f32 = 0.35;
/// The part of a mesh of its edge that is the wall of the opening.
const WALL: f32 = 0.35;
/// How rounded its edge is.
const EDGE: f32 = 0.16;

/// An opening in something hard that a solid limb comes out of, with a raised rim. Soft
/// skin closes it a little deeper down, so that the limb can swing without tearing a hole.
///
/// It is in the frame of what it is cut into, and stays there when the limb moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// Where the limb turns, and which way it points at rest.
    pub root: Vec3,
    pub axis: Vec3,
    /// How far out along the axis it cuts.
    pub long: f32,
    /// How thick the limb is.
    pub thick: f32,
    /// How open it is, from 0 to 1.
    pub open: f32,
    /// Which way the limb leans out of the axis, as long as the sine of how far.
    pub lean: Vec3,
    /// The color of the soft skin in it, as light.
    pub color: Vec3,
}

/// What is left of something hard with a window in it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cut {
    /// With the rim, and with the opening too.
    pub raised: f32,
    pub hard: f32,
    /// Distance to the soft skin in the window.
    pub soft: f32,
}

impl Window {
    /// The most that the rim stands out, and how much steeper than a distance it all gets.
    pub(crate) fn rise(&self) -> f32 {
        RIM * self.open * self.thick
    }

    /// How deep the soft skin lies at most.
    pub(crate) fn depth(&self) -> f32 {
        (SUNK + FOLD * (1.0 + PRESSED + DEEPER) + EDGE) * self.open * self.thick
    }

    pub(crate) const STEEPER: f32 = 1.0
        + 1.54 * RIM / BAND
        + (std::f32::consts::TAU * FOLDS + 2.5 * UNEVEN) * FOLD * (1.0 + PRESSED + DEEPER);

    /// The window as it goes through a plate, if the limb comes out of it at all. `thick` tells
    /// how far along the limb it is how thick.
    pub(crate) fn through(&self, plate: &PosedPlate, thick: &[(f32, f32)]) -> Option<Self> {
        let far = plate.center.distance(self.root) + plate.radius;
        if plate.at_least(self.root) > far {
            return None;
        }
        // From a little inside of the root out to the last place where it is in the plate.
        let step = 0.25 * self.thick.max(far / 24.0);
        let count = (far / step) as usize + 4;
        let mut end = None;
        let mut deepest = 0.0f32;
        for i in 0..count {
            let along = (i as f32 - 4.0) * step;
            let away = plate.distance(self.root + self.axis * along);
            if away < 0.0 {
                end = Some(along);
                deepest = deepest.max(-away);
            } else if end.is_some() {
                break;
            }
        }
        let end = end?;
        let next = thick.iter().position(|(far, _)| *far >= end);
        let own = match next {
            Some(0) => thick[0].1,
            Some(i) => {
                let [(a, from), (b, to)] = [thick[i - 1], thick[i]];
                from + (to - from) * (end - a) / (b - a).max(1e-9)
            }
            None => thick.last()?.1,
        };
        let own = Self {
            thick: own.max(1e-4),
            ..*self
        };
        own.fitted(plate, end, deepest, step)
    }

    /// As open as there is room for it, where the limb comes out at about `end`.
    fn fitted(&self, plate: &PosedPlate, end: f32, deepest: f32, step: f32) -> Option<Self> {
        let long = end.max(0.0) + 2.5 * self.thick;
        // Where it comes out, to a fraction of a step.
        let mut out = [end, end + step];
        for _ in 0..8 {
            let middle = 0.5 * (out[0] + out[1]);
            let is_in = plate.distance(self.root + self.axis * middle) < 0.0;
            out[usize::from(!is_in)] = middle;
        }
        let at = self.root + self.axis * out[0];
        let side = self.axis.any_orthonormal_vector();
        let over = self.axis.cross(side);
        // Something narrow has no room for a wide one, and something thin none for a deep one.
        let has_room = |open: f32| {
            let there = Self { open, ..*self };
            let wide = self.thick * (1.0 + GAP * open);
            let falls = |k: usize| {
                let way = Vec2::from_angle(k as f32 * TAU / 12.0);
                plate.distance(at + (side * way.x + over * way.y) * wide)
            };
            there.depth() <= (1.0 - CORE) * deepest
                && (0..12).map(falls).sum::<f32>() / 12.0 <= FALLS * self.thick
        };
        let mut open = [0.0, self.open];
        if has_room(self.open) {
            open[0] = self.open;
        } else {
            for _ in 0..8 {
                let middle = 0.5 * (open[0] + open[1]);
                open[usize::from(!has_room(middle))] = middle;
            }
        }
        // Less than this is a crack and no gap.
        (open[0] > LEAST * self.open).then_some(Self {
            long,
            open: open[0],
            ..*self
        })
    }

    /// A point of the soft skin in it, see [`PosedPlate::window_spot`]. `hard` is how far the
    /// surface is without a window.
    pub(crate) fn spot(&self, turn: f32, out: f32, hard: impl Fn(Vec3) -> f32) -> Vec3 {
        let side = self.axis.any_orthonormal_vector();
        let way = side * turn.cos() + self.axis.cross(side) * turn.sin();
        let inner = INNER * self.thick;
        let mut along = self.long;
        let mut nearest = (f32::INFINITY, self.root);
        for _ in 0..48 {
            let under = UNDER * self.open;
            let wide = self.thick * (1.0 + GAP * self.open + under) + SPREAD * along.max(0.0);
            let p = self.root + self.axis * along + way * (inner + (wide - inner) * out);
            let away = self.sunk(p, hard(p));
            if away.abs() < nearest.0 {
                nearest = (away.abs(), p);
            }
            if away.abs() < 1e-4 * self.thick || along < 0.0 {
                break;
            }
            along -= 0.9 * away;
        }
        // Past the side of something narrow there is nothing to lie in, so it stays below.
        let past = (nearest.0 - 0.05 * self.thick).max(0.0);
        let from = nearest.1 - self.root;
        let across = from.reject_from_normalized(self.axis);
        let back = (past / across.length().max(1e-6)).min(0.5);
        nearest.1 - across * back - self.axis * past
    }

    /// About where its edge is, for a mesh: from deep down in the opening, over the edge and the
    /// rim, to where that ends. See [`PosedPlate::rim_spot`].
    pub(crate) fn rim(&self, turn: f32, out: f32, hard: impl Fn(Vec3) -> f32) -> Vec3 {
        let side = self.axis.any_orthonormal_vector();
        let way = side * turn.cos() + self.axis.cross(side) * turn.sin();
        let past = ((out - WALL) / (1.0 - WALL)).max(0.0);
        let beyond = past * 1.4 * BAND * self.thick;
        let mut along = self.long;
        let mut nearest = (f32::INFINITY, self.root);
        for _ in 0..48 {
            let wide = self.thick * (1.0 + GAP * self.open) + SPREAD * along.max(0.0);
            let p = self.root + self.axis * along + way * (wide + beyond);
            let away = hard(p);
            if away.abs() < nearest.0 {
                nearest = (away.abs(), p);
            }
            if away.abs() < 1e-4 * self.thick || along < 0.0 {
                break;
            }
            along -= 0.9 * away;
        }
        let deep = (1.0 - out / WALL).max(0.0) * 0.9 * self.depth();
        nearest.1 - self.axis * deep
    }

    /// Where a point of the surface goes that must not show in it or stick out of its rim.
    pub(crate) fn under(&self, p: Vec3) -> Vec3 {
        let from = p - self.root;
        let along = from.dot(self.axis);
        if along >= self.long {
            return p;
        }
        let wide = self.thick * (1.0 + GAP * self.open);
        let side = match along > 0.0 {
            true => from.reject_from_normalized(self.axis).length() - wide - SPREAD * along,
            false => from.length() - wide,
        };
        let part = (1.0 - side / (0.9 * BAND * self.thick)).clamp(0.0, 1.0);
        p - self.axis * (1.1 * self.depth() * part * part * (3.0 - 2.0 * part))
    }

    /// How far the soft skin is, as if it went on forever.
    fn sunk(&self, p: Vec3, hard: f32) -> f32 {
        let from = p - self.root;
        let across = from.reject_from_normalized(self.axis);
        let out = across.length();
        let unit = self.thick;
        let way = across / out.max(1e-6);
        let leans = self.lean.dot(way).clamp(-0.5, 1.0);
        // No two sides are the same, but the left and the right of a creature are.
        let uneven = UNEVEN * (way.y + way.z * (0.6 + way.y)) * (out / unit).min(1.0);
        let deeper = DEEPER * (0.8 * way.z - 0.6 * way.y) * (out / unit).min(1.0);
        let high = FOLD * unit * self.open * (1.0 + PRESSED * leans + deeper);
        let wave = (TAU * FOLDS * out / unit + uneven).sin();
        hard + SUNK * self.open * unit - high * wave
    }

    /// How far around it nothing is raw or swells up, in radii of the limb, and how far on it
    /// takes to get as raw as elsewhere.
    pub(crate) const CALM: [f32; 2] = [0.5, 1.2];

    /// From 0 in it to 1 far away from it.
    pub(crate) fn beyond(&self, p: Vec3) -> f32 {
        let from = p - self.root;
        let along = from.dot(self.axis);
        let wide = self.thick * (1.0 + GAP * self.open);
        let side = match along > 0.0 {
            true => {
                let out = from.reject_from_normalized(self.axis).length();
                (out - wide - SPREAD * along) * 0.984
            }
            false => from.length() - wide,
        };
        let away = side.max(along - self.long) / self.thick;
        let [from, to] = Self::CALM;
        let part = ((away - from) / (to - from)).clamp(0.0, 1.0);
        part * part * (3.0 - 2.0 * part)
    }

    /// If soft skin at `p` belongs to it.
    pub(crate) fn holds(&self, p: Vec3) -> bool {
        let from = p - self.root;
        let along = from.dot(self.axis);
        let out = from.reject_from_normalized(self.axis).length();
        let under = UNDER + PAINTED;
        let wide = self.thick * (1.0 + GAP * self.open + under) + SPREAD * along.max(0.0);
        (-self.thick..self.long).contains(&along) && out < wide
    }

    /// Its color, or `None` if it is clay.
    pub fn paint(&self) -> Option<Vec3> {
        (!Stuff::Flesh.is_unpainted(self.color)).then_some(self.color)
    }

    /// Cuts it into what is `hard` away from `p`.
    pub(crate) fn cut(&self, p: Vec3, hard: f32) -> Cut {
        let from = p - self.root;
        let along = from.dot(self.axis);
        let across = from - self.axis * along;
        let out = across.length();
        let unit = self.thick;
        let wide = unit * (1.0 + GAP * self.open);
        // A cone that starts with a ball around the root and ends beyond the surface.
        let side = if along > 0.0 {
            (out - wide - SPREAD * along) * 0.984
        } else {
            from.length() - wide
        };
        let away = side.max(along - self.long);

        let x = (side / (BAND * unit) - 0.35).clamp(-1.0, 1.0);
        let left = 1.0 - x * x;
        // It fades toward the end, so that nothing further out gets a rim.
        let near = ((self.long - along) / unit).clamp(0.0, 1.0);
        let raised = hard - self.rise() * left * left * near;
        let edge = EDGE * unit * self.open;
        let round = (edge - (raised + away).abs()).max(0.0);
        let cut = raised.max(-away) + round * round / (4.0 * edge.max(1e-9));
        // It is only a pocket, so that several of them never cut something in two.
        let cut = cut.min(hard + self.depth());

        let sunk = self.sunk(p, hard);
        // It goes on under the rim.
        Cut {
            raised,
            hard: cut,
            soft: sunk.max(away - 0.5 * unit),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> Window {
        Window {
            root: Vec3::ZERO,
            axis: Vec3::Y,
            long: 3.0,
            thick: 0.5,
            open: 1.0,
            lean: Vec3::ZERO,
            color: Vec3::ZERO,
        }
    }

    #[test]
    fn a_window_leaves_a_gap_with_soft_skin_deeper_down_and_a_rim() {
        // A floor at y = 1 with the limb coming up through it.
        let at = |x: f32, y: f32| window().cut(Vec3::new(x, y, 0.0), y - 1.0);
        assert!(at(0.7, 0.95).hard > 0.0, "nothing hard next to the limb");
        assert!(at(0.7, 0.95).soft > 0.0, "a gap over the soft skin");
        assert!(at(0.7, 0.7).soft < 0.0, "soft skin closes it");
        assert!(at(1.15, 1.03).hard < 0.0, "a raised rim");
        let far = at(3.0, 1.2);
        assert!(
            (far.hard - 0.2).abs() < 1e-5,
            "nothing changes further away"
        );
        assert!(far.soft > 1.0);
    }

    #[test]
    fn it_never_gets_steeper_than_it_says() {
        let mut leaning = window();
        leaning.lean = Vec3::X * 0.8;
        let floor = |p: Vec3| leaning.cut(p, p.y - 1.0);
        for i in 0..4000 {
            let t = i as f32;
            let p = Vec3::new(
                (t * 0.37).sin() * 2.0,
                1.0 + (t * 0.73).sin(),
                (t * 0.51).cos(),
            );
            for way in [Vec3::X, Vec3::Y, Vec3::Z] {
                let (a, b) = (floor(p), floor(p + way * 1e-2));
                for change in [b.hard - a.hard, b.soft - a.soft] {
                    assert!(change.abs() < 1.05e-2 * Window::STEEPER, "{p} {change}");
                }
            }
        }
    }

    /// Two hips on a narrow chest once cut it in two, and an export lost the smaller half.
    #[test]
    fn deep_inside_nothing_is_cut_away() {
        for x in [-0.6, 0.0, 0.4] {
            let deep = window().cut(Vec3::new(x, -0.2, 0.1), -1.2);
            assert!(deep.hard < 0.0, "{x}");
        }
    }
}
