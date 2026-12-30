// Hair, drawn as thin strips over a body that is drawn already. The first part of `View` is that
// of viewport.wgsl.
struct View {
    eye: vec3f,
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
}

struct LockPoint {
    center: vec3f,
    radius: f32,
    // Points out of the lock, without twisting from one point to the next. Away from the skin
    // if the lock lies on it, and the longer the flatter it lies, up to 1.
    side: vec3f,
    // Something about the whole lock, another thing at each point. See the numbers below.
    extra: f32,
}

// These match hair.rs.
const LOCK_POINTS = 16u;
const STRIDE = 1024u;
const NEAR = 0.001;

// At which point of a lock each number about it is. They match `Lock::told` in hair.rs.
const SHARE = 0u;
const SEED = 1u;
const STEPS = 2u;
const WAVE = 3u;
const WAVES = 4u;
const CLUMP = 5u;
const FRIZZ = 6u;
const STRAY = 7u;
const ROOT = 8u;
const TIP = 11u;
// Whether it is a feather, and how closed that is.
const VANE = 14u;
// The same place as for how a feather is zipped, which hair is not.
const FUR = 15u;
const ZIPPED = 15u;
// How thick the hairs of fur are, relative to others.
const FINE = 0.12;
// How many points hair in a lock gathers in, and how many of all hairs can stand out.
const CLUMPS = 7u;
const STRAYS = 0.3;
// Half the least width of a hair in pixels, so that it doesn't slip between the samples. Any
// more would make fine hair coarse and pale on a creature that is small in the image.
override LEAST = 0.55;

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<storage, read> locks: array<LockPoint>;
@group(0) @binding(2) var body_color: texture_2d<f32>;
@group(0) @binding(3) var body_depth: texture_2d<f32>;

struct Body {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
}

// The body that was drawn before, with how far away it is, so that it hides hair.
@vertex
fn cover(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn body(@builtin(position) position: vec4f) -> Body {
    let at = vec2i(position.xy);
    let ahead = textureLoad(body_depth, at, 0).x;
    return Body(textureLoad(body_color, at, 0), select(0.0, min(NEAR / ahead, 1.0), ahead > 0.0));
}

struct Strand {
    @builtin(position) position: vec4f,
    @location(0) along: vec3f,
    // Out of the middle of the lock.
    @location(1) out: vec3f,
    @location(2) ray: vec3f,
    // How far along it is, how far from the middle of the lock, and a number of its own.
    @location(3) place: vec3f,
    @location(4) @interpolate(flat) root: vec3f,
    @location(5) @interpolate(flat) tip: vec3f,
    @location(6) @interpolate(flat) fur: f32,
}

fn told(lock: u32, what: u32) -> f32 {
    return locks[lock * LOCK_POINTS + what].extra;
}

fn mixed(n: u32) -> u32 {
    var x = n * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    return (x >> 22u) ^ x;
}

// A number from 0 to 1 that is always the same for the same strand.
fn chance(n: u32) -> f32 {
    return f32(mixed(n) >> 8u) / 16777216.0;
}

// Where in a lock that is one thick a hair is, to its side and across.
fn spot(seed: u32) -> vec2f {
    let angle = 6.2831853 * chance(seed);
    return vec2f(cos(angle), sin(angle)) * sqrt(chance(seed + 2u));
}

fn strand_at(lock: u32, seed: u32, t: f32, spread: f32) -> vec3f {
    let at = t * f32(LOCK_POINTS - 1u);
    let i = min(u32(at), LOCK_POINTS - 2u);
    let a = locks[lock * LOCK_POINTS + i];
    let b = locks[lock * LOCK_POINTS + i + 1u];
    let f = at - f32(i);
    let ahead = normalize(b.center - a.center);
    let side = normalize(mix(a.side, b.side, f));
    let other = cross(ahead, side);
    let radius = mix(a.radius, b.radius, f);
    // It wanders a little around the middle. Short hairs would look like hooks.
    let fur = told(lock, FUR);
    let turn = 0.8 * (1.0 - 0.75 * fur) * sin(5.0 * t + 6.28 * chance(seed + 1u));
    let own = spot(seed);
    var off = vec2f(own.x * cos(turn) - own.y * sin(turn), own.x * sin(turn) + own.y * cos(turn));

    let whole = u32(told(lock, SEED)) * STRIDE + STRIDE - 1u;
    let group = mixed(whole) + 16u * (mixed(seed + 6u) % CLUMPS);
    let gathers = told(lock, CLUMP) * smoothstep(0.0, 0.7, t);
    off = mix(off, 0.85 * spot(group) + 0.12 * own, gathers);
    // Some stand out, more toward the tip. Those in fur are straight, though the lock narrows.
    let narrow = mix(1.0, locks[lock * LOCK_POINTS + 5u].radius / max(radius, 1e-9), fur);
    if chance(seed + 7u) < STRAYS * told(lock, STRAY) {
        off += own * (narrow * t * (1.0 + 3.0 * chance(seed + 8u)));
    }
    off *= spread;

    let frizz = told(lock, FRIZZ) * t;
    let kinks = 6.2831853 * vec4f(chance(seed + 9u), chance(seed + 10u), chance(seed + 11u), chance(seed + 12u));
    off += 0.45 * frizz * vec2f(
        sin(19.0 * t + kinks.x) + 0.6 * sin(37.0 * t + kinks.y),
        sin(23.0 * t + kinks.z) + 0.6 * sin(41.0 * t + kinks.w),
    );

    // Hair that gathers waves together, and the rest nearly so.
    let wave = told(lock, WAVE);
    let phase = 6.2831853 * (told(lock, WAVES) * t + chance(whole) + 0.12 * chance(group + 1u))
        + 0.5 * chance(seed + 13u);
    let swing = 1.5 * wave * smoothstep(0.0, 0.3, t);
    off += swing * vec2f(sin(phase), wave * cos(phase));
    return mix(a.center, b.center, f) + (side * off.x + other * off.y) * radius;
}

struct Shaft {
    at: vec3f,
    ahead: vec3f,
    side: vec3f,
}

fn shaft_at(lock: u32, s: f32) -> Shaft {
    let at = clamp(s, 0.0, 1.0) * f32(LOCK_POINTS - 1u);
    let i = min(u32(at), LOCK_POINTS - 2u);
    let a = locks[lock * LOCK_POINTS + i];
    let b = locks[lock * LOCK_POINTS + i + 1u];
    return Shaft(mix(a.center, b.center, at - f32(i)), normalize(b.center - a.center), a.side);
}

// A strand of a feather. The first is its shaft, and the others go off to both sides.
fn barb(lock: u32, index: u32, corner: u32) -> Strand {
    let pairs = max((u32(told(lock, SHARE)) - 1u) / 2u, 1u);
    let zipped = told(lock, ZIPPED);
    let loose = 1.0 - zipped;
    let wide = locks[lock * LOCK_POINTS].radius;
    let seed = mixed(u32(told(lock, SEED)) * STRIDE + index);
    let t = f32(corner / 2u) / told(lock, STEPS);
    let first = locks[lock * LOCK_POINTS].center;
    let long = distance(first, locks[lock * LOCK_POINTS + LOCK_POINTS - 1u].center);
    var p: vec3f;
    var along: vec3f;
    var out: vec3f;
    var across: vec3f;
    var half_width: f32;
    var s = t;
    var own = 1.0;
    var open = 1.0;
    let is_shaft = index == 0u;
    if is_shaft {
        let shaft = shaft_at(lock, t * 0.97);
        p = shaft.at;
        along = shaft.ahead;
        out = cross(shaft.side, shaft.ahead);
        across = shaft.side;
        half_width = mix(0.07, 0.4, loose * loose) * mix(1.0, 0.25, loose) * wide * (1.0 - 0.85 * t);
    } else {
        // Near the skin the shaft is bare.
        s = mix(0.07, 1.0, (f32((index - 1u) / 2u) + 0.5) / f32(pairs));
        let shaft = shaft_at(lock, s);
        let flat = cross(shaft.side, shaft.ahead);
        let hand = f32(index & 1u) * 2.0 - 1.0;
        // Fluff stands out all around the shaft.
        let around = 3.14 * loose * loose * (chance(seed + 4u) - 0.5);
        let side = shaft.side * cos(around) + flat * sin(around);
        let reach = wide * sqrt(smoothstep(0.0, 0.3, s)) * sqrt(max(1.0 - pow(s, 5.0), 0.0))
            * (1.0 - 0.45 * loose * chance(seed));
        // They lean toward the tip. Loose ones go where they want, and curl.
        let lean = 0.8 + 0.9 * loose * (chance(seed + 1u) - 0.5);
        let curl = loose * 2.4 * (chance(seed + 2u) - 0.5);
        // All alike where it is closed, or feathers that lie on each other would mingle.
        let cup = 0.04 + 0.1 * loose * chance(seed + 3u);
        p = shaft.at + reach * (side * hand * t + shaft.ahead * lean * t * (0.6 + 0.4 * t)
            + flat * (curl - cup) * t * t);
        along = normalize(side * hand + shaft.ahead * lean * (0.6 + 0.8 * t) + flat * (curl - cup) * 2.0 * t);
        across = normalize(cross(flat, along));
        out = normalize(cross(along, across) - side * hand * 0.25);
        if dot(out, flat) < 0.0 {
            out = -out;
        }
        // Wide enough to lie over the next one, or thin with gaps.
        half_width = 0.5 * long / f32(pairs) * mix(0.22, 1.0, zipped * (2.0 - zipped)) * (1.0 - 0.7 * loose * t);
        own = mix(0.5, chance(seed + 5u), 0.15 + 0.85 * loose);
        // Darker toward the edge that is under the next feather.
        open = 1.0 - select(0.15, 0.6, hand < 0.0) * t * zipped;
    }
    // No two are quite the same color.
    own += 0.5 * (chance(mixed(u32(told(lock, SEED)))) - 0.5);
    let toward = p - view.eye;
    // Both sides are lit, and the shaft lies on top.
    out = select(out, -out, dot(out, toward) > 0.0);
    let from_eye = toward + select(vec3f(0.0), out * 0.03 * wide, is_shaft);
    half_width = max(half_width, LEAST * view.pixel * dot(from_eye, view.forward));
    let q = from_eye + across * (half_width * (f32(corner & 1u) * 2.0 - 1.0));
    return Strand(
        vec4f(
            dot(q, view.right) / dot(view.right, view.right),
            dot(q, view.up) / dot(view.up, view.up),
            NEAR,
            dot(q, view.forward),
        ),
        along,
        out,
        from_eye,
        vec3f(s, open, own),
        vec3f(told(lock, ROOT), told(lock, ROOT + 1u), told(lock, ROOT + 2u)),
        vec3f(told(lock, TIP), told(lock, TIP + 1u), told(lock, TIP + 2u)),
        0.0,
    );
}

@vertex
fn strand(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Strand {
    let lock = index / STRIDE;
    if told(lock, VANE) > 0.0 {
        return barb(lock, index % STRIDE, corner);
    }
    let share = max(told(lock, SHARE), 1.0);
    let fur = told(lock, FUR);
    // A single one is all there is of the lock, and runs down its middle.
    let spread = 1.0 - 1.0 / sqrt(share);
    let seed = mixed(u32(told(lock, SEED)) * STRIDE + index % STRIDE);
    // Not all of them are as long as the lock.
    let reach = 1.0 - 0.3 * chance(seed + 3u) * chance(seed + 4u) * spread;
    let t = f32(corner / 2u) / told(lock, STEPS);
    let p = strand_at(lock, seed, t * reach, spread);
    let along = normalize(
        strand_at(lock, seed, min(t * reach + 0.02, 1.0), spread)
            - strand_at(lock, seed, max(t * reach - 0.02, 0.0), spread)
    );
    let from_eye = p - view.eye;
    let ahead = dot(from_eye, view.forward);
    // Fewer strands are fatter, so that they fill the lock just as well. None is so thin that
    // it slips between the samples.
    let thick = mix(1.0, 1.3, spread) * locks[lock * LOCK_POINTS + 5u].radius / sqrt(share) * (1.0 - mix(0.7, 0.95, max(fur, 1.0 - spread)) * t * t)
        * mix(1.0, FINE, fur * spread);
    let half_width = max(thick, LEAST * view.pixel * ahead);
    let sideways = normalize(cross(from_eye, along));
    let q = from_eye + sideways * (half_width * (f32(corner & 1u) * 2.0 - 1.0));

    let i = min(u32(t * reach * f32(LOCK_POINTS - 1u)), LOCK_POINTS - 1u);
    let middle = locks[lock * LOCK_POINTS + i];
    let off = p - middle.center;
    var out = off - along * dot(off, along);
    if spread == 0.0 {
        // A single hair has no lock around it, so it is lit like a round thread.
        out = along * dot(from_eye, along) - from_eye;
    }
    // Fur is lit as one coat and not lock by lock. The side of a lock points away from the skin.
    let coat = middle.side - along * dot(middle.side, along);
    out = mix(out / max(length(out), 1e-6), coat / max(length(coat), 1e-6), 0.8 * fur * spread * min(length(middle.side), 1.0));
    let depth = dot(q, view.forward);
    return Strand(
        vec4f(
            dot(q, view.right) / dot(view.right, view.right),
            dot(q, view.up) / dot(view.up, view.up),
            NEAR,
            depth,
        ),
        along,
        out / max(length(out), 1e-6),
        from_eye,
        vec3f(t, mix(1.0, sqrt(chance(seed + 2u)), spread), chance(seed + 5u)),
        vec3f(told(lock, ROOT), told(lock, ROOT + 1u), told(lock, ROOT + 2u)),
        vec3f(told(lock, TIP), told(lock, TIP + 1u), told(lock, TIP + 2u)),
        fur,
    );
}

@fragment
fn hair(in: Strand) -> @location(0) vec4f {
    let along = normalize(in.along);
    let toward = -normalize(in.ray);
    let key = view.lamp;
    // Light on a thread, dimmed where the rest of the lock is in the way.
    let across = sqrt(max(1.0 - pow(dot(along, key), 2.0), 0.0));
    let facing = 0.5 + 0.5 * dot(normalize(in.out), key);
    let open = mix(mix(0.25, 0.65, in.fur), 1.0, in.place.y)
        * mix(mix(0.35, 0.7, in.fur), 1.0, smoothstep(0.0, 0.25, in.place.x));
    let half_way = normalize(key + toward);
    let glint = pow(max(1.0 - pow(dot(along, half_way), 2.0), 0.0), 60.0);
    // Lit from the front it is as bright as the color says.
    // Strands of fur differ less, or a short coat looks like strokes of a brush.
    let color = mix(in.root, in.tip, in.place.x) / 3.0 * mix(mix(0.7, 0.9, in.fur), mix(1.4, 1.15, in.fur), in.place.z);
    let sky = mix(0.35, 1.1, 0.5 + 0.5 * dot(in.out, view.sky));
    let lit = color * (across * facing * facing * 3.4 + sky) + vec3f(0.16, 0.14, 0.12) * (glint * facing * mix(1.0, 0.25, in.fur));
    // The lamp behind it glows through hair that has little of the lock in its way.
    let through = pow(max(dot(-toward, key), 0.0), 6.0) * in.place.y * in.place.y * smoothstep(0.1, 0.6, in.place.x);
    let glow = 4.0 * color * across * through;
    return vec4f(min((lit + glow) * open, vec3f(1.0)), 1.0);
}
