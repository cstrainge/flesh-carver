//! Fans of limbs and the thin skin between them, in the creature's file.

use std::sync::Arc;

use flesh_kernel::{Armature, Head, Root, Side, Vec3, Web};
use flesh_syntax::Edit;

use super::{Called, Document, heads::head_lines, to_nearest, tuple};
use crate::body::{place, place_on_limb};
use crate::library::creatures;

/// Several limbs that leave the body side by side, such as fingers or the rays of a fin.
#[derive(Debug, Clone)]
pub struct Fan {
    pub rays: Vec<Ray>,
    pub softness: f32,
    /// What is between each limb and the next.
    pub skin: Option<FanSkin>,
    /// Which way up the head on each limb is, if they have heads.
    pub heads: Option<Vec3>,
}

/// One limb of a [`Fan`].
#[derive(Debug, Clone, PartialEq)]
pub struct Ray {
    /// The joint it grows from.
    pub from: Arc<str>,
    /// The joint after that and how far along the way there, from 0 to 1, if it comes out
    /// of the side of a bone.
    pub toward: Option<(Arc<str>, f32)>,
    /// Its points at rest and how thick it is there.
    pub points: Vec<(Vec3, f32)>,
}

/// How to name the parts of a [`Fan`], so that they find their twins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FanSide<'a> {
    /// They have none.
    Alone,
    /// All of it is on this side.
    On(Side),
    /// It is the twin of this one.
    TwinOf(&'a FanNames),
    /// It is spread across the middle. The first limb is on this side and the last one is
    /// its twin.
    Across(Side),
}

impl FanSide<'_> {
    /// How to name number `i` of `count` limbs, or webs, after those that have `names`.
    fn call<'a>(
        self,
        i: usize,
        count: usize,
        names: &'a [String],
        twins: &'a [String],
    ) -> Option<Called<'a>> {
        let other = count - 1 - i;
        Some(match self {
            Self::On(side) => Called::On(side),
            Self::TwinOf(_) => Called::TwinOf(twins.get(i)?),
            Self::Across(side) if i < other => Called::On(side),
            Self::Across(_) if i > other => Called::TwinOf(names.get(other)?),
            Self::Alone | Self::Across(_) => Called::Alone,
        })
    }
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
    /// The head on each limb, if they have heads.
    pub heads: Vec<String>,
}

impl Document {
    /// Adds limbs that leave the body side by side, with the skin between them, in place of
    /// those called `old`. Finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if they cannot be there.
    pub fn add_fan(&mut self, fan: &Fan, side: FanSide<'_>, old: &FanNames) -> Option<FanNames> {
        self.cancel();
        let drag = self.start("");
        let names = self.try_fan(fan, side, old);
        let is_there = names.as_ref().is_some_and(|names| {
            let body = self.build();
            let find = |joint: &str| body.points.iter().find(|h| h.joint == joint);
            let mut rays = names.rays.iter().zip(&fan.rays);
            let landed = rays.all(|(name, ray)| {
                ray.points.iter().enumerate().all(|(i, (at, radius))| {
                    find(&format!("{name}.{i}")).is_some_and(|point| {
                        point.position.distance(*at) < 1e-3 && (point.radius - radius).abs() < 1e-3
                    })
                })
            });
            let mut others = drag.points.iter().filter(|h| !old.rays.contains(&h.spline));
            let intact = others.all(|old| {
                find(&old.joint).is_some_and(|new| new.position.distance(old.position) < 1e-4)
            });
            let skin = body.armature.iter().flat_map(Armature::webs);
            let skin = skin.filter(|web| names.webs.iter().any(|name| **name == *web.name));
            let heads = body.armature.iter().flat_map(Armature::heads);
            let heads = heads.filter(|head| names.heads.iter().any(|name| **name == *head.name));
            landed
                && intact
                && skin.count() == names.webs.len()
                && heads.count() == names.heads.len()
        });
        if !is_there {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        names.filter(|_| is_there)
    }

    fn try_fan(&mut self, fan: &Fan, side: FanSide<'_>, old: &FanNames) -> Option<FanNames> {
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name))?;
        let is_old = |name: &str| {
            let mut old = old.rays.iter().chain(&old.webs).chain(&old.heads);
            old.any(|old| old == name)
        };
        let blocks = view.primitives();
        let blocks = blocks.filter(|block| block.name().is_some_and(is_old));
        let edits: Vec<_> = blocks.map(|block| Edit::remove(block.node())).collect();
        if edits.len() != old.rays.len() + old.webs.len() + old.heads.len() {
            // Some of it is inherited.
            return None;
        }
        // Heads keep the shape that they were pulled into, and their mouths. New ones look like the last.
        let body = self.build().armature;
        let shape = |name: &String| {
            let mut heads = body.iter().flat_map(Armature::heads);
            let head = heads.find(|head| *head.name == **name);
            head.cloned()
        };
        let shapes: Vec<_> = old.heads.iter().map(shape).collect();
        let tree = self.tree().apply(edits).ok()?;
        self.set_tree(tree);

        let nothing = FanNames::default();
        let twins = match side {
            FanSide::TwinOf(twins) => twins,
            _ => &nothing,
        };
        let mut names = FanNames::default();
        let count = fan.rays.len();
        // Each part keeps its name, and with that its scars, its pose and its twin. Another
        // number may have become free since it was made.
        let kept = |names: &[String], i: usize, count: usize, called: Called<'_>| {
            let name = names.get(i)?;
            let fits = match called {
                Called::Alone if side == FanSide::Alone => names.len() == count,
                Called::Alone => Side::of(name).is_none(),
                Called::On(side) => Side::of(name) == Some(side),
                // That comes from the name of the first one.
                Called::TwinOf(_) => false,
            };
            fits.then(|| name.clone())
        };
        // One in the middle that came later may have a name that an old one had.
        let is_free = |document: &Self, name: &str| {
            let creature = document.creature();
            !creature.parts.iter().any(|part| part.name == name)
        };
        for (i, ray) in fan.rays.iter().enumerate() {
            let called = side.call(i, count, &names.rays, &twins.rays)?;
            let kept = kept(&old.rays, i, count, called).filter(|name| is_free(self, name));
            let name = kept.or_else(|| self.fresh_name("ray", called))?;
            let toward = ray.toward.as_ref().map(|(next, t)| (&**next, *t));
            let lines = self.limb_lines(&ray.from, toward, &ray.points, fan.softness)?;
            self.add_block("bone", &name, &lines)?;
            names.rays.push(name);
        }
        for i in 0..fan.heads.map_or(0, |_| count) {
            let called = side.call(i, count, &names.heads, &twins.heads)?;
            let kept = kept(&old.heads, i, count, called).filter(|name| is_free(self, name));
            let name = kept.or_else(|| self.fresh_name("head", called))?;
            let mut lines = vec![(
                "parent",
                format!("{}.points[{}]", names.rays[i], fan.rays[i].points.len() - 1),
            )];
            let shape = shapes.get(i).or(shapes.last()).and_then(Option::as_ref);
            let shape = shape.cloned().unwrap_or_else(|| Head::plain("", ""));
            let up = fan.heads.unwrap_or(Vec3::Y);
            lines.extend(head_lines(&Head { up, ..shape }));
            self.add_block("head", &name, &lines)?;
            names.heads.push(name);
        }
        let Some(skin) = fan.skin else {
            return Some(names);
        };
        for i in 1..count {
            let called = side.call(i - 1, count - 1, &names.webs, &twins.webs)?;
            let kept = kept(&old.webs, i - 1, count - 1, called).filter(|name| is_free(self, name));
            let name = kept.or_else(|| self.fresh_name("skin", called))?;
            let end = |i: usize| {
                let (ray, bones) = (&names.rays[i], fan.rays[i].points.len() - 1);
                let end = to_nearest(skin.reach * bones as f32, 1e4);
                format!("[{ray}.points[0], {ray}.points[{end}]]")
            };
            let mut lines = vec![("from", end(i - 1)), ("to", end(i))];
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

    pub(super) fn web_lines(&self, web: &Web) -> Option<Vec<(&'static str, String)>> {
        let mut lines = Vec::new();
        let names = [("from", "from_offsets"), ("to", "to_offsets")];
        for ((at, offsets), side) in names.into_iter().zip(&web.sides) {
            if at == "to" && web.is_free() {
                lines.push(("edge", self.spot_offsets(side)));
                continue;
            }
            lines.push((at, self.spots(side)?));
            if !Web::follows(side) {
                lines.push((offsets, self.spot_offsets(side)));
            }
        }
        lines.extend(look(web.thickness, web.hollow));
        if web.hangs {
            lines.push(("hangs", "true".to_owned()));
        }
        Some(lines)
    }

    /// The places of a side of some skin as they are written down.
    pub(super) fn spots(&self, side: &[Root]) -> Option<String> {
        let spots = side.iter().map(|spot| self.spot(spot));
        Some(format!(
            "[{}]",
            spots.collect::<Option<Vec<_>>>()?.join(", ")
        ))
    }

    fn spot_offsets(&self, side: &[Root]) -> String {
        let body = self.build().armature;
        let flesh = body.and_then(|body| body.compile().ok());
        let offsets = side.iter().map(|spot| {
            // The bone that joins a limb to the body has a place only at its end.
            let is_joint = place(&spot.home).is_some_and(|(_, end)| end == 0.0);
            let bone = flesh.as_ref().and_then(|flesh| flesh.part(&spot.home));
            let length = bone.map_or(0.0, |bone| bone.rest.length());
            let spot = spot.clone();
            tuple(
                if is_joint {
                    spot.reseated(1.0, length)
                } else {
                    spot
                }
                .offset,
            )
        });
        format!("[{}]", offsets.collect::<Vec<_>>().join(", "))
    }

    /// A place on a bone as it is written down.
    pub(super) fn spot(&self, Root { home, along, .. }: &Root) -> Option<String> {
        let (limb, end) = place(home)?;
        // The bone that joins a limb to the body has no number, only its end.
        if end == 0.0 {
            return Some(format!("{limb}.points[0]"));
        }
        let creature = self.creature();
        let host = creature.parts.iter().find(|part| part.name == limb)?;
        let at = place_on_limb(&self.build().points, limb, host.kind, end, *along) as f32;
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
