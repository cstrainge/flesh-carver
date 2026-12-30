use crate::layers::{Creature, Part};
use crate::value::{Sliders, Value, assign, evaluate};
use crate::{Notice, Source, pieces};
use flesh_kernel::{
    Armature, Beat, Bend, Bone, Bulge, Contour, CrossSection, Expression, Eye, Form, Grain, Head,
    HeadMap, Hide, Joint, JointId, Lesson, Mouth, Plate, Pupil, Quat, Root, Sac, Shaped, Shift,
    Strap, Tie, Tug, Turning, Vec2, Vec3, Web, bow_between, bow_middle, bow_through, square_front,
};
use flesh_syntax::ast::{AssignOp, Assignment, Expr};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::Arc;

/// How many straight bones stand in for the curve between two points.
///
/// Bone names count these, so sculpting would lose its place if this changed.
const STEPS: usize = 6;

/// The piece that a head looks like in files from before heads had a `skin`, unless they
/// name another one as their `shape`.
const OLD_SHAPE: &str = "deer";

/// Whether a kind of part is a limb: points with flesh around them. A `spline`
/// curves through its points, and a `bone` is straight between them.
pub(crate) fn is_limb(kind: &str) -> bool {
    matches!(kind, "spline" | "bone")
}

/// Whether a part is a plate or a rod with a shape of its own. Those without an
/// outline cannot be drawn yet.
pub(crate) fn has_outline(part: &Part<'_>) -> bool {
    matches!(part.kind, "plate" | "rod") && part.properties.iter().any(|p| p.name == "outline")
}

/// Whether a part is a muscle strung between two places. Any other kind of muscle cannot
/// be drawn yet.
pub(crate) fn is_strung(part: &Part<'_>) -> bool {
    part.kind == "muscle" && part.properties.iter().any(|p| p.name == "from")
}

pub(crate) fn is_eye(kind: &str) -> bool {
    kind == "eye"
}

/// Whether a part is detail that repeats all over the skin.
pub(crate) fn is_hide(kind: &str) -> bool {
    kind == "hide"
}

/// Whether a part is a head on a limb.
pub(crate) fn is_head(kind: &str) -> bool {
    kind == "head"
}

/// Whether a part is thin skin between two limbs. A tarp without two sides cannot be drawn
/// yet.
pub(crate) fn is_web(part: &Part<'_>) -> bool {
    part.kind == "tarp" && part.properties.iter().any(|p| p.name == "from")
}

/// Whether a part is something that a face can do, or skin that it pulls at.
pub(crate) fn is_face(kind: &str) -> bool {
    matches!(kind, "expression" | "tug")
}

/// Whether a kind of part is something soft in a limb, like guts.
pub(crate) fn is_sac(kind: &str) -> bool {
    kind == "sac"
}

/// Whether a kind of part makes others move.
pub(crate) fn is_motion(kind: &str) -> bool {
    matches!(kind, "string" | "beat")
}

/// What `layer fat` sets, with the numbers that each can be.
type SetFlesh = fn(&mut Armature, f32);
const FLESH: [(&str, &str, SetFlesh); 4] = [
    ("amount", "from -1 to 1", Armature::set_fat),
    ("jiggle", "from 0 to 1", Armature::set_jiggle),
    ("tight", "from 0 to 1", Armature::set_tight),
    ("squish", "from 0 to 1", Armature::set_squish),
];

/// Whether a part says how much fat the whole creature has.
pub(crate) fn is_fat(kind: &str, name: &str) -> bool {
    (kind, name) == ("layer", "fat")
}

/// Whether a part melts limbs together, or ties their ends together.
pub(crate) fn is_pairing(kind: &str) -> bool {
    matches!(kind, "fuse" | "bond")
}

/// How many bones run from one point to the next.
pub(crate) fn steps(kind: &str) -> usize {
    if kind == "spline" { STEPS } else { 1 }
}

/// The part that a joint belongs to, and how far along its points the joint is:
/// `spine.1.3` is halfway from the second point to the third.
pub(crate) fn place(joint: &str) -> Option<(&str, f64)> {
    let mut words = joint.split('.');
    let (part, point) = (words.next()?, words.next()?.parse::<usize>().ok()?);
    let step = words.next().map_or(Some(0), |step| step.parse().ok())?;
    Some((part, point as f64 + step as f64 / STEPS as f64))
}

/// The joint that ends a limb's `bone`th bone, counted from its first point.
pub(crate) fn joint_name(limb: &str, kind: &str, bone: usize) -> String {
    let steps = steps(kind);
    match bone % steps {
        0 => format!("{limb}.{}", bone / steps),
        step => format!("{limb}.{}.{step}", bone / steps),
    }
}

/// The thinnest that flesh gets, in meters, however far a slider goes.
const MIN_RADIUS: f64 = 0.0005;

/// How much a muscle bunches up as its limb closes. See [`Armature::add_muscle`].
const BULGE: f32 = 2.0;

/// How close to the ends of its bone the thickest place of a muscle gets.
pub const BULGE_AT: [f32; 2] = [0.2, 0.8];

/// The joint where the muscle on a `bone`'s `span`th bone is thickest. It goes by the
/// same names as places on a curve, so that it is halfway for [`place`], wherever on the bone
/// it really is.
fn belly_name(limb: &str, span: usize) -> String {
    format!("{limb}.{span}.{}", STEPS / 2)
}

/// Where along its limb a place on a joint's bone is, in points from the start. `end` is what
/// [`place`] says of that joint, which is not the first of its limb.
pub(crate) fn place_on_limb(
    points: &[Handle],
    limb: &str,
    kind: &str,
    end: f64,
    along: f32,
) -> f64 {
    let point = format!("{limb}.{}", end.ceil());
    let muscle = points.iter().find(|handle| handle.joint == point);
    let along = f64::from(along);
    let Some(split) = muscle.and_then(|handle| handle.bulge_at) else {
        return end - (1.0 - along) / steps(kind) as f64;
    };
    // A muscle divides its bone in two.
    let (first, split) = (end.ceil() - 1.0, f64::from(split));
    if end.fract() == 0.0 {
        first + split + (1.0 - split) * along
    } else {
        first + split * along
    }
}

/// The creature as the kernel sees it.
#[derive(Clone)]
pub struct Body {
    /// `None` if the creature has nothing that can be drawn.
    pub armature: Option<Armature>,
    /// The points the artist placed, which are the joints they can drag. The
    /// joints between them only shape the curve.
    pub points: Vec<Handle>,
    /// What was left out, and why.
    pub notices: Vec<Notice>,
}

/// A point of a limb.
#[derive(Debug, Clone, PartialEq)]
pub struct Handle {
    /// The name of its joint in the armature.
    pub joint: String,
    /// Where it is at rest.
    pub position: Vec3,
    /// How thick the flesh is there.
    pub radius: f32,
    /// How wide it is for its depth. See [`CrossSection::aspect`].
    pub aspect: f32,
    /// The muscle on the bone that ends here, relative to the thickness of the limb. 0
    /// is none. `None` if there cannot be one.
    pub muscle: Option<f32>,
    /// Where along that bone the muscle is thickest, from 0 to 1. `None` without a muscle.
    pub bulge_at: Option<f32>,
    /// How firm the flesh is that folds here. See [`Joint::tone`].
    pub tone: f32,
    /// How deep the skin creases here. See [`Joint::crease`].
    pub crease: f32,
    /// See [`Joint::wring`].
    pub wring: f32,
    /// How thick the bone inside is, as a share of the flesh, or `None` if it is as thick as
    /// usual. See [`Joint::core`].
    pub core: Option<f32>,
    /// How far the middle of the bone that ends here is off its straight line, to the side and
    /// to the front, next to how long it is.
    pub bow: [f32; 2],
    /// Whether its limb runs through its joints as one smooth curve.
    pub is_curved: bool,
    pub core_aspect: f32,
    /// How long the segments of its limb are next to each other. Empty if it has none. See
    /// [`Armature::set_segments`].
    pub segments: Vec<f32>,
    /// How much what is beyond it swings. See [`Joint::loose`].
    pub loose: f32,
    /// How far its limb glides over the body, in meters. See [`Joint::glide`].
    pub glide: f32,
    /// How much plumper it is here than the whole creature. See [`Joint::fat`].
    pub fat: f32,
    /// How solid the bone is that ends here. See [`Bone::solid`]. For the first one, that
    /// is the piece that leads out of the body.
    pub solid: f32,
    /// What the limb is like where it is solid.
    pub form: Form,
    /// Whether its limb stays out of the exported skeleton. See [`Bone::is_secondary`].
    pub is_secondary: bool,
    /// Which way it turns, and how far. See [`Joint::turning`].
    pub turning: Turning,
    pub(crate) spline: String,
    pub(crate) kind: String,
    /// What the positions in the file are relative to.
    pub(crate) offset: Vec3,
    /// Its place in the spline's `points`.
    pub(crate) index: usize,
    /// The joint that its spline grows from.
    pub(crate) parent: Option<String>,
}

pub(crate) type Properties<'a> = HashMap<&'a str, Value>;
/// Joints that are in the armature, and where they are.
type Placed = HashMap<String, (JointId, Vec3)>;
/// How many points each limb has, and how many bones there are to a point.
type Lengths<'a> = HashMap<&'a str, (usize, usize)>;

/// The most segments that a limb has.
const MOST_SEGMENTS: usize = 200;
/// The shortest one, next to an ordinary one, and the thinnest bone, next to its flesh.
const MIN_SEGMENT: f64 = 0.01;
const MIN_CORE: f64 = 0.02;

/// The property that says which edit layer a part is on.
pub(crate) const ON_LAYER: &str = "edit";

fn layer_of(part: &Part<'_>) -> Option<String> {
    let layer = part.properties.iter().find(|p| p.name == ON_LAYER)?;
    Some(layer.steps.last()?.1.node.text())
}

/// A limb with every formula worked out.
struct Spline<'a> {
    name: &'a str,
    kind: &'a str,
    source: Source<'a>,
    parent: Option<String>,
    points: Vec<Point>,
    /// How big the muscle on each bone is. Bones past the end have none.
    muscle: Vec<f64>,
    /// Where along its bone each is thickest. Those past the end are in the middle.
    bulge_at: Vec<f64>,
    softness: f64,
    elasticity: f64,
    /// How far it glides over what it grows from.
    glide: f64,
    is_secondary: bool,
    /// Whether its bones run through its joints as one smooth curve.
    is_curved: bool,
    /// Which way the front of its sections faces.
    front: Vec3,
    /// The shape of its flesh, if it has one.
    contour: Option<Arc<Contour>>,
    form: Form,
    segments: Vec<f32>,
}

#[derive(Clone, Copy)]
struct Point {
    position: Vec3,
    /// How far along the limb it is, from 0 to 1, with the same way between all points
    /// that the artist placed.
    along: f32,
    radius: f64,
    aspect: f64,
    pinch: f64,
    flatten: f64,
    tone: f64,
    crease: f64,
    wring: f64,
    core: Option<f64>,
    core_aspect: f64,
    loose: f64,
    fat: f64,
    /// Goes for the whole bone that ends here.
    solid: f64,
    turning: Turning,
    /// How the bone that leads here leaves the straight line at its start and at its end.
    bow: [Vec2; 2],
}

impl Creature<'_> {
    /// Works out the creature with its sliders where they are now.
    pub fn build(&self) -> Body {
        self.build_without(&[])
    }

    /// The parts that go away with a hidden edit layer. What sits on them is not among them.
    pub(crate) fn hidden_parts(&self) -> Vec<&str> {
        let hidden = self.reshapers.iter();
        let hidden = hidden.filter(|layer| layer.is_layer && layer.state.is_hidden);
        let hidden: Vec<&str> = hidden.map(|layer| layer.name).collect();
        if hidden.is_empty() {
            return Vec::new();
        }
        let is_hidden =
            |part: &&Part<'_>| layer_of(part).is_some_and(|layer| hidden.contains(&&*layer));
        let parts = self.parts.iter().filter(is_hidden);
        parts.map(|part| part.name).collect()
    }

    /// Whether any part was made on this edit layer.
    pub(crate) fn has_part_on(&self, layer: &str) -> bool {
        let mut layers = self.parts.iter().filter_map(layer_of);
        layers.any(|on| *on == *layer)
    }

    /// What there is to see of the creature if not all of it shows: its armature without the
    /// parts on hidden edit layers and all that sits on those.
    pub(crate) fn build_shown(&self) -> Option<Armature> {
        let hidden = self.hidden_parts();
        if hidden.is_empty() {
            return None;
        }
        let body = self.build_without(&hidden);
        let mut armature = body.armature?;
        for limb in &hidden {
            let start = body.points.iter().find(|point| point.spline == **limb);
            // One that sat on another is gone by now.
            if let Some(joint) = start.and_then(|start| armature.find(&start.joint)) {
                armature.remove(joint);
            }
        }
        Some(armature)
    }

    /// The body without these parts. Limbs stay, because others may hang on them.
    fn build_without(&self, gone: &[&str]) -> Body {
        let mut notices = self.notices.clone();
        let sliders = self.slider_values(&mut notices);
        let mut splines = Vec::new();
        for part in &self.parts {
            if gone.contains(&part.name) && !is_limb(part.kind) {
                continue;
            }
            let is_known = is_limb(part.kind)
                || has_outline(part)
                || is_strung(part)
                || is_web(part)
                || is_head(part.kind)
                || is_eye(part.kind)
                || is_hide(part.kind)
                || is_motion(part.kind)
                || is_face(part.kind)
                || is_sac(part.kind)
                || is_pairing(part.kind)
                || is_fat(part.kind, part.name);
            if is_known {
                splines.push((part, properties(part, &sliders, &mut notices)));
            } else {
                let message = format!(
                    "`{}` is a {}, which cannot be drawn yet",
                    part.name, part.kind
                );
                notices.push(part.source.notice(message));
            }
        }
        let changes = self.changes(&sliders, &mut notices);
        self.reshape(&mut splines, &changes, &mut notices);
        for &(source, reaction) in &self.reactions {
            if let Err(notice) = self.react(source, reaction, &sliders, &mut splines) {
                notices.push(notice);
            }
        }
        let (limbs, plates): (Vec<_>, Vec<_>) =
            splines.iter().partition(|(part, _)| is_limb(part.kind));
        let (ties, plates): (Vec<_>, Vec<_>) = plates
            .into_iter()
            .partition(|(part, _)| is_motion(part.kind));
        let (fuses, plates): (Vec<_>, Vec<_>) = plates
            .into_iter()
            .partition(|(part, _)| is_pairing(part.kind));
        let (layers, plates): (Vec<_>, Vec<_>) = plates
            .into_iter()
            .partition(|(part, _)| is_fat(part.kind, part.name));
        let limbs = limbs.into_iter().filter_map(|(part, properties)| {
            Spline::new(part, properties)
                .map_err(|notice| notices.push(notice))
                .ok()
        });
        let limbs = limbs.collect();
        let mut points = Vec::new();
        let grown = grow(limbs, &mut points, &mut notices);
        let armature = grown.map(|(mut armature, lengths)| {
            for (part, properties) in layers {
                for (property, range, set) in FLESH {
                    match properties.get(property).map(Value::number) {
                        Some(Some(value)) => set(&mut armature, value as f32),
                        Some(None) => {
                            let message = format!("`fat` needs a number for `{property}`, {range}");
                            notices.push(part.source.notice(message));
                        }
                        None => {}
                    }
                }
            }
            for (part, properties) in fuses {
                match paired(part, properties, &armature) {
                    Ok(limbs) => {
                        for (i, a) in limbs.iter().enumerate() {
                            for b in &limbs[i + 1..] {
                                if part.kind == "fuse" {
                                    armature.set_fused(a, b, true);
                                } else if armature.can_bond(a, b) {
                                    armature.set_bonded(a, b, true);
                                } else {
                                    let message = format!(
                                        "the ends of `{a}` and `{b}` cannot be tied together, \
                                         because one limb hangs on the other"
                                    );
                                    notices.push(part.source.notice(message));
                                }
                            }
                        }
                    }
                    Err(notice) => notices.push(notice),
                }
            }
            let (sacs, plates): (Vec<_>, Vec<_>) =
                plates.into_iter().partition(|(part, _)| is_sac(part.kind));
            for (part, properties) in sacs {
                match sac(part, properties, &armature, &lengths) {
                    Ok(sac) => armature.add_sac(sac),
                    Err(notice) => notices.push(notice),
                }
            }
            let (faces, plates): (Vec<_>, Vec<_>) =
                plates.into_iter().partition(|(part, _)| is_face(part.kind));
            for (part, properties) in faces {
                let added = if part.kind == "tug" {
                    tug(part, properties, &armature, &lengths).map(|tug| armature.add_tug(tug))
                } else {
                    expression(part, properties, &armature, &lengths)
                        .map(|expression| armature.set_expression(expression))
                };
                if let Err(notice) = added {
                    notices.push(notice);
                }
            }
            let (straps, plates): (Vec<_>, Vec<_>) =
                plates.into_iter().partition(|(part, _)| is_strung(part));
            for (part, properties) in straps {
                match strap(part, properties, &armature, &lengths) {
                    Ok(strap) => armature.add_strap(strap),
                    Err(notice) => notices.push(notice),
                }
            }
            let (heads, plates): (Vec<_>, Vec<_>) =
                plates.into_iter().partition(|(part, _)| is_head(part.kind));
            for (part, properties) in heads {
                match head(part, properties, &armature, &lengths) {
                    Ok(head) => armature.add_head(head),
                    Err(notice) => notices.push(notice),
                }
            }
            let (eyes, plates): (Vec<_>, Vec<_>) =
                plates.into_iter().partition(|(part, _)| is_eye(part.kind));
            for (part, properties) in eyes {
                match eye(part, properties, &armature, &lengths) {
                    Ok(eye) => armature.add_eye(eye),
                    Err(notice) => notices.push(notice),
                }
            }
            let (hides, plates): (Vec<_>, Vec<_>) =
                plates.into_iter().partition(|(part, _)| is_hide(part.kind));
            for (part, properties) in hides {
                match hide(part, properties) {
                    Ok(hide) => armature.add_hide(hide),
                    Err(notice) => notices.push(notice),
                }
            }
            let (webs, plates): (Vec<_>, Vec<_>) =
                plates.into_iter().partition(|(part, _)| is_web(part));
            for (part, properties) in webs {
                match web(part, properties, &armature, &lengths) {
                    Ok(web) => armature.add_web(web),
                    Err(notice) => notices.push(notice),
                }
            }
            for (part, properties) in plates {
                match plate(part, properties, &armature, &lengths) {
                    Ok(plate) => armature.add_plate(plate),
                    Err(notice) => notices.push(notice),
                }
            }
            // After the plates, which can pull each other, and what they listen to.
            let (beats, ties): (Vec<_>, Vec<_>) =
                ties.into_iter().partition(|(part, _)| part.kind == "beat");
            for (part, properties) in beats {
                match beat(part, properties) {
                    Ok(beat) => armature.add_beat(beat),
                    Err(notice) => notices.push(notice),
                }
            }
            for (part, properties) in ties {
                if let Err(notice) = tie(part, properties, &mut armature, &lengths) {
                    notices.push(notice);
                }
            }
            for (part, properties) in &splines {
                match properties.get("export") {
                    None => {}
                    Some(Value::Path(layer)) => {
                        let of_limb = points.iter().filter(|point| point.spline == part.name);
                        for joint in of_limb.map(|point| &*point.joint).chain([part.name]) {
                            armature.set_export_layer(joint, Some(layer));
                        }
                    }
                    Some(_) => {
                        let message = format!("`{}` needs a name for `export`", part.name);
                        notices.push(part.source.notice(message));
                    }
                }
            }
            // The first slider that fattens a creature has no `layer` to change yet.
            let is_fat_part = |part: &Part<'_>| is_fat(part.kind, part.name);
            for (property, _, set) in FLESH {
                let change = changes.get(&("fat".to_owned(), property.to_owned()));
                if let Some(change) = change.filter(|_| !self.parts.iter().any(is_fat_part))
                    && let Some(value) = change.apply("layer", property, None, 0)
                {
                    set(&mut armature, value.number().unwrap_or(0.0) as f32);
                }
            }
            armature
        });
        Body {
            armature,
            points,
            notices,
        }
    }

    /// Applies one line of `react` to a property such as `spine.radius[1]`.
    fn react<'a>(
        &self,
        source: Source<'_>,
        reaction: Assignment<'_>,
        sliders: &Sliders<'_>,
        splines: &mut [(&Part<'a>, Properties<'a>)],
    ) -> Result<(), Notice> {
        let (Some(target), Some(op), Some(value)) =
            (reaction.target(), reaction.op(), reaction.value())
        else {
            return Ok(());
        };
        let (path, index) = match target.expr() {
            Some(Expr::Index { base, index }) => (base, Some(index)),
            _ => (target, None),
        };
        let not_yet = || Err(source.notice(format!("`{}` cannot react yet", target.text())));
        let Some(Expr::Field {
            base,
            name: property,
        }) = path.expr()
        else {
            return not_yet();
        };
        let Some(Expr::Name(part)) = base.expr() else {
            return not_yet();
        };
        let Some((_, properties)) = splines.iter_mut().find(|(p, _)| p.name == part) else {
            // A part that cannot be drawn already has a notice of its own.
            return match self.parts.iter().any(|p| p.name == part) {
                true => Ok(()),
                false => Err(source.notice(format!("there is no part called `{part}`"))),
            };
        };
        let Some(mut slot) = properties.get_mut(property) else {
            return Err(source.notice(format!("`{part}` has no `{property}`")));
        };
        if let Some(index) = index {
            let at = evaluate(source.with(index), sliders)?.number();
            let item = match (slot, at) {
                (Value::List(items), Some(at)) if at >= 0.0 && at.fract() == 0.0 => {
                    items.get_mut(at as usize)
                }
                _ => None,
            };
            let missing = || source.notice(format!("there is no `{}`", target.text()));
            slot = item.ok_or_else(missing)?;
        }
        let value = evaluate(source.with(value), sliders)?;
        *slot = assign(op, slot, value).map_err(|message| source.notice(message))?;
        Ok(())
    }
}

/// Works out the thin skin between two limbs.
fn web(
    part: &Part<'_>,
    properties: &Properties<'_>,
    armature: &Armature,
    lengths: &Lengths<'_>,
) -> Result<Web, Notice> {
    let name = part.name;
    let fail = |problem: &str| {
        let message = format!("`{name}` {problem}, so it is not drawn");
        part.source.notice(message)
    };
    let number = |property: &str, default: f32| match properties.get(property) {
        None => Ok(default),
        Some(value) => match value.number() {
            Some(number) => Ok(number as f32),
            None => Err(fail(&format!("needs a number for `{property}`"))),
        },
    };
    let offsets = |property: &str, count: usize| match properties.get(property) {
        None => Ok(None),
        Some(value) => {
            let places = match value {
                Value::List(places) if places.len() == count => {
                    places.iter().map(position).collect::<Option<Vec<_>>>()
                }
                _ => None,
            };
            let need = format!("needs {count} offsets like `[(0, 0, 0.05)]` for `{property}`");
            places.map(Some).ok_or_else(|| fail(&need))
        }
    };
    let side = |property: &str| {
        let places = match properties.get(property) {
            Some(Value::List(places)) if (2..=Web::PLACES).contains(&places.len()) => places,
            _ => {
                let need = format!("needs two places for `{property}`, where it starts and ends");
                return Err(fail(&need));
            }
        };
        let offsets = offsets(&format!("{property}_offsets"), places.len())?;
        let spot = |(i, place): (usize, &Value)| {
            let Value::Path(place) = place else {
                return Err(fail(&format!("needs names of parts for `{property}`")));
            };
            let (home, along) = spot(place, armature, lengths)
                .ok_or_else(|| fail(&format!("cannot find `{place}`")))?;
            Ok(Root {
                offset: offsets.as_ref().map_or(Vec3::ZERO, |offsets| offsets[i]),
                ..Root::on(home, along)
            })
        };
        places
            .iter()
            .enumerate()
            .map(spot)
            .collect::<Result<Vec<_>, _>>()
    };
    let from = side("from")?;
    let to = match offsets("edge", from.len())? {
        // It is not held by anything there.
        Some(edge) => {
            let spots = from.iter().cloned().zip(edge);
            spots
                .map(|(spot, offset)| Root { offset, ..spot })
                .collect()
        }
        None => side("to")?,
    };
    let [thin, thick] = Web::THICKNESS;
    Ok(Web {
        name: name.into(),
        sides: [from, to],
        thickness: number("thickness", 0.003)?.clamp(thin, thick),
        hollow: number("hollow", 0.0)?.clamp(0.0, 1.0),
    })
}

/// How far along its bone the thickest place of a muscle is. `None` if the joint is not one.
fn split(belly: &str, armature: &Armature) -> Option<f32> {
    let joint = armature
        .find(belly)
        .filter(|joint| armature.is_belly(*joint))?;
    let start = armature.parent_of(joint)?;
    let (limb, at) = place(belly)?;
    let end = armature.find(&format!("{limb}.{}", at.ceil()))?;
    let [start, joint, end] = [start, joint, end].map(|j| armature.joint_at_rest(j).position);
    let whole = start.distance(end);
    Some(if whole > 0.0 {
        // The bone may be curved, and that goes by how far along the straight line it is.
        ((joint - start).dot(end - start) / (whole * whole)).clamp(0.0, 1.0)
    } else {
        0.5
    })
}

/// The bone that a place such as `arm.points[0.3]` is on, and how far along it that is.
fn spot(place: &str, armature: &Armature, lengths: &Lengths<'_>) -> Option<(String, f32)> {
    let is_there = |joint: &str| armature.find(joint).is_some();
    let seat = Seat::find(place, lengths)?.beside_muscle(|belly| split(belly, armature));
    let bone = seat.next.unwrap_or((seat.joint, 1.0));
    Some(bone).filter(|(home, _)| is_there(home))
}

/// Finds the bone that a property refers to a place on, and how far along it that is.
fn seat(
    properties: &Properties<'_>,
    property: &str,
    armature: &Armature,
    lengths: &Lengths<'_>,
) -> Result<(String, f32), String> {
    let Some(Value::Path(place)) = properties.get(property) else {
        return Err(format!("needs the name of a part for `{property}`"));
    };
    let found = spot(place, armature, lengths);
    let what = if property == "parent" {
        "parent"
    } else {
        "end"
    };
    found.ok_or_else(|| format!("cannot find its {what} `{place}`"))
}

/// Works out a muscle that is strung between two bones.
fn strap(
    part: &Part<'_>,
    properties: &Properties<'_>,
    armature: &Armature,
    lengths: &Lengths<'_>,
) -> Result<Strap, Notice> {
    let name = part.name;
    let fail = |problem: &str| {
        let message = format!("`{name}` {problem}, so it is not drawn");
        part.source.notice(message)
    };
    let number = |property: &str, default: f32| match properties.get(property) {
        None => Ok(default),
        Some(value) => match value.number() {
            Some(number) => Ok(number as f32),
            None => Err(fail(&format!("needs a number for `{property}`"))),
        },
    };
    let end = |property: &str| {
        let (home, along) = seat(properties, property, armature, lengths).map_err(|e| fail(&e))?;
        let offset = format!("{property}_offset");
        let offset = properties.get(&*offset).and_then(position);
        let offset = offset.ok_or_else(|| {
            let need = format!("needs an offset like `(0, 0, 0.05)` for `{property}_offset`");
            fail(&need)
        })?;
        Ok(Root {
            home: home.into(),
            along,
            offset,
        })
    };
    let [thinnest, thickest] = Strap::THICKNESS;
    let [least, most] = Strap::WIDTHS;
    let wide = match properties.get("wide") {
        None => Some([1.0; 2]),
        Some(Value::List(ends)) => match &ends[..] {
            [start, end] => start.number().zip(end.number()).map(|(a, b)| [a, b]),
            _ => None,
        },
        _ => None,
    };
    let wide = wide.ok_or_else(|| fail("needs two widths written like `wide = [3, 1]`"))?;
    let wide = wide.map(|wide| wide as f32);
    let bends = match properties.get("bends") {
        None => Some(Vec::new()),
        Some(Value::List(bends)) => bends.iter().map(bend).collect::<Option<Vec<_>>>(),
        _ => None,
    };
    let mut bends =
        bends.ok_or_else(|| fail("needs bends written like `[(0.3, 0.1), (0.7, -0.05)]`"))?;
    let shape = match properties.get("shape") {
        None => Some(Vec::new()),
        Some(Value::List(bulges)) => bulges
            .iter()
            .map(|value| bulge(value, &mut bends))
            .collect::<Option<Vec<_>>>(),
        _ => None,
    };
    let mut bulges =
        shape.ok_or_else(|| fail("needs a shape written like `[(0.3, 0.05), (0.7, 0.02)]`"))?;
    // The ends have a thickness of their own.
    bulges.retain(|bulge| bulge.at > 0.0 && bulge.at < 1.0);
    bulges.sort_by(|a, b| a.at.total_cmp(&b.at));
    bulges.dedup_by(|a, b| a.at == b.at);
    bends.retain(|bend| bend.at > 0.0 && bend.at < 1.0);
    bends.sort_by(|a, b| a.at.total_cmp(&b.at));
    bends.dedup_by(|a, b| a.at == b.at);
    for bulge in &mut bulges {
        bulge.radius = bulge.radius.clamp(thinnest, thickest);
    }
    Ok(Strap {
        name: name.into(),
        ends: [end("from")?, end("to")?],
        thickness: number("thickness", 0.01)?.clamp(thinnest, thickest),
        bulges,
        bends,
        flat: number("flat", 0.0)?.clamp(0.0, 1.0),
        tone: number("tone", 0.5)?.clamp(0.0, 1.0),
        soft: number("soft", 0.0)?.clamp(0.0, 1.0),
        taut: number("taut", 0.0)?.clamp(0.0, 1.0),
        deep: number("deep", 0.0)?.clamp(0.0, 1.0),
        free: number("free", 0.0)?.clamp(0.0, 1.0),
        wide: wide.map(|wide| wide.clamp(least, most)),
        blocks: (number("blocks", 1.0)?.round() as usize).clamp(1, Strap::BLOCKS),
        layer: (number("layer", 1.0)?.round() as usize).clamp(1, Strap::LAYERS),
        group: match properties.get("group") {
            Some(Value::Path(name)) => Some(name.as_str().into()),
            None => None,
            _ => return Err(fail("needs a name for `group`")),
        },
    })
}

/// Where a muscle runs how far to the side.
fn bend(value: &Value) -> Option<Bend> {
    let Value::List(pair) = value else {
        return None;
    };
    let [at, aside] = &pair[..] else {
        return None;
    };
    Some(Bend {
        at: at.number()? as f32,
        aside: aside.number()? as f32,
    })
}

/// Where a muscle is how thick. Older files say here too how far to the side it runs.
fn bulge(value: &Value, bends: &mut Vec<Bend>) -> Option<Bulge> {
    let Value::List(pair) = value else {
        return None;
    };
    let (at, radius) = match &pair[..] {
        [at, radius] => (at, radius),
        [at, radius, aside] => {
            bends.push(Bend {
                at: at.number()? as f32,
                aside: aside.number()? as f32,
            });
            (at, radius)
        }
        _ => return None,
    };
    Some(Bulge {
        at: at.number()? as f32,
        radius: radius.number()? as f32,
    })
}

/// The head that a part describes.
fn head(
    part: &Part<'_>,
    properties: &Properties<'_>,
    armature: &Armature,
    lengths: &Lengths<'_>,
) -> Result<Head, Notice> {
    let name = part.name;
    let fail = |problem: &str| {
        let message = format!("`{name}` {problem}, so it is not drawn");
        part.source.notice(message)
    };
    let (home, _) = seat(properties, "parent", armature, lengths).map_err(|e| fail(&e))?;
    let pair = |property: &str, usual: [f32; 2]| match properties.get(property) {
        None => Ok(usual),
        Some(value) => match numbers(value).as_deref() {
            Some(&[a, b]) => Ok([a, b]),
            _ => Err(fail(&format!("needs two numbers for `{property}`"))),
        },
    };
    let map = match properties.get("skin") {
        Some(skin) => {
            let ends = pair("ends", [0.15, 0.12])?;
            let map = rows(skin).and_then(|(numbers, spokes)| HeadMap::new(numbers, spokes, ends));
            map.ok_or_else(|| fail("needs a `skin` of even rows of numbers above 0"))?
        }
        // From before every head had a skin of its own.
        None => {
            let piece = match properties.get("shape") {
                None => OLD_SHAPE,
                Some(Value::Path(shape)) => shape,
                Some(_) => return Err(fail("needs the name of a piece for its `shape`")),
            };
            let map = pieces::skin(piece);
            let map = map.ok_or_else(|| {
                let message = format!(
                    "`{name}` is not shown, because the ready-made piece `{piece}` is missing. It \
                     is still in the creature's file and comes back with `{piece}.flesh`"
                );
                part.source.notice(message)
            })?;
            match properties.get("pulls") {
                None => map,
                Some(pulls) => {
                    let pulls = numbers(pulls).filter(|pulls| !pulls.is_empty());
                    let map = pulls.and_then(|pulls| map.with_old_pulls(&pulls));
                    map.ok_or_else(|| fail("needs 60 numbers for its `pulls`"))?
                }
            }
        }
    };
    let overhang = pair("overhang", Head::OVERHANG)?;
    let up = match properties.get("up") {
        None => Some(Vec3::Y),
        Some(value) => position(value),
    };
    let up = up.ok_or_else(|| fail("needs its `up` written like `(0, 1, 0)`"))?;
    let softness = match properties.get("softness").map(Value::number) {
        None => Head::SOFTNESS,
        Some(Some(softness)) => (softness as f32).clamp(0.01, 0.5),
        Some(None) => return Err(fail("needs a number for `softness`")),
    };
    let shut = Mouth::default();
    let mut mouth = None;
    for (property, set) in [
        ("mouth_line", (|m, x| m.line = x) as fn(&mut Mouth, f32)),
        ("mouth_corner", |m, x| m.corner = x),
        ("mouth_stop", |m, x| m.stop = x),
        ("mouth_open", |m, x| m.open = x),
        ("mouth_smile", |m, x| m.smile = x),
        ("mouth_overbite", |m, x| m.overbite = x),
        ("teeth_cross", |m, x| m.cross = x),
        ("teeth_sockets", |m, x| m.sockets = x),
        ("teeth_thickness", |m, x| m.thick = x),
        ("teeth_blunt", |m, x| m.blunt = x),
        ("teeth_flat", |m, x| m.flat = x),
        ("teeth_lean", |m, x| m.lean = x),
        ("teeth_uneven", |m, x| m.uneven = x),
        ("teeth_count", |m, x| m.teeth = x.round() as usize),
        ("teeth_shaped", |m, x| m.shaped = x.round() as usize),
        ("teeth_length", |m, x| m.long = x),
        ("teeth_fangs", |m, x| m.fangs = x),
        ("mouth_tongue", |m, x| m.tongue = x),
        ("mouth_ridges", |m, x| m.ridges = x),
        ("mouth_gullet", |m, x| m.gullet = x),
        ("mouth_folds", |m, x| m.folds = x),
        ("mouth_gums", |m, x| m.gums = x),
        ("mouth_cheeks", |m, x| m.cheeks = x),
        ("mouth_throat", |m, x| m.throat = x),
        ("mouth_round", |m, x| m.round_corners = x),
        ("mouth_full", |m, x| m.full = x),
    ] {
        let Some(value) = properties.get(property) else {
            continue;
        };
        let number = value.number();
        let number = number.ok_or_else(|| fail(&format!("needs a number for `{property}`")))?;
        set(mouth.get_or_insert(shut), number as f32);
    }
    for (property, set) in [
        (
            "mouth_color",
            (|m, color| m.color = color) as fn(&mut Mouth, Vec3),
        ),
        ("teeth_color", |m, color| m.ivory = color),
    ] {
        match properties.get(property) {
            None => {}
            Some(Value::Color(color)) => set(mouth.get_or_insert(shut), light(shown(*color))),
            Some(_) => {
                let what = format!("needs a color like `#5c1a22` for `{property}`");
                return Err(fail(&what));
            }
        }
    }
    for (property, set) in [
        (
            "mouth_hinge",
            (|m, x| {
                if let [along, up] = x {
                    m.hinge = Vec2::new(*along, *up);
                }
            }) as fn(&mut Mouth, &[f32]),
        ),
        ("mouth_lips", |m, x| {
            m.bends = x.len().min(Mouth::MOST_BENDS);
            // Fewer than a curve needs is straight.
            if m.bends < 4 {
                m.bends = 0;
            }
            m.lips[..m.bends].copy_from_slice(&x[..m.bends]);
        }),
        ("teeth_upper", |m, x| longer(&mut m.longer[0], x)),
        ("teeth_lower", |m, x| longer(&mut m.longer[1], x)),
    ] {
        let Some(value) = properties.get(property) else {
            continue;
        };
        let numbers = numbers(value).filter(|numbers| !numbers.is_empty());
        let numbers = numbers.ok_or_else(|| fail(&format!("needs numbers for `{property}`")))?;
        set(mouth.get_or_insert(shut), &numbers);
    }
    Ok(Head {
        name: name.into(),
        home: home.into(),
        map,
        overhang,
        up,
        softness,
        mouth: mouth.map(Mouth::limited),
    })
}

/// How much longer each tooth of a jaw is. The last number goes for the rest of them.
fn longer(teeth: &mut [f32; Mouth::MOST_TEETH], by: &[f32]) {
    let last = by.last().copied().unwrap_or(1.0);
    *teeth = std::array::from_fn(|i| by.get(i).copied().unwrap_or(last));
}

/// The eye that a part describes.
fn eye(
    part: &Part<'_>,
    properties: &Properties<'_>,
    armature: &Armature,
    lengths: &Lengths<'_>,
) -> Result<Eye, Notice> {
    let name = part.name;
    let fail = |problem: &str| {
        let message = format!("`{name}` {problem}, so it is not drawn");
        part.source.notice(message)
    };
    let number = |property: &str, default: f32, [low, high]: [f32; 2]| {
        let number = properties.get(property).map(Value::number);
        match number {
            None => Ok(default),
            Some(Some(number)) => Ok((number as f32).clamp(low, high)),
            Some(None) => Err(fail(&format!("needs a number for `{property}`"))),
        }
    };
    let (home, along) = seat(properties, "parent", armature, lengths).map_err(|e| fail(&e))?;
    let toward = properties.get("toward").and_then(position);
    let toward = toward.filter(|toward| toward.length() > 1e-3);
    let toward = toward.ok_or_else(|| fail("needs a `toward` written like `(1, 0, 0)`"))?;
    let pupil = match properties.get("pupil") {
        None => Some(Pupil::Round),
        Some(Value::Path(pupil)) => match pupil.to_string().as_str() {
            "round" => Some(Pupil::Round),
            "slit" => Some(Pupil::Slit),
            "bar" => Some(Pupil::Bar),
            _ => None,
        },
        Some(_) => None,
    };
    let color = |property: &str, default: Vec3| match properties.get(property) {
        None => Ok(default),
        Some(Value::Color(color)) => Ok(light(shown(*color))),
        Some(_) => Err(fail(&format!(
            "needs a color like `#c08030` for `{property}`"
        ))),
    };
    let has_ball = match properties.get("ball") {
        None => true,
        Some(Value::Bool(has_ball)) => *has_ball,
        Some(_) => return Err(fail("needs `true` or `false` for `ball`")),
    };
    let is_socket = match properties.get("socket") {
        None => false,
        Some(Value::Bool(is_socket)) => *is_socket,
        Some(_) => return Err(fail("needs `true` or `false` for `socket`")),
    };
    let lift = match properties.get("lift") {
        None => Some(Arc::default()),
        Some(Value::List(lift)) => {
            let lift = lift
                .iter()
                .map(|lift| lift.number().map(|lift| lift as f32));
            lift.collect()
        }
        Some(_) => None,
    };
    let lift = lift.ok_or_else(|| fail("needs a `lift` written like `[0, 0.1, 0.2, 0.1]`"))?;
    let rim = match properties.get("rim") {
        None => Some(Eye::almond()),
        Some(Value::List(points)) => points.iter().map(position).collect(),
        Some(_) => None,
    };
    let rim = rim.ok_or_else(|| {
        fail("needs a `rim` written like `[(0.9, 0, 1), (0, 0.8, 0), (-0.9, 0, 1), (0, -0.6, 0)]`")
    })?;
    let quarter = std::f32::consts::FRAC_PI_2;
    Ok(Eye {
        name: name.into(),
        home: home.into(),
        along,
        toward,
        rim,
        lift,
        has_ball,
        is_socket,
        sunk: number(
            "sunk",
            if has_ball || is_socket {
                Eye::SUNK
            } else {
                Eye::HOLE
            },
            [-0.5, 1.2],
        )?,
        depth: number("depth", 1.0, [0.1, 2.0])?,
        lids: number("lids", 2.0, [0.0, Eye::MOST_LIDS as f32])?.round() as usize,
        lids_from: number("lids_from", quarter, [-10.0, 10.0])?,
        meet: number("meet", 0.0, [-0.8, 0.8])?,
        look: Vec2::new(
            number("look_front", 0.0, [-quarter, quarter])?,
            number("look_up", 0.0, [-quarter, quarter])?,
        ),
        bulge: number("bulge", 0.0, [0.0, 1.0])?,
        iris: color("iris", Eye::IRIS)?,
        white: color("white", Eye::WHITE)?,
        size: number("size", 0.02, [0.001, 1.0])?,
        open: number("open", 0.75, [0.0, 1.0])?,
        tilt: number("tilt", 0.0, [-1.0, 1.0])?,
        pupil: pupil.ok_or_else(|| fail("needs `round`, `slit` or `bar` for its `pupil`"))?,
    })
}

/// The hide that a part describes. Most of it is one number for all of the skin, or three
/// for the upper side, the flanks and the underside.
fn hide(part: &Part<'_>, properties: &Properties<'_>) -> Result<Hide, Notice> {
    let name = part.name;
    let fail = |problem: &str| {
        let message = format!("`{name}` {problem}, so it is not drawn");
        part.source.notice(message)
    };
    let zones = |property: &str| match properties.get(property) {
        Some(Value::List(three)) => three.clone(),
        Some(one) => vec![one.clone(); 3],
        None => Vec::new(),
    };
    let numbers = |property: &str| {
        let numbers = zones(property).iter().map(Value::number).collect();
        let numbers: Option<Vec<f64>> = numbers;
        let numbers = numbers.filter(|numbers| matches!(numbers.len(), 0 | 3));
        numbers.ok_or_else(|| fail(&format!("needs one or three numbers for `{property}`")))
    };
    let mut hide = Hide {
        name: name.into(),
        ..Hide::default()
    };
    for (property, [low, high], field) in GRAIN {
        for (zone, number) in hide.zones.iter_mut().zip(numbers(property)?) {
            *field(zone) = (number as f32).clamp(low, high);
        }
    }
    for (property, field) in GRAIN_COLORS {
        let colors = zones(property);
        let colors = colors.iter().map(|color| match color {
            Value::Color(color) => Some(light(shown(*color))),
            _ => None,
        });
        let colors: Option<Vec<Vec3>> = colors.collect();
        let colors = colors.filter(|colors| matches!(colors.len(), 0 | 3));
        let problem = || fail(&format!("needs one or three colors for `{property}`"));
        for (zone, color) in hide.zones.iter_mut().zip(colors.ok_or_else(problem)?) {
            *field(zone) = color;
        }
    }
    let number = |property: &str, default: f32| match properties.get(property) {
        None => Ok(default),
        Some(value) => match value.number() {
            Some(number) => Ok(number as f32),
            None => Err(fail(&format!("needs a number for `{property}`"))),
        },
    };
    hide.mark_size = number("mark_size", hide.mark_size)?.max(1e-3);
    hide.bands = number("bands", hide.bands)?.clamp(0.0, 1.0);
    match properties.get("edges") {
        None => {}
        Some(Value::List(edges)) if edges.len() == 2 => {
            for (edge, value) in hide.edges.iter_mut().zip(edges) {
                let value = value.number();
                *edge = value.ok_or_else(|| fail("needs two numbers for `edges`"))? as f32;
            }
        }
        Some(_) => return Err(fail("needs two numbers for `edges`")),
    }
    let names = |property: &str, what: &str| {
        let problem = || fail(&format!("needs a list of {what} for `{property}`"));
        let names = match properties.get(property) {
            None => return Ok(Vec::new()),
            Some(Value::List(names)) => names,
            Some(_) => return Err(problem()),
        };
        let names = names.iter().map(|name| match name {
            Value::Path(name) => Ok(name.as_str().into()),
            _ => Err(problem()),
        });
        names.collect::<Result<Vec<Arc<str>>, _>>()
    };
    hide.on = names("on", "limbs")?;
    hide.painted = names("painted", "masks")?;
    Ok(hide)
}

/// The numbers of a [`Grain`], and the least and the most that they can be.
pub(crate) type GrainNumber = (&'static str, [f32; 2], fn(&mut Grain) -> &mut f32);
pub(crate) const GRAIN: [GrainNumber; 17] = [
    ("size", [0.0, 1.0], |grain| &mut grain.size),
    ("long", [0.2, 5.0], |grain| &mut grain.long),
    ("square", [0.0, 1.0], |grain| &mut grain.square),
    ("uneven", [0.0, 1.0], |grain| &mut grain.uneven),
    ("stagger", [0.0, 0.5], |grain| &mut grain.stagger),
    ("rails", [0.0, 1.0], |grain| &mut grain.rails),
    ("gap", [0.0, 1.0], |grain| &mut grain.gap),
    ("relief", [0.0, 1.0], |grain| &mut grain.relief),
    ("rough", [0.0, 1.0], |grain| &mut grain.rough),
    ("dome", [0.0, 1.0], |grain| &mut grain.dome),
    ("ridge", [0.0, 8.0], |grain| &mut grain.ridge),
    ("keel", [0.0, 1.0], |grain| &mut grain.keel),
    ("lean", [0.0, 1.0], |grain| &mut grain.lean),
    ("marks", [0.0, 1.0], |grain| &mut grain.marks),
    ("speckle", [0.0, 1.0], |grain| &mut grain.speckle),
    ("missing", [0.0, 1.0], |grain| &mut grain.missing),
    ("dirt", [0.0, 1.0], |grain| &mut grain.dirt),
];
pub(crate) type GrainColor = (&'static str, fn(&mut Grain) -> &mut Vec3);
pub(crate) const GRAIN_COLORS: [GrainColor; 2] = [
    ("color", |grain| &mut grain.color),
    ("mark", |grain| &mut grain.mark),
];

/// Works out a plate or a rod, and the bone it is on.
fn plate(
    part: &Part<'_>,
    properties: &Properties<'_>,
    armature: &Armature,
    lengths: &Lengths<'_>,
) -> Result<Plate, Notice> {
    let name = part.name;
    let fail = |problem: &str| {
        let message = format!("`{name}` {problem}, so it is not drawn");
        part.source.notice(message)
    };
    let number = |property: &str, default: f32| match properties.get(property) {
        None => Ok(default),
        Some(value) => match value.number() {
            Some(number) => Ok(number as f32),
            None => Err(fail(&format!("needs a number for `{property}`"))),
        },
    };
    let is_rod = part.kind == "rod";
    let outline = match properties.get("outline") {
        Some(Value::List(points)) => points.iter().map(position).collect::<Option<Vec<_>>>(),
        _ => None,
    };
    let fewest = if is_rod { 2 } else { 3 };
    let outline = outline.filter(|points| points.len() >= fewest);
    let outline = outline
        .ok_or_else(|| fail("needs an outline written like `[(0, 0, 0), (0, 1, 0), (1, 1, 0)]`"))?;
    let (home, along) = seat(properties, "parent", armature, lengths).map_err(|e| fail(&e))?;
    let indexes = |property: &str| match properties.get(property) {
        None => Some(Vec::new()),
        Some(Value::List(corners)) => {
            let index = |corner: &Value| corner.number().map(|i| i as usize);
            corners.iter().map(index).collect::<Option<Vec<_>>>()
        }
        Some(_) => None,
    };
    let sharp = indexes("sharp");
    let sharp = sharp.ok_or_else(|| fail("needs its sharp corners written like `[0, 2]`"))?;
    let holes = indexes("holes");
    let holes = holes.ok_or_else(|| fail("needs its holes written like `[5, 9]`"))?;
    let lift = match properties.get("lift") {
        None => Some(Vec3::ZERO),
        Some(value) => position(value),
    };
    let lift = lift.ok_or_else(|| fail("needs its `lift` written like `(0, 0.2, 0)`"))?;
    let stretches = number("stretch", 0.0)? > 0.5;
    let ride = number("ride", -1.0)?;
    let color = match properties.get("color") {
        None => flesh_kernel::Stuff::Plate.shown(),
        Some(Value::Color(color)) => shown(*color),
        Some(_) => return Err(fail("needs a color like `#5c1a22` for `color`")),
    };
    let [out, deep] = Plate::SINKS;
    let [_, bare] = Plate::DEPTHS;
    let mut plate = Plate {
        name: name.into(),
        home: home.into(),
        along,
        outline,
        sharp,
        holes,
        dome: number("dome", 0.0)?.clamp(-1.0, 1.0),
        lift,
        is_rod,
        thickness: number("thickness", 0.008)?.max(MIN_RADIUS as f32),
        depth: number("depth", bare)?,
        stretches,
        raw: number("raw", 1.0)?.clamp(0.0, 1.0),
        swell: number("swell", 0.0)?.clamp(0.0, Plate::FULLEST),
        loose: number("loose", 0.0)?.clamp(0.0, 1.0),
        ride: (ride >= 0.0).then_some(ride.min(1.0)),
        sink: number("sink", 0.0)?.clamp(out, deep),
        color,
        shine: number("shine", 0.0)?.clamp(0.0, 1.0),
    };
    if !plate.has_sound_holes() {
        return Err(fail(
            "needs three corners or more for its rim and every hole",
        ));
    }
    let [deepest, highest] = plate.depths();
    plate.depth = plate.depth.clamp(deepest, highest);
    Ok(plate)
}

/// Works out what a face can do. A name that the creature does not have does nothing, so that
/// the same expressions fit any face.
fn expression(
    part: &Part<'_>,
    properties: &Properties<'_>,
    armature: &Armature,
    lengths: &Lengths<'_>,
) -> Result<Expression, Notice> {
    let pairs = |property: &str, like: &str| {
        let fail = || {
            let name = part.name;
            let message = format!("`{name}` needs `{property}` written like `{like}`");
            part.source.notice(message)
        };
        let pairs = match properties.get(property) {
            None => &[][..],
            Some(Value::List(pairs)) => pairs,
            Some(_) => return Err(fail()),
        };
        let pairs = pairs.iter().map(|pair| match pair {
            Value::List(pair) => match &pair[..] {
                [Value::Path(name), to] => Ok((name.as_str(), to)),
                _ => Err(fail()),
            },
            _ => Err(fail()),
        });
        pairs.collect::<Result<Vec<_>, _>>()
    };
    let openings = pairs("open", "[(head, 0.4), (eye.lid1, 0)]")?;
    let openings = openings.into_iter();
    let openings = openings.filter_map(|(name, to)| Some((name.into(), to.number()? as f32)));
    let bends = pairs("bend", "[(ear.points[2], (0, 20deg, 0))]")?;
    let bends = bends.into_iter().filter_map(|(name, turn)| {
        let turn = Quat::from_scaled_axis(position(turn)?);
        let joint = match armature.find(name) {
            Some(_) => name.to_owned(),
            None => spot(name, armature, lengths)?.0,
        };
        Some((joint.into(), turn))
    });
    Ok(Expression {
        name: part.name.into(),
        openings: openings.collect(),
        bends: bends.collect(),
    })
}

/// Works out what pulls at the skin.
fn tug(
    part: &Part<'_>,
    properties: &Properties<'_>,
    armature: &Armature,
    lengths: &Lengths<'_>,
) -> Result<Tug, Notice> {
    let fail = |problem: &str| {
        let message = format!("`{}` {problem}, so it does not pull", part.name);
        part.source.notice(message)
    };
    let (home, along) = seat(properties, "parent", armature, lengths).map_err(|e| fail(&e))?;
    let place = |property: &str| {
        let place = properties.get(property).and_then(position);
        place.ok_or_else(|| fail(&format!("needs `{property}` written like `(0, 0.1, 0.8)`")))
    };
    let Some(Value::Path(of)) = properties.get("of") else {
        return Err(fail("needs the name of an expression for `of`"));
    };
    let reach = properties.get("reach").and_then(Value::number);
    let reach = reach.filter(|reach| *reach > 0.0);
    Ok(Tug {
        name: part.name.into(),
        of: of.as_str().into(),
        home: home.into(),
        along,
        at: place("at")?,
        reach: reach.ok_or_else(|| fail("needs a `reach` above zero"))? as f32,
        pull: place("pull")?,
    })
}

/// Works out something soft that holds the skin out.
fn sac(
    part: &Part<'_>,
    properties: &Properties<'_>,
    armature: &Armature,
    lengths: &Lengths<'_>,
) -> Result<Sac, Notice> {
    let fail = |problem: &str| {
        let message = format!("`{}` {problem}, so it is not there", part.name);
        part.source.notice(message)
    };
    let (home, along) = seat(properties, "parent", armature, lengths).map_err(|e| fail(&e))?;
    let place = |property: &str| {
        let place = properties.get(property).and_then(position);
        place.ok_or_else(|| fail(&format!("needs `{property}` written like `(0, 0.1, 0.8)`")))
    };
    let full = match properties.get("full") {
        None => 1.0,
        Some(value) => value
            .number()
            .ok_or_else(|| fail("needs a number for `full`"))?,
    };
    let size = place("size")?;
    if size.min_element() <= 0.0 {
        return Err(fail("needs a `size` above zero"));
    }
    let [least, most] = Sac::SIZES;
    Ok(Sac {
        name: part.name.into(),
        home: home.into(),
        along,
        at: place("at")?.clamp_length_max(Sac::FAR),
        size: size.clamp(Vec3::splat(least), Vec3::splat(most)),
        full: (full as f32).clamp(0.0, Sac::FULLEST),
    })
}

/// Works out a beat.
fn beat(part: &Part<'_>, properties: &Properties<'_>) -> Result<Beat, Notice> {
    let number = |property: &str, default: f64| match properties.get(property) {
        None => Ok(default as f32),
        Some(value) => value.number().map(|n| n as f32).ok_or_else(|| {
            let message = format!(
                "`{}` needs a number for `{property}`, so it does not beat",
                part.name
            );
            part.source.notice(message)
        }),
    };
    let [fastest, slowest] = Beat::PACE;
    Ok(Beat {
        name: part.name.into(),
        every: number("every", 3.0)?.clamp(fastest, slowest),
        nerves: number("nerves", 0.0)?.clamp(0.0, 1.0),
    })
}

/// Works out which limbs a `fuse` melts together, or a `bond` ties together.
fn paired<'a>(
    part: &Part<'_>,
    properties: &'a Properties<'_>,
    armature: &Armature,
) -> Result<Vec<&'a str>, Notice> {
    let fail = |problem: String| {
        let does = if part.kind == "fuse" { "melts" } else { "ties" };
        let message = format!("`{}` {problem}, so it {does} nothing", part.name);
        part.source.notice(message)
    };
    let limbs = match properties.get("parts") {
        Some(Value::List(limbs)) => &limbs[..],
        _ => &[],
    };
    let limbs = limbs.iter().map(|limb| match limb {
        Value::Path(limb) => Some(limb.as_str()),
        _ => None,
    });
    let limbs: Option<Vec<_>> = limbs.collect();
    let Some(limbs) = limbs.filter(|limbs| limbs.len() > 1) else {
        let problem = "needs two or more limbs for `parts`, such as `[arm, leg]`";
        return Err(fail(problem.to_owned()));
    };
    match limbs.iter().find(|limb| !armature.has_limb(limb)) {
        Some(limb) => Err(fail(format!("cannot find a limb called `{limb}`"))),
        None => Ok(limbs),
    }
}

/// Works out a string and ties it to its plates.
fn tie(
    part: &Part<'_>,
    properties: &Properties<'_>,
    armature: &mut Armature,
    lengths: &Lengths<'_>,
) -> Result<(), Notice> {
    let name = part.name;
    let fail = |problem: String| {
        let message = format!("`{name}` {problem}, so it does not pull");
        part.source.notice(message)
    };
    let ends = |property: &str| {
        let parts = match properties.get(property) {
            Some(Value::List(parts)) => &parts[..],
            Some(part) => std::slice::from_ref(part),
            None => &[],
        };
        let names = parts.iter().map(|part| match part {
            Value::Path(path) => Some(path.as_str()),
            _ => None,
        });
        let names = names.collect::<Option<Vec<_>>>();
        names
            .filter(|names| !names.is_empty())
            .ok_or_else(|| fail(format!("needs the name of a part for `{property}`")))
    };
    let (from, to) = (ends("from")?, ends("to")?);
    let [from] = from[..] else {
        return Err(fail("can only listen to one part".to_owned()));
    };
    let joint = match Seat::find(from, lengths) {
        Some(Seat { joint, next: None }) => joint,
        Some(_) => return Err(fail(format!("can listen to a point, but not to `{from}`"))),
        None => from.to_owned(),
    };
    // The rest still move if one of them is gone.
    let is_there = |to: &&&str| armature.plates().iter().any(|plate| *plate.name == ***to);
    let there: Vec<_> = to.iter().filter(is_there).map(|to| (*to).into()).collect();
    let is_beat = armature.beats().iter().any(|beat| *beat.name == *joint);
    let number = |property: &str, default: f64| match properties.get(property) {
        None => Ok(default as f32),
        Some(value) => value
            .number()
            .map(|n| n as f32)
            .ok_or_else(|| fail(format!("needs a number for `{property}`"))),
    };
    let triple = |property: &str| match properties.get(property) {
        None => Ok(None),
        Some(value) => match position(value) {
            Some(value) => Ok(Some(value)),
            None => Err(fail(format!(
                "needs a `{property}` written like `(0, 0, 0)`"
            ))),
        },
    };
    let lesson = match triple("when")? {
        None => None,
        Some(when) => Some(Lesson {
            when: if is_beat {
                when
            } else {
                when * 1f32.to_radians()
            },
            shift: Shift {
                slide: triple("slide")?.unwrap_or_default(),
                turn: triple("turn")?.unwrap_or_default() * 1f32.to_radians(),
                rise: number("rise", 0.0)?,
                swell: number("swell", 0.0)?,
            },
        }),
    };
    let tie = Tie {
        name: name.into(),
        from: joint.into(),
        to: there,
        pull: number("pull", 1.0)?.clamp(-Tie::MOST, Tie::MOST),
        lesson,
        ripple: number("ripple", 0.0)?.clamp(0.0, Tie::SLOWEST_RIPPLE),
    };
    if armature.add_tie(tie) {
        return Ok(());
    }
    Err(fail(format!(
        "cannot tie `{}` to `{from}`",
        to.join("`, `")
    )))
}

/// Works out a part's properties. One that fails is left out.
pub(crate) fn properties<'a>(
    part: &Part<'a>,
    sliders: &Sliders<'_>,
    notices: &mut Vec<Notice>,
) -> Properties<'a> {
    let mut properties = Properties::new();
    for property in &part.properties {
        for &(op, source) in &property.steps {
            let result =
                evaluate(source, sliders).and_then(|new| match properties.get(property.name) {
                    _ if op == AssignOp::Set => Ok(new),
                    Some(old) => assign(op, old, new).map_err(|message| source.notice(message)),
                    // The value to adjust failed, and that has been reported.
                    None => Ok(Value::Other),
                });
            match result {
                Ok(Value::Other) => {}
                Ok(value) => {
                    properties.insert(property.name, value);
                }
                Err(notice) => notices.push(notice),
            }
        }
    }
    properties
}

impl<'a> Spline<'a> {
    fn new(part: &Part<'a>, properties: &Properties<'_>) -> Result<Self, Notice> {
        let name = part.name;
        let fail = |problem: &str| {
            Err(part
                .source
                .notice(format!("`{name}` {problem}, so it is not drawn")))
        };

        let Some(points) = properties.get("points") else {
            return fail("has no points");
        };
        let positions = match points {
            Value::List(points) => points.iter().map(position).collect::<Option<Vec<_>>>(),
            _ => None,
        };
        let Some(positions) = positions else {
            return fail("needs points written like `[(0, 0, 0), (0, 1, 0)]`");
        };
        if positions.is_empty() {
            return fail("has no points");
        }

        // One number goes for the whole spline. A list is spread along it, so
        // adding a point does not mean adding to every list.
        let spread = |property: &str, default: f64| match properties.get(property) {
            None => Some(vec![default]),
            Some(Value::Number(n)) => Some(vec![*n]),
            Some(Value::List(items)) if !items.is_empty() => {
                items.iter().map(Value::number).collect()
            }
            _ => None,
        };
        let number = |property: &str, default: f64| match properties.get(property) {
            None => Some(default),
            Some(value) => value.number(),
        };
        if !properties.contains_key("radius") {
            return fail("has no radius");
        }
        let Some(radius) = spread("radius", 0.0) else {
            return fail("needs numbers for `radius`");
        };
        let Some(aspect) = spread("aspect", 1.0) else {
            return fail("needs numbers for `aspect`");
        };
        let Some(pinch) = spread("pinch", 0.0) else {
            return fail("needs numbers for `pinch`");
        };
        let Some(flatten) = spread("flatten", 0.0) else {
            return fail("needs numbers for `flatten`");
        };
        let Some(tone) = spread("tone", f64::from(Joint::TONE)) else {
            return fail("needs numbers for `tone`");
        };
        let Some(crease) = spread("crease", 0.0) else {
            return fail("needs numbers for `crease`");
        };
        let Some(wring) = spread("wring", 1.0) else {
            return fail("needs numbers for `wring`");
        };
        let Some(core) = spread("core", f64::from(Armature::CORE)) else {
            return fail("needs numbers for `core`");
        };
        let has_core = properties.contains_key("core");
        let Some(core_aspect) = spread("core_aspect", 1.0) else {
            return fail("needs numbers for `core_aspect`");
        };
        let segments = match properties.get("segments") {
            None => Some(Vec::new()),
            Some(Value::Number(count)) => Some(vec![
                1.0;
                (count.round().max(0.0) as usize)
                    .min(MOST_SEGMENTS)
            ]),
            Some(Value::List(items)) => {
                let lengths = items.iter().take(MOST_SEGMENTS).map(Value::number);
                let lengths = lengths.map(|long| Some(long?.max(MIN_SEGMENT) as f32));
                lengths.collect()
            }
            Some(_) => None,
        };
        let Some(segments) = segments else {
            return fail("needs a number or a list of lengths for `segments`");
        };
        let Some(loose) = spread("loose", 0.0) else {
            return fail("needs numbers for `loose`");
        };
        let Some(fat) = spread("fat", 0.0) else {
            return fail("needs numbers for `fat`");
        };
        let Some(solid) = spread("solid", 0.0) else {
            return fail("needs numbers for `solid`");
        };
        let form = match form(properties) {
            Ok(form) => form,
            Err(property) => return fail(&format!("cannot use its `{property}`")),
        };
        let Some(turns) = turns(properties.get("turns"), positions.len()) else {
            return fail("needs its `turns` written like `[free, lock, hinge(0, 0, 120deg)]`");
        };
        let Some(softness) = number("softness", 0.0) else {
            return fail("needs a number for `softness`");
        };
        let Some(glide) = number("glide", 0.0) else {
            return fail("needs a number for `glide`");
        };
        let is_secondary = match properties.get("secondary") {
            None => false,
            Some(Value::Bool(is_secondary)) => *is_secondary,
            Some(_) => return fail("needs `true` or `false` for `secondary`"),
        };
        let is_curved = match properties.get("curved") {
            None => false,
            Some(Value::Bool(is_curved)) => *is_curved,
            Some(_) => return fail("needs `true` or `false` for `curved`"),
        };
        let Some(bow) = spread("bow", 0.0) else {
            return fail("needs numbers for `bow`");
        };
        let Some(bow_side) = spread("bow_side", 0.0) else {
            return fail("needs numbers for `bow_side`");
        };
        let Some(elasticity) = number("elasticity", 0.0) else {
            return fail("needs a number for `elasticity`");
        };
        let front = match properties.get("front") {
            None => Some(Bone::default().front),
            Some(value) => position(value).filter(|front| front.length() > 1e-3),
        };
        let Some(front) = front else {
            return fail("needs its `front` written like `(0, 0, 1)`");
        };
        let contour = match properties.get("skin") {
            None => None,
            Some(skin) => {
                let contour =
                    rows(skin).and_then(|(numbers, spokes)| Contour::new(numbers, spokes));
                let Some(contour) = contour else {
                    return fail("needs a `skin` of even rows of 4 or more numbers above 0");
                };
                Some(contour)
            }
        };
        let bones = positions.len() - 1;
        let muscle = match properties.get("muscle") {
            // Curves have no single bone for a muscle to lie on.
            _ if part.kind != "bone" => Some(Vec::new()),
            None => Some(Vec::new()),
            Some(Value::Number(n)) => Some(vec![*n; bones]),
            Some(Value::List(items)) => items.iter().take(bones).map(Value::number).collect(),
            Some(_) => None,
        };
        let Some(muscle) = muscle else {
            return fail("needs numbers for `muscle`");
        };
        let bulge_at = match properties.get("bulge_at") {
            None => Some(Vec::new()),
            Some(Value::Number(n)) => Some(vec![*n; bones]),
            Some(Value::List(items)) => items.iter().take(bones).map(Value::number).collect(),
            Some(_) => None,
        };
        let Some(bulge_at) = bulge_at else {
            return fail("needs numbers for `bulge_at`");
        };
        let parent = match properties.get("parent") {
            None => None,
            Some(Value::Path(path)) => Some(path.clone()),
            Some(_) => return fail("needs the name of a part for `parent`"),
        };

        let last = (positions.len() - 1).max(1) as f64;
        let points = positions.into_iter().enumerate().map(|(i, position)| {
            let t = i as f64 / last;
            // Sliders can push a shape past what flesh can do. Stop at the edge.
            Point {
                position,
                along: t as f32,
                radius: along(&radius, t).max(MIN_RADIUS),
                aspect: along(&aspect, t).max(0.05),
                pinch: along(&pinch, t).clamp(0.0, 1.0),
                flatten: along(&flatten, t).clamp(0.0, 1.0),
                tone: along(&tone, t).clamp(0.0, 1.0),
                crease: along(&crease, t).clamp(0.0, 1.0),
                wring: along(&wring, t).clamp(0.0, 1.0),
                core: has_core.then(|| along(&core, t).clamp(MIN_CORE, 1.0)),
                core_aspect: along(&core_aspect, t).clamp(0.05, 20.0),
                loose: along(&loose, t).clamp(0.0, 1.0),
                fat: along(&fat, t).clamp(-2.0, 2.0),
                solid: along(&solid, t).clamp(0.0, 1.0),
                turning: turns[i],
                bow: match part.kind {
                    "bone" if i > 0 => bow_through(
                        [along(&bow_side, t), along(&bow, t)]
                            .map(|n| n as f32)
                            .into(),
                    ),
                    // A curve has bones enough to bend at its joints.
                    _ => [Vec2::ZERO; 2],
                },
            }
        });
        Ok(Spline {
            name,
            kind: part.kind,
            source: part.source,
            parent,
            points: points.collect(),
            muscle,
            bulge_at,
            softness: softness.max(0.0),
            elasticity: elasticity.max(0.0),
            glide: glide.max(0.0),
            is_secondary,
            is_curved,
            front: front.normalize(),
            contour,
            form,
            segments,
        })
    }

    /// The spline's own points. `offset` is where its parent is.
    fn handles(&self, offset: Vec3, parent: Option<&str>) -> impl Iterator<Item = Handle> {
        self.points
            .iter()
            .enumerate()
            .map(move |(index, point)| Handle {
                joint: format!("{}.{index}", self.name),
                position: offset + point.position,
                radius: point.radius as f32,
                aspect: point.aspect as f32,
                muscle: (self.kind == "bone" && index > 0)
                    .then(|| self.muscle_on(index - 1).unwrap_or(0.0) as f32),
                bulge_at: (index > 0)
                    .then(|| self.muscle_on(index - 1))
                    .flatten()
                    .map(|_| self.bulge_on(index - 1)),
                tone: point.tone as f32,
                crease: point.crease as f32,
                wring: point.wring as f32,
                bow: bow_middle(point.bow).to_array(),
                is_curved: self.is_curved,
                core: point.core.map(|core| core as f32),
                core_aspect: point.core_aspect as f32,
                segments: self.segments.clone(),
                loose: point.loose as f32,
                glide: self.glide as f32,
                fat: point.fat as f32,
                solid: point.solid as f32,
                form: self.form,
                is_secondary: self.is_secondary,
                turning: point.turning,
                kind: self.kind.to_owned(),
                offset,
                spline: self.name.to_owned(),
                index,
                parent: parent.map(str::to_owned),
            })
    }

    /// The size of the muscle on a bone, if it has one.
    fn muscle_on(&self, span: usize) -> Option<f64> {
        let size = self.muscle.get(span).copied()?;
        let is_solid = self.points[span + 1].solid > 0.0;
        (size > 0.0 && !is_solid).then_some(size)
    }

    /// How far along a bone its muscle is thickest.
    fn bulge_on(&self, span: usize) -> f32 {
        let [low, high] = BULGE_AT;
        let at = self.bulge_at.get(span).map_or(0.5, |at| *at as f32);
        at.clamp(low, high)
    }

    /// A muscle's middle and the end of its bone, so that the two halves of the bone run along
    /// the curve that the whole one has.
    fn divided(&self, start: &Point, belly: Point, end: Point, t: f32) -> (Point, Point) {
        let [a, b] = end.bow;
        if end.bow == [Vec2::ZERO; 2] {
            return (belly, end);
        }
        let [from, to] = [start.position, end.position];
        let long = from.distance(to);
        let axis = (to - from).normalize_or(Vec3::Y);
        let front = square_front(self.front, axis);
        let side = axis.cross(front);
        let turned = |v: Vec2| side * v.x + front * v.y;
        let s = 1.0 - t;
        let off = a * (t * s * s) - b * (t * t * s);
        let slope = a * (s * (1.0 - 3.0 * t)) - b * (t * (2.0 - 3.0 * t));
        let middle = belly.position + turned(off) * long;
        let ways = [a, slope, b].map(|v| axis + turned(v));
        let halves = [
            bow_between(from, middle, self.front, [ways[0], ways[1]]),
            bow_between(middle, to, self.front, [ways[1], ways[2]]),
        ];
        let belly = Point {
            position: middle,
            bow: halves[0],
            ..belly
        };
        let end = Point {
            bow: halves[1],
            ..end
        };
        (belly, end)
    }

    /// Joints along the curve, each with its name.
    fn joints(&self) -> Vec<(String, Point)> {
        let name = self.name;
        let steps = steps(self.kind);
        let mut joints = vec![(format!("{name}.0"), self.points[0])];
        for span in 0..self.points.len() - 1 {
            if let Some(size) = self.muscle_on(span) {
                let [a, b] = [self.points[span], self.points[span + 1]];
                let t = self.bulge_on(span);
                let there = f64::from(t);
                let middle = |of: fn(&Point) -> f64| of(&a) * (1.0 - there) + of(&b) * there;
                let belly = Point {
                    position: a.position.lerp(b.position, t),
                    along: a.along + (b.along - a.along) * t,
                    radius: (middle(|p| p.radius) * size).max(MIN_RADIUS),
                    aspect: middle(|p| p.aspect),
                    pinch: middle(|p| p.pinch),
                    flatten: middle(|p| p.flatten),
                    tone: middle(|p| p.tone),
                    crease: 0.0,
                    wring: 1.0,
                    // It goes by the bones before and after.
                    core: None,
                    core_aspect: middle(|p| p.core_aspect),
                    loose: middle(|p| p.loose),
                    fat: middle(|p| p.fat),
                    solid: 0.0,
                    turning: Turning::Free,
                    bow: [Vec2::ZERO; 2],
                };
                let (belly, end) = self.divided(&a, belly, b, t);
                joints.push((belly_name(name, span), belly));
                joints.push((format!("{name}.{}", span + 1), end));
                continue;
            }
            for step in 1..steps {
                let point = curve(&self.points, span, step as f32 / steps as f32);
                joints.push((format!("{name}.{span}.{step}"), point));
            }
            joints.push((format!("{name}.{}", span + 1), self.points[span + 1]));
        }
        joints
    }
}

/// Rows of equally many numbers, one after the other, and how many are in each.
fn rows(value: &Value) -> Option<(Vec<f32>, usize)> {
    let Value::List(rows) = value else {
        return None;
    };
    let rows: Vec<_> = rows.iter().map(numbers).collect::<Option<_>>()?;
    let count = rows.first()?.len();
    let is_even = rows.iter().all(|row| row.len() == count);
    is_even.then(|| (rows.concat(), count))
}

/// The parts of a color, each from 0 to 1.
fn shown(color: u32) -> Vec3 {
    let part = |bits: u32| (color >> bits & 0xff) as f32 / 255.0;
    Vec3::new(part(16), part(8), part(0))
}

/// The light that a color on a screen gives off.
fn light(shown: Vec3) -> Vec3 {
    shown.map(|x| match x <= 0.040_45 {
        true => x / 12.92,
        false => ((x + 0.055) / 1.055).powf(2.4),
    })
}

/// What a limb is like where it is solid, or the property that makes no sense.
fn form(properties: &Properties<'_>) -> Result<Form, &'static str> {
    let plain = Form::default();
    let number =
        |name: &'static str, default: f32, [low, high]: [f32; 2]| match properties.get(name) {
            None => Ok(default),
            Some(value) => {
                let number = value.number().ok_or(name)?;
                Ok((number as f32).clamp(low, high))
            }
        };
    let three = |name: &'static str, default: Vec3| match properties.get(name) {
        None => Ok(default),
        Some(value) => position(value).ok_or(name),
    };
    let part = [0.0, 1.0];
    Ok(Form {
        sharp: number("sharp", plain.sharp, part)?,
        full: number("full", plain.full, part)?,
        width: number("width", plain.width, Form::WIDTHS)?,
        hollow: number("hollow", plain.hollow, part)?,
        hook: three("hook", plain.hook)?,
        cover: number("cover", plain.cover, part)?,
        color: match properties.get("color") {
            None => plain.color,
            Some(Value::Color(color)) => shown(*color),
            Some(_) => return Err("color"),
        },
        tip_color: match properties.get("tip_color") {
            None => plain.tip_color,
            Some(Value::Color(color)) => shown(*color),
            Some(_) => return Err("tip_color"),
        },
        seat_color: match properties.get("seat_color") {
            None => plain.seat_color,
            Some(Value::Color(color)) => shown(*color),
            Some(_) => return Err("seat_color"),
        },
        fade: number("fade", plain.fade, part)?,
        mottle: number("mottle", plain.mottle, part)?,
        bulge: number("bulge", plain.bulge, part)?,
        seat: number("seat", plain.seat, part)?,
        ridges: number("ridges", plain.ridges, part)?,
        rings: number("rings", plain.rings, Form::RINGS)?,
        shine: number("shine", plain.shine, part)?,
    })
}

/// A list of numbers.
fn numbers(value: &Value) -> Option<Vec<f32>> {
    let Value::List(items) = value else {
        return None;
    };
    let numbers = items.iter().map(|item| Some(item.number()? as f32));
    numbers.collect()
}

pub(crate) fn position(value: &Value) -> Option<Vec3> {
    let Value::List(items) = value else {
        return None;
    };
    let [x, y, z] = &items[..] else { return None };
    Some(Vec3::new(
        x.number()? as f32,
        y.number()? as f32,
        z.number()? as f32,
    ))
}

/// How each point of a limb turns. One goes for all, and points past the end of a list are
/// free. `None` if it does not say that.
fn turns(value: Option<&Value>, count: usize) -> Option<Vec<Turning>> {
    let turning = |value: &Value| match value {
        Value::Path(name) if name == "free" => Some(Turning::Free),
        Value::Path(name) if name == "lock" => Some(Turning::Locked),
        Value::List(items) => {
            let (Value::Path(name), numbers) = items.split_first()? else {
                return None;
            };
            let angle = |value: &Value| Some(value.number()? as f32);
            // Either as far both ways, or how far each way.
            let both = |value: &Value| match value {
                Value::List(ends) => match &ends[..] {
                    [least, most] => Some([angle(least)?, angle(most)?]),
                    _ => None,
                },
                _ => Some(Turning::even(angle(value)?)),
            };
            let turning = match (&**name, numbers) {
                ("hinge", [way, open, closed, room @ ..]) => {
                    let [way, open, closed] = [angle(way)?, angle(open)?, angle(closed)?];
                    let ([give, twist], follows) = match room {
                        [] => ([[0.0; 2]; 2], true),
                        [give, twist] => ([both(give)?, both(twist)?], true),
                        [give, twist, follows] => {
                            ([both(give)?, both(twist)?], angle(follows)? > 0.5)
                        }
                        _ => return None,
                    };
                    Turning::Hinge {
                        way,
                        range: [open, closed],
                        give,
                        twist,
                        follows,
                    }
                }
                ("cone", [width, lean @ ..]) => {
                    let width = angle(width)?;
                    let all = Turning::even(PI);
                    let (way, lean, twist) = match lean {
                        [] => (0.0, 0.0, all),
                        [way, lean] => (angle(way)?, angle(lean)?, all),
                        [way, lean, twist] => (angle(way)?, angle(lean)?, both(twist)?),
                        _ => return None,
                    };
                    Turning::Cone {
                        width,
                        way,
                        lean,
                        twist,
                    }
                }
                _ => return None,
            };
            Some(turning.tidy())
        }
        _ => None,
    };
    let Some(value) = value else {
        return Some(vec![Turning::Free; count]);
    };
    if let Some(all) = turning(value) {
        return Some(vec![all; count]);
    }
    let Value::List(items) = value else {
        return None;
    };
    let mut turns: Vec<_> = items.iter().map(turning).collect::<Option<_>>()?;
    turns.resize(count, Turning::Free);
    Some(turns)
}

/// Reads evenly spaced `values` at `t` from 0 to 1, in straight lines between.
fn along(values: &[f64], t: f64) -> f64 {
    let at = t * (values.len() - 1) as f64;
    let low = at.floor() as usize;
    let high = (low + 1).min(values.len() - 1);
    values[low] + (values[high] - values[low]) * at.fract()
}

/// A point on the curve through `points`, `t` of the way along a span.
///
/// This is a centripetal Catmull-Rom curve, which passes through every point and
/// never loops back on itself when they are unevenly spaced.
fn curve(points: &[Point], span: usize, t: f32) -> Point {
    let (b, c) = (points[span], points[span + 1]);
    // Past the ends, carry on in a straight line.
    let a = match span {
        0 => b.position * 2.0 - c.position,
        _ => points[span - 1].position,
    };
    let d = match points.get(span + 2) {
        Some(d) => d.position,
        None => c.position * 2.0 - b.position,
    };
    let gap = |p: Vec3, q: Vec3| p.distance(q).sqrt().max(1e-3);
    let (ab, bc, cd) = (
        gap(a, b.position),
        gap(b.position, c.position),
        gap(c.position, d),
    );
    let step = c.position - b.position;
    let leaving = ((b.position - a) / ab - (c.position - a) / (ab + bc)) * bc + step;
    let arriving = ((d - c.position) / cd - (d - b.position) / (bc + cd)) * bc + step;
    let (t2, t3) = (t * t, t * t * t);
    let position = b.position * (2.0 * t3 - 3.0 * t2 + 1.0)
        + leaving * (t3 - 2.0 * t2 + t)
        + c.position * (3.0 * t2 - 2.0 * t3)
        + arriving * (t3 - t2);

    let value = |of: fn(&Point) -> f64| {
        let at = |i: usize| of(&points[i.min(points.len() - 1)]);
        let [a, b, c, d] = [
            at(span.saturating_sub(1)),
            at(span),
            at(span + 1),
            at(span + 2),
        ];
        let t = f64::from(t);
        let (leaving, arriving) = ((c - a) / 2.0, (d - b) / 2.0);
        let smooth = b * (2.0 * t * t * t - 3.0 * t * t + 1.0)
            + leaving * (t * t * t - 2.0 * t * t + t)
            + c * (3.0 * t * t - 2.0 * t * t * t)
            + arriving * (t * t * t - t * t);
        // Never thinner or thicker than the points on either side.
        smooth.clamp(b.min(c), b.max(c))
    };
    Point {
        position,
        along: b.along + (c.along - b.along) * t,
        radius: value(|p| p.radius),
        aspect: value(|p| p.aspect),
        pinch: value(|p| p.pinch),
        flatten: value(|p| p.flatten),
        tone: value(|p| p.tone),
        // Only at the points themselves, or a curve would be all lines.
        crease: 0.0,
        wring: value(|p| p.wring),
        core: b
            .core
            .map(|_| value(|p| p.core.unwrap_or(f64::from(Armature::CORE)))),
        core_aspect: value(|p| p.core_aspect),
        loose: value(|p| p.loose),
        fat: value(|p| p.fat),
        solid: c.solid,
        // All of the turning that there is a limit to happens at the points themselves.
        turning: match b.turning {
            Turning::Free => Turning::Free,
            _ => Turning::Locked,
        },
        bow: [Vec2::ZERO; 2],
    }
}

/// Joins the splines into one body, starting from the first with no parent.
fn grow<'a>(
    mut waiting: Vec<Spline<'a>>,
    handles: &mut Vec<Handle>,
    notices: &mut Vec<Notice>,
) -> Option<(Armature, Lengths<'a>)> {
    let root = waiting.iter().position(|s| s.parent.is_none());
    let Some(root) = root else {
        for spline in waiting {
            let message = format!(
                "`{}` has nothing to grow from, so it is not drawn",
                spline.name
            );
            notices.push(spline.source.notice(message));
        }
        return None;
    };
    let mut root = waiting.remove(root);
    let asks_to_help = std::mem::take(&mut root.is_secondary);
    let mut joints = root.joints().into_iter();
    let (name, first) = joints.next()?;
    let mut armature = Armature::new(name, joint(&first, first.position, &root));
    // Where each joint sits, so children can be placed relative to it.
    let mut placed =
        HashMap::from([(format!("{}.0", root.name), (Armature::ROOT, first.position))]);
    let mut lengths = HashMap::from([(root.name, (root.points.len(), steps(root.kind)))]);
    extend(
        &mut armature,
        &mut placed,
        &root,
        (Armature::ROOT, first),
        Vec3::ZERO,
        joints,
    );

    handles.extend(root.handles(Vec3::ZERO, None));
    if asks_to_help {
        let message = format!(
            "`{}` is what everything hangs from, so it cannot be secondary",
            root.name
        );
        notices.push(root.source.notice(message));
    }

    // A spline may come before its parent in the file, so go round until no
    // more can be placed.
    loop {
        let ready = waiting.iter().enumerate().find_map(|(i, spline)| {
            let seat = Seat::find(spline.parent.as_deref()?, &lengths)?;
            let seat = seat.beside_muscle(|belly| split(belly, &armature));
            let from = *placed.get(&seat.joint)?;
            let next = match seat.next {
                Some((next, t)) => Some((*placed.get(&next)?, t)),
                None => None,
            };
            Some((i, seat.joint, from, next))
        });
        let Some((i, from, (parent, parent_at), next)) = ready else {
            break;
        };
        let spline = waiting.remove(i);
        let mut joints = spline.joints().into_iter();
        let (name, first) = joints.next()?;
        let offset = next.map_or(parent_at, |((end, _), t)| armature.place_on(end, t));
        let at = offset + first.position;
        let section = section(&first);
        let bone = Bone {
            front: spline.front,
            sections: [section; 2],
            elasticity: spline.elasticity as f32,
            ..Bone::default()
        };
        let start = Joint {
            glide: spline.glide as f32,
            ..joint(&first, at, &spline)
        };
        let next_bone = next.map(|((next, _), t)| (next, t));
        // Only a curve in one piece with its parent takes on its parent's thickness.
        let id = if spline.kind == "bone" || next_bone.is_some() {
            armature.sprout(parent, next_bone, name.clone(), start)
        } else {
            armature.grow(parent, name.clone(), start, bone)
        };
        armature.set_solid(id, first.solid as f32, spline.form);
        placed.insert(name, (id, at));
        lengths.insert(spline.name, (spline.points.len(), steps(spline.kind)));
        let from = next_bone.is_none().then_some(&*from);
        handles.extend(spline.handles(offset, from));
        extend(
            &mut armature,
            &mut placed,
            &spline,
            (id, first),
            offset,
            joints,
        );
    }
    for spline in waiting {
        let name = spline.name;
        let problem = match &spline.parent {
            Some(parent) => format!("`{name}` cannot find its parent `{parent}`"),
            None => format!("`{name}` has no parent to join it to the body"),
        };
        notices.push(
            spline
                .source
                .notice(format!("{problem}, so it is not drawn")),
        );
    }
    Some((armature, lengths))
}

/// Grows the rest of a spline from its first joint.
fn extend(
    armature: &mut Armature,
    placed: &mut Placed,
    spline: &Spline<'_>,
    (mut parent, mut previous): (JointId, Point),
    offset: Vec3,
    joints: impl Iterator<Item = (String, Point)>,
) {
    for (name, point) in joints {
        let sections = [section(&previous), section(&point)];
        let bone = Bone {
            front: spline.front,
            sections,
            // The steps of a curve are too short to level off at each.
            is_level: spline.kind == "bone"
                && (spline.is_curved
                    || spline.contour.is_some()
                    || sections != [CrossSection::ROUND; 2]),
            elasticity: spline.elasticity as f32,
            bow: point.bow,
            is_curved: spline.kind == "bone" && spline.is_curved,
            shaped: spline.contour.clone().map(|contour| Shaped {
                contour,
                span: [previous.along, point.along],
            }),
            solid: point.solid as f32,
            form: spline.form,
            is_secondary: false,
        };
        let at = offset + point.position;
        parent = armature.grow(parent, name.clone(), joint(&point, at, spline), bone);
        placed.insert(name, (parent, at));
        previous = point;
    }
    if spline.is_secondary {
        let of_limb = |joint: &str| {
            let rest = joint.strip_prefix(spline.name);
            rest.is_some_and(|rest| rest.starts_with('.'))
        };
        for (_, (id, _)) in placed.iter().filter(|(joint, _)| of_limb(joint)) {
            armature.set_secondary(*id, true);
        }
    }
    armature.set_segments(spline.name, &spline.segments);
    for span in 0..spline.muscle.len() {
        if spline.muscle_on(span).is_none() {
            continue;
        }
        let find = |joint: &str| placed.get(joint).map(|(id, _)| *id);
        let name = spline.name;
        let belly = find(&belly_name(name, span));
        // It pulls on the bone after its own, if there is one.
        let end = find(&format!("{name}.{}", span + 2));
        let end = end.or_else(|| find(&format!("{name}.{}", span + 1)));
        if let (Some(belly), Some(end)) = (belly, end) {
            armature.add_muscle(belly, end, BULGE);
        }
    }
}

fn joint(point: &Point, position: Vec3, spline: &Spline<'_>) -> Joint {
    Joint {
        tone: point.tone as f32,
        crease: point.crease as f32,
        wring: point.wring as f32,
        core: point.core.map(|core| core as f32),
        core_aspect: point.core_aspect as f32,
        loose: point.loose as f32,
        fat: point.fat as f32,
        turning: point.turning,
        ..Joint::new(position, point.radius as f32, spline.softness as f32)
    }
}

fn section(point: &Point) -> CrossSection {
    CrossSection::new(
        point.aspect as f32,
        point.pinch as f32,
        point.flatten as f32,
    )
}

/// Where a limb is attached.
struct Seat {
    joint: String,
    /// The joint after it and how far along the way there, if it is between two.
    next: Option<(String, f32)>,
}

impl Seat {
    /// Finds what a `parent` refers to: `spine` is where the spline starts,
    /// `spine.tip` is its end, `spine.points[1]` is a point along it, and
    /// `spine.points[1.5]` is halfway from there to the next.
    fn find(parent: &str, lengths: &Lengths<'_>) -> Option<Self> {
        let name = parent.split_once('.').map_or(parent, |(name, _)| name);
        let &(points, steps) = lengths.get(name)?;
        let at = parent_place(parent, points)?;
        if at > points as f64 - 1.0 {
            return None;
        }
        // In bones from the start. Written out decimals can miss a joint by a hair.
        let along = at * steps as f64;
        let near = along.round();
        let along = if (along - near).abs() < 1e-3 {
            near
        } else {
            along
        };
        let bone = along.floor() as usize;
        let joint = |bone: usize| match bone % steps {
            0 => format!("{name}.{}", bone / steps),
            step => format!("{name}.{}.{step}", bone / steps),
        };
        let t = along.fract() as f32;
        Some(Self {
            joint: joint(bone),
            next: (t > 0.0).then(|| (joint(bone + 1), t)),
        })
    }
}

impl Seat {
    /// The same place on a bone that a muscle divides in two. `split` tells how far along the
    /// bone a joint does that, if it does.
    fn beside_muscle(self, split: impl Fn(&str) -> Option<f32>) -> Self {
        let Some((end, t)) = &self.next else {
            return self;
        };
        let belly = place(&self.joint)
            .filter(|(_, at)| at.fract() == 0.0)
            .map(|(limb, at)| belly_name(limb, at as usize));
        // A curve has a joint of that name too, but not right before the next point.
        let belly = belly.filter(|_| end.matches('.').count() == 1);
        let Some((belly, split)) = belly.and_then(|b| split(&b).map(|at| (b, at))) else {
            return self;
        };
        if (t - split).abs() < 5e-4 {
            Self {
                joint: belly,
                next: None,
            }
        } else if *t < split {
            Self {
                joint: self.joint,
                next: Some((belly, t / split)),
            }
        } else {
            Self {
                joint: belly,
                next: Some((end.clone(), (t - split) / (1.0 - split))),
            }
        }
    }
}

/// How far along its parent's points a `parent` refers to, if the parent has that
/// many.
pub(crate) fn parent_place(parent: &str, points: usize) -> Option<f64> {
    let (_, place) = parent.split_once('.').unwrap_or((parent, "points[0]"));
    match place {
        "tip" => Some(points.checked_sub(1)? as f64),
        _ => place
            .strip_prefix("points[")?
            .strip_suffix(']')?
            .parse()
            .ok(),
    }
}
