// Draws the map. Needs map.wgsl with a map that can be written to, and field.wgsl.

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

// How big a ball around `c` has nothing in it.
fn room_at(c: vec3f, cell: u32) -> f32 {
    let flesh = flesh_in(c, map_number(MAP_SLOPE), cell);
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
    map[to + CELL_ROOM] = bitcast<u32>(room_at(c, 0u));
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
    // Out in the open the block says enough.
    if room > 4.0 * edge {
        for (var i = 1u; i < words; i++) {
            map[to + i] = map[parent + i];
        }
        map[to + CELL_ROOM] = bitcast<u32>(room);
        return;
    }
    mark(to, parent, c, 0.8661 * edge, false);
    map[to + CELL_ROOM] = bitcast<u32>(max(room, room_at(c, parent)));
}
