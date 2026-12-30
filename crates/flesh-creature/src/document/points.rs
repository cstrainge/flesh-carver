//! Taking joints out of the middle of a limb, and putting new ones in.

use flesh_kernel::{Armature, Field, Plate, Vec3};
use flesh_syntax::ast::{Expr, Primitive};
use flesh_syntax::{Edit, Node, Num, Tree};

use super::contours::respread;
use super::{Document, last_line, own_block, rounded, tuple};
use crate::Handle;
use crate::library::creatures;

/// Properties with one number for each point, if the list is that long.
pub(super) const PER_POINT: [&str; 15] = [
    "bow",
    "bow_side",
    "points",
    "radius",
    "aspect",
    "pinch",
    "flatten",
    "tone",
    "crease",
    "wring",
    "fat",
    "turns",
    "solid",
    "core",
    "core_aspect",
];
/// How far anything else may move, in meters.
const SLACK: f32 = 1e-3;

/// What became of the joints of a limb that lost or gained one.
#[derive(Debug, Clone, PartialEq)]
pub struct Renumbered {
    limb: String,
    change: Change,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    /// The point of this number is gone.
    Out(usize),
    /// There is a new point of this number.
    In(usize),
}

impl Renumbered {
    /// Whether a joint or bone was on this limb.
    pub fn is_on(&self, joint: &str) -> bool {
        joint.split('.').next() == Some(&*self.limb)
    }

    /// The new name of a joint. `None` if it is gone. The joints that shaped a bone go
    /// when the bone does.
    pub fn name(&self, joint: &str) -> Option<String> {
        if !self.is_on(joint) {
            return Some(joint.to_owned());
        }
        let mut words = joint.splitn(3, '.').skip(1);
        let point: usize = words.next()?.parse().ok()?;
        let step = words.next();
        let point = match self.change {
            Change::Out(gone) if point == gone || step.is_some() && point + 1 == gone => {
                return None;
            }
            Change::Out(gone) if point > gone => point - 1,
            Change::In(new) if step.is_some() && point + 1 == new => return None,
            Change::In(new) if point >= new => point + 1,
            _ => point,
        };
        let step = step.map_or(String::new(), |step| format!(".{step}"));
        Some(format!("{}.{point}{step}", self.limb))
    }

    /// Whether it lost a joint, and did not gain one.
    pub fn is_gone(&self) -> bool {
        matches!(self.change, Change::Out(_))
    }

    /// The joint that is new or gone.
    pub fn joint(&self) -> String {
        let (Change::Out(point) | Change::In(point)) = self.change;
        format!("{}.{point}", self.limb)
    }

    /// Where a place on the limb is now, counted in points. `points` are the old ones.
    fn place(&self, at: f64, points: &[Vec3]) -> f64 {
        let along = |a: Vec3, b: Vec3, p: Vec3| {
            let way = b - a;
            let t = (p - a).dot(way) / way.length_squared().max(1e-12);
            f64::from(t.clamp(0.0, 1.0))
        };
        match self.change {
            Change::Out(gone) => {
                let before = gone as f64 - 1.0;
                if at <= before {
                    at
                } else if at >= before + 2.0 {
                    at - 1.0
                } else {
                    let i = at.floor() as usize;
                    let p = points[i].lerp(points[i + 1], at.fract() as f32);
                    before + along(points[gone - 1], points[gone + 1], p)
                }
            }
            // A new point is in `points` already.
            Change::In(new) => {
                let before = new as f64 - 1.0;
                if at <= before {
                    at
                } else if at >= before + 1.0 {
                    at + 1.0
                } else {
                    let [a, b, c] = [points[new - 1], points[new], points[new + 1]];
                    let split = along(a, c, b).clamp(1e-3, 1.0 - 1e-3);
                    let t = at - before;
                    if t <= split {
                        before + t / split
                    } else {
                        before + 1.0 + (t - split) / (1.0 - split)
                    }
                }
            }
        }
    }
}

/// A place on the bone between two points of a limb.
fn place_between(body: &Armature, from: &Handle, to: &Handle, t: f32) -> Vec3 {
    // A smooth limb has joints between its points.
    let is_one = body
        .find(&format!("{}.{}.1", to.spline, from.index))
        .is_none();
    match body.find(&to.joint).filter(|_| is_one) {
        Some(end) => body
            .find(&from.joint)
            .map_or(from.position, |start| body.place_between(start, end, t)),
        None => from.position.lerp(to.position, t),
    }
}

impl Document {
    /// Takes a joint out of the middle of a limb. The joints on either side are joined
    /// by a straight bone, or by a curve that no longer goes through it. All that is on
    /// the limb stays where it is. Finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, for a joint at either end of a
    /// limb, and for one that this file cannot take out.
    pub fn dissolve(&mut self, joint: &str) -> Option<Renumbered> {
        let points = self.build().points;
        let target = points.iter().find(|h| h.joint == joint)?;
        let count = points.iter().filter(|h| h.spline == target.spline).count();
        if target.index == 0 || target.index + 1 == count {
            return None;
        }
        self.renumber(target, Change::Out(target.index), Vec3::ZERO, 0.0)
    }

    /// Puts a new joint on the bone that ends at the point `joint`, `t` of the way from
    /// 0 to 1. The limb keeps its shape. Finish as with [`dissolve`](Self::dissolve).
    ///
    /// Returns `None`, and leaves the creature as it was, if this file cannot do that.
    pub fn split(&mut self, joint: &str, t: f32) -> Option<Renumbered> {
        let points = self.build().points;
        let target = points.iter().find(|h| h.joint == joint)?;
        let before = target.index.checked_sub(1)?;
        let mut limb = points.iter().filter(|h| h.spline == target.spline);
        let before = limb.find(|h| h.index == before)?;
        let t = t.clamp(0.05, 0.95);
        // Where the bone goes, if it bends.
        let position = place_between(&self.build().armature?, before, target, t);
        let radius = before.radius + (target.radius - before.radius) * t;
        self.renumber(target, Change::In(target.index), position, radius)
    }

    fn renumber(
        &mut self,
        limb: &Handle,
        change: Change,
        position: Vec3,
        radius: f32,
    ) -> Option<Renumbered> {
        self.cancel();
        let drag = self.start("");
        let renumbered = Renumbered {
            limb: limb.spline.clone(),
            change,
        };
        let new = (position - limb.offset, radius);
        let done = self.try_renumber(&drag.points, limb, &renumbered, new);
        if done.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        done.map(|()| renumbered)
    }

    fn try_renumber(
        &mut self,
        points: &[Handle],
        limb: &Handle,
        renumbered: &Renumbered,
        new: (Vec3, f32),
    ) -> Option<()> {
        let before = self.build().armature?;
        let tree = renumber_limb(self.tree(), &self.name, points, limb, renumbered, new)?;
        self.set_tree(tree);

        // Whatever is on the limb has moved with the place that it is on. Put it back.
        for point in self.build().points {
            let old = points
                .iter()
                .find(|old| old.index == 0 && old.spline == point.spline && point.index == 0);
            let Some(old) = old.filter(|old| {
                old.offset.distance(point.offset) > 1e-5 && old.spline != limb.spline
            }) else {
                continue;
            };
            // Those further out come back with the limb they are on.
            let now = self.build().points;
            let now = now.iter().find(|now| now.joint == point.joint)?;
            let by = old.offset - now.offset;
            if by.length() > 1e-5 {
                let count = points.iter().filter(|h| h.spline == old.spline).count();
                self.set_tree(super::shift(
                    self.tree(),
                    &self.name,
                    now,
                    &vec![by; count],
                )?);
            }
        }
        self.put_back(&before)?;

        let after = self.build();
        let stays = points.iter().all(|old| match renumbered.name(&old.joint) {
            None => true,
            Some(name) => {
                let mut points = after.points.iter();
                points.find(|new| new.joint == name).is_some_and(|new| {
                    new.position.distance(old.position) < SLACK
                        && (new.radius - old.radius).abs() < SLACK
                })
            }
        });
        let gained = match renumbered.change {
            Change::Out(_) => after.points.len() + 1 == points.len(),
            Change::In(_) => after.points.len() == points.len() + 1,
        };
        let body = after.armature?;
        let is_whole = body.plates().len() == before.plates().len()
            && body.straps().len() == before.straps().len()
            && body.webs().len() == before.webs().len()
            && body.ties().len() == before.ties().len();
        (stays && gained && is_whole).then_some(())
    }

    /// Puts plates and muscles back where they were in `before`, on whatever bones they
    /// are on now.
    fn put_back(&mut self, before: &Armature) -> Option<()> {
        let old_flesh = before.compile().ok()?;
        let after = self.build().armature?;
        let flesh = after.compile().ok()?;
        for old in before.plates() {
            let plate = after.plates().iter().find(|plate| plate.name == old.name)?;
            let move_over = moved(
                [before, &after],
                [&old_flesh, &flesh],
                [(&old.home, old.along), (&plate.home, plate.along)],
            )?;
            let outline: Vec<_> = old.outline.iter().map(|p| move_over(*p)).collect();
            let is_there = outline.iter().zip(&plate.outline);
            let lift = move_over(old.lift) - move_over(Vec3::ZERO);
            let is_there = is_there.into_iter().all(|(a, b)| a.distance(*b) < 2e-4);
            if !is_there || lift.distance(plate.lift) > 1e-3 {
                let plate = Plate {
                    outline,
                    lift,
                    ..plate.clone()
                };
                self.also(|document| document.set_plate(&plate))
                    .then_some(())?;
            }
        }
        for old in before.straps() {
            let mut strap = after
                .straps()
                .iter()
                .find(|strap| strap.name == old.name)?
                .clone();
            let mut is_there = true;
            for (end, old) in strap.ends.iter_mut().zip(&old.ends) {
                let move_over = moved(
                    [before, &after],
                    [&old_flesh, &flesh],
                    [(&old.home, old.along), (&end.home, end.along)],
                )?;
                let offset = move_over(old.offset);
                is_there &= offset.distance(end.offset) < 2e-4;
                end.offset = offset;
            }
            if !is_there {
                self.also(|document| document.set_strap(&strap))
                    .then_some(())?;
            }
        }
        Some(())
    }
}

/// Takes a point from the frame of a place on one body to that of a place on another.
fn moved(
    [before, after]: [&Armature; 2],
    [old, new]: [&Field; 2],
    [from, to]: [(&str, f32); 2],
) -> Option<impl Fn(Vec3) -> Vec3> {
    let from = before.seat_at_rest(old, from.0, from.1)?;
    let to = after.seat_at_rest(new, to.0, to.1)?;
    Some(move |p| to.inside(from.outside(p)))
}

/// The file with one more or less point in a limb, and with the numbers of the others
/// changed wherever they are used.
fn renumber_limb(
    tree: &Tree,
    creature: &str,
    points: &[Handle],
    limb: &Handle,
    renumbered: &Renumbered,
    (position, radius): (Vec3, f32),
) -> Option<Tree> {
    let block = own_block(tree, creature, &limb.kind, &limb.spline)?;
    let own: Vec<_> = points.iter().filter(|h| h.spline == limb.spline).collect();
    let mut edits = Vec::new();
    for property in PER_POINT {
        let Some(line) = last_line(block, property) else {
            continue;
        };
        let list = line.value()?;
        let mut items = match list.expr()? {
            Expr::List(items) => items.iter().map(|item| item.text()).collect::<Vec<_>>(),
            _ if property == "points" => return None,
            _ => continue,
        };
        if property == "turns" {
            // This one is not spread. What is missing is free.
            items.resize(own.len(), "free".into());
        }
        if items.len() != own.len() {
            // It is spread along the limb, however many points that has.
            continue;
        }
        match renumbered.change {
            Change::Out(gone) => {
                items.remove(gone);
            }
            Change::In(new) => {
                let between = |i: usize| items[i].parse::<f64>().ok();
                let item = match property {
                    "points" => tuple(position),
                    "radius" => Num::from(rounded(radius)).to_string(),
                    // It is that of the bone, which is in two now.
                    "solid" => items[new].clone(),
                    // Half of a curve is off its own straight line by half as much for how
                    // long it is.
                    "bow" | "bow_side" => {
                        let half = Num::from(rounded(0.5 * between(new)? as f32)).to_string();
                        items[new].clone_from(&half);
                        half
                    }
                    "turns" => "free".to_owned(),
                    _ => match (between(new - 1), between(new)) {
                        (Some(a), Some(b)) => {
                            Num::from(rounded((0.5 * (a + b)) as f32)).to_string()
                        }
                        _ => items[new].clone(),
                    },
                };
                items.insert(new, item);
            }
        }
        edits.push(Edit::replace(list, format!("[{}]", items.join(", ")))?);
    }
    // These have one number for each bone. The bigger of two muscles stays.
    let list = |property: &str| {
        let line = last_line(block, property)?;
        let Expr::List(items) = line.value()?.expr()? else {
            return None;
        };
        let items: Vec<_> = items.iter().map(|item| item.text()).collect();
        Some((line.value()?, items))
    };
    let sizes = list("muscle").map_or(Vec::new(), |(_, sizes)| sizes);
    let size = |i: usize| {
        let size = sizes.get(i).map(|size| size.parse::<f64>().unwrap_or(1.0));
        size.unwrap_or(0.0)
    };
    for property in ["muscle", "bulge_at"] {
        let Some((value, mut items)) = list(property) else {
            continue;
        };
        match renumbered.change {
            Change::Out(gone) if gone < sizes.len().max(items.len()) => {
                let out = if size(gone - 1) > size(gone) {
                    gone
                } else {
                    gone - 1
                };
                if out < items.len() {
                    items.remove(out);
                }
                if items.is_empty() {
                    items.push("0.5".into());
                }
            }
            Change::In(new) if new <= items.len() => items.insert(new, items[new - 1].clone()),
            _ => {}
        }
        edits.push(Edit::replace(value, format!("[{}]", items.join(", ")))?);
    }

    let long = |a: usize, b: usize| f64::from(own[a].position.distance(own[b].position));
    let skin = match renumbered.change {
        Change::Out(gone) => {
            let [first, second] = [long(gone - 1, gone), long(gone, gone + 1)];
            let bend = first / (first + second).max(1e-9);
            let before = gone as f64 - 1.0;
            let place = move |at: f64| {
                let t = at - before;
                if t <= 0.0 {
                    at
                } else if t >= 1.0 {
                    at + 1.0
                } else if t < bend {
                    before + t / bend
                } else {
                    before + 1.0 + (t - bend) / (1.0 - bend).max(1e-9)
                }
            };
            respread(block, own.len(), own.len() - 2, place)
        }
        Change::In(new) => {
            let new_at = own[new - 1].offset + position;
            let from = f64::from(own[new - 1].position.distance(new_at));
            let bend = from / long(new - 1, new).max(1e-9);
            let before = new as f64 - 1.0;
            let place = move |at: f64| {
                let t = at - before;
                if t <= 0.0 {
                    at
                } else if t >= 2.0 {
                    at - 1.0
                } else if t < 1.0 {
                    before + t * bend
                } else {
                    before + bend + (t - 1.0) * (1.0 - bend)
                }
            };
            respread(block, own.len(), own.len(), place)
        }
    };
    edits.extend(skin?);

    let mut places: Vec<_> = own.iter().map(|h| h.position - h.offset).collect();
    if let Change::In(new) = renumbered.change {
        places.insert(new, position);
    }
    let view = creatures(tree).find(|c| c.name() == Some(creature))?;
    for other in view.primitives() {
        for line in other.properties() {
            for index in line.value().into_iter().flat_map(|v| places_on(v, limb)) {
                let at = index.text().parse::<f64>().ok()?;
                let mut now = renumbered.place(at, &places);
                if is_string(other) {
                    // These only listen to joints.
                    now = now.round();
                }
                if now != at {
                    let now = (now * 1e5).round() / 1e5;
                    edits.push(Edit::replace(index, Num::from(now).to_string())?);
                }
            }
        }
    }
    let at = match renumbered.change {
        Change::Out(gone) => (Some(gone), None),
        Change::In(new) => (None, Some(new)),
    };
    for line in view.sliders().flat_map(|slider| slider.lines()) {
        edits.extend(super::sliders::renumbered(
            line,
            &limb.spline,
            own.len(),
            at,
        ));
    }
    let (Change::Out(first) | Change::In(first)) = renumbered.change;
    for line in view.reactions() {
        if let Some(Expr::Index { base, index }) = line.target()?.expr()
            && let Some(Expr::Field { base, .. }) = base.expr()
            && base.text() == limb.spline
            && index.text().parse::<usize>().is_ok_and(|at| at >= first)
        {
            return None;
        }
    }
    tree.apply(edits).ok()
}

fn is_string(block: Primitive<'_>) -> bool {
    block.kind() == Some("string")
}

/// The numbers in a value that say where on a limb something is: the `1.5` of
/// `spine.points[1.5]`.
fn places_on<'t>(value: Node<'t>, limb: &Handle) -> Vec<Node<'t>> {
    if let Some(Expr::Index { base, index }) = value.expr()
        && let Some(Expr::Field {
            base,
            name: "points",
        }) = base.expr()
        && base.text() == limb.spline
    {
        return vec![index];
    }
    value
        .children()
        .flat_map(|child| places_on(child, limb))
        .collect()
}
