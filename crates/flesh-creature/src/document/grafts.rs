//! Putting ready-made pieces on the body, and making pieces of what is there.

use std::collections::HashSet;

use flesh_kernel::{Side, Vec3, twin_name};

use super::{Called, Document, webs};
use crate::body::{is_limb, place};
use crate::graft::{self, Fit, Names, Piece};

/// Where a piece goes.
#[derive(Clone, Copy, Debug)]
pub struct Graft<'a> {
    /// The joint that it grows from, and the next one with how far toward that, if it is on
    /// the side of a bone.
    pub from: &'a str,
    pub toward: Option<(&'a str, f32)>,
    /// Where the piece starts, at rest.
    pub at: Vec3,
    pub fit: Fit,
    /// If it gets a twin, the side that it is on itself.
    pub side: Option<Side>,
}

/// The limbs of a piece that are on the body itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grafted {
    pub limbs: Vec<String>,
}

impl Document {
    /// Puts a copy of a piece on the body, with its twin if it gets one. Call this for every
    /// move of the pointer, and finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel). Returns `None`, and leaves the creature as it was, if this
    /// file cannot have it there.
    pub fn graft(&mut self, piece: &Piece, to: &Graft<'_>) -> Option<Grafted> {
        self.cancel();
        let drag = self.start("");
        let grafted = self.try_graft(piece, to);
        if grafted.is_none() {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        grafted
    }

    fn try_graft(&mut self, piece: &Piece, to: &Graft<'_>) -> Option<Grafted> {
        let (parent, host, seat) = self.socket(to.from, to.toward)?;
        let material = self.material(host);
        let names = self.graft_names(piece, to.side)?;
        let mut limbs = Vec::new();
        for block in &piece.blocks {
            let name = &names[&block.name];
            let (mut lines, points) = block.lines(&names, to.fit);
            if block.hangs.is_some() {
                let points = points.iter().map(|p| to.at + *p);
                lines.insert(0, ("parent", parent.clone()));
                lines.insert(1, ("points", webs::offsets(points, seat)));
                limbs.push(name.clone());
            }
            if is_limb(&block.kind) && !block.has("front") {
                // What is straight ahead for the piece may not be that here.
                let front = to.fit.turn * Vec3::Z;
                lines.push(("front", super::tuple(front)));
            }
            if is_limb(&block.kind) && !block.has("material") {
                lines.extend(material.clone().map(|skin| ("material", skin)));
            }
            self.add_block(&block.kind, name, &lines)?;
        }
        let built = self.build().armature?;
        let is_there = |limb: &String| built.find(&format!("{limb}.0")).is_some();
        if !limbs.iter().all(is_there) {
            return None;
        }
        if let Some(side) = to.side {
            for limb in &limbs {
                self.also(|document| document.copy_across(limb, side))?;
            }
        }
        built.compile().ok()?;
        Some(Grafted { limbs })
    }

    /// The skin that a limb is written down with.
    fn material(&self, limb: &str) -> Option<String> {
        let creature = self.creature();
        let host = creature.parts.iter().find(|part| part.name == limb)?;
        let skin = host.properties.iter().find(|p| p.name == "material")?;
        Some(skin.steps.last()?.1.node.text())
    }

    /// Free names for the parts of a piece. In the middle of the body its own two sides
    /// stay two sides. On one side of it they are just two parts.
    fn graft_names(&self, piece: &Piece, side: Option<Side>) -> Option<Names> {
        let all: HashSet<&str> = piece.blocks.iter().map(|block| &*block.name).collect();
        let mut names = Names::new();
        let mut taken = Vec::new();
        for block in &piece.blocks {
            if names.contains_key(&block.name) {
                continue;
            }
            let twin = twin_name(&block.name).filter(|twin| all.contains(&**twin));
            let own = Side::of(&block.name);
            let stem = block.name.as_str();
            let stem = own.map_or(stem, |own| stem.trim_end_matches(own.ending()));
            let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_');
            let stem = if stem.is_empty() { "part" } else { stem };
            let called = match (side, own, &twin) {
                (Some(side), ..) => Called::On(side),
                (None, Some(own), Some(_)) => Called::On(own),
                _ => Called::Alone,
            };
            let name = self.fresh_name_besides(stem, called, &taken)?;
            if let (None, Some(twin)) = (side, twin) {
                let other = twin_name(&name)?;
                taken.push(other.clone());
                names.insert(twin, other);
            }
            taken.push(name.clone());
            names.insert(block.name.clone(), name);
        }
        Some(names)
    }

    /// A limb with everything on it, as the text of a piece called `name`. `None` for the
    /// limb that the body starts with. What was carved into it is not in there.
    pub fn piece(&self, joint: &str, name: &str) -> Option<String> {
        let (limb, _) = place(joint)?;
        let creature = self.creature_now();
        let built = creature.build();
        let points = built.points.iter().filter(|point| point.spline == limb);
        let points: Vec<_> = points.collect();
        let (first, last) = (points.first()?, points.last()?);
        let parent = first.parent.as_deref()?;
        let parts = graft::all_on(&creature, HashSet::from([limb]));
        let limb = creature.parts.iter().find(|part| part.name == limb)?.name;
        let blocks = graft::blocks(&creature, &parts, |part| {
            (part.name == limb).then_some(Vec3::ZERO)
        });

        let host = built.points.iter().find(|point| point.joint == parent);
        let thick = host.map_or(first.radius, |host| host.radius);
        let out = (last.position - first.offset).try_normalize()?;
        let mut stems = (1..).map(|i| match i {
            1 => "body".to_owned(),
            i => format!("body{i}"),
        });
        let body = stems.find(|stem| !parts.contains(&**stem))?;
        let start = webs::offsets([-2.0 * thick * out, Vec3::ZERO].into_iter(), Vec3::ZERO);
        let mut text = format!(
            "creature {} {{\n  anatomy {{\n    // Stands for the body that this goes on.\n",
            super::word(name)
        );
        let mut write = |kind: &str, name: &str, lines: &[(&str, String)]| {
            text += &format!("    {kind} {name} {{\n");
            for (property, value) in lines {
                text += &format!("      {property} = {value}\n");
            }
            text += "    }\n";
        };
        let radius = super::rounded(thick).to_string();
        write("bone", &body, &[("points", start), ("radius", radius)]);
        let same = Fit::default();
        for block in &blocks {
            let (mut lines, points) = block.lines(&Names::new(), same);
            if block.hangs.is_some() {
                lines.insert(0, ("parent", format!("{body}.points[1]")));
                let points = webs::offsets(points.into_iter(), Vec3::ZERO);
                lines.insert(1, ("points", points));
            }
            write(&block.kind, &block.name, &lines);
        }
        text += "  }\n}\n";
        Some(text)
    }
}
