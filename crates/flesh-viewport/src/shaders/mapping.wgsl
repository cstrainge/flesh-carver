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

// Marks what can matter within `r` of `c` out of what `parent` has marked. The same walk as
// `flesh_near`, but each part gets the benefit of the doubt. A block also marks what its
// clay can come from.
fn mark(to: u32, parent: u32, c: vec3f, r: f32, is_block: bool) {
    let steepest = map_number(MAP_SLOPE);
    let doubt = steepest * r;
    let beyond = r + MAP_BEYOND * map_number(MAP_EDGE);
    var nearest_group = 1e6;
    var group = 0u;
    var d = 1e6;
    var under = 1e6;
    var strand = 0u;
    var folds = 0.0;
    var creases = 0.0;
    // How far it is at least to the skin of a part with clay on it.
    var clay = 1e6;
    var rise = 0.0;
    if parent != 0u {
        folds = map_number(parent + CELL_FOLDS);
    }
    let count = arrayLength(&segments);
    let words = map[MAP_SEGMENT_WORDS];
    for (var word = 0u; word < words; word++) {
        var marked = 0u;
        for (var bit = 0u; bit < 32u; bit++) {
            let i = word * 32u + bit;
            if i >= count {
                break;
            }
            if parent != 0u && (map[parent + CELL_MASKS + word] & (1u << bit)) == 0u {
                continue;
            }
            if segments[i].fold_height > 0.0 {
                let line = segments[i].fold_along;
                let from_center = c - segments[i].fold_center;
                let on_line = clamp(dot(from_center, line) / max(dot(line, line), 1e-20), -1.0, 1.0);
                if length(from_center - line * on_line) - segments[i].fold_radius < beyond {
                    marked |= 1u << bit;
                } else if segments[i].is_contact != 0u {
                    let high = segments[i].fold_height;
                    creases += high * high * high * high;
                } else {
                    folds += segments[i].fold_height;
                }
            }
            if segments[i].is_contact != 0u {
                continue;
            }
            if segments[i].group != group {
                group = segments[i].group;
                nearest_group = min(nearest_group, d);
                d = 1e6;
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
            let close = d + reach + doubt;
            let limit = min(close, nearest_group + softness + reach + doubt);
            rise = max(rise, segments[i].rise);
            let at_least = length(c - segments[i].center) - segments[i].reach;
            if at_least - r >= limit {
                clay = min(clay, at_least - segments[i].rise - softness);
                continue;
            }
            var ball = 1e6;
            if strand == 0u {
                ball = start_ball(i, c);
            }
            let away = segment_distance(i, c);
            if away - doubt < close {
                marked |= 1u << bit;
            }
            clay = min(clay, away - segments[i].rise - softness);
            d = min(d, smooth_min(under, away, softness, ball, segments[i].seam));
        }
        map[to + CELL_MASKS + word] = marked;
    }
    d = min(d, nearest_group);
    map[to + CELL_FOLDS] = bitcast<u32>(folds + sqrt(sqrt(creases)));

    // Webs and heads only bring the skin closer, and are always looked at.
    let web_count = arrayLength(&webs);
    for (var i = 0u; i < web_count; i++) {
        let away = (distance(c, webs[i].center) - webs[i].radius) / webs[i].steep;
        if away < d + webs[i].softness {
            d = min(d, web_distance(i, c));
        }
    }
    let melted = with_heads(c, d, steepest);
    var skin = melted.distance;
    let soft_doubt = melted.slope * r;
    let plate_count = arrayLength(&plates);
    let plate_words = map[MAP_CELL_WORDS] - CELL_MASKS - words;
    for (var word = 0u; word < plate_words; word++) {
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
            margin = max(margin, 2.6 * plates[i].thickness * plates[i].torn);
            let steep = max(plates[i].slope, 1.0);
            let close = skin + margin + soft_doubt + (steep - 1.0) * (beyond - r);
            if distance(c, plates[i].center) - plates[i].radius - r >= close {
                continue;
            }
            let hard = plate_distance(i, in_plate(i, c));
            if hard - steep * r < close {
                marked |= 1u << bit;
                rise = max(rise, plates[i].rise);
                clay = min(clay, hard - plates[i].rise - margin);
            }
            skin = min(skin, hard + plates[i].peel + plates[i].stray);
        }
        map[to + CELL_MASKS + words + word] = marked;
    }

    // Clay cannot be closer than the skin that it can be on.
    let least = min(rise, max(d + 2.0 * doubt - clay, 0.0));
    let clay_reach = max(least, clay_number(CLAY_OTHERS)) + clay_number(CLAY_VOXEL);
    map[to + CELL_CLAY] = bitcast<u32>(clay_reach);

    var is_scarred = 0u;
    if arrayLength(&scar_points) >= 2u && (parent == 0u || map[parent + CELL_SCARRED] != 0u) {
        for (var i = 0u; i < arrayLength(&scar_chunks); i++) {
            if distance(c, scar_chunks[i].center) - scar_chunks[i].radius < beyond {
                is_scarred = 1u;
                break;
            }
        }
    }
    map[to + CELL_SCARRED] = is_scarred;
}

// How big a ball has nothing in it around where `flesh` is from.
fn room_of(flesh: Flesh) -> f32 {
    return min((flesh.distance - map_number(MAP_SCARS)) / flesh.slope, flesh.horizon);
}

fn block_words(block: vec3u) -> u32 {
    let blocks = vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]) / 4u;
    return MAP_HEAD + (block.x + blocks.x * (block.y + blocks.y * block.z)) * map[MAP_CELL_WORDS];
}

@compute @workgroup_size(4, 4, 4)
fn map_blocks(@builtin(global_invocation_id) block: vec3u) {
    if any(block * 4u >= vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u])) {
        return;
    }
    let edge = 4.0 * map_number(MAP_EDGE);
    let c = map_low() + (vec3f(block) + 0.5) * edge;
    let to = block_words(block);
    mark(to, 0u, c, 0.8661 * edge, true);
    let flesh = flesh_in(c, map_number(MAP_SLOPE), 0u);
    map[to + CELL_ROOM] = bitcast<u32>(room_of(flesh));
    map[to + CELL_DISTANCE] = bitcast<u32>(flesh.distance);
}

// The distance at the middle of a cell that is far from the skin, where nobody measured it.
const FAR = 1e5;
// Closer than this many cells to the skin rays look at the flesh itself. Further away it is
// enough to know what can matter in the whole block.
const MAP_CLOSE = 1.5;

@compute @workgroup_size(4, 4, 4)
fn map_cells(@builtin(global_invocation_id) cell: vec3u, @builtin(workgroup_id) block: vec3u) {
    let edge = map_number(MAP_EDGE);
    let c = map_low() + (vec3f(cell) + 0.5) * edge;
    let parent = block_words(block);
    let words = map[MAP_CELL_WORDS];
    let to = cell_words(cell);
    let middle = map_low() + (vec3f(block) + 0.5) * 4.0 * edge;
    let steepest = map_number(MAP_SLOPE);
    var room = map_number(parent + CELL_ROOM) - distance(c, middle);
    // Out in the open, and deep inside.
    let deep = map_number(parent + CELL_DISTANCE) + steepest * (distance(c, middle) + 4.0 * edge);
    var is_close = room <= 4.0 * edge && deep >= 0.0;
    var d = FAR;
    if is_close {
        let flesh = flesh_in(c, steepest, parent);
        d = flesh.distance;
        room = max(room, room_of(flesh));
        is_close = room <= MAP_CLOSE * edge && d + steepest * MAP_CLOSE * edge >= 0.0;
    }
    if is_close {
        mark(to, parent, c, 0.8661 * edge, false);
    } else {
        for (var i = 0u; i < words; i++) {
            map[to + i] = map[parent + i];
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
    // Far away it is at least the room there.
    return select(d, map_number(to + CELL_ROOM), d == FAR);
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
fn map_near(@builtin(global_invocation_id) cell: vec3u) {
    let to = cell_words(cell);
    let around = steep_around(cell);
    // As far as from the middle to a corner, and somewhat more.
    let is_near = abs(map_number(to + CELL_DISTANCE)) < map_number(MAP_EDGE) * around;
    map[to + CELL_STEEP] = bitcast<u32>(around);
    map[to + CELL_NEAR] = u32(is_near);
}

fn is_near(cell: vec3u) -> bool {
    return map[cell_words(cell) + CELL_NEAR] != 0u;
}

// Lists those cells, and the ones next to them, whose samples are in between as well.
@compute @workgroup_size(4, 4, 4)
fn map_list(@builtin(global_invocation_id) cell: vec3u) {
    let d = middle_distance(vec3i(cell));
    textureStore(rough_samples, cell, vec4f(d, 0.0, 0.0, 0.0));
    let last = vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]) - 1u;
    var is_listed = false;
    for (var i = 0u; i < 27u && !is_listed; i++) {
        let there = vec3u(i % 3u, i / 3u % 3u, i / 9u) + cell;
        // One lower, but not below 0 or past the border.
        is_listed = is_near(min(max(there, vec3u(1u)) - 1u, last));
    }
    if is_listed {
        let at = atomicAdd(&list.count, 1u);
        list.cells[at] = cell.x | (cell.y << 10u) | (cell.z << 20u);
        atomicMax(&list.rows, at / LIST_ROW + 1u);
    }
}

const SAMPLES = CELL_SAMPLES * CELL_SAMPLES * CELL_SAMPLES;
var<workgroup> samples: array<f32, SAMPLES>;
var<workgroup> steepest_sample: atomic<u32>;

fn sample_index(at: vec3u) -> u32 {
    return at.x + CELL_SAMPLES * (at.y + CELL_SAMPLES * at.z);
}

// Fills `solid` in the cells on the list: near the skin with what the distance is, and next to
// that with something in between the middles of the cells.
@compute @workgroup_size(CELL_SAMPLES, CELL_SAMPLES, CELL_SAMPLES)
fn map_samples(
    @builtin(local_invocation_id) local: vec3u,
    @builtin(workgroup_id) group: vec3u,
) {
    let at = group.x + LIST_ROW * group.y;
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
        d = flesh_in(p, map_number(MAP_SLOPE), to).distance;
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

    var change = vec3f(0.0);
    for (var i = 0; i < 3; i++) {
        var next = local;
        next[i] += 1u;
        if next[i] < CELL_SAMPLES {
            change[i] = samples[sample_index(next)] - d;
        }
    }
    let steep = length(change) * f32(CELL_SAMPLES) / edge;
    // Positive numbers are in the same order as their bits.
    atomicMax(&steepest_sample, bitcast<u32>(max(steep, around)));
    workgroupBarrier();
    if is_used && is_close && all(local == vec3u(0u)) {
        map[to + CELL_STEEP] = atomicLoad(&steepest_sample);
    }
}
