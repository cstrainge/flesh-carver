//! Keeping the free shape of a limb where it is while the limb gets other joints.
//!
//! The rows of a `skin` are spread evenly over the points of a limb. With one point more or
//! less, all of them would slide along it.

use std::sync::Arc;

use flesh_syntax::ast::{Expr, Primitive};
use flesh_syntax::{Edit, Node};

use flesh_kernel::{Contour, Vec3};

use super::{Document, last_line, own_block, tuple};

/// The most rows that a `skin` can have.
const MOST: usize = 64;
/// The least that a number in it can be.
const LEAST: f64 = 0.05;

/// Writes the `skin` of a limb anew for other points, if it has one. `points` is how many
/// there were, and `bones` how many bones there are now. `place` tells where a place on the
/// new limb was on the old one, both counted in points.
///
/// Returns `None` if the file has a `skin` there that is not written out as rows of numbers.
pub(super) fn respread(
    block: Primitive<'_>,
    points: usize,
    bones: usize,
    place: impl Fn(f64) -> f64,
) -> Option<Option<Edit>> {
    let Some(line) = last_line(block, "skin") else {
        return Some(None);
    };
    let value = line.value()?;
    let old = rows(value)?;
    if old.len() < 2 || points < 2 || bones == 0 {
        return None;
    }
    let rate = (old.len() - 1) as f64 / (points - 1) as f64;
    let at = |s: f64| place(s) * rate;
    // As close together as they were, wherever that was closest.
    let steps = (0..bones).map(|i| (at(i as f64 + 1.0) - at(i as f64)).abs());
    let steps = (steps.fold(1.0, f64::max) - 1e-6).ceil() as usize;
    let steps = steps.min((MOST - 1) / bones).max(1);
    let count = steps * bones;
    let mut text = String::from("[");
    for row in 0..=count {
        let s = row as f64 / steps as f64;
        let half = 0.5 / steps as f64;
        let ends = [s - half, s + half].map(|s| at(s.clamp(0.0, bones as f64)));
        let inside = if row == 0 || row == count { 2.0 } else { 1.0 };
        let gap = inside * (ends[1] - ends[0]).abs();
        let numbers = row_at(&old, at(s), gap);
        let numbers = numbers.iter().map(|out| format!("{:.3}", out.max(LEAST)));
        let numbers: Vec<_> = numbers.collect();
        text += &format!("\n        [{}],", numbers.join(", "));
    }
    Some(Some(Edit::replace(value, text + "\n      ]")?))
}

impl Document {
    /// Whether there is a limb with this name that is made of bones, and so can have a skin.
    pub fn is_bone(&self, limb: &str) -> bool {
        let creature = self.creature();
        let mut parts = creature.parts.iter();
        parts.any(|part| part.name == limb && part.kind == "bone")
    }

    /// Gives a limb this skin, as a move in a drag. Returns false if it is not made of
    /// bones, or if the file keeps it from changing.
    pub fn set_limb_skin(&mut self, limb: &str, to: &Contour) -> bool {
        if !self.is_bone(limb) {
            return false;
        }
        self.set_lines("bone", limb, Some(vec![("skin", written(to))]))
    }
}

impl Document {
    /// How far the ends of a muscle are written down to be from their bones. `None` for one
    /// that the creature inherits, or if a slider or something else decides it.
    pub fn muscle_offsets(&self, name: &str) -> Option<[Vec3; 2]> {
        let block = own_block(self.tree(), &self.name, "muscle", name)?;
        let offset = |property: &str| {
            let text = last_line(block, property)?.value()?.text();
            let text = text.trim().strip_prefix('(')?.strip_suffix(')')?.to_owned();
            let numbers = text.split(',').map(|n| n.trim().parse::<f32>().ok());
            let numbers = numbers.collect::<Option<Vec<_>>>()?;
            Some(Vec3::from(<[f32; 3]>::try_from(numbers).ok()?))
        };
        Some([offset("from_offset")?, offset("to_offset")?])
    }

    /// Gives limbs these skins and muscles these offsets, all as one move in a drag. It is a
    /// lot faster than one by one. Returns false if the file keeps any of them from changing.
    pub fn set_skins(
        &mut self,
        skins: &[(String, Arc<Contour>)],
        muscles: &[(String, [Vec3; 2])],
    ) -> bool {
        if !skins.iter().all(|(limb, _)| self.is_bone(limb)) {
            return false;
        }
        let first = skins.first().map(|(limb, _)| &**limb);
        let first = first.or(muscles.first().map(|(name, _)| &**name));
        self.drag = Some(self.start(first.unwrap_or_default()));
        let skins = skins.iter();
        let skins = skins.map(|(limb, skin)| ("bone", limb, vec![("skin", written(skin))]));
        let muscles = muscles.iter().map(|(name, [from, to])| {
            let lines = vec![("from_offset", tuple(*from)), ("to_offset", tuple(*to))];
            ("muscle", name, lines)
        });
        // What comes from a base has no block here yet.
        let mut others = Vec::new();
        let mut edits = Vec::new();
        for (kind, name, lines) in skins.chain(muscles) {
            let Some(block) = own_block(self.tree(), &self.name, kind, name) else {
                others.push((kind, name, lines));
                continue;
            };
            for (property, value) in lines {
                let Some(edit) = Edit::set_property(block.node(), property, &value) else {
                    return false;
                };
                edits.push(edit);
            }
        }
        let Ok(tree) = self.tree().apply(edits) else {
            return false;
        };
        self.set_tree(tree);
        let mut others = others.into_iter();
        others.all(|(kind, name, lines)| self.write_lines(kind, name, Some(lines)))
    }
}

/// A skin as it is written down.
fn written(skin: &Contour) -> String {
    let rows = skin.numbers().chunks(skin.spokes()).map(|row| {
        let numbers: Vec<_> = row.iter().map(|out| format!("{out:.3}")).collect();
        format!("\n        [{}],", numbers.join(", "))
    });
    format!("[{}\n      ]", rows.collect::<String>())
}

fn rows(value: Node<'_>) -> Option<Vec<Vec<f64>>> {
    let Expr::List(rows) = value.expr()? else {
        return None;
    };
    let row = |row: &Node<'_>| match row.expr()? {
        Expr::List(numbers) => {
            let numbers = numbers.iter().map(|n| n.text().trim().parse::<f64>().ok());
            numbers.collect::<Option<Vec<_>>>()
        }
        _ => None,
    };
    let rows: Vec<_> = rows.iter().map(row).collect::<Option<_>>()?;
    let count = rows.first()?.len();
    rows.iter().all(|row| row.len() == count).then_some(rows)
}

/// The numbers for a new row at a place counted in old rows, if the new ones are `gap` old
/// ones apart.
///
/// The flesh is a smooth curve near the numbers, and not through them. This finds those
/// that give the same curve. They are the old ones where a new row lies on an old one and is
/// as far from the next, and are exact for rows twice as close too.
fn row_at(rows: &[Vec<f64>], at: f64, gap: f64) -> Vec<f64> {
    let last = rows.len() - 1;
    let at = at.clamp(0.0, last as f64);
    let first = (at as usize).min(last - 1);
    let t = at - first as f64;
    let s = 1.0 - t;
    let value = [
        s * s * s,
        3.0 * t * t * t - 6.0 * t * t + 4.0,
        3.0 * s * s * s - 6.0 * s * s + 4.0,
        t * t * t,
    ];
    let bend = [s, 3.0 * t - 2.0, 1.0 - 3.0 * t, t];
    let near = [0, 1, 2, 3].map(|i| &rows[(first + i).saturating_sub(1).min(last)]);
    let number = |spoke: usize| {
        let shares = (0..4).map(|i| {
            let share = (value[i] - gap.min(1.0).powi(2) * bend[i]) / 6.0;
            share * near[i][spoke]
        });
        shares.sum()
    };
    (0..rows[0].len()).map(number).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_stays_the_same_with_more_rows() {
        let old: Vec<Vec<f64>> = [1.0, 1.4, 0.7, 0.9, 2.0, 1.1].map(|x| vec![x]).to_vec();
        for i in 0..old.len() {
            assert!((row_at(&old, i as f64, 1.0)[0] - old[i][0]).abs() < 1e-9);
        }
        let new: Vec<_> = (0..11).map(|i| row_at(&old, 0.5 * i as f64, 0.5)).collect();
        // With no gap, it is the curve itself. The ends repeat their last number.
        for i in 10..40 {
            let at = i as f64 * 0.1;
            let [a, b] = [row_at(&old, at, 0.0)[0], row_at(&new, 2.0 * at, 0.0)[0]];
            assert!((a - b).abs() < 1e-9, "{at}: {a} {b}");
        }
    }
}
