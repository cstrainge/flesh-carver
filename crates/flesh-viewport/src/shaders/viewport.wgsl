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
    // The most that folds push the flesh out.
    fold_height: f32,
    // 1 to show plates through the skin.
    show_plates: u32,
    // The grid on the ground. It is gone this far from its middle, and a reach of 0 means
    // that there is none.
    ground_middle: vec2f,
    ground_height: f32,
    ground_square: f32,
    ground_reach: f32,
}

@group(0) @binding(1) var<uniform> view: View;
// Joints that can be grabbed.
@group(0) @binding(4) var<storage, read> handles: array<vec4f>;

// Palette from the design specification, converted from sRGB to linear.
const OXBLOOD = vec3f(0.0685, 0.0075, 0.0110); // #4A151B
const SLATE = vec3f(0.0130, 0.0160, 0.0222); // #1E2229
const BONE = vec3f(0.9301, 0.9131, 0.8714); // #F7F5F0
const HELPER = vec3f(0.1590, 0.4735, 0.8070); // #6FB7E8

// Shiny healed tissue, and the wet flesh showing through it.
const SCAR = vec3f(0.19, 0.045, 0.040);
const WOUND = vec3f(0.10, 0.002, 0.004);

// Skin torn open just now.
const GUM = vec3f(0.115, 0.010, 0.017);
const RAW = vec3f(0.27, 0.012, 0.012);
// Old bone, and bone with blood rubbed into it.
const TOOTH = vec3f(0.27, 0.21, 0.135);
const STAIN = vec3f(0.09, 0.018, 0.012);

const IRIS = vec3f(0.72, 0.30, 0.035);
const IRIS_EDGE = vec3f(0.24, 0.055, 0.008);
const SCLERA = vec3f(0.10, 0.045, 0.030);
const PUPIL = vec3f(0.003);

const KEY_LIGHT = vec3f(-0.42, 0.74, 0.52);
const MAX_STEPS = 256;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    // One triangle that covers the screen.
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn surface_normal(p: vec3f, h: f32) -> vec3f {
    let k = vec2f(1.0, -1.0);
    clay_measure(p, h * sqrt(3.0));
    let slope =
        k.xyy * field_distance(p + k.xyy * h) + k.yyx * field_distance(p + k.yyx * h)
            + k.yxy * field_distance(p + k.yxy * h) + k.xxx * field_distance(p + k.xxx * h);
    clay_measured();
    return normalize(slope);
}

// Where the ray enters and leaves the sphere around the creature.
fn bounds_span(origin: vec3f, ray: vec3f) -> vec2f {
    let to_eye = origin - view.bounds_center;
    let b = dot(to_eye, ray);
    let inside = b * b - dot(to_eye, to_eye) + view.bounds_radius * view.bounds_radius;
    if inside <= 0.0 {
        return vec2f(0.0, -1.0);
    }
    return vec2f(max(-b - sqrt(inside), 0.0), -b + sqrt(inside));
}

// Picks the segments that can matter within `reach` of a ray up to `end`,
// or `spread` further out per unit along it. Leaving out the rest does not move the
// surface where the ray meets it.
fn look_along(origin: vec3f, ray: vec3f, end: f32, reach: f32, spread: f32) {
    let count = arrayLength(&segments);
    // Webs and heads always count.
    var rise = clay_number(CLAY_OTHERS);
    for (var word = 0u; word < MASK_WORDS; word++) {
        var bits = 0u;
        for (var i = word * 32u; i < min(count, word * 32u + 32u); i++) {
            let toward = segments[i].center - origin;
            let t = clamp(dot(toward, ray), 0.0, end);
            let around = segments[i].reach + segments[i].softness + segments[i].rise;
            let near = around + reach + spread * (t + around);
            let away = toward - ray * t;
            // Outside its fold's sphere, a segment has nothing to push out.
            let to_fold = segments[i].fold_center - origin;
            let fold_t = clamp(dot(to_fold, ray), 0.0, end);
            let fold_away = to_fold - ray * fold_t;
            let fold_near = segments[i].fold_radius + length(segments[i].fold_along) + segments[i].rise + reach + spread * fold_t;
            let in_fold = segments[i].fold_height > 0.0
                && dot(fold_away, fold_away) < fold_near * fold_near;
            if in_fold || (segments[i].is_contact == 0u && dot(away, away) < near * near) {
                bits |= 1u << (i % 32u);
                rise = max(rise, segments[i].rise);
            }
        }
        nearby[word] = bits;
    }
    // Any past the last bit always count.
    clay_reach = select(1e6, rise + clay_number(CLAY_VOXEL), count <= MASK_WORDS * 32u);
    if arrayLength(&corners) < 2u {
        return;
    }
    let plate_count = arrayLength(&plates);
    for (var word = 0u; word < PLATE_WORDS; word++) {
        var bits = 0u;
        for (var i = word * 32u; i < min(plate_count, word * 32u + 32u); i++) {
            let toward = plates[i].center - origin;
            let t = clamp(dot(toward, ray), 0.0, end);
            let around = plates[i].radius + plates[i].softness + plates[i].stray - plates[i].peel + plates[i].rise;
            let near = around + reach + spread * (t + around);
            let away = toward - ray * t;
            if dot(away, away) < near * near {
                bits |= 1u << (i % 32u);
            }
        }
        plates_nearby[word] = bits;
    }
}

// Distance to the surface along the ray, or -1 for a miss.
fn march(origin: vec3f, ray: vec3f) -> f32 {
    let span = bounds_span(origin, ray);
    if span.y < span.x {
        return -1.0;
    }
    look_along(origin, ray, span.y, view.scar_height + view.fold_height + 0.001, 0.0);
    var t = span.x;
    for (var i = 0; i < MAX_STEPS && t < span.y; i++) {
        let p = origin + ray * t;
        let flesh = flesh_near(p, view.flesh_slope);
        // Until the flesh is close, scars cannot matter. This keeps their steeper
        // slope from slowing down the whole ray.
        let clear = (flesh.distance - view.scar_height) / flesh.slope;
        if clear > 0.002 {
            t += min(clear, flesh.horizon);
            continue;
        }
        let scar = scarring(p);
        let skin = flesh.skin - scar.raised + scar.carved;
        let step = min(skin, flesh.hard + scar.gouged) / (flesh.slope + view.scar_slope);
        if step < 0.25 * view.pixel * t {
            return t;
        }
        t += min(step, flesh.horizon);
    }
    return -1.0;
}

// Shadows and occlusion ignore scars, which are too shallow to cast any.
fn soft_shadow(origin: vec3f, ray: vec3f) -> f32 {
    let end = bounds_span(origin, ray).y;
    // Flesh further out than this does not dim the light.
    look_along(origin, ray, end, view.fold_height + 0.001, 1.0 / 12.0);
    var light = 1.0;
    var t = 0.01;
    for (var i = 0; i < 64 && t < end; i++) {
        let flesh = flesh_near(origin + ray * t, view.flesh_slope);
        light = min(light, 0.5 + 6.0 * flesh.distance / t);
        if light <= 0.0 {
            return 0.0;
        }
        t += max(min(flesh.distance / flesh.slope, flesh.horizon), 0.004);
    }
    return smoothstep(0.0, 1.0, light);
}

fn ambient_occlusion(p: vec3f, n: vec3f) -> f32 {
    look_along(p, n, 0.09, 0.09 + view.fold_height, 0.0);
    var hidden = 0.0;
    var weight = 1.0;
    for (var i = 1; i <= 5; i++) {
        let reach = 0.018 * f32(i);
        hidden += weight * max(reach - flesh_distance(p + n * reach), 0.0);
        weight *= 0.7;
    }
    return clamp(1.0 - 7.0 * hidden, 0.0, 1.0);
}

// A wet ball with an iris and a pupil in it.
fn eyeball(eye: Eye, p: vec3f, n: vec3f, ray: vec3f, shadow: f32, occlusion: f32) -> vec3f {
    let q = (p - eye.center) * eye.turn / eye.size;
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
    let iris = mix(IRIS, IRIS_EDGE, smoothstep(0.25, 0.68, from_middle)) * fibers;
    var color = mix(iris, SCLERA, smoothstep(0.66, 0.74, from_middle));
    color = mix(PUPIL, color, smoothstep(0.92, 1.08, dark));
    if q.z < 0.0 {
        color = SCLERA;
    }
    let key = normalize(KEY_LIGHT);
    let direct = max((dot(n, key) + 0.35) / 1.35, 0.0) * mix(0.25, 1.0, shadow) * 2.4;
    color *= direct + mix(0.35, 1.1, 0.5 + 0.5 * n.y) * mix(0.35, 1.0, occlusion);
    // Wet, so a lamp and the sky show in it even in the shade.
    let halfway = normalize(key - ray);
    let glint = smoothstep(0.985, 0.992, dot(n, halfway));
    let mirrored = reflect(ray, n);
    let sheen = pow(clamp(1.0 + dot(n, ray), 0.0, 1.0), 3.0) * (0.5 + 0.5 * mirrored.y);
    return color + vec3f(0.85) * glint + vec3f(0.16, 0.19, 0.25) * sheen * occlusion;
}

fn clay(p: vec3f, n: vec3f, ray: vec3f) -> vec3f {
    // Before the light looks along other rays.
    let layers = flesh_near(p, 1.0);
    let key = normalize(KEY_LIGHT);
    let facing = dot(n, key);
    let shadow = soft_shadow(p + n * 0.003, key);
    let occlusion = ambient_occlusion(p, n);

    // Wrapped, so light creeps past the edge the way it does in flesh.
    let wrapped = pow(max((facing + 0.35) / 1.35, 0.0), 1.5);
    let direct = wrapped * mix(0.12, 1.0, shadow) * vec3f(1.0, 0.94, 0.86) * 3.4;
    let sky = mix(0.35, 1.1, 0.5 + 0.5 * n.y) * vec3f(0.80, 0.90, 1.1) * occlusion;
    let scar = scarring(p);
    let healed = smoothstep(0.05, 1.0, scar.swelling);
    
    let cut = smoothstep(0.25, 0.75, scar.wound);
    // Wet and dark, down into the throat.
    let inside = 1.0 - smoothstep(0.001, 0.011, mouth_near(p));
    let bare_tissue = mix(mix(OXBLOOD, RAW, layers.raw), GUM, inside);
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
    var solid = TOOTH;
    var shine = 0.0;
    if layers.plate != NO_PLATE {
        solid = plates[layers.plate].color;
        shine = plates[layers.plate].shine;
    }
    let plate = mix(solid, STAIN, clamp(stain, 0.0, 1.0) * 0.85);
    var color = mix(tissue * mix(1.0, 0.6, cut), plate, bare) * (direct + sky);

    let halfway = normalize(key - ray);
    let gloss = pow(max(dot(n, halfway), 0.0), 42.0) * mix(0.16, 0.5, max(max(healed * 0.6, max(cut, max(inside, 1.6 * layers.raw))) * (1.0 - bare), shine * bare));
    color += BONE * gloss * shadow * max(facing, 0.0);

    let rim = pow(clamp(1.0 - dot(n, -ray), 0.0, 1.0), 3.5);
    color += vec3f(0.16, 0.19, 0.25) * rim * occlusion * (0.35 + 0.65 * max(n.y, 0.0));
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

// How strongly the grid on the ground covers what is behind it. There is none from below.
fn ground_cover(ray: vec3f) -> f32 {
    let above = view.eye.y - view.ground_height;
    if view.ground_reach <= 0.0 || above <= 0.0 || ray.y > -1e-5 {
        return 0.0;
    }
    let t = above / -ray.y;
    let p = view.eye + ray * t;
    let away = length(p.xz - view.ground_middle) / view.ground_reach;
    if away >= 1.0 {
        return 0.0;
    }
    // How far a pixel to the right and one up go on the ground.
    let step = view.pixel * t * dot(ray, view.forward);
    let right = normalize(view.right) * step;
    let up = normalize(view.up) * step;
    let over = abs(right.xz - ray.xz * (right.y / ray.y));
    let up_over = abs(up.xz - ray.xz * (up.y / ray.y));
    let pixel = max(sqrt(over * over + up_over * up_over), vec2f(1e-9));
    let scale = max(view.size.y / 900.0, 1.0);
    let small = p.xz / view.ground_square;
    let big = small / 10.0;
    let square = view.ground_square / pixel;
    let thin = grid_line(abs(small - round(small)) * square, square, scale);
    let bold = grid_line(abs(big - round(big)) * square * 10.0, square * 10.0, 1.4 * scale);
    // Going under it, it thins out before it is seen from the edge.
    let height = smoothstep(0.0, 0.02 * view.ground_reach, above);
    return max(0.035 * thin, 0.10 * bold) * (1.0 - smoothstep(0.25, 1.0, away)) * height;
}

// How strongly the armature's lines cover this ray.
// How much of the primary bones and of the secondary ones covers what is behind them. Those
// that stay out of the exported skeleton are dashed.
fn bone_cover(ray: vec3f) -> vec2f {
    var cover = vec2f(0.0);
    for (var i = 0u; i < arrayLength(&segments); i++) {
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
    for (var i = 0u; i < arrayLength(&handles) && view.handle_shape != 3u; i++) {
        let away = handle_away(handles[i].xyz - view.eye, ray);
        let kind = u32(handles[i].w);
        if view.handle_shape == 2u {
            let edge = select(0.0, 1.5, i == view.hot_handle);
            cover[kind] = max(cover[kind], 1.0 - smoothstep(edge - 0.5, edge + 0.5, away));
        } else if i == view.hot_handle {
            cover[kind] = max(cover[kind], 1.0 - smoothstep(7.5, 8.5, away));
        } else {
            cover[kind] = max(cover[kind], 1.0 - smoothstep(0.6, 1.6, abs(away - 5.0)));
        }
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
    if arrayLength(&corners) < 2u {
        return 0.0;
    }
    look_along(view.eye, ray, skin + 0.2, 0.01, 0.0);
    var cover = 0.0;
    for (var i = 0u; i < arrayLength(&plates); i++) {
        if i < PLATE_WORDS * 32u && (plates_nearby[i / 32u] & (1u << (i % 32u))) == 0u {
            continue;
        }
        // One that has broken through shows well enough on its own.
        if plates[i].peel > 0.0 {
            continue;
        }
        let deepest = skin + 7.0 * plates[i].thickness;
        var t = max(skin - 2.0 * plates[i].thickness, 0.0);
        var closest = 1e6;
        for (var step = 0; step < 48 && t < deepest; step++) {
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

fn shade(uv: vec2f) -> vec3f {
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
    } else {
        color = mix(color, BONE, ground_cover(ray));
    }
    if view.show_bones != 0u {
        let cover = bone_cover(ray);
        color = mix(mix(color, HELPER, cover.y), BONE, cover.x);
    }
    return min(color, vec3f(1.0));
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let samples = view.samples;
    var color = vec3f(0.0);
    for (var i = 0u; i < samples * samples; i++) {
        let offset = (vec2f(f32(i % samples), f32(i / samples)) + 0.5) / f32(samples) - 0.5;
        let uv = (position.xy + offset) / view.size * 2.0 - 1.0;
        color += shade(vec2f(uv.x, -uv.y));
    }
    return vec4f(color / f32(samples * samples), 1.0);
}
