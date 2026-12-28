// Draws the map. Needs map.wgsl with a map that can be written to, and field.wgsl.

// See `solid` in viewport.wgsl.
@group(0) @binding(11) var solid_samples: texture_storage_3d<r16float, write>;

// How many pages are taken.
@group(0) @binding(12) var<storage, read_write> pages: atomic<u32>;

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
    let count = u32(head_data[4]);
    let is_whole = is_one_skin();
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
            // Skin that bends as one piece can come from any bone, and be near any plate.
            if is_whole {
                if segments[i].strand != 0u {
                    marked |= 1u << bit;
                }
                rise = max(rise, segments[i].rise);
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
    if is_whole {
        clay = -1e6;
    }
    map[to + CELL_FOLDS] = bitcast<u32>(folds + sqrt(sqrt(creases)));

    // Webs and heads only bring the skin closer, and are always looked at.
    let web_count = arrayLength(&webs);
    for (var i = 0u; i < web_count; i++) {
        let away = (distance(c, webs[i].center) - webs[i].radius) / webs[i].steep;
        if away < d + webs[i].softness {
            d = min(d, web_distance(i, c));
        }
    }
    let melted = with_heads(c, d, steepest, 0u, u32(head_data[0]));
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
    map[to + CELL_WARP] = 0u;
    map[to + CELL_ROOM] = bitcast<u32>(room_of(flesh_in(c, map_number(MAP_SLOPE), 0u)));
}

@compute @workgroup_size(4, 4, 4)
fn map_cells(@builtin(global_invocation_id) cell: vec3u, @builtin(workgroup_id) block: vec3u) {
    let size = vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]);
    let edge = map_number(MAP_EDGE);
    let c = map_low() + (vec3f(cell) + 0.5) * edge;
    let parent = block_words(block);
    let words = map[MAP_CELL_WORDS];
    let to = map[MAP_CELLS] + (cell.x + size.x * (cell.y + size.y * cell.z)) * words;
    let middle = map_low() + (vec3f(block) + 0.5) * 4.0 * edge;
    let room = map_number(parent + CELL_ROOM) - distance(c, middle);
    let flesh = flesh_in(c, map_number(MAP_SLOPE), parent);
    map[to + CELL_DISTANCE] = bitcast<u32>(flesh.distance);
    map[to + CELL_STEEP] = bitcast<u32>(1.0);
    map[to + CELL_WARP] = 0u;
    // Out in the open the block says enough about the rest.
    if room > 4.0 * edge {
        for (var i = 1u; i < words; i++) {
            if i != CELL_DISTANCE && i != CELL_STEEP && i != CELL_WARP {
                map[to + i] = map[parent + i];
            }
        }
        map[to + CELL_ROOM] = bitcast<u32>(room);
        return;
    }
    mark(to, parent, c, 0.8661 * edge, false);
    map[to + CELL_ROOM] = bitcast<u32>(max(room, room_of(flesh)));
}

// The distance at the middle of a cell, or of the last one before the border.
fn middle_distance(cell: vec3i) -> f32 {
    let size = vec3i(vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]));
    let there = clamp(cell, vec3i(0), size - 1);
    let i = u32(there.x + size.x * (there.y + size.y * there.z));
    return map_number(map[MAP_CELLS] + i * map[MAP_CELL_WORDS] + CELL_DISTANCE);
}

// How steep the distance gets around a cell, going by the middles of those next to it.
fn steep_around(cell: vec3i) -> f32 {
    let here = middle_distance(cell);
    var steep = 0.0;
    for (var i = 0; i < 27; i++) {
        let step = vec3i(i % 3, i / 3 % 3, i / 9) - 1;
        if i != 13 {
            steep = max(steep, abs(middle_distance(cell + step) - here) / length(vec3f(step)));
        }
    }
    return max(steep / map_number(MAP_EDGE), 1.0);
}

// Whether the skin can be in a cell. From the middle to a corner, and somewhat more.
fn has_skin(to: u32, around: f32) -> bool {
    return abs(map_number(to + CELL_DISTANCE)) < 1.2 * map_number(MAP_EDGE) * around;
}

var<workgroup> page: u32;

// Finds out where the skin in a cell was before it bent, so that nothing else has to.
@compute @workgroup_size(CELL_WARPS, CELL_WARPS, CELL_WARPS)
fn map_warps(
    @builtin(local_invocation_id) local: vec3u,
    @builtin(workgroup_id) cell: vec3u,
) {
    let size = vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]);
    let edge = map_number(MAP_EDGE);
    let to = map[MAP_CELLS] + (cell.x + size.x * (cell.y + size.y * cell.z)) * map[MAP_CELL_WORDS];
    if !has_skin(to, steep_around(vec3i(cell))) {
        return;
    }
    if all(local == vec3u(0u)) {
        page = map[MAP_WARPS] + atomicAdd(&pages, 1u) * WARP_WORDS;
    }
    workgroupBarrier();
    if page + WARP_WORDS > arrayLength(&map) {
        return;
    }
    let p = map_low() + (vec3f(cell) + vec3f(local) / f32(CELL_WARPS - 1u)) * edge;
    let back = skin_back(p, true);
    let at = page + 4u * (local.x + CELL_WARPS * (local.y + CELL_WARPS * local.z));
    map[at] = bitcast<u32>(back.x);
    map[at + 1u] = bitcast<u32>(back.y);
    map[at + 2u] = bitcast<u32>(back.z);
    map[at + 3u] = back_hold | (u32(min(back_room * WARP_ROOM, 65535.0)) << 16u);
    if all(local == vec3u(0u)) {
        map[to + CELL_WARP] = page;
    }
}

const SAMPLES = CELL_SAMPLES * CELL_SAMPLES * CELL_SAMPLES;
var<workgroup> samples: array<f32, SAMPLES>;
var<workgroup> steepest_sample: atomic<u32>;

fn sample_index(at: vec3u) -> u32 {
    return at.x + CELL_SAMPLES * (at.y + CELL_SAMPLES * at.z);
}

// Fills `solid`: near the skin with what the distance is, and further out, where it changes
// little, with something in between the middles of the cells.
@compute @workgroup_size(CELL_SAMPLES, CELL_SAMPLES, CELL_SAMPLES)
fn map_samples(
    @builtin(global_invocation_id) id: vec3u,
    @builtin(local_invocation_id) local: vec3u,
    @builtin(workgroup_id) cell: vec3u,
) {
    let size = vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]);
    let edge = map_number(MAP_EDGE);
    let to = map[MAP_CELLS] + (cell.x + size.x * (cell.y + size.y * cell.z)) * map[MAP_CELL_WORDS];
    let around = steep_around(vec3i(cell));
    let is_near = has_skin(to, around);
    var d = 0.0;
    if is_near {
        let p = map_low() + (vec3f(id) + 0.5) * edge / f32(CELL_SAMPLES);
        near_is_enough = true;
        d = flesh_in(p, map_number(MAP_SLOPE), to).distance;
    } else {
        let spot = (vec3f(id) + 0.5) / f32(CELL_SAMPLES) - 0.5;
        let first = floor(spot);
        let share = spot - first;
        for (var i = 0; i < 8; i++) {
            let corner = vec3i(i & 1, (i >> 1u) & 1, i >> 2u);
            let weights = mix(1.0 - share, share, vec3f(corner));
            d += weights.x * weights.y * weights.z * middle_distance(vec3i(first) + corner);
        }
    }
    textureStore(solid_samples, id, vec4f(d, 0.0, 0.0, 0.0));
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
    let steep = max(length(change) * f32(CELL_SAMPLES) / edge, around);
    // Positive numbers are in the same order as their bits.
    atomicMax(&steepest_sample, bitcast<u32>(steep));
    workgroupBarrier();
    if all(local == vec3u(0u)) {
        map[to + CELL_STEEP] = atomicLoad(&steepest_sample);
    }
}
