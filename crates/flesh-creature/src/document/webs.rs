//! Fans of limbs and the thin skin between them, in the creature's file.

use flesh_kernel::{Armature, Spot, Vec3, Web};
use flesh_syntax::Edit;

use super::{Called, Document, to_nearest, tuple};
use crate::body::{place, steps};
use crate::library::creatures;

/// Several limbs that leave the body side by side, such as fingers or the rays of a fin.
#[derive(Debug, Clone)]
pub struct Fan<'a> {
    /// The joint they grow from.
    pub from: &'a str,
    /// The joint after that and how far along the way there, from 0 to 1, if they come
    /// out of the side of a bone.
    pub toward: Option<(&'a str, f32)>,
    /// The points of each limb at rest and how thick it is there.
    pub rays: Vec<Vec<(Vec3, f32)>>,
    pub softness: f32,
    /// What is between each limb and the next.
    pub skin: Option<FanSkin>,
}

/// The skin of a [`Fan`]. See [`Web`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FanSkin {
    /// How far out it goes, from 0 to 1 along the limbs.
    pub reach: f32,
    pub thickness: f32,
    pub hollow: f32,
}

/// What the parts of a [`Fan`] are called.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FanNames {
    pub rays: Vec<String>,
    pub webs: Vec<String>,
}

impl Document {
    /// Adds limbs that leave the body side by side, with the skin between them. With
    /// `twin_of` they go by the names on the other side. Finish with
    /// [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if they cannot be there.
    pub fn add_fan(
        &mut self,
        fan: &Fan<'_>,
        called: Called<'_>,
        twin_of: Option<&FanNames>,
    ) -> Option<FanNames> {
        self.cancel();
        let drag = self.start("");
        let names = self.try_fan(fan, called, twin_of);
        let is_there = names.as_ref().is_some_and(|names| {
            let body = self.build();
            let find = |joint: &str| body.points.iter().find(|h| h.joint == joint);
            let rays = names.rays.iter().zip(&fan.rays);
            let landed = rays.into_iter().all(|(name, points)| {
                points.iter().enumerate().all(|(i, (at, radius))| {
                    find(&format!("{name}.{i}")).is_some_and(|point| {
                        point.position.distance(*at) < 1e-3 && (point.radius - radius).abs() < 1e-3
                    })
                })
            });
            let intact = drag.points.iter().all(|old| {
                find(&old.joint).is_some_and(|new| new.position.distance(old.position) < 1e-4)
            });
            let skin = body.armature.iter().flat_map(Armature::webs);
            let skin = skin.filter(|web| names.webs.iter().any(|name| **name == *web.name));
            landed && intact && skin.count() == names.webs.len()
        });
        if !is_there {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        names.filter(|_| is_there)
    }

    fn try_fan(
        &mut self,
        fan: &Fan<'_>,
        called: Called<'_>,
        twin_of: Option<&FanNames>,
    ) -> Option<FanNames> {
        let mut names = FanNames::default();
        for (i, ray) in fan.rays.iter().enumerate() {
            let called = match twin_of {
                Some(twins) => Called::TwinOf(twins.rays.get(i)?),
                None => called,
            };
            let name = self.fresh_name("ray", called)?;
            let lines = self.limb_lines(fan.from, fan.toward, ray, fan.softness)?;
            self.add_block("bone", &name, &lines)?;
            names.rays.push(name);
        }
        let Some(skin) = fan.skin else {
            return Some(names);
        };
        for i in 1..fan.rays.len() {
            let called = match twin_of {
                Some(twins) => Called::TwinOf(twins.webs.get(i - 1)?),
                None => called,
            };
            let name = self.fresh_name("skin", called)?;
            let side = |i: usize| {
                let (ray, bones) = (&names.rays[i], fan.rays[i].len() - 1);
                let end = to_nearest(skin.reach * bones as f32, 1e4);
                format!("[{ray}.points[0], {ray}.points[{end}]]")
            };
            let [from, to] = [side(i - 1), side(i)];
            let mut lines = vec![("from", from), ("to", to)];
            lines.extend(look(skin.thickness, skin.hollow));
            self.add_block("tarp", &name, &lines)?;
            names.webs.push(name);
        }
        Some(names)
    }

    pub(super) fn add_block(
        &mut self,
        kind: &str,
        name: &str,
        lines: &[(&str, String)],
    ) -> Option<()> {
        let lines: Vec<_> = lines.iter().map(|(name, text)| (*name, &**text)).collect();
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name))?;
        let edit = Edit::add_primitive(view, kind, name, &lines)?;
        let tree = self.tree().apply(vec![edit]).ok()?;
        self.set_tree(tree);
        Some(())
    }

    /// Hangs skin between bones, and returns its name. The one that it comes with does not
    /// matter. Finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if it cannot be there.
    pub fn add_web(&mut self, web: &Web, called: Called<'_>) -> Option<String> {
        self.cancel();
        let name = self.fresh_name("skin", called)?;
        let drag = self.start("");
        let added = self.web_lines(web).and_then(|lines| {
            self.add_block("tarp", &name, &lines)?;
            self.web(&name)
        });
        if added.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        added.map(|_| name)
    }

    fn web(&self, name: &str) -> Option<Web> {
        let armature = self.build().armature?;
        let mut webs = armature.webs().iter();
        webs.find(|web| &*web.name == name).cloned()
    }

    /// Changes skin to `web`, which has the same name, as a move in a drag. Returns false
    /// if there is no such skin.
    pub fn set_web(&mut self, web: &Web) -> bool {
        self.drag = Some(self.start(&web.name));
        let lines = self.web(&web.name).and_then(|old| {
            let old = self.web_lines(&old)?;
            let new = self.web_lines(web)?.into_iter();
            Some(new.filter(|line| !old.contains(line)).collect())
        });
        self.set_lines("tarp", &web.name, lines)
    }

    /// Takes skin off. Finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel). Returns false for some that the creature inherits.
    pub fn delete_web(&mut self, name: &str) -> bool {
        self.remove_part(name) && self.web(name).is_none()
    }

    fn web_lines(&self, web: &Web) -> Option<Vec<(&'static str, String)>> {
        let side = |[from, to]: &[Spot; 2]| {
            let [from, to] = [self.spot(from)?, self.spot(to)?];
            Some(format!("[{from}, {to}]"))
        };
        let [from, to] = &web.sides;
        let mut lines = vec![("from", side(from)?), ("to", side(to)?)];
        lines.extend(look(web.thickness, web.hollow));
        Some(lines)
    }

    /// A place on a bone as it is written down.
    pub(super) fn spot(&self, Spot { home, along }: &Spot) -> Option<String> {
        let (limb, end) = place(home)?;
        // The bone that joins a limb to the body has no number, only its end.
        if end == 0.0 {
            return Some(format!("{limb}.points[0]"));
        }
        let creature = self.creature();
        let host = creature.parts.iter().find(|part| part.name == limb)?;
        // A muscle divides its bone in two.
        let point = format!("{limb}.{}", end.ceil());
        let points = self.build().points;
        let muscle = points.iter().find(|h| h.joint == point);
        let is_halved = muscle.and_then(|h| h.muscle).is_some_and(|size| size > 0.0);
        let bones = if is_halved { 2 } else { steps(host.kind) };
        let start = end - 1.0 / bones as f64;
        let at = (start + (end - start) * f64::from(*along)) as f32;
        Some(format!("{limb}.points[{}]", to_nearest(at, 1e4)))
    }
}

fn look(thickness: f32, hollow: f32) -> [(&'static str, String); 2] {
    [
        ("thickness", to_nearest(thickness, 1e5)),
        ("hollow", to_nearest(hollow, 1e2)),
    ]
}

/// The points of a limb as offsets from where it starts.
pub(super) fn offsets(points: impl Iterator<Item = Vec3>, start: Vec3) -> String {
    let points: Vec<_> = points.map(|at| tuple(at - start)).collect();
    format!("[{}]", points.join(", "))
}
