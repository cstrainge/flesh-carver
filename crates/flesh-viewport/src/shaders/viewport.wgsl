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
    lit_start: vec3f,
    lit_end: vec3f,
    // 1 to only tell how much of each pixel the creature covers.
    is_outline: u32,
}

@group(0) @binding(1) var<uniform> view: View;
// Joints that can be grabbed.
@group(0) @binding(4) var<storage, read> handles: array<vec4f>;

// The distance to the flesh in the box of the map, blurred. mapping.wgsl fills it where it is
// near the skin, and `rough` everywhere, with a single sample for each cell.
@group(0) @binding(11) var solid: texture_3d<f32>;
@group(0) @binding(12) var rough: texture_3d<f32>;
@group(0) @binding(13) var solid_sampler: sampler;

// Palette from the design specification, converted from sRGB to linear.
const OXBLOOD = vec3f(0.0685, 0.0075, 0.0110); // #4A151B
const SLATE = vec3f(0.0130, 0.0160, 0.0222); // #1E2229
const BONE = vec3f(0.9301, 0.9131, 0.8714); // #F7F5F0
const HELPER = vec3f(0.1590, 0.4735, 0.8070); // #6FB7E8

// Shiny healed tissue, and the wet flesh showing through it.
const SCAR = vec3f(0.19, 0.045, 0.040);
const WOUND = vec3f(0.10, 0.002, 0.004);

// Skin torn open just now.
const RAW = vec3f(0.27, 0.012, 0.012);
// Old bone, and bone with blood rubbed into it.
// Far down in an empty opening.
const HOLLOW = vec3f(0.006, 0.003, 0.003);
const STAIN = vec3f(0.09, 0.018, 0.012);

// How much darker an iris is at its edge.
const IRIS_EDGE = vec3f(0.333, 0.183, 0.229);
const PUPIL = vec3f(0.003);

const MAX_STEPS = 256;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    // One triangle that covers the screen.
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn surface_normal(p: vec3f, wide: f32) -> vec3f {
    // Where the map has no page about skin that bends as one piece, it only knows roughly how
    // far that is.
    let h = select(wide, min(wide, 0.2 * map_number(MAP_EDGE)), is_one_skin());
    clay_measure(p, h * sqrt(3.0));
    var slope = vec3f(0.0);
    // To the four corners of a tetrahedron. Drivers copy the whole field to each place that
    // asks for it, and then take minutes to compile, so there is only one here.
    for (var corner = 0u; corner < 4u; corner++) {
        let bits = vec2u((corner >> 1u) & 1u, corner & 1u);
        let sides = vec2f(bits) * 2.0 - 1.0;
        let way = vec3f(sides, sides.x * sides.y);
        slope += way * field_distance(p + way * h);
    }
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

// Distance to the surface along the ray, or -1 for a miss.
fn march(origin: vec3f, ray: vec3f) -> f32 {
    let span = bounds_span(origin, ray);
    if span.y < span.x {
        return -1.0;
    }
    let edge = map_number(MAP_EDGE);
    // Smaller leaps than this are not worth a look.
    let leap = 0.25 * edge;
    let blur = 1.5 * edge / f32(CELL_SAMPLES);
    var t = span.x;
    // Where it was last, and how far from the skin.
    var last = vec2f(t, -1.0);
    for (var i = 0; i < MAX_STEPS && t < span.y && steps_left > 0u; i++) {
        let p = origin + ray * t;
        let cell = cell_at(p);
        if cell.room > leap {
            t += cell.room;
            continue;
        }
        let steep = max(map_number(cell.at + CELL_STEEP), 1.0);
        let around = solid_distance(p, cell) / steep - blur - view.scar_height;
        if around > 0.0 {
            t += clamp(around, 0.1 * blur, edge);
            continue;
        }
        let flesh = flesh_in(p, view.flesh_slope, cell.at);
        let slope = min(flesh.slope, 1.15 * steep);
        // Until the flesh is close, scars cannot matter. This keeps their steeper
        // slope from slowing down the whole ray.
        let clear = (flesh.distance - view.scar_height) / slope;
        if clear > 0.002 {
            t += min(clear, flesh.horizon);
            continue;
        }
        let scar = skin_scarring(p);
        let away = min(flesh.skin - scar.raised + scar.carved, flesh.hard + scar.gouged);
        let step = away / (slope + view.scar_slope);
        if step < 0.25 * view.pixel * t {
            if away < 0.0 && last.y > 0.0 {
                // It went too far, so the skin is somewhere in between.
                return mix(last.x, t, last.y / (last.y - away));
            }
            return t;
        }
        last = vec2f(t, away);
        t += min(step, flesh.horizon);
    }
    return -1.0;
}

// Shadows and occlusion ignore scars, which are too shallow to cast any.
fn soft_shadow(origin: vec3f, ray: vec3f) -> f32 {
    let end = bounds_span(origin, ray).y;
    var light = 1.0;
    var t = 0.01;
    for (var i = 0; i < 64 && t < end && steps_left > 0u; i++) {
        let p = origin + ray * t;
        let cell = cell_at(p);
        // Flesh further out than this does not dim the light.
        if cell.room > max(t / 12.0, 0.004) {
            t += cell.room;
            continue;
        }
        let away = solid_distance(p, cell);
        light = min(light, 0.5 + 6.0 * away / t);
        if light <= 0.0 {
            return 0.0;
        }
        t += max(away / max(map_number(cell.at + CELL_STEEP), 1.0), 0.004);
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

// A wet ball with an iris and a pupil in it.
fn eyeball(eye: Eye, p: vec3f, n: vec3f, ray: vec3f, shadow: f32, occlusion: f32) -> vec3f {
    let q = (p - eye.center) * eye.gaze / eye.size;
    let from_middle = length(q.xy);
    let around = atan2(q.y, q.x);
    // A pupil's edge, as if it were round.
    var dark = from_middle / 0.3;
    if eye.pupil == 1.0 {
        dark = length(vec2f(q.x / 0.11, q.y / 0.52));
    } else if eye.pupil == 2.0 {
        dark = pow(pow(abs(q.x) / 0.42, 4.0) + pow(abs(q.y) / 0.16, 4.0), 0.25);
    }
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

fn clay(p: vec3f, n: vec3f, ray: vec3f) -> vec3f {
    // Before the light looks along other rays.
    let layers = flesh_near(p, 1.0);
    let key = view.lamp;
    let facing = dot(n, key);
    let shadow = soft_shadow(p + n * 0.003, key);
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
    let inside = mouth.w;
    var outside = OXBLOOD;
    if sizes.hide != 0u {
        let worn = worn_at(skin_source(p).at);
        outside = mix(outside, worn.color, worn.cover);
    }
    outside = mix(outside, HOLLOW, in_hollow(p));
    let bare_tissue = mix(mix(outside, RAW, layers.raw), mouth.xyz, inside);
    let tissue = mix(mix(bare_tissue, SCAR, healed), WOUND, cut);
    if head_data[1] > 0.0 {
        let eyed = with_eyes(p, 1e6);
        if eyed.ball < layers.skin && eyed.ball <= layers.hard {
            return eyeball(eye_at(eyed.index), p, n, ray, shadow, occlusion);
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
    let plate = mix(solid, STAIN, clamp(stain, 0.0, 1.0) * 0.85);
    var color = mix(tissue * mix(1.0, 0.6, cut), plate, bare) * (direct + sky);
    // Teeth are hard but no plate, and take no paint.
    let is_tooth = bare > 0.5 && layers.plate == NO_PLATE;
    if clay_data[CLAY_MASK] != 0u && !is_tooth {
        let paint = painted(p, select(NO_PLATE, layers.plate, bare > 0.5));
        let coat = clay_vector(CLAY_PAINT).xyz * (0.4 * direct + 0.6 * sky + 0.1);
        color = mix(color, coat, 0.9 * paint);
    }

    let halfway = normalize(key - ray);
    let gloss = pow(max(dot(n, halfway), 0.0), 42.0) * mix(0.16, 0.5, max(max(healed * 0.6, max(cut, max(inside, 1.6 * layers.raw))) * (1.0 - bare), shine * bare));
    color += BONE * gloss * shadow * max(facing, 0.0);

    // A thin line at the outline. If it were wider, all of a palm that is seen at a shallow angle
    // would turn pale, with an edge where a finger bends away.
    let rim = pow(clamp(1.0 - dot(n, -ray), 0.0, 1.0), 12.0);
    color += vec3f(0.16, 0.19, 0.25) * rim * occlusion * (0.35 + 0.65 * max(dot(n, view.sky), 0.0));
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
    let scale = max(view.size.y / 900.0, 1.0);
    let small = p / view.ground_square;
    let big = small / 10.0;
    let square = view.ground_square / pixel;
    let thin = grid_line(abs(small - round(small)) * square, square, scale);
    let bold = grid_line(abs(big - round(big)) * square * 10.0, square * 10.0, 1.4 * scale);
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

// How much of the primary bones and of the secondary ones covers what is behind them. Those
// that stay out of the exported skeleton are dashed.
fn bone_cover(ray: vec3f) -> vec2f {
    var cover = vec2f(0.0);
    for (var i = 0u; i < sizes.segments && view.show_bones != 0u && spend(); i++) {
        if segments[i].is_muscle != 0u {
            continue;
        }
        let start = segments[i].start - view.eye;
        let bone = segments[i].axis * segments[i].length;
        // Closest approach of the ray and the bone.
        let along = dot(bone, ray);
        let spread = dot(bone, bone) - along * along;
        let u = clamp((dot(start, ray) * along - dot(start, bone)) / max(spread, 1e-9), 0.0, 1.0);
        var line = 0.7 * (1.0 - smoothstep(0.5, 1.5, pixels_away(start + bone * u, ray)));
        let kind = min(segments[i].is_secondary, 1u);
        if kind == 1u {
            // As long on the screen for a long bone as for a short one.
            let long = length(bone - ray * along) / (dot(start, ray) * view.pixel * 14.0);
            line *= step(fract(u * max(round(long), 1.0) + 0.25), 0.6);
        }
        cover[kind] = max(cover[kind], line);
    }
    cover *= view.bone_strength;
    let handle_count = arrayLength(&handles);
    for (var i = 0u; i < handle_count && view.handle_shape != 3u && spend(); i++) {
        if view.show_bones == 0u && i != view.hot_handle {
            continue;
        }
        let away = handle_away(handles[i].xyz - view.eye, ray);
        let kind = u32(handles[i].w);
        let strength = select(view.bone_strength, 1.0, i == view.hot_handle);
        if view.handle_shape == 2u {
            let edge = select(0.0, 1.5, i == view.hot_handle);
            cover[kind] = max(cover[kind], strength * (1.0 - smoothstep(edge - 0.5, edge + 0.5, away)));
        } else if i == view.hot_handle {
            cover[kind] = max(cover[kind], 1.0 - smoothstep(7.5, 8.5, away));
        } else {
            cover[kind] = max(cover[kind], strength * (1.0 - smoothstep(0.6, 1.6, abs(away - 5.0))));
        }
    }
    if view.lights_bone != 0u {
        cover.x = max(cover.x, lit_cover(ray));
    }
    return cover;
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
    // Lines keep their weight when the image is large.
    let scale = max(view.size.y / 900.0, 1.0);
    return length(point - ray * depth) / (depth * view.pixel * scale);
}

// The color, and how far straight ahead the body is, or 0 where there is none.
fn shade(uv: vec2f) -> vec4f {
    steps_left = MOST_STEPS;
    let ray = normalize(view.forward + view.right * uv.x + view.up * uv.y);
    var color = background(uv);
    let t = march(view.eye, ray);
    if t >= 0.0 {
        let p = view.eye + ray * t;
        color = clay(p, surface_normal(p, max(view.pixel * t, 2e-4)), ray);
        if view.show_plates != 0u {
            let layers = flesh_near(p, 1.0);
            if layers.skin < layers.hard {
                color = mix(color, BONE, buried_cover(ray, t));
            }
        }
    }
    // What is below the floor shows through it.
    color = mix(color, BONE, ground_cover(ray, select(t, 1e30, t < 0.0)));
    var ahead = max(t, 0.0) * dot(ray, view.forward);
    if view.show_bones != 0u || view.lights_bone != 0u || view.hot_handle < arrayLength(&handles) {
        let cover = bone_cover(ray);
        color = mix(mix(color, HELPER, cover.y), BONE, cover.x);
        // Bones show through hair as they do through flesh.
        ahead = select(ahead, 0.001, max(cover.x, cover.y) > 0.3);
    }
    return vec4f(min(color, vec3f(1.0)), ahead);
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
    for (var i = 0u; i < samples * samples; i++) {
        let offset = (vec2f(f32(i % samples), f32(i / samples)) + 0.5) / f32(samples) - 0.5;
        let uv = (position.xy + offset) / view.size * 2.0 - 1.0;
        color += shade(vec2f(uv.x, -uv.y)).xyz;
    }
    return vec4f(color / f32(samples * samples), 1.0);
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
    for (var i = 0u; i < samples * samples; i++) {
        let offset = (vec2f(f32(i % samples), f32(i / samples)) + 0.5) / f32(samples) - 0.5;
        let uv = (position.xy + offset) / view.size * 2.0 - 1.0;
        let seen = shade(vec2f(uv.x, -uv.y));
        color += seen.xyz;
        if seen.w > 0.0 {
            ahead = select(min(ahead, seen.w), seen.w, ahead == 0.0);
        }
    }
    let cover = select(1.0, f32(ahead > 0.0), view.is_outline != 0u);
    return Deep(vec4f(color / f32(samples * samples), cover), ahead);
}
