use crate::library::creatures;
use crate::{Body, Handle, Library, LoadError};
use flesh_kernel::Vec3;
use flesh_syntax::ast::{AssignOp, Assignment, Expr, Primitive};
use flesh_syntax::{Edit, Node, Num, Tree, parse};
use std::path::{Path, PathBuf};
use std::{error::Error, fmt, fs, io};

/// Dragged joints land this close to the pointer, in meters.
const TOLERANCE: f32 = 2e-4;

/// A creature open for editing, and the file it is saved in.
///
/// Edits only ever go into the creature's own file. Moving a part that it
/// inherits adds an adjustment to the creature and leaves the base alone, since
/// other creatures may share it.
pub struct Document {
    library: Library,
    name: String,
    sliders: Vec<(String, f64)>,
    path: PathBuf,
    /// What the file held when it was last read or written.
    saved: String,
    drag: Option<Drag>,
    /// Earlier and later versions of the file's text.
    undo: Vec<String>,
    redo: Vec<String>,
}

struct Drag {
    joint: String,
    /// The points before the drag.
    points: Vec<Handle>,
    /// The file before the drag. Every move starts over from here, so a long
    /// drag gathers no rounding errors.
    before: Tree,
}

/// Why the file was not written. The edit itself is kept, and the next save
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
        let mut library = Library::default();
        let name = library.open(path)?;
        library.creature(&name)?;
        Ok(Document {
            saved: library.files[0].1.text(),
            library,
            name,
            sliders: Vec::new(),
            path: path.to_owned(),
            drag: None,
            undo: Vec::new(),
            redo: Vec::new(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The names of the creature's sliders.
    pub fn sliders(&self) -> Vec<String> {
        let creature = self.creature();
        let names = creature.sliders().iter().map(|s| s.name().to_owned());
        names.collect()
    }

    /// Moves a slider without changing the file. Returns whether it exists.
    pub fn set_slider(&mut self, name: &str, value: f64) -> bool {
        let found = self.creature().set_slider(name, value);
        if found {
            self.sliders.retain(|(n, _)| n != name);
            self.sliders.push((name.to_owned(), value));
        }
        found
    }

    /// Works out the creature as it is now, in the middle of a drag or not.
    pub fn build(&self) -> Body {
        let mut creature = self.creature();
        for (name, value) in &self.sliders {
            creature.set_slider(name, *value);
        }
        creature.build()
    }

    fn creature(&self) -> crate::Creature<'_> {
        // Edits change values and never what a creature inherits.
        self.library
            .creature(&self.name)
            .expect("the creature was there when it was opened")
    }

    /// The file's text, with every edit so far.
    pub fn text(&self) -> String {
        self.tree().text()
    }

    /// The creature's own file is the first that the library read.
    fn tree(&self) -> &Tree {
        &self.library.files[0].1
    }

    fn set_tree(&mut self, tree: Tree) -> Tree {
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
        if self.drag.as_ref().is_some_and(|d| d.joint != joint) {
            self.cancel();
        }
        let drag = self.drag.take().unwrap_or_else(|| Drag {
            joint: joint.to_owned(),
            points: self.build().points,
            before: self.tree().clone(),
        });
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
            let points = self.build().points;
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
        if !moved {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        moved
    }

    /// Ends a drag as one step to undo, and saves the file.
    pub fn release(&mut self) -> Result<(), SaveError> {
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        let before = drag.before.text();
        if before == self.text() {
            return Ok(());
        }
        self.undo.push(before);
        self.redo.clear();
        self.save()
    }

    /// Drops a drag and puts the joint back.
    pub fn cancel(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.set_tree(drag.before);
        }
    }

    /// Takes back the last finished drag, and saves the file. Returns false if
    /// there is none.
    pub fn undo(&mut self) -> Result<bool, SaveError> {
        self.cancel();
        let Some(text) = self.undo.pop() else {
            return Ok(false);
        };
        let old = self.set_tree(parse(&text).tree);
        self.redo.push(old.text());
        self.save().map(|()| true)
    }

    /// Repeats the last drag that was undone, and saves the file. Returns false
    /// if there is none.
    pub fn redo(&mut self) -> Result<bool, SaveError> {
        self.cancel();
        let Some(text) = self.redo.pop() else {
            return Ok(false);
        };
        let old = self.set_tree(parse(&text).tree);
        self.undo.push(old.text());
        self.save().map(|()| true)
    }

    /// Writes the file, unless another program has changed it.
    pub fn save(&mut self) -> Result<(), SaveError> {
        let text = self.text();
        let failed = |error| SaveError::Write(self.path.clone(), error);
        match fs::read_to_string(&self.path) {
            Ok(disk) if disk == text => {}
            Ok(disk) if disk != self.saved => {
                return Err(SaveError::ChangedOnDisk(self.path.clone()));
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(error)),
            _ => write_whole(&self.path, &text).map_err(failed)?,
        }
        self.saved = text;
        Ok(())
    }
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
    let mut tree = shift(&drag.before, creature, &handle.spline, &along)?;
    if !limb {
        // Splines that grow from this point follow it. Only their roots should.
        let grown = |h: &&Handle| h.index == 0 && h.parent.as_ref() == Some(&handle.joint);
        for child in drag.points.iter().filter(grown) {
            let stay = shifts(&child.spline, &|i| if i == 0 { Vec3::ZERO } else { -goal });
            tree = shift(&tree, creature, &child.spline, &stay)?;
        }
    }
    Some(tree)
}

/// Moves a spline's points, inside the creature's own body.
fn shift(tree: &Tree, creature: &str, spline: &str, by: &[Vec3]) -> Option<Tree> {
    // A tenth of a millimeter is plenty, and keeps the numbers short.
    let by: Vec<[f64; 3]> = by
        .iter()
        .map(|v| v.to_array().map(|x| (f64::from(x) * 1e4).round() / 1e4))
        .collect();
    if by.iter().flatten().all(|d| *d == 0.0) {
        return Some(tree.clone());
    }
    let view = creatures(tree).find(|c| c.name() == Some(creature))?;
    let own = view
        .primitives()
        .filter(|p| p.kind() == Some("spline") && p.name() == Some(spline));
    let Some(block) = own.last() else {
        let tree = tree
            .apply(vec![Edit::add_primitive(view, "spline", spline, &[])?])
            .ok()?;
        let view = creatures(&tree).find(|c| c.name() == Some(creature))?;
        let block = view.primitives().last()?.node();
        return tree.apply(vec![offset_line(block, &by)?]).ok();
    };
    // Change the numbers in place, or if the points come from a base or from a
    // formula, add an adjustment.
    let edits = nudges(block, &by).or_else(|| Some(vec![offset_line(block.node(), &by)?]))?;
    tree.apply(edits).ok()
}

/// Edits to the last list of points in a block, if it is written out in full.
fn nudges(block: Primitive<'_>, by: &[[f64; 3]]) -> Option<Vec<Edit>> {
    let is_points = |a: &Assignment<'_>| a.target().is_some_and(|t| t.text() == "points");
    let points = block.properties().filter(is_points).last()?;
    if !matches!(points.op()?, AssignOp::Set | AssignOp::Add) {
        return None;
    }
    let Some(Expr::List(points)) = points.value()?.expr() else {
        return None;
    };
    if points.len() != by.len() {
        return None;
    }
    let mut edits = Vec::new();
    for (point, by) in points.into_iter().zip(by) {
        if *by == [0.0; 3] {
            continue;
        }
        let Some(Expr::Tuple(coordinates)) = point.expr() else {
            return None;
        };
        for (coordinate, &by) in coordinates
            .into_iter()
            .zip(by)
            .filter(|(_, by)| **by != 0.0)
        {
            edits.push(Edit::nudge(coordinate, by)?);
        }
    }
    Some(edits)
}

/// A line that moves points without knowing how they are worked out.
fn offset_line(block: Node<'_>, by: &[[f64; 3]]) -> Option<Edit> {
    let point = |by: &[f64; 3]| {
        let [x, y, z] = by.map(Num::from);
        format!("({x}, {y}, {z})")
    };
    let points: Vec<_> = by.iter().map(point).collect();
    Edit::add_line(block, &format!("points += [{}]", points.join(", ")))
}
