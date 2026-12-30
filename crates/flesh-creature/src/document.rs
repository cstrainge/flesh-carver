use crate::body::{BULGE_AT, has_outline, is_limb, is_pairing, parent_place, place, place_on_limb};
use crate::carving::section::{self, Section};
use crate::carving::{Carved, older_file};
use crate::library::creatures;
use crate::{Body, Carving, Handle, Library, LoadError, Notice, SliderSetting};
use flesh_kernel::{
    Armature, Beat, Bend, Bulge, Field, Form, Plate, Quat, Root, Side, Strap, Tie, Turning, Vec3,
    twin_name,
};
use flesh_syntax::ast::{AssignOp, Assignment, Expr, Primitive};
use flesh_syntax::{Edit, Node, Num, Tree, parse};
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{error::Error, fmt, fs, io};

/// Dragged joints land this close to the pointer, in meters.
const TOLERANCE: f32 = 2e-4;

mod across;
mod cleave;
mod contours;
mod copies;
mod duplicates;
mod edit_layers;
mod expressions;
mod eyes;
mod grafts;
mod groups;
mod heads;
mod hides;
mod points;
mod row;
mod sacs;
mod slide;
mod sliders;
mod webs;

pub use across::lone;
pub(crate) use across::{NO_PARTS, parts_in};
pub use cleave::{Cleave, Cleft};
pub use copies::{COPIED, Copied, TOUCHES};
pub use duplicates::{NewPart, Work};
pub use edit_layers::Refill;
pub use grafts::{Given, Graft, Grafted, alike, alike_with};
pub use points::Renumbered;
pub use row::{LimbCopy, New, Twin};
pub use slide::Slide;
pub use sliders::Shaped;
use sliders::{Settled, Shaping};
pub use webs::{Fan, FanNames, FanSide, FanSkin, Ray};

/// A creature open for editing, and the file it is saved in.
///
/// Edits only ever go into the creature's own file. Moving a part that it
/// inherits adds an adjustment to the creature and leaves the base alone, since
/// other creatures may share it.
pub struct Document {
    library: Library,
    name: String,
    /// What the sliders have put into the numbers of the first file.
    settled: Settled,
    /// The creature as the kernel sees it, from when someone asks until the file changes.
    built: OnceCell<Body>,
    /// What shows of it, if some is on a hidden edit layer.
    shown: OnceCell<Option<Armature>>,
    shaping: Option<Shaping>,
    /// The edit layer that all changes go into.
    in_hand: Option<String>,
    /// Why a change did not go there.
    astray: Option<String>,
    /// The sliders that strokes belong to.
    sculpted: BTreeSet<String>,
    path: PathBuf,
    /// What the file held when it was last read or written, scars and all.
    saved: String,
    drag: Option<Drag>,
    /// Earlier and later versions of the file's text.
    undo: Vec<String>,
    redo: Vec<String>,
    carve: Arc<Carved>,
    /// An older file that is not needed any more. See [`take_merged`](Self::take_merged).
    merged: Option<PathBuf>,
}

/// How to name a new part, so that it finds its twin on the other side of the body. The
/// two are only paired by their names. See [`twin_name`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Called<'a> {
    /// It has no twin: `limb2`.
    Alone,
    /// It is the first of two: `limb2_left`.
    On(Side),
    /// It is the twin of this part, or of the part that this joint is on.
    TwinOf(&'a str),
}

/// Where to start making a limb solid from the bone that ends at point `at`: with the first
/// bone of the solid piece it is in, or with itself. A limb with a single bone is solid
/// down to where it leaves the body.
fn first_solid(solid: &[f32], at: usize) -> usize {
    if at == 1 && solid.len() == 2 {
        return 0;
    }
    let mut first = at;
    while first > 0 && solid[at] > 0.0 && solid[first - 1] > 0.0 {
        first -= 1;
    }
    first
}

/// A new piece of limb, pulled out of the body.
#[derive(Debug, Clone, Copy)]
pub struct Shoot<'a> {
    /// The joint it grows from.
    pub from: &'a str,
    /// The joint after that and how far along the way there, from 0 to 1, if it
    /// comes out of the side of a bone.
    pub toward: Option<(&'a str, f32)>,
    /// Whether it carries on the limb that `from` ends, instead of starting one.
    pub extend: bool,
    /// Where a new limb starts at rest. Usually on the bone, but it can be off it.
    pub base: Vec3,
    /// Joints on the way to the last one, and how thick the flesh is there.
    pub through: &'a [(Vec3, f32)],
    /// Where the new joint is at rest. The last one, if there are several.
    pub tip: Vec3,
    /// How thick the flesh is where it starts and at the last joint.
    pub radii: [f32; 2],
    pub softness: f32,
    /// What to call it if it starts a limb.
    pub called: Called<'a>,
}

/// What a new creature starts as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Clay {
    /// A round ball.
    Ball,
    /// Hips, a waist, a chest and the start of a neck, to put limbs on.
    Torso,
}

impl Clay {
    fn body(self) -> &'static str {
        match self {
            Clay::Ball => {
                "    bone body {
      points   = [(0, 0, 0)]
      radius   = 0.15
      softness = 0.08
    }
"
            }
            // From the hips up: hips, waist, chest, neck.
            Clay::Torso => {
                "    bone body {
      points   = [(0, 0, 0), (0, 0.2, 0.02), (0, 0.42, 0), (0, 0.64, -0.02)]
      radius   = [0.145, 0.115, 0.165, 0.06]
      aspect   = [1.55, 1.4, 1.6, 1]
      softness = 0.08
    }
"
            }
        }
    }
}

/// How thick the flesh is at a point and how wide it is for its depth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub radius: f32,
    /// See [`CrossSection::aspect`](flesh_kernel::CrossSection::aspect).
    pub aspect: f32,
}

fn contents(
    library: &Library,
    name: &str,
    settled: &Settled,
    carve: &Carved,
    carving: &Carving,
) -> [String; 2] {
    let body = sliders::on_table(library, name).build();
    let text = sliders::unsettle(library, name, settled)
        .map_or_else(|| library.files[0].1.text(), |tree| tree.text());
    let section = carve.text(carving, &body, &text);
    [text, section]
}

/// Unsaved work on a creature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The creature, and the `carving` block that would go below it. That can also be the
    /// text of an older `.carve` file. If it is empty, the block can be in the first text.
    pub texts: [String; 2],
    /// What was in its file before, and in the `.carve` file if there still was one.
    pub saved: [String; 2],
}

struct Drag {
    /// The joint being pulled. Empty while a limb grows.
    joint: String,
    /// The points before the drag.
    points: Vec<Handle>,
    /// The file before the drag. Every move starts over from here, so a long
    /// drag gathers no rounding errors.
    before: Tree,
    settled: Settled,
    /// The file that goes with that, once a slider needs it.
    file: Option<Tree>,
}

/// Why the file was not written. The creature itself is kept, and the next save
/// includes it.
#[derive(Debug)]
pub enum SaveError {
    /// Something else changed the file, and saving would have erased that.
    ChangedOnDisk(PathBuf),
    Write(PathBuf, io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::ChangedOnDisk(path) => {
                write!(
                    f,
                    "{} was changed by another program, so it was not saved",
                    path.display()
                )
            }
            SaveError::Write(path, error) => write!(f, "cannot save {}: {error}", path.display()),
        }
    }
}

impl Error for SaveError {}

impl Document {
    /// Opens the first creature in a file. See [`Library::open`].
    pub fn open(path: &Path) -> Result<Self, LoadError> {
        let text = fs::read_to_string(path).map_err(|error| LoadError::Read {
            file: path.display().to_string(),
            error,
        })?;
        let document = Self::create_with(path, &text)?;
        Ok(Document {
            saved: text,
            ..document
        })
    }

    /// Puts unsaved work back on the table. Nothing is written until it is saved, and that
    /// still fails if the files are not as they were when the work was done.
    pub fn restore(path: &Path, draft: Draft) -> Result<Self, LoadError> {
        let [text, carving] = draft.texts;
        let [saved, older] = draft.saved;
        let older = Some(older).filter(|older| !older.is_empty());
        let document = Self::with_text(path, &text, |rest, section, body| {
            Ok(match section {
                Some(_) if carving.is_empty() => Carved::new(path, rest, section, None, body),
                _ => Carved::restore(path, rest, &carving, older, body),
            })
        })?;
        Ok(Document { saved, ..document })
    }

    /// Opens a creature from the text of its file.
    fn with_text(
        path: &Path,
        text: &str,
        carve: impl FnOnce(&str, Option<Section>, &Body) -> Result<Carved, LoadError>,
    ) -> Result<Self, LoadError> {
        let mut library = Library::default();
        let name = library.open_text(path, text)?;
        let body = library.creature(&name)?.build();
        let section = section::split(text).map(|(_, section)| section);
        Ok(Self::with_sliders(Document {
            carve: Arc::new(carve(&library.files[0].1.text(), section, &body)?),
            library,
            name,
            settled: Settled::new(),
            built: OnceCell::new(),
            shown: OnceCell::new(),
            shaping: None,
            in_hand: None,
            astray: None,
            sculpted: BTreeSet::new(),
            path: path.to_owned(),
            saved: String::new(),
            drag: None,
            undo: Vec::new(),
            redo: Vec::new(),
            merged: None,
        }))
    }

    /// Starts a new creature as a single ball of clay. Nothing is written until it is
    /// saved.
    pub fn create(path: &Path) -> Result<Self, LoadError> {
        Self::create_from(path, Clay::Ball)
    }

    /// The same, from a lump of clay that may already have a shape.
    pub fn create_from(path: &Path, clay: Clay) -> Result<Self, LoadError> {
        let name = word(&path.file_stem().unwrap_or_default().to_string_lossy());
        let body = clay.body();
        let source = format!(
            "creature {name} {{
  anatomy {{
{body}  }}
}}
"
        );
        Self::create_with(path, &source)
    }

    fn with_sliders(mut document: Self) -> Self {
        let file = document.tree().clone();
        document.put_on_table(file);
        document
    }

    /// Starts a new creature with the text of a file, such as a sample. Nothing is written
    /// until it is saved.
    pub fn create_with(path: &Path, source: &str) -> Result<Self, LoadError> {
        Self::with_text(path, source, |rest, section, body| {
            Carved::open(path, rest, section, body)
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes the creature to another file, replacing what is there, and carries on
    /// in that one. What it inherits goes along if the new folder does not have it.
    /// The scars and the pose are as they were last saved until the next
    /// [`save_carving`](Self::save_carving).
    pub fn save_as(&mut self, path: &Path) -> Result<(), SaveError> {
        self.cancel();
        let failed = |path: &Path| {
            let path = path.to_owned();
            move |error| SaveError::Write(path, error)
        };
        let text = self.carve.after(&self.text());
        write_whole(path, &text).map_err(failed(path))?;
        for (file, tree) in &self.library.files[1..] {
            let base = path.with_file_name(Path::new(file).file_name().unwrap_or_default());
            if !base.exists() {
                // With its scars, if it is still there.
                let whole = fs::read_to_string(file).unwrap_or_else(|_| tree.text());
                write_whole(&base, &whole).map_err(failed(&base))?;
            }
        }
        self.path = path.to_owned();
        self.saved = text;
        Arc::make_mut(&mut self.carve).move_to(path);
        Ok(())
    }

    /// The scars and the pose that were saved with the creature when it was opened.
    pub fn carving(&self) -> &Carving {
        self.carve.opened()
    }

    /// What could not be read of the scars and the pose. It stays in the file.
    pub fn carving_notices(&self) -> &[Notice] {
        self.carve.notices()
    }

    /// Writes the file with these scars and this pose, unless another program has changed
    /// it.
    pub fn save_carving(&mut self, carving: &Carving) -> Result<(), SaveError> {
        let [_, section] = self.contents(carving);
        Arc::make_mut(&mut self.carve).keep(section);
        self.save()
    }

    /// What saving would put in the file: the creature, and the `carving` block that goes
    /// below it. As long as that is the same, there is nothing to save.
    pub fn contents(&self, carving: &Carving) -> [String; 2] {
        contents(
            &self.library,
            &self.name,
            &self.settled,
            &self.carve,
            carving,
        )
    }

    /// The same, to be worked out somewhere else, because a big creature takes a while. It is
    /// about the creature as it is now, whatever happens to it in between.
    pub fn contents_aside(
        &self,
        carving: Carving,
    ) -> impl FnOnce() -> [String; 2] + Send + 'static {
        let (library, name) = (self.library.clone(), self.name.clone());
        let (settled, carve) = (self.settled.clone(), self.carve.clone());
        move || contents(&library, &name, &settled, &carve, &carving)
    }

    /// The texts of the other files that it is made of, which are those that it inherits.
    pub fn inherited(&self) -> impl Iterator<Item = String> {
        self.library.files[1..].iter().map(|(_, tree)| tree.text())
    }

    /// The same with the name of the creature that each is read for.
    pub fn inherited_files(&self) -> impl Iterator<Item = (String, String)> {
        self.library.files[1..].iter().map(|(file, tree)| {
            let name = Path::new(file).file_stem().unwrap_or_default();
            (name.to_string_lossy().into_owned(), tree.text())
        })
    }

    /// What the file held when it was last read or written, and what an older `.carve`
    /// file holds that is not in there yet.
    pub fn saved(&self) -> [String; 2] {
        let older = self.carve.older().unwrap_or_default();
        [self.saved.clone(), older.to_owned()]
    }

    /// Whether something else has written to its file since it was last read or written. A
    /// file that cannot be read has not changed: it may be on its way to somewhere else.
    pub fn is_changed_on_disk(&self) -> bool {
        let has_changed = |path: &Path, known: &str| {
            let disk = fs::read(path);
            disk.is_ok_and(|disk| disk != known.as_bytes())
        };
        let older = self.carve.older();
        has_changed(&self.path, &self.saved)
            || older.is_some_and(|older| has_changed(&older_file(&self.path), older))
    }

    /// Counts what is on disk as read, although the creature stays as it is. The next save
    /// replaces it.
    pub fn overrule_disk(&mut self) {
        if let Ok(text) = fs::read(&self.path) {
            self.saved = String::from_utf8_lossy(&text).into_owned();
        }
        if let Ok(text) = fs::read_to_string(older_file(&self.path)) {
            Arc::make_mut(&mut self.carve).has_seen(text);
        }
    }

    /// Belongs to the same file as `other` from now on, and knows as much about what is in
    /// it. This is for an earlier or later state of the same creature.
    pub fn stand_in_for(&mut self, other: &Self) {
        self.path.clone_from(&other.path);
        self.saved.clone_from(&other.saved);
        Arc::make_mut(&mut self.carve).stand_in_for(&other.carve);
    }

    /// The older `.carve` file whose scars and pose the last save has put in the creature's
    /// own file. It is still there, but nothing reads it any more. This tells of it once.
    pub fn take_merged(&mut self) -> Option<PathBuf> {
        self.merged.take()
    }

    /// The names of the creature's sliders.
    pub fn sliders(&self) -> Vec<String> {
        let settings = self.slider_settings().into_iter();
        settings.map(|slider| slider.name).collect()
    }

    /// The creature's sliders, with their values and limits.
    pub fn slider_settings(&self) -> Vec<SliderSetting> {
        self.creature().slider_settings()
    }

    /// Works out the creature as it is now, in the middle of a drag or not.
    pub fn build(&self) -> Body {
        self.body().clone()
    }

    /// The same, without a copy.
    pub fn body(&self) -> &Body {
        self.built.get_or_init(|| self.creature().build())
    }

    /// The body without what is on hidden edit layers, or `None` if all of it shows. Its
    /// joints have the same names as in the whole [`body`](Self::body).
    pub fn shown(&self) -> Option<&Armature> {
        let shown = self.shown.get_or_init(|| self.creature().build_shown());
        shown.as_ref()
    }

    fn creature(&self) -> crate::Creature<'_> {
        sliders::on_table(&self.library, &self.name)
    }

    /// The file's text without the scars and the pose, with every edit so far.
    pub fn text(&self) -> String {
        self.file().text()
    }

    /// The creature's own file is the first that the library read.
    fn tree(&self) -> &Tree {
        &self.library.files[0].1
    }

    fn set_tree(&mut self, tree: Tree) -> Tree {
        self.built.take();
        self.shown.take();
        std::mem::replace(&mut self.library.files[0].1, tree)
    }

    /// Pulls one of the creature's [points](Body::points) to a position. Call
    /// this for every move of the pointer, then [`build`](Self::build), and
    /// finish with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// With `limb`, everything beyond the point comes along. Without it, the
    /// point moves alone. That can change in the middle of a drag. Formulas and
    /// sliders behind a point stay in place, as in [`Edit::nudge`].
    ///
    /// Returns false, and leaves the creature as it was, if there is no such
    /// point or it cannot be moved from this file.
    pub fn drag(&mut self, joint: &str, to: Vec3, limb: bool) -> bool {
        let drag = self.start(joint);
        let Some(handle) = drag.points.iter().find(|h| h.joint == joint) else {
            return false;
        };
        let from = handle.position;
        let goal = to - from;

        // A trait or a reaction can scale how far the point goes for a given
        // edit. See where it lands, and correct.
        let mut by = goal;
        let mut moved = false;
        for _ in 0..6 {
            let Some(tree) = pull(&drag, &self.name, handle, by, goal, limb) else {
                break;
            };
            self.set_tree(tree);
            let points = self.body().points.clone();
            let Some(at) = points.iter().find(|h| h.joint == joint) else {
                break;
            };
            let missed = to - at.position;
            moved = missed.length() <= TOLERANCE;
            let gain = (at.position - from).dot(by) / by.length_squared();
            if moved || !gain.is_finite() || gain.abs() < 1e-3 {
                break;
            }
            by += missed / gain;
        }
        if moved {
            self.turn_hook(&drag.points, &handle.spline);
        } else {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        moved
    }

    /// Turns the way that a solid limb hooks along with it, after its points have moved.
    fn turn_hook(&mut self, before: &[Handle], spline: &str) {
        // From where it is solid to its tip.
        let aim = |points: &[Handle]| {
            let limb: Vec<_> = points.iter().filter(|h| *h.spline == *spline).collect();
            let first = limb.iter().position(|h| h.solid > 0.0)?;
            let ends = [limb[first.saturating_sub(1)], *limb.last()?].map(|h| h.position);
            (ends[1] - ends[0]).try_normalize()
        };
        let Some(limb) = before
            .iter()
            .find(|h| *h.spline == *spline && h.solid > 0.0)
        else {
            return;
        };
        let (Some(old), Some(new)) = (aim(before), aim(&self.build().points)) else {
            return;
        };
        let hook = Quat::from_rotation_arc(old, new) * limb.form.hook;
        if hook.distance(limb.form.hook) > 1e-3 {
            self.write_lines(&limb.kind, &limb.spline, Some(vec![("hook", tuple(hook))]));
        }
    }

    /// Makes one more edit in the same drag, such as the same thing on the other side of
    /// the body. `edit` finds the creature as the drag has left it so far, and can use
    /// everything that takes part in a drag. Every move of the drag starts over without
    /// it, so it has to be made again each time.
    pub fn also<T>(&mut self, edit: impl FnOnce(&mut Self) -> T) -> T {
        let drag = self.drag.take();
        let result = edit(self);
        // One of its own would start over from the wrong place.
        self.drag = drag.or(self.drag.take());
        result
    }

    /// A name for a new part that no other has.
    fn fresh_name(&self, kind: &str, called: Called<'_>) -> Option<String> {
        self.fresh_name_besides(kind, called, &[])
    }

    /// The same, but not one that is in `taken` either.
    fn fresh_name_besides(
        &self,
        kind: &str,
        called: Called<'_>,
        taken: &[String],
    ) -> Option<String> {
        let creature = self.creature();
        // Scars of a part that is gone must not turn up on a new one.
        let is_free = |name: &str| {
            !creature.parts.iter().any(|p| p.name == name)
                && !self.carve.is_missing(name)
                && !taken.iter().any(|taken| taken == name)
        };
        if let Called::TwinOf(name) = called {
            let part = name.split('.').next()?;
            return twin_name(part).filter(|name| is_free(name));
        }
        let endings = ["", Side::Left.ending(), Side::Right.ending()];
        let mut stems = (1..).map(|i| match (kind, i) {
            ("limb", 1) => kind.to_owned(),
            _ => format!("{kind}{i}"),
        });
        // A new twin needs a free name too.
        let stem = stems.find(|stem| endings.iter().all(|end| is_free(&format!("{stem}{end}"))))?;
        Some(match called {
            Called::On(side) => stem + side.ending(),
            _ => stem,
        })
    }

    /// The drag that is going on, or a new one.
    fn start(&mut self, joint: &str) -> Drag {
        if self.drag.as_ref().is_some_and(|d| d.joint != joint) {
            self.cancel();
        }
        self.drag.take().unwrap_or_else(|| Drag {
            joint: joint.to_owned(),
            points: self.body().points.clone(),
            before: self.tree().clone(),
            settled: self.settled.clone(),
            file: None,
        })
    }

    /// Starts a drag of many things at once, or starts it over from before the first move.
    /// Each edit of it goes into an [`also`](Self::also).
    pub fn start_over(&mut self) {
        let drag = self.start("several");
        self.set_tree(drag.before.clone());
        self.drag = Some(drag);
    }

    /// Sets how thick the flesh is at a point. It adds to a [`drag`](Self::drag) of
    /// the same point, and like a drag has to be [released](Self::release).
    ///
    /// Returns false, and leaves the thickness as it was, if there is no such point
    /// or something in the creature keeps it from changing.
    pub fn set_radius(&mut self, joint: &str, radius: f32) -> bool {
        let drag = self.start(joint);
        self.drag = Some(drag);
        self.adjust_to("radius", |h| h.radius, &[(joint, radius)])
    }

    /// Sets how thick the flesh is at one or more points, and how wide it is for its depth.
    /// If that cannot be at one of them, all stay as they are. See [`CrossSection`](flesh_kernel::CrossSection). Works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_shape(&mut self, shapes: &[(String, Shape)]) -> bool {
        let joints: Vec<_> = shapes.iter().map(|(joint, _)| &**joint).collect();
        let drag = self.start(&format!("shape {}", joints.join(" ")));
        self.set_tree(drag.before.clone());
        let list = |of: fn(&Shape) -> f32| -> Vec<(&str, f32)> {
            let shapes = shapes.iter();
            shapes.map(|(joint, shape)| (&**joint, of(shape))).collect()
        };
        let aspects = list(|shape| shape.aspect);
        let changed = self.has_aspect(&drag, &aspects)
            && self.adjust_to("aspect", |h| h.aspect, &aspects)
            && self.adjust_to("radius", |h| h.radius, &list(|shape| shape.radius));
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Makes sure that the limbs with these points say how wide they are, if that is about to
    /// change. Returns false if there is no such limb.
    fn has_aspect(&mut self, drag: &Drag, aspects: &[(&str, f32)]) -> bool {
        if aspects.is_empty() {
            return false;
        }
        let mut limbs: Vec<(&Handle, bool)> = Vec::new();
        for (joint, aspect) in aspects {
            let Some(limb) = drag.points.iter().find(|h| h.joint == *joint) else {
                return false;
            };
            let is_round = *aspect == 1.0;
            match limbs.iter_mut().find(|(h, _)| h.spline == limb.spline) {
                Some((_, all)) => *all &= is_round,
                None => limbs.push((limb, is_round)),
            }
        }
        limbs.retain(|(_, is_round)| !is_round);
        let creature = self.creature();
        limbs.retain(|(limb, _)| {
            let mut parts = creature.parts.iter().filter(|p| p.name == limb.spline);
            !parts.any(|part| part.properties.iter().any(|p| p.name == "aspect"))
        });
        let mut tree = None;
        for (limb, _) in limbs {
            let points = drag.points.iter().filter(|h| h.spline == limb.spline);
            let round: Vec<f32> = points.map(|h| h.aspect).collect();
            let before = tree.as_ref().unwrap_or(&drag.before);
            let Some(more) = self.with_list(before, limb, "aspect", &round) else {
                return false;
            };
            tree = Some(more);
        }
        if let Some(tree) = tree {
            self.set_tree(tree);
        }
        true
    }

    /// Changes a number at some points to these. Returns false, and leaves
    /// everything as it was, if something in the creature keeps them from changing.
    fn adjust_to(
        &mut self,
        property: &str,
        read: fn(&Handle) -> f32,
        goals: &[(&str, f32)],
    ) -> bool {
        let before = self.tree().clone();
        let points = self.body().points.clone();
        let find = |points: &[Handle], joint: &str| -> Option<Handle> {
            points.iter().find(|h| h.joint == joint).cloned()
        };
        let old: Option<Vec<_>> = goals
            .iter()
            .map(|(joint, _)| find(&points, joint))
            .collect();
        let Some(old) = old.filter(|old| !old.is_empty()) else {
            return false;
        };
        // One point of each limb, and how many it has.
        let mut limbs: Vec<(&Handle, usize)> = Vec::new();
        for limb in &old {
            if limbs.iter().all(|(h, _)| h.spline != limb.spline) {
                let count = points.iter().filter(|h| h.spline == limb.spline).count();
                limbs.push((limb, count));
            }
        }
        // A trait can scale it too. See what comes out, and correct.
        let by = goals.iter().zip(&old);
        let mut by: Vec<f64> = by.map(|((_, to), h)| f64::from(to - read(h))).collect();
        'tries: for _ in 0..6 {
            let mut tree = before.clone();
            for (limb, count) in &limbs {
                let mut along = vec![[0.0]; *count];
                for (handle, by) in old.iter().zip(&by) {
                    if handle.spline == limb.spline {
                        along[handle.index] = [*by];
                    }
                }
                let Some(more) = adjust(&tree, &self.name, limb, property, &along) else {
                    break 'tries;
                };
                tree = more;
            }
            self.set_tree(tree);
            let points = self.body().points.clone();
            let mut is_there = true;
            for ((handle, (joint, goal)), by) in old.iter().zip(goals).zip(&mut by) {
                let Some(now) = find(&points, joint) else {
                    break 'tries;
                };
                let missed = f64::from(goal - read(&now));
                if missed.abs() <= 1e-4 {
                    continue;
                }
                is_there = false;
                let gain = f64::from(read(&now) - read(handle)) / *by;
                if !gain.is_finite() || gain.abs() < 1e-3 {
                    break 'tries;
                }
                *by += missed / gain;
            }
            if is_there {
                return true;
            }
        }
        self.set_tree(before);
        false
    }

    /// How big the muscle on the bone that ends at a point is. `None` if there cannot be
    /// one. See [`Handle::muscle`].
    pub fn muscle(&self, joint: &str) -> Option<f32> {
        let points = self.body().points.clone();
        points.into_iter().find(|h| h.joint == joint)?.muscle
    }

    /// Puts a muscle on the bone that ends at a point, relative to the thickness of the
    /// limb. 0 takes it off. Call this for every move of the pointer, as with
    /// [`drag`](Self::drag).
    ///
    /// Returns false, and leaves the creature as it was, if no muscle fits there.
    pub fn set_muscle(&mut self, joint: &str, size: f32) -> bool {
        // Not the same drag as one that moves the joint.
        let drag = self.start(&format!("muscle {joint}"));
        self.set_tree(drag.before.clone());
        let tree = self.with_muscle(&drag, joint, size);
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let now = points.iter().find(|h| h.joint == joint);
            now.and_then(|h| h.muscle)
                .is_some_and(|now| (now - size).abs() < 1e-3)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Slides the thickest place of the muscle on the bone that ends at a point to a share of
    /// the way along it. Call this for every move of the pointer, as with
    /// [`drag`](Self::drag). Returns false, and leaves the creature as it was, if there is no
    /// muscle.
    pub fn set_bulge_at(&mut self, joint: &str, at: f32) -> bool {
        let drag = self.start(&format!("bulge {joint}"));
        self.set_tree(drag.before.clone());
        let [low, high] = BULGE_AT;
        let at = at.clamp(low, high);
        let tree = self.with_bulge_at(&drag, joint, at);
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let now = points.iter().find(|h| h.joint == joint);
            now.and_then(|h| h.bulge_at)
                .is_some_and(|now| (now - at).abs() < 1e-3)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    fn with_bulge_at(&self, drag: &Drag, joint: &str, at: f32) -> Option<Tree> {
        let target = drag.points.iter().find(|h| h.joint == joint)?;
        target.bulge_at?;
        let limb = drag.points.iter().filter(|h| h.spline == target.spline);
        let bones = limb.filter(|h| h.index > 0);
        let mut places: Vec<f32> = bones.map(|h| h.bulge_at.unwrap_or(0.5)).collect();
        *places.get_mut(target.index - 1)? = at;
        while places.len() > 1 && places.last() == Some(&0.5) {
            places.pop();
        }
        self.with_list(&drag.before, target, "bulge_at", &places)
    }

    fn with_muscle(&self, drag: &Drag, joint: &str, size: f32) -> Option<Tree> {
        let target = drag.points.iter().find(|h| h.joint == joint)?;
        target.muscle?;
        let limb = drag.points.iter().filter(|h| h.spline == target.spline);
        let mut sizes: Vec<f32> = limb.filter_map(|h| h.muscle).collect();
        *sizes.get_mut(target.index - 1)? = size;
        while sizes.len() > 1 && sizes.last() == Some(&0.0) {
            sizes.pop();
        }
        self.with_list(&drag.before, target, "muscle", &sizes)
    }

    /// Makes the whole limb that a point is in this loose. See
    /// [`Joint::loose`](flesh_kernel::Joint::loose). It works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_loose(&mut self, joint: &str, loose: f32) -> bool {
        let drag = self.start(&format!("loose {joint}"));
        self.set_tree(drag.before.clone());
        let target = drag.points.iter().find(|h| h.joint == joint);
        let number = Num::from((f64::from(loose) * 1e2).round() / 1e2).to_string();
        let tree = target.and_then(|target| self.with_line(&drag.before, target, "loose", number));
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let now = points.iter().find(|h| h.joint == joint);
            now.is_some_and(|now| (now.loose - loose).abs() < 6e-3)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Lets the whole limb that a point is in glide this far over the body, in meters. See
    /// [`Joint::glide`](flesh_kernel::Joint::glide). It works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_glide(&mut self, joint: &str, glide: f32) -> bool {
        let drag = self.start(&format!("glide {joint}"));
        self.set_tree(drag.before.clone());
        let target = drag.points.iter().find(|h| h.joint == joint);
        let number = Num::from((f64::from(glide) * 1e3).round() / 1e3).to_string();
        let tree = target.and_then(|target| self.with_line(&drag.before, target, "glide", number));
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let now = points.iter().find(|h| h.joint == joint);
            now.is_some_and(|now| (now.glide - glide).abs() < 6e-4)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Keeps the whole limb that a point is in out of the exported skeleton, or puts it back.
    /// See [`Bone::is_secondary`](flesh_kernel::Bone::is_secondary). It works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_secondary(&mut self, joint: &str, is_secondary: bool) -> bool {
        let drag = self.start(&format!("secondary {joint}"));
        self.set_tree(drag.before.clone());
        let target = drag.points.iter().find(|h| h.joint == joint);
        let text = is_secondary.to_string();
        let tree =
            target.and_then(|target| self.with_line(&drag.before, target, "secondary", text));
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let now = points.iter().find(|h| h.joint == joint);
            now.is_some_and(|now| now.is_secondary == is_secondary)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Locks a joint, limits it or lets it go. See
    /// [`Joint::turning`](flesh_kernel::Joint::turning). It works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_turning(&mut self, joint: &str, turning: Turning) -> bool {
        let drag = self.start(&format!("turning {joint}"));
        self.set_tree(drag.before.clone());
        let tree = drag.points.iter().find(|h| h.joint == joint);
        let tree = tree.and_then(|target| {
            let limb = drag.points.iter().filter(|h| h.spline == target.spline);
            let mut turns: Vec<_> = limb.map(|h| h.turning).collect();
            *turns.get_mut(target.index)? = turning;
            self.with_line(&drag.before, target, "turns", turns_text(turns))
        });
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let now = points.iter().find(|h| h.joint == joint);
            now.is_some_and(|now| turning_text(now.turning) == turning_text(turning))
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Creases the skin at a point, or at all points of its limb. See
    /// [`Joint::crease`](flesh_kernel::Joint::crease). It works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_crease(&mut self, joint: &str, crease: f32, is_whole: bool) -> bool {
        let drag = self.start(&format!("crease {joint}"));
        self.set_tree(drag.before.clone());
        let tree = drag.points.iter().find(|h| h.joint == joint);
        let tree = tree.and_then(|target| {
            let limb = drag.points.iter().filter(|h| h.spline == target.spline);
            let mut creases: Vec<f32> = limb.map(|h| h.crease).collect();
            *creases.get_mut(target.index)? = crease;
            if is_whole {
                creases.fill(crease);
            }
            self.with_list(&drag.before, target, "crease", &creases)
        });
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let now = points.iter().find(|h| h.joint == joint);
            now.is_some_and(|now| (now.crease - crease).abs() < 1e-3)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Changes how much of the twist at a point wrings the limb before it. See
    /// [`Joint::wring`](flesh_kernel::Joint::wring). It works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_wring(&mut self, joint: &str, wring: f32) -> bool {
        let drag = self.start(&format!("wring {joint}"));
        self.set_tree(drag.before.clone());
        let tree = drag.points.iter().find(|h| h.joint == joint);
        let tree = tree.and_then(|target| {
            let limb = drag.points.iter().filter(|h| h.spline == target.spline);
            let mut shares: Vec<f32> = limb.map(|h| h.wring).collect();
            *shares.get_mut(target.index)? = wring;
            self.with_list(&drag.before, target, "wring", &shares)
        });
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let now = points.iter().find(|h| h.joint == joint);
            now.is_some_and(|now| (now.wring - wring).abs() < 1e-3)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Makes the bone inside of the flesh at a point thicker or thinner, as a share of that. See
    /// [`Joint::core`](flesh_kernel::Joint::core). It works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_core(&mut self, joint: &str, core: f32) -> bool {
        let list = |limb: &[&Handle]| {
            let usual = flesh_kernel::Armature::CORE;
            limb.iter().map(|h| h.core.unwrap_or(usual)).collect()
        };
        let is_done = |now: &Handle| now.core.is_some_and(|now| (now - core).abs() < 1e-3);
        self.set_along(joint, "core", core, list, is_done)
    }

    /// Makes that bone wide and flat above 1, or deep and narrow below.
    pub fn set_core_aspect(&mut self, joint: &str, aspect: f32) -> bool {
        let list = |limb: &[&Handle]| limb.iter().map(|h| h.core_aspect).collect();
        let is_done = |now: &Handle| (now.core_aspect - aspect).abs() < 1e-3;
        self.set_along(joint, "core_aspect", aspect, list, is_done)
    }

    /// Bends the bone that ends at a point into a bow: how far its middle is off the straight
    /// line to the side and to the front, next to how long the bone is. See
    /// [`Bone::bow`](flesh_kernel::Bone::bow). It works like [`set_tone`](Self::set_tone).
    pub fn set_bow(&mut self, joint: &str, bow: [f32; 2]) -> bool {
        self.set_bows(&[(joint, bow)])
    }

    /// The same for several bones at once, which have to be the same ones for the whole drag.
    pub fn set_bows(&mut self, bows: &[(&str, [f32; 2])]) -> bool {
        let names: Vec<&str> = bows.iter().map(|(joint, _)| *joint).collect();
        let drag = self.start(&format!("bow {}", names.join(" ")));
        self.set_tree(drag.before.clone());
        let mut tree = Some(drag.before.clone());
        let mut limbs: Vec<&str> = Vec::new();
        for (joint, _) in bows {
            let Some(target) = drag.points.iter().find(|h| h.joint == *joint) else {
                tree = None;
                break;
            };
            if limbs.contains(&&*target.spline) {
                continue;
            }
            limbs.push(&target.spline);
            let limb = drag.points.iter().filter(|h| h.spline == target.spline);
            let now: Vec<_> = limb
                .map(|h| {
                    let new = bows.iter().find(|(joint, _)| h.joint == *joint);
                    (h.bow, new.map_or(h.bow, |(_, bow)| *bow))
                })
                .collect();
            for (way, property) in ["bow_side", "bow"].into_iter().enumerate() {
                if now.iter().any(|(old, new)| old[way] != new[way]) {
                    let numbers: Vec<f32> = now.iter().map(|(_, new)| new[way]).collect();
                    tree = tree.and_then(|tree| self.with_list(&tree, target, property, &numbers));
                }
            }
        }
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.build().points;
            bows.iter().all(|(joint, bow)| {
                let now = points.iter().find(|h| h.joint == *joint);
                now.is_some_and(|now| (0..2).all(|way| (now.bow[way] - bow[way]).abs() < 1e-3))
            })
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Lets the whole limb that a point is in run through its joints as one smooth curve, or
    /// bend at them. See [`Bone::is_curved`](flesh_kernel::Bone::is_curved). It works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_curved(&mut self, joint: &str, is_curved: bool) -> bool {
        let drag = self.start(&format!("curved {joint}"));
        self.set_tree(drag.before.clone());
        let target = drag.points.iter().find(|h| h.joint == joint);
        let tree = target
            .filter(|target| target.kind == "bone")
            .and_then(|target| {
                self.with_line(&drag.before, target, "curved", is_curved.to_string())
            });
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.build().points;
            let now = points.iter().find(|h| h.joint == joint);
            now.is_some_and(|now| now.is_curved == is_curved)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    fn set_along(
        &mut self,
        joint: &str,
        property: &str,
        to: f32,
        list: impl Fn(&[&Handle]) -> Vec<f32>,
        is_done: impl Fn(&Handle) -> bool,
    ) -> bool {
        let drag = self.start(&format!("{property} {joint}"));
        self.set_tree(drag.before.clone());
        let tree = drag.points.iter().find(|h| h.joint == joint);
        let tree = tree.and_then(|target| {
            let limb = drag.points.iter().filter(|h| h.spline == target.spline);
            let mut numbers = list(&limb.collect::<Vec<_>>());
            *numbers.get_mut(target.index)? = to;
            self.with_list(&drag.before, target, property, &numbers)
        });
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.build().points;
            points
                .iter()
                .find(|h| h.joint == joint)
                .is_some_and(is_done)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Divides the bones of the limb that a point is in into segments, with how long each is
    /// next to the others. Fewer than two make it whole. See
    /// [`Armature::set_segments`](flesh_kernel::Armature::set_segments). It works like
    /// [`set_tone`](Self::set_tone).
    pub fn set_segments(&mut self, joint: &str, lengths: &[f32]) -> bool {
        let drag = self.start(&format!("segments {joint}"));
        self.set_tree(drag.before.clone());
        let target = drag.points.iter().find(|h| h.joint == joint);
        let is_even = lengths.iter().all(|long| (long - 1.0).abs() < 5e-4);
        let tree = target.and_then(|target| match is_even {
            true => self.with_line(&drag.before, target, "segments", lengths.len().to_string()),
            false => self.with_list(&drag.before, target, "segments", lengths),
        });
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.build().points;
            let now = points.iter().find(|h| h.joint == joint);
            now.is_some_and(|now| {
                now.segments.len() == lengths.len()
                    && now
                        .segments
                        .iter()
                        .zip(lengths)
                        .all(|(a, b)| (a - b).abs() < 1e-3)
            })
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Makes the flesh that folds at a point softer or firmer. See
    /// [`Joint::tone`](flesh_kernel::Joint::tone). Call this for every move of the
    /// slider, as with [`drag`](Self::drag).
    ///
    /// Returns false, and leaves the creature as it was, if something in it keeps the
    /// tone from changing.
    pub fn set_tone(&mut self, joint: &str, tone: f32) -> bool {
        let drag = self.start(&format!("tone {joint}"));
        self.set_tree(drag.before.clone());
        let tree = drag.points.iter().find(|h| h.joint == joint);
        let tree = tree.and_then(|target| {
            let limb = drag.points.iter().filter(|h| h.spline == target.spline);
            let mut tones: Vec<f32> = limb.map(|h| h.tone).collect();
            *tones.get_mut(target.index)? = tone;
            self.with_list(&drag.before, target, "tone", &tones)
        });
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let now = points.iter().find(|h| h.joint == joint);
            now.is_some_and(|now| (now.tone - tone).abs() < 1e-3)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// Makes a bone and all that come after it on its limb solid, or turns a solid piece
    /// back into flesh at 0, as a move in a drag. `joint` is where the bone ends. `form`
    /// goes for the whole limb. See [`Bone::solid`](flesh_kernel::Bone::solid).
    ///
    /// Returns false, and leaves the creature as it was, if the file keeps it from changing.
    pub fn set_solid(&mut self, joint: &str, solid: f32, form: &Form) -> bool {
        let drag = self.start(&format!("solid {joint}"));
        self.set_tree(drag.before.clone());
        let written = self.write_solid(&drag, joint, solid, form);
        if !written {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        written
    }

    fn write_solid(&mut self, drag: &Drag, joint: &str, solid: f32, form: &Form) -> bool {
        let Some(target) = drag.points.iter().find(|h| h.joint == joint) else {
            return false;
        };
        let limb = drag.points.iter().filter(|h| h.spline == target.spline);
        let mut all: Vec<f32> = limb.map(|h| h.solid).collect();
        let first = first_solid(&all, target.index);
        all[first..].fill(solid.clamp(0.0, 1.0));
        let number = |number: f32| Num::from(rounded(number)).to_string();
        let is_same = all.iter().all(|one| *one == all[0]);
        let list = match is_same {
            true => number(all[0]),
            false => {
                let all: Vec<_> = all.iter().map(|one| number(*one)).collect();
                format!("[{}]", all.join(", "))
            }
        };
        let mut lines = vec![("solid", list)];
        let (old, plain) = (target.form, Form::default());
        // Only what is not as usual goes in the file, unless there is something to undo.
        let mut say = |name, new: f32, old: f32, plain: f32| {
            if new != plain || old != plain {
                lines.push((name, number(new)));
            }
        };
        say("sharp", form.sharp, old.sharp, plain.sharp);
        say("full", form.full, old.full, plain.full);
        say("width", form.width, old.width, plain.width);
        say("hollow", form.hollow, old.hollow, plain.hollow);
        say("cover", form.cover, old.cover, plain.cover);
        say("bulge", form.bulge, old.bulge, plain.bulge);
        say("seat", form.seat, old.seat, plain.seat);
        say("ridges", form.ridges, old.ridges, plain.ridges);
        say("rings", form.rings, old.rings, plain.rings);
        say("fade", form.fade, old.fade, plain.fade);
        say("mottle", form.mottle, old.mottle, plain.mottle);
        say("shine", form.shine, old.shine, plain.shine);
        if form.hook != plain.hook || old.hook != plain.hook {
            lines.push(("hook", tuple(form.hook)));
        }
        for (name, new, old, plain) in [
            ("color", form.color, old.color, plain.color),
            ("tip_color", form.tip_color, old.tip_color, plain.tip_color),
            (
                "seat_color",
                form.seat_color,
                old.seat_color,
                plain.seat_color,
            ),
        ] {
            if new != plain || old != plain {
                lines.push((name, hex(new)));
            }
        }
        let (kind, limb) = (target.kind.clone(), target.spline.clone());
        if !self.write_lines(&kind, &limb, Some(lines)) {
            return false;
        }
        // Something later in the file, or a formula, can have the last word.
        let points = self.body().points.clone();
        let now = points.iter().find(|h| h.joint == joint);
        now.is_some_and(|now| {
            (now.solid - all[target.index]).abs() < 2e-3
                && (now.form.sharp - form.sharp).abs() < 2e-3
                && now.form.hook.distance(form.hook) < 1e-2
        })
    }

    /// Makes the whole creature bonier or plumper, from -1 to 1. Call this for every move
    /// of the pointer, as with [`drag`](Self::drag).
    ///
    /// Returns false, and leaves the creature as it was, if something in it keeps that
    /// from changing.
    pub fn set_fat(&mut self, fat: f32) -> bool {
        self.set_flesh("amount", fat, Armature::fat)
    }

    /// Makes all of its flesh looser or firmer, from 0 to 1. Works like
    /// [`set_fat`](Self::set_fat).
    pub fn set_jiggle(&mut self, jiggle: f32) -> bool {
        self.set_flesh("jiggle", jiggle, Armature::jiggle)
    }

    /// Pulls its skin tight over what is inside, from 0 to 1. Works like
    /// [`set_fat`](Self::set_fat).
    pub fn set_tight(&mut self, tight: f32) -> bool {
        self.set_flesh("tight", tight, Armature::tight)
    }

    /// Makes its flesh give way more or less where it meets the floor, from 0 to 1. Works like
    /// [`set_fat`](Self::set_fat).
    pub fn set_squish(&mut self, squish: f32) -> bool {
        self.set_flesh("squish", squish, Armature::squish)
    }

    fn set_flesh(&mut self, property: &str, to: f32, read: impl Fn(&Armature) -> f32) -> bool {
        let value = Num::from((f64::from(to) * 1e3).round() / 1e3).to_string();
        let written = self.set_lines("layer", "fat", Some(vec![(property, value)]));
        let armature = self.build().armature;
        let changed = written && armature.is_some_and(|a| (read(&a) - to).abs() < 1e-3);
        if !changed && let Some(before) = self.drag.as_ref().map(|drag| drag.before.clone()) {
            self.set_tree(before);
        }
        changed
    }

    /// Makes one or more points of the same limb plumper or bonier than the whole creature.
    /// See [`Joint::fat`](flesh_kernel::Joint::fat). Works like
    /// [`set_fat`](Self::set_fat).
    pub fn set_fat_at(&mut self, spots: &[(String, f32)]) -> bool {
        let joints: Vec<_> = spots.iter().map(|(joint, _)| &**joint).collect();
        let drag = self.start(&format!("fat {}", joints.join(" ")));
        self.set_tree(drag.before.clone());
        let target = drag
            .points
            .iter()
            .find(|h| Some(&*h.joint) == joints.first().copied());
        let tree = target.and_then(|target| {
            let limb = drag.points.iter().filter(|h| h.spline == target.spline);
            let mut fats: Vec<f32> = limb.map(|h| h.fat).collect();
            for (joint, fat) in spots {
                let spot = drag.points.iter().find(|h| h.joint == *joint);
                let spot = spot.filter(|h| h.spline == target.spline)?;
                *fats.get_mut(spot.index)? = *fat;
            }
            self.with_list(&drag.before, target, "fat", &fats)
        });
        let changed = tree.is_some_and(|tree| {
            self.set_tree(tree);
            let points = self.body().points.clone();
            let is_there = |(joint, fat): &(String, f32)| {
                let now = points.iter().find(|h| h.joint == *joint);
                now.is_some_and(|now| (now.fat - fat).abs() < 1e-3)
            };
            spots.iter().all(is_there)
        });
        if !changed {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        changed
    }

    /// A file with a list of numbers written to a limb.
    fn with_list(
        &self,
        before: &Tree,
        limb: &Handle,
        property: &str,
        numbers: &[f32],
    ) -> Option<Tree> {
        let numbers = numbers.iter().map(|number| {
            let number = (f64::from(*number) * 1e3).round() / 1e3;
            Num::from(number).to_string()
        });
        let list = format!("[{}]", numbers.collect::<Vec<_>>().join(", "));
        self.with_line(before, limb, property, list)
    }

    /// A file with a property of a limb set to something.
    fn with_line(
        &self,
        before: &Tree,
        limb: &Handle,
        property: &str,
        value: String,
    ) -> Option<Tree> {
        let (kind, part) = (&limb.kind, &limb.spline);
        let edit = match own_block(before, &self.name, kind, part) {
            Some(block) => match last_line(block, property) {
                Some(line) if line.op() == Some(AssignOp::Set) => {
                    Edit::replace(line.value()?, value)?
                }
                _ => Edit::add_line(block.node(), &format!("{property} = {value}"))?,
            },
            None => {
                let view = creatures(before).find(|c| c.name() == Some(&self.name))?;
                Edit::add_primitive(view, kind, part, &[(property, &value)])?
            }
        };
        before.apply(vec![edit]).ok()
    }

    /// Pulls a new piece of limb out of the body, and returns the name of its joint.
    /// Call this for every move of the pointer, as with [`drag`](Self::drag). Each
    /// call replaces the piece from the one before.
    ///
    /// Returns `None`, and leaves the creature as it was, if nothing can grow there.
    pub fn grow(&mut self, shoot: &Shoot<'_>) -> Option<String> {
        let drag = self.start("");
        self.set_tree(drag.before.clone());
        let mut grown = None;
        if shoot.extend {
            grown = self.try_growth(&drag, shoot, self.extended(&drag, shoot));
        }
        if grown.is_none() {
            grown = self.try_growth(&drag, shoot, self.sprouted(&drag, shoot));
        }
        self.drag = Some(drag);
        grown
    }

    /// Keeps a growth if the new joint is where it should be and nothing else moved.
    fn try_growth(
        &mut self,
        drag: &Drag,
        shoot: &Shoot<'_>,
        growth: Option<(Tree, String)>,
    ) -> Option<String> {
        let (tree, joint) = growth?;
        self.set_tree(tree);
        let points = self.body().points.clone();
        let find = |joint: &str| points.iter().find(|h| h.joint == joint);
        let landed = find(&joint).is_some_and(|tip| {
            tip.position.distance(shoot.tip) < 1e-3 && (tip.radius - shoot.radii[1]).abs() < 1e-3
        });
        let intact = drag.points.iter().all(|old| {
            find(&old.joint).is_some_and(|new| {
                new.position.distance(old.position) < 1e-4 && (new.radius - old.radius).abs() < 1e-4
            })
        });
        if landed && intact {
            return Some(joint);
        }
        self.set_tree(drag.before.clone());
        None
    }

    /// Adds a point to the end of a limb that is written out in this file.
    fn extended(&self, drag: &Drag, shoot: &Shoot<'_>) -> Option<(Tree, String)> {
        let from = drag.points.iter().find(|h| h.joint == shoot.from)?;
        let part = &from.spline;
        let count = drag.points.iter().filter(|h| h.spline == *part).count();
        // Whatever sits on the tip should not slide out to the new one.
        let tip = format!("{part}.tip");
        let is_tip = |value: &str| {
            value
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
                .any(|word| word == tip)
        };
        let creature = self.creature();
        let values = creature.parts.iter().flat_map(|p| &p.properties);
        if values
            .flat_map(|p| &p.steps)
            .any(|(_, value)| is_tip(&value.node.text()))
        {
            return None;
        }

        let block = own_block(&drag.before, &self.name, &from.kind, part)?;
        let points = last_line(block, "points")?;
        let new = [shoot.through, &[(shoot.tip, shoot.radii[1])]].concat();
        let places = new.iter().map(|(at, _)| tuple(*at - from.offset));
        let places = places.collect::<Vec<_>>().join(", ");
        let mut edits = vec![append(points, count, &places)?];
        let each = |item: &str| vec![item; new.len()].join(", ");
        let radius = last_line(block, "radius")?;
        let radii = new.iter();
        let radii = radii.map(|(_, radius)| Num::from(rounded(*radius)).to_string());
        let radii = radii.collect::<Vec<_>>();
        edits.push(match radius.value()?.expr()? {
            Expr::List(_) => append(radius, count, &radii.join(", "))?,
            _ => {
                let old = radius.value()?.text();
                let mut all = vec![old; count];
                all.extend(radii);
                Edit::replace(radius.value()?, format!("[{}]", all.join(", ")))?
            }
        });
        // The new end is free, and lists that are too short leave the rest free as well.
        if let Some(line) = last_line(block, "turns")
            && let Some(Expr::List(items)) = line.value()?.expr()
            && items.len() == count
        {
            edits.push(append(line, count, &each("free"))?);
        }
        for shape in [
            "aspect",
            "pinch",
            "flatten",
            "tone",
            "crease",
            "wring",
            "fat",
            "loose",
            "solid",
            "core",
            "core_aspect",
            "bow",
            "bow_side",
        ] {
            if let Some(line) = last_line(block, shape)
                && let Some(Expr::List(items)) = line.value()?.expr()
                && items.len() > 1
            {
                let more = match shape {
                    "bow" | "bow_side" => "0".to_owned(),
                    _ => items.last()?.text().to_string(),
                };
                edits.push(append(line, count, &each(&more))?);
            }
        }
        // The new bone goes on as thick as the old end was all around.
        let old_end = (count - 1) as f64;
        let last = count - 1 + new.len();
        edits.extend(contours::respread(block, count, last, |at| {
            at.min(old_end)
        })?);
        let tree = drag.before.apply(edits).ok()?;
        Some((tree, format!("{part}.{last}")))
    }

    /// Adds a part to the file that starts a limb of its own.
    fn sprouted(&self, drag: &Drag, shoot: &Shoot<'_>) -> Option<(Tree, String)> {
        let name = self.fresh_name("limb", shoot.called)?;
        let [base, tip] = shoot.radii;
        let points = [&[(shoot.base, base)], shoot.through, &[(shoot.tip, tip)]].concat();
        let lines = self.limb_lines(shoot.from, shoot.toward, &points, shoot.softness)?;
        let lines: Vec<_> = lines.iter().map(|(name, text)| (*name, &**text)).collect();
        let view = creatures(&drag.before).find(|c| c.name() == Some(&self.name))?;
        let edit = Edit::add_primitive(view, "bone", &name, &lines)?;
        let tree = drag.before.apply(vec![edit]).ok()?;
        Some((tree, format!("{name}.{}", shoot.through.len() + 1)))
    }

    /// A new limb as it is written down, with how thick it is at each point.
    fn limb_lines(
        &self,
        from: &str,
        toward: Option<(&str, f32)>,
        points: &[(Vec3, f32)],
        softness: f32,
    ) -> Option<Vec<(&'static str, String)>> {
        let (parent, part, start) = self.socket(from, toward)?;
        let places = points.iter().map(|(at, _)| *at);
        let radii = points
            .iter()
            .map(|(_, r)| Num::from(rounded(*r)).to_string());
        let mut lines = vec![
            ("parent", parent),
            ("points", webs::offsets(places, start)),
            (
                "radius",
                format!("[{}]", radii.collect::<Vec<_>>().join(", ")),
            ),
            ("softness", Num::from(rounded(softness)).to_string()),
        ];
        // The same skin as what it grows out of.
        let creature = self.creature();
        let host = creature.parts.iter().find(|p| p.name == part)?;
        let skin = host.properties.iter().find(|p| p.name == "material");
        let skin = skin.and_then(|p| Some(p.steps.last()?.1.node.text()));
        lines.extend(skin.map(|skin| ("material", skin)));
        Some(lines)
    }

    /// A joint, or a place on the way to the next one, as it is written down. Also which
    /// limb that is on, and where it is at rest.
    fn socket<'a>(
        &self,
        from: &'a str,
        toward: Option<(&str, f32)>,
    ) -> Option<(String, &'a str, Vec3)> {
        let (part, mut at) = place(from)?;
        let armature = self.build().armature?;
        let position = |joint: &str| {
            let joint = armature.find(joint)?;
            Some(armature.joint_at_rest(joint).position)
        };
        let mut start = position(from)?;
        if let Some((next, t)) = toward {
            let (next_part, next_at) = place(next)?;
            let [here, there] = [armature.find(from)?, armature.find(next)?];
            start = armature.place_between(here, there, t);
            if next_part == part {
                at += (next_at - at) * f64::from(t);
            }
        }
        Some((format!("{part}.points[{}]", Num::from(at)), part, start))
    }

    /// Takes a joint off the creature with everything that grows from it. Parts that
    /// cannot be drawn yet go too if they hang off a limb that is gone. Finish with
    /// [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns false, and leaves the creature as it was, for the joint it all starts
    /// from, and for joints that it inherits, which its file cannot take away.
    pub fn delete(&mut self, joint: &str) -> bool {
        self.cancel();
        let drag = self.start("");
        let before = self.build().armature;
        let tree = self.without(&drag, joint);
        let mut deleted = false;
        if let Some((tree, kept)) = tree {
            self.set_tree(tree);
            self.tidy_strings(before.as_ref());
            let points = self.body().points.clone();
            deleted = points.len() == kept.len()
                && kept.iter().zip(&points).all(|(old, new)| {
                    old.joint == new.joint && old.position.distance(new.position) < 1e-4
                });
        }
        if !deleted {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        deleted
    }

    /// The file without a joint, and the points that should be left.
    fn without<'a>(&self, drag: &'a Drag, joint: &str) -> Option<(Tree, Vec<&'a Handle>)> {
        let target = drag.points.iter().find(|h| h.joint == joint)?;
        let root = &drag.points.first()?.spline;
        // How many points each part keeps, for those that lose any.
        let mut cut: HashMap<&str, usize> = HashMap::new();
        // One point is no limb, unless it is the ball that everything grows from.
        let keep = match target.index {
            1 if target.spline != *root => 0,
            index => index,
        };
        if keep == 0 && target.spline == *root {
            return None;
        }
        cut.insert(&target.spline, keep);

        let creature = self.creature();
        let count = |part: &str| drag.points.iter().filter(|h| h.spline == part).count();
        loop {
            let hanging = creature.parts.iter().find(|part| {
                let parent = part.properties.iter().find(|p| p.name == "parent");
                let Some(parent) = parent.and_then(|p| Some(p.steps.last()?.1.node.text())) else {
                    return false;
                };
                let host = parent.split(['.', '[']).next().unwrap_or_default();
                !cut.contains_key(part.name)
                    && match cut.get(host) {
                        None => false,
                        Some(0) => true,
                        // Something on the tip of a limb, such as a skull, moves to the
                        // new tip unless it is a limb itself.
                        Some(&keep) => {
                            (is_limb(part.kind) || has_outline(part))
                                && parent_place(&parent, count(host))
                                    .is_some_and(|at| at > (keep - 1) as f64)
                        }
                    }
            });
            let Some(part) = hanging else {
                break;
            };
            cut.insert(part.name, 0);
        }

        let view = creatures(&drag.before).find(|c| c.name() == Some(&self.name))?;
        let mut edits = Vec::new();
        for block in view.primitives() {
            let Some(&keep) = block.name().and_then(|name| cut.get(name)) else {
                continue;
            };
            if keep == 0 {
                edits.push(Edit::remove(block.node()));
                continue;
            }
            let count = count(block.name()?);
            if keep > 1 {
                edits.extend(contours::respread(block, count, keep - 1, |at| at)?);
            }
            for line in block.properties() {
                let target = line.target().map(|t| t.text());
                let per_point = [
                    "points",
                    "radius",
                    "aspect",
                    "pinch",
                    "flatten",
                    "tone",
                    "crease",
                    "wring",
                    "fat",
                    "loose",
                    "solid",
                    "turns",
                    "core",
                    "core_aspect",
                    "bow",
                    "bow_side",
                ];
                if target.as_deref().is_some_and(|t| per_point.contains(&t))
                    && let Some(Expr::List(items)) = line.value()?.expr()
                    && items.len() == count
                {
                    let list = line.value()?;
                    let end = items[keep - 1].span().end - list.span().start;
                    edits.push(Edit::replace(list, format!("{}]", &list.text()[..end]))?);
                }
                // Or the next joint to grow there would find the old muscle.
                let usual = match target.as_deref() {
                    Some("muscle") => Some("[0]"),
                    Some("bulge_at") => Some("[0.5]"),
                    _ => None,
                };
                if let Some(usual) = usual
                    && let Some(Expr::List(items)) = line.value()?.expr()
                    && items.len() >= keep
                {
                    let list = line.value()?;
                    let kept = match keep {
                        1 => usual.to_owned(),
                        _ => {
                            let end = items[keep - 2].span().end - list.span().start;
                            format!("{}]", &list.text()[..end])
                        }
                    };
                    edits.push(Edit::replace(list, kept)?);
                }
            }
        }
        let tree = drag.before.apply(edits).ok()?;
        let stays = |h: &&Handle| cut.get(&*h.spline).is_none_or(|keep| h.index < *keep);
        Some((tree, drag.points.iter().filter(stays).collect()))
    }

    /// Adds a plate or a rod, and returns its name. The one that it comes with only
    /// matters for how it starts. Finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if it cannot be there.
    pub fn add_plate(&mut self, plate: &Plate, called: Called<'_>) -> Option<String> {
        self.cancel();
        let drag = self.start("");
        let mut added = None;
        if let Some((tree, name)) = self.with_plate(&drag, plate, called) {
            self.set_tree(tree);
            if self.plate(&name).is_some() {
                added = Some(name);
            } else {
                self.set_tree(drag.before.clone());
            }
        }
        self.drag = Some(drag);
        added
    }

    fn with_plate(&self, drag: &Drag, plate: &Plate, called: Called<'_>) -> Option<(Tree, String)> {
        let field = self.build().armature?.compile().ok()?;
        let kind = if plate.is_rod { "rod" } else { "plate" };
        let name = self.fresh_name(kind, called)?;
        let edit = self.plate_edit(&field, drag, plate, &name)?;
        Some((drag.before.apply(vec![edit]).ok()?, name))
    }

    /// Writes a new plate into the file as it was when the drag started.
    fn plate_edit(&self, field: &Field, drag: &Drag, plate: &Plate, name: &str) -> Option<Edit> {
        let (parent, along, length) = self.seat_on(field, drag, &plate.home, plate.along)?;
        let plate = plate.clone().reseated(along, length);
        let kind = if plate.is_rod { "rod" } else { "plate" };
        let [
            thickness,
            depth,
            stretch,
            raw,
            swell,
            loose,
            dome,
            ride,
            sink,
            shine,
        ] = plate_numbers(&plate).map(|n| n.to_string());
        let color = hex(plate.color);
        let outline = corners(&plate.outline);
        let sharp = indexes(&plate.sharp);
        let holes = indexes(&plate.holes);
        let lift = tuple(plate.lift);
        let mut lines = vec![
            ("parent", &*parent),
            ("outline", &*outline),
            ("thickness", &*thickness),
            ("depth", &*depth),
            ("stretch", &*stretch),
            ("raw", &*raw),
            ("swell", &*swell),
            ("loose", &*loose),
        ];
        // Most have none of these.
        if plate.dome != 0.0 {
            lines.push(("dome", &*dome));
        }
        if plate.ride.is_some() {
            lines.push(("ride", &*ride));
        }
        if plate.sink != 0.0 {
            lines.push(("sink", &*sink));
        }
        if !plate.sharp.is_empty() {
            lines.push(("sharp", &*sharp));
        }
        if !plate.holes.is_empty() {
            lines.push(("holes", &*holes));
        }
        if plate.lift != Vec3::ZERO {
            lines.push(("lift", &*lift));
        }
        if plate.color != flesh_kernel::Stuff::Plate.shown() {
            lines.push(("color", &*color));
        }
        if plate.shine != 0.0 {
            lines.push(("shine", &*shine));
        }
        let view = creatures(&drag.before).find(|c| c.name() == Some(&self.name))?;
        Edit::add_primitive(view, kind, name, &lines)
    }

    /// A place on a bone as it is written down, how far along the bone that is, and how
    /// long the bone is.
    fn seat(&self, drag: &Drag, home: &str, along: f32) -> Option<(String, f32, f32)> {
        let field = self.build().armature?.compile().ok()?;
        self.seat_on(&field, drag, home, along)
    }

    /// The same for one who has the resting flesh already.
    fn seat_on(
        &self,
        field: &Field,
        drag: &Drag,
        home: &str,
        along: f32,
    ) -> Option<(String, f32, f32)> {
        let (limb, end) = place(home)?;
        let length = field.part(home).map_or(0.0, |part| part.rest.length());
        let (at, along) = if end == 0.0 {
            // This bone joins its limb to the body, and only its end has a number.
            (0.0, 1.0)
        } else {
            let creature = self.creature();
            let host = creature.parts.iter().find(|part| part.name == limb)?;
            let at = place_on_limb(&drag.points, limb, host.kind, end, along);
            (at, along)
        };
        let at = Num::from((at * 1e5).round() / 1e5);
        Some((format!("{limb}.points[{at}]"), along, length))
    }

    fn plate(&self, name: &str) -> Option<Plate> {
        let armature = self.build().armature?;
        let plates = armature.plates();
        plates.iter().find(|plate| &*plate.name == name).cloned()
    }

    /// Changes the numbers of a plate to those of `plate`, which
    /// has the same name. Call this for every move of the pointer, as with
    /// [`drag`](Self::drag). Returns false if there is no such plate.
    pub fn set_plate(&mut self, plate: &Plate) -> bool {
        self.set_plates(std::slice::from_ref(plate))
    }

    /// The same for several at once, which has to be the same ones for the whole drag.
    pub fn set_plates(&mut self, plates: &[Plate]) -> bool {
        let names: Vec<&str> = plates.iter().map(|plate| &*plate.name).collect();
        self.drag = Some(self.start(&names.join(" ")));
        let mut all = true;
        for plate in plates {
            let old = self.plate(&plate.name);
            let changed = old.and_then(|old| {
                let numbers = plate_numbers(plate).into_iter().zip(plate_numbers(&old));
                let named = [
                    "thickness",
                    "depth",
                    "stretch",
                    "raw",
                    "swell",
                    "loose",
                    "dome",
                    "ride",
                    "sink",
                    "shine",
                ]
                .into_iter()
                .zip(numbers);
                let changed = named.filter(|(_, (new, old))| new.value != old.value);
                let mut lines: Vec<_> = changed
                    .map(|(name, (new, _))| (name, new.to_string()))
                    .collect();
                if plate.sharp != old.sharp {
                    lines.push(("sharp", indexes(&plate.sharp)));
                }
                if plate.holes != old.holes {
                    lines.push(("holes", indexes(&plate.holes)));
                }
                if plate.lift.distance(old.lift) > 1e-4 {
                    lines.push(("lift", tuple(plate.lift)));
                }
                if plate.color != old.color {
                    lines.push(("color", hex(plate.color)));
                }
                let place = |plate: &Plate| (plate.home.clone(), plate.along);
                if place(plate) != place(&old) || plate.outline != old.outline {
                    let drag = self.drag.as_ref()?;
                    let (parent, along, length) = self.seat(drag, &plate.home, plate.along)?;
                    let outline = plate.clone().reseated(along, length).outline;
                    lines.push(("parent", parent));
                    lines.push(("outline", corners(&outline)));
                }
                Some(lines)
            });
            let kind = if plate.is_rod { "rod" } else { "plate" };
            all &= self.write_lines(kind, &plate.name, changed);
        }
        all
    }

    /// Sets properties of a part as a move in a drag. `None` for a part that does not
    /// exist.
    fn set_lines(&mut self, kind: &str, name: &str, lines: Option<Vec<(&str, String)>>) -> bool {
        self.drag = Some(self.start(name));
        self.write_lines(kind, name, lines)
    }

    fn write_lines(&mut self, kind: &str, name: &str, lines: Option<Vec<(&str, String)>>) -> bool {
        let mut tree = self.tree().clone();
        for (property, value) in lines.iter().flatten() {
            let edit = match own_block(&tree, &self.name, kind, name) {
                Some(block) => Edit::set_property(block.node(), property, value),
                // It comes from a base. Only what is different goes in this file.
                None => creatures(&tree)
                    .find(|c| c.name() == Some(&self.name))
                    .and_then(|view| Edit::add_primitive(view, kind, name, &[(property, value)])),
            };
            let Some(changed) = edit.and_then(|edit| tree.apply(vec![edit]).ok()) else {
                return false;
            };
            tree = changed;
        }
        self.set_tree(tree);
        lines.is_some()
    }

    /// Strings a muscle between two bones, and returns its name. The one that it comes
    /// with does not matter. Finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if it cannot be there.
    pub fn add_strap(&mut self, strap: &Strap, called: Called<'_>) -> Option<String> {
        self.cancel();
        let name = self.fresh_name("muscle", called)?;
        let drag = self.start("");
        let lines = self.strap_lines(&drag, strap);
        let tree = lines.and_then(|lines| {
            let lines: Vec<_> = lines.iter().map(|(name, text)| (*name, &**text)).collect();
            let view = creatures(&drag.before).find(|c| c.name() == Some(&self.name))?;
            let edit = Edit::add_primitive(view, "muscle", &name, &lines)?;
            drag.before.apply(vec![edit]).ok()
        });
        let mut added = false;
        if let Some(tree) = tree {
            self.set_tree(tree);
            added = self.strap(&name).is_some();
            if !added {
                self.set_tree(drag.before.clone());
            }
        }
        self.drag = Some(drag);
        added.then_some(name)
    }

    /// Melts two limbs together wherever they meet, or lets them come apart again. See
    /// [`Armature::fuses`]. Finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel).
    ///
    /// Returns false, and leaves the creature as it was, if a base has them fused.
    pub fn set_fused(&mut self, a: &str, b: &str, is_fused: bool) -> bool {
        self.set_paired("fuse", [a, b], is_fused)
    }

    /// Ties the ends of two limbs together, or lets them go. See [`Armature::bonds`]. The
    /// rest is as for [`set_fused`](Self::set_fused).
    pub fn set_bonded(&mut self, a: &str, b: &str, is_bonded: bool) -> bool {
        self.set_paired("bond", [a, b], is_bonded)
    }

    fn set_paired(&mut self, kind: &str, [a, b]: [&str; 2], is_paired: bool) -> bool {
        self.cancel();
        let drag = self.start("");
        let is_done = |document: &Self| {
            let armature = document.build().armature;
            armature.is_some_and(|armature| {
                let is_now = match kind {
                    "fuse" => armature.is_fused(a, b),
                    _ => armature.is_bonded(a, b),
                };
                is_now == is_paired
            })
        };
        let edits = || {
            let view = creatures(&drag.before).find(|c| c.name() == Some(&self.name))?;
            if is_paired {
                let name = self.fresh_name(kind, Called::Alone)?;
                let parts = format!("[{a}, {b}]");
                return Some(vec![Edit::add_primitive(
                    view,
                    kind,
                    &name,
                    &[("parts", &parts)],
                )?]);
            }
            let (mut edits, mut taken) = (Vec::new(), Vec::new());
            for block in view.primitives().filter(|b| b.kind() == Some(kind)) {
                let limbs = paired_by(block);
                if ![a, b].iter().all(|limb| limbs.iter().any(|l| l == limb)) {
                    continue;
                }
                // The others stay paired with both.
                let without = |out: &str| {
                    let kept = limbs.iter().filter(|limb| *limb != out);
                    let kept: Vec<_> = kept.map(String::as_str).collect();
                    format!("[{}]", kept.join(", "))
                };
                if limbs.len() < 3 {
                    edits.push(Edit::remove(block.node()));
                    continue;
                }
                edits.push(Edit::set_property(block.node(), "parts", without(a))?);
                let name = self.fresh_name_besides(kind, Called::Alone, &taken)?;
                let parts = without(b);
                edits.push(Edit::add_primitive(
                    view,
                    kind,
                    &name,
                    &[("parts", &parts)],
                )?);
                taken.push(name);
            }
            Some(edits)
        };
        let mut done = is_done(self);
        if !done {
            let tree = edits().and_then(|edits| drag.before.apply(edits).ok());
            if let Some(tree) = tree {
                self.set_tree(tree);
                done = is_done(self);
            }
            if !done {
                self.set_tree(drag.before.clone());
            }
        }
        self.drag = Some(drag);
        done
    }

    fn strap(&self, name: &str) -> Option<Strap> {
        let armature = self.build().armature?;
        let mut straps = armature.straps().iter();
        straps.find(|strap| &*strap.name == name).cloned()
    }

    /// Changes the ends and the shape of a muscle to those of `strap`, which has the same
    /// name. Call this for every move of the pointer, as with [`drag`](Self::drag).
    /// Returns false if there is no such muscle.
    pub fn set_strap(&mut self, strap: &Strap) -> bool {
        let drag = self.start(&strap.name);
        let lines = self.strap(&strap.name).and_then(|old| {
            let old = self.strap_lines(&drag, &old)?;
            let mut new = self.strap_lines(&drag, strap)?;
            for (property, usual) in [
                ("soft", "0"),
                ("taut", "0"),
                ("deep", "0"),
                ("free", "0"),
                ("wide", "[1, 1]"),
                ("bends", "[]"),
                ("blocks", "1"),
                ("layer", "1"),
            ] {
                let is_in = |lines: &[(&str, _)]| lines.iter().any(|(name, _)| *name == property);
                if is_in(&old) && !is_in(&new) {
                    new.push((property, usual.to_owned()));
                }
            }
            Some(new.into_iter().filter(|line| !old.contains(line)).collect())
        });
        self.drag = Some(drag);
        self.set_lines("muscle", &strap.name, lines)
    }

    /// A muscle as it is written down.
    fn strap_lines(&self, drag: &Drag, strap: &Strap) -> Option<Vec<(&'static str, String)>> {
        let end = |root: &Root| {
            let (at, along, length) = self.seat(drag, &root.home, root.along)?;
            Some((at, tuple(root.clone().reseated(along, length).offset)))
        };
        let [from, to] = &strap.ends;
        let ((from, from_offset), (to, to_offset)) = (end(from)?, end(to)?);
        let bulge = |bulge: &Bulge| {
            let [at, radius] = [to_nearest(bulge.at, 1e3), to_nearest(bulge.radius, 1e5)];
            format!("({at}, {radius})")
        };
        let bulges: Vec<_> = strap.bulges.iter().map(bulge).collect();
        let mut lines = vec![
            ("from", from),
            ("from_offset", from_offset),
            ("to", to),
            ("to_offset", to_offset),
            ("thickness", to_nearest(strap.thickness, 1e5)),
            ("shape", format!("[{}]", bulges.join(", "))),
            ("flat", to_nearest(strap.flat, 1e2)),
            ("tone", to_nearest(strap.tone, 1e2)),
        ];
        // Most have none of these.
        if strap.soft > 0.0 {
            lines.push(("soft", to_nearest(strap.soft, 1e2)));
        }
        if strap.taut > 0.0 {
            lines.push(("taut", to_nearest(strap.taut, 1e2)));
        }
        if strap.deep > 0.0 {
            lines.push(("deep", to_nearest(strap.deep, 1e2)));
        }
        if strap.free > 0.0 {
            lines.push(("free", to_nearest(strap.free, 1e2)));
        }
        if !strap.bends.is_empty() {
            let bend = |bend: &Bend| {
                let [at, aside] = [bend.at, bend.aside].map(|number| to_nearest(number, 1e3));
                format!("({at}, {aside})")
            };
            let bends: Vec<_> = strap.bends.iter().map(bend).collect();
            lines.push(("bends", format!("[{}]", bends.join(", "))));
        }
        if strap.wide != [1.0; 2] {
            let [start, end] = strap.wide.map(|wide| to_nearest(wide, 1e2));
            lines.push(("wide", format!("[{start}, {end}]")));
        }
        for (property, count) in [("blocks", strap.blocks), ("layer", strap.layer)] {
            if count > 1 {
                lines.push((property, count.to_string()));
            }
        }
        if let Some(group) = &strap.group {
            lines.push(("group", group.to_string()));
        }
        Some(lines)
    }

    /// Takes a muscle that is strung between bones off the creature. Finish with
    /// [`release`](Self::release) or [`cancel`](Self::cancel). Returns false for one
    /// that it inherits.
    pub fn delete_strap(&mut self, name: &str) -> bool {
        self.remove_part(name) && self.strap(name).is_none()
    }

    /// Ties a string to its plates, and returns its name. The one that it comes with does
    /// not matter. If it listens to a beat that is not there yet, pass that too. Finish
    /// with [`release`](Self::release) or [`cancel`](Self::cancel).
    ///
    /// Returns `None`, and leaves the creature as it was, if the ends cannot be tied.
    /// See [`Armature::add_tie`].
    pub fn add_tie(
        &mut self,
        tie: &Tie,
        beat: Option<&Beat>,
        called: Called<'_>,
    ) -> Option<String> {
        self.cancel();
        let name = self.fresh_name("string", called)?;
        let from = match place(&tie.from) {
            Some((limb, at)) => format!("{limb}.points[{}]", Num::from(at)),
            None => tie.from.to_string(),
        };
        let mut string = vec![("from", from), ("to", names(&tie.to))];
        string.extend(self.tie_lines(tie, beat.is_some()));
        let mut blocks = vec![("string", &*name, string)];
        if let Some(beat) = beat {
            blocks.push(("beat", &beat.name, beat_lines(beat)));
        }
        let drag = self.start("");
        let mut tree = Some(drag.before.clone());
        for (kind, name, lines) in blocks {
            let lines: Vec<_> = lines.iter().map(|(name, text)| (*name, &**text)).collect();
            tree = tree.and_then(|tree| {
                let view = creatures(&tree).find(|c| c.name() == Some(&self.name))?;
                let edit = Edit::add_primitive(view, kind, name, &lines)?;
                tree.apply(vec![edit]).ok()
            });
        }
        let mut added = false;
        if let Some(tree) = tree {
            self.set_tree(tree);
            added = self.tie(&name).is_some();
            if !added {
                self.set_tree(drag.before.clone());
            }
        }
        self.drag = Some(drag);
        added.then_some(name)
    }

    fn tie(&self, name: &str) -> Option<Tie> {
        let armature = self.build().armature?;
        let ties = armature.ties();
        ties.iter().find(|tie| &*tie.name == name).cloned()
    }

    /// Changes how a string pulls and what it was shown. Call this for every move of
    /// the pointer, as with [`drag`](Self::drag). Returns false if there is no such
    /// string.
    pub fn set_tie(&mut self, tie: &Tie) -> bool {
        let lines = self.tie(&tie.name).map(|old| {
            let old = self.tie_lines(&old, false);
            let new = self.tie_lines(tie, false).into_iter();
            new.filter(|line| !old.contains(line)).collect()
        });
        self.set_lines("string", &tie.name, lines)
    }

    /// Changes how a beat goes, in the same way.
    pub fn set_beat(&mut self, beat: &Beat) -> bool {
        let armature = self.build().armature;
        let beats = armature.as_ref().map_or(&[][..], Armature::beats);
        let old = beats.iter().find(|old| old.name == beat.name);
        let lines = old.map(|old| {
            let old = beat_lines(old);
            let new = beat_lines(beat).into_iter();
            new.filter(|line| !old.contains(line)).collect()
        });
        self.set_lines("beat", &beat.name, lines)
    }

    /// How a string pulls and what it was shown, as it is written down. Angles are in
    /// degrees.
    fn tie_lines(&self, tie: &Tie, is_new_beat: bool) -> Vec<(&'static str, String)> {
        let triple = |v: Vec3, per_unit: f64| {
            let [x, y, z] = v.to_array().map(|x| to_nearest(x, per_unit));
            format!("({x}, {y}, {z})")
        };
        let mut lines = vec![("pull", to_nearest(tie.pull, 1e2))];
        if tie.ripple > 0.0 {
            lines.push(("ripple", to_nearest(tie.ripple, 1e2)));
        }
        if let Some(lesson) = tie.lesson {
            let degrees = 1f32.to_degrees();
            let armature = self.build().armature;
            let beats = armature.as_ref().map_or(&[][..], Armature::beats);
            let is_beat = is_new_beat || beats.iter().any(|beat| beat.name == tie.from);
            let when = if is_beat { 1.0 } else { degrees };
            lines.extend([
                ("when", triple(lesson.when * when, 1e1)),
                ("slide", triple(lesson.shift.slide, 1e4)),
                ("turn", triple(lesson.shift.turn * degrees, 1e1)),
                ("rise", to_nearest(lesson.shift.rise, 1e2)),
                ("swell", to_nearest(lesson.shift.swell, 1e2)),
            ]);
        }
        lines
    }

    /// Cuts a string, with its beat if nothing else listens to that. Finish with
    /// [`release`](Self::release) or [`cancel`](Self::cancel). Returns false for one
    /// that the creature inherits.
    pub fn delete_tie(&mut self, name: &str) -> bool {
        let before = self.build().armature;
        let is_gone = self.remove_part(name) && self.tie(name).is_none();
        self.tidy_strings(before.as_ref());
        is_gone
    }

    /// Takes a plate out of the creature. Finish with [`release`](Self::release) or
    /// [`cancel`](Self::cancel). Returns false for one that it inherits.
    pub fn delete_plate(&mut self, name: &str) -> bool {
        let before = self.build().armature;
        let is_gone = self.remove_part(name) && self.plate(name).is_none();
        self.tidy_strings(before.as_ref());
        is_gone
    }

    /// Takes a part out of this file, as a drag that can still be cancelled.
    fn remove_part(&mut self, name: &str) -> bool {
        self.cancel();
        let drag = self.start("");
        let view = creatures(&drag.before).find(|c| c.name() == Some(&self.name));
        let blocks: Vec<_> = view.iter().flat_map(|view| view.primitives()).collect();
        let going = blocks.iter().filter(|block| block.name() == Some(name));
        let edits = going.map(|block| Edit::remove(block.node())).collect();
        let tree = drag.before.apply(edits).ok();
        self.drag = Some(drag);
        tree.map(|tree| self.set_tree(tree)).is_some()
    }

    /// Clears up strings and muscles that have just lost an end, and beats that nothing
    /// listens to anymore. `before` is the body from before that. What did nothing already is left
    /// alone.
    fn tidy_strings(&mut self, before: Option<&Armature>) {
        let after = self.build().armature;
        let (Some(before), Some(after)) = (before, after) else {
            return;
        };
        let view = creatures(self.tree()).find(|c| c.name() == Some(&self.name));
        let blocks: Vec<_> = view.iter().flat_map(|view| view.primitives()).collect();
        let block = |kind: &str, name: &str| {
            let is_it = |b: &&Primitive<'_>| b.kind() == Some(kind) && b.name() == Some(name);
            blocks.iter().find(is_it).map(|block| block.node())
        };
        let mut edits = Vec::new();
        for tie in before.ties() {
            let left = after.ties().iter().find(|left| left.name == tie.name);
            edits.extend(block("string", &tie.name).and_then(|block| match left {
                None => Some(Edit::remove(block)),
                Some(left) if left.to != tie.to => Edit::set_property(block, "to", names(&left.to)),
                Some(_) => None,
            }));
        }
        for strap in before.straps() {
            if after.straps().iter().all(|left| left.name != strap.name) {
                edits.extend(block("muscle", &strap.name).map(Edit::remove));
            }
        }
        for eye in before.eyes() {
            if after.eyes().iter().all(|left| left.name != eye.name) {
                edits.extend(block("eye", &eye.name).map(Edit::remove));
            }
        }
        for sac in before.sacs() {
            if after.sacs().iter().all(|left| left.name != sac.name) {
                edits.extend(block("sac", &sac.name).map(Edit::remove));
            }
        }
        for tug in before.tugs() {
            if after.tugs().iter().all(|left| left.name != tug.name) {
                edits.extend(block("tug", &tug.name).map(Edit::remove));
            }
        }
        for head in before.heads() {
            if after.heads().iter().all(|left| left.name != head.name) {
                edits.extend(block("head", &head.name).map(Edit::remove));
            }
        }
        for web in before.webs() {
            if after.webs().iter().any(|left| left.name == web.name) {
                continue;
            }
            let Some(block) = block("tarp", &web.name) else {
                continue;
            };
            let sides = web.kept(before, &after).and_then(|web| {
                let lines = self.web_lines(&web)?.into_iter();
                let edits = lines.filter(|(name, _)| !matches!(*name, "thickness" | "hollow"));
                let edits = edits.map(|(name, text)| Edit::set_property(block, name, text));
                edits.collect::<Option<Vec<_>>>()
            });
            match sides {
                Some(sides) => edits.extend(sides),
                None => edits.push(Edit::remove(block)),
            }
        }
        for block in blocks.iter().filter(|b| b.kind().is_some_and(is_pairing)) {
            let limbs = paired_by(*block);
            if !limbs.iter().all(|limb| before.has_limb(limb)) {
                continue;
            }
            let kept: Vec<_> = limbs.iter().filter(|limb| after.has_limb(limb)).collect();
            if kept.len() < 2 {
                edits.push(Edit::remove(block.node()));
            } else if kept.len() < limbs.len() {
                let kept: Vec<_> = kept.into_iter().map(String::as_str).collect();
                let parts = format!("[{}]", kept.join(", "));
                edits.extend(Edit::set_property(block.node(), "parts", parts));
            }
        }
        for beat in before.beats() {
            let is_heard = |armature: &Armature| {
                let mut ties = armature.ties().iter();
                ties.any(|tie| tie.from == beat.name)
            };
            if is_heard(before) && !is_heard(&after) {
                edits.extend(block("beat", &beat.name).map(Edit::remove));
            }
        }
        if let Ok(tree) = self.tree().apply(edits) {
            self.set_tree(tree);
        }
    }

    /// Ends a drag as one step to undo.
    ///
    /// Returns whether the body changed by a hair: with a slider moved, the file rounds what
    /// is under it, and the body goes by the file from here on.
    pub fn release(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        self.tidy_sliders();
        let file = self.file_of(&drag.before, &drag.settled);
        let before = file.text();
        if before != self.text() {
            let layered = self.put_on_layer(&file);
            self.undo.push(before);
            self.redo.clear();
            if layered.is_some_and(|file| self.try_on_table(file)) {
                return true;
            }
            if !self.settled.is_empty() {
                let file = self.file();
                self.put_on_table(file);
                return true;
            }
        }
        false
    }

    /// Drops a drag and puts the joint back.
    pub fn cancel(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.set_tree(drag.before);
            self.settled = drag.settled;
        }
    }

    /// How many steps there are to undo.
    pub fn steps(&self) -> usize {
        self.undo.len()
    }

    /// Makes one step to undo of all since there were this many.
    pub fn as_one_step(&mut self, steps: usize) {
        self.undo.truncate(steps + 1);
    }

    /// Takes back the last finished drag. Returns false if there is none.
    pub fn undo(&mut self) -> bool {
        self.cancel();
        let Some(text) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.text());
        self.put_on_table(parse(&text).tree);
        true
    }

    /// What `redo` would bring back. Without it there is nothing, until it is put back.
    pub fn take_redo(&mut self) -> Vec<String> {
        std::mem::take(&mut self.redo)
    }

    pub fn put_redo(&mut self, redo: Vec<String>) {
        self.redo = redo;
    }

    /// Repeats the last drag that was undone. Returns false if there is none.
    pub fn redo(&mut self) -> bool {
        self.cancel();
        let Some(text) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.text());
        self.put_on_table(parse(&text).tree);
        true
    }

    /// Writes the file, unless another program has changed it. The scars and the pose stay
    /// as they were last saved.
    pub fn save(&mut self) -> Result<(), SaveError> {
        let older = older_file(&self.path);
        if let Some(read) = self.carve.older()
            && fs::read_to_string(&older).is_ok_and(|now| now != read)
        {
            return Err(SaveError::ChangedOnDisk(older));
        }
        let text = self.carve.after(&self.text());
        save_text(&self.path, &mut self.saved, text)?;
        if Arc::make_mut(&mut self.carve).is_saved() {
            self.merged = Some(older);
        }
        Ok(())
    }
}

fn to_nearest(x: f32, per_unit: f64) -> String {
    Num::from((f64::from(x) * per_unit).round() / per_unit).to_string()
}

/// The limbs that a `fuse` melts together, or a `bond` ties together.
fn paired_by(block: Primitive<'_>) -> Vec<String> {
    let parts = last_line(block, "parts").and_then(|line| line.value());
    let limbs = parts.map(across::parts_in).unwrap_or_default();
    limbs.iter().map(|limb| limb.text().to_owned()).collect()
}

/// The plates of a string, as they are written down.
fn names(plates: &[Arc<str>]) -> String {
    match plates {
        [plate] => plate.to_string(),
        _ => format!("[{}]", plates.join(", ")),
    }
}

fn beat_lines(beat: &Beat) -> Vec<(&'static str, String)> {
    vec![
        ("every", to_nearest(beat.every, 1e2)),
        ("nerves", to_nearest(beat.nerves, 1e2)),
    ]
}

/// A color as it is written down.
fn hex(color: Vec3) -> String {
    let color = color.clamp(Vec3::ZERO, Vec3::ONE) * 255.0;
    let [r, g, b] = color.to_array().map(|part| part.round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// The numbers of a plate as they are written down.
fn plate_numbers(plate: &Plate) -> [Num; 10] {
    [
        (plate.thickness, 1e5),
        (plate.depth, 1e2),
        (f32::from(u8::from(plate.stretches)), 1.0),
        (plate.raw, 1e2),
        (plate.swell, 1e2),
        (plate.loose, 1e2),
        (plate.dome, 1e2),
        (plate.ride.unwrap_or(-1.0), 1e2),
        (plate.sink, 1e2),
        (plate.shine, 1e2),
    ]
    .map(|(x, per_unit): (f32, f64)| Num::from((f64::from(x) * per_unit).round() / per_unit))
}

/// Writes a file, unless it no longer holds what was last `saved` there.
pub(crate) fn save_text(path: &Path, saved: &mut String, text: String) -> Result<(), SaveError> {
    let failed = |error| SaveError::Write(path.to_owned(), error);
    match fs::read_to_string(path) {
        Ok(disk) if disk == text => {}
        Ok(disk) if disk != *saved => {
            return Err(SaveError::ChangedOnDisk(path.to_owned()));
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(error)),
        _ => write_whole(path, &text).map_err(failed)?,
    }
    *saved = text;
    Ok(())
}

/// Replaces a file in one step, so a crash cannot leave half of it.
fn write_whole(path: &Path, text: &str) -> io::Result<()> {
    // Follow a link to the real file instead of replacing the link.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".saving");
    let draft = path.with_file_name(name);
    let written = fs::write(&draft, text).and_then(|()| {
        if let Ok(old) = fs::metadata(&path) {
            fs::set_permissions(&draft, old.permissions())?;
        }
        fs::rename(&draft, &path)
    });
    if written.is_err() {
        // The first error matters more than a leftover draft.
        let _ = fs::remove_file(&draft);
    }
    written
}

/// Edits a creature's points so that `handle` moves by about `by`.
fn pull(
    drag: &Drag,
    creature: &str,
    handle: &Handle,
    by: Vec3,
    goal: Vec3,
    limb: bool,
) -> Option<Tree> {
    let shifts = |spline: &str, by: &dyn Fn(usize) -> Vec3| -> Vec<Vec3> {
        let points = drag.points.iter().filter(|h| h.spline == spline);
        points.map(|h| by(h.index)).collect()
    };
    let along = shifts(&handle.spline, &|index| {
        let moves = index == handle.index || limb && index > handle.index;
        if moves { by } else { Vec3::ZERO }
    });
    let mut tree = shift(&drag.before, creature, handle, &along)?;
    if !limb {
        // Splines that grow from this point follow it. Only their roots should.
        let grown = |h: &&Handle| h.index == 0 && h.parent.as_ref() == Some(&handle.joint);
        for child in drag.points.iter().filter(grown) {
            let stay = shifts(&child.spline, &|i| if i == 0 { Vec3::ZERO } else { -goal });
            tree = shift(&tree, creature, child, &stay)?;
        }
    }
    Some(tree)
}

/// Moves the points of the limb that `handle` is on.
fn shift(tree: &Tree, creature: &str, handle: &Handle, by: &[Vec3]) -> Option<Tree> {
    let by: Vec<[f64; 3]> = by.iter().map(|v| v.to_array().map(f64::from)).collect();
    adjust(tree, creature, handle, "points", &by)
}

/// Adds to a property that has a value for each point of a limb, inside the
/// creature's own body. A value is one number or a tuple of several.
fn adjust<const N: usize>(
    tree: &Tree,
    creature: &str,
    handle: &Handle,
    property: &str,
    by: &[[f64; N]],
) -> Option<Tree> {
    // A tenth of a millimeter is plenty, and keeps the numbers short.
    let by: Vec<[f64; N]> = by
        .iter()
        .map(|v| v.map(|x| (x * 1e4).round() / 1e4))
        .collect();
    if by.iter().flatten().all(|d| *d == 0.0) {
        return Some(tree.clone());
    }
    let (kind, part) = (&handle.kind, &handle.spline);
    let Some(block) = own_block(tree, creature, kind, part) else {
        let view = creatures(tree).find(|c| c.name() == Some(creature))?;
        let tree = tree
            .apply(vec![Edit::add_primitive(view, kind, part, &[])?])
            .ok()?;
        let view = creatures(&tree).find(|c| c.name() == Some(creature))?;
        let block = view.primitives().last()?.node();
        return tree.apply(vec![offset_line(block, property, &by)?]).ok();
    };
    // One thickness for the whole limb has to become one for each point.
    if N == 1
        && let Some(line) = last_line(block, property)
        && line.op() == Some(AssignOp::Set)
        && let Some(value) = line.value()
        && !matches!(value.expr(), Some(Expr::List(_)))
    {
        let all = vec![value.text(); by.len()].join(", ");
        let tree = tree
            .apply(vec![Edit::replace(value, format!("[{all}]"))?])
            .ok()?;
        return adjust(&tree, creature, handle, property, &by);
    }
    // Change the numbers in place, or if they come from a base or from a formula,
    // add an adjustment.
    let edits = nudges(block, property, &by)
        .or_else(|| Some(vec![offset_line(block.node(), property, &by)?]))?;
    tree.apply(edits).ok()
}

/// What a creature is called whose file has this name.
fn word(name: &str) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let letters = name.chars().map(|c| if is_word(c) { c } else { '_' });
    let mut word: String = letters.collect();
    if !word.starts_with(|c: char| c.is_alphabetic() || c == '_') {
        word.insert(0, '_');
    }
    word
}

/// The last block for a part in the creature's own body.
fn own_block<'a>(tree: &'a Tree, creature: &str, kind: &str, part: &str) -> Option<Primitive<'a>> {
    let view = creatures(tree).find(|c| c.name() == Some(creature))?;
    view.primitives()
        .filter(|p| p.kind() == Some(kind) && p.name() == Some(part))
        .last()
}

/// The last line in a block that sets or adjusts a property.
fn last_line<'a>(block: Primitive<'a>, property: &str) -> Option<Assignment<'a>> {
    let is_it = |a: &Assignment<'_>| a.target().is_some_and(|t| t.text() == property);
    block.properties().filter(is_it).last()
}

/// Adds an item to a list that has one for each point and is written out in full.
fn append(line: Assignment<'_>, count: usize, item: &str) -> Option<Edit> {
    let list = line.value()?;
    let Some(Expr::List(items)) = list.expr() else {
        return None;
    };
    if items.len() != count || line.op()? != AssignOp::Set {
        return None;
    }
    let end = items.last()?.span().end - list.span().start;
    let text = list.text();
    let (head, tail) = text.split_at(end);
    Edit::replace(list, format!("{head}, {item}{tail}"))
}

/// To a tenth of a millimeter, like every number a drag leaves in the file.
fn rounded(x: f32) -> f64 {
    (f64::from(x) * 1e4).round() / 1e4
}

fn indexes(list: &[usize]) -> String {
    let list: Vec<_> = list.iter().map(usize::to_string).collect();
    format!("[{}]", list.join(", "))
}

fn corners(outline: &[Vec3]) -> String {
    let corners: Vec<_> = outline.iter().map(|corner| tuple(*corner)).collect();
    format!("[{}]", corners.join(", "))
}

pub(crate) fn tuple(v: Vec3) -> String {
    let [x, y, z] = v.to_array().map(|x| Num::from(rounded(x)));
    format!("({x}, {y}, {z})")
}

/// Edits to the last list of a property in a block, if it is written out in full.
fn nudges<const N: usize>(
    block: Primitive<'_>,
    property: &str,
    by: &[[f64; N]],
) -> Option<Vec<Edit>> {
    let line = last_line(block, property)?;
    if !matches!(line.op()?, AssignOp::Set | AssignOp::Add) {
        return None;
    }
    let Some(Expr::List(items)) = line.value()?.expr() else {
        return None;
    };
    if items.len() != by.len() {
        return None;
    }
    let mut edits = Vec::new();
    for (item, by) in items.into_iter().zip(by) {
        if by.iter().all(|by| *by == 0.0) {
            continue;
        }
        let numbers = match item.expr() {
            Some(Expr::Tuple(numbers)) if N > 1 => numbers,
            _ if N == 1 => vec![item],
            _ => return None,
        };
        for (number, &by) in numbers.into_iter().zip(by).filter(|(_, by)| **by != 0.0) {
            edits.push(Edit::nudge(number, by)?);
        }
    }
    Some(edits)
}

/// A line that adds to a property without knowing how it is worked out.
fn offset_line<const N: usize>(block: Node<'_>, property: &str, by: &[[f64; N]]) -> Option<Edit> {
    let item = |by: &[f64; N]| {
        let numbers = by.map(|x| Num::from(x).to_string()).join(", ");
        if N == 1 {
            numbers
        } else {
            format!("({numbers})")
        }
    };
    let items: Vec<_> = by.iter().map(item).collect();
    Edit::add_line(block, &format!("{property} += [{}]", items.join(", ")))
}

/// How all joints of a limb turn, as it is written down.
fn turns_text(turns: impl IntoIterator<Item = Turning>) -> String {
    let turns: Vec<_> = turns.into_iter().map(turning_text).collect();
    format!("[{}]", turns.join(", "))
}

/// The same for one joint.
fn turning_text(turning: Turning) -> String {
    let degrees = |angle: f32| {
        let angle = (f64::from(angle).to_degrees() * 10.0).round() / 10.0;
        match angle {
            0.0 => "0".to_owned(),
            _ => format!("{}deg", Num::from(angle)),
        }
    };
    let call = |name: &str, angles: &[f32], room: &[[f32; 2]]| {
        let angles = angles.iter().map(|angle| degrees(*angle));
        let room = room.iter().map(|[least, most]| match -least == *most {
            true => degrees(*most),
            false => format!("({}, {})", degrees(*least), degrees(*most)),
        });
        let all: Vec<_> = angles.chain(room).collect();
        format!("{name}({})", all.join(", "))
    };
    match turning {
        Turning::Free => "free".to_owned(),
        Turning::Locked => "lock".to_owned(),
        Turning::Hinge {
            way,
            range: [open, closed],
            give,
            twist,
            follows,
        } => match (give, twist) {
            ([0.0, 0.0], [0.0, 0.0]) => call("hinge", &[way, open, closed], &[]),
            _ => {
                let hinge = call("hinge", &[way, open, closed], &[give, twist]);
                if follows || twist == [0.0; 2] {
                    hinge
                } else {
                    format!("{}, 0)", &hinge[..hinge.len() - 1])
                }
            }
        },
        Turning::Cone {
            width,
            way,
            lean,
            twist,
        } => match (twist != Turning::even(Turning::FARTHEST), lean) {
            (true, _) => call("cone", &[width, way, lean], &[twist]),
            (false, 0.0) => call("cone", &[width], &[]),
            (false, _) => call("cone", &[width, way, lean], &[]),
        },
    }
}
