struct View {
    eye: vec3f,
    // The most that scars add to the slope of the flesh.
    scar_slope: f32,
    // Right and up reach from the middle of the image to its edges, one unit ahead.
    right: vec3f,
    bounds_radius: f32,
    up: vec3f,
    // Width of a pixel one unit ahead.
    pixel: f32,
    forward: vec3f,
    samples: u32,
    // Toward the lamp, and toward the brighter side of the sky.
    lamp: vec3f,
    // 1 if the creature is only its bones.
    is_bone: u32,
    sky: vec3f,
    bounds_center: vec3f,
    show_bones: u32,
    size: vec2f,
    // Slope of the bones alone, and the most that scars raise it.
    flesh_slope: f32,
    scar_height: f32,
    // Index of the handle to light up. Any other number for none.
    hot_handle: u32,
    // 0 is a ring, 1 a square, 2 a plus sign and 3 nothing at all.
    handle_shape: u32,
    // 1 to show plates through the skin.
    show_plates: u32,
    // 1 to light up one bone, whether the others show or not.
    lights_bone: u32,
    // The grid on the ground. It is gone this far from its middle, and a reach of 0 means
    // that there is none.
    ground_middle: vec2f,
    ground_height: f32,
    ground_square: f32,
    // Straight away from it.
    ground_up: vec3f,
    ground_reach: f32,
    // How strongly the bones cover what is behind them, from 0 to 1.
    bone_strength: f32,
    // How many pixels a tile has along each side, and how many tiles are in a row.
    tile_side: u32,
    tile_columns: u32,
    // How many pixels along each side this image has for one of the sharp image.
    share: f32,
    lit_start: vec3f,
    // How many pixels lines take for one that they are meant to be wide.
    line: f32,
    lit_end: vec3f,
    // 1 to only tell how much of each pixel the creature covers.
    is_outline: u32,
    // The shades of the clay that nobody painted: skin, the insides of mouths, the raw rim of torn
    // skin, and what that leaves on plates. See `Shades` in the kernel.
    flesh: vec4f,
    mouth: vec4f,
    raw: vec4f,
    stain: vec4f,
}

@group(0) @binding(1) var<uniform> view: View;
// Joints that can be grabbed.
@group(0) @binding(4) var<storage, read> handles: array<vec4f>;

// The distance to the flesh in the box of the map, blurred. mapping.wgsl fills it where it is
// near the skin, and `rough` everywhere, with a single sample for each cell.
@group(0) @binding(11) var solid: texture_3d<f32>;
@group(0) @binding(12) var rough: texture_3d<f32>;
@group(0) @binding(13) var solid_sampler: sampler;
// The bones and joints that can show in each tile of the image, as overlay.rs sorts them: where
// each tile starts, what is in it, and the bones. A bone is where its words start, and a joint is
// its number with `TILE_JOINT`.
@group(0) @binding(14) var<storage, read> tiles: array<u32>;
const TILE_JOINT = 0x80000000u;

// Palette from the design specification, converted from sRGB to linear.
// Bones with no flesh on them.
const BARE_BONE = vec3f(0.30, 0.245, 0.17);
const SLATE = vec3f(0.0130, 0.0160, 0.0222); // #1E2229
const BONE = vec3f(0.9301, 0.9131, 0.8714); // #F7F5F0
const HELPER = vec3f(0.1590, 0.4735, 0.8070); // #6FB7E8

// Shiny healed tissue, and the wet flesh showing through it.
const SCAR = vec3f(0.19, 0.045, 0.040);
const WOUND = vec3f(0.10, 0.002, 0.004);

// Far down in an empty opening.
const HOLLOW = vec3f(0.006, 0.003, 0.003);

// How much darker an iris is at its edge.
const IRIS_EDGE = vec3f(0.333, 0.183, 0.229);
const PUPIL = vec3f(0.003);
// Added to the shape of the pupil of an eye that nobody painted. The same as in renderer.rs.
const EYE_OF_CLAY = 4.0;

const MAX_STEPS = 256;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    // One triangle that covers the screen.
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

// Every other corner of a cube, counting from 0 to 3.
fn cube_corner(i: u32) -> vec3f {
    let bits = vec3u(i, i >> 1u, i ^ (i >> 1u)) & vec3u(1u);
    return 1.0 - 2.0 * vec3f(bits);
}

// `skin` is how far from the skin `p` is. This goes round and round because drivers copy the
// whole of `field_distance` to each place that calls it, and take a minute over a few of them.
// The way out of the skin by the samples in the map, measured over the corners of a cube that
// reaches `h` to each side. It costs next to nothing.
fn sampled_slope(p: vec3f, h: f32) -> vec3f {
    var slope = vec3f(0.0);
    for (var i = 0u; i < 4u; i++) {
        let way = cube_corner(i);
        let there = textureSampleLevel(solid, solid_sampler, (p + way * h - map_low()) / map_box(), 0.0).x;
        let across = textureSampleLevel(solid, solid_sampler, (p - way * h - map_low()) / map_box(), 0.0).x;
        slope += way * (there - across);
    }
    return slope / (8.0 * h);
}

// The same from two cubes, or 0 where they do not agree: there is a crease then, or something
// finer than the samples.
fn smooth_normal(p: vec3f) -> vec3f {
    let gap = map_number(MAP_EDGE) / f32(CELL_SAMPLES);
    let fine = sampled_slope(p, 0.5 * gap);
    let broad = sampled_slope(p, gap);
    let most = select(SMOOTH, SMOOTH_MOVING, view.share < 1.0);
    if distance(fine, broad) > most * length(fine) {
        return vec3f(0.0);
    }
    return normalize(fine + (fine - broad) / 3.0);
}
// How far apart the two may be, for each unit of slope. While something moves faster than the card
// can follow, a little more is better than fewer pixels.
const SMOOTH = 0.01;
// How far around a look its short list still holds, in cells of the map: at least and at most.
const SHORT_LEAST = 0.1;
const SHORT_MOST = 0.25;
const SMOOTH_MOVING = 0.03;
// How much four places around one on the skin can be further out than in, all together and
// relative to how far they are from it along each axis.
const BENT = 1.4;

fn surface_normal(p: vec3f, wide: f32, skin: f32) -> vec3f {
    // Where the map has no page about skin that bends as one piece, it only knows roughly how
    // far that is.
    var h = select(wide, min(wide, 0.2 * map_number(MAP_EDGE)), is_one_skin());
    // The samples know nothing of scars. And where a pixel covers more than they do, the flesh
    // comes out smoother than they are, which would show as a seam.
    let gap = map_number(MAP_EDGE) / f32(CELL_SAMPLES);
    // The normal takes samples from around here, which may be in the cells next to this one.
    var is_fine = false;
    for (var i = 0u; i < 8u && !is_fine; i++) {
        let corner = 1.0 - 2.0 * vec3f(vec3u(i, i >> 1u, i >> 2u) & vec3u(1u));
        let cell = cell_at(p + 1.5 * gap * corner).at;
        is_fine = cell == 0u || (map[cell + CELL_NEAR] & CELL_FINE) != 0u;
    }
    if !ASKS_FLESH && view.scar_height == 0.0 && h < 0.5 * gap && !is_fine {
        let smoothed = smooth_normal(p);
        if any(smoothed != vec3f(0.0)) {
            if tint_entry(0u).y != 0u {
                // `tinted` goes by where the skin was at rest.
                clay_measure(p, h * sqrt(3.0), skin);
                clay_measured();
            }
            return smoothed;
        }
    }
    clay_measure(p, h * sqrt(3.0), skin);
    var slope = vec3f(0.0);
    goes_short = true;
    var sum = 0.0;
    for (var i = 0u; i < 12u; i++) {
        let way = cube_corner(i % 4u);
        let away = field_distance(p + way * h);
        slope += way * away;
        sum += away;
        if i % 4u == 3u {
            // On skin that is about flat for this far, as much of that is out as in. If not, it
            // may have gone through a cheek into the mouth, so it looks closer by.
            if i == 11u || abs(sum) < BENT * h || h < 2e-4 {
                break;
            }
            slope = vec3f(0.0);
            sum = 0.0;
            h *= 0.35;
        }
    }
    goes_short = false;
    clay_measured();
    return normalize(slope);
}

// Where the ray enters and leaves the space that the creature is in.
fn bounds_span(origin: vec3f, ray: vec3f) -> vec2f {
    let to_eye = origin - view.bounds_center;
    let b = dot(to_eye, ray);
    let inside = b * b - dot(to_eye, to_eye) + view.bounds_radius * view.bounds_radius;
    if inside <= 0.0 {
        return vec2f(0.0, -1.0);
    }
    // The map is a box, and often a tighter fit.
    let way = select(ray, vec3f(1e-9), abs(ray) < vec3f(1e-9));
    let a = (map_low() - origin) / way;
    let c = (map_low() + map_box() - origin) / way;
    let near = min(a, c);
    let far = max(a, c);
    let enters = max(max(near.x, near.y), max(near.z, -b - sqrt(inside)));
    let leaves = min(min(far.x, far.y), min(far.z, -b + sqrt(inside)));
    return vec2f(max(enters, 0.0), leaves);
}

// The distance to the flesh from samples of it, a few to each cell of the map. It costs next to
// nothing, but small things come out blurred.
fn solid_distance(p: vec3f, cell: Cell) -> f32 {
    let at = (p - map_low()) / map_box();
    if cell.at != 0u && map[cell.at + CELL_NEAR] != 0u {
        return textureSampleLevel(solid, solid_sampler, at, 0.0).x;
    }
    return textureSampleLevel(rough, solid_sampler, at, 0.0).x;
}

// Steeper than this, distances are not those of plain flesh.
const STEEP = 1.6;
// How often a ray that has to look closer goes back to begin outside of the skin.
const MOST_RETREATS = 8;

// Distance to the surface along the ray, or -1 for a miss.
//
// The samples in the map say where the skin is to within a fraction of the space between them,
// and cost next to nothing. So a ray follows those until it goes through the skin, and only
// then a few looks at the flesh itself find the exact place. Where a ray passes so close that
// the samples cannot tell, a few looks around there find out how close, as long as they agree
// that the flesh is smooth. If they do not, it looks at the flesh all along.
//
// A ray that skims a long way over the skin may run out of steps. What it has not seen yet is not
// empty then, so it goes on by the samples, which take no steps, and is only a little off.
fn march(origin: vec3f, ray: vec3f) -> f32 {
    let span = bounds_span(origin, ray);
    if span.y < span.x {
        return -1.0;
    }
    let edge = map_number(MAP_EDGE);
    let gap = edge / f32(CELL_SAMPLES);
    // Smaller leaps than this are not worth a look.
    let leap = 0.25 * edge;
    let blur = 1.5 * gap;
    // This close, something may be there that the samples miss.
    let band = 0.6 * gap + view.scar_height;
    var t = span.x;
    // Where it was last, and how far from the skin.
    var last = vec2f(t, -1.0);
    var state = SKIMS;
    // Where it got close to the skin, and what the samples said last.
    var close = -1.0;
    // Where it last was near something thin.
    var thin = -1.0;
    var before = vec2f(t, 1e30);
    // How far to look at the flesh all along.
    var until = 0.0;
    var tries = 0;
    // The first place that turned out to be inside, so the skin is before that.
    var inside = 1e30;
    var retreats = 0;
    // How far from the skin it still has to come than this, after it got past some.
    var passed = 1e30;
    // The middle of where it grazes, and how far the skin is there and to either side.
    var middle = 0.0;
    var heights = vec3f(0.0);
    var aside = gap;
    var rounds = 0;
    // Looking all along, it goes further than is known to be free, and comes back if that is
    // too far: how far it went, how much of that was free, and whether it may.
    var went = 0.0;
    var free = 0.0;
    var is_bold = true;
    // How many looks at the flesh it took after it ran out of steps.
    var spare_looks = 0;
    var most = MAX_STEPS;
    var i = 0;
    loop {
        var p: vec3f;
        var cell: Cell;
        var steep = 1.0;
        var is_thin_here = false;
        // The cheap steps have a loop of their own. Cards take many rays along at once, and this
        // way they all get to the flesh first and then look at it together.
        loop {
            if t >= span.y {
                return -1.0;
            }
            if i >= most || steps_left == 0u {
                if ran_out {
                    return -1.0;
                }
                ran_out = true;
                steps_left = SPARE_STEPS;
                most = i + MAX_STEPS;
                // Back to where it last knew that nothing is before it.
                if state == WALKS {
                    t -= max(went - free, 0.0);
                } else if close >= 0.0 {
                    t = close;
                }
                state = ENDS;
            }
            i++;
            p = origin + ray * t;
            cell = cell_at(p);
            let goes_on = state == SKIMS || state == WALKS || state == ENDS;
            if goes_on && cell.room > leap {
                t += cell.room;
                went = 0.0;
                close = -1.0;
                passed = 1e30;
                before = vec2f(t, 1e30);
                continue;
            }
            steep = max(map_number(cell.at + CELL_STEEP), 1.0);
            is_thin_here = cell.at != 0u && (map[cell.at + CELL_NEAR] & CELL_THIN) != 0u;
            if goes_on {
                let d = solid_distance(p, cell);
                if state == ENDS {
                    if d > 0.0 {
                        t += clamp(d / steep, 0.15 * gap, edge);
                        continue;
                    }
                    break;
                }
                if state == SKIMS {
                    if is_thin_here {
                        thin = t;
                    }
                    let is_thin = thin >= 0.0 && thin >= before.x - gap && (close < 0.0 || thin >= close);
                    if d <= 0.0 && before.y < 1e30 && before.y > 0.0 {
                        state = SEEKS;
                        tries = 0;
                        inside = 1e30;
                        until = t + gap;
                        // It should go on into the flesh like it came. If not, this is thin.
                        let fall = (before.y - d) / (t - before.x);
                        t = mix(before.x, t, before.y / (before.y - d));
                        let behind = origin + ray * (t + gap);
                        if is_thin || solid_distance(behind, cell_at(behind)) > -0.5 * fall * gap {
                            state = WALKS;
                            t = max(select(before.x, close, close >= 0.0) - gap, span.x);
                            last = vec2f(t, -1.0);
                            continue;
                        }
                        if close < 0.0 {
                            close = before.x;
                        }
                        last = vec2f(t, 0.0);
                        continue;
                    }
                    if close >= 0.0 && d > before.y + 0.02 * gap && view.scar_height == 0.0 && !is_thin {
                        state = GRAZES;
                        tries = 0;
                        until = t + gap;
                        // It was close for about as long before that place as it will be after.
                        rounds = 0;
                        middle = before.x;
                        aside = clamp(0.5 * (middle - close), 0.5 * gap, 2.0 * gap);
                        t = max(middle - aside, span.x);
                        last = vec2f(t, -1.0);
                        continue;
                    }
                    // It got close and goes away again, or began in there.
                    if d <= 0.0 || (close >= 0.0 && d > before.y + 0.02 * gap) {
                        state = WALKS;
                        until = t + gap;
                        t = max(select(t, close, close >= 0.0) - gap, span.x);
                        last = vec2f(t, -1.0);
                        continue;
                    }
                    // Skin in front of a hollow can be so thin that no sample is in it, but
                    // around there the distance is steep.
                    let near = band + select(0.0, (steep - 1.0) * gap, steep > STEEP);
                    passed = select(max(passed, d), 1e30, d > near);
                    if d < min(near, passed - 0.02 * gap) && close < 0.0 {
                        close = t;
                    }
                    before = vec2f(t, d);
                    t += clamp(d / steep, 0.15 * gap, edge);
                    continue;
                }
                // A step that was too long shows only at the flesh itself.
                let around = d / steep - blur - view.scar_height;
                let is_free = went <= free + max(around, 0.0);
                if is_free && t > until && d > band {
                    went = 0.0;
                    state = SKIMS;
                    close = -1.0;
                    before = vec2f(t, d);
                    continue;
                }
                if is_free && around > 0.0 {
                    t += clamp(around, 0.1 * blur, edge);
                    went = 0.0;
                    continue;
                }
            }
            break;
        }
        // Looks that close in on the skin are next to each other. How far off a fold is, which a
        // short list does not know, only matters to one that walks.
        goes_short = state != WALKS && distance(p, short_at) < 0.5 * short_reach;
        makes_short = !goes_short;
        if makes_short {
            let edge = map_number(MAP_EDGE);
            short_reach = clamp(4.0 * view.pixel * t, SHORT_LEAST * edge, SHORT_MOST * edge);
        }
        under_skin = 0.0;
        let flesh = flesh_in(p, view.flesh_slope, cell.at);
        makes_short = false;
        goes_short = false;
        found = flesh;
        found_ball = is_ball;
        if steps_left == 0u && !ran_out {
            // It only got to see some of the flesh, so this says nothing, and neither does the short
            // list that it left.
            short_at = vec3f(1e30);
            continue;
        }
        let slope = min(flesh.slope, 1.15 * steep);
        // Until the flesh is close, scars cannot matter. This keeps their steeper
        // slope from slowing down the whole ray.
        let clear = (flesh.distance - view.scar_height) / slope;
        if state == WALKS {
            let room = min(clear, flesh.horizon);
            if went > free + max(room, 0.0) {
                t -= went - free;
                went = 0.0;
                is_bold = false;
                continue;
            }
            went = 0.0;
            if clear > 0.002 {
                free = room;
                went = select(1.0, BOLD, is_bold && !is_thin_here) * room;
                is_bold = true;
                last = vec2f(t, clear);
                t += went;
                continue;
            }
        }
        if state != WALKS && state != ENDS && (takes_care || abs(flesh.distance - solid_distance(p, cell)) > AGREE * gap) {
            // Something here is thinner or sharper than the samples can tell, so there may be
            // more of it before this.
            state = WALKS;
            t = max(close - gap, span.x);
            last = vec2f(t, -1.0);
            continue;
        }
        let is_deep = under_skin > 0.1 * gap;
        let scar = skin_scarring(p);
        let away = min(flesh.skin - scar.raised + scar.carved, flesh.hard + scar.gouged);
        let step = away / (slope + view.scar_slope);
        if away > 0.5 * skin_guess && skin_guess > 0.0 {
            // This only says how far it is at least.
            if state == WALKS {
                t += max(step, 0.1 * blur);
                free = 0.0;
            } else {
                state = WALKS;
                t = max(close - gap, span.x);
                last = vec2f(t, -1.0);
            }
            continue;
        }
        if steps_left == 0u && !ran_out {
            continue;
        }
        if state == ENDS {
            spare_looks++;
            let is_last = spare_looks >= SPARE_LOOKS || steps_left < SPARE_STEPS / 2u;
            if is_last || step < 0.5 * view.pixel * t {
                return max(t + clamp(step, -gap, 0.0), span.x);
            }
            t += max(step, 0.5 * gap);
            continue;
        }
        if state == GRAZES {
            tries++;
            let enough = 0.25 * view.pixel * t * (slope + view.scar_slope);
            var is_smooth = true;
            if tries == 1 {
                heights.x = away;
                last = vec2f(t, away);
                is_smooth = away > 0.0;
                t = middle;
            } else if tries <= 3 && away <= 0.0 {
                // In between it goes in.
                is_smooth = last.y - away < FLAT * abs(t - last.x);
                let there = mix(last.x, t, last.y / (last.y - away));
                state = SEEKS;
                tries = 1;
                inside = t;
                until = there;
                t = there;
            } else if tries == 2 {
                heights.y = away;
                last = vec2f(t, away);
                t = middle + aside;
            } else if tries == 3 {
                heights.z = away;
                // The closest place, if this is a parabola.
                let bend = 0.5 * (heights.x + heights.z) - heights.y;
                let lean = 0.5 * (heights.z - heights.x);
                let along = -0.5 * lean / max(bend, 1e-12);
                is_smooth = bend > 0.0 && bend < FLAT * aside && abs(along) < 2.0;
                heights = vec3f(bend, heights.y + 0.5 * lean * along, 0.0);
                t = max(middle + along * aside, span.x);
            } else if away > enough + 4.0 * abs(away - heights.y) {
                // Past it.
                state = SKIMS;
                t = max(t, middle + aside);
                close = -1.0;
                passed = 0.0;
                before = vec2f(t, 1e30);
            } else if abs(away) <= enough {
                // Close enough to count as skin, from where it first gets that close.
                return max(t - aside * sqrt((enough - away) / heights.x), span.x);
            } else if away > 0.0 {
                // Too close to tell, so once more from closer by.
                rounds++;
                is_smooth = rounds < 3;
                tries = 0;
                middle = t;
                aside *= 0.3;
                t = middle - aside;
            } else {
                last = vec2f(t, away);
                state = SEEKS;
                tries = 1;
                inside = t;
                t -= aside * sqrt(-away / heights.x);
                until = t;
            }
            if !is_smooth {
                state = WALKS;
                t = max(close - gap, span.x);
                last = vec2f(t, -1.0);
            }
            continue;
        }
        if state == SEEKS {
            let blink = 0.25 * view.pixel * t;
            // Behind thin skin is the wall of a mouth or a socket, where a ray comes out again.
            let moved = t - last.x;
            let is_leaving = tries > 0 && abs(moved) > blink && (away - last.y) * moved > 0.0;
            let is_behind = t > inside || is_leaving || (abs(step) < blink && is_deep);
            // It was outside before this or inside behind it, or this is the far side of
            // something thinner than the samples can tell.
            let is_far_side = abs(step) < blink && tries > 0 && last.y * moved <= 0.0;
            if abs(step) < blink && !is_behind && !is_far_side {
                return t;
            }
            if away < 0.0 {
                inside = min(inside, t);
            }
            var next = t + 1.2 * away;
            if tries > 0 && away != last.y {
                next = t - away * (t - last.x) / (away - last.y);
            }
            tries++;
            if is_behind || is_far_side || tries > 5 || abs(next - until) > 3.0 * gap {
                // Not as the samples say.
                state = WALKS;
                t = max(close - gap, span.x);
                last = vec2f(t, -1.0);
                continue;
            }
            last = vec2f(t, away);
            t = next;
            continue;
        }
        // It has to come from outside, or it would find the wall of a mouth from within.
        if last.y < 0.0 && (is_deep || away < 0.0) && retreats < MOST_RETREATS && t > span.x {
            retreats++;
            t = max(t - 2.0 * gap, span.x);
            continue;
        }
        if step < 0.25 * view.pixel * t {
            if away < 0.0 && last.y > 0.0 {
                // It went too far, so the skin is somewhere in between.
                return mix(last.x, t, last.y / (last.y - away));
            }
            return t;
        }
        last = vec2f(t, away);
        // Only without scars is it known what is free further on.
        free = min(max(step, 0.05 * gap), flesh.horizon);
        went = select(1.0, BOLD, is_bold && !is_thin_here && view.scar_height == 0.0) * free;
        is_bold = true;
        t += went;
    }
    return -1.0;
}

// Whether the ray at hand ran out of steps, and what it got to finish with: enough to look for the
// skin a few times and to light it.
var<private> ran_out: bool;
const SPARE_STEPS = 12000u;
const SPARE_LOOKS = 6;

// How many steps the ray at hand took.
fn steps_taken() -> u32 {
    return MOST_STEPS + select(0u, SPARE_STEPS, ran_out) - steps_left;
}

// Whether rays look at the flesh itself wherever they come close to it.
var<private> takes_care: bool;

// What the last ray that met the creature came upon.
var<private> found: Flesh;
// Whether an eyeball was the nearest of what is hard there. Asking again where the ray ends would
// not do, because that can be a little further on.
var<private> found_ball: bool;

// What a ray does: follow the samples, look for the exact place, or look at the flesh all along.
// Where it passes close by, it first looks for how close it gets.
// How far the samples may be off where a ray relies on them, in gaps between them.
const AGREE = 0.15;
const BOLD = 1.6;
// A ray that only grazes smooth flesh comes and goes no steeper than this. Else it is thin.
const FLAT = 0.3;
const SKIMS = 0u;
const SEEKS = 1u;
const WALKS = 2u;
const GRAZES = 3u;
// Out of steps, it only follows the samples.
const ENDS = 4u;

// Half as thick as something round that casts a shadow like flesh does, in meters.
const ROUND_SHADE = 0.015;
// How straight light comes at thin skin and leaves it again if it went through, from where that
// starts to count to where it is certain.
const THROUGH = vec2f(0.5, 0.8);

// Shadows and occlusion ignore scars, which are too shallow to cast any.
fn soft_shadow(origin: vec3f, ray: vec3f) -> f32 {
    let end = bounds_span(origin, ray).y;
    var light = 1.0;
    var t = 0.01;
    let gap = map_number(MAP_EDGE) / f32(CELL_SAMPLES);
    // Where it was before this, and how far from the flesh.
    var before = vec2f(t, 0.0);
    var fell = 0.0;
    for (var i = 0; i < 96 && t < end && steps_left > 0u; i++) {
        let p = origin + ray * t;
        let cell = cell_at(p);
        // Flesh further out than this does not dim the light.
        if cell.room > max(t / 12.0, 0.004) {
            before.y = 0.0;
            fell = 0.0;
            // A little less, to see how it comes at what is there.
            t += max(cell.room - gap, 0.5 * cell.room);
            continue;
        }
        let away = solid_distance(p, cell);
        // Where nobody measured it, that only says how far it is at least. Outside of the flesh
        // that dims nothing.
        let is_measured = cell.at == 0u || map_number(cell.at + CELL_DISTANCE) != CELL_FAR;
        // How straight it comes at the skin that it is close to.
        let falls = (before.y - away) / max(t - before.x, 1e-6);
        let came = max(falls, fell);
        var deep = away;
        // A cheek in front of a mouth is too thin to be deep in, or even for a sample to be in
        // it. If it comes straight at skin that close and right after that gets straight away
        // from it, it went through. Past the side of a nose it turns around bit by bit. So how
        // straight it came counts, as deep as that gets in something round.
        let through = min(fell, -falls) * smoothstep(1.0, 0.5, before.y / gap);
        let past = smoothstep(THROUGH.x, THROUGH.y, through);
        let straight = select(past * fell, came, away < 0.0);
        if straight > 0.0 {
            deep = min(away, mix(away, 0.0, past) - ROUND_SHADE * straight * straight);
        }
        fell = select(0.0, falls, before.y > 0.0 && falls > 0.0);
        before = vec2f(t, away);
        light = min(light, select(1.0, 0.5 + 6.0 * deep / t, is_measured || away < 0.0));
        if light <= 0.0 {
            return 0.0;
        }
        t += max(away / max(map_number(cell.at + CELL_STEEP), 1.0), 0.002);
    }
    return smoothstep(0.0, 1.0, light);
}

fn ambient_occlusion(p: vec3f, n: vec3f) -> f32 {
    var hidden = 0.0;
    var weight = 1.0;
    for (var i = 1; i <= 5; i++) {
        let reach = 0.018 * f32(i);
        let there = p + n * reach;
        hidden += weight * max(reach - solid_distance(there, cell_at(there)), 0.0);
        weight *= 0.7;
    }
    return clamp(1.0 - 7.0 * hidden, 0.0, 1.0);
}

// A ball of clay with the iris and the pupil cut into it, as on a statue. The ray goes on into the
// cuts, so that the hole of the pupil has walls and is dark because no light gets there.
fn carved_eye(eye: Eye, pupil: f32, p: vec3f, n: vec3f, ray: vec3f, shadow: f32, occlusion: f32) -> vec3f {
    var q = (p - eye.center) * eye.gaze / eye.size;
    let round = length(q);
    var deep = 0.0;
    var bent = n;
    if q.z > 0.0 {
        let way = ray * eye.gaze;
        for (var i = 0; i < 32 && round - length(q) < eye_cut(q.xy, pupil); i++) {
            q += way * 0.02;
        }
        // Halfway back and forth to where it meets the clay, or the walls get steps.
        for (var back = 0.01; back > 0.0006 && length(q) < round - 1e-4; back *= 0.5) {
            let is_out = round - length(q) < eye_cut(q.xy, pupil);
            q += way * select(-back, back, is_out);
        }
        deep = max(round - length(q), 0.0);
        let right = vec2f(0.012, 0.0);
        let slope = vec2f(
            eye_cut(q.xy + right, pupil) - eye_cut(q.xy - right, pupil),
            eye_cut(q.xy + right.yx, pupil) - eye_cut(q.xy - right.yx, pupil),
        ) / 0.024;
        // Steeper than this is a wall, and a pixel sees no more of it than that.
        let steep = slope * min(1.0, 2.5 / max(length(slope), 1e-6));
        // Deep in the hole it is only dark, without walls that could be told apart.
        let shown = 1.0 - smoothstep(0.03, 0.4 * PUPIL_CUT, deep);
        bent = normalize(n + eye.gaze * vec3f(steep * shown, 0.0));
    }
    let share = 1.0 - smoothstep(0.9 * IRIS_CUT * CARVED_IRIS, IRIS_CUT * CARVED_IRIS, length(q.xy));
    let color = mix(eye.white, eye.iris, share * step(0.0, q.z));
    // Light hardly gets into so small a hole, wherever it comes from.
    let open = occlusion * (1.0 - 0.9 * smoothstep(0.02, 0.5 * PUPIL_CUT, deep));
    let lit = shadow * (1.0 - smoothstep(0.01, 0.3 * PUPIL_CUT, deep));
    let key = view.lamp;
    let direct = max((dot(bent, key) + 0.35) / 1.35, 0.0) * mix(0.12, 1.0, lit) * 2.4;
    let sky = mix(0.35, 1.1, 0.5 + 0.5 * dot(bent, view.sky)) * mix(0.15, 1.0, open);
    let gloss = pow(max(dot(bent, normalize(key - ray)), 0.0), 30.0) * 0.05 * lit;
    return color * (direct * mix(0.4, 1.0, open) + sky) + vec3f(gloss);
}

// How large the iris of a carved eye is, for that of a wet one, and where its edge is.
const CARVED_IRIS = 0.72;
const IRIS_CUT = 0.68;
const PUPIL_CUT = 0.45;

// How deep the front of a carved eye is cut. Keep it the same as `eye_cut` in the baker.
fn eye_cut(place: vec2f, pupil: f32) -> f32 {
    let at = place / CARVED_IRIS;
    let from_middle = length(at);
    // A shallow dish, deepest at its edge.
    let dish = 0.05 * (1.0 - smoothstep(0.62, IRIS_CUT, from_middle)) * smoothstep(0.1, 0.6, from_middle);
    var hole = 1.0 - smoothstep(0.9, 1.05, from_pupil(at, pupil));
    if pupil == 0.0 {
        // Sculptors leave a tab at the upper edge, which catches the light like a glint.
        let hangs = length(vec2f(at.x + 0.05, min(at.y - 0.18, 0.0)));
        hole *= smoothstep(0.065, 0.095, hangs);
    }
    return max(dish, PUPIL_CUT * hole);
}

// How far a place is from the middle of the pupil, which ends at 1.
fn from_pupil(at: vec2f, pupil: f32) -> f32 {
    if pupil == 1.0 {
        return length(vec2f(at.x / 0.11, at.y / 0.52));
    }
    if pupil == 2.0 {
        return pow(pow(abs(at.x) / 0.42, 4.0) + pow(abs(at.y) / 0.16, 4.0), 0.25);
    }
    return length(at) / 0.3;
}

// A wet ball with an iris and a pupil in it.
fn eyeball(eye: Eye, p: vec3f, n: vec3f, ray: vec3f, shadow: f32, occlusion: f32) -> vec3f {
    if eye.pupil >= EYE_OF_CLAY {
        return carved_eye(eye, eye.pupil - EYE_OF_CLAY, p, n, ray, shadow, occlusion);
    }
    let q = (p - eye.center) * eye.gaze / eye.size;
    let from_middle = length(q.xy);
    let around = atan2(q.y, q.x);
    let dark = from_pupil(q.xy, eye.pupil);
    let fibers = 0.75 + 0.25 * sin(around * 37.0 + 3.0 * sin(around * 11.0));
    let iris = mix(eye.iris, eye.iris * IRIS_EDGE, smoothstep(0.25, 0.68, from_middle)) * fibers;
    var color = mix(iris, eye.white, smoothstep(0.66, 0.74, from_middle));
    color = mix(PUPIL, color, smoothstep(0.92, 1.08, dark));
    if q.z < 0.0 {
        color = eye.white;
    }
    let key = view.lamp;
    let direct = max((dot(n, key) + 0.35) / 1.35, 0.0) * mix(0.25, 1.0, shadow) * 2.4;
    color *= direct + mix(0.35, 1.1, 0.5 + 0.5 * dot(n, view.sky)) * mix(0.35, 1.0, occlusion);
    // Wet, so a lamp and the sky show in it even in the shade.
    let halfway = normalize(key - ray);
    let glint = smoothstep(0.985, 0.992, dot(n, halfway));
    let mirrored = reflect(ray, n);
    let sheen = pow(clamp(1.0 + dot(n, ray), 0.0, 1.0), 3.0) * (0.5 + 0.5 * dot(mirrored, view.sky));
    return color + vec3f(0.85) * glint + vec3f(0.16, 0.19, 0.25) * sheen * occlusion;
}

// What the looks on the creature come to at a point: a color to add to what is left of its own,
// and how rough and metallic they make it, both as much as they cover.
struct Tint {
    color: vec3f,
    keep: f32,
    rough: f32,
    metal: f32,
}

// TintLayer in tint.rs has what is in these.
@group(0) @binding(18) var tint_table: texture_2d<u32>;
@group(0) @binding(19) var tint_colors: texture_3d<f32>;
@group(0) @binding(20) var tint_surfaces: texture_3d<f32>;
const TINT_WIDTH = 1024u;
const TINT_HEAD = 2u;
const TINT_NODES = 5.0;
const NO_BRICK = 0xffffffffu;
// How many bricks further on a look is searched for.
const TINT_TRIES = 12.0;

fn tint_entry(i: u32) -> vec2u {
    return textureLoad(tint_table, vec2u(i % TINT_WIDTH, i / TINT_WIDTH), 0).xy;
}

// Which brick this place is in, counted in bricks, or NO_BRICK. `on` is 0 for the skin, and
// `last` the last slot of the table.
fn tint_brick(at: vec3f, on: u32, last: u32) -> u32 {
    let which = vec3u(vec3i(floor(at)) & vec3i(1023));
    let place = which.x | (which.y << 10u) | (which.z << 20u);
    let mixed = (place * 0x9e3779b1u) ^ (on * 0x85ebca77u);
    var slot = (mixed ^ (mixed >> 15u)) & last;
    while spend() {
        let entry = tint_entry(TINT_HEAD + slot);
        if entry.y == 0u {
            break;
        }
        if entry.x == place && (entry.y >> 20u) == on {
            return (entry.y & 0xfffffu) - 1u;
        }
        slot = (slot + 1u) & last;
    }
    return NO_BRICK;
}

// `surface_normal` has to have been there before. It knows where the skin was at rest.
fn tinted(p: vec3f, plate: u32) -> Tint {
    let none = Tint(vec3f(0.0), 1.0, 0.0, 0.0);
    let head = tint_entry(0u);
    if head.y == 0u {
        return none;
    }
    let on = select(plate + 1u, 0u, plate == NO_PLATE);
    let side = bitcast<f32>(head.x);
    var at: vec3f;
    var found = NO_BRICK;
    if plate != NO_PLATE {
        at = in_plate(plate, p) / side;
        found = tint_brick(at, on, head.y);
    } else {
        var q = clay_middle;
        let has_clay = (sizes.clay & 3u) != 0u;
        if !has_clay {
            clay_at = clay_data[CLAY_LOOKS];
            if clay_at == 0u {
                return none;
            }
        }
        // No clay may be near, but a look can be.
        if !has_clay || all(q == vec3f(0.0)) {
            q = clay_to_mold(skin_source(p).at, 0.0, false).xyz;
        }
        at = q / side;
        found = tint_brick(at, on, head.y);
        if found == NO_BRICK {
            // At a sharp bend the place found is off the skin that was there, so look for that
            // skin toward the surface of the closest bone.
            let out = clay_out(q);
            let steps = min(ceil(abs(out.w) / side), TINT_TRIES);
            for (var i = 1.0; i <= steps && found == NO_BRICK && spend(); i += 1.0) {
                at = (q - out.xyz * (sign(out.w) * min(i * side, abs(out.w)))) / side;
                found = tint_brick(at, on, head.y);
            }
        }
        clay_at = 0u;
    }
    if found == NO_BRICK {
        return none;
    }
    let brick = floor(at);
    let wide = tint_entry(1u);
    let corner = vec3f(vec3u(found % wide.x, found / wide.x % wide.x, found / wide.x / wide.x));
    let node = corner * TINT_NODES + 0.5 + (at - brick) * (TINT_NODES - 1.0);
    let there = node / (vec3f(wide.xxy) * TINT_NODES);
    let color = textureSampleLevel(tint_colors, solid_sampler, there, 0.0);
    let surface = textureSampleLevel(tint_surfaces, solid_sampler, there, 0.0);
    return Tint(color.rgb * color.rgb, color.a, surface.x, surface.y);
}

fn clay(p: vec3f, n: vec3f, ray: vec3f, layers: Flesh) -> vec3f {
    let key = view.lamp;
    let facing = dot(n, key);
    let shadow = soft_shadow(p + n * 0.009, key);
    let occlusion = ambient_occlusion(p, n);

    // Wrapped, so light creeps past the edge the way it does in flesh.
    let wrapped = pow(max((facing + 0.35) / 1.35, 0.0), 1.5);
    let direct = wrapped * mix(0.12, 1.0, shadow) * vec3f(1.0, 0.94, 0.86) * 3.4;
    let sky = mix(0.35, 1.1, 0.5 + 0.5 * dot(n, view.sky)) * vec3f(0.80, 0.90, 1.1) * occlusion;
    let scar = skin_scarring(p);
    let healed = smoothstep(0.05, 1.0, scar.swelling);
    
    let cut = smoothstep(0.25, 0.75, scar.wound);
    // Wet and dark, down into the throat.
    let mouth = in_mouth(p);
    let socket = in_socket(p);
    let inside = max(mouth.w, socket);
    var outside = select(view.flesh.xyz, BARE_BONE, view.is_bone != 0u);
    if sizes.hide != 0u {
        let worn = worn_at(skin_source(p).at);
        outside = mix(outside, worn.color, worn.cover);
    }
    outside = mix(outside, HOLLOW, in_hollow(p));
    let lined = mix(mix(outside, view.raw.xyz, layers.raw), mouth.xyz, mouth.w);
    let bare_tissue = mix(lined, view.mouth.xyz, socket);
    let tissue = mix(mix(bare_tissue, SCAR, healed), WOUND, cut);
    if head_data[1] > 0.0 {
        if found_ball && layers.hard < layers.skin {
            return eyeball(eye_at(with_eyes(p, 1e6).index), p, n, ray, shadow, occlusion);
        }
    }
    let skin = layers.skin - scar.raised + scar.carved;
    let hard = layers.hard + scar.gouged;
    // Blood gets into the edge of a plate and into what is cut into it.
    let bare = smoothstep(-0.0004, 0.0004, skin - hard);
    let stain = max(layers.torn * (1.0 - smoothstep(0.0, 0.004, skin - hard)), 180.0 * scar.gouged);
    var solid = vec3f(0.0);
    var shine = 0.0;
    if layers.plate != NO_PLATE {
        solid = plate_light(layers.plate, p);
        shine = plates[layers.plate].shine;
    } else if bare > 0.0 {
        solid = ivory_at(p);
    }
    let plate = mix(solid, view.stain.xyz, clamp(stain, 0.0, 1.0) * 0.85);
    var color = mix(tissue * mix(1.0, 0.6, cut), plate, bare);
    // Teeth are hard but no plate, and take no paint.
    let is_tooth = bare > 0.5 && layers.plate == NO_PLATE;
    var tint = Tint(vec3f(0.0), 1.0, 0.0, 0.0);
    if !is_tooth {
        tint = tinted(p, select(NO_PLATE, layers.plate, bare > 0.5));
    }
    let covered = 1.0 - tint.keep;
    color = color * tint.keep + tint.color;
    // Metal has no color of its own but that of what shows in it.
    let mirror = reflect(ray, n);
    let around = mix(0.25, 1.3, smoothstep(-0.3, 0.8, dot(mirror, view.sky))) * vec3f(0.90, 0.95, 1.0) * occlusion;
    color = color * mix(direct + sky, 0.35 * direct + around, tint.metal);
    if clay_data[CLAY_MASK] != 0u && !is_tooth {
        let paint = painted(p, select(NO_PLATE, layers.plate, bare > 0.5));
        let coat = clay_vector(CLAY_PAINT).xyz * (0.4 * direct + 0.6 * sky + 0.1);
        color = mix(color, coat, 0.9 * paint);
    }

    let halfway = normalize(key - ray);
    let gloss = pow(max(dot(n, halfway), 0.0), 42.0) * mix(0.16, 0.5, max(max(healed * 0.6, max(cut, max(inside, 1.6 * layers.raw))) * (1.0 - bare), shine * bare));
    // What a look covers shines as it says: the smoother, the smaller and brighter.
    let rough = clamp(tint.rough / max(covered, 1e-3), 0.05, 1.0);
    let shiny = pow(1.0 - rough, 2.0);
    let own = pow(max(dot(n, halfway), 0.0), mix(6.0, 220.0, shiny)) * mix(0.03, 1.1, shiny);
    let glint = mix(BONE, tint.color / max(max(tint.color.x, max(tint.color.y, tint.color.z)), 1e-3), tint.metal);
    color += (BONE * gloss * tint.keep + glint * own * covered * (1.0 + tint.metal)) * shadow * max(facing, 0.0);

    // A thin line at the outline. If it were wider, all of a palm that is seen at a shallow angle
    // would turn pale, with an edge where a finger bends away.
    let rim = pow(clamp(1.0 - dot(n, -ray), 0.0, 1.0), 12.0);
    // It is the sky that shines there. Where more flesh is behind the edge, that hides the sky, and
    // a pale line in front of it would look like a crack.
    var sky_seen = 1.0;
    if rim > 0.01 {
        sky_seen = soft_shadow(p + n * 0.009, mirror);
    }
    color += vec3f(0.16, 0.19, 0.25) * rim * sky_seen * occlusion * (0.35 + 0.65 * max(dot(n, view.sky), 0.0));
    return color;
}

fn background(uv: vec2f) -> vec3f {
    return SLATE * mix(1.7, 0.7, smoothstep(0.0, 1.5, length(uv)));
}

// How much of a pixel the lines of a grid cover, if it is `wide` pixels to the next line and
// `off` pixels to the closest one. A line is `thick` pixels wide.
fn grid_line(off: vec2f, wide: vec2f, thick: f32) -> f32 {
    let line = clamp(0.5 * thick + 0.5 - off, vec2f(0.0), vec2f(1.0));
    // Where the squares get as small as the pixels, lines would only flicker.
    let clear = smoothstep(vec2f(3.0), vec2f(10.0), wide);
    return max(line.x * clear.x, line.y * clear.y);
}

// How strongly the grid on the ground covers what is behind it, which is `behind` away. There
// is none from below.
fn ground_cover(ray: vec3f, behind: f32) -> f32 {
    let normal = view.ground_up;
    let eye = view.eye - vec3f(0.0, view.ground_height, 0.0);
    let above = dot(eye, normal);
    let down = dot(ray, normal);
    if view.ground_reach <= 0.0 || above <= 0.0 || down > -1e-5 {
        return 0.0;
    }
    let t = above / -down;
    if t >= behind {
        return 0.0;
    }
    // Along the floor. These are x and z where it is level.
    let x = normalize(vec3f(normal.y, -normal.x, 0.0));
    let along = mat3x2f(
        vec2f(x.x, cross(x, normal).x),
        vec2f(x.y, cross(x, normal).y),
        vec2f(x.z, cross(x, normal).z),
    );
    let p = along * (eye + ray * t);
    let away = length(p - view.ground_middle) / view.ground_reach;
    if away >= 1.0 {
        return 0.0;
    }
    // How far a pixel to the right and one up go on the ground.
    let step = view.pixel * t * dot(ray, view.forward);
    let right = normalize(view.right) * step;
    let up = normalize(view.up) * step;
    let over = abs(along * (right - ray * (dot(right, normal) / down)));
    let up_over = abs(along * (up - ray * (dot(up, normal) / down)));
    let pixel = max(sqrt(over * over + up_over * up_over), vec2f(1e-9));
    let small = p / view.ground_square;
    let big = small / 10.0;
    let square = view.ground_square / pixel;
    let thin = grid_line(abs(small - round(small)) * square, square, view.line);
    let bold = grid_line(abs(big - round(big)) * square * 10.0, square * 10.0, 1.4 * view.line);
    // Going under it, it thins out before it is seen from the edge.
    let height = smoothstep(0.0, 0.02 * view.ground_reach, above);
    return max(0.035 * thin, 0.10 * bold) * (1.0 - smoothstep(0.25, 1.0, away)) * height;
}

// How strongly the bone that is lit up covers this ray.
fn lit_cover(ray: vec3f) -> f32 {
    let start = view.lit_start - view.eye;
    let bone = view.lit_end - view.lit_start;
    let along = dot(bone, ray);
    let spread = dot(bone, bone) - along * along;
    let u = clamp((dot(start, ray) * along - dot(start, bone)) / max(spread, 1e-9), 0.0, 1.0);
    return 1.0 - smoothstep(1.5, 2.5, pixels_away(start + bone * u, ray));
}

// How much of the primary bones and of the secondary ones covers what is behind them, at a
// place in the image in pixels. Those that stay out of the exported skeleton are dashed.
fn bone_cover(ray: vec3f, at: vec2f) -> vec2f {
    var cover = vec2f(0.0);
    let spot = vec2u(clamp(at, vec2f(0.0), view.size - 1.0)) / view.tile_side;
    let tile = spot.x + spot.y * view.tile_columns;
    for (var j = tiles[tile]; j < tiles[tile + 1u] && spend(); j++) {
        let i = tiles[j] & ~TILE_JOINT;
        if tiles[j] != i {
            let kind = u32(handles[i].w);
            cover = max(cover, of_kind(kind, joint_cover(ray, i)));
            continue;
        }
        let start = tile_vector(i) - view.eye;
        let bone = tile_vector(i + 4u);
        // Closest approach of the ray and the bone.
        let along = dot(bone, ray);
        let spread = dot(bone, bone) - along * along;
        let u = clamp((dot(start, ray) * along - dot(start, bone)) / max(spread, 1e-9), 0.0, 1.0);
        let kind = tiles[i + 3u];
        let off = pixels_away(start + bone * u, ray);
        if kind == 2u {
            // A piece of a curved bone that is lit up.
            cover = max(cover, vec2f(1.0 - smoothstep(1.5, 2.5, off), 0.0));
            continue;
        }
        var line = 0.7 * (1.0 - smoothstep(0.5, 1.5, off));
        if kind == 1u {
            // As long on the screen for a long bone as for a short one.
            let long = length(bone - ray * along) / (dot(start, ray) * view.pixel * 14.0 * view.share);
            line *= step(fract(u * max(round(long), 1.0) + 0.25), 0.6);
        }
        cover = max(cover, of_kind(kind, line * view.bone_strength));
    }
    if view.lights_bone != 0u {
        cover.x = max(cover.x, lit_cover(ray));
    }
    return cover;
}

// Both numbers at once, because an NVIDIA driver forgot those before when only the one at `kind`
// was written, round after round.
fn of_kind(kind: u32, cover: f32) -> vec2f {
    return select(vec2f(cover, 0.0), vec2f(0.0, cover), kind == 1u);
}

fn tile_vector(i: u32) -> vec3f {
    return bitcast<vec3f>(vec3u(tiles[i], tiles[i + 1u], tiles[i + 2u]));
}

fn joint_cover(ray: vec3f, i: u32) -> f32 {
    let away = handle_away(handles[i].xyz - view.eye, ray);
    let is_hot = i == view.hot_handle;
    let strength = select(view.bone_strength, 1.0, is_hot);
    if view.handle_shape == 2u {
        let edge = select(0.0, 1.5, is_hot);
        return strength * (1.0 - smoothstep(edge - 0.5, edge + 0.5, away));
    }
    if is_hot {
        return 1.0 - smoothstep(7.5, 8.5, away);
    }
    return strength * (1.0 - smoothstep(0.6, 1.6, abs(away - 5.0)));
}

// Like `pixels_away`, but measured so that a ring comes out square if handles are.
// For a plus sign, the distance to its edge.
fn handle_away(point: vec3f, ray: vec3f) -> f32 {
    let round = pixels_away(point, ray);
    if view.handle_shape == 0u {
        return round;
    }
    let offset = point - ray * dot(point, ray);
    let x = abs(dot(offset, view.right)) / length(view.right);
    let y = abs(dot(offset, view.up)) / length(view.up);
    let pixels = round / max(length(offset), 1e-9);
    if view.handle_shape == 1u {
        return pixels * max(x, y);
    }
    return max(pixels * min(x, y) - 1.5, pixels * max(x, y) - 6.5);
}

// How strongly a plate under the skin shows through it, where the ray meets the skin
// at `skin`: a faint shape with a clear edge.
fn buried_cover(ray: vec3f, skin: f32) -> f32 {
    if sizes.corners < 2u {
        return 0.0;
    }
    var cover = 0.0;
    for (var i = 0u; i < sizes.plates && spend(); i++) {
        let toward = plates[i].center - view.eye;
        let along = clamp(dot(toward, ray), 0.0, skin + 0.2);
        let near = plates[i].radius + 0.01 + 3.0 * view.pixel * along;
        if distance(toward, ray * along) > near {
            continue;
        }
        // One that has broken through shows well enough on its own.
        if plates[i].peel > 0.0 {
            continue;
        }
        let deepest = skin + 7.0 * plates[i].thickness;
        var t = max(skin - 2.0 * plates[i].thickness, 0.0);
        var closest = 1e6;
        for (var step = 0; step < 48 && t < deepest && spend(); step++) {
            let gap = plate_distance(i, in_plate(i, view.eye + ray * t));
            closest = min(closest, gap / (t * view.pixel));
            if closest < 0.5 {
                break;
            }
            t += gap;
        }
        cover = max(cover, max(select(0.0, 0.16, closest < 0.5), 0.6 * (1.0 - smoothstep(1.0, 2.5, closest)) * step(0.5, closest)));
    }
    return cover;
}

fn pixels_away(point: vec3f, ray: vec3f) -> f32 {
    let depth = dot(point, ray);
    if depth <= 0.0 {
        return 1e6;
    }
    return length(point - ray * depth) / (depth * view.pixel * view.line);
}

// Light that is brighter than a screen, brought down gently, so that pale things keep their shape
// and their color. What is darker than `EASED` stays as it is.
const EASED = 0.45;
fn eased(light: vec3f) -> vec3f {
    let most = max(light.x, max(light.y, light.z));
    if most <= EASED {
        return light;
    }
    let more = (most - EASED) / (1.0 - EASED);
    return light * ((EASED + (1.0 - EASED) * more / (1.0 + more)) / most);
}

// The color, and how far straight ahead the body is, or 0 where there is none.
fn shade(uv: vec2f) -> vec4f {
    steps_left = MOST_STEPS;
    ran_out = false;
    short_at = vec3f(1e30);
    let ray = normalize(view.forward + view.right * uv.x + view.up * uv.y);
    var color = background(uv);
    var t = -1.0;
    var normal = vec3f(0.0);
    // One loop, because drivers copy the whole of `march` to each place that calls it.
    takes_care = false;
    for (var i = 0; i < 2; i++) {
        t = march(view.eye, ray);
        if t < 0.0 {
            break;
        }
        if steps_left < SPARE_STEPS && !ran_out {
            // Light takes some, too.
            ran_out = true;
            steps_left += SPARE_STEPS;
        }
        normal = surface_normal(view.eye + ray * t, max(view.pixel * t, 2e-4), found.skin);
        if takes_care || ran_out || dot(normal, ray) <= 0.0 {
            break;
        }
        // This faces away, so the ray went through something thin before it.
        takes_care = true;
    }
    if t >= 0.0 {
        let p = view.eye + ray * t;
        let layers = found;
        color = eased(clay(p, normal, ray, layers));
        if view.show_plates != 0u && layers.skin < layers.hard {
            color = mix(color, BONE, buried_cover(ray, t));
        }
    }
    // What is below the floor shows through it.
    color = mix(color, BONE, ground_cover(ray, select(t, 1e30, t < 0.0)));
    var ahead = max(t, 0.0) * dot(ray, view.forward);
    if shows_bones() {
        let cover = bone_cover(ray, pixel_at(uv));
        color = under_bones(color, cover);
        // Bones show through hair as they do through flesh.
        ahead = select(ahead, 0.001, max(cover.x, cover.y) > 0.3);
    }
    return vec4f(min(color, vec3f(1.0)), ahead);
}

fn shows_bones() -> bool {
    return view.show_bones != 0u || view.lights_bone != 0u || view.hot_handle < arrayLength(&handles);
}

fn pixel_at(uv: vec2f) -> vec2f {
    return (0.5 + vec2f(0.5, -0.5) * uv) * view.size;
}

fn under_bones(color: vec3f, cover: vec2f) -> vec3f {
    return mix(mix(color, HELPER, cover.y), BONE, cover.x);
}

// Like `march`, but only goes by the samples in the map.
fn quick_march(origin: vec3f, ray: vec3f) -> f32 {
    let span = bounds_span(origin, ray);
    var t = span.x;
    for (var i = 0; i < MAX_STEPS && t < span.y; i++) {
        let p = origin + ray * t;
        let cell = cell_at(p);
        if cell.room > 0.25 * map_number(MAP_EDGE) {
            t += cell.room;
            continue;
        }
        let away = solid_distance(p, cell) / max(map_number(cell.at + CELL_STEEP), 1.0);
        if away < view.pixel * t {
            return t;
        }
        t += away;
    }
    return -1.0;
}

// Stands in for `fragment` until a card is done getting that ready. This has to stay without
// distances from field.wgsl, or it would take as long itself.
@fragment
fn quick_fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    count_all();
    let uv = (position.xy / view.size * 2.0 - 1.0) * vec2f(1.0, -1.0);
    let ray = normalize(view.forward + view.right * uv.x + view.up * uv.y);
    let t = quick_march(view.eye, ray);
    if view.is_outline != 0u {
        return vec4f(1.0, 1.0, 1.0, f32(t >= 0.0));
    }
    var color = background(uv);
    if t >= 0.0 {
        let p = view.eye + ray * t;
        let h = map_number(MAP_EDGE) / f32(CELL_SAMPLES);
        var slope = vec3f(0.0);
        for (var i = 0u; i < 4u; i++) {
            let way = cube_corner(i);
            slope += way * solid_distance(p + way * h, cell_at(p + way * h));
        }
        let n = normalize(slope);
        let key = view.lamp;
        let wrapped = pow(max((dot(n, key) + 0.35) / 1.35, 0.0), 1.5);
        let light = wrapped * soft_shadow(p + n * h, key) * 3.0 + 0.4 + 0.4 * dot(n, view.sky);
        let gloss = pow(max(dot(n, normalize(key - ray)), 0.0), 42.0) * 0.16;
        color = view.flesh.xyz * light * ambient_occlusion(p, n) + BONE * gloss;
    } else {
        color = mix(color, BONE, ground_cover(ray, 1e30));
    }
    if shows_bones() {
        color = under_bones(color, bone_cover(ray, pixel_at(uv)));
    }
    return vec4f(min(color, vec3f(1.0)), 1.0);
}

// Whether a ray through the middle of the pixel meets the creature.
fn covered(position: vec2f) -> f32 {
    let uv = position / view.size * 2.0 - 1.0;
    let ray = normalize(view.forward + view.right * uv.x - view.up * uv.y);
    return f32(march(view.eye, ray) >= 0.0);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    count_all();
    let samples = view.samples;
    if view.is_outline != 0u {
        return vec4f(1.0, 1.0, 1.0, covered(position.xy));
    }
    var color = vec3f(0.0);
    var unfinished = vec3f(0.0);
    var spent = 0u;
    // How many samples the color is from.
    var count = 0u;
    for (var i = 0u; i < samples * samples; i++) {
        let offset = (vec2f(f32(i % samples), f32(i / samples)) + 0.5) / f32(samples) - 0.5;
        let uv = (position.xy + offset) / view.size * 2.0 - 1.0;
        let seen = shade(vec2f(uv.x, -uv.y)).xyz;
        if SHARES_STEPS && steps_left == 0u {
            // It came out as background, wherever it was.
            unfinished = seen;
        } else {
            color += seen;
            count++;
        }
        if SHARES_STEPS {
            // No smaller piece of the image helps against slow rays in one pixel, so it makes do
            // with fewer samples then.
            spent += steps_taken();
            if spent >= select(MOST_STEPS, 2u * MOST_STEPS, count == 0u) {
                break;
            }
        }
    }
    if !SHARES_STEPS {
        count = samples * samples;
    } else if count == 0u {
        return vec4f(unfinished, 1.0);
    }
    return vec4f(color / f32(count), 1.0);
}

struct Deep {
    @location(0) color: vec4f,
    @location(1) ahead: f32,
}

// The same for a body with hair, which needs to know what hides it.
@fragment
fn deep_fragment(@builtin(position) position: vec4f) -> Deep {
    count_all();
    let samples = view.samples;
    var color = vec3f(0.0);
    var ahead = 0.0;
    var spent = 0u;
    var count = samples * samples;
    for (var i = 0u; i < samples * samples; i++) {
        let offset = (vec2f(f32(i % samples), f32(i / samples)) + 0.5) / f32(samples) - 0.5;
        let uv = (position.xy + offset) / view.size * 2.0 - 1.0;
        let seen = shade(vec2f(uv.x, -uv.y));
        color += seen.xyz;
        if seen.w > 0.0 {
            ahead = select(min(ahead, seen.w), seen.w, ahead == 0.0);
        }
        if SHARES_STEPS {
            spent += steps_taken();
            if spent >= MOST_STEPS {
                count = i + 1u;
                break;
            }
        }
    }
    let cover = select(1.0, f32(ahead > 0.0), view.is_outline != 0u);
    return Deep(vec4f(color / f32(count), cover), ahead);
}
