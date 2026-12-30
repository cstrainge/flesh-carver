//! Finds out what a pull at the creature changed, so that the rest of its
//! [`SpaceMap`](crate::SpaceMap) can stay as it is.

use std::{collections::HashMap, ops::Range, sync::Arc};

use flesh_kernel::{Clay, Coat, Field, TaperedCapsule, Vec3};

use crate::{
    drift::Drawn,
    renderer::{
        CROOK, CROOKS, EYE_COLORS, EYE_NUMBERS, HEAD_COLORS, HEAD_NUMBERS, HEADS_START,
        HOLD_NUMBERS, PlateShape, Segment, TUG_NUMBERS, WebShape, head_numbers, plate_shapes,
        web_shapes,
    },
};

/// More places than this are put into one.
const MOST_SPHERES: usize = 64;

/// What is different from the last time.
#[derive(Default)]
pub struct Change {
    /// Everything may be.
    pub is_all: bool,
    /// It may be another creature altogether.
    pub is_other: bool,
    /// A bit for each segment, and for each plate.
    pub segments: Vec<u32>,
    pub plates: Vec<u32>,
    /// Where anything else is that has changed, as a middle and a radius.
    pub spheres: Vec<[f32; 4]>,
}

impl Change {
    /// For a creature that nothing is known about.
    pub fn all() -> Self {
        Self {
            is_all: true,
            is_other: true,
            segments: Vec::new(),
            plates: Vec::new(),
            spheres: Vec::new(),
        }
    }

    /// Whether nothing is different at all.
    pub fn is_none(&self) -> bool {
        let is_unmarked = |bits: &[u32]| bits.iter().all(|&bits| bits == 0);
        !self.is_all
            && !self.is_other
            && self.spheres.is_empty()
            && is_unmarked(&self.segments)
            && is_unmarked(&self.plates)
    }

    fn sphere(&mut self, center: Vec3, radius: f32) {
        self.spheres.push(center.extend(radius).into());
    }

    /// Puts the spheres into a single one if there are too many.
    fn gather(&mut self) {
        if self.spheres.len() <= MOST_SPHERES {
            return;
        }
        let place = |[x, y, z, _]: [f32; 4]| Vec3::new(x, y, z);
        let ends = |sign: f32| {
            let ends = self
                .spheres
                .iter()
                .map(move |sphere| place(*sphere) + sign * sphere[3]);
            ends.collect::<Vec<_>>()
        };
        let low = ends(-1.0).into_iter().fold(Vec3::INFINITY, Vec3::min);
        let high = ends(1.0).into_iter().fold(Vec3::NEG_INFINITY, Vec3::max);
        let middle = 0.5 * (low + high);
        let reach = |sphere: &[f32; 4]| place(*sphere).distance(middle) + sphere[3];
        let radius = self.spheres.iter().map(reach).fold(0.0, f32::max);
        self.spheres.clear();
        self.sphere(middle, radius);
    }
}

fn set(bits: &mut [u32], i: usize) {
    bits[i / 32] |= 1 << (i % 32);
}

/// Everything about the shape of a creature that goes to the graphics card, except for its
/// clay and its scars.
pub(crate) struct Shape {
    /// With empty ones in between, so that those of flesh that stays where it is keep their
    /// places when a group gets another member.
    pub segments: Vec<Segment>,
    pub plates: Vec<PlateShape>,
    pub corners: Vec<[f32; 4]>,
    pub webs: Vec<WebShape>,
    pub heads: Vec<f32>,
    slots: Slots,
    clay: Option<Worn>,
    drawn: Drawn,
    /// The clay on each plate, and when it changed.
    shells: Vec<Option<[u64; 2]>>,
}

impl Shape {
    pub fn new(field: &Field) -> Self {
        let slots = Slots::new(field);
        let mut segments = slots.fill(field);
        segments.extend(Segment::resting(field));
        let (plates, corners) = plate_shapes(field);
        let mut drawn = Drawn::default();
        drawn.update(field);
        Self {
            drawn,
            webs: web_shapes(field, |part| slots.find(part)),
            heads: head_numbers(field, slots.count()),
            clay: field.coat().map(Worn::new),
            shells: shells(field),
            segments,
            plates,
            corners,
            slots,
        }
    }

    /// Catches up with a creature that has changed.
    pub fn update(&mut self, field: &Field) -> Change {
        let mut slots = std::mem::take(&mut self.slots);
        if !slots.move_in(field) {
            *self = Self::new(field);
            return Change::all();
        }
        let mut segments = slots.fill(field);
        segments.extend(Segment::resting(field));
        let (plates, corners) = plate_shapes(field);
        let mut drawn = std::mem::take(&mut self.drawn);
        let moved = drawn.update(field);
        let next = Self {
            drawn,
            webs: web_shapes(field, |part| slots.find(part)),
            heads: head_numbers(field, slots.count()),
            clay: field.coat().map(Worn::new),
            shells: shells(field),
            segments,
            plates,
            corners,
            slots,
        };
        let change = self.compare(&next);
        let is_other = self.segments.len() != next.segments.len()
            || self.plates.len() != next.plates.len()
            || self.webs.len() != next.webs.len()
            || self.heads.len() != next.heads.len();
        *self = next;
        let (Some(mut change), Some(moved)) = (change, moved) else {
            return Change {
                is_other,
                ..Change::all()
            };
        };
        for (center, radius) in moved {
            change.sphere(center, radius);
        }
        change
    }

    /// What is different in `next`, or `None` if that is not clear.
    fn compare(&self, next: &Self) -> Option<Change> {
        let mut change = Change {
            is_all: false,
            is_other: false,
            segments: vec![0; next.segments.len().div_ceil(32)],
            plates: vec![0; next.plates.len().div_ceil(32)],
            spheres: Vec::new(),
        };
        if self.segments.len() != next.segments.len() || self.plates.len() != next.plates.len() {
            return None;
        }
        for (i, (a, b)) in self.segments.iter().zip(&next.segments).enumerate() {
            if bytemuck::bytes_of(a) != bytemuck::bytes_of(b) {
                set(&mut change.segments, i);
            }
        }
        self.compare_plates(next, &mut change);
        self.compare_webs(next, &mut change)?;
        self.compare_heads(next, &mut change)?;
        match (&self.clay, &next.clay) {
            (None, None) => {}
            (Some(before), Some(after)) => before.compare(after, &mut change)?,
            _ => return None,
        }
        change.gather();
        Some(change)
    }

    fn compare_plates(&self, next: &Self, change: &mut Change) {
        for (i, (a, b)) in self.plates.iter().zip(&next.plates).enumerate() {
            let is_same = a.is_like(b)
                && self.corners[a.corners()] == next.corners[b.corners()]
                && self.shells.get(i) == next.shells.get(i);
            if !is_same {
                set(&mut change.plates, i);
            }
        }
    }

    fn compare_webs(&self, next: &Self, change: &mut Change) -> Option<()> {
        if self.webs.len() != next.webs.len() {
            return None;
        }
        for (a, b) in self.webs.iter().zip(&next.webs) {
            if bytemuck::bytes_of(a) != bytemuck::bytes_of(b) {
                for (center, radius) in [a.reach(), b.reach()] {
                    change.sphere(center, radius);
                }
            }
        }
        Some(())
    }

    fn compare_heads(&self, next: &Self, change: &mut Change) -> Option<()> {
        let (a, b) = (&self.heads, &next.heads);
        if a.len() != b.len() || a[..HEADS_START - 1] != b[..HEADS_START - 1] {
            return None;
        }
        let [heads, eyes, first_eye, shapes] = [0, 1, 2, 3].map(|i| b[i] as usize);
        let maps = HEADS_START + heads * HEAD_NUMBERS;
        // The skin of heads and their teeth.
        if a[maps..first_eye] != b[maps..first_eye] {
            return None;
        }
        for head in 0..heads {
            let at = HEADS_START + head * HEAD_NUMBERS;
            let [a, b] = [a, b].map(|numbers| &numbers[at..at + HEAD_NUMBERS]);
            if !has_shape_of(a, b, &HEAD_COLORS) {
                for head in [a, b] {
                    // Its size, how far it melts, and how far its skin is from its core.
                    change.sphere(Vec3::from_slice(head), head[3] + 2.0 * head[13] + head[15]);
                }
            }
        }
        for eye in 0..eyes {
            let at = first_eye + eye * EYE_NUMBERS;
            let [a, b] = [a, b].map(|numbers| &numbers[at..at + EYE_NUMBERS]);
            if !has_shape_of(a, b, &[EYE_COLORS]) {
                for eye in [a, b] {
                    change.sphere(Vec3::from_slice(eye), 3.0 * eye[3]);
                }
            }
        }
        let first_tug = first_eye + eyes * EYE_NUMBERS;
        for (a, b) in a[first_tug..shapes]
            .as_chunks::<TUG_NUMBERS>()
            .0
            .iter()
            .zip(b[first_tug..shapes].as_chunks::<TUG_NUMBERS>().0)
        {
            if a != b {
                for tug in [a, b] {
                    let pull = Vec3::from_slice(&tug[4..]).length();
                    change.sphere(Vec3::from_slice(tug), tug[3] + pull);
                }
            }
        }
        // What the contours are, and then where each shaped bone finds its own.
        let count = next.segments.iter().map(|segment| segment.contour());
        let count = count.max().unwrap_or(0) as usize;
        let contours = shapes + 5 * count;
        let skin = match b[7] as usize {
            0 => b.len(),
            skin => skin,
        };
        if a[contours..skin] != b[contours..skin] {
            return None;
        }
        compare_skins(&a[skin..], &b[skin..], change)?;
        let of = |numbers: &[f32], contour: usize| {
            let at = shapes + 5 * contour;
            <[f32; 5]>::try_from(&numbers[at..at + 5]).ok()
        };
        let is_other: Vec<bool> = (0..count).map(|i| of(a, i) != of(b, i)).collect();
        for (i, segment) in next.segments.iter().enumerate() {
            let contour = segment.contour() as usize;
            if contour > 0 && is_other[contour - 1] {
                set(&mut change.segments, i);
            }
        }
        Some(())
    }
}

/// Adds where skin that bends as one piece has moved. Its bones come first, and then lists
/// about them, which stay the same in all poses.
fn compare_skins(a: &[f32], b: &[f32], change: &mut Change) -> Option<()> {
    /// The holds, the heads, how far out it matters and the crooks.
    const FIRST: usize = 4;
    /// How far around a crook its bones can melt, in their thickness.
    const MELTS: f32 = 4.0;
    let Some(count) = b.first().map(|count| *count as usize) else {
        return Some(());
    };
    let bent = FIRST + count * HOLD_NUMBERS;
    let lists = bent + count * CROOKS * CROOK;
    if a[..FIRST - 1] != b[..FIRST - 1] || a[lists..] != b[lists..] {
        return None;
    }
    let holds = |numbers: &'_ [f32]| -> Vec<[f32; HOLD_NUMBERS]> {
        numbers[FIRST..bent].as_chunks().0.to_vec()
    };
    let (old, new) = (holds(a), holds(b));
    let has_moved: Vec<bool> = old.iter().zip(&new).map(|(a, b)| a != b).collect();
    // The lists of bones around each start at places counted from the start of everything.
    let start = new.first()?[24] as usize;
    for (old, new) in old.iter().zip(&new) {
        let from = lists + new[24] as usize - start;
        let around = &b[from..from + new[25] as usize];
        if !around.iter().any(|i| has_moved[*i as usize]) {
            continue;
        }
        for hold in [old, new] {
            let [length, thick, long, reach] = [3, 7, 11, 15].map(|i| hold[i]);
            let middle = Vec3::from_slice(&hold[8..]) + 0.5 * long * Vec3::from_slice(&hold[12..]);
            let wide = reach.max(2.2 * thick) + b[2];
            change.sphere(middle, 0.5 * long.max(length) + wide);
        }
    }
    let crooks =
        |numbers: &'_ [f32]| -> Vec<[f32; CROOK]> { numbers[bent..lists].as_chunks().0.to_vec() };
    for (old, new) in crooks(a).iter().zip(&crooks(b)) {
        for crook in [old, new]
            .into_iter()
            .filter(|crook| old != new && crook[7] > 0.0)
        {
            change.sphere(Vec3::from_slice(crook), MELTS * crook[3]);
        }
    }
    Some(())
}

/// Whether two heads or eyes are the same but for these numbers, which are colors. Colors change
/// nothing that has to be measured again, so an artist can drag them.
fn has_shape_of(a: &[f32], b: &[f32], colors: &[Range<usize>]) -> bool {
    let is_color = |i: usize| colors.iter().any(|range| range.contains(&i));
    let mut both = a.iter().zip(b).enumerate();
    both.all(|(i, (a, b))| a == b || is_color(i))
}

/// Stamps of the clay on each plate.
fn shells(field: &Field) -> Vec<Option<[u64; 2]>> {
    let shells = field.shells().iter();
    shells
        .map(|clay| clay.as_ref().map(|clay| [clay.made(), clay.clock()]))
        .collect()
}

/// The clay on the skin the last time.
struct Worn {
    coat: Coat,
    touched: Vec<bool>,
}

impl Worn {
    fn new(coat: &Coat) -> Self {
        Self {
            coat: coat.clone(),
            touched: coat.touched(),
        }
    }

    /// Adds where the clay is different in `next`, or returns `None` if it can be anywhere.
    fn compare(&self, next: &Self, change: &mut Change) -> Option<()> {
        let (a, b) = (&self.coat, &next.coat);
        let (old, new) = (a.clay(), b.clay());
        let is_same = a.is_still() == b.is_still()
            && a.bones().len() == b.bones().len()
            && old.made() == new.made()
            && old.reach() == new.reach()
            && match (a.stiff(), b.stiff()) {
                (Some((a, _)), Some((b, _))) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
        if !is_same {
            return None;
        }
        let reach = new.reach();
        let around = |bone: &TaperedCapsule| {
            let (center, radius) = bone.bounding_sphere();
            (center, 1.5 * radius + reach)
        };
        if !b.is_still() {
            let shape = |bone: &TaperedCapsule| {
                let [side, axis, front] = bone.frame();
                let shape = (bone.start(), side, axis, front, bone.length(), bone.radii());
                (shape, bone.wring())
            };
            let bones = a.bones().iter().zip(b.bones());
            let moved: Vec<bool> = bones
                .map(|(a, b)| shape(&a.now) != shape(&b.now) || shape(&a.mold) != shape(&b.mold))
                .collect();
            for (i, (a, b)) in a.bones().iter().zip(b.bones()).enumerate() {
                let is_carried = moved[i] || b.around.iter().any(|i| moved[*i]);
                let has_clay = self.touched[i] || next.touched[i];
                if (is_carried && has_clay) || self.touched[i] != next.touched[i] {
                    for bone in [&a.now, &b.now] {
                        let (center, radius) = around(bone);
                        change.sphere(center, radius);
                    }
                }
            }
        }
        // Solid clay goes along with bones that are further away too.
        if let (Some((stiff, before)), Some((_, after))) = (a.stiff(), b.stiff()) {
            for (i, patch) in stiff.patches().iter().enumerate() {
                if before[i] != after[i] {
                    for now in [before[i], after[i]] {
                        change.sphere(now.center, patch.radius + reach);
                    }
                }
            }
        }
        if old.clock() == new.clock() {
            return Some(());
        }
        let spots = dabbed(old, new)?;
        if b.is_still() {
            for (center, radius) in spots {
                change.sphere(center, radius);
            }
            return Some(());
        }
        for bone in b.bones() {
            let (center, radius) = around(&bone.mold);
            let is_near = |(spot, size): &(Vec3, f32)| spot.distance(center) < radius + size;
            if spots.iter().any(is_near) {
                let (center, radius) = around(&bone.now);
                change.sphere(center, radius);
            }
        }
        Some(())
    }
}

/// Where on the mold clay is different, or `None` if it is laid out in another way.
fn dabbed(old: &Clay, new: &Clay) -> Option<Vec<(Vec3, f32)>> {
    let (low, size, index) = new.index();
    if (low, size) != (old.index().0, old.index().1) {
        return None;
    }
    let is_new = |page: u32| page > 0 && new.stamps()[page as usize - 1] > old.clock();
    let table = |clay: &Clay, number: u32| {
        let at = (number as usize).checked_sub(1)?;
        clay.tables().get(at).copied()
    };
    let has_finest_change = |a: u32, b: u32| {
        let [a, b] = [table(old, a), table(new, b)];
        let (Some(a), Some(b)) = (a, b) else {
            return a.is_some() || b.is_some();
        };
        a.iter()
            .zip(&b)
            .any(|(a, b)| match (table(old, *a), table(new, *b)) {
                (Some(a), Some(b)) => a != b || b.iter().any(|page| is_new(*page)),
                (None, None) => false,
                _ => true,
            })
    };
    let brick = 8.0 * new.voxel();
    let mut spots = Vec::new();
    for (slot, (a, b)) in old.index().2.iter().zip(index).enumerate() {
        if *b == 0 && *a == 0 {
            continue;
        }
        let before = (*a as usize).checked_sub(1).map(|i| &old.cells()[i]);
        let after = (*b as usize).checked_sub(1).map(|i| &new.cells()[i]);
        let is_bare = |cell: &flesh_kernel::Cell| {
            cell.height == 0 && cell.finest == 0 && cell.fine.iter().all(|page| *page == 0)
        };
        let is_same = match (before, after) {
            (Some(a), Some(b)) => {
                a.height == b.height
                    && a.fine == b.fine
                    && !is_new(b.height)
                    && !b.fine.iter().any(|page| is_new(*page))
                    && !has_finest_change(a.finest, b.finest)
            }
            (None, Some(cell)) | (Some(cell), None) => is_bare(cell),
            (None, None) => true,
        };
        if !is_same {
            let at = [
                slot % size[0],
                slot / size[0] % size[1],
                slot / size[0] / size[1],
            ];
            let middle = low + (Vec3::from(at.map(|n| n as f32)) + 0.5) * brick;
            spots.push((middle, 0.9 * brick + new.reach()));
        }
    }
    Some(spots)
}

/// A group of flesh that melts together, in places that nobody else gets.
#[derive(Clone, Default)]
struct Room {
    first: usize,
    /// The part in each place, and none in those to spare.
    parts: Vec<Option<usize>>,
}

/// Where each segment goes.
#[derive(Clone, Default)]
struct Slots {
    rooms: Vec<Room>,
    /// The room of each group of the field.
    of_groups: Vec<usize>,
    /// The first place for contacts, and which one is in each.
    contacts: usize,
    touching: Vec<Option<[u32; 14]>>,
}

/// Every so many places one is left free.
const GAP: usize = 4;

impl Slots {
    fn new(field: &Field) -> Self {
        let mut slots = Self::default();
        let mut first = 0;
        for group in field.groups() {
            let mut parts = Vec::new();
            for (i, member) in group.iter().enumerate() {
                if i % GAP == 0 {
                    parts.push(None);
                }
                parts.push(Some(member.part));
            }
            parts.extend([None; GAP]);
            slots.of_groups.push(slots.rooms.len());
            let count = parts.len();
            slots.rooms.push(Room { first, parts });
            first += count;
        }
        // For limbs that touch later on.
        let most = field.groups().iter().map(Vec::len).max().unwrap_or(0);
        if field.parts().len() > 1 {
            for _ in 0..3 {
                let parts = vec![None; most + most / 2 + GAP];
                let count = parts.len();
                slots.rooms.push(Room { first, parts });
                first += count;
            }
        }
        slots.contacts = first;
        let mut touching: Vec<_> = field.contacts().iter().map(|c| Some(key(c))).collect();
        let spare = touching.len() / 2 + 12;
        touching.resize(touching.len() + spare, None);
        slots.touching = touching;
        slots
    }

    /// Finds places for all flesh, and leaves it where it was if it can. Returns false if
    /// there is not enough room.
    fn move_in(&mut self, field: &Field) -> bool {
        let mut lives: HashMap<usize, Vec<usize>> = HashMap::new();
        for (room, Room { parts, .. }) in self.rooms.iter().enumerate() {
            for part in parts.iter().flatten() {
                lives.entry(*part).or_default().push(room);
            }
        }
        let mut is_taken = vec![false; self.rooms.len()];
        let mut of_groups = Vec::new();
        let mut homeless = Vec::new();
        for (i, group) in field.groups().iter().enumerate() {
            let mut shared = vec![0; self.rooms.len()];
            for room in group.iter().filter_map(|m| lives.get(&m.part)).flatten() {
                shared[*room] += 1;
            }
            let rooms = (0..self.rooms.len()).filter(|room| !is_taken[*room]);
            let best = rooms.max_by_key(|room| (shared[*room], usize::MAX - room));
            match best.filter(|room| shared[*room] > 0) {
                Some(room) if self.rooms[room].fit(group.iter().map(|m| m.part)) => {
                    is_taken[room] = true;
                    of_groups.push(room);
                }
                _ => {
                    homeless.push(i);
                    of_groups.push(usize::MAX);
                }
            }
        }
        for group in homeless {
            let members = &field.groups()[group];
            let free = (0..self.rooms.len()).filter(|room| !is_taken[*room]);
            let mut big = free.filter(|room| self.rooms[*room].parts.len() >= members.len());
            let Some(room) = big.next() else {
                return false;
            };
            self.rooms[room].spread(members.iter().map(|m| m.part).collect());
            is_taken[room] = true;
            of_groups[group] = room;
        }
        for (room, is_taken) in self.rooms.iter_mut().zip(is_taken) {
            if !is_taken {
                room.parts.fill(None);
            }
        }
        self.of_groups = of_groups;

        // Contacts can be in any order.
        let mut new: Vec<_> = field.contacts().iter().map(key).collect();
        for place in &mut self.touching {
            let at = place.and_then(|old| new.iter().position(|new| *new == old));
            match at {
                Some(at) => {
                    new.swap_remove(at);
                }
                None => *place = None,
            }
        }
        for contact in new {
            let Some(free) = self.touching.iter_mut().find(|place| place.is_none()) else {
                return false;
            };
            *free = Some(contact);
        }
        true
    }

    /// How many places there are.
    fn count(&self) -> usize {
        self.contacts + self.touching.len()
    }

    /// The segments in their places.
    fn fill(&self, field: &Field) -> Vec<Segment> {
        let mut segments = vec![Segment::nothing(); self.count()];
        // As they come in the field, group by group.
        let mut all = Segment::of(field, 0).into_iter();
        for (group, room) in field.groups().iter().zip(&self.of_groups) {
            let Room { first, parts } = &self.rooms[*room];
            let places = (*first..).zip(parts).filter(|(_, part)| part.is_some());
            for ((place, _), segment) in places.zip(all.by_ref().take(group.len())) {
                segments[place] = segment.in_group(*room as u32 + 1);
            }
        }
        let contacts: Vec<_> = field.contacts().iter().map(key).zip(all).collect();
        for (i, place) in self.touching.iter().enumerate() {
            let segment = contacts
                .iter()
                .find(|(contact, _)| Some(*contact) == *place);
            if let Some((_, segment)) = segment {
                segments[self.contacts + i] = *segment;
            }
        }
        segments
    }

    /// A place where this part is.
    fn find(&self, part: usize) -> Option<usize> {
        self.rooms.iter().find_map(|Room { first, parts }| {
            let at = parts.iter().position(|there| *there == Some(part))?;
            Some(first + at)
        })
    }
}

impl Room {
    /// Lets these in, in this order, next to those of them that are here. The others leave.
    /// Returns false if there is not enough room between two that stay.
    fn fit(&mut self, new: impl Iterator<Item = usize>) -> bool {
        let new: Vec<usize> = new.collect();
        let here: HashMap<usize, usize> = self
            .parts
            .iter()
            .enumerate()
            .filter_map(|(at, part)| Some((part.as_ref().copied()?, at)))
            .collect();
        let mut parts = vec![None; self.parts.len()];
        let mut waiting = Vec::new();
        // The first place that is free.
        let mut free = 0;
        for part in new {
            match here.get(&part).filter(|at| **at >= free) {
                Some(at) => {
                    if !settle(&mut parts[free..*at], &waiting) {
                        return false;
                    }
                    waiting.clear();
                    parts[*at] = Some(part);
                    free = at + 1;
                }
                None => waiting.push(part),
            }
        }
        if !settle(&mut parts[free..], &waiting) {
            return false;
        }
        self.parts = parts;
        true
    }

    /// Lets these in instead of whoever is here. There has to be enough room.
    fn spread(&mut self, new: Vec<usize>) {
        self.parts.fill(None);
        settle(&mut self.parts, &new);
    }
}

/// Puts some parts into a row of free places, with gaps between them if there is room.
fn settle(places: &mut [Option<usize>], parts: &[usize]) -> bool {
    if parts.len() > places.len() {
        return false;
    }
    for (i, part) in parts.iter().enumerate() {
        places[(2 * i + 1) * places.len() / (2 * parts.len())] = Some(*part);
    }
    true
}

/// What tells contacts apart.
fn key(fold: &flesh_kernel::Fold) -> [u32; 14] {
    let mut key = [0; 14];
    let numbers = [fold.center, fold.along, fold.normal]
        .into_iter()
        .flat_map(|v| v.to_array())
        .chain([fold.radius, fold.height, fold.width]);
    for (key, number) in key.iter_mut().zip(numbers) {
        *key = number.to_bits();
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(parts: &[Option<usize>]) -> Room {
        Room {
            first: 0,
            parts: parts.to_vec(),
        }
    }

    #[test]
    fn those_that_stay_keep_their_places() {
        let mut here = room(&[None, Some(1), Some(2), None, Some(5), None]);
        assert!(here.fit([1, 2, 4, 5].into_iter()));
        assert_eq!(here.parts, [None, Some(1), Some(2), Some(4), Some(5), None]);
        assert!(here.fit([2, 5, 7].into_iter()));
        assert_eq!(here.parts, [None, None, Some(2), None, Some(5), Some(7)]);
    }

    #[test]
    fn a_creature_that_stays_has_no_change() {
        let studio = crate::Studio::new(crate::clawed_arm());
        let mut shape = Shape::new(studio.seen());
        assert!(shape.update(studio.seen()).is_none());
        assert!(!Change::all().is_none());
    }

    #[test]
    fn a_full_room_says_so() {
        let mut here = room(&[Some(1), Some(2)]);
        assert!(!here.fit([1, 3, 2].into_iter()));
        assert_eq!(here.parts, [Some(1), Some(2)]);
    }

    #[test]
    fn they_stay_in_order() {
        let mut here = room(&[None, Some(3), None, None, Some(1), None, None]);
        assert!(here.fit([1, 2, 3].into_iter()));
        let order: Vec<_> = here.parts.iter().flatten().copied().collect();
        assert_eq!(order, [1, 2, 3]);
    }
}
