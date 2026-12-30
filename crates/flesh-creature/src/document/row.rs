//! Adding many parts at once, such as a row of plates or spines.

use flesh_kernel::{Armature, Field, Plate, Side, Turning, Vec3, mirrored, mirrored_turn};
use flesh_syntax::{Edit, Num};

use super::across::mirrored_skin;
use super::{
    Called, Document, Drag, Slide, corners, last_line, own_block, rounded, tuple, turns_text,
};
use crate::library::creatures;

/// A new part.
#[derive(Clone, Copy, Debug)]
pub enum New<'a> {
    Plate(&'a Plate),
    Limb(LimbCopy<'a>),
}

/// Another limb like one that is there. What hangs from that one is not copied.
#[derive(Clone, Copy, Debug)]
pub struct LimbCopy<'a> {
    /// Which limb, and where it would go. The copy goes there instead.
    pub slide: Slide<'a>,
    /// How big it is, compared with that limb.
    pub size: f32,
}

impl LimbCopy<'_> {
    fn moved(&self, p: Vec3) -> Vec3 {
        let slide = &self.slide;
        slide.to + slide.turn * (p - slide.from) * self.size
    }
}

impl Document {
    /// Adds parts, each with the one for the other side of the body if it has one, and the
    /// side that the first of the two is on. Returns the names of the first ones. `None`,
    /// and nothing is added, if this file cannot do that. Finish with
    /// [`release`](Self::release) or [`cancel`](Self::cancel).
    pub fn add_all(
        &mut self,
        parts: &[(New<'_>, Option<(Side, Twin<'_>)>)],
    ) -> Option<Vec<String>> {
        self.cancel();
        let drag = self.start("");
        let added = self.with_all(&drag, parts);
        self.drag = Some(drag);
        added
    }

    fn with_all(
        &mut self,
        drag: &Drag,
        parts: &[(New<'_>, Option<(Side, Twin<'_>)>)],
    ) -> Option<Vec<String>> {
        let body = self.build().armature?;
        let field = body.compile().ok()?;
        let mut taken = Vec::new();
        let mut names = Vec::new();
        let mut edits = Vec::new();
        for (part, twin) in parts {
            let kind = match part {
                New::Plate(plate) if plate.is_rod => "rod",
                New::Plate(_) => "plate",
                New::Limb(_) => "limb",
            };
            let called = match twin {
                Some((side, _)) => Called::On(*side),
                None => Called::Alone,
            };
            let name = self.fresh_name_besides(kind, called, &taken)?;
            edits.push(match part {
                New::Plate(plate) => self.plate_edit(&field, drag, plate, &name)?,
                New::Limb(copy) => self.limb_edit(&body, &field, drag, copy, None, &name)?,
            });
            taken.push(name.clone());
            if let Some((_, twin)) = twin {
                let called = Called::TwinOf(&name);
                let other = self.fresh_name_besides(kind, called, &taken)?;
                edits.push(match (twin, part) {
                    (Twin::Plate(plate), _) => self.plate_edit(&field, drag, plate, &other)?,
                    (Twin::LimbOn(home), New::Limb(copy)) => {
                        self.limb_edit(&body, &field, drag, copy, Some(home), &other)?
                    }
                    _ => return None,
                });
                taken.push(other);
            }
            names.push(name);
        }
        self.set_tree(drag.before.apply(edits).ok()?);
        let built = self.build().armature;
        let is_there = |name: &String| {
            built.as_ref().is_some_and(|body| {
                body.find(&format!("{name}.0")).is_some()
                    || body.plates().iter().any(|plate| *plate.name == **name)
            })
        };
        if !taken.iter().all(is_there) {
            self.set_tree(drag.before.clone());
            return None;
        }
        Some(names)
    }

    /// Writes a copy of a limb, or how that looks in the mirror if `across` tells what it is
    /// on there.
    fn limb_edit(
        &self,
        body: &Armature,
        field: &Field,
        drag: &Drag,
        copy: &LimbCopy<'_>,
        across: Option<&str>,
        name: &str,
    ) -> Option<Edit> {
        let slide = &copy.slide;
        let first = drag.points.iter().find(|h| h.joint == slide.limb)?;
        let block = own_block(&drag.before, &self.name, &first.kind, &first.spline)?;
        let home = across.or(slide.home)?;
        let (parent, along, _) = self.seat_on(field, drag, home, slide.along)?;
        let seat = body.seat_at_rest(field, home, along)?;
        let front = body.bone(body.find(&format!("{}.1", first.spline))?)?.front;

        let place = |p: Vec3| match across {
            Some(_) => mirrored(p - Vec3::X * body.middle()) + Vec3::X * body.middle(),
            None => p,
        };
        let turned = |way: Vec3| match across {
            Some(_) => mirrored_turn(slide.turn) * mirrored(way),
            None => slide.turn * way,
        };
        let front = turned(front);
        let own = drag.points.iter().filter(|h| h.spline == first.spline);
        let own: Vec<_> = own.collect();
        let points = own.iter().map(|h| place(copy.moved(h.position)) - seat.at);
        let points: Vec<_> = points.collect();
        let radii = own.iter().map(|h| {
            let radius = Num::from(rounded(h.radius * copy.size));
            radius.to_string()
        });
        let radii: Vec<_> = radii.collect();

        let mut lines = vec![
            ("parent", parent),
            ("points", corners(&points)),
            ("radius", format!("[{}]", radii.join(", "))),
            ("front", tuple(front)),
        ];
        if own.iter().any(|h| h.turning != Turning::Free) {
            let turns = own.iter().map(|h| match across {
                Some(_) => h.turning.mirrored(),
                None => h.turning,
            });
            lines.push(("turns", turns_text(turns)));
        }
        if let Some(softness) = last_line(block, "softness") {
            let text = softness.value()?.text();
            // A formula stays as it is.
            let scaled = text.parse::<f32>().ok();
            let scaled = scaled.map(|old| Num::from(rounded(old * copy.size)).to_string());
            lines.push(("softness", scaled.unwrap_or_else(|| text.to_string())));
        }
        if let Some(line) = last_line(block, "skin") {
            let skin = line.value()?;
            lines.push(match across {
                Some(_) => ("skin", mirrored_skin(skin)?),
                None => ("skin", skin.text().to_string()),
            });
        }
        if let Some(line) = last_line(block, "bow_side") {
            let side = line.value()?;
            lines.push(match across {
                Some(_) => ("bow_side", super::across::negated(side)?),
                None => ("bow_side", side.text().to_string()),
            });
        }
        if last_line(block, "hook").is_some() {
            lines.push(("hook", tuple(turned(first.form.hook))));
        }
        for same in [
            "aspect",
            "pinch",
            "flatten",
            "elasticity",
            "muscle",
            "bulge_at",
            "tone",
            "crease",
            "wring",
            "core",
            "core_aspect",
            "bow",
            "curved",
            "segments",
            "fat",
            "loose",
            "solid",
            "sharp",
            "full",
            "width",
            "hollow",
            "bulge",
            "seat",
            "ridges",
            "rings",
            "cover",
            "color",
            "tip_color",
            "seat_color",
            "fade",
            "mottle",
            "shine",
            "glide",
            "secondary",
            "export",
            "material",
        ] {
            if let Some(line) = last_line(block, same) {
                lines.push((same, line.value()?.text().to_string()));
            }
        }
        let lines: Vec<_> = lines.iter().map(|(name, text)| (*name, &**text)).collect();
        let view = creatures(&drag.before).find(|c| c.name() == Some(&self.name))?;
        Edit::add_primitive(view, &first.kind, name, &lines)
    }
}

/// The one of two new parts that goes on the other side.
#[derive(Clone, Copy, Debug)]
pub enum Twin<'a> {
    Plate(&'a Plate),
    /// The mirror image of the limb, on this joint.
    LimbOn(&'a str),
}
