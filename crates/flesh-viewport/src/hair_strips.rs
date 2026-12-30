//! Hair and feathers as flat strips with a picture on them, for files.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use flesh_kernel::{Armature, Field, Mat3, Quat, Scar, Vec2, Vec3};
use flesh_mesh::{Hold, Strand, StripBone, StripMesh, Strips, Texture, Undercoat};
use rayon::prelude::*;

use crate::{
    hair::Lock,
    hair_picture::{Group, Place, THICKEST, Tile, paint},
    studio::{held_by, hung_feathers, laid},
};

/// How many quads all hair gets in each version, from the finest to the lightest. A thick coat
/// gets more, see [`grown`].
pub const BUDGETS: [usize; 3] = [15_000, 6_000, 2_000];
/// With more locks than this the budgets grow along, up to so many times.
const COAT: f32 = 10_000.0;
const MOST_GROWTH: f32 = 4.0;
/// How far from the middle of a strip the locks in it can be in each version, in thicknesses of
/// one, and how much of the way out they need to have in common.
const REACH: [f32; 3] = [2.5, 3.5, 5.0];
const ALIKE: [f32; 3] = [0.85, 0.75, 0.6];
/// Locks with fewer strands than this are single hairs. They don't share a strip.
const SINGLE: f32 = 4.0;
/// How many of them are left in each version, if they don't get more than a part of the budget.
/// Those that are get wider for it, but not by more than that.
const LEFT: [f32; 3] = [1.0, 0.5, 0.25];
const MOST_SINGLE: f32 = 0.35;
const WIDER: f32 = 2.0;
/// Locks that are at least so much fur, with so many strands, color the skin under them.
const FURRY: f32 = 0.5;
const DENSE: f32 = 10.0;
/// The sine of how far from upright hair has to be for its strips to lie flat.
const FLAT: f32 = 0.4;
/// How far strips of fur turn around the way they go, and how far up or down they start, in
/// lengths of their own.
const TILTED: f32 = 0.2;
const SHIFTED: f32 = 0.08;
/// The pieces of a lock that color the skin under them.
const HALF: usize = 7;
/// How many quads each feather is long in each of them.
const FEATHER_STEPS: [usize; 3] = [6, 3, 1];
/// How many feathers go with one bone.
const PANEL: usize = 3;
/// The most kinds of hair that get a picture of their own, and the same for feathers.
const KINDS: usize = 12;
/// The same for single hairs.
const SINGLE_KINDS: usize = 8;
/// How often the kinds move to the middle of what is like them.
const CENTERED: usize = 4;
/// How far a lock turns before it takes one more quad.
const BEND: f32 = 0.35;
const MOST_STEPS: usize = 12;
/// The most strips through one lock.
const CROSSED: usize = 3;
/// A feather looser than this gets a second strip across.
const LOOSE: f32 = 0.45;

/// Everything on a creature that is hair or feathers.
#[derive(Clone, Debug, Default)]
pub struct Growth {
    pub strips: Vec<Strips>,
    /// What all of them show, in one set.
    pub pictures: Vec<Texture>,
    /// What color it gives the skin that it hides.
    pub under: Undercoat,
}

/// A lock with what it is on.
struct Rooted<'a> {
    lock: Lock,
    root: Vec3,
    /// Away from the body.
    out: Vec3,
    bone: &'a str,
    /// Which of the [`Parts`] it grows on, if it is one of those.
    part: Option<usize>,
}

/// Some feathers next to each other that move as one.
struct PanelOf {
    bone: StripBone,
    feathers: Vec<Lock>,
}

/// What the budgets are for so many locks. A coat of fur would look like leaves otherwise.
fn grown(budgets: [usize; 3], locks: usize) -> [usize; 3] {
    let more = (locks as f32 / COAT).clamp(1.0, MOST_GROWTH);
    budgets.map(|budget| (budget as f32 * more) as usize)
}

/// Turns all hair and feathers into strips. `flesh` is the creature at rest. There is a version
/// for each of the `budgets`, which grow for a thick coat, and `side` is how many pixels the pictures have along each side.
pub fn strips(
    armature: &Armature,
    flesh: &Field,
    strokes: &[Vec<Scar>],
    budgets: [usize; 3],
    side: usize,
) -> Growth {
    let parts = Parts::new(armature, strokes);
    let all: Vec<_> = strokes
        .iter()
        .enumerate()
        .flat_map(|(i, stroke)| stroke.iter().enumerate().map(move |(j, scar)| (i, j, scar)))
        .collect();
    let locks: Vec<_> = all
        .par_iter()
        .filter_map(|(i, j, scar)| rooted(flesh, scar, (2 * i + j) as u32, Some(&parts)))
        .collect();
    let panels = panels(flesh, strokes);
    let feathers: Vec<_> = panels.iter().flat_map(|panel| &panel.feathers).collect();
    if locks.is_empty() && feathers.is_empty() {
        let bones: Vec<_> = panels.into_iter().map(|panel| panel.bone).collect();
        let hidden = (!bones.is_empty()).then(|| Strips {
            name: "feathers".into(),
            bones,
            parts: Vec::new(),
            versions: Default::default(),
        });
        return Growth {
            strips: hidden.into_iter().collect(),
            ..Growth::default()
        };
    }

    // Single hairs have kinds of their own, or the coat would leave them no colors.
    let (singles, shared): (Vec<usize>, Vec<usize>) =
        (0..locks.len()).partition(|i| is_single(&locks[*i].lock));
    let mut hair_kind = vec![0; locks.len()];
    let mut hair_kinds = Vec::new();
    let mut add_kinds = |which: &[usize], most| {
        let some: Vec<_> = which.iter().map(|i| &locks[*i].lock).collect();
        let (typical, kind) = kinds(&some, most);
        for (i, kind) in which.iter().zip(kind) {
            hair_kind[*i] = hair_kinds.len() + kind;
        }
        hair_kinds.extend(typical.into_iter().map(|k| which[k]));
        hair_kinds.len()
    };
    let shared_kinds = add_kinds(&shared, KINDS);
    add_kinds(&singles, SINGLE_KINDS);
    let (vane_kinds, vane_kind) = kinds(&feathers, KINDS);
    let budgets = grown(budgets, locks.len());
    let bunches = [0, 1, 2].map(|i| bunches(&locks, &hair_kind, budgets[i], i));
    let tile = |lock: &Lock, group| Tile {
        lock: lock.clone(),
        group,
    };
    // Of each kind of hair there is one lock, and then several together if there are any. That
    // can't be with single hairs, which come last.
    let single = hair_kinds.iter().map(|i| tile(&locks[*i].lock, None));
    let shared = &hair_kinds[..shared_kinds];
    let wide = shared.iter().enumerate().map(|(kind, i)| {
        let is_so = |bunch: &&Vec<usize>| bunch.len() > 1 && hair_kind[bunch[0]] == kind;
        let some = bunches.iter().map(|all| all.iter().filter(is_so));
        let some = some.map(Vec::from_iter).find(|some| !some.is_empty());
        let group = some.map(|some| Group::typical(&locks, &some));
        tile(&locks[*i].lock, group)
    });
    let vanes = vane_kinds.iter().map(|i| tile(feathers[*i], None));
    let tiles: Vec<_> = single.chain(wide).chain(vanes).collect();
    let (places, pictures) = paint(&tiles, side);
    let (hair_places, vane_places) = places.split_at(hair_kinds.len() + shared_kinds);

    let mut strips = Vec::new();
    if !locks.is_empty() {
        let version = |(budget, bunches): (&usize, &Vec<Vec<usize>>)| {
            let [one, several] = [0..hair_kinds.len(), hair_kinds.len()..hair_places.len()];
            let places = [&hair_places[one], &hair_places[several]];
            hair(&locks, &hair_kind, places, *budget, bunches)
        };
        strips.push(Strips {
            name: "hair".into(),
            bones: Vec::new(),
            parts: parts.names,
            versions: budgets.par_iter().zip(&bunches).map(version).collect(),
        });
    }
    if !panels.is_empty() {
        let version = |steps: &usize| plumage(&panels, &vane_kind, vane_places, *steps);
        strips.push(Strips {
            name: "feathers".into(),
            versions: FEATHER_STEPS.iter().map(version).collect(),
            bones: panels.into_iter().map(|panel| panel.bone).collect(),
            parts: Vec::new(),
        });
    }
    Growth {
        strips,
        pictures,
        under: undercoat(&locks),
    }
}

fn is_single(lock: &Lock) -> bool {
    lock.told()[0] < SINGLE
}

/// The color of all fur, where it lies.
fn undercoat(locks: &[Rooted]) -> Undercoat {
    let is_fur = |lock: &&Rooted| {
        let told = lock.lock.told();
        told[15] >= FURRY && told[0] >= DENSE
    };
    let fur: Vec<_> = locks.iter().filter(is_fur).map(|lock| &lock.lock).collect();
    let thick = |lock: &Lock| lock.points()[THICKEST].1;
    let mean = fur.iter().map(|lock| thick(lock)).sum::<f32>() / fur.len().max(1) as f32;
    let mut under = Undercoat::new(1.5 * mean);
    for lock in fur {
        let told = lock.told();
        let [root, tip] = [8, 11].map(|i| Vec3::from_slice(&told[i..i + 3]));
        // Only as far as its middle: tips hang over bare skin beside the fur.
        let pieces = lock.points().windows(2).enumerate();
        for (i, pair) in pieces.take(HALF) {
            let [(a, wide), (b, _)] = [pair[0], pair[1]];
            let color = root.lerp(tip, i as f32 / HALF as f32);
            under.add(0.5 * (a + b), color, 2.0 * wide * a.distance(b));
        }
    }
    under
}

/// Where the bones of all feathers are in the pose of `flesh`, in the order that [`strips`] has
/// them.
pub fn feather_bones(flesh: &Field, strokes: &[Vec<Scar>]) -> Vec<StripBone> {
    let panels = panels(flesh, strokes).into_iter();
    panels.map(|panel| panel.bone).collect()
}

/// All hair and feathers on `flesh`, which may be posed, for a print.
pub fn strands(flesh: &Field, strokes: &[Vec<Scar>]) -> Vec<Strand> {
    let all: Vec<_> = strokes.iter().flatten().collect();
    let locks = all
        .par_iter()
        .filter_map(|scar| rooted(flesh, scar, 0, None));
    let mut strands: Vec<_> = locks
        .map(|rooted| Strand {
            points: rooted.lock.points().to_vec(),
            side: None,
        })
        .collect();
    let feathers = panels(flesh, strokes)
        .into_iter()
        .flat_map(|panel| panel.feathers);
    strands.extend(feathers.map(|lock| {
        let points = lock.points().iter().enumerate();
        let points = points.map(|(i, (at, wide))| {
            let t = i as f32 / (lock.points().len() - 1) as f32;
            (*at, wide * vane(t))
        });
        Strand {
            points: points.collect(),
            side: lock.vane_side(),
        }
    }));
    strands
}

/// How far a feather goes to the sides at a place from 0 at its root to 1 at its tip, relative
/// to the most. As in hair.wgsl.
fn vane(t: f32) -> f32 {
    let open = (t / 0.3).clamp(0.0, 1.0);
    (open * open * (3.0 - 2.0 * open) * (1.0 - t.powi(5))).sqrt()
}

fn rooted<'a>(
    flesh: &Field,
    scar: &'a Scar,
    seed: u32,
    parts: Option<&Parts>,
) -> Option<Rooted<'a>> {
    let laid = laid(flesh, scar, seed)?;
    let bone = held_by(scar)?;
    let part = parts.filter(|_| laid.is_on_part);
    Some(Rooted {
        lock: laid.lock,
        root: laid.root,
        out: laid.out,
        bone,
        part: part.and_then(|parts| parts.of_bones.get(bone).copied()),
    })
}

/// The solid parts that hair grows on. Each is a piece of its own in a file.
struct Parts {
    names: Vec<String>,
    of_bones: HashMap<String, usize>,
}

impl Parts {
    fn new(armature: &Armature, strokes: &[Vec<Scar>]) -> Self {
        let home = |bone: &str| {
            let joint = armature.find(bone)?;
            let first = armature.solid_root(joint)?;
            let below = std::iter::successors(Some(first), |joint| armature.parent_of(*joint));
            let mut limbs = below.filter_map(|joint| armature.solid_root(joint));
            let limb = limbs.find(|limb| !armature.is_secondary(*limb))?;
            Some(armature.name(limb).to_owned())
        };
        let hairs = strokes
            .iter()
            .flatten()
            .filter(|scar| scar.hair().is_some());
        let roots = hairs.filter_map(|scar| scar.points().first());
        let bones: BTreeSet<_> = roots
            .flat_map(|root| root.iter().map(|a| &*a.bone))
            .collect();
        let mut names = Vec::new();
        let mut of_bones = HashMap::new();
        for bone in bones {
            let Some(home) = home(bone) else {
                continue;
            };
            let known = names.iter().position(|name| *name == home);
            let part = known.unwrap_or(names.len());
            if known.is_none() {
                names.push(home);
            }
            of_bones.insert(bone.to_owned(), part);
        }
        Self { names, of_bones }
    }
}

/// All rows of feathers, cut into pieces that move as one. A row that a slider hides keeps its
/// bones, so that all variants of a creature have the same ones.
fn panels(flesh: &Field, strokes: &[Vec<Scar>]) -> Vec<PanelOf> {
    let is_row = |stroke: &&(usize, &Vec<Scar>)| stroke.1.iter().any(|scar| scar.row().is_some());
    let rows: Vec<_> = strokes.iter().enumerate().collect();
    let rows = rows.iter().filter(is_row).enumerate();
    let sides = rows.flat_map(|(row, (stroke, scars))| {
        let sides = scars.iter().enumerate();
        sides.map(move |(side, scar)| (row, *stroke, side, scar))
    });
    let mut all = Vec::new();
    for (row, stroke, side, scar) in sides {
        let mut whole = scar.clone();
        whole.set_dose(1.0);
        let feathers = whole.plumes(flesh);
        let shown = hung_feathers(flesh, scar, (stroke, side));
        for (i, plumes) in feathers.chunks(PANEL).enumerate() {
            let middle = plumes[plumes.len() / 2];
            let way = middle.quill.way.normalize_or(Vec3::Y);
            let across = way.cross(middle.quill.flat);
            let across = across.normalize_or(way.any_orthonormal_vector());
            let turn = Mat3::from_cols(across, way, across.cross(way));
            let letter = ["a", "b"][side.min(1)];
            all.push(PanelOf {
                bone: StripBone {
                    name: format!("feathers_{}{letter}_{}", row + 1, i + 1),
                    root: middle.root,
                    turn: Quat::from_mat3(&turn).normalize(),
                },
                feathers: shown.iter().skip(PANEL * i).take(PANEL).cloned().collect(),
            });
        }
    }
    all
}

/// The locks that are typical, by number, and which of those each lock is the most like.
fn kinds(locks: &[&Lock], most: usize) -> (Vec<usize>, Vec<usize>) {
    let traits = |lock: &Lock| {
        let told = lock.told();
        let long: f32 = lock
            .points()
            .windows(2)
            .map(|p| p[0].0.distance(p[1].0))
            .sum();
        let slim = lock.points()[THICKEST].1 / long.max(1e-6);
        let mut traits = [0.0; 16];
        traits[0] = 0.2 * told[0].max(1.0).log2();
        traits[1] = 0.25 * slim.max(1e-3).log2();
        // The way it lies, how many waves there are, and colors as the eye tells them apart.
        traits[2..8].copy_from_slice(&[
            told[3],
            told[4] / 6.0,
            told[5],
            told[6],
            told[7],
            told[15],
        ]);
        for i in 0..6 {
            traits[8 + i] = 2.0 * told[8 + i].max(0.0).sqrt();
        }
        // Brown and red are as bright as each other, and still not the same hair.
        let [red, green, blue] = [11, 12, 13].map(|i| told[i].max(0.0) + 0.01);
        traits[14] = 3.0 * (green / red).sqrt();
        traits[15] = 1.5 * (blue / red).sqrt();
        traits
    };
    let traits: Vec<_> = locks.iter().map(|lock| traits(lock)).collect();
    let mut alike = BTreeMap::<_, (usize, usize)>::new();
    for (i, traits) in traits.iter().enumerate() {
        let key = traits.map(|v| (3.0 * v).round() as i32);
        alike.entry(key).or_insert((i, 0)).1 += 1;
    }
    let apart = |a: usize, b: usize| -> f32 {
        let pairs = traits[a].iter().zip(&traits[b]);
        pairs.map(|(a, b)| (a - b).powi(2)).sum()
    };
    let alike: Vec<_> = alike.into_values().collect();
    // The most common one, and then always what is the least like those before. A few odd hairs
    // count less than a patch of them.
    let mut typical = Vec::new();
    let mut missed = vec![100.0; alike.len()];
    while typical.len() < most {
        let weigh = |k: &usize| missed[*k] * (alike[*k].1 as f32).sqrt();
        let next = (0..alike.len()).max_by(|a, b| weigh(a).total_cmp(&weigh(b)));
        let Some(next) = next.filter(|next| missed[*next] > 1e-3) else {
            break;
        };
        typical.push(alike[next].0);
        for (missed, (first, _)) in missed.iter_mut().zip(&alike) {
            *missed = missed.min(apart(*first, alike[next].0));
        }
    }
    let nearest = |typical: &[usize]| -> Vec<usize> {
        let nearest = |i: usize| {
            let all = 0..typical.len();
            let least = all.min_by(|a, b| apart(i, typical[*a]).total_cmp(&apart(i, typical[*b])));
            least.unwrap_or(0)
        };
        (0..locks.len()).map(nearest).collect()
    };
    // Those are the odd ones out, so each hands over to the one in the middle of its kind.
    for _ in 0..CENTERED {
        let mut middle = vec![([0.0; 16], 0.0); typical.len()];
        let kind = nearest(&typical);
        for (traits, kind) in traits.iter().zip(&kind) {
            let (sum, count) = &mut middle[*kind];
            sum.iter_mut().zip(traits).for_each(|(sum, v)| *sum += v);
            *count += 1.0;
        }
        let mut least = vec![f32::MAX; typical.len()];
        for (i, kind) in kind.into_iter().enumerate() {
            let (sum, count) = &middle[kind];
            let pairs = traits[i].iter().zip(sum);
            let off = pairs.map(|(v, sum)| (v - sum / count).powi(2)).sum();
            if off < least[kind] {
                (least[kind], typical[kind]) = (off, i);
            }
        }
    }
    let nearest = nearest(&typical);
    (typical, nearest)
}

/// How many quads a lock wants along it, to go round its bends.
fn steps(lock: &Lock) -> usize {
    let ways: Vec<_> = lock
        .points()
        .windows(2)
        .map(|p| (p[1].0 - p[0].0).normalize_or_zero())
        .collect();
    let bend: f32 = ways.windows(2).map(|w| w[0].angle_between(w[1])).sum();
    let bend = if bend.is_finite() { bend } else { 0.0 };
    (1 + (bend / BEND) as usize).min(MOST_STEPS)
}

/// Whether some locks are too far apart to show them on one flat strip.
fn is_too_wide(locks: &[Rooted], bunch: &[usize], version: usize) -> bool {
    if bunch.len() < 2 {
        return false;
    }
    let share = 1.0 / bunch.len() as f32;
    let mean = |of: &dyn Fn(&Rooted) -> Vec3| -> Vec3 {
        bunch.iter().map(|i| of(&locks[*i])).sum::<Vec3>() * share
    };
    let middle = mean(&|lock| lock.root);
    let end = mean(&|lock| lock.lock.points()[15].0);
    let out = mean(&|lock| lock.out).normalize_or_zero();
    let thick = bunch.iter().map(|i| locks[*i].lock.points()[THICKEST].1);
    let far = REACH[version] * thick.sum::<f32>() * share;
    bunch.iter().map(|i| &locks[*i]).any(|lock| {
        lock.root.distance(middle) > far
            || lock.lock.points()[15].0.distance(end) > 1.5 * far
            || lock.out.dot(out) < ALIKE[version]
    })
}

/// Which locks share a strip. Each has its own if there are few enough for the budget. Some may
/// be left out where even that is not enough.
fn bunches(locks: &[Rooted], kind: &[usize], budget: usize, version: usize) -> Vec<Vec<usize>> {
    let want: usize = locks.iter().map(|lock| steps(&lock.lock)).sum();
    let mean = want as f32 / locks.len().max(1) as f32;
    let most = (budget as f32 / mean.clamp(1.0, 2.0)) as usize;
    if most >= locks.len() {
        return (0..locks.len()).map(|i| vec![i]).collect();
    }
    let mut groups = [BTreeMap::<_, Vec<usize>>::new(), BTreeMap::new()];
    let mut singles = 0;
    for (i, lock) in locks.iter().enumerate() {
        let is_single = is_single(&lock.lock);
        singles += usize::from(is_single);
        let groups = &mut groups[usize::from(is_single)];
        groups.entry((lock.bone, kind[i])).or_default().push(i);
    }
    let [shared, single] = groups;
    // Fewer hairs look like hairs, and many on one strip like a sheet.
    let left = (singles as f32 * LEFT[version]).min(most as f32 * MOST_SINGLE);
    let mut alone = Vec::new();
    for group in single.into_values() {
        let share = (group.len() as f32 * left / singles as f32).round() as usize;
        let first = alone.len();
        split(locks, group, share, &mut alone);
        for bunch in &mut alone[first..] {
            *bunch = vec![bunch[bunch.len() / 2]];
        }
    }
    let most = most.saturating_sub(alone.len()).max(1);
    let all = |most: usize| {
        let mut bunches = Vec::new();
        for group in shared.values() {
            let share = (group.len() * most / (locks.len() - singles)).max(1);
            let first = bunches.len();
            split(locks, group.clone(), share, &mut bunches);
            let mut left = bunches.split_off(first);
            while let Some(bunch) = left.pop() {
                match is_too_wide(locks, &bunch, version) {
                    true => split(locks, bunch, 2, &mut left),
                    false => bunches.push(bunch),
                }
            }
        }
        bunches
    };
    // Those that were too wide make it more strips than there should be.
    let mut fewer = most;
    let mut bunches = all(most);
    for _ in 0..4 {
        if bunches.len() <= most {
            break;
        }
        fewer = fewer * most / bunches.len();
        bunches = all(fewer);
    }
    let many = bunches.len();
    if many > most {
        let is_left = |i: usize| (i + 1) * most / many > i * most / many;
        let mut i = 0..;
        bunches.retain(|_| i.next().is_some_and(is_left));
    }
    bunches.extend(alone);
    bunches
}

impl Group {
    /// What most of these are like.
    fn typical(locks: &[Rooted], bunches: &[&Vec<usize>]) -> Self {
        let count: usize = bunches.iter().map(|bunch| bunch.len()).sum();
        let narrow = bunches.iter().map(|bunch| {
            let middle = bunch.iter().map(|i| locks[*i].root).sum::<Vec3>() / bunch.len() as f32;
            let far = bunch.iter().map(|i| locks[*i].root.distance(middle));
            let thick = locks[bunch[0]].lock.points()[THICKEST].1;
            thick / (thick + far.fold(0.0, f32::max)).max(1e-9)
        });
        Self {
            count: (count as f32 / bunches.len() as f32).round() as u32,
            narrow: narrow.sum::<f32>() / bunches.len() as f32,
        }
    }
}

fn hair(
    locks: &[Rooted],
    kind: &[usize],
    [one, several]: [&[Place]; 2],
    budget: usize,
    bunches: &[Vec<usize>],
) -> StripMesh {
    let want = |bunch: &Vec<usize>| {
        bunch
            .iter()
            .map(|i| steps(&locks[*i].lock))
            .max()
            .unwrap_or(1)
    };
    let all: usize = bunches.iter().map(want).sum();
    let crossed = (budget / all).clamp(1, CROSSED);
    let less = (budget as f32 / all as f32).min(1.0);
    let singles = locks.iter().filter(|lock| is_single(&lock.lock)).count();
    let is_left = |bunch: &&Vec<usize>| is_single(&locks[bunch[0]].lock);
    let left = bunches.iter().filter(is_left).count();
    let wider = (singles as f32 / left.max(1) as f32)
        .sqrt()
        .clamp(1.0, WIDER);
    let mut mesh = StripMesh::default();
    for bunch in bunches {
        let steps = ((want(bunch) as f32 * less) as usize).max(1);
        let kind = kind[bunch[0]];
        let place = match bunch.len() > 1 {
            true => several[kind],
            false => one[kind],
        };
        let mut reach = one[kind].reach;
        if is_single(&locks[bunch[0]].lock) {
            reach *= wider;
        }
        lay(&mut mesh, locks, bunch, steps, crossed, place, reach);
    }
    mesh
}

/// Cuts locks into so many groups that are close together, by where they start and end.
fn split(locks: &[Rooted], mut group: Vec<usize>, count: usize, into: &mut Vec<Vec<usize>>) {
    if count < 2 || group.len() < 2 {
        into.push(group);
        return;
    }
    let place = |i: usize, axis: usize| match axis {
        0..3 => locks[i].root[axis],
        _ => locks[i].lock.points()[15].0[axis - 3],
    };
    let wide = |axis: &usize| {
        let all = group.iter().map(|i| place(*i, *axis));
        let (low, high) = all.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), v| {
            (low.min(v), high.max(v))
        });
        high - low
    };
    let axis = (0..6).max_by(|a, b| wide(a).total_cmp(&wide(b)));
    let axis = axis.unwrap_or(0);
    group.sort_by(|a, b| place(*a, axis).total_cmp(&place(*b, axis)));
    let half = count / 2;
    let rest = group.split_off((group.len() * half / count).max(1));
    split(locks, group, half, into);
    split(locks, rest, count - half, into);
}

/// Adds the strips for some locks that go together.
fn lay(
    mesh: &mut StripMesh,
    locks: &[Rooted],
    bunch: &[usize],
    steps: usize,
    crossed: usize,
    place: Place,
    reach: f32,
) {
    let share = 1.0 / bunch.len() as f32;
    let mean = |of: &dyn Fn(&Rooted) -> Vec3| -> Vec3 {
        bunch.iter().map(|i| of(&locks[*i])).sum::<Vec3>() * share
    };
    let along = |lock: &Lock, t: f32| {
        let at = t * 15.0;
        let i = (at as usize).min(14);
        let (a, b) = (lock.points()[i].0, lock.points()[i + 1].0);
        a.lerp(b, at - i as f32)
    };
    let thick = bunch.iter().map(|i| locks[*i].lock.points()[THICKEST].1);
    let thick = thick.sum::<f32>() * share;
    let center = |t: f32| mean(&|lock| along(&lock.lock, t));
    let out = mean(&|lock| lock.out).normalize_or(Vec3::Y);
    // One of them is where all of it is held.
    let middle = center(0.0);
    let away = |i: &usize| locks[*i].root.distance_squared(middle);
    let first = bunch.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
    let first = *first.expect("a bunch has locks");
    let root = locks[first].root;
    let hold = locks[first]
        .part
        .map_or(Hold::Skin(root), |part| Hold::Part(root, part));

    let ahead = |t: f32| {
        let step = 0.5 / steps as f32;
        let way = center((t + step).min(1.0)) - center((t - step).max(0.0));
        way.normalize_or(out)
    };
    let start = ahead(0.0);
    let flat = |v: Vec3, way: Vec3| v - way * v.dot(way);
    // It lies flat on the skin if its hair lies there at all. On its edge it would show its back,
    // which is lit from the wrong side. Else locks next to each other tell which way it is wide,
    // and for one alone any way is as good.
    let far = bunch
        .iter()
        .map(|i| flat(locks[*i].root - middle, start))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
    let luck = (first as f32 * 2.399_963).rem_euclid(std::f32::consts::TAU);
    let lying = start.cross(out);
    let mut side = match far {
        _ if lying.length() > FLAT => lying,
        Some(far) if bunch.len() > 1 && far.length() > 1e-6 => far,
        _ => Quat::from_axis_angle(start, luck) * start.any_orthonormal_vector(),
    }
    .normalize_or(start.any_orthonormal_vector());

    // In neat rows strips of fur would look like shingles on a roof.
    let fur = locks[first].lock.told()[15];
    let loose = |n: f32| fur * (2.0 * (luck * n).fract() - 1.0);
    side = Quat::from_axis_angle(start, TILTED * loose(3.7)) * side;
    let shift = start * (SHIFTED * loose(5.3) * center(1.0).distance(middle));

    // Several cover all the skin that they grow on, and lie on top of a round limb instead of
    // cutting through it.
    let most = |way: Vec3| {
        let away = bunch.iter().map(|i| (locks[*i].root - middle).dot(way));
        away.fold(0.0, f32::max)
    };
    let (behind, before, over) = (most(-start), most(start), most(flat(out, start)));
    let center = |t: f32| {
        let along = before * t - behind * (1.0 - t);
        center(t) + shift + start * along + flat(out, start) * over
    };

    let rows: Vec<_> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let way = ahead(t);
            side = flat(side, way).normalize_or(way.any_orthonormal_vector());
            (t, center(t), way, side)
        })
        .collect();
    let flips = first.is_multiple_of(2);
    for card in 0..crossed {
        let angle = std::f32::consts::PI * card as f32 / crossed as f32;
        let rows = rows.iter().map(|(t, center, way, side)| {
            let side = Quat::from_axis_angle(*way, angle) * *side;
            let spread = bunch.iter().map(|i| {
                let at = along(&locks[*i].lock, *t);
                (at - *center).dot(side).abs()
            });
            let half = spread.fold(0.0, f32::max) + reach * thick;
            // Lit like the skin under it, so that strips don't show where they cross.
            let face = way.cross(side);
            let face = if face.dot(out) < 0.0 { -face } else { face };
            let normal = (flat(out, *way) + 0.3 * face).normalize_or(face);
            Row {
                center: *center,
                side: side * half,
                normal,
                up: *t,
            }
        });
        let rows: Vec<_> = rows.collect();
        add(mesh, &rows, place, flips != (card == 1), hold);
    }
}

fn plumage(panels: &[PanelOf], kind: &[usize], places: &[Place], steps: usize) -> StripMesh {
    let mut mesh = StripMesh::default();
    let mut number = 0;
    for (i, panel) in panels.iter().enumerate() {
        for feather in &panel.feathers {
            let place = places[kind[number]];
            number += 1;
            let across = feather.vane_side().unwrap_or(Vec3::X);
            let points = feather.points();
            let wide = points[0].1;
            let loose = 1.0 - feather.told()[15];
            for card in 0..1 + usize::from(loose > LOOSE) {
                let rows = (0..=steps).map(|i| {
                    let t = place.up * i as f32 / steps as f32;
                    let at = 15.0 * t;
                    let k = (at as usize).min(14);
                    let (a, b) = (points[k].0, points[k + 1].0);
                    let way = (b - a).normalize_or(Vec3::Y);
                    let side = (across - way * across.dot(way)).normalize_or(Vec3::X);
                    let flat = side.cross(way);
                    let [side, normal] = [[side, flat], [flat, -side]][card];
                    Row {
                        center: a + (b - a) * (at - k as f32),
                        side: side * (place.reach * wide),
                        normal,
                        up: i as f32 / steps as f32,
                    }
                });
                let rows: Vec<_> = rows.collect();
                add(&mut mesh, &rows, place, false, Hold::Bone(i));
            }
        }
    }
    mesh
}

/// One end of a quad in a strip.
struct Row {
    center: Vec3,
    /// From the middle to the edge.
    side: Vec3,
    normal: Vec3,
    /// How far up the picture it is, from 0 to 1.
    up: f32,
}

fn add(mesh: &mut StripMesh, rows: &[Row], place: Place, flips: bool, hold: Hold) {
    let first = mesh.points.len() as u32;
    let [mut left, mut right] = [place.low.x, place.high.x];
    if flips {
        (left, right) = (right, left);
    }
    for row in rows {
        for side in [-row.side, row.side] {
            mesh.points.push(row.center + side);
            mesh.normals.push(row.normal);
            mesh.holds.push(hold);
        }
    }
    let up = |row: &Row| place.low.y + (place.high.y - place.low.y) * row.up;
    for (i, pair) in rows.windows(2).enumerate() {
        let at = first + 2 * i as u32;
        let [low, high] = [up(&pair[0]), up(&pair[1])];
        let mut quad = [at, at + 1, at + 3, at + 2];
        let mut uvs = [
            Vec2::new(left, low),
            Vec2::new(right, low),
            Vec2::new(right, high),
            Vec2::new(left, high),
        ];
        let way = pair[1].center - pair[0].center;
        if pair[0].side.cross(way).dot(pair[0].normal) < 0.0 {
            quad.reverse();
            uvs.reverse();
        }
        mesh.quads.push(quad);
        mesh.uvs.push(uvs);
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::HairLook;

    use super::*;

    /// Locks all around a round limb that goes up, each lying along it.
    fn around(count: usize, fill: f32) -> Vec<Rooted<'static>> {
        let lock = |i: usize| {
            let angle = i as f32 * std::f32::consts::TAU / count as f32;
            let out = Vec3::new(angle.cos(), 0.0, angle.sin());
            let root = 0.05 * out;
            let run = [root, root + 0.02 * Vec3::Y + 0.005 * out];
            let look = HairLook::default();
            Rooted {
                lock: Lock::draped(&|_| 1.0, &run, 0.005, fill, look, i as u32),
                root,
                out,
                bone: "leg",
                part: None,
            }
        };
        (0..count).map(lock).collect()
    }

    #[test]
    fn a_strip_does_not_reach_around_a_limb() {
        let locks = around(60, 0.5);
        let kind = vec![0; locks.len()];
        for (version, budget) in [40, 20, 8].into_iter().enumerate() {
            let bunches = bunches(&locks, &kind, budget, version);
            assert!(!bunches.is_empty() && bunches.len() <= budget);
            for bunch in &bunches {
                assert!(!is_too_wide(&locks, bunch, version), "{bunch:?}");
            }
        }
        let sides: Vec<_> = (0..60).step_by(30).collect();
        assert!(is_too_wide(&locks, &sides, 2));
    }

    #[test]
    fn single_hairs_get_fewer_instead_of_sharing_a_strip() {
        let locks = around(60, 0.0);
        let bunches = bunches(&locks, &[0; 60], 20, 1);
        assert!(bunches.iter().all(|bunch| bunch.len() == 1));
        assert_eq!(bunches.len(), 7);
    }

    #[test]
    fn single_hairs_keep_their_place_beside_a_thick_coat() {
        let mut locks = around(400, 0.6);
        locks.extend(around(40, 0.0));
        let kind: Vec<_> = (0..440).map(|i| usize::from(i >= 400)).collect();
        for (version, left) in [(0, 35), (1, 20), (2, 10)] {
            let bunches = bunches(&locks, &kind, 100, version);
            let singles: Vec<_> = bunches.iter().filter(|b| b[0] >= 400).collect();
            assert!(singles.iter().all(|bunch| bunch.len() == 1));
            assert_eq!(singles.len(), left, "in version {version}");
        }
    }

    #[test]
    fn only_a_thick_coat_gets_more_than_the_budget() {
        assert_eq!(grown(BUDGETS, 3_000), BUDGETS);
        assert_eq!(grown(BUDGETS, 1_000_000), BUDGETS.map(|budget| 4 * budget));
    }

    /// A hard finger whose root is inside another hard limb, with hair that only shows when the
    /// finger bends.
    #[test]
    fn hair_under_another_part_stays_there_and_goes_with_its_own() {
        use flesh_kernel::{Bone, Joint, Pose};
        let joint = |x: f32, y: f32, r: f32| Joint::new(Vec3::new(x, y, 0.0), r, 0.005);
        let hard = || Bone {
            solid: 1.0,
            ..Bone::default()
        };
        let mut armature = Armature::new("body", joint(0.0, -0.4, 0.2));
        let mut add = |name: &str, [a, b]: [Joint; 2]| {
            let root = armature.sprout(Armature::ROOT, None, format!("{name}.0"), a);
            armature.set_solid(root, 1.0, Default::default());
            armature.grow(root, format!("{name}.1"), b, hard());
            root
        };
        add("arm", [joint(0.0, 0.0, 0.1), joint(0.0, 1.0, 0.1)]);
        let finger = add("finger", [joint(0.07, 1.0, 0.06), joint(0.07, 1.5, 0.06)]);
        let mut pose = Pose::default();
        pose.bend(finger, Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2));
        let bent = armature.compile_posed(&pose).unwrap();
        let root = Vec3::new(0.11, 1.06, 0.0);
        let run: Vec<_> = (0..5)
            .map(|i| root + Vec3::new(0.01, 0.004, 0.0) * i as f32)
            .collect();
        let hair = Scar::lock(0.01, 0.5, &bent, &run).unwrap();
        assert_eq!(held_by(&hair), Some("finger.0"));

        let strokes = [vec![hair]];
        let parts = Parts::new(&armature, &strokes);
        let flesh = armature.compile().unwrap();
        for (flesh, is_hidden) in [(&bent, false), (&flesh, true)] {
            let hair = rooted(flesh, &strokes[0][0], 0, Some(&parts)).unwrap();
            assert_eq!(parts.names[hair.part.unwrap()], "finger.0");
            let deep = |p: Vec3| flesh.distance(p).value < -0.01;
            assert_eq!(deep(hair.root), is_hidden);
            assert_eq!(deep(hair.lock.points()[15].0), is_hidden);
        }
        // In a file it moves with the finger, though the arm's skin is closer.
        let growth = strips(&armature, &flesh, &strokes, BUDGETS, 64);
        let mut model = flesh_mesh::Model::new("hand", &armature, &flesh).unwrap();
        model.add_strips(&growth.strips);
        let hair = model.pieces.last().unwrap();
        for shape in &hair.versions {
            for (joint, _) in shape.weights.iter().flatten() {
                let name = &model.joints[*joint].name;
                assert!(name.starts_with("finger"), "{name}");
            }
        }
    }
}
