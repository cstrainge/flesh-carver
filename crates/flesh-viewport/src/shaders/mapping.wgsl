// Draws the map. Needs map.wgsl with a map that can be written to, and field.wgsl.

// See `solid` in viewport.wgsl.
@group(0) @binding(11) var solid_samples: texture_storage_3d<r16float, write>;
// See `rough` there.
@group(0) @binding(12) var rough_samples: texture_storage_3d<r16float, write>;

// The cells to fill in, in rows of workgroups. It starts with how many of those there are.
const LIST_ROW = 256u;
struct List {
    row: u32,
    rows: atomic<u32>,
    one: u32,
    count: atomic<u32>,
    cells: array<u32>,
}
@group(0) @binding(13) var<storage, read_write> list: List;

// What is different from the last time: whether that may be all, how many spheres there are, a
// bit for everything that has a mark, and then the spheres. `Change` in change.rs.
const CHANGE_ALL = 0u;
const CHANGE_SPHERES = 1u;
// Which row of the list comes first, and which layer of blocks.
const CHANGE_ROW = 2u;
const CHANGE_LAYER = 3u;
const CHANGE_MARKS = 4u;
@group(0) @binding(14) var<storage, read> changes: array<u32>;

fn change_number(i: u32) -> f32 {
    return bitcast<f32>(changes[i]);
}

// The pages about bent skin: how many of them were ever taken, how many of those are free
// again, and which.
struct Pages {
    next: atomic<u32>,
    free: atomic<i32>,
    which: array<u32>,
}
@group(0) @binding(18) var<storage, read_write> pages: Pages;
// The marked segments with flesh, group by group, and where each group starts.
const MOST_KEPT = 512u;
const MOST_GROUPS = 32u;
var<private> kept: array<u32, MOST_KEPT>;
// How far each of them is at least.
var<private> kept_least: array<f32, MOST_KEPT>;
var<private> kept_from: array<u32, MOST_GROUPS + 1u>;

// Whether one group has all that another has, and at least as much of each bone. Then it is
// as close to everything, and the other one makes no difference.
fn covers(group: u32, other: u32) -> bool {
    var at = kept_from[group];
    let end = kept_from[group + 1u];
    for (var i = kept_from[other]; i < kept_from[other + 1u] && spend(); i++) {
        let part = segments[kept[i]].part;
        while at < end && spend() && segments[kept[at]].part != part {
            at++;
        }
        if at >= end {
            return false;
        }
        let span = segments[kept[i]].span;
        let whole = segments[kept[at]].span;
        if span.x < whole.x || span.y > whole.y {
            return false;
        }
        at++;
    }
    return true;
}

// Takes back the marks of groups that make no difference here. Limbs that are fused are in
// many groups, which are only different elsewhere.
fn thin_out(to: u32, groups: u32) {
    var gone = 0u;
    for (var other = 0u; other < groups; other++) {
        for (var group = 0u; group < groups && spend(); group++) {
            if group == other || (gone & (1u << group)) != 0u || !covers(group, other) {
                continue;
            }
            gone |= 1u << other;
            for (var i = kept_from[other]; i < kept_from[other + 1u] && spend(); i++) {
                let segment = kept[i];
                // Its fold is in no other group.
                if segments[segment].fold_height == 0.0 {
                    map[to + CELL_MASKS + segment / 32u] &= ~(1u << (segment % 32u));
                }
            }
            break;
        }
    }
}

// Takes back the marks of parts that turned out to be too far away to matter, once it is known how
// near the flesh is at `most`. Those that came before the nearest one got marked as well.
fn drop_far(to: u32, count: u32, most: f32, softest: f32) {
    for (var i = 0u; i < count && spend(); i++) {
        let segment = kept[i];
        // A part pulls on one that pulls on another, so not just its own softness counts.
        let is_far = kept_least[i] >= most + segments[segment].softness + 2.0 * softest;
        if is_far && segments[segment].fold_height == 0.0 {
            map[to + CELL_MASKS + segment / 32u] &= ~(1u << (segment % 32u));
        }
    }
}

// How far a part is at least from where it can pull on any other. A ball around a long limb would
// be mostly empty, so this goes by a round rod.
fn clear_of(i: u32, p: vec3f) -> f32 {
    let from_start = p - segments[i].start;
    let along = clamp(dot(from_start, segments[i].axis), 0.0, segments[i].length);
    let thick = segments[i].reach - 0.5 * segments[i].length;
    return distance(from_start, segments[i].axis * along) - thick - map_number(MAP_PULL);
}

// How steep the flesh is at most as far as `reach` from `c`. One steep part, such as an ear, says
// nothing about the rest of a body.
fn steep_near(c: vec3f, reach: f32) -> f32 {
    let p = undrifted(c);
    var steep = map_number(MAP_LEAST_SLOPE);
    for (var i = 0u; i < sizes.segments && spend(); i++) {
        if segments[i].steep > steep && segments[i].is_contact == 0u
            && clear_of(i, p) < reach {
            steep = segments[i].steep;
        }
    }
    return min(steep, map_number(MAP_SLOPE));
}

// How big a ball around `c` has nothing in it, where the flesh is `away` from. Each part either
// is not in there, or comes closer no faster than it is steep and `extra`.
fn free_around(c: vec3f, away: f32, extra: f32) -> f32 {
    let p = undrifted(c);
    var free = away / (map_number(MAP_LEAST_SLOPE) + extra);
    for (var i = 0u; i < sizes.segments && spend(); i++) {
        if segments[i].is_contact == 0u {
            free = min(free, max(away / (segments[i].steep + extra), clear_of(i, p)));
        }
    }
    return free;
}

// Marks what can matter within `r` of `c` out of what `parent` has marked. The same walk as
// `flesh_near`, but each part gets the benefit of the doubt. A block also marks what its
// clay can come from.
fn mark(to: u32, parent: u32, here: vec3f, r: f32, is_block: bool) {
    let beyond = r + MAP_BEYOND * map_number(MAP_EDGE);
    let steepest = map_number(MAP_SLOPE) * press_steep(here, beyond);
    let doubt = steepest * r;
    // Flesh is measured where its skin was before it moved, which can be further apart there.
    let c = undrifted(here);
    let moved_steep = drift_steep_near(here, beyond);
    let wide = r * moved_steep;
    let wide_beyond = beyond * moved_steep;
    var nearest_group = 1e6;
    var group = 0u;
    var d = 1e6;
    var under = 1e6;
    // The flesh so far is no further than this from anywhere in the ball: all of it, the groups
    // before, and the group at hand.
    var most = 1e6;
    var most_before = 1e6;
    var most_here = 1e6;
    var strand = 0u;
    // How far it is at least to the skin of a part with clay on it.
    var clay = 1e6;
    var rise = 0.0;
    let count = sizes.segments;
    let is_whole = is_one_skin();
    // Whether it is on the inside of a bent joint, and how far the flesh of the bones is at most.
    var has_crease = false;
    var bones = 1e6;
    if is_whole {
        has_crease = skin_crease(c, wide_beyond) > 0.0;
    }
    let words = sizes.map;
    var kept_count = 0u;
    var softest = 0.0;
    var groups = 0u;
    var kept_group = 0u;
    for (var word = 0u; word < words && spend(); word++) {
        var marked = 0u;
        for (var bit = 0u; bit < 32u; bit++) {
            let i = word * 32u + bit;
            if i >= count {
                break;
            }
            if parent != 0u && (map[parent + CELL_MASKS + word] & (1u << bit)) == 0u {
                continue;
            }
            // Skin that bends as one piece can come from any bone, and be near any plate.
            if is_whole {
                if segments[i].strand != 0u {
                    marked |= 1u << bit;
                } else if has_crease && segments[i].is_contact == 0u {
                    // There each bone has its own flesh as well.
                    let slack = 2.0 * segments[i].softness;
                    if length(c - segments[i].center) - segments[i].reach - wide < bones + slack {
                        let away = segment_distance(i, c);
                        let doubt = segments[i].steep * wide;
                        if away - doubt < bones + slack {
                            marked |= 1u << bit;
                        }
                        bones = min(bones, away + doubt);
                    }
                }
                rise = max(rise, segments[i].rise);
                continue;
            }
            if segments[i].fold_height > 0.0 {
                let line = segments[i].fold_along;
                let from_center = c - segments[i].fold_center;
                let on_line = clamp(dot(from_center, line) / max(dot(line, line), 1e-20), -1.0, 1.0);
                if length(from_center - line * on_line) - segments[i].fold_radius < wide_beyond {
                    marked |= 1u << bit;
                }
            }
            if segments[i].is_contact != 0u {
                continue;
            }
            if segments[i].group != group {
                group = segments[i].group;
                nearest_group = min(nearest_group, d);
                most_before = min(most_before, most_here);
                d = 1e6;
                most_here = 1e6;
                strand = 0u;
            }
            if segments[i].strand == 0u || segments[i].strand != strand {
                strand = segments[i].strand;
                under = d;
            }
            let softness = segments[i].softness;
            var reach = softness;
            if is_block {
                reach += segments[i].rise;
            }
            // The second limit is not exact, so where that leaves a part out has to be the
            // same as without a map.
            let close = min(d + doubt, most_here) + reach;
            let before = min(nearest_group + doubt, most_before);
            let limit = min(close, before + softness + reach);
            rise = max(rise, segments[i].rise);
            let at_least = length(c - segments[i].center) - segments[i].reach;
            if at_least - wide >= limit {
                clay = min(clay, at_least - wide - segments[i].rise - softness);
                continue;
            }
            var ball = 1e6;
            if strand == 0u {
                ball = start_ball(i, c);
            }
            let away = segment_distance(i, c);
            let least = away - segments[i].steep * wide;
            if least < close {
                marked |= 1u << bit;
                if groups == 0u || kept_group != group {
                    kept_group = group;
                    if groups < MOST_GROUPS {
                        kept_from[groups] = min(kept_count, MOST_KEPT);
                    }
                    groups++;
                }
                if kept_count < MOST_KEPT {
                    kept[kept_count] = i;
                    kept_least[kept_count] = least;
                    softest = max(softest, softness);
                }
                kept_count++;
            }
            clay = min(clay, least - segments[i].rise - softness);
            most_here = min(most_here, away + segments[i].steep * wide);
            d = min(d, smooth_min(under, away, softness, ball, segments[i].seam));
        }
        map[to + CELL_MASKS + word] = marked;
    }
    if groups > 0u && groups <= MOST_GROUPS && kept_count <= MOST_KEPT {
        kept_from[groups] = kept_count;
        thin_out(to, groups);
        // Not in a block, or its cells would take groups for the same that are not.
        if !is_block {
            drop_far(to, kept_count, min(most_here, most_before), softest);
        }
    }
    d = min(d, nearest_group);
    if is_whole {
        clay = -1e6;
    }
    most = min(d + doubt, min(most_here, most_before));

    // Webs and heads only bring the skin closer, and are always looked at.
    let web_count = count_webs();
    for (var i = 0u; i < web_count && spend(); i++) {
        let away = (distance(c, webs[i].center) - webs[i].radius) / webs[i].steep;
        if away < d + webs[i].softness {
            d = min(d, web_distance(i, c));
        }
    }
    let melted =
        with_heads(here, Pulled(c, 1.0, 1e6, 0u, c, c), d, steepest, 0u, count_heads());
    var skin = melted.distance;
    // Everything after this only brings the skin closer.
    let soft_doubt = min(melted.slope * r, max(most - skin, 0.0));
    let plate_count = count_plates();
    let plate_words = map[MAP_CELL_WORDS] - CELL_MASKS - words;
    for (var word = 0u; word < plate_words && spend(); word++) {
        var marked = 0u;
        for (var bit = 0u; bit < 32u; bit++) {
            let i = word * 32u + bit;
            if i >= plate_count {
                break;
            }
            let there = CELL_MASKS + words + word;
            if parent != 0u && (map[parent + there] & (1u << bit)) == 0u {
                continue;
            }
            // Further away than this it neither lifts the skin nor colors it.
            var margin = max(plates[i].softness + plates[i].stray - plates[i].peel, 0.0);
            margin = max(margin, plates[i].rise);
            // Flesh swells up around it that far out, also where the skin is well above here.
            let collar = plates[i].collar;
            margin = max(margin, collar);
            margin = max(margin, 2.6 * plates[i].thickness * plates[i].torn);
            let steep = max(plates[i].slope, 1.0);
            let close = max(skin + margin + soft_doubt, collar) + (steep - 1.0) * (beyond - r);
            if distance(here, plates[i].center) - plates[i].radius - r >= close {
                continue;
            }
            let hard = plate_distance(i, in_plate(i, here));
            if hard - steep * r < close {
                marked |= 1u << bit;
                rise = max(rise, plates[i].rise);
                clay = min(clay, hard - plates[i].rise - margin);
            }
            skin = min(skin, hard + plates[i].peel + plates[i].stray) - plates[i].bulge;
        }
        map[to + CELL_MASKS + words + word] = marked;
    }

    // Clay cannot be closer than the skin that it can be on.
    let least = min(rise, max(min(most, d + doubt) - clay, 0.0));
    let clay_reach = max(least, clay_number(CLAY_OTHERS)) + clay_number(CLAY_VOXEL);
    map[to + CELL_CLAY] = bitcast<u32>(clay_reach);
}

// How big a ball has nothing in it around `p`, where `flesh` is from.
fn room_of(p: vec3f, flesh: Flesh) -> f32 {
    let room = min((flesh.distance - map_number(MAP_SCARS)) / flesh.slope, flesh.horizon);
    return room_above_press(p, room);
}

fn block_words(block: vec3u) -> u32 {
    let blocks = blocks_size();
    return MAP_HEAD + (block.x + blocks.x * (block.y + blocks.y * block.z)) * map[MAP_CELL_WORDS];
}

fn blocks_size() -> vec3u {
    return vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]) / 4u;
}

// Whether anything is different from the last time in a block that starts at `old`, and is now
// at `fresh`. All that can matter in it is marked, so if those marks are the same, and what they
// stand for is as well, all of its cells are.
fn has_changed(old: u32, fresh: u32, c: vec3f, r: f32) -> bool {
    if changes[CHANGE_ALL] != 0u {
        return true;
    }
    if map_number(fresh + CELL_SLOPE) > map_number(old + CELL_SLOPE) {
        return true;
    }
    let end = map[MAP_CELL_WORDS];
    for (var i = CELL_MASKS; i < end && spend(); i++) {
        let before = map[old + i];
        let after = map[fresh + i];
        if before != after || (after & changes[CHANGE_MARKS + i - CELL_MASKS]) != 0u {
            return true;
        }
    }
    // Webs, heads, eyes and clay have no marks.
    let d = max(max(map_number(old + CELL_DISTANCE), map_number(fresh + CELL_DISTANCE)), 0.0);
    let first = CHANGE_MARKS + map[MAP_CELL_WORDS] - CELL_MASKS;
    let spheres = changes[CHANGE_SPHERES];
    for (var i = 0u; i < spheres && spend(); i++) {
        let at = first + 4u * i;
        let middle = vec3f(change_number(at), change_number(at + 1u), change_number(at + 2u));
        if distance(middle, c) - change_number(at + 3u) < 2.0 * r + d {
            return true;
        }
    }
    return false;
}

@compute @workgroup_size(4, 4, 4)
fn map_blocks(@builtin(global_invocation_id) block: vec3u) {
    count_all();
    if any(block >= blocks_size()) {
        return;
    }
    is_mapping = true;
    let edge = 4.0 * map_number(MAP_EDGE);
    let c = map_low() + (vec3f(block) + 0.5) * edge;
    let to = block_words(block);
    let fresh = to - MAP_HEAD + map[MAP_FRESH];
    mark(fresh, 0u, c, 0.8661 * edge, true);
    // For its cells, and as far out as they go by it.
    let near = (0.8661 + 1.0) * edge;
    map[fresh + CELL_SLOPE] = bitcast<u32>(steep_near(c, near * press_steep(c, near)));
    // One time for how far away folds are, and one for what else makes it steeper than its parts.
    // Both in one place, or graphics cards take longer to get this ready.
    let pressed = press_steep(c, 0.0);
    var flesh: Flesh;
    var horizon = 1e6;
    for (var i = 0; i < 2; i++) {
        let slope = select(map_number(MAP_LEAST_SLOPE), map_number(MAP_SLOPE), i == 0);
        flesh = flesh_in(c, slope * pressed, 0u);
        horizon = min(horizon, flesh.horizon);
    }
    let away = flesh.distance - map_number(MAP_SCARS);
    let extra = flesh.slope / pressed - map_number(MAP_LEAST_SLOPE);
    let free = min(free_around(c, away, extra) / pressed, horizon);
    map[fresh + CELL_ROOM] = bitcast<u32>(room_above_press(c, free));
    map[fresh + CELL_DISTANCE] = bitcast<u32>(flesh.distance);
    map[fresh + BLOCK_CHANGED] = u32(has_changed(to, fresh, c, 0.8661 * edge));
    let end = map[MAP_CELL_WORDS];
    for (var i = 0u; i < end && spend(); i++) {
        if i != BLOCK_TOUCHED {
            map[to + i] = map[fresh + i];
        }
    }
}

@compute @workgroup_size(4, 4, 4)
fn map_touched(@builtin(global_invocation_id) block: vec3u) {
    count_all();
    let size = blocks_size();
    if any(block >= size) {
        return;
    }
    // More may have been taken last time than there were.
    if all(block == vec3u(0u)) {
        atomicMax(&pages.free, 0);
    }
    var is_touched = false;
    for (var i = 0u; i < 27u && !is_touched; i++) {
        let there = max(block + vec3u(i % 3u, i / 3u % 3u, i / 9u), vec3u(1u)) - 1u;
        is_touched = map[block_words(min(there, size - 1u)) + BLOCK_CHANGED] != 0u;
    }
    map[block_words(block) + BLOCK_TOUCHED] = u32(is_touched);
}

// The distance at the middle of a cell that is far from the skin, where nobody measured it.
const FAR = CELL_FAR;
// Closer than this many cells to the skin rays look at the flesh itself. Further away it is
// enough to know what can matter in the whole block.
const MAP_CLOSE = 1.5;

@compute @workgroup_size(4, 4, 4)
fn map_cells(@builtin(global_invocation_id) id: vec3u, @builtin(workgroup_id) group: vec3u) {
    count_all();
    let block = group + vec3u(0u, 0u, changes[CHANGE_LAYER]);
    let cell = id + vec3u(0u, 0u, 4u * changes[CHANGE_LAYER]);
    let parent = block_words(block);
    if map[parent + BLOCK_CHANGED] == 0u {
        return;
    }
    let edge = map_number(MAP_EDGE);
    let c = map_low() + (vec3f(cell) + 0.5) * edge;
    let words = map[MAP_CELL_WORDS];
    let to = cell_words(cell);
    let middle = map_low() + (vec3f(block) + 0.5) * 4.0 * edge;
    let around = distance(c, middle) + (4.0 + MAP_CLOSE) * edge;
    let slope = map_number(parent + CELL_SLOPE);
    let steepest = slope * press_steep(c, around);
    var room = map_number(parent + CELL_ROOM) - distance(c, middle);
    // Out in the open, and deep inside.
    let deep = map_number(parent + CELL_DISTANCE) + steepest * (distance(c, middle) + 4.0 * edge);
    var is_close = room <= 4.0 * edge && deep >= 0.0;
    var d = FAR;
    if is_close {
        is_mapping = true;
        let flesh = flesh_in(c, slope * press_steep(c, 0.0), parent);
        d = flesh.distance;
        // What the block says about how steep it is holds this far out.
        room = max(room, min(room_of(c, flesh), 4.0 * edge));
        is_close = room <= MAP_CLOSE * edge && d + steepest * MAP_CLOSE * edge >= 0.0;
        if is_least && d > edge {
            // Next to what is known, it would look like a very steep place.
            d = FAR;
        }
    }
    if is_close {
        mark(to, parent, c, 0.8661 * edge, false);
    } else {
        for (var i = 0u; i < words && spend(); i++) {
            if i != CELL_NEAR {
                map[to + i] = map[parent + i];
            }
        }
    }
    map[to + CELL_ROOM] = bitcast<u32>(room);
    map[to + CELL_DISTANCE] = bitcast<u32>(d);
}

// The distance at the middle of a cell, or of the last one before the border.
fn middle_distance(cell: vec3i) -> f32 {
    let size = vec3i(vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]));
    let to = cell_words(vec3u(clamp(cell, vec3i(0), size - 1)));
    let d = map_number(to + CELL_DISTANCE);
    if d != FAR {
        return d;
    }
    // Far away it is at least the room there, and outside at least a cell.
    let room = map_number(to + CELL_ROOM);
    return select(room, max(room, map_number(MAP_EDGE)), room > 0.0);
}

// How steep the distance gets around a cell, going by the middles of those next to it.
fn steep_around(cell: vec3u) -> f32 {
    let here = map_number(cell_words(cell) + CELL_DISTANCE);
    if here == FAR {
        return 1.0;
    }
    let last = vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]) - 1u;
    var steep = 0.0;
    for (var i = 0u; i < 27u; i++) {
        let there = min(max(cell + vec3u(i % 3u, i / 3u % 3u, i / 9u), vec3u(1u)) - 1u, last);
        let d = map_number(cell_words(there) + CELL_DISTANCE);
        if d != FAR && any(there != cell) {
            steep = max(steep, abs(d - here) / distance(vec3f(there), vec3f(cell)));
        }
    }
    return max(steep / map_number(MAP_EDGE), 1.0);
}

fn cell_words(cell: vec3u) -> u32 {
    let size = vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]);
    return map[MAP_CELLS] + (cell.x + size.x * (cell.y + size.y * cell.z)) * map[MAP_CELL_WORDS];
}

// Notes which cells the skin can be in.
@compute @workgroup_size(4, 4, 4)
fn map_near(@builtin(global_invocation_id) cell: vec3u, @builtin(workgroup_id) block: vec3u) {
    count_all();
    if map[block_words(block) + BLOCK_CHANGED] == 0u {
        return;
    }
    let to = cell_words(cell);
    let around = steep_around(cell);
    // As far as from the middle to a corner, and somewhat more.
    let is_near = abs(map_number(to + CELL_DISTANCE)) < map_number(MAP_EDGE) * around;
    map[to + CELL_STEEP] = bitcast<u32>(around);
    // A cell keeps its page as long as it needs one.
    var page = map[to + CELL_NEAR] / CELL_PAGE;
    if changes[CHANGE_ALL] != 0u {
        page = 0u;
    } else if !is_near && page != 0u {
        pages.which[atomicAdd(&pages.free, 1)] = page;
        page = 0u;
    }
    map[to + CELL_NEAR] = page * CELL_PAGE + u32(is_near);
    if is_near && has_thin(to, map_low() + (vec3f(cell) + 0.5) * map_number(MAP_EDGE)) {
        map[to + CELL_NEAR] |= CELL_THIN;
    }
}

// Whether anything around a cell is about as thin as the samples are apart. Muscles do not
// count, since they lie on something.
fn has_thin(to: u32, c: vec3f) -> bool {
    let edge = map_number(MAP_EDGE);
    let thin = 1.25 * edge / f32(CELL_SAMPLES);
    // To the corners of the cell, and one sample further.
    let reach = 1.2 * edge;
    let p = undrifted(c);
    let words = sizes.map;
    for (var word = 0u; word < words && spend(); word++) {
        var bits = map[to + CELL_MASKS + word];
        while bits != 0u && spend() {
            let i = word * 32u + firstTrailingBit(bits);
            bits &= bits - 1u;
            let s = &segments[i];
            let flat = max(max((*s).section0.x, (*s).section1.x), 1.0);
            let half = min((*s).radii.x, (*s).radii.y) / sqrt(flat);
            if half < thin && (*s).is_muscle == 0u && (*s).is_contact == 0u {
                if segment_distance(i, p) < reach * (*s).steep {
                    return true;
                }
            }
        }
    }
    for (var i = 0u; i < count_webs() && spend(); i++) {
        let away = distance(p, webs[i].center) - webs[i].radius;
        if away < reach && min(webs[i].thick0, webs[i].thick1) < thin {
            if web_distance(i, p) < reach * webs[i].steep {
                return true;
            }
        }
    }
    // Every tooth ends in a point.
    for (var i = 0u; i < count_heads() && spend(); i++) {
        let at = HEAD_START + i * HEAD_SIZE;
        let size = head_data[at + 3u];
        if head_data[at + 19u] <= 0.0 || head_data[at + 25u] <= 0.0 {
            continue;
        }
        if head_teeth(at, mouth_of(at), in_head(at, c)).x * size < reach {
            return true;
        }
    }
    let plate_words = map[MAP_CELL_WORDS] - CELL_MASKS - words;
    for (var word = 0u; word < plate_words && spend(); word++) {
        var bits = map[to + CELL_MASKS + words + word];
        while bits != 0u && spend() {
            let i = word * 32u + firstTrailingBit(bits);
            bits &= bits - 1u;
            if plates[i].thickness < thin {
                if plate_distance(i, in_plate(i, c)) < reach * max(plates[i].slope, 1.0) {
                    return true;
                }
            }
        }
    }
    return false;
}

fn is_near(cell: vec3u) -> bool {
    return map[cell_words(cell) + CELL_NEAR] != 0u;
}

// Lists those cells, and the ones next to them, whose samples are in between as well.
@compute @workgroup_size(4, 4, 4)
fn map_list(@builtin(global_invocation_id) cell: vec3u, @builtin(workgroup_id) block: vec3u) {
    count_all();
    let parent = block_words(block);
    if map[parent + BLOCK_TOUCHED] == 0u {
        return;
    }
    let d = middle_distance(vec3i(cell));
    textureStore(rough_samples, cell, vec4f(d, 0.0, 0.0, 0.0));
    let last = vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]) - 1u;
    // One that has not changed still has its samples.
    var is_listed = is_near(cell);
    let is_done = is_listed && map[parent + BLOCK_CHANGED] == 0u;
    for (var i = 0u; i < 27u && !is_listed; i++) {
        let there = vec3u(i % 3u, i / 3u % 3u, i / 9u) + cell;
        // One lower, but not below 0 or past the border.
        is_listed = is_near(min(max(there, vec3u(1u)) - 1u, last));
    }
    if is_listed && !is_done {
        let at = atomicAdd(&list.count, 1u);
        list.cells[at] = cell.x | (cell.y << 10u) | (cell.z << 20u);
        atomicMax(&list.rows, at / LIST_ROW + 1u);
    }
}

fn take_page() -> u32 {
    let free = atomicSub(&pages.free, 1);
    if free > 0 {
        return pages.which[free - 1];
    }
    let next = atomicAdd(&pages.next, 1u);
    return select(0u, map[MAP_WARPS] + next * WARP_WORDS, next < map[MAP_PAGES]);
}

var<workgroup> page: u32;

// Finds out where the skin in a cell on the list was before it bent, so that nothing else has
// to.
@compute @workgroup_size(CELL_WARPS, CELL_WARPS, CELL_WARPS)
fn map_warps(
    @builtin(local_invocation_id) local: vec3u,
    @builtin(workgroup_id) group: vec3u,
) {
    count_all();
    let listed = group.x + LIST_ROW * (group.y + changes[CHANGE_ROW]);
    let is_used = listed < atomicLoad(&list.count);
    let packed = list.cells[select(0u, listed, is_used)];
    let cell = vec3u(packed, packed >> 10u, packed >> 20u) & vec3u(1023u);
    let to = cell_words(cell);
    if all(local == vec3u(0u)) {
        page = 0u;
        if is_used {
            let near = map[to + CELL_NEAR];
            page = near / CELL_PAGE;
            if near != 0u && page == 0u {
                page = take_page();
                map[to + CELL_NEAR] = near + page * CELL_PAGE;
            }
        }
    }
    workgroupBarrier();
    if page == 0u {
        return;
    }
    let edge = map_number(MAP_EDGE);
    let p = map_low() + (vec3f(cell) + vec3f(local) / f32(CELL_WARPS - 1u)) * edge;
    let back = skin_back(skin_source(p).at, true);
    let at = page + 4u * (local.x + CELL_WARPS * (local.y + CELL_WARPS * local.z));
    map[at] = bitcast<u32>(back.x);
    map[at + 1u] = bitcast<u32>(back.y);
    map[at + 2u] = bitcast<u32>(back.z);
    map[at + 3u] = back_hold | (u32(min(back_room * WARP_ROOM, 65535.0)) << 16u);
}

const SAMPLES = CELL_SAMPLES * CELL_SAMPLES * CELL_SAMPLES;
var<workgroup> samples: array<f32, SAMPLES>;
var<workgroup> steepest_sample: atomic<u32>;
var<workgroup> is_fine: atomic<u32>;
// How far four samples in a row may be off a parabola, for each unit between them. Smooth skin
// stays below that, and wrinkles that they are too far apart for do not.
const FINE = 0.02;

fn sample_index(at: vec3u) -> u32 {
    return at.x + CELL_SAMPLES * (at.y + CELL_SAMPLES * at.z);
}

// How far a row of four samples is off a parabola, or 0 if none starts at `at` along `way`.
fn bend(at: vec3u, way: vec3u) -> f32 {
    if dot(at, way) != 0u {
        return 0.0;
    }
    let first = samples[sample_index(at)];
    let second = samples[sample_index(at + way)];
    let third = samples[sample_index(at + 2u * way)];
    let last = samples[sample_index(at + 3u * way)];
    return last - 3.0 * third + 3.0 * second - first;
}

// Fills `solid` in the cells on the list: near the skin with what the distance is, and next to
// that with something in between the middles of the cells.
@compute @workgroup_size(CELL_SAMPLES, CELL_SAMPLES, CELL_SAMPLES)
fn map_samples(
    @builtin(local_invocation_id) local: vec3u,
    @builtin(workgroup_id) group: vec3u,
) {
    count_all();
    let at = group.x + LIST_ROW * (group.y + changes[CHANGE_ROW]);
    // The last row may be longer than the list.
    let is_used = at < atomicLoad(&list.count);
    let packed = list.cells[select(0u, at, is_used)];
    let cell = vec3u(packed, packed >> 10u, packed >> 20u) & vec3u(1023u);
    let id = cell * CELL_SAMPLES + local;
    let edge = map_number(MAP_EDGE);
    let to = cell_words(cell);
    let around = map_number(to + CELL_STEEP);
    let is_close = map[to + CELL_NEAR] != 0u;
    var d = 0.0;
    if is_used && is_close {
        let p = map_low() + (vec3f(id) + 0.5) * edge / f32(CELL_SAMPLES);
        near_is_enough = true;
        d = flesh_in(p, map_number(MAP_SLOPE) * press_steep(p, 0.0), to).distance;
    } else if is_used {
        let spot = (vec3f(id) + 0.5) / f32(CELL_SAMPLES) - 0.5;
        let first = floor(spot);
        let share = spot - first;
        for (var i = 0; i < 8; i++) {
            let corner = vec3i(i & 1, (i >> 1u) & 1, i >> 2u);
            let weights = mix(1.0 - share, share, vec3f(corner));
            d += weights.x * weights.y * weights.z * middle_distance(vec3i(first) + corner);
        }
    }
    if is_used {
        textureStore(solid_samples, id, vec4f(d, 0.0, 0.0, 0.0));
    }
    samples[sample_index(local)] = d;
    workgroupBarrier();

    // One by one, because writing a component by its number in a loop goes wrong on NVIDIA.
    let is_last = local + 1u >= vec3u(CELL_SAMPLES);
    let next = min(local + 1u, vec3u(CELL_SAMPLES - 1u));
    let there = vec3f(
        samples[sample_index(vec3u(next.x, local.yz))],
        samples[sample_index(vec3u(local.x, next.y, local.z))],
        samples[sample_index(vec3u(local.xy, next.z))],
    );
    let change = select(there - d, vec3f(0.0), is_last);
    let steep = length(change) * f32(CELL_SAMPLES) / edge;
    // Positive numbers are in the same order as their bits.
    atomicMax(&steepest_sample, bitcast<u32>(max(steep, around)));
    // The same for each row of four that starts here.
    let off = max(abs(bend(local, vec3u(1u, 0u, 0u))), max(abs(bend(local, vec3u(0u, 1u, 0u))), abs(bend(local, vec3u(0u, 0u, 1u)))));
    if off > FINE * edge / f32(CELL_SAMPLES) {
        atomicStore(&is_fine, 1u);
    }
    workgroupBarrier();
    if is_used && is_close && all(local == vec3u(0u)) {
        map[to + CELL_STEEP] = atomicLoad(&steepest_sample);
        if atomicLoad(&is_fine) != 0u {
            map[to + CELL_NEAR] |= CELL_FINE;
        }
    }
}
