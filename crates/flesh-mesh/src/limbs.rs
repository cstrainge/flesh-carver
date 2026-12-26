use crate::{
    cage::Trouble,
    flow::{Crossing, Flow, Loop},
};

/// A stretch of the body between two places where something ends or parts.
pub(crate) struct Tube {
    /// Which of the [`Limbs::ends`] it starts and stops at, going uphill.
    pub ends: [usize; 2],
    /// Edges in it, at rising levels. There is at least one.
    pub inside: Vec<(f64, Crossing)>,
}

pub(crate) struct End {
    pub point: u32,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// The tip of something.
    Tip,
    /// One tube below and two above.
    Split,
    /// Two tubes below and one above, as when an arm grows back into the body.
    Join,
}

/// How a creature's surface falls apart into tubes, found from the surface alone.
pub(crate) struct Limbs {
    pub ends: Vec<End>,
    pub tubes: Vec<Tube>,
}

impl Limbs {
    pub fn new(flow: &Flow) -> Result<Self, Trouble> {
        // Levels right under and right over each special point.
        let mut special = Vec::new();
        for (k, i) in flow.order.iter().enumerate() {
            let (up, down) = (flow.sides(*i, true), flow.sides(*i, false));
            if up.len() == 1 && down.len() == 1 {
                continue;
            }
            if up.len() > 2 || down.len() > 2 {
                return Err(Trouble::Crowded(*i));
            }
            let (under, over) = (k as f64 - 0.5, k as f64 + 0.5);
            special.push((*i, under, over, up, down));
        }

        let mut ends = Vec::new();
        for (point, under, over, up, down) in &special {
            let kind = if up.is_empty() || down.is_empty() {
                Kind::Tip
            } else {
                let above = flow.trace(*over, (*point, up[0]));
                let below = flow.trace(*under, (down[0], *point));
                match (above.holds((*point, up[1])), below.holds((down[1], *point))) {
                    (false, true) => Kind::Split,
                    (true, false) => Kind::Join,
                    _ => return Err(Trouble::Crowded(*point)),
                }
            };
            ends.push(End {
                point: *point,
                kind,
            });
        }

        let mut tubes = Vec::new();
        for (from, (point, _, over, up, _)) in special.iter().enumerate() {
            let ways = if ends[from].kind == Kind::Split {
                2
            } else {
                up.len().min(1)
            };
            for side in &up[..ways] {
                let mut inside = vec![(*over, (*point, *side))];
                let to = (from + 1..special.len()).find(|to| {
                    let (next, under, over, _, down) = &special[*to];
                    let (_, last) = *inside.last().expect("starts with one");
                    let Some(edge) = flow.climb(last, *under) else {
                        return true;
                    };
                    inside.push((*under, edge));
                    let line = flow.trace(*under, edge);
                    if down.iter().any(|side| line.holds((*side, *next))) {
                        return true;
                    }
                    match flow.climb(edge, *over) {
                        Some(edge) => inside.push((*over, edge)),
                        None => return true,
                    }
                    false
                });
                let to = to.ok_or_else(|| Trouble::Other("a limb has no end".into()))?;
                tubes.push(Tube {
                    ends: [from, to],
                    inside,
                });
            }
        }
        Ok(Self { ends, tubes })
    }
}

impl Tube {
    pub fn levels(&self) -> [f64; 2] {
        [self.inside[0].0, self.inside[self.inside.len() - 1].0]
    }

    /// The loop around it at a level.
    pub fn slice(&self, flow: &Flow, level: f64) -> Loop {
        let after = self.inside.partition_point(|(at, _)| *at <= level).max(1);
        let (at, edge) = self.inside[after - 1];
        let edge = if at >= level {
            edge
        } else {
            flow.climb(edge, level).unwrap_or(edge)
        };
        flow.trace(level, edge)
    }
}
