// GPU mirror of flesh-kernel's Field. tests/parity.rs checks that the two agree,
// so change them together.

// How many more steps all loops together may take for this ray. Some of them are as long as a
// number in a buffer says, and a graphics card that is stuck in one is reset, which takes other
// programs down with it. One that runs out is only a little wrong.
const MOST_STEPS = 60000u;
var<private> steps_left: u32 = MOST_STEPS;

// Counts a step of a loop. Returns false if there are none left.
fn spend() -> bool {
    if steps_left == 0u {
        return false;
    }
    steps_left--;
    return true;
}

struct Segment {
    start: vec3f,
    inv_length: f32,
    side: vec3f,
    lean: f32,
    axis: vec3f,
    length: f32,
    front: vec3f,
    softness: f32,
    radii: vec2f,
    // Curves the radius between its ends.
    bend: vec2f,
    // Aspect, pinch, flatten at each end.
    section0: vec3f,
    // 1 for a muscle, which has no bone to draw.
    is_muscle: u32,
    section1: vec3f,
    // How much thicker it is halfway along.
    swell: f32,
    // Sphere around the whole segment.
    center: vec3f,
    reach: f32,
    // Flesh pushed out where this bone folds against the one before it. The height
    // is 0 if it does not.
    fold_center: vec3f,
    fold_radius: f32,
    fold_normal: vec3f,
    fold_height: f32,
    fold_width: f32,
    fold_slope: f32,
    // Segments of one group melt together, and groups only touch.
    group: u32,
    // 1 for a place where parts touch, which has a fold and no flesh of its own.
    is_contact: u32,
    // From the center of the fold to either end of it.
    fold_along: vec3f,
    // How far clay stands out from it at most.
    rise: f32,
    // The piece of the bone that counts, from 0 to 1.
    span: vec2f,
    // The same for all pieces of a muscle, and 0 for a bone.
    strand: u32,
    // 1 if it goes along a curve.
    is_bowed: u32,
    // Which way it goes off the straight line, sideways and to the front, at each end. For
    // a shaped bone, the slopes of its miter, and `twist.x` is the tip of that.
    bow0: vec2f,
    bow1: vec2f,
    // How far the section is turned at each end.
    twist: vec2f,
    // Which of the shaped bones it is, counting from 1, or 0.
    contour: u32,
    is_secondary: u32,
    // How much softness is left where there is no crook.
    seam: f32,
    // Which part it is. One can be in many groups, which have their parts in the same order.
    part: u32,
    // How far its flesh is wrung about it at each end.
    wring: vec2f,
    // How much the distance to it changes at most per unit travelled.
    steep: f32,
}

struct ScarChunk {
    center: vec3f,
    radius: f32,
    first: u32,
    links: u32,
    // 1 if it is cut into a plate, 0 if into the skin.
    on_plate: u32,
}

// A hard plate or rod, and how the skin lies around it.
struct Plate {
    // Sphere around the whole plate.
    center: vec3f,
    radius: f32,
    origin: vec3f,
    thickness: f32,
    // The plate's own frame. The front is the way out of the body.
    side: vec3f,
    peel: f32,
    along: vec3f,
    softness: f32,
    front: vec3f,
    // How far the torn edge strays, and how torn it is.
    stray: f32,
    // The points of its outline.
    first: u32,
    count: u32,
    slope: f32,
    torn: f32,
    // How it curves.
    dome: vec3f,
    // 1 for a tube along the points, 2 for one along a curve through them, and 0 for a
    // sheet inside them.
    is_rod: u32,
    // How far clay stands out from it at most.
    rise: f32,
    // How much narrower a rod is than deep, and how much shallower on the back.
    narrow: f32,
    hollow: f32,
    shine: f32,
    color: vec3f,
    // How high the flesh swells up around it, and how far out from it.
    bulge: f32,
    collar: f32,
    // How deep the rings around a solid limb are cut, and how many there are from one point
    // to the next.
    ridge: f32,
    rings: f32,
    // How much of the second color there is at the tip, and how blotchy the colors are.
    fade: f32,
    tip_color: vec3f,
    mottle: f32,
}

// A piece of the thin skin between two bones.
struct Web {
    // At the start and the free end on the first bone, then the same on the second.
    a0: vec3f,
    thick0: f32,
    a1: vec3f,
    thick1: f32,
    b0: vec3f,
    // How high its pleats stand at the start and at the free end.
    pleat0: f32,
    b1: vec3f,
    pleat1: f32,
    // Sphere around it all.
    center: vec3f,
    radius: f32,
    // The segments that it melts into.
    bones: vec4u,
    hang: f32,
    steep: f32,
    softness: f32,
}

@group(0) @binding(0) var<storage, read> segments: array<Segment>;
@group(0) @binding(2) var<storage, read> scar_chunks: array<ScarChunk>;
// Position and width. Without scars there is one unused point, since buffers
// cannot be empty.
@group(0) @binding(3) var<storage, read> scar_points: array<vec4f>;
@group(0) @binding(5) var<storage, read> plates: array<Plate>;
// The last number is which corner comes next, counted from the plate's first. For a rod,
// where that is always the next one, it is how thick the rod is there.
// Without plates there is one unused corner and one unused plate.
@group(0) @binding(6) var<storage, read> corners: array<vec4f>;

// Without webs there is one that is infinitely far away.
@group(0) @binding(7) var<storage, read> webs: array<Web>;
// The sculpted clay, all in one: a head, the bones, and the grid. ClayBuffer in clay.rs
// says what is where. Without clay there is only the head, and that is 0.
@group(0) @binding(8) var<storage, read> clay_data: array<u32>;

// How far the skin has moved from where the bones have it, on a grid: `Drift` in the kernel.
// The first layer only says where the grid starts and how long the sides of its cells are, and
// then how steep it gets at most. If there are no more layers, all skin is where it belongs.
@group(0) @binding(15) var drift: texture_3d<f32>;

// How the floor pushes the flesh above it: `Press` in the kernel, and its `rows`. Nothing is
// pressed if there is only one row.
@group(0) @binding(17) var press: texture_2d<f32>;

var<private> drift_asked: vec3f = vec3f(1e9);
var<private> drift_found: vec3f;

/// Whether this version of the shader can press flesh flat at all. Only having that in it slows
/// a card down, so there is another version without, see `Abilities`.
const PRESSES: bool = true;

/// Whether the samples of a pixel share their steps, see `Abilities`.
const SHARES_STEPS: bool = true;

/// Whether smooth skin is lit by the flesh too, and not by the samples in the map, see `Abilities`.
const ASKS_FLESH: bool = true;

fn has_press() -> bool {
    if !PRESSES {
        return false;
    }
    return textureDimensions(press).y > 1u;
}

fn has_wobble() -> bool {
    return textureDimensions(drift).z > 1u;
}

fn has_drift() -> bool {
    return has_wobble() || has_press();
}

// How much steeper it can make distances within `r` of `p`.
fn press_steep(p: vec3f, r: f32) -> f32 {
    if !has_press() {
        return 1.0;
    }
    let middle = textureLoad(press, vec2u(1u, 0u), 0);
    let high = dot(p - middle.xyz, textureLoad(press, vec2u(4u, 0u), 0).xyz);
    return select(1.0 + middle.w, 1.0, high - r >= textureLoad(press, vec2u(0u), 0).w);
}

// How far one can go from `p` if it were `room` without anything getting steeper where the floor
// presses on it.
fn room_above_press(p: vec3f, room: f32) -> f32 {
    if !has_press() {
        return room;
    }
    let middle = textureLoad(press, vec2u(1u, 0u), 0);
    let high = dot(p - middle.xyz, textureLoad(press, vec2u(4u, 0u), 0).xyz);
    let gap = high - textureLoad(press, vec2u(0u), 0).w;
    if gap <= 0.0 || room <= gap {
        return room;
    }
    return gap + (room - gap) / (1.0 + middle.w);
}

// Where the flesh at `p` would be without the floor. The same as `Press::from`.
fn unpressed(p: vec3f) -> vec3f {
    let head = textureLoad(press, vec2u(0u), 0);
    let off = p - textureLoad(press, vec2u(1u, 0u), 0).xyz;
    let up = textureLoad(press, vec2u(4u, 0u), 0).xyz;
    let high = dot(off, up);
    if high >= head.w {
        return p;
    }
    let one = textureLoad(press, vec2u(2u, 0u), 0).xyz;
    let other = textureLoad(press, vec2u(3u, 0u), 0).xyz;
    let last = vec2f(textureDimensions(press) - vec2u(0u, 1u)) - 1.5;
    let place = (vec2f(dot(off, one), dot(off, other)) - head.xy) / head.z;
    if any(place < vec2f(0.0)) || any(place > last + 0.5) {
        return p;
    }
    let at = clamp(place, vec2f(0.5), last - 1e-3);
    let middle = floor(at + 0.5);
    let t = at - middle;
    let before = 0.5 * (0.5 - t) * (0.5 - t);
    let here = 0.75 - t * t;
    let after = 0.5 * (0.5 + t) * (0.5 + t);
    // The first row is the head.
    let first = vec2i(middle) + vec2i(-1, 0);
    let y = vec3f(before.y, here.y, after.y);
    var push = vec4f(0.0);
    for (var i = 0; i < 3; i++) {
        let row = first + vec2i(0, i);
        push += y[i] * (before.x * textureLoad(press, row, 0)
            + here.x * textureLoad(press, row + vec2i(1, 0), 0)
            + after.x * textureLoad(press, row + vec2i(2, 0), 0));
    }
    let way = clamp(high / max(push.w, 1e-9), 0.0, 1.0);
    let share = 1.0 - way * way * (3.0 - 2.0 * way);
    return p - (one * push.x + other * push.y + up * push.z) * share;
}

// How much steeper distances to the skin can get by both within `r` of `p`.
fn drift_steep_near(p: vec3f, r: f32) -> f32 {
    var steep = press_steep(p, r);
    if has_wobble() {
        steep *= 1.0 + textureLoad(drift, vec3u(1u, 0u, 0u), 0).x;
    }
    return steep;
}

// The same for all that one can get to from `p`. The map looks after the floor itself, with
// `room_above_press`.
fn drift_steep_from(p: vec3f) -> f32 {
    return drift_steep_near(p, select(1e9, 0.0, is_mapping));
}

// Where the skin at `p` would be if it had not moved. The same as `Drift::at`.
fn undrifted(p: vec3f) -> vec3f {
    if !has_drift() {
        return p;
    }
    if all(p == drift_asked) {
        return drift_found;
    }
    var lifted = p;
    if has_press() {
        lifted = unpressed(p);
    }
    if !has_wobble() {
        drift_asked = p;
        drift_found = lifted;
        return lifted;
    }
    let grid = textureLoad(drift, vec3u(0u), 0);
    let count = vec3f(textureDimensions(drift) - vec3u(0u, 0u, 1u));
    let at = clamp((lifted - grid.xyz) / grid.w, vec3f(0.5), count - 1.501);
    let middle = floor(at + 0.5);
    let t = at - middle;
    let before = 0.5 * (0.5 - t) * (0.5 - t);
    let here = 0.75 - t * t;
    let after = 0.5 * (0.5 + t) * (0.5 + t);
    let first = vec3i(middle) + vec3i(-1, -1, 0);
    let x = vec3f(before.x, here.x, after.x);
    let y = vec3f(before.y, here.y, after.y);
    let z = vec3f(before.z, here.z, after.z);
    var away = vec3f(0.0);
    for (var i = 0; i < 9; i++) {
        let row = first + vec3i(0, i % 3, i / 3);
        away += y[i % 3] * z[i / 3] * (x.x * textureLoad(drift, row, 0).xyz
            + x.y * textureLoad(drift, row + vec3i(1, 0, 0), 0).xyz
            + x.z * textureLoad(drift, row + vec3i(2, 0, 0), 0).xyz);
    }
    drift_asked = p;
    drift_found = lifted - away;
    return drift_found;
}

fn section_reach(section: vec3f, n: vec3f) -> f32 {
    let w = sqrt(section.x);
    let x = n.x / w;
    let z = n.z * w;
    let ellipse = x * x + n.y * n.y + z * z;
    let press = 5.0 * section.z * z;
    let press2 = press * press;
    let ridge = n.z * (n.z * n.z - 3.0 * n.x * n.x);
    return (1.0 + 0.125 * section.y * ridge) / sqrt(sqrt(ellipse * ellipse + press2 * press2));
}

fn in_frame(index: u32, p: vec3f) -> vec3f {
    let s = &segments[index];
    let d = p - (*s).start;
    return vec3f(dot(d, (*s).side), dot(d, (*s).axis), dot(d, (*s).front));
}

// How far off the straight line a bowed segment is at `t`.
fn bow_offset(index: u32, at: f32) -> vec2f {
    let s = &segments[index];
    let t = clamp(at, 0.0, 1.0);
    return (*s).bow0 * (t * (1.0 - t) * (1.0 - t) + min(at, 0.0))
        + (*s).bow1 * (max(at - 1.0, 0.0) - t * t * (1.0 - t));
}

// Which way it goes there, per unit along it.
fn bow_slope(index: u32, at: f32) -> vec2f {
    let s = &segments[index];
    let t = clamp(at, 0.0, 1.0);
    return ((*s).bow0 * ((1.0 - t) * (1.0 - 3.0 * t)) - (*s).bow1 * (t * (2.0 - 3.0 * t)))
        * (*s).inv_length;
}

// Where a point in the segment's frame would be if that were straight. The same as in
// capsule.rs.
fn unbowed(index: u32, q: vec3f) -> vec3f {
    let s = &segments[index];
    var t = q.y * (*s).inv_length;
    var off = q.xz - bow_offset(index, t);
    let way = bow_slope(index, t);
    let near = min(3.0 * max((*s).radii.x, (*s).radii.y) / max(length(off), 1e-20), 1.0);
    let along = near * dot(off, way) / (1.0 + dot(way, way));
    let y = q.y + along;
    t = y * (*s).inv_length;
    off = q.xz - bow_offset(index, t);
    let away = dot(off, off);
    off *= sqrt((away + along * along) / max(away, 1e-20));
    let on = clamp(y, 0.0, (*s).length);
    let past = (y - on) * length(vec3f(bow_slope(index, t), 1.0));
    let angle = mix((*s).twist.x, (*s).twist.y, clamp(t, 0.0, 1.0));
    let turn = vec2f(cos(angle), sin(angle));
    return vec3f(off.x * turn.x - off.y * turn.y, on + past, off.x * turn.y + off.y * turn.x);
}

fn is_mitred(index: u32) -> bool {
    let s = &segments[index];
    return (*s).contour != 0u && (any((*s).bow0 != vec2f(0.0)) || any((*s).bow1 != vec2f(0.0)));
}

// A direction in the frame of a leaning section. The same as `Miter::frame` in contour.rs.
fn in_section(index: u32, t: f32, q: vec3f) -> vec3f {
    let s = &segments[index];
    let lean = mix((*s).bow0, (*s).bow1, t);
    let along = normalize(vec3f(lean.x, 1.0, lean.y));
    let tipped = vec3f(0.0, (*s).twist.x, 1.0);
    let front = normalize(tipped - along * dot(tipped, along));
    return vec3f(dot(q, cross(along, front)), dot(q, along), dot(q, front));
}

fn miter_offset(index: u32, t: f32) -> vec2f {
    let s = 1.0 - t;
    return segments[index].bow0 * (t * s * s) - segments[index].bow1 * (t * t * s);
}

// The section that a point is on, as `Miter::section` has it.
fn miter_section(index: u32, q: vec3f) -> f32 {
    let a = segments[index].bow0;
    let b = segments[index].bow1;
    var t = clamp(q.y, 0.0, 1.0);
    for (var i = 0; i < 3; i++) {
        let s = 1.0 - t;
        let lean = mix(a, b, t);
        let away = q.xz - miter_offset(index, t);
        let gap = q.y - t + dot(away, lean);
        let rise = a * (s * (1.0 - 3.0 * t)) - b * (t * (2.0 - 3.0 * t));
        let slope = dot(away, b - a) - dot(rise, lean) - 1.0;
        t = clamp(t - gap / min(slope, -0.25), 0.0, 1.0);
    }
    return t;
}

// A direction turned about y.
fn spun(n: vec3f, angle: f32) -> vec3f {
    let turn = vec2f(cos(angle), sin(angle));
    return vec3f(n.x * turn.x + n.z * turn.y, n.y, n.z * turn.x - n.x * turn.y);
}

// A direction seen from the flesh of a segment at `t`, as `TaperedCapsule::unwrung` has it.
fn unwrung(index: u32, t: f32, n: vec3f) -> vec3f {
    let wring = segments[index].wring;
    if all(wring == vec2f(0.0)) {
        return n;
    }
    return spun(n, -mix(wring.x, wring.y, t));
}

// Distance to the ball of flesh that the segment starts from.
fn start_ball(index: u32, p: vec3f) -> f32 {
    let s = &segments[index];
    var q = in_frame(index, p);
    if is_mitred(index) {
        q = in_section(index, 0.0, q);
    }
    q = unwrung(index, 0.0, q);
    let away = length(q);
    let n = select(vec3f(0.0, 0.0, 1.0), q / max(away, 1e-20), away > 0.0);
    return away - (*s).radii.x * section_reach((*s).section0, n)
        * contour_out(index, 0.0, (*s).radii.x, n, away) / (1.0 - cap_slope(index, 0.0) * n.y);
}

// How much further out the skin of a bone is for the shape of its flesh, at `t` along it in
// the direction `n`, seen from `away` from it. The same as `TaperedCapsule::out`.
fn contour_out(index: u32, t: f32, radius: f32, n: vec3f, away: f32) -> f32 {
    let contour = segments[index].contour;
    if contour == 0u {
        return 1.0;
    }
    let bone = u32(head_data[3]) + (contour - 1u) * 5u;
    let start = u32(head_data[bone]);
    let rows = u32(head_data[start]);
    let spokes = u32(head_data[start + 1u]);
    let means = start + 2u;
    let numbers = means + rows;
    var on_bone = t + n.y * min(away, radius * 8.0) * segments[index].inv_length;
    // Read either way. Doing it only where needed crashed CPU Vulkan.
    let paces = vec2f(head_data[bone + 3u], head_data[bone + 4u]);
    on_bone = clamp(on_bone, 0.0, 1.0) + min(on_bone, 0.0) * paces.x + max(on_bone - 1.0, 0.0) * paces.y;
    let along = clamp(mix(head_data[bone + 1u], head_data[bone + 2u], on_bone), 0.0, 1.0);
    let row = along * f32(rows - 1u);
    let first_row = min(u32(row), rows - 2u);
    let off_axis = dot(n.xz, n.xz);
    let level = off_axis * (2.0 - off_axis);
    // Along the bone there is no angle.
    let turn = atan2(n.x, select(n.z, 1.0, level == 0.0)) / 6.28318531;
    let spoke = (turn - floor(turn)) * f32(spokes);
    let first_spoke = min(u32(spoke), spokes - 1u);
    let across = curve_weights(row - f32(first_row));
    let down = curve_weights(spoke - f32(first_spoke));
    let around = (vec4u(0u, 1u, 2u, 3u) + first_spoke + spokes - 1u) % spokes;
    var out = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let at = clamp(first_row + i, 1u, rows) - 1u;
        let four = numbers + at * spokes + around;
        let mean = head_data[means + at];
        let here = dot(down, vec4f(head_data[four.x], head_data[four.y], head_data[four.z], head_data[four.w]));
        out += across[i] * mix(mean, here, level);
    }
    return out;
}

// How fast the radius of a cap changes along the bone. Only a curved bone's do.
fn cap_slope(index: u32, t: f32) -> f32 {
    let bend = segments[index].bend;
    if all(bend == vec2f(0.0)) {
        return 0.0;
    }
    let curve = bend.x * (1.0 - t) * (1.0 - 3.0 * t) - bend.y * t * (2.0 - 3.0 * t);
    let rise = segments[index].radii.y - segments[index].radii.x + curve;
    return clamp(rise * segments[index].inv_length, -0.5, 0.5);
}

fn segment_distance(index: u32, p: vec3f) -> f32 {
    return segment_within(index, p, segments[index].span);
}

// Distance to the piece of a segment between two places along the bone.
fn segment_within(index: u32, p: vec3f, span: vec2f) -> f32 {
    let s = &segments[index];
    var q = in_frame(index, p);
    if (*s).is_bowed != 0u {
        q = unbowed(index, q);
    }
    var t = clamp((q.y + length(q.xz) * (*s).lean) * (*s).inv_length, span.x, span.y);
    var from_bone = vec3f(q.x, q.y - t * (*s).length, q.z);
    if is_mitred(index) {
        t = clamp(miter_section(index, q * (*s).inv_length), span.x, span.y);
        let middle = miter_offset(index, t);
        from_bone = in_section(index, t, q - vec3f(middle.x, t, middle.y) * (*s).length);
    }
    let away = length(from_bone);
    let ahead = select(vec3f(0.0, 0.0, 1.0), from_bone / max(away, 1e-20), away > 0.0);
    let n = unwrung(index, t, ahead);
    let section = mix((*s).section0, (*s).section1, t * t * (3.0 - 2.0 * t));
    let curve = t * (1.0 - t) * ((*s).bend.x * (1.0 - t) - (*s).bend.y * t);
    let hump = 4.0 * t * (1.0 - t);
    let radius = mix((*s).radii.x, (*s).radii.y, t) + curve + (*s).swell * hump * hump;
    return away - radius * section_reach(section, n) * contour_out(index, t, radius, n, away)
        / (1.0 - cap_slope(index, t) * n.y);
}

// Mostly fills the crook between the shapes. `ball` is the joint they share.
fn smooth_min(a: f32, b: f32, softness: f32, ball: f32, seam: f32) -> f32 {
    let past_a = max(ball - a, 0.0);
    let past_b = max(ball - b, 0.0);
    let crook = 2.0 * past_a * past_b / max(past_a + past_b, 1e-20);
    let reach = softness * sqrt((crook + seam * softness) / max(crook + 0.5 * softness, 1e-20));
    let overlap = max(reach - abs(a - b), 0.0);
    return min(a, b) - overlap * overlap / (4.0 * max(reach, 1e-20));
}

// The most rounds of closing in on the nearest point of a web, as in web.rs.
const WEB_ROUNDS = 5;
const WEB_TURNS = 12.566370614;

struct OnWeb {
    at: vec3f,
    // How the place moves toward the other bone and outward.
    du: vec3f,
    dv: vec3f,
}

fn on_web(index: u32, u: f32, v: f32) -> OnWeb {
    let a0 = webs[index].a0;
    let along = webs[index].a1 - a0;
    let across = webs[index].b0 - a0;
    let twist = webs[index].b1 - webs[index].b0 - along;
    let hang = webs[index].hang;
    let edge = 1.0 - hang * 4.0 * u * (1.0 - u);
    let bend = -hang * 4.0 * (1.0 - 2.0 * u);
    let w = v * edge;
    let out = along + twist * u;
    return OnWeb(a0 + across * u + out * w, across + twist * w + out * (v * bend), out * edge);
}

fn web_from(index: u32, p: vec3f, start: f32) -> f32 {
    var u = start;
    var v = 0.5;
    for (var i = 0; i < WEB_ROUNDS; i++) {
        let here = on_web(index, u, v);
        let gap = p - here.at;
        let uu = dot(here.du, here.du);
        let uv = dot(here.du, here.dv);
        let vv = dot(here.dv, here.dv);
        let gu = dot(gap, here.du);
        let gv = dot(gap, here.dv);
        let area = max(uu * vv - uv * uv, 1e-6 * uu * vv + 1e-20);
        let first = clamp(u + (gu * vv - gv * uv) / area, 0.0, 1.0);
        let next = clamp(v + (gv - uv * (first - u)) / max(vv, 1e-20), 0.0, 1.0);
        u = clamp(u + (gu - uv * (next - v)) / max(uu, 1e-20), 0.0, 1.0);
        v = next;
    }
    let here = on_web(index, u, v);
    let wave = mix(webs[index].pleat0, webs[index].pleat1, v) * sin(WEB_TURNS * u);
    let normal = cross(here.du, here.dv);
    let raised = normal * (wave / max(length(normal), 1e-20));
    return length(p - here.at - raised) / webs[index].steep - mix(webs[index].thick0, webs[index].thick1, v);
}

// Distance to a web, melted into the bones it hangs on.
fn web_distance(index: u32, p: vec3f) -> f32 {
    var thin = 0.0;
    if webs[index].hang > 0.0 {
        thin = min(web_from(index, p, 0.2), web_from(index, p, 0.8));
    } else {
        thin = web_from(index, p, 0.5);
    }
    let whole = vec2f(0.0, 1.0);
    let bones = webs[index].bones;
    var bone = min(segment_within(bones.x, p, whole), segment_within(bones.y, p, whole));
    if bones.z != bones.x {
        bone = min(bone, segment_within(bones.z, p, whole));
    }
    if bones.w != bones.y && bones.w != bones.z {
        bone = min(bone, segment_within(bones.w, p, whole));
    }
    let softness = webs[index].softness;
    let near = max(softness - abs(thin - bone), 0.0);
    return min(thin, bone) - near * near / (4.0 * softness);
}

fn in_plate(index: u32, p: vec3f) -> vec3f {
    let offset = p - plates[index].origin;
    return vec3f(
        dot(offset, plates[index].side),
        dot(offset, plates[index].along),
        dot(offset, plates[index].front),
    );
}

// A random number from 0 to 1 that always is the same for the same cube.
fn speck(cell: vec3i) -> f32 {
    let c = bitcast<vec3u>(cell) * vec3u(0x8da6b343u, 0xd8163841u, 0xcb1ab31fu);
    var n = c.x ^ c.y ^ c.z;
    n = (n ^ (n >> 15u)) * 0x2c1b3c6du;
    n = (n ^ (n >> 12u)) * 0x297a2d39u;
    return f32((n ^ (n >> 15u)) & 0xffffu) / 65535.0;
}

// Smooth random numbers from 0 to 1, one for each unit cube and mixed in between.
fn blotch(p: vec3f) -> f32 {
    let cell = vec3i(floor(p));
    let f = p - floor(p);
    let t = f * f * (3.0 - 2.0 * f);
    let low = mix(
        mix(speck(cell), speck(cell + vec3i(1, 0, 0)), t.x),
        mix(speck(cell + vec3i(0, 1, 0)), speck(cell + vec3i(1, 1, 0)), t.x), t.y);
    let high = mix(
        mix(speck(cell + vec3i(0, 0, 1)), speck(cell + vec3i(1, 0, 1)), t.x),
        mix(speck(cell + vec3i(0, 1, 1)), speck(cell + vec3i(1, 1, 1)), t.x), t.y);
    return mix(low, high, t.z);
}

// The color of a place on a plate or solid limb. Keep it the same as `light_at` in the
// kernel's plate.rs, which colors the export.
fn plate_light(index: u32, p: vec3f) -> vec3f {
    let q = in_plate(index, p);
    var plain = plates[index].color;
    if plates[index].fade > 0.0 {
        let first = corners[plates[index].first].xyz;
        let way = corners[plates[index].first + plates[index].count - 1u].xyz - first;
        let along = clamp(dot(q - first, way) / max(dot(way, way), 1e-12), 0.0, 1.0);
        let most = plates[index].fade * along * along * (3.0 - 2.0 * along);
        plain = mix(plain, plates[index].tip_color, most);
    }
    if plates[index].mottle > 0.0 {
        let near = q / max(plates[index].thickness, 1e-6);
        let spots = 0.65 * blotch(1.7 * near) + 0.35 * blotch(5.3 * near);
        plain *= 1.0 + plates[index].mottle * 1.6 * (spots - 0.5);
    }
    return plain;
}

// How a tube that goes `away` from its middle and is `radius` thick there is squashed.
fn off_rod(index: u32, away: vec3f, radius: f32) -> f32 {
    let deep = select(1.0, plates[index].hollow, away.z < 0.0);
    let narrow = plates[index].narrow;
    let squash = vec3f(narrow, 1.0, deep);
    let whole = away * squash;
    let far = length(whole);
    let near = (far - radius) * max(far, 1e-9) / max(length(whole * squash), 1e-9);
    return max(near, length(away) - radius * max(1.0 / narrow, 1.0));
}

// Which way the curve goes at a point of a tube, for a piece that is this `long`. It counts how
// long the pieces are, or a short one next to a long one swings out.
fn rod_slope(first: u32, i: u32, last: u32, long: f32) -> vec4f {
    let before = corners[first + max(i, 1u) - 1u];
    let here = corners[first + i];
    let after = corners[first + min(i + 1u, last)];
    let far = distance(before.xyz, here.xyz) + distance(here.xyz, after.xyz);
    return (after - before) * (long / max(far, 1e-9));
}

// Distance to the curve through the points of a tube, from a place that is close: `t` of
// the way along a piece of it.
fn off_curve(index: u32, q: vec3f, near: u32, t: f32) -> f32 {
    let first = plates[index].first;
    let last = plates[index].count - 1u;
    var piece = near;
    var along = t;
    var least = 1e6;
    // Only the last step counts. Each goes to where the tube is closest, counting how fast it gets thinner. If
    // that is not where every step ends up, the light shows a ring at each point.
    for (var step = 0u; step < 5u; step++) {
        let a = corners[first + piece];
        let b = corners[first + piece + 1u];
        let long = distance(a.xyz, b.xyz);
        let start = rod_slope(first, piece, last, long);
        let end = rod_slope(first, piece + 1u, last, long);
        let u = clamp(along, 0.0, 1.0);
        let s = 1.0 - u;
        let spot = a * (s * s * (1.0 + 2.0 * u)) + b * (u * u * (3.0 - 2.0 * u))
            + start * (u * s * s) - end * (u * u * s);
        let away = q - spot.xyz;
        let wave = 1.0 - abs(sin(3.14159265 * plates[index].rings * (f32(piece) + u)));
        let plain = off_rod(index, away, spot.w);
        // It fades out, or the skin around the root would show the grooves too.
        let near = 1.0 - clamp(plain / (0.3 * spot.w), 0.0, 1.0);
        least = plain + spot.w * plates[index].ridge * wave * wave * near;
        let way = (b - a) * (6.0 * u * s) + start * (s * (1.0 - 3.0 * u))
            + end * (u * (3.0 * u - 2.0));
        let squash = vec3f(plates[index].narrow, 1.0,
            select(1.0, plates[index].hollow, away.z < 0.0));
        let whole = away * squash;
        let pace = way.xyz * squash;
        let bend = (b - a) * (6.0 - 12.0 * u) + start * (6.0 * u - 4.0) + end * (6.0 * u - 2.0);
        // Outside of a tight bend a longer step would end up far past the place.
        let slow = max(-dot(whole, bend.xyz * squash), 0.0);
        let more = (dot(whole, pace) + length(whole) * way.w) / max(dot(pace, pace) + slow, 1e-12);
        // Inside of a bend many places are about as near, and longer steps jump back and forth.
        along = u + clamp(more, -0.5, 0.5);
        if along > 1.0 && piece + 1u < last {
            piece++;
            // Not further, because the next piece can have another length.
            along = 0.0;
        } else if along < 0.0 && piece > 0u {
            piece--;
            along = 1.0;
        } else if abs(clamp(along, 0.0, 1.0) - u) < 1e-3 {
            break;
        }
    }
    return least;
}

// Distance to a tube along the points, as thick at each as its last number says.
fn rod_distance(index: u32, q: vec3f) -> f32 {
    let first = plates[index].first;
    let count = plates[index].count;
    var least = 1e6;
    var piece = 0u;
    var along = 0.0;
    for (var i = 0u; i + 1u < count && spend(); i++) {
        let a = corners[first + i];
        let step = corners[first + i + 1u] - a;
        let offset = q - a.xyz;
        let t = clamp(dot(offset, step.xyz) / max(dot(step.xyz, step.xyz), 1e-12), 0.0, 1.0);
        let away = offset - step.xyz * t;
        let far = off_rod(index, away, a.w + step.w * t);
        if far < least {
            least = far;
            piece = i;
            along = t;
        }
    }
    if plates[index].is_rod == 1u {
        return least;
    }
    // The nearest place of a wide one is not always where its distance is least. Far away the
    // straight pieces tell that well enough.
    return min(off_curve(index, q, piece, along), least + 0.1 * plates[index].thickness);
}

// Distance to the hard surface of a plate, without the skin. `q` is in its frame.
fn plate_distance(index: u32, q: vec3f) -> f32 {
    if plates[index].is_rod != 0u {
        return rod_distance(index, q);
    }
    var nearest = vec3f(1e6, 0.0, 0.0);
    var within = false;
    let first = plates[index].first;
    let count = plates[index].count;
    for (var i = 0u; i < count && spend(); i++) {
        let a = corners[first + i].xyz;
        let along = corners[first + u32(corners[first + i].w)].xyz - a;
        var offset = q - a;
        offset.z = 0.0;
        if (offset.y < 0.0) != (offset.y < along.y) && offset.x < along.x * offset.y / along.y {
            within = !within;
        }
        offset -= along * clamp(dot(offset, along) / max(dot(along, along), 1e-12), 0.0, 1.0);
        if dot(offset, offset) < dot(nearest, nearest) {
            nearest = offset;
        }
    }
    if within {
        nearest = vec3f(0.0);
    }
    let c = q.xy - nearest.xy;
    let dome = plates[index].dome;
    nearest.z = q.z - 0.5 * (dome.x * c.x * c.x + dome.z * c.y * c.y) - dome.y * c.x * c.y;
    return length(nearest) - plates[index].thickness;
}

// Uneven waves from -1 to 1.
fn tatter(q: vec3f) -> f32 {
    return 0.6 * sin(0.5 * q.x + 1.7 * sin(0.34 * q.y + 1.1) + 0.2 * q.z)
        + 0.4 * sin(1.05 * q.y + 1.9 * sin(0.55 * q.x + 0.25 * q.z));
}

const NO_PLATE = 0xffffffffu;

struct Layers {
    skin: f32,
    // The nearest plate.
    hard: f32,
    // The most that either changes per unit travelled.
    slope: f32,
    // How torn the skin is here, for color.
    raw: f32,
    torn: f32,
    // How far on the clay on plates is as here.
    clear: f32,
    // Which plate is nearest.
    plate: u32,
}

// Drapes skin over the plates, or tears it open around them.
fn plated(p: vec3f, flesh: f32, slope: f32, cell: u32) -> Layers {
    var layers = Layers(flesh, 1e6, slope, 0.0, 0.0, 1e6, NO_PLATE);
    if sizes.corners < 2u {
        return layers;
    }
    let count = sizes.plates;
    let masks = cell + CELL_MASKS + sizes.map;
    var word = 0u;
    var bits = 0xffffffffu;
    if cell != 0u {
        bits = map[masks];
    }
    loop {
        // The next plate that is marked.
        while bits == 0u && (word + 1u) * 32u < count && spend() {
            word++;
            bits = 0xffffffffu;
            if cell != 0u {
                bits = map[masks + word];
            }
        }
        let i = word * 32u + countTrailingZeros(bits);
        if bits == 0u || i >= count || !spend() {
            break;
        }
        bits &= bits - 1u;
        let softness = plates[i].softness;
        let stray = plates[i].stray;
        let peel = plates[i].peel;
        // Further away than this it neither lifts the skin nor shows through.
        var margin = softness + stray - peel;
        let shell = clay_on_plate(i);
        if shell != 0u {
            margin = max(margin, clay_number(shell + CLAY_REACH));
        }
        let collar = plates[i].collar;
        if distance(p, plates[i].center) - plates[i].radius >= max(layers.skin + margin, collar) {
            continue;
        }
        let thickness = plates[i].thickness;
        let q = in_plate(i, p);
        let hard = plate_distance(i, q);
        var surface = Coated(hard, plates[i].slope, 1e6);
        if shell != 0u {
            clay_at = shell;
            surface = clay_coat_plate(i, q, hard);
            clay_at = 0u;
        }
        if surface.distance < layers.hard {
            layers.hard = surface.distance;
            layers.torn = plates[i].torn;
            layers.plate = i;
        }
        layers.slope = max(layers.slope, surface.slope);
        layers.clear = min(layers.clear, surface.clear);
        layers.raw = max(layers.raw, plates[i].torn * (1.0 - smoothstep(0.3, 2.6, hard / thickness)));
        var held = hard + peel;
        if stray > 0.0 {
            held += stray * tatter(q / thickness);
        }
        let near = max(softness - abs(layers.skin - held), 0.0);
        layers.skin = min(layers.skin, held) - near * near / (4.0 * softness);
        // The flesh swells up in a ring around it, and rolls down to it.
        if hard < collar {
            let out = max(hard / collar, 0.0);
            let left = 1.0 - out * out;
            layers.skin -= plates[i].bulge * left * left * (0.888 + 1.065 * out);
        }
    }
    return layers;
}

// Where things are in the head of the clay.
const CLAY_STATE = 0u;
const CLAY_BONES = 1u;
const CLAY_INDEX = 2u;
const CLAY_CELLS = 3u;
const CLAY_PAGES = 4u;
const CLAY_SLOPES = 5u;
const CLAY_REACH = 6u;
const CLAY_VOXEL = 7u;
const CLAY_LOW = 8u;
const CLAY_STRETCH = 11u;
const CLAY_SIZE = 12u;
const CLAY_OTHERS = 15u;
const CLAY_TABLES = 16u;
// In the head of the clay on the skin only: where the mask that shows starts, or 0, and its
// color.
const CLAY_MASK = 17u;
const CLAY_PAINT = 18u;
// Where the lists of the solid clay near each bone start, or 0 if nothing is solid.
const CLAY_STIFF = 21u;
// A number that is wrong should not keep the card busy.
const MOST_PATCHES = 512u;
// Where the bones for looks are, or 0 if the clay on the skin has them.
const CLAY_LOOKS = 22u;
const CLAY_HEAD = 23u;
const PATCH_WORDS = 20u;
// The words of one bone, of one cell and of one page.
const BONE_WORDS = 35u;
const CELL_WORDS = 67u;
const PAGE_WORDS = 365u;
// The same as in clay.rs of the kernel.
const CLAY_TRIES = 4;
const CLAY_PULL = 2.0;
// How badly posed skin has to miss its place on the mold to lose some of its clay, and all.
const CLAY_LOST = vec2f(0.35, 0.7);
const CLAY_OFF_BONE = vec2f(1.0, 3.0);

// Where the clay at hand starts: 0 for that on the skin, or that of a plate.
var<private> clay_at: u32 = 0u;

// While a normal is measured, the grid is looked at more broadly around this place on the
// mold than the flesh is, or its facets would show. The numbers say how much more.
var<private> clay_middle: vec3f;
var<private> clay_spread: vec3f = vec3f(1.0);
// What the broader look leaves out of how high the clay is there. Without this, thick clay would
// come out lower than it is, and what is buried in it would seem to be the surface.
var<private> clay_missed: f32 = 0.0;
// The same place now, and how far around it is measured. 0 is when nothing is.
var<private> clay_spot: vec3f;
var<private> clay_step: f32 = 0.0;

fn clay_number(i: u32) -> f32 {
    return bitcast<f32>(clay_data[i]);
}

fn clay_vector(i: u32) -> vec4f {
    return vec4f(clay_number(i), clay_number(i + 1u), clay_number(i + 2u), clay_number(i + 3u));
}

// A bone as far as clay is concerned: a frame, a length, and a radius at each end.
struct ClayBone {
    start: vec4f,
    side: vec4f,
    axis: vec4f,
    front: vec4f,
    // How far its flesh is wrung about it at each end.
    wring: vec2f,
}

// `word` is where it starts. The bone as it is now comes first, and then as it was.
fn clay_bone(word: u32) -> ClayBone {
    return ClayBone(
        clay_vector(word),
        clay_vector(word + 4u),
        clay_vector(word + 8u),
        clay_vector(word + 12u),
        vec2f(0.0),
    );
}

// The same for how it is now. Only that can be wrung.
fn clay_bone_now(word: u32) -> ClayBone {
    var bone = clay_bone(word);
    bone.wring = vec2f(clay_number(word + 32u), clay_number(word + 33u));
    return bone;
}

fn clay_radius(bone: ClayBone, t: f32) -> f32 {
    return mix(bone.start.w, bone.side.w, t);
}

// How far along the bone the closest place is, and the distance to it in radii.
fn clay_away(bone: ClayBone, p: vec3f) -> vec2f {
    let offset = p - bone.start.xyz;
    let t = clamp(dot(offset, bone.axis.xyz) / max(bone.axis.w, 1e-9), 0.0, 1.0);
    return vec2f(t, length(offset - bone.axis.xyz * (t * bone.axis.w)));
}

// Takes a point along from one shape of a bone to another.
fn clay_carry(before: ClayBone, after: ClayBone, p: vec3f) -> vec3f {
    let offset = p - before.start.xyz;
    let y = dot(offset, before.axis.xyz);
    let t = clamp(y / max(before.axis.w, 1e-9), 0.0, 1.0);
    let scale = clay_radius(after, t) / max(clay_radius(before, t), 1e-6);
    var around = vec3f(dot(offset, before.side.xyz), 0.0, dot(offset, before.front.xyz));
    let wrung = mix(after.wring.x, after.wring.y, t) - mix(before.wring.x, before.wring.y, t);
    if wrung != 0.0 {
        around = spun(around, wrung);
    }
    return after.start.xyz
        + after.side.xyz * (around.x * scale)
        + after.front.xyz * (around.z * scale)
        + after.axis.xyz * (t * after.axis.w + (y - t * before.axis.w) * scale);
}

fn clay_node(page: u32, at: vec3u) -> f32 {
    let i = at.x + 9u * (at.y + 9u * at.z);
    let pair = unpack2x16float(clay_data[clay_data[clay_at + CLAY_PAGES] + page * PAGE_WORDS + i / 2u]);
    return select(pair.x, pair.y, (i & 1u) != 0u);
}

// What a page holds at a place in it, in voxels, and how it changes per voxel. Pages
// count from 1.
fn clay_page(page: u32, at: vec3f) -> vec4f {
    let corner = clamp(floor(at), vec3f(0.0), vec3f(7.0));
    let t = at - corner;
    let c = vec3u(corner);
    let e = vec2u(0u, 1u);
    let i = page - 1u;
    let near = vec4f(
        clay_node(i, c),
        clay_node(i, c + e.xyx),
        clay_node(i, c + e.xxy),
        clay_node(i, c + e.xyy),
    );
    let far = vec4f(
        clay_node(i, c + e.yxx),
        clay_node(i, c + e.yyx),
        clay_node(i, c + e.yxy),
        clay_node(i, c + e.yyy),
    );
    let x = mix(near, far, t.x);
    let y = mix(x.xz, x.yw, t.y);
    let dx = mix(far.xz - near.xz, far.yw - near.yw, t.y);
    let dy = x.yw - x.xz;
    return vec4f(mix(y.x, y.y, t.z), mix(dx.x, dx.y, t.z), mix(dy.x, dy.y, t.z), y.y - y.x);
}

// The number of the coarse brick at a place on the mold, given in bricks, counted from 1.
// 0 is off the grid.
fn clay_slot(at: vec3f) -> u32 {
    let size = vec3u(clay_data[clay_at + CLAY_SIZE], clay_data[clay_at + CLAY_SIZE + 1u], clay_data[clay_at + CLAY_SIZE + 2u]);
    let brick = floor(at);
    if any(brick < vec3f(0.0)) || any(brick >= vec3f(size)) {
        return 0u;
    }
    let b = vec3u(brick);
    return 1u + b.x + size.x * (b.y + size.y * b.z);
}

// The cell of a coarse brick, or 0 for none.
fn clay_cell(at: vec3f) -> u32 {
    let slot = clay_slot(at);
    if slot == 0u {
        return 0u;
    }
    let cell = clay_data[clay_data[clay_at + CLAY_INDEX] + slot - 1u];
    if cell == 0u {
        return 0u;
    }
    return clay_data[clay_at + CLAY_CELLS] + (cell - 1u) * CELL_WORDS;
}

fn clay_bricks(q: vec3f) -> vec3f {
    return (q - clay_vector(clay_at + CLAY_LOW).xyz) / (8.0 * clay_number(clay_at + CLAY_VOXEL));
}

fn clay_coarse(q: vec3f) -> f32 {
    let at = clay_bricks(q);
    let cell = clay_cell(at);
    if cell == 0u || clay_data[cell + 1u] == 0u {
        return 0.0;
    }
    return clay_page(clay_data[cell + 1u], fract(at) * 8.0).x;
}

fn clay_fine(q: vec3f) -> f32 {
    // In fine bricks.
    let at = clay_bricks(q) * 4.0;
    let brick = floor(at);
    let cell = clay_cell((brick + 0.5) / 4.0);
    if cell == 0u {
        return 0.0;
    }
    let b = vec3u(brick) % 4u;
    let page = clay_data[cell + 2u + b.x + 4u * (b.y + 4u * b.z)];
    if page == 0u {
        return 0.0;
    }
    return clay_page(page, (at - brick) * 8.0).x;
}

// The finest grid is only in a few places. A cell names a table that says for each fine brick
// which table has the pages in there. Tables count from 1 too.
fn clay_finest(q: vec3f) -> f32 {
    let at = clay_bricks(q) * 16.0;
    let brick = floor(at);
    let cell = clay_cell((brick + 0.5) / 16.0);
    if cell == 0u || clay_data[cell + 66u] == 0u {
        return 0.0;
    }
    let tables = clay_data[clay_at + CLAY_TABLES] - 64u;
    let b = vec3u(brick) % 16u;
    let above = b / 4u;
    let second = clay_data[tables + 64u * clay_data[cell + 66u] + above.x + 4u * (above.y + 4u * above.z)];
    if second == 0u {
        return 0.0;
    }
    let child = b % 4u;
    let page = clay_data[tables + 64u * second + child.x + 4u * (child.y + 4u * child.z)];
    if page == 0u {
        return 0.0;
    }
    return clay_page(page, (at - brick) * 8.0).x;
}

fn stiff_node(word: u32, at: vec3u) -> f32 {
    let i = at.x + clay_data[word + 16u] * (at.y + clay_data[word + 17u] * at.z);
    let four = clay_data[clay_data[word + 19u] + i / 4u];
    return f32((four >> (8u * (i % 4u))) & 255u) / 255.0;
}

// How solid the clay of a patch is at a place on the mold. The same as in stiff.rs.
fn stiff_share(word: u32, q: vec3f) -> f32 {
    let size = vec3u(clay_data[word + 16u], clay_data[word + 17u], clay_data[word + 18u]);
    let at = (q - clay_vector(word + 12u).xyz) / clay_number(word + 7u);
    if any(at < vec3f(0.0)) || any(at >= vec3f(size - 1u)) {
        return 0.0;
    }
    let low = vec3u(at);
    let t = fract(at);
    return mix(stiff_sheet(word, low, t.xy), stiff_sheet(word, low + vec3u(0u, 0u, 1u), t.xy), t.z);
}

fn stiff_sheet(word: u32, low: vec3u, t: vec2f) -> f32 {
    let a = mix(stiff_node(word, low), stiff_node(word, low + vec3u(1u, 0u, 0u)), t.x);
    let b = mix(stiff_node(word, low + vec3u(0u, 1u, 0u)), stiff_node(word, low + vec3u(1u, 1u, 0u)), t.x);
    return mix(a, b, t.y);
}

// Solid clay only goes along as a whole. `q` is where `p` was on the mold if its clay is soft,
// on the skin of this bone.
fn clay_held(p: vec3f, q: vec3f, bone: u32) -> vec3f {
    // Those of the clay on the body, also for a mask, which may have other bones.
    let lists = clay_data[CLAY_STIFF];
    let bones = clay_data[CLAY_BONES];
    if lists == 0u || bone >= bones {
        return q;
    }
    let first = clay_data[lists + 2u * bone];
    let count = min(clay_data[lists + 2u * bone + 1u], MOST_PATCHES);
    let patches = lists + 2u * bones;
    var off = vec3f(0.0);
    var total = 0.0;
    for (var i = 0u; i < count && spend(); i++) {
        let word = patches + PATCH_WORDS * clay_data[first + i];
        let now = clay_vector(word);
        let off_center = p - now.xyz;
        if dot(off_center, off_center) >= now.w * now.w {
            continue;
        }
        // Turned back.
        let turn = clay_vector(word + 8u);
        let twice = 2.0 * cross(-turn.xyz, off_center);
        let there = clay_vector(word + 4u).xyz + off_center + turn.w * twice + cross(-turn.xyz, twice);
        let share = stiff_share(word, there);
        off += (there - q) * share;
        total += share;
    }
    return q + off / max(total, 1.0);
}

// Where a point near the skin was on the mold, and how much of the clay there belongs to it,
// or 0 if the mold does not have that part of the body. `skips` also gives 0 where no clay is
// near, which is quicker.
fn clay_to_mold(posed: vec3f, skin: f32, skips: bool) -> vec4f {
    if (clay_data[clay_at + CLAY_STATE] & 3u) == 1u {
        return vec4f(posed, 1.0);
    }
    if is_one_skin() && (clay_data[CLAY_STIFF] == 0u || skin_place.w == 0.0) {
        // The flesh has just been measured there.
        return skin_place;
    }
    let p = jaws_relaxed(posed);
    var owner = 0u;
    var nearest = 1e6;
    let bones = clay_data[clay_at + CLAY_BONES];
    for (var i = 0u; i < bones && spend(); i++) {
        let word = clay_at + CLAY_HEAD + i * BONE_WORDS;
        let bone = clay_bone(word);
        let from_axis = clay_away(bone, p);
        let away = from_axis.y - clay_radius(bone, from_axis.x);
        // It says how many bones pull on its skin.
        if away < nearest && clay_data[word + 15u] > 0u {
            nearest = away;
            owner = word;
        }
    }
    // The highest bit says that there is no clay near it.
    if owner == 0u || (skips && (clay_data[owner + 31u] >> 31u) != 0u) {
        return select(vec4f(0.0), skin_place, is_one_skin());
    }
    var q = clay_carry(clay_bone_now(owner), clay_bone(owner + 16u), p);
    var tries = CLAY_TRIES;
    if is_one_skin() {
        q = skin_place.xyz;
        tries = 0;
    }
    let first = clay_at + (clay_data[owner + 31u] & 0x7fffffffu);
    let count = clay_data[owner + 15u];
    let voxel = clay_number(clay_at + CLAY_VOXEL);
    var unsettled = 0.0;
    for (var step = 0; step < tries; step++) {
        var back = vec4f(0.0);
        for (var i = 0u; i < count && spend(); i++) {
            let word = clay_at + CLAY_HEAD + clay_data[first + i] * BONE_WORDS;
            let now = clay_bone_now(word);
            let mold = clay_bone(word + 16u);
            let from_axis = clay_away(mold, q);
            let away = from_axis.y / max(clay_radius(mold, from_axis.x), 1e-6);
            let hold = clay_number(word + 34u);
            let weight = hold * (exp(-CLAY_PULL * away * away) + 1e-12);
            let off = p - clay_carry(mold, now, q);
            var seen = vec3f(dot(off, now.side.xyz), dot(off, now.axis.xyz), dot(off, now.front.xyz));
            let wrung = mix(now.wring.x, now.wring.y, from_axis.x);
            if wrung != 0.0 {
                seen = spun(seen, -wrung);
            }
            let turned = mold.side.xyz * seen.x + mold.axis.xyz * seen.y + mold.front.xyz * seen.z;
            back += vec4f(turned, 1.0) * weight;
        }
        let back_step = back.xyz / back.w;
        q += back_step;
        unsettled = length(back_step) / voxel;
        // Where all the bones moved as one, the first guess was right.
        if unsettled < 0.01 {
            break;
        }
    }
    q = clay_held(p, q, (owner - clay_at - CLAY_HEAD) / BONE_WORDS);
    var at = clay_bricks(q);
    var cell = clay_cell(at);
    let known = q;
    var is_lost = false;
    if cell == 0u {
        // Deep in the crook of a bent joint, skin comes from further out than any clay is known.
        // Skin that is not on this bone now is on a limb that the clay has not heard of yet.
        let now = clay_bone(owner);
        is_lost = nearest - skin < clay_radius(now, clay_away(now, p).x);
    }
    if is_lost {
        let mold = clay_bone(owner + 16u);
        let from_axis = clay_away(mold, q);
        let middle = mold.start.xyz + mold.axis.xyz * (from_axis.x * mold.axis.w);
        q = middle + (q - middle) * ((clay_radius(mold, from_axis.x) + skin) / max(from_axis.y, 1e-6));
        at = clay_bricks(q);
        cell = clay_cell(at);
    }
    // The flesh may be fuller here than it was there.
    var share = 1.0;
    var first_slope = vec3f(0.0);
    var first_step = 0.0;
    for (var step = 0; step < 2 && cell != 0u; step++) {
        let base = clay_page(clay_data[cell], fract(at) * 8.0);
        if step == 0 {
            if is_lost && abs(base.x - skin) >= 8.0 * voxel {
                // Elsewhere the bone is no guide to where the skin is.
                q = known;
                break;
            }
        }
        let slope = base.yzw / voxel;
        let off = slope * ((base.x - skin) / max(dot(slope, slope), 0.25));
        q -= off;
        if step == 0 {
            first_slope = slope;
            first_step = length(off);
            at = clay_bricks(q);
            cell = clay_cell(at);
        } else {
            // Skin that something else covers on the mold has no place there, see `Coat::place`.
            let flat = max(1.0 - length(first_slope), 0.0) * min(first_step / voxel, 1.0);
            let left = abs(base.x - skin) / (first_step + voxel);
            let miss = distance(slope, first_slope) + unsettled + 2.0 * (flat + left);
            let lost = smoothstep(CLAY_LOST.x, CLAY_LOST.y, miss);
            if lost > 0.0 {
                // In the crook of a joint the skin has a place, right on its own bone.
                let mold = clay_bone(owner + 16u);
                let on = clay_away(mold, q + off);
                let far = abs(on.y - clay_radius(mold, on.x) - skin) / voxel;
                share = 1.0 - lost * smoothstep(CLAY_OFF_BONE.x, CLAY_OFF_BONE.y, far);
            }
        }
    }
    // Zero would say that there is no clay near.
    return vec4f(q, max(share, 1e-6));
}

// Which way is out of the closest bone of the mold at hand, and how far out of it a point of the
// mold is. All 0 if the body is at rest.
fn clay_out(q: vec3f) -> vec4f {
    var out = vec4f(0.0);
    if (clay_data[clay_at + CLAY_STATE] & 3u) == 1u {
        return out;
    }
    var nearest = 1e6;
    for (var i = 0u; i < clay_data[clay_at + CLAY_BONES] && spend(); i++) {
        let word = clay_at + CLAY_HEAD + i * BONE_WORDS;
        let bone = clay_bone(word + 16u);
        let from_axis = clay_away(bone, q);
        let away = from_axis.y - clay_radius(bone, from_axis.x);
        if away < nearest && clay_data[word + 15u] > 0u {
            nearest = away;
            let middle = bone.start.xyz + bone.axis.xyz * (from_axis.x * bone.axis.w);
            out = vec4f((q - middle) / max(from_axis.y, 1e-6), away);
        }
    }
    return out;
}

// How much the clay stands out at a point that is `skin` away from the skin, how steep it
// is at most around there, and for how many bricks that holds.
fn clay_height(p: vec3f, skin: f32) -> vec3f {
    let place = clay_to_mold(p, skin, true);
    if place.w == 0.0 {
        return vec3f(0.0, 0.0, 1.0);
    }
    let slot = clay_slot(clay_bricks(place.xyz));
    if slot == 0u {
        return vec3f(0.0, 0.0, 1.0);
    }
    let outlook = clay_number(clay_data[clay_at + CLAY_SLOPES] + slot - 1u);
    if outlook < 0.0 {
        return vec3f(0.0, 0.0, -outlook);
    }
    let slope = outlook * clay_number(clay_at + CLAY_STRETCH);
    let offset = place.xyz - clay_middle;
    if all(clay_spread == vec3f(1.0)) {
        let fine = clay_fine(place.xyz) + clay_finest(place.xyz);
        return vec3f((clay_coarse(place.xyz) + fine) * place.w, slope, 1.0);
    }
    let height = clay_coarse(clay_middle + offset * clay_spread.x) / clay_spread.x
        + clay_fine(clay_middle + offset * clay_spread.y) / clay_spread.y
        + clay_finest(clay_middle + offset * clay_spread.z) / clay_spread.z;
    return vec3f((height + clay_missed) * place.w, slope, 1.0);
}

// Gets ready to measure a normal at `p` from points this far from it. Until
// `clay_measured`, distances are only good for comparing them with each other. `skin` is what
// `flesh_near` says at `p`.
fn clay_measure(p: vec3f, reach: f32, skin: f32) {
    if sizes.clay == 0u {
        return;
    }
    clay_spot = p;
    clay_step = reach;
    if (sizes.clay & 3u) != 0u {
        let source = skin_source(p).at;
        clay_look_around(clay_to_mold(source, skin + clay_height(source, skin).x, true).xyz, reach);
    }
}

// Looks at the clay at hand more broadly around this place on its mold.
fn clay_look_around(middle: vec3f, reach: f32) {
    clay_middle = middle;
    clay_spread = clay_spread_for(reach);
    clay_missed = 0.0;
    if any(clay_spread != vec3f(1.0)) {
        let heights = vec3f(clay_coarse(middle), clay_fine(middle), clay_finest(middle));
        clay_missed = dot(heights, 1.0 - 1.0 / clay_spread);
    }
}

// How much more broadly to look at the clay at hand.
fn clay_spread_for(reach: f32) -> vec3f {
    let voxel = clay_number(clay_at + CLAY_VOXEL);
    return max(vec3f(0.6, 0.15, 0.0375) * voxel / reach, vec3f(1.0));
}

struct Coated {
    distance: f32,
    slope: f32,
    // How far on all of this holds.
    clear: f32,
}

// Puts the clay at hand on a surface that is `bare` away and changes by `slope` per unit
// travelled. `most` is how far from it clay can still matter.
fn clay_coat(p: vec3f, bare: f32, slope: f32, most: f32) -> Coated {
    let gap = bare - most;
    // What is known about the clay at a place holds for at least a brick around it.
    let brick = 8.0 * clay_number(clay_at + CLAY_VOXEL) / clay_number(clay_at + CLAY_STRETCH);
    // It cannot matter before the surface is closer.
    let clear = gap / slope + 1e-4;
    if clear >= brick {
        return Coated(bare, slope, clear);
    }
    // Or a ray that skims past just out of reach would creep. The points that a normal is
    // measured from must all have the clay, though, or it would come out bent where only
    // some are in reach.
    let clay = clay_height(p, bare);
    return Coated(bare - select(0.0, clay.x, gap < 0.0 || clay_step > 0.0), slope + clay.y, clay.z * brick);
}

// Where the clay on a plate starts, or 0 for none.
fn clay_on_plate(index: u32) -> u32 {
    let list = sizes.clay >> 2u;
    if list == 0u {
        return 0u;
    }
    return clay_data[list + index];
}

// The same for a plate. `q` is in its frame.
fn clay_coat_plate(index: u32, q: vec3f, bare: f32) -> Coated {
    let middle = clay_middle;
    let spread = clay_spread;
    let missed = clay_missed;
    if clay_step > 0.0 {
        clay_look_around(in_plate(index, clay_spot), clay_step);
    }
    let coated = clay_coat(q, bare, plates[index].slope, clay_number(clay_at + CLAY_REACH));
    clay_middle = middle;
    clay_spread = spread;
    clay_missed = missed;
    return coated;
}

// How much of the mask that shows there is at a point of the surface, from 0 to 1: on a plate,
// or on the skin for NO_PLATE. The same as `PosedMask::at` in the kernel.
fn painted(p: vec3f, plate: u32) -> f32 {
    let mask = clay_data[CLAY_MASK];
    if mask == 0u {
        return 0.0;
    }
    clay_at = mask;
    var q = p;
    if plate != NO_PLATE {
        let list = clay_data[mask + CLAY_STATE] >> 2u;
        clay_at = select(0u, clay_data[list + plate], list != 0u);
        q = in_plate(plate, p);
    } else if (clay_data[mask + CLAY_STATE] & 3u) == 0u {
        clay_at = 0u;
    } else {
        let place = clay_to_mold(skin_source(p).at, 0.0, true);
        q = place.xyz;
        clay_at = select(0u, clay_at, place.w > 0.0);
    }
    if clay_at == 0u {
        return 0.0;
    }
    let paint_at = clay_at;
    let is_skin = plate == NO_PLATE && (sizes.clay & 3u) != 0u;
    for (var step = 0; step < 4; step++) {
        clay_at = paint_at;
        var at = clay_bricks(q);
        var cell = clay_cell(at);
        if cell == 0u && is_skin {
            // Thick fat holds the skin out further than the mask reaches, but not the clay.
            clay_at = 0u;
            at = clay_bricks(q);
            cell = clay_cell(at);
        }
        if cell == 0u {
            break;
        }
        let base = clay_page(clay_data[cell], fract(at) * 8.0);
        let slope = base.yzw / clay_number(clay_at + CLAY_VOXEL);
        q -= slope * (base.x / max(dot(slope, slope), 0.25));
    }
    clay_at = paint_at;
    let paint = clamp(clay_coarse(q) + clay_fine(q), 0.0, 1.0);
    clay_at = 0u;
    return paint;
}

fn clay_measured() {
    clay_step = 0.0;
    clay_spread = vec3f(1.0);
    clay_missed = 0.0;
}

// How many heads and eyes there are, where the eyes and the shaped bones start,
// how many segments there are for the body as it is now, and where the skin starts that
// bends as one piece, or 0. Then HEAD_SIZE numbers for each head, and then their maps and
// the rest, as `head_buffer` in renderer.rs lays them out.
@group(0) @binding(9) var<storage, read> head_data: array<f32>;
// The numbers for each eye, and what the lids look like. See `eye.rs` in the kernel.
const EYE_SIZE = 167u;
const EYE_SPOKES = 48u;
const EYE_RIMS = 33u;
const EYE_FLAPS = 81u;
const EYE_LIDS = 1.13;
const EYE_LIFTS = 115u;
const EYE_HOLLOW = 1.0;
const EYE_INNER = 0.06;
const EYE_RISE = 0.9;
const EYE_ALIKE = 0.3;
const EYE_SOCKET = 0.55;
const EYE_RIM = 0.09;
const EYE_LINE = 0.02;
const EYE_GROOVE = 0.035;
const EYE_NEAR = 0.05;
const EYE_FOLDED = 0.02;
const EYE_CORNEA = 0.62;
const EYE_REACH = 1.6;
const EYE_DARK = 0.7;
const HEAD_START = 9u;
const HEAD_SIZE = 76u;
// The same as in head.rs.
const HEAD_BLUNT = 2.4;
// Closer to its line than this, relative to the skin, distances are smooth. See `Head::height`.
const HEAD_MIDDLE = 0.5;
const HEAD_CORE = vec2f(0.2, 0.8);
const HEAD_OWNED = vec2f(0.08, 0.25);

fn head_vector(at: u32) -> vec3f {
    return vec3f(head_data[at], head_data[at + 1u], head_data[at + 2u]);
}

fn curve_weights(t: f32) -> vec4f {
    let s = 1.0 - t;
    return vec4f(
        s * s * s,
        3.0 * t * t * t - 6.0 * t * t + 4.0,
        3.0 * s * s * s - 6.0 * s * s + 4.0,
        t * t * t,
    ) / 6.0;
}

// How far the skin of a head is from the line through it.
fn head_radius(map: u32, along: f32, around: f32) -> f32 {
    let rows = u32(head_data[map]);
    let spokes = u32(head_data[map + 1u]);
    let row = clamp(along, 0.0, 1.0) * f32(rows - 1u);
    let spoke = clamp(around, 0.0, 1.0) * f32(spokes - 1u);
    let first_row = min(u32(row), rows - 2u);
    let first_spoke = min(u32(spoke), spokes - 2u);
    let across = curve_weights(row - f32(first_row));
    let down = curve_weights(spoke - f32(first_spoke));
    // What goes over the top or under the bottom comes back on the other side.
    let before = select(first_spoke - 1u, 1u, first_spoke == 0u);
    let after = select(first_spoke + 2u, spokes - 2u, first_spoke + 2u == spokes);
    var radius = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let start = map + 2u + clamp(first_row + i, 1u, rows) * spokes - spokes;
        let four = vec4f(
            head_data[start + before],
            head_data[start + first_spoke],
            head_data[start + first_spoke + 1u],
            head_data[start + after],
        );
        radius += across[i] * dot(down, four);
    }
    return radius;
}

// Distance to the skin of a head of length 1, from a place in its own frame.
fn head_height(map: u32, ends: vec2f, q: vec3f) -> f32 {
    var away = length(q.xy);
    // Straight ahead of the nose there is no angle.
    let around = atan2(abs(q.x), select(q.y, 1.0, away == 0.0)) / 3.14159265;
    var radius = head_radius(map, q.z, around);
    if away < HEAD_MIDDLE * radius {
        let within = 1.0 - away / (HEAD_MIDDLE * radius);
        let round = 0.5 * (head_radius(map, q.z, 0.25) + head_radius(map, q.z, 0.75));
        radius += (round - radius) * within * within * (3.0 - 2.0 * within);
        away = 0.5 * (away * away / (HEAD_MIDDLE * radius) + HEAD_MIDDLE * radius);
    }
    let end = select(ends.y, ends.x, q.z < 0.5);
    let past = (end - min(q.z, 1.0 - q.z)) / end;
    if past <= 0.0 {
        return away - radius;
    }
    let share = away / radius;
    let deep = pow(pow(share, HEAD_BLUNT) + pow(past, HEAD_BLUNT), 1.0 / HEAD_BLUNT) - 1.0;
    let sideways = share * share;
    let ahead = past * past;
    return deep * (sideways * radius + ahead * end) / (sideways + ahead);
}

// See `PosedEye` in the kernel.
struct Eye {
    center: vec3f,
    size: f32,
    gaze: mat3x3f,
    pupil: f32,
    iris: vec3f,
    white: vec3f,
}

fn eye_at(i: u32) -> Eye {
    let at = u32(head_data[2]) + i * EYE_SIZE;
    return Eye(
        head_vector(at),
        head_data[at + 3u],
        mat3x3f(head_vector(at + 16u), head_vector(at + 19u), head_vector(at + 22u)),
        head_data[at + 26u],
        head_vector(at + 27u),
        head_vector(at + 30u),
    );
}

// How much further out than the edge of an open eye a place is, relative to that, and which
// way that grows.
fn eye_rim(at: u32, q: vec2f) -> vec3f {
    let away = length(q);
    let still = away == 0.0;
    let turn = atan2(q.y, select(q.x, 1.0, still)) / 6.2831853;
    let step = (turn + 1.0) * f32(EYE_SPOKES);
    let first = u32(step);
    let t = step - f32(first);
    let a = head_data[at + EYE_RIMS + (first + EYE_SPOKES - 1u) % EYE_SPOKES];
    let b = head_data[at + EYE_RIMS + first % EYE_SPOKES];
    let c = head_data[at + EYE_RIMS + (first + 1u) % EYE_SPOKES];
    let d = head_data[at + EYE_RIMS + (first + 2u) % EYE_SPOKES];
    let one = 0.5 * (c - a);
    let two = a - 2.5 * b + 2.0 * c - 0.5 * d;
    let three = 0.5 * (d - a) + 1.5 * (b - c);
    let radius = b + t * (one + t * (two + t * three));
    let slope = (one + t * (2.0 * two + t * 3.0 * three)) * f32(EYE_SPOKES) / 6.2831853;
    let out = select(q / max(away, 1e-9), vec2f(1.0, 0.0), still);
    return vec3f(away / radius - 1.0, (out - vec2f(-out.y, out.x) * (slope / radius)) / radius);
}

fn eye_evened(beyond: f32, grows: f32, least: f32) -> f32 {
    let near = clamp(beyond, -EYE_NEAR, EYE_NEAR);
    return near / grows + (beyond - near) * least;
}

// Where a place is across the opening, and by how much distances there are too long. The
// same as `flat` in eye.rs.
fn eye_flat(at: u32, q: vec3f, away: f32) -> vec3f {
    if head_data[at + 165u] == 0.0 {
        return vec3f(q.xy, 1.0);
    }
    let wider = EYE_LIDS / clamp(away, EYE_HOLLOW, EYE_LIDS);
    return vec3f(q.xy * wider, 1.0 / wider);
}

// Distance to the edge of the opening between the lids, across it.
fn eye_gap(at: u32, q: vec2f) -> f32 {
    let open = eye_rim(at, q);
    let least = head_data[at + 113u];
    var gap = eye_evened(open.x, length(open.yz), least);
    let lids = u32(head_data[at + 15u]);
    for (var i = 0u; i < lids && spend(); i++) {
        let lid = at + EYE_FLAPS + i * 4u;
        let way = vec2f(head_data[lid], head_data[lid + 1u]);
        let beyond = dot(q, way) - head_data[lid + 3u];
        let past = max(-beyond, 0.0);
        let folds = 1.0 / max(head_data[lid + 2u], EYE_FOLDED);
        let more = folds - 1.0;
        let own = eye_rim(at, q + way * (past + max(beyond, 0.0) * more));
        let steep = length(own.yz + way * (dot(own.yz, way) * more));
        gap = max(gap, eye_evened(own.x, steep, least / folds) - past);
    }
    return gap;
}

// How much further than usual the skin stands out at a place, seen from the front.
fn eye_lifted(at: u32, q: vec2f, gap: f32) -> f32 {
    if head_data[at + 163u] == 0.0 {
        return 0.0;
    }
    let away = clamp(gap / EYE_RISE, 0.0, 1.0);
    let fade = 1.0 - away * away;
    let reach = length(q);
    let turn = atan2(q.y, select(q.x, 1.0, reach == 0.0)) / 6.2831853;
    let step = (turn + 1.0) * f32(EYE_SPOKES);
    let first = u32(step);
    let a = head_data[at + EYE_LIFTS + first % EYE_SPOKES];
    let b = head_data[at + EYE_LIFTS + (first + 1u) % EYE_SPOKES];
    let mean = head_data[at + 164u];
    let here = mix(a, b, step - f32(first)) - mean;
    return fade * fade * (mean + here * min(reach / EYE_ALIKE, 1.0));
}

// Distance to the round hollow behind the lids.
fn eye_hollow(q: vec3f, back: f32) -> f32 {
    let deep = min(q.z, 0.0) * (EYE_HOLLOW / back) + max(q.z, 0.0);
    return (length(vec3f(q.xy, deep)) - EYE_HOLLOW) * min(back, 1.0);
}

// How much a point of the skin is in a socket or on the inside of a lid.
fn in_socket(posed: vec3f) -> f32 {
    let still = undrifted(posed);
    let p = posed + (pulled_back(still).at - still);
    var inside = 0.0;
    let count = u32(head_data[1]);
    for (var i = 0u; i < count; i++) {
        let at = u32(head_data[2]) + i * EYE_SIZE;
        let away = p - head_vector(at);
        let size = head_data[at + 3u];
        if head_data[at + 165u] == 0.0 || length(away) > EYE_REACH * size {
            continue;
        }
        let turn = mat3x3f(head_vector(at + 4u), head_vector(at + 7u), head_vector(at + 10u));
        let hollow = eye_hollow(away * turn / size, head_data[at + 166u]);
        inside = max(inside, 1.0 - smoothstep(0.0, EYE_INNER, hollow));
    }
    return inside;
}

// Distance to the opening, relative to the size of the eye.
fn eye_slot(at: u32, q: vec3f, away: f32, edge: f32, lifted: f32) -> f32 {
    let is_round = head_data[at + 165u] > 0.0;
    let groove = select(head_data[at + 114u] - q.z, EYE_LIDS + lifted - away, is_round) - EYE_GROOVE;
    let gap = min(edge + EYE_LINE, max(edge - EYE_LINE, groove));
    return max(max(gap, head_data[at + 14u] - q.z), away - EYE_REACH - head_data[at + 163u]);
}

// The same with the round hollow behind it, if there is one without a ball.
fn eye_opening(at: u32, q: vec3f, away: f32, gap: f32, lifted: f32) -> f32 {
    let slot = eye_slot(at, q, away, gap, lifted);
    if head_data[at + 165u] == 0.0 || head_data[at + 13u] > 0.0 {
        return slot;
    }
    let hollow = eye_hollow(q, head_data[at + 166u]);
    let near = max(EYE_INNER - abs(slot - hollow), 0.0);
    return min(slot, hollow) - near * near / (4.0 * EYE_INNER);
}

struct Eyed {
    skin: f32,
    // Distance to the nearest ball, and which one it is.
    ball: f32,
    index: u32,
}

fn with_eyes(p: vec3f, flesh: f32) -> Eyed {
    var eyed = Eyed(flesh, 1e6, 0u);
    let count = u32(head_data[1]);
    for (var i = 0u; i < count && spend(); i++) {
        let at = u32(head_data[2]) + i * EYE_SIZE;
        let size = head_data[at + 3u];
        let away = distance(p, head_vector(at)) / size;
        let has_ball = head_data[at + 13u] > 0.0;
        if has_ball {
            let ahead = head_vector(at + 22u) * (head_data[at + 25u] * size);
            let front = distance(p, head_vector(at) + ahead) - EYE_CORNEA * size;
            let ball = min((away - 1.0) * size, front);
            if ball < eyed.ball {
                eyed.ball = ball;
                eyed.index = i;
            }
        }
        var skin = eyed.skin / size;
        if away - EYE_REACH - head_data[at + 163u] >= max(skin + EYE_SOCKET, EYE_RIM - skin) {
            continue;
        }
        let turn = mat3x3f(head_vector(at + 4u), head_vector(at + 7u), head_vector(at + 10u));
        let q = (p - head_vector(at)) * turn / size;
        let across = eye_flat(at, q, away);
        let gap = eye_gap(at, across.xy) * across.z;
        let lifted = eye_lifted(at, across.xy, gap);
        let is_round = head_data[at + 165u] > 0.0;
        if is_round {
            let socket = away - EYE_LIDS - lifted;
            let flows = max(EYE_SOCKET - abs(skin - socket), 0.0);
            skin = min(skin, socket) - flows * flows / (4.0 * EYE_SOCKET);
        }
        let slot = eye_opening(at, q, away, gap, lifted);
        let rim = max(EYE_RIM - abs(skin + slot), 0.0);
        eyed.skin = (max(skin, -slot) + rim * rim / (4.0 * EYE_RIM)) * size;
    }
    return eyed;
}

// How dark it is at a point in an empty opening, from 0 outside to 1 far down.
fn in_hollow(posed: vec3f) -> f32 {
    let still = undrifted(posed);
    let p = posed + (pulled_back(still).at - still);
    var dark = 0.0;
    let count = u32(head_data[1]);
    for (var i = 0u; i < count && spend(); i++) {
        let at = u32(head_data[2]) + i * EYE_SIZE;
        let size = head_data[at + 3u];
        let offset = p - head_vector(at);
        if head_data[at + 165u] > 0.0 || length(offset) > EYE_REACH * size {
            continue;
        }
        let turn = mat3x3f(head_vector(at + 4u), head_vector(at + 7u), head_vector(at + 10u));
        let q = offset * turn / size;
        if eye_gap(at, q.xy) <= EYE_RIM {
            let deep = (head_data[at + 114u] - EYE_RIM - q.z) / EYE_DARK;
            dark = max(dark, smoothstep(0.0, 1.0, deep));
        }
    }
    return dark;
}

// Cuts empty openings again through what lies on the skin and is `high` there.
fn reopened(p: vec3f, flesh: f32, high: f32) -> f32 {
    var d = flesh;
    let count = u32(head_data[1]);
    for (var i = 0u; i < count && spend(); i++) {
        let at = u32(head_data[2]) + i * EYE_SIZE;
        let size = head_data[at + 3u];
        let skin = d / size;
        let middle = head_vector(at);
        let reach = EYE_REACH + head_data[at + 163u];
        let is_far = distance(p, middle) - max(high, 0.0) >= size * (reach + EYE_RIM - skin);
        if head_data[at + 13u] > 0.0 || is_far {
            continue;
        }
        let turn = mat3x3f(head_vector(at + 4u), head_vector(at + 7u), head_vector(at + 10u));
        var q = (p - middle) * turn / size;
        // Goes on through all of it, however high that is.
        q.z -= clamp(high / size, 0.0, max(q.z - head_data[at + 114u], 0.0));
        let away = length(q);
        if away - reach >= EYE_RIM - skin {
            continue;
        }
        let across = eye_flat(at, q, away);
        let gap = eye_gap(at, across.xy) * across.z;
        let slot = eye_opening(at, q, away, gap, eye_lifted(at, across.xy, gap));
        // Where nothing lies on it, its rim is round already.
        let covers = clamp(high / (EYE_RIM * size), 0.0, 1.0);
        let near = max(EYE_RIM - abs(skin + slot), 0.0);
        d = (max(skin, -slot) + covers * near * near / (4.0 * EYE_RIM)) * size;
    }
    return d;
}

// The same as in mouth.rs.
// How far apart shut lips are, for how round they are.
const MOUTH_LINE = 0.35714287;
const MOUTH_THICK = 0.026;
const MOUTH_RISE = 0.5;
const MOUTH_HOLLOW = 0.04;
const MOUTH_FURROW = 0.006;
const MOUTH_SWELL = 0.7;
const MOUTH_TONGUE = 0.03;
const MOUTH_LIES = 0.3;
const MOUTH_SUNK = 0.004;
const MOUTH_GROOVE = 0.25;
const MOUTH_GROOVE_WIDE = 0.02;
const MOUTH_CHEEK = 0.9;
const MOUTH_GUM_DEEP = 0.042;
const MOUTH_GUM_WIDE = 0.013;
const MOUTH_GUM_ROUND = 0.008;
// How far apart the ridges on the roof are, half their height, how much they bow, and where under
// the skin they start and how much further in they are whole. See `Mouth::ridge`.
const MOUTH_RIDGE_APART = 0.04;
const MOUTH_RIDGE = 0.0035;
const MOUTH_RIDGE_BOW = 3.0;
const MOUTH_RIDGE_FROM = 0.03;
const MOUTH_RIDGE_FADE = 0.03;
const MOUTH_PALATE = 0.02;
const MOUTH_GUM_SOON = 0.01;
const MOUTH_SEAL = vec2f(0.006, 0.012);
const MOUTH_ROUND = 0.09;
const MOUTH_SNUG = 1.8;
const MOUTH_INWARD = 3.0;
const MOUTH_SHALLOW = 0.1;
const TOOTH_SIZE = 12u;
const TOOTH_BLUNT = 0.88;
const TOOTH_HOOK = 0.1;
const TOOTH_STEP = 0.7;
const SOCKET = 1.4;
const SOCKET_HIGH = 0.16;
const SOCKET_ROUND = 0.012;
const ROOM = 0.0045;
const ROOM_FROM = 0.35;
const ROOM_ROUND = 0.009;
const MOUTH_AHEAD = 0.09;
// How flat a gullet is, how much skin is left around it, and how dark it gets.
const GULLET_FLAT = 0.65;
const GULLET_SKIN = 0.03;
const GULLET_GLOOM = 0.94;
// How deep stretched skin sinks in, how far behind the corner, between jaws how far apart, and
// how high its folds are and how far apart.
const FOLD = 0.036;
const FOLD_LONG = 0.17;
const FOLD_OPEN = 0.05;
const FOLD_RIPPLE = 0.0055;
const FOLD_APART = 0.036;
const MOUTH_NECK = 1.24159265;
const MOUTH_DRAPE = 0.4;
const MOUTH_BEHIND_CORNER = 1.3333333;
const DRAPE_STEPS = 16;

struct Mouth {
    line: f32,
    corner: f32,
    open: f32,
    smile: f32,
    // Along the head, and up.
    hinge: vec2f,
    // How steep the lips get, how many numbers say how they bend, and where those are.
    steep: f32,
    bends: u32,
    lips: u32,
    tongue: f32,
    // How round the lips are, and how far the mouth goes on inside of the cheeks.
    lip: f32,
    cheeks: f32,
    // How far down the jaw goes before the skin stretches to the neck.
    throat: f32,
    // How round its corners are.
    round: f32,
    // How far from where the lips meet the gums are.
    gums: f32,
    // Half the width of the arch they stand in, and where its front and its back are.
    arch: vec3f,
    // How much the roof has ridges across.
    ridges: f32,
    // How wide the gullet is, or 0, and where it begins and ends.
    gullet: f32,
    gullet_ends: vec4f,
    // How much stretched skin behind the corners sinks in.
    folds: f32,
    // How far from the hinge the edge of that skin is.
    fold_edge: f32,
    // How far flesh rises around teeth, and makes way for those of the other jaw.
    sockets: f32,
}

fn turned(v: vec2f, angle: f32) -> vec2f {
    let c = cos(angle);
    let s = sin(angle);
    return vec2f(c * v.x - s * v.y, s * v.x + c * v.y);
}

// How far below the line of a shut mouth the skin of a cheek is that is this far below it in
// a mouth that is `open`.
fn draped(below: f32, open: f32) -> f32 {
    let over = MOUTH_DRAPE * open;
    let wide = open + 2.0 * over;
    if below <= -over || open == 0.0 {
        return below;
    }
    if below >= open + over {
        return below - open;
    }
    let t = (below + over) / wide;
    let rise = 2.0 * over;
    return -over + t * (wide + t * (3.0 * rise - 3.0 * wide + t * (2.0 * wide - 2.0 * rise)));
}

// How much the skin at this distance from the hinge stretches as a cheek.
fn mouth_drapes(mouth: Mouth, away: f32) -> f32 {
    return smoothstep(0.0, 1.0, (mouth.corner - mouth.hinge.x - away) / (MOUTH_BEHIND_CORNER * mouth.round));
}

// How far a place along the line of the mouth is below the upper lip, as an angle at the
// hinge. Well behind the corners it is how far below the straight line.
fn mouth_below(mouth: Mouth, on_line: vec2f) -> f32 {
    let away = length(on_line);
    let bent = (1.0 - mouth_drapes(mouth, away)) * mouth_bend(mouth, away) / max(away, 1e-3);
    return bent - atan2(on_line.y, on_line.x);
}

// Where the skin at `q` is while the mouth is shut.
fn mouth_shut(mouth: Mouth, q: vec3f) -> vec3f {
    let hinged = q.zy - mouth.hinge;
    let on_line = turned(hinged, mouth.line);
    if mouth.open == 0.0 {
        return q;
    }
    let below = mouth_below(mouth, on_line);
    if below <= -MOUTH_DRAPE * mouth.open {
        return q;
    }
    let back = clamp((below - mouth.throat) / MOUTH_NECK, 0.0, 1.0);
    var turn = min(mouth.open * (1.0 - back), max(below, 0.0));
    // Down the throat and around the back there are no cheeks.
    let drape = select(0.0, mouth_drapes(mouth, length(on_line)), below < mouth.throat);
    turn += drape * (below - draped(below, mouth.open) - turn);
    let shut = turned(hinged, turn) + mouth.hinge;
    return vec3f(q.x, shut.y, shut.x);
}

fn round_max(a: f32, b: f32, round: f32) -> f32 {
    let near = max(round - abs(a - b), 0.0);
    return max(a, b) + near * near / (4.0 * round);
}

fn mouth_bend(mouth: Mouth, along: f32) -> f32 {
    let corner = mouth.corner - mouth.hinge.x;
    let ahead = clamp((along - corner) / (1.0 - mouth.corner), 0.0, 1.2);
    var bend = -0.05 * mouth.smile * ahead * ahead;
    if mouth.bends >= 4u {
        let at = min(ahead, 1.0) * f32(mouth.bends - 1u);
        let first = min(u32(at), mouth.bends - 2u);
        let four = vec4f(
            head_data[mouth.lips + max(first, 1u) - 1u],
            head_data[mouth.lips + first],
            head_data[mouth.lips + first + 1u],
            head_data[mouth.lips + min(first + 2u, mouth.bends - 1u)],
        );
        bend += dot(curve_weights(at - f32(first)), four);
    }
    return bend;
}

// How much a tug takes up in `head_data`.
const TUG_SIZE = 9u;
const MOUTH_PARTED = 0.4;

// Where the skin at a point comes from, with tugs undone. See tug.rs in the kernel.
struct Pulled {
    at: vec3f,
    // How much more distances change per unit travelled here.
    stretch: f32,
    // How far away that still holds.
    horizon: f32,
    // The head whose lips were pulled apart here, counted from 1, or 0. The skin of its lips
    // comes from these places.
    head: u32,
    upper: vec3f,
    lower: vec3f,
}

// The same for skin that has moved as well.
fn skin_source(posed: vec3f) -> Pulled {
    return pulled_back(undrifted(posed));
}

fn pulled_back(p: vec3f) -> Pulled {
    let count = u32(head_data[4]);
    var pulled = Pulled(p, 1.0, 1e6, 0u, p, p);
    if count == 0u {
        return pulled;
    }
    var all = vec3f(0.0);
    var upper = vec3f(0.0);
    var lower = vec3f(0.0);
    for (var i = 0u; i < count && spend(); i++) {
        let at = u32(head_data[5]) + i * TUG_SIZE;
        let reach = head_data[at + 3u];
        let away = distance(p, head_vector(at));
        if away >= reach {
            pulled.horizon = min(pulled.horizon, away - reach + 1e-4);
            continue;
        }
        let near = 1.0 - away * away / (reach * reach);
        let by = head_vector(at + 4u) * (near * near);
        pulled.stretch += head_data[at + 8u];
        let lip = u32(head_data[at + 7u]);
        let head = (lip + 1u) / 2u;
        if lip == 0u || (pulled.head != 0u && pulled.head != head) {
            all += by;
            continue;
        }
        pulled.head = head;
        if lip % 2u == 0u {
            lower += by;
        } else {
            upper += by;
        }
    }
    pulled.at = p - all;
    if pulled.head == 0u {
        return pulled;
    }
    let at = HEAD_START + (pulled.head - 1u) * HEAD_SIZE;
    let mouth = mouth_of(at);
    let q = in_head(at, p);
    let line = turned(q.zy - mouth.hinge, mouth.line);
    let furthest = max(line.x, turned(line, mouth.open).x);
    let ahead = (furthest + mouth.hinge.x - mouth.corner) / (1.0 - mouth.corner);
    let joined = 1.0 - smoothstep(0.0, MOUTH_PARTED, ahead);
    pulled.upper = pulled.at - upper - lower * joined;
    pulled.lower = pulled.at - lower - upper * joined;
    let sides = mouth_sides(mouth, in_head(at, pulled.upper), in_head(at, pulled.lower));
    pulled.at = select(pulled.upper, pulled.lower, sides.y > sides.x);
    // On the other side of the line between them the skin comes from elsewhere.
    let apart = 0.25 * abs(sides.x - sides.y) / mouth.steep * head_data[at + 3u];
    pulled.horizon = min(pulled.horizon, apart / pulled.stretch + 5e-4);
    return pulled;
}

// Where a point is in the frame of a head, relative to its length.
fn in_head(at: u32, p: vec3f) -> vec3f {
    let axes = mat3x3f(head_vector(at + 4u), head_vector(at + 7u), head_vector(at + 10u));
    return (p - head_vector(at)) * axes / head_data[at + 3u];
}

// How far above the upper lip and how far below the lower one a point is, where the skin of
// both comes from two places.
fn mouth_sides(mouth: Mouth, on_upper: vec3f, on_lower: vec3f) -> vec2f {
    let upper = turned(on_upper.zy - mouth.hinge, mouth.line);
    let lower = turned(turned(on_lower.zy - mouth.hinge, mouth.line), mouth.open);
    return vec2f(upper.y - mouth_bend(mouth, upper.x), mouth_bend(mouth, lower.x) - lower.y);
}

// How far a point is from between the jaws.
fn mouth_gap(mouth: Mouth, q: vec3f) -> f32 {
    let upper = turned(q.zy - mouth.hinge, mouth.line);
    let lower = turned(upper, mouth.open);
    return max(upper.y - mouth_bend(mouth, upper.x), mouth_bend(mouth, lower.x) - lower.y);
}

fn level(x: f32, most: f32) -> f32 {
    return most * (1.0 - exp(-x / most));
}

// How deep a place is as gums see it. See `Mouth::gum_depth`.
fn mouth_gum_depth(mouth: Mouth, side: f32, along: f32, deep: f32) -> f32 {
    if mouth.arch.x <= 0.0 {
        return deep;
    }
    let size = vec2f(mouth.arch.x, mouth.arch.y - mouth.arch.z);
    let at = vec2f(side, max(along - mouth.arch.z, 0.0)) / size;
    let far = length(at);
    let steep = length(at / size);
    let per = select(mouth.arch.x, far / max(steep, 1e-4), steep > 1e-4);
    return MOUTH_GUM_DEEP - (far - 1.0) * per;
}

// Takes the gums of one jaw out of the hollow.
fn mouth_ridge(mouth: Mouth, open: f32, lip: f32, deep: f32) -> f32 {
    let wide = abs(deep - MOUTH_GUM_DEEP) - MOUTH_GUM_WIDE * min(mouth.gums / MOUTH_GUM_SOON, 1.0);
    let ridge = round_max(wide, mouth.gums - lip, MOUTH_GUM_ROUND);
    return round_max(open, -ridge, MOUTH_GUM_ROUND);
}

// Room behind the lips for gums. See `Mouth::with_gums`.
fn mouth_gums(
    mouth: Mouth,
    gap: f32,
    side: f32,
    lips: vec2f,
    deep: f32,
    gums: vec2f,
) -> f32 {
    let share = min(mouth.gums / MOUTH_GUM_SOON, 1.0);
    let roof = mouth.gums + MOUTH_PALATE * share;
    let behind = max(gums.y - MOUTH_GUM_DEEP - MOUTH_GUM_WIDE - MOUTH_FURROW, 0.0);
    let lies = min(mouth.open / MOUTH_LIES, 1.0);
    let top = roof + MOUTH_TONGUE - lies * (MOUTH_TONGUE + MOUTH_SUNK);
    let across = side / MOUTH_GROOVE_WIDE;
    let groove = lies * MOUTH_GROOVE * exp(-across * across);
    let tongue = mouth.tongue * level(MOUTH_SWELL * behind, top) * (1.0 - groove);
    let high = max(lips.x - roof, lips.y - roof + tongue);
    let room = round_max(MOUTH_THICK - deep, high, MOUTH_GUM_ROUND);
    let open = -round_max(-gap, -room, MOUTH_GUM_ROUND);
    let upper = mouth_ridge(mouth, open, lips.x, gums.x);
    return mouth_ridge(mouth, upper, lips.y, gums.y);
}

// How far a ridge on the roof hangs down, `deep` under the skin.
fn mouth_roof(mouth: Mouth, side: f32, along: f32, deep: f32) -> f32 {
    if mouth.ridges <= 0.0 {
        return 0.0;
    }
    let inside = clamp((deep - MOUTH_RIDGE_FROM) / MOUTH_RIDGE_FADE, 0.0, 1.0);
    let turn = 6.2831853 * (along + MOUTH_RIDGE_BOW * side * side) / MOUTH_RIDGE_APART;
    return mouth.ridges * inside * MOUTH_RIDGE * (1.0 + cos(turn));
}

// How far the corner goes back between the jaws, relative to how far it is from them.
fn mouth_drawn(mouth: Mouth) -> f32 {
    let tight = clamp(2.0 - 2.0 * mouth.round / MOUTH_ROUND, 0.0, 1.0);
    let half = max(0.5 * mouth.open * (mouth.corner - mouth.hinge.x), 1e-4);
    let snug = MOUTH_SNUG * min(mouth.round / half, 1.0);
    return MOUTH_CHEEK + tight * (snug - MOUTH_CHEEK);
}

// Distance to the hollow of the mouth, where the skin of the head is `skin` away.
// `skin` is how far it is from where the skin has [sunk](mouth_sunk) to.
fn mouth_hollow(mouth: Mouth, on_upper: vec3f, on_lower: vec3f, skin: f32) -> f32 {
    let upper = turned(on_upper.zy - mouth.hinge, mouth.line);
    let lower = turned(turned(on_lower.zy - mouth.hinge, mouth.line), mouth.open);
    let ridge = mouth_roof(mouth, on_upper.x, upper.x, -skin);
    let above = upper.y - mouth_bend(mouth, upper.x) + ridge;
    let below = mouth_bend(mouth, lower.x) - lower.y;
    let deep = max(-skin - MOUTH_THICK, 0.0);
    let rise = level(MOUTH_RISE * deep, MOUTH_HOLLOW);
    let tongue = mouth.tongue * level(MOUTH_SWELL * max(deep - MOUTH_FURROW, 0.0), MOUTH_TONGUE);
    let furrow = min(level(MOUTH_RISE * MOUTH_FURROW, MOUTH_HOLLOW), rise);
    let floor = rise + mouth.tongue * (furrow - rise) - tongue;
    let slit = max(above / mouth.steep - rise, below / mouth.steep - floor);
    let seal = clamp((-skin - MOUTH_SEAL.x) / MOUTH_SEAL.y, 0.0, 1.0);
    let share = min(mouth.gums / MOUTH_GUM_SOON, 1.0);
    var gap = slit - MOUTH_LINE * mouth.lip * (1.0 - share * seal);
    if mouth.gums > 0.0 {
        let gums = vec2f(
            mouth_gum_depth(mouth, on_upper.x, upper.x, -skin),
            mouth_gum_depth(mouth, on_lower.x, lower.x, -skin),
        );
        gap = mouth_gums(mouth, gap, on_lower.x, vec2f(above, below) / mouth.steep, -skin, gums);
    }
    let between = min(round_max(above, below, mouth.round), 0.0);
    let drawn = mouth_drawn(mouth);
    let corner = mouth.corner - mouth.hinge.x - max(upper.x, lower.x) + drawn * between;
    let inward = MOUTH_INWARD * min(mouth.cheeks / MOUTH_SHALLOW, 1.0);
    let inside = level(inward * deep, max(mouth.cheeks, 1e-6));
    let slower = (1.0 + drawn) / (1.0 + drawn + inward);
    let back = (corner - 2.0 * rise - inside) / (1.0 + drawn) * slower;
    let hollow = max(round_max(gap, back, 0.3 * mouth.round * slower), skin - MOUTH_AHEAD);
    if mouth.gullet <= 0.0 {
        return hollow;
    }
    let away = from_gullet(mouth, on_upper.x, upper).x;
    let gullet = max(away - mouth.gullet, skin + GULLET_SKIN);
    let both = -round_max(-hollow, -gullet, 0.5 * mouth.gullet);
    return min(hollow, max(both, skin + GULLET_SKIN));
}

// How far a place is from the middle of the gullet, and how far along that it is.
fn from_gullet(mouth: Mouth, side: f32, at: vec2f) -> vec2f {
    let way = mouth.gullet_ends.zw - mouth.gullet_ends.xy;
    let since = at - mouth.gullet_ends.xy;
    let along = dot(since, way) / max(dot(way, way), 1e-8);
    let off = since - way * clamp(along, 0.0, 1.0);
    return vec2f(length(vec3f(off, GULLET_FLAT * side)), along);
}

// How dark it is inside of the mouth, from 0 to 1. See `Mouth::gloom` in the kernel.
fn mouth_gloom(mouth: Mouth, q: vec3f) -> f32 {
    if mouth.gullet <= 0.0 {
        return 0.0;
    }
    let at = from_gullet(mouth, q.x, turned(q.zy - mouth.hinge, mouth.line));
    let near = 1.0 - smoothstep(1.0, 2.5, at.x / mouth.gullet);
    return near * smoothstep(-0.1, 0.5, at.y);
}

// How far the skin sinks in because it is stretched from jaw to jaw. See `Mouth::sunk`.
fn mouth_sunk(mouth: Mouth, on_upper: vec3f, on_lower: vec3f) -> f32 {
    if mouth.folds <= 0.0 || mouth.open <= 0.0 {
        return 0.0;
    }
    let upper = turned(on_upper.zy - mouth.hinge, mouth.line);
    let lower = turned(turned(on_lower.zy - mouth.hinge, mouth.line), mouth.open);
    let above = upper.y - mouth_bend(mouth, upper.x);
    let below = mouth_bend(mouth, lower.x) - lower.y;
    let between = smoothstep(0.0, FOLD_OPEN, -above) * smoothstep(0.0, FOLD_OPEN, -below);
    let behind = mouth.fold_edge - length(upper);
    let near = 1.0 - smoothstep(0.0, FOLD_LONG, abs(behind));
    let ripple = FOLD_RIPPLE * cos(6.28318531 * behind / FOLD_APART);
    return mouth.folds * between * near * (FOLD + ripple);
}

fn mouth_carve(mouth: Mouth, flesh: f32, hollow: f32) -> f32 {
    return round_max(flesh, -hollow, mouth.lip);
}

fn mouth_of(at: u32) -> Mouth {
    return Mouth(
        head_data[at + 20u],
        head_data[at + 21u],
        head_data[at + 22u],
        head_data[at + 23u],
        vec2f(head_data[at + 28u], head_data[at + 29u]),
        head_data[at + 30u],
        u32(head_data[at + 31u]),
        at + 32u,
        head_data[at + 52u],
        head_data[at + 56u],
        head_data[at + 60u],
        head_data[at + 61u],
        head_data[at + 62u],
        head_data[at + 63u],
        head_vector(at + 64u),
        head_data[at + 67u],
        head_data[at + 68u],
        vec4f(head_vector(at + 69u), head_data[at + 72u]),
        head_data[at + 73u],
        head_data[at + 74u],
        head_data[at + 75u],
    );
}

// Where a point near the skin would be if only the jaws were as they are at rest.
fn jaws_relaxed(posed: vec3f) -> vec3f {
    var p = posed;
    let count = sizes.heads;
    for (var i = 0u; i < count && spend(); i++) {
        let at = HEAD_START + i * HEAD_SIZE;
        let mouth = mouth_of(at);
        let rest = head_data[at + 27u];
        if mouth.open == rest {
            continue;
        }
        let offset = p - head_vector(at);
        let axes = mat3x3f(head_vector(at + 4u), head_vector(at + 7u), head_vector(at + 10u));
        let q = (offset * axes) / head_data[at + 3u];
        let on_line = turned(q.zy - mouth.hinge, mouth.line);
        let below = mouth_below(mouth, on_line);
        let drape = mouth_drapes(mouth, length(on_line));
        if below <= 0.0 && drape == 0.0 {
            continue;
        }
        let end = mouth.throat + MOUTH_NECK;
        if below >= end {
            continue;
        }
        let shut = below - mouth.open * (1.0 - max((below - mouth.throat) / MOUTH_NECK, 0.0));
        let relaxed = select(
            (shut + rest * end / MOUTH_NECK) / (1.0 + rest / MOUTH_NECK),
            shut + rest,
            shut <= mouth.throat - rest,
        );
        var turn = below - relaxed;
        if below < mouth.open {
            turn = (mouth.open - rest) * max(below, 0.0) / mouth.open;
        }
        let cheek = draped(below, mouth.open);
        if drape > 0.0 && below < mouth.throat && cheek < mouth.throat - rest {
            var low = cheek;
            var high = cheek + rest;
            for (var step = 0; step < DRAPE_STEPS; step++) {
                let middle = 0.5 * (low + high);
                if draped(middle, rest) < cheek {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            turn += drape * (below - 0.5 * (low + high) - turn);
        }
        let ends = vec2f(head_data[at + 16u], head_data[at + 17u]);
        let skin = head_height(u32(head_data[at + 18u]), ends, mouth_shut(mouth, q));
        turn *= 1.0 - smoothstep(HEAD_OWNED.x, HEAD_OWNED.y, abs(skin));
        let to = turned(q.zy - mouth.hinge, turn) + mouth.hinge;
        p = head_vector(at) + axes * vec3f(q.x, to.y, to.x) * head_data[at + 3u];
    }
    return p;
}

// How steep the line of the mouth on a snout is at most, and past that, in how much teeth turn
// to follow it, in radians.
const SNOUT = vec2f(-0.4, 0.6);
const SNOUT_TURNS = 0.5;

// Distance to the nearest tooth of the head at `at`, to the flesh around the roots, and to what
// flesh makes way for, relative to its length. See `Tooth` in the kernel.
fn head_teeth(at: u32, mouth: Mouth, q: vec3f) -> vec3f {
    let upper = vec3f(abs(q.x), q.yz);
    let shut = turned(q.zy - mouth.hinge, mouth.open) + mouth.hinge;
    let lower = vec3f(upper.x, shut.y, shut.x);
    let over = mouth.line - clamp(mouth.line, SNOUT.x, SNOUT.y);
    let steep = mouth.line * smoothstep(0.0, 1.0, abs(over) / SNOUT_TURNS);
    let throat = vec3f(0.0, sin(steep), -cos(steep));
    let start = u32(head_data[at + 24u]);
    let count = u32(head_data[at + 25u]);
    var nearest = vec3f(1e6);
    for (var i = 0u; i < count && spend(); i++) {
        let tooth = start + i * TOOTH_SIZE;
        // 1 for one on the lower jaw, and 2 more if it hangs outside of the other lip.
        let kind = u32(head_data[tooth + 7u]);
        let here = select(upper, lower, (kind & 1u) == 1u);
        let root = head_vector(tooth);
        let long = head_vector(tooth + 4u) - root;
        let square = dot(long, long);
        let t = clamp(dot(here - root, long) / square, 0.0, 1.0);
        let blunt = head_data[tooth + 11u];
        let size = sqrt(square);
        let on = root + long * t + throat * (TOOTH_HOOK * (1.0 - blunt) * size * t * t);
        let narrower = mix(0.94, 1.0 - TOOTH_BLUNT, blunt);
        let wide = head_data[tooth + 3u] * (1.0 - narrower * t) * min(0.4 + 3.0 * t, 1.0);
        // As if it were round, and then how much faster that changes the way that it is thin.
        let thin = head_vector(tooth + 8u);
        let flatness = length(thin);
        let front = thin / flatness;
        let across = dot(here - on, front);
        let off = here - on + front * (across * (flatness - 1.0));
        let around = length(off);
        let steep = length(off + front * (across * flatness * (flatness - 1.0)));
        let axis = long / size;
        let corners = vec3f(dot(off, axis), dot(off, front), dot(off, cross(axis, front)));
        let far = mix(around, sqrt(length(corners * corners)), blunt);
        let away = (far - wide) * min(around / max(steep, 1e-9), 1.0);
        nearest.x = min(nearest.x, away);
        if mouth.sockets > 0.0 {
            let low = root + long * clamp(dot(here - root, long) / square, 0.0, SOCKET_HIGH);
            let gum = distance(here, low) - SOCKET * head_data[tooth + 3u] * mouth.sockets;
            nearest.y = min(nearest.y, gum);
            if kind >= 2u {
                nearest.z = min(nearest.z, away * TOOTH_STEP + max(ROOM_FROM - t, 0.0) * size);
            }
        }
    }
    return vec3f(nearest.x * TOOTH_STEP, nearest.yz);
}

// The color of the tooth nearest to a point.
fn ivory_at(p: vec3f) -> vec3f {
    var nearest = 1e6;
    var ivory = vec3f(0.27, 0.21, 0.135);
    let count = sizes.heads;
    for (var i = 0u; i < count && spend(); i++) {
        let at = HEAD_START + i * HEAD_SIZE;
        if head_data[at + 19u] <= 0.0 {
            continue;
        }
        let offset = p - head_vector(at);
        let q = vec3f(
            dot(offset, head_vector(at + 4u)),
            dot(offset, head_vector(at + 7u)),
            dot(offset, head_vector(at + 10u)),
        ) / head_data[at + 3u];
        let away = head_teeth(at, mouth_of(at), q).x * head_data[at + 3u];
        if away < nearest {
            nearest = away;
            ivory = head_vector(at + 57u);
        }
    }
    return ivory;
}

// How much the last point for `in_mouth` was at an open mouth, the edges of the lips too.
var<private> at_mouth: f32;

// The color inside of the mouth that a point is in, and how much it is, from 0 to 1. See
// `PosedHead::in_mouth` in the kernel.
fn in_mouth(posed: vec3f) -> vec4f {
    let pulled = skin_source(posed);
    let p = pulled.at;
    var deepest = vec4f(0.0);
    at_mouth = 0.0;
    let count = sizes.heads;
    for (var i = 0u; i < count && spend(); i++) {
        let at = HEAD_START + i * HEAD_SIZE;
        if head_data[at + 19u] <= 0.0 {
            continue;
        }
        let offset = p - head_vector(at);
        let q = vec3f(
            dot(offset, head_vector(at + 4u)),
            dot(offset, head_vector(at + 7u)),
            dot(offset, head_vector(at + 10u)),
        ) / head_data[at + 3u];
        let mouth = mouth_of(at);
        let ends = vec2f(head_data[at + 16u], head_data[at + 17u]);
        let skin = head_height(u32(head_data[at + 18u]), ends, mouth_shut(mouth, q));
        var upper = q;
        var lower = q;
        if pulled.head == i + 1u {
            upper = in_head(at, pulled.upper);
            lower = in_head(at, pulled.lower);
        }
        let sunk = mouth_sunk(mouth, upper, lower);
        let near = 1.0 - smoothstep(0.001, 0.011, mouth_hollow(mouth, upper, lower, skin + sunk));
        let inside = near * smoothstep(0.004, 0.014, -skin - sunk);
        at_mouth = max(at_mouth, near * smoothstep(0.0, 0.1, mouth.open));
        if inside > deepest.w {
            let dark = GULLET_GLOOM * mouth_gloom(mouth, q);
            deepest = vec4f(head_vector(at + 53u) * (1.0 - dark), inside);
        }
    }
    return deepest;
}

struct Melted {
    distance: f32,
    slope: f32,
    // Distance to the nearest tooth, and how far off one can be that was left out.
    hard: f32,
    horizon: f32,
}

// Whether an eyeball is the nearest of what is hard at the last place.
var<private> is_ball: bool = false;

// How far under the skin of a head with a mouth the last place was. `with_heads` only makes it
// more, so set it to 0 before.
var<private> under_skin: f32;

// Melts heads into the flesh, `count` of them from the one numbered `first` on. The skin comes
// from where `pulled` says, but teeth stay.
fn with_heads(
    posed: vec3f,
    pulled: Pulled,
    flesh: f32,
    slope: f32,
    first: u32,
    count: u32,
) -> Melted {
    let p = pulled.at;
    let steep = drift_steep_from(posed);
    var melted = Melted(flesh, slope, 1e6, 1e6);
    for (var i = first; i < first + count && spend(); i++) {
        let at = HEAD_START + i * HEAD_SIZE;
        // One without a mouth is part of the skin that bends.
        if first == 0u && is_one_skin() && head_data[at + 19u] <= 0.0 {
            continue;
        }
        let size = head_data[at + 3u];
        let softness = head_data[at + 13u];
        let offset = p - head_vector(at);
        let q = vec3f(
            dot(offset, head_vector(at + 4u)),
            dot(offset, head_vector(at + 7u)),
            dot(offset, head_vector(at + 10u)),
        );
        let core = clamp(q.z, HEAD_CORE.x * size, HEAD_CORE.y * size);
        // Further away than this it does not reach past the flesh.
        if length(vec3f(q.xy, q.z - core)) - head_data[at + 15u] >= melted.distance + softness {
            continue;
        }
        let ends = vec2f(head_data[at + 16u], head_data[at + 17u]);
        let has_mouth = head_data[at + 19u] > 0.0;
        let mouth = mouth_of(at);
        var shut = q / size;
        if has_mouth {
            shut = mouth_shut(mouth, shut);
        }
        let skin = head_height(u32(head_data[at + 18u]), ends, shut);
        let head = skin * size;
        let near = max(softness - abs(melted.distance - head), 0.0);
        melted.distance = min(melted.distance, head) - near * near / (4.0 * softness);
        if has_mouth {
            under_skin = max(under_skin, -head);
            // Teeth stay this close to the skin.
            let overbite = head_data[at + 26u];
            var bitten = q / size;
            var sockets = vec2f(1e6);
            var clear = max(skin - 1.5 * overbite, mouth_gap(mouth, bitten) - 1.2 * overbite);
            if pulled.stretch != 1.0 {
                bitten = in_head(at, posed);
                clear = 0.0;
            } else if has_drift() {
                bitten = in_head(at, posed);
                clear -= head_data[at + 14u] * distance(posed, p) / size;
            }
            // Sockets are wider than the teeth in them.
            clear -= 0.02 * mouth.sockets;
            // Not right at the edge, or a ray along it would never get anywhere.
            if clear > 0.03 {
                melted.horizon = min(melted.horizon, clear * size / head_data[at + 14u] + 1e-4);
            } else {
                let teeth = head_teeth(at, mouth, bitten);
                melted.hard = min(melted.hard, teeth.x * size);
                sockets = teeth.yz;
                if mouth.sockets > 0.0 && (pulled.stretch != 1.0 || has_drift()) {
                    // They are in the skin, and that comes from somewhere else.
                    sockets = head_teeth(at, mouth, q / size).yz;
                }
            }
            var upper = q / size;
            var lower = upper;
            if pulled.head == i + 1u {
                upper = in_head(at, pulled.upper);
                lower = in_head(at, pulled.lower);
            }
            let sunk = mouth_sunk(mouth, upper, lower);
            let hollow = mouth_hollow(mouth, upper, lower, skin + sunk);
            var flesh = melted.distance / size + sunk;
            if mouth.sockets > 0.0 {
                flesh = -round_max(-flesh, -sockets.x, SOCKET_ROUND);
            }
            flesh = mouth_carve(mouth, flesh, hollow);
            if mouth.sockets > 0.0 {
                flesh = round_max(flesh, ROOM * mouth.sockets - sockets.y, ROOM_ROUND);
            }
            melted.distance = flesh * size;
        }
        melted.slope = max(melted.slope, head_data[at + 14u] * steep);
    }
    return melted;
}

// What lies on the skin: scales and the like, as `hide_words` in hide.rs lays them out.
@group(0) @binding(16) var<storage, read> hide_data: array<u32>;
const HIDE_HEAD = 12u;
const TILE_WORDS = 18u;
// The same as in hide.rs in the kernel.
const HIDE_REACH = 1.6;
const HIDE_END = 1.3;
const HIDE_THINNEST = 0.2;
const HIDE_BLADE = 0.6;
const HIDE_SIDE = 1023.0;

struct Worn {
    height: f32,
    // 1 on a piece, 0 where there is none, and between them on one that fades.
    cover: f32,
    color: vec3f,
}

fn hide_number(i: u32) -> f32 {
    return bitcast<f32>(hide_data[i]);
}

fn hide_vector(i: u32) -> vec3f {
    return bitcast<vec3f>(vec3u(hide_data[i], hide_data[i + 1u], hide_data[i + 2u]));
}

// Where a place is on a piece, in halves of its size, and how far from the middle of it.
fn on_tile(tile: u32, p: vec3f) -> vec3f {
    let offset = p - hide_vector(tile);
    let along = hide_vector(tile + 4u);
    let out = hide_vector(tile + 8u);
    let half_size = vec2f(hide_number(tile + 3u), hide_number(tile + 7u));
    let at = vec2f(dot(offset, cross(along, out)), dot(offset, along)) / half_size;
    let deep = abs(dot(offset, out)) / min(half_size.x, half_size.y);
    let square = unpack2x16float(hide_data[tile + 12u]).x;
    let away = mix(length(at), max(abs(at.x), abs(at.y)), square);
    return vec3f(at, away + max(deep - 1.0, 0.0));
}

// Smooth noise on a piece, from 0 to 1. The same as in hide.rs in the kernel.
fn fleck(i: u32, j: u32, seed: u32) -> f32 {
    var h = (i * 0x9E3779B1u) ^ (j * 0x85EBCA77u) ^ (seed * 0xC2B2AE3Du);
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = (h ^ (h >> 12u)) * 0x297A2D39u;
    return f32((h ^ (h >> 15u)) & 0xFFFFu) / 65535.0;
}

fn flecks(at: vec2f, seed: u32) -> f32 {
    let cell = floor(max(at, vec2f(0.0)));
    let s = smoothstep(vec2f(0.0), vec2f(1.0), at - cell);
    let i = vec2u(cell);
    let near = mix(fleck(i.x, i.y, seed), fleck(i.x + 1u, i.y, seed), s.x);
    let far = mix(fleck(i.x, i.y + 1u, seed), fleck(i.x + 1u, i.y + 1u, seed), s.x);
    return mix(near, far, s.y);
}

// How much of a place on a piece has the color of the spot that it lies in. `middle` is how
// deep in that the middle of the piece is, and `run` how that goes on to its edges.
fn spotted(middle: f32, run: vec4f, long: f32, spot: vec2f, index: u32) -> f32 {
    let deep = clamp(middle + dot(run.xy, spot), 0.0, 1.0);
    if deep <= 0.0 {
        return 0.0;
    }
    let at = spot * vec2f(1.0, long);
    let grain = 0.65 * flecks(9.0 * at + 64.0, index) + 0.35 * flecks(21.0 * at + 64.0, index ^ 0x5555u);
    let specks = smoothstep(0.0, 1.0, (1.2 * deep - 0.1 - grain) / 0.3 + 0.5);
    return mix(deep, specks, run.z);
}

// What the skin wears near `p`.
fn hide_at(p: vec3f) -> Worn {
    let around = unpack4x8unorm(hide_data[11]).rgb;
    let is_whole = hide_data[10] != 0u;
    let bare = Worn(0.0, select(0.0, 1.0, is_whole), around * around);
    let cell = floor((p - hide_vector(4u)) / hide_number(7u));
    if min(cell.x, min(cell.y, cell.z)) < 0.0 || max(cell.x, max(cell.y, cell.z)) >= HIDE_SIDE {
        return bare;
    }
    let at = vec3u(cell);
    let key = 1u + (at.x | (at.y << 10u) | (at.z << 20u));
    let mask = hide_data[1];
    let mixed = key * 0x9E3779B1u;
    var slot = (mixed ^ (mixed >> 15u)) & mask;
    var list = 0u;
    for (var i = 0; i < 64; i++) {
        let found = hide_data[HIDE_HEAD + 2u * slot];
        if found == key {
            list = hide_data[HIDE_HEAD + 2u * slot + 1u];
            break;
        }
        if found == 0u {
            break;
        }
        slot = (slot + 1u) & mask;
    }
    let first_tile = hide_data[2] + (list >> 8u);
    let count = list & 255u;
    var first = HIDE_REACH;
    var second = HIDE_REACH;
    var best = 0u;
    var spot = vec2f(0.0);
    for (var i = 0u; i < count && spend(); i++) {
        let tile = hide_data[3] + TILE_WORDS * hide_data[first_tile + i];
        let on = on_tile(tile, p);
        if on.z < first {
            second = first;
            first = on.z;
            best = tile;
            spot = on.xy;
        } else {
            second = min(second, on.z);
        }
    }
    if best == 0u {
        return bare;
    }
    let edge = max(min(0.5 * (second - first), HIDE_END - first), 0.0);
    let dome = unpack2x16float(hide_data[best + 12u]).y;
    let ridge_lean = unpack2x16float(hide_data[best + 13u]);
    let gap_dirt = unpack2x16float(hide_data[best + 14u]);
    let clean = smoothstep(0.0, gap_dirt.x, edge);
    let y = clamp(spot.y, -1.0, 1.0);
    // Sharp on top. It climbs from the far edge and drops off behind its peak.
    let run = unpack4x8snorm(hide_data[best + 17u]);
    let side = max(1.0 - abs(spot.x) / (1.0 - (1.0 - HIDE_THINNEST) * run.w), 0.0);
    var climb = max(min((1.0 - y) / 1.4, (1.0 + y) / 0.6), 0.0);
    climb += HIDE_BLADE * run.w * clamp(4.0 - 4.0 * abs(y), 0.0, 1.0) * (1.0 - climb);
    let keel = side * (0.35 + 0.65 * side) * climb;
    let last = hide_data[best + 15u];
    let rough = f32((last >> 24u) & 15u) / 15.0;
    let turn = 40.0 * f32(last >> 28u) / 15.0;
    let bend = 0.6 * sin(3.1 * spot.y + turn);
    let wide = sin(5.3 * spot.x + bend + turn) * sin(4.1 * spot.y + 0.8 * sin(2.7 * spot.x + turn));
    let fine = sin(11.0 * spot.x + 4.0 * spot.y - turn) * sin(9.0 * spot.y - 5.0 * spot.x + 2.0 * turn);
    let pits = 0.5 + 0.3 * wide + 0.2 * fine;
    let top = 1.0 - 0.6 * dome * min(dot(spot, spot), 1.0) + ridge_lean.x * keel
        - ridge_lean.y * 0.45 * (1.0 + y) - 0.3 * rough * pits;
    let shade = unpack4x8unorm(last).rgb;
    let mark = unpack4x8unorm(hide_data[best + 16u]);
    let long = hide_number(best + 7u) / hide_number(best + 3u);
    let index = (best - hide_data[3]) / TILE_WORDS;
    let paint = mix(shade * shade, mark.rgb * mark.rgb, spotted(mark.a, run, long, spot, index));
    let color = paint * (1.0 - gap_dirt.y * (1.0 - clean)) * (1.0 - 0.35 * rough * pits);
    let high_solid = unpack2x16float(hide_data[best + 11u]);
    let cover = high_solid.y * smoothstep(0.0, 0.2, HIDE_END - first);
    let height = high_solid.x * clean * max(top, 0.05);
    if is_whole {
        // What is between pieces is as dark as their grooves.
        let near = smoothstep(0.0, HIDE_REACH - HIDE_END, HIDE_REACH - first);
        return Worn(height, 1.0, mix(bare.color, color, near));
    }
    return Worn(height, cover, color);
}

// The same, but there is nothing inside of mouths.
fn worn_at(p: vec3f) -> Worn {
    var share = 1.0;
    // Where the skin was before it sank in.
    var full = p;
    let count = sizes.heads;
    for (var i = 0u; i < count && spend(); i++) {
        let at = HEAD_START + i * HEAD_SIZE;
        if head_data[at + 19u] <= 0.0 {
            continue;
        }
        let offset = p - head_vector(at);
        let q = vec3f(
            dot(offset, head_vector(at + 4u)),
            dot(offset, head_vector(at + 7u)),
            dot(offset, head_vector(at + 10u)),
        ) / head_data[at + 3u];
        let mouth = mouth_of(at);
        let ends = vec2f(head_data[at + 16u], head_data[at + 17u]);
        let skin = head_height(u32(head_data[at + 18u]), ends, mouth_shut(mouth, q));
        let sunk = mouth_sunk(mouth, q, q);
        let hollow = mouth_hollow(mouth, q, q, skin + sunk);
        share *= smoothstep(0.0, mouth.lip, hollow);
        full += head_vector(at + 4u) * (sign(q.x) * sunk * head_data[at + 3u]);
    }
    var worn = hide_at(full);
    worn.height *= share;
    return worn;
}

struct Flesh {
    distance: f32,
    // The two that the distance is the least of: the skin, and any plate.
    skin: f32,
    hard: f32,
    // How raw the skin is and how torn it is around the nearest plate, for color.
    raw: f32,
    torn: f32,
    // The most that the distance changes per unit travelled around here, and how
    // far away that still holds.
    slope: f32,
    horizon: f32,
    // Which plate is nearest, or `NO_PLATE` where teeth are nearer.
    plate: u32,
}

// Segments melted together, and their folds.
struct Walked {
    distance: f32,
    // What folds push out, and what creases do where parts touch.
    relief: f32,
    pressed: f32,
    // The most that those do which are not here, how steep the ones here are, and how far
    // away the nearest of the others is.
    height: f32,
    slope: f32,
    horizon: f32,
}

// What counted at `short_at`, for more looks at most `short_reach` from there. A cell marks many
// parts that only matter elsewhere in it.
const MOST_SHORT = 64u;
var<private> short_list: array<u32, MOST_SHORT>;
var<private> short_away: array<f32, MOST_SHORT>;
var<private> short_count: u32 = 0u;
var<private> short_at: vec3f = vec3f(1e30);
var<private> short_reach: f32 = 0.0;
// Whether the next look makes that list, and whether it goes by it.
var<private> makes_short: bool = false;
var<private> goes_short: bool = false;

fn add_short(i: u32, away: f32) {
    if short_count < MOST_SHORT {
        short_list[short_count] = i;
        short_away[short_count] = away;
    }
    short_count++;
}

// Leaves out what is too far from the flesh, which is at `d`, to pull on it.
fn end_short(d: f32, softest: f32) {
    if short_count > MOST_SHORT {
        short_at = vec3f(1e30);
        return;
    }
    let count = short_count;
    short_count = 0u;
    for (var at = 0u; at < count; at++) {
        let i = short_list[at];
        let slack = (segments[i].steep + 2.0) * short_reach;
        if short_away[at] < d + segments[i].softness + softest + slack {
            short_list[short_count] = i;
            short_count++;
        }
    }
}

// What `walk` looks at.
const WALKS_ALL = 0u;
const WALKS_MUSCLES = 1u;
const WALKS_BONES = 2u;

// Goes through the first `count` segments, or through that many in the list that starts at
// `list` in `head_data`, if that is not 0. `cell` is as for `flesh_in`. With
// `WALKS_MUSCLES` it lays those on flesh that is `start` away, and leaves out the rest.
fn walk(p: vec3f, start: f32, cell: u32, count: u32, list: u32, kind: u32) -> Walked {
    let only_muscles = kind == WALKS_MUSCLES;
    // The nearest of the groups before, and the one that is being melted together.
    var nearest_group = 1e6;
    var group = 0u;
    var d = start;
    // What the muscle at hand lies on. All of its pieces melt into that.
    var under = start;
    var strand = 0u;
    var pressed = 0.0;
    var steepest = 0.0;
    var relief = 0.0;
    var height = 0.0;
    var contact_height = 0.0;
    var contact_slope = 0.0;
    var horizon = 1e6;
    var word = 0u;
    var bits = 0xffffffffu;
    var listed = 0u;
    if cell != 0u {
        bits = map[cell + CELL_MASKS];
        height = map_number(MAP_FOLDS);
        horizon = MAP_BEYOND * map_number(MAP_EDGE);
    }
    let is_plain = list == 0u && kind == WALKS_ALL;
    let is_short = goes_short && is_plain && distance(p, short_at) <= short_reach;
    let records = makes_short && is_plain;
    var next_short = 0u;
    var softest = 0.0;
    if records {
        short_count = 0u;
        short_at = p;
    }
    loop {
        var i = 0u;
        if list != 0u {
            if listed >= count || !spend() {
                break;
            }
            i = u32(head_data[list + listed]);
            listed++;
        } else if is_short {
            if next_short >= short_count || !spend() {
                break;
            }
            i = short_list[next_short];
            next_short++;
        } else {
            // The next segment that is marked.
            while bits == 0u && (word + 1u) * 32u < count && spend() {
                word++;
                bits = 0xffffffffu;
                if cell != 0u {
                    bits = map[cell + CELL_MASKS + word];
                }
            }
            i = word * 32u + countTrailingZeros(bits);
            if bits == 0u || i >= count || !spend() {
                break;
            }
            bits &= bits - 1u;
        }
        if kind != WALKS_ALL && (segments[i].strand == 0u) == only_muscles {
            continue;
        }
        var is_listed = false;
        if segments[i].fold_height > 0.0 {
            let line = segments[i].fold_along;
            let from_center = p - segments[i].fold_center;
            let on_line = clamp(dot(from_center, line) / max(dot(line, line), 1e-20), -1.0, 1.0);
            let from_fold = from_center - line * on_line;
            let radius = segments[i].fold_radius;
            let away = length(from_fold);
            if records && away < radius + short_reach {
                is_listed = true;
                add_short(i, -1e30);
            }
            if away < radius {
                let near = 1.0 - away * away / (radius * radius);
                let across = dot(from_fold, segments[i].fold_normal) / segments[i].fold_width;
                let q = across * across;
                let profile = 2.0137 * (0.3 + q) * exp(-q);
                let pushed = segments[i].fold_height * profile * near * near;
                if segments[i].is_contact != 0u {
                    // Those that share a crease do not pile up.
                    pressed += pushed * pushed * pushed * pushed;
                    let sharp = segments[i].fold_slope;
                    contact_slope += sharp * sharp * sharp * sharp;
                } else {
                    relief += pushed;
                    steepest += segments[i].fold_slope;
                }
            } else {
                horizon = min(horizon, away - radius);
                let high = segments[i].fold_height;
                if segments[i].is_contact != 0u {
                    contact_height += high * high * high * high;
                } else {
                    height += high;
                }
            }
        }
        if segments[i].is_contact != 0u {
            continue;
        }
        if segments[i].group != group && !only_muscles {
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
        // Too far beyond the flesh so far to change the blend.
        let beyond = min(d + softness, nearest_group + 2.0 * softness);
        if length(p - segments[i].center) - segments[i].reach >= beyond + select(0.0, 2.0 * short_reach, records) {
            continue;
        }
        var ball = 1e6;
        if strand == 0u {
            ball = start_ball(i, p);
        }
        let away = segment_distance(i, p);
        if records && !is_listed {
            add_short(i, away);
            softest = max(softest, softness);
        }
        d = min(d, smooth_min(under, away, softness, ball, segments[i].seam));
    }
    d = min(d, nearest_group);
    if records {
        end_short(d, softest);
    }
    return Walked(
        d,
        relief,
        sqrt(sqrt(pressed)),
        height + sqrt(sqrt(contact_height)),
        steepest + sqrt(sqrt(contact_slope)),
        horizon,
    );
}

// Skin that bends as one piece. See one_skin.rs in the kernel for all of this.
const HOLD_SIZE = 29u;
const HOLD_STARTS = 5u;
const HOLD_STEPS = 24;
const HOLDERS = 4;
const HOLD_GOOD = 0.5;
const HOLD_EASE = 1e-3;
const HOLD_STRIDE = 0.6;
const HOLD_EXACT = 4e-4;
const HOLD_LOST = 0.02;
const HOLD_PROBE = 0.02;
const HOLD_CORE = vec2f(0.9, 0.42);
const HOLD_WEAK = 6.0;
const HOLD_NEAR = 2.2;
// A number that is wrong should not keep the card busy.
const MOST_HOLDS = 1024u;
const NO_HOLD = 0xffffffffu;
const NEAR_STEPS = 8;
// Whether to go looking for the skin where the map has no page about it. That takes long, so
// it is not for images.
const FINDS_ALL = true;
// Whether there can be such skin. Without it, everything else is quicker.
const CAN_BEND: bool = true;

fn head_four(at: u32) -> vec4f {
    return vec4f(head_vector(at), head_data[at + 3u]);
}

fn hold_at(hold: u32) -> u32 {
    return u32(head_data[7]) + 4u + hold * HOLD_SIZE;
}

fn hold_thick(hold: u32) -> f32 {
    return head_data[hold_at(hold) + 7u];
}

fn from_line(start: vec3f, axis: vec3f, long: f32, p: vec3f) -> f32 {
    let offset = p - start;
    return length(offset - axis * clamp(dot(offset, axis), 0.0, long));
}

fn hold_away_now(hold: u32, p: vec3f) -> f32 {
    let at = hold_at(hold);
    return from_line(head_vector(at + 8u), head_vector(at + 12u), head_data[at + 11u], p);
}

fn hold_loose(hold: u32, q: vec3f) -> f32 {
    let at = hold_at(hold);
    let start = head_four(at);
    let axis = head_four(at + 4u);
    let inset = min(HOLD_CORE.x * axis.w, HOLD_CORE.y * start.w);
    let away = from_line(start.xyz + axis.xyz * inset, axis.xyz, start.w - 2.0 * inset, q) / axis.w;
    return away * away;
}

// Turns `v` by a quaternion.
fn rotated(turn: vec4f, v: vec3f) -> vec3f {
    let t = 2.0 * cross(turn.xyz, v);
    return v + turn.w * t + cross(turn.xyz, t);
}

fn unspun(turn: vec4f, v: vec3f) -> vec3f {
    return rotated(vec4f(-turn.xyz, turn.w), v);
}

// Whether all bones that `hold_carry` found last move as one.
var<private> is_stiff: bool = false;

fn hold_carry(hold: u32, q: vec3f) -> vec3f {
    let own = hold_at(hold);
    let own_turn = head_four(own + 16u);
    let first = u32(head_data[own + 24u]);
    let count = min(u32(head_data[own + 25u]), MOST_HOLDS);
    var tightest = 1e12;
    for (var i = 0u; i < count && spend(); i++) {
        tightest = min(tightest, hold_loose(u32(head_data[first + i]), q));
    }
    var turn = vec4f(0.0);
    var shift = vec4f(0.0);
    var longer = vec3f(0.0);
    var total = 0.0;
    var kin = -1.0;
    is_stiff = true;
    for (var i = 0u; i < count && spend(); i++) {
        let bone = u32(head_data[first + i]);
        let loose = hold_loose(bone, q) - tightest;
        if loose > HOLD_WEAK {
            continue;
        }
        let at = hold_at(bone);
        let weight = exp(-loose) - exp(-HOLD_WEAK);
        let own_kin = head_data[at + 26u];
        is_stiff = is_stiff && (kin < 0.0 || kin == own_kin);
        kin = own_kin;
        let bone_turn = head_four(at + 16u);
        let share = select(weight, -weight, dot(bone_turn, own_turn) < 0.0);
        turn += bone_turn * share;
        shift += head_four(at + 20u) * share;
        let start = head_four(at);
        let along = clamp(dot(q - start.xyz, head_vector(at + 4u)), 0.0, start.w);
        let more = head_data[at + 11u] / max(start.w, 1e-6) - 1.0;
        longer += head_vector(at + 12u) * (along * more * weight);
        total += weight;
    }
    let long = max(length(turn), 1e-6);
    turn /= long;
    shift /= long;
    // The first three of `shift` times the opposite of `turn`.
    let away = 2.0 * (shift.xyz * turn.w - turn.xyz * shift.w - cross(shift.xyz, turn.xyz));
    return rotated(turn, q) + away + longer / max(total, 1e-6);
}

fn within(v: vec3f, most: f32) -> vec3f {
    let long = length(v);
    return select(v, v * (most / long), long > most);
}

fn inverted(m: mat3x3f) -> mat3x3f {
    let rows = mat3x3f(cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1]));
    return transpose(rows) * (1.0 / dot(m[2], rows[2]));
}

fn is_around(hold: u32, other: u32) -> bool {
    let at = hold_at(hold);
    let first = u32(head_data[at + 24u]);
    let count = min(u32(head_data[at + 25u]), MOST_HOLDS);
    var is_there = false;
    for (var i = 0u; i < count && spend(); i++) {
        is_there = is_there || u32(head_data[first + i]) == other;
    }
    return is_there;
}

// The flesh of the bones at a place of the resting body that a bone holds.
fn resting_flesh(hold: u32, q: vec3f) -> f32 {
    let own = hold_at(hold);
    let walked = walk(q, 1e6, 0u, u32(head_data[own + 28u]), u32(head_data[own + 27u]), WALKS_ALL);
    let heads = u32(head_data[u32(head_data[7]) + 1u]);
    let melted = with_heads(q, Pulled(q, 1.0, 1e6, 0u, q, q), walked.distance, 1.0, u32(head_data[0]), heads);
    return melted.distance - walked.relief - walked.pressed;
}

// What `skin_back` waits for from `hold_carry`.
const BACK_NEXT = 0u;
const BACK_BEGIN = 1u;
const BACK_STEP = 2u;
const BACK_PULL = 3u;
const BACK_ASIDE = 4u;
// What it measures for how the body is pulled there.
const PULL_TO_STEP = 0u;
const PULL_AT_END = 1u;
const PULL_ASIDE = 2u;
// Far more than it takes.
const BACK_MOST = 1500;

// What `skin_back` found last: the bone that holds the place, and how much room the skin has
// there, or 0 where there is nothing.
var<private> back_hold: u32 = 0u;
var<private> back_room: f32 = 0.0;

// Where a point was on the resting body, and how far it is from the flesh of the bones.
//
// In the kernel this is `back`, `settle`, `follow`, `pull` and `unfolded`. Here they are all
// one loop that looks at one place each time round, as graphics cards copy each function to
// wherever it is called from, and would choke on hundreds of copies of `hold_carry`.
fn skin_back(p: vec3f, places_only: bool) -> vec4f {
    let count = min(u32(head_data[u32(head_data[7])]), MOST_HOLDS);
    var starts: array<u32, HOLD_STARTS>;
    var near: array<f32, HOLD_STARTS>;
    var before: array<vec3f, HOLD_STARTS>;
    for (var k = 0u; k < HOLD_STARTS; k++) {
        starts[k] = NO_HOLD;
        near[k] = 1e12;
        before[k] = vec3f(1e6);
    }
    for (var i = 0u; i < count && spend(); i++) {
        let away = hold_away_now(i, p) / hold_thick(i);
        if away >= near[HOLD_STARTS - 1u] {
            continue;
        }
        var place = HOLD_STARTS - 1u;
        for (var k = 0u; k < HOLD_STARTS; k++) {
            let other = starts[k];
            if other == NO_HOLD {
                break;
            }
            if head_data[hold_at(other) + 26u] == head_data[hold_at(i) + 26u] && is_around(i, other) {
                place = k;
                break;
            }
        }
        if near[place] <= away {
            continue;
        }
        for (; place > 0u; place--) {
            if near[place - 1u] <= away {
                break;
            }
            starts[place] = starts[place - 1u];
            near[place] = near[place - 1u];
        }
        starts[place] = i;
        near[place] = away;
    }

    var nearest = vec4f(p, 1e6);
    var k = 0u;
    var hold = 0u;
    var phase = BACK_NEXT;
    // Where it looks next.
    var x = p;
    var q = p;
    var off = vec3f(0.0);
    var far_off = 0.0;
    var back = mat3x3f();
    var is_fresh = false;
    var stride = 1.0;
    var step = vec3f(0.0);
    var steps = 0;
    var holders = 0;
    // The measure of how the body is pulled at `spot`, which is at `here` now.
    var pull = mat3x3f();
    var pulls = 0u;
    var why = 0u;
    var spot = p;
    var here = p;
    // The place inside of a fold, while it looks for the one outside.
    var is_second = false;
    var first_hold = 0u;
    var first_place = p;
    var first_off = 0.0;
    var first_room = 0.0;
    var flat_way = vec3f(0.0);
    for (var round = 0; round < BACK_MOST && spend(); round++) {
        if phase == BACK_NEXT {
            if k >= HOLD_STARTS {
                break;
            }
            hold = starts[k];
            if hold == NO_HOLD || (k > 0u && near[k] > HOLD_NEAR) {
                break;
            }
            let at = hold_at(hold);
            q = unspun(head_four(at + 16u), p - head_vector(at + 8u)) + head_vector(at);
            x = q;
            holders = 0;
            is_second = false;
            phase = BACK_BEGIN;
        }
        let there = hold_carry(hold, x);
        let thick = hold_thick(hold);
        let probe = HOLD_PROBE * thick;
        var is_stepping = false;
        var is_pulling = false;
        var is_over = false;
        var room = 0.0;
        if phase == BACK_BEGIN {
            let turn = head_four(hold_at(hold) + 16u);
            back = mat3x3f(
                unspun(turn, vec3f(1.0, 0.0, 0.0)),
                unspun(turn, vec3f(0.0, 1.0, 0.0)),
                unspun(turn, vec3f(0.0, 0.0, 1.0)),
            );
            off = there - p;
            is_fresh = false;
            stride = 1.0;
            steps = 0;
            is_stepping = true;
        } else if phase == BACK_STEP {
            let next = there - p;
            let gain = length(next) / length(off);
            steps++;
            if gain < 1.0 {
                let turned = back * (next - off);
                let along = dot(step, turned);
                q += step;
                off = next;
                stride = 1.0;
                if gain < HOLD_GOOD {
                    if abs(along) > 1e-12 {
                        let row = transpose(back) * step;
                        let column = (step - turned) / along;
                        back += mat3x3f(column * row.x, column * row.y, column * row.z);
                    }
                    is_fresh = false;
                    is_stepping = true;
                }
            } else if is_fresh {
                stride *= 0.4;
                is_stepping = true;
            }
            if !is_stepping {
                why = PULL_TO_STEP;
                spot = q;
                here = off + p;
                is_pulling = true;
            }
        } else if phase == BACK_ASIDE {
            why = PULL_ASIDE;
            here = there;
            is_pulling = true;
        } else {
            // Not by number, because NVIDIA cards lose what a loop writes to a vector that way.
            let pulled = (there - here) / probe;
            pull = mat3x3f(
                select(pull[0], pulled, pulls == 0u),
                select(pull[1], pulled, pulls == 1u),
                select(pull[2], pulled, pulls == 2u),
            );
            pulls++;
            if pulls < 3u {
                x = spot + probe * vec3f(vec3u(pulls) == vec3u(0u, 1u, 2u));
                continue;
            }
            if why == PULL_TO_STEP {
                let across = transpose(pull);
                var eased = across * pull;
                eased[0].x += HOLD_EASE;
                eased[1].y += HOLD_EASE;
                eased[2].z += HOLD_EASE;
                back = inverted(eased) * across;
                is_fresh = true;
                stride = 1.0;
                is_stepping = true;
            } else if why == PULL_ASIDE {
                let more = determinant(pull) - first_room;
                if abs(more) > 1e-20 {
                    let away = -2.0 * first_room * probe / more;
                    q += flat_way * clamp(away, -2.0 * thick, 2.0 * thick);
                }
                x = q;
                is_second = true;
                holders = 0;
                phase = BACK_BEGIN;
                continue;
            } else {
                room = determinant(pull);
                let is_there = far_off <= HOLD_LOST * thick;
                is_over = true;
                if is_second {
                    if !is_there || room <= 0.0 {
                        hold = first_hold;
                        q = first_place;
                        far_off = first_off;
                        room = first_room;
                    }
                } else if is_there && room <= 0.0 {
                    let rows = transpose(mat3x3f(
                        cross(pull[1], pull[2]),
                        cross(pull[2], pull[0]),
                        cross(pull[0], pull[1]),
                    ));
                    // The way in which the body is pressed flat.
                    flat_way = select(rows[2], rows[1], length(rows[1]) > length(rows[2]));
                    flat_way = select(flat_way, rows[0], length(rows[0]) > length(flat_way));
                    let long = length(flat_way);
                    if long > 1e-20 {
                        flat_way /= long;
                        first_hold = hold;
                        first_place = q;
                        first_off = far_off;
                        first_room = room;
                        spot = q + flat_way * probe;
                        x = spot;
                        phase = BACK_ASIDE;
                        continue;
                    }
                }
            }
        }

        if is_stepping {
            if length(off) >= HOLD_EXACT * thick && steps < HOLD_STEPS {
                step = within(back * off * -stride, HOLD_STRIDE * thick);
                x = q + step;
                phase = BACK_STEP;
                continue;
            }
            far_off = length(off);
            if far_off < HOLD_EXACT * thick {
                // What is left of the way costs nothing more, and the shading would show it.
                q -= back * off;
            }
            if holders < HOLDERS {
                var holder = 0u;
                var least = 1e12;
                for (var i = 0u; i < count && spend(); i++) {
                    let loose = hold_loose(i, q);
                    if loose < least {
                        least = loose;
                        holder = i;
                    }
                }
                if holder != hold {
                    hold = holder;
                    holders++;
                    x = q;
                    phase = BACK_BEGIN;
                    continue;
                }
            } else {
                far_off = max(far_off, 2.0 * HOLD_LOST * thick);
            }
            if !is_second {
                var is_known = false;
                for (var i = 0u; i < k; i++) {
                    is_known = is_known || distance(before[i], q) < 2.0 * HOLD_EXACT * thick;
                }
                if is_known {
                    k++;
                    phase = BACK_NEXT;
                    continue;
                }
                before[k] = q;
            }
            if is_stiff && !is_second {
                // Nothing is pulled there.
                room = 1.0;
                is_over = true;
            } else {
                why = PULL_AT_END;
                spot = q;
                here = off + p;
                is_pulling = true;
            }
        }
        if is_pulling {
            pulls = 0u;
            x = spot;
            x.x += probe;
            phase = BACK_PULL;
            continue;
        }
        if is_over {
            var flesh = 0.0;
            // With nothing to compare it to, only the place counts for a page.
            if !places_only || k > 0u || (starts[1] != NO_HOLD && near[1] <= HOLD_NEAR) {
                flesh = resting_flesh(hold, q);
            }
            let own = hold_thick(hold);
            var away = max(flesh, -0.5 * own * room * room);
            if far_off > HOLD_LOST * own || room <= 0.0 {
                away = max(flesh, 0.0) + far_off;
            }
            if away < nearest.w {
                nearest = vec4f(q, away);
                back_hold = hold;
                back_room = select(max(room, 0.0), 0.0, far_off > HOLD_LOST * own);
            }
            k++;
            phase = BACK_NEXT;
        }
    }
    return nearest;
}

fn is_one_skin() -> bool {
    return CAN_BEND && head_data[7] > 0.0;
}

// Where the place at hand was on the resting body, once `one_skin` has been there, and 0 if
// it was too far off to tell.
var<private> skin_place: vec4f = vec4f(0.0);

// Whether `one_skin` only knows how far it is at least.
var<private> is_least: bool = false;

// If there is no skin of its own in the cell, what `one_skin` said instead. It can be small
// without any skin close by, so a ray must not stop there.
var<private> skin_guess: f32 = 0.0;

// For distances that are only looked at from afar, about the right place will do.
var<private> near_is_enough: bool = false;

// The same as `skin_back`, starting from what that found close by, which `map_warps` in
// mapping.wgsl left on a page of the map. Where the skin folds there can be two places.
fn skin_near(posed: vec3f, p: vec3f, page: u32) -> vec4f {
    let edge = map_number(MAP_EDGE);
    let size = vec3f(vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]));
    let spot = (posed - map_low()) / edge;
    let cell = clamp(floor(spot), vec3f(0.0), size - 1.0);
    let spacing = edge / f32(CELL_WARPS - 1u);
    let at = clamp(spot - cell, vec3f(0.0), vec3f(1.0)) * f32(CELL_WARPS - 1u);
    let base = min(floor(at), vec3f(f32(CELL_WARPS - 2u)));
    let share = at - base;
    let first = vec3u(base + round(share));
    let corner = map_low() + cell * edge;

    var holds: array<u32, 2>;
    var places: array<vec3f, 2>;
    var rooms = vec2f(0.0);
    var total = vec2f(1e-6);
    let start = warp_at(page, first);
    holds[0] = start.hold;
    let turn = head_four(hold_at(start.hold) + 16u);
    places[0] = start.place + unspun(turn, posed - corner - vec3f(first) * spacing);
    holds[1] = start.hold;
    places[1] = places[0];
    var most = 0.5 * spacing;
    for (var i = 0u; i < 8u; i++) {
        let step = (vec3u(i) >> vec3u(0u, 1u, 2u)) & vec3u(1u);
        let id = vec3u(base) + step;
        let other = warp_at(page, id);
        let here = other.place + unspun(turn, posed - corner - vec3f(id) * spacing);
        let weights = mix(1.0 - share, share, vec3f(step));
        let weight = weights.x * weights.y * weights.z;
        let away = distance(here, places[0]);
        if away <= 0.5 * spacing {
            rooms.x += other.room * weight;
            total.x += weight;
        } else {
            rooms.y += other.room * weight;
            total.y += weight;
        }
        // A corner without any room was lost, and where it ended up is no other side of a fold.
        if away > most && other.room > 0.0 {
            most = away;
            holds[1] = other.hold;
            let own = head_four(hold_at(other.hold) + 16u);
            places[1] = other.place + unspun(own, posed - corner - vec3f(id) * spacing);
        }
    }
    rooms = select(rooms / total, vec2f(start.room), total < vec2f(1e-5));
    let count = select(1u, 2u, most > 0.5 * spacing);

    var nearest = vec4f(places[0], 1e6);
    for (var i = 0u; i < count && spend(); i++) {
        let hold = holds[i];
        let thick = hold_thick(hold);
        let own = head_four(hold_at(hold) + 16u);
        var q = places[i];
        var off = hold_carry(hold, q) - p;
        var back = mat3x3f(
            unspun(own, vec3f(1.0, 0.0, 0.0)),
            unspun(own, vec3f(0.0, 1.0, 0.0)),
            unspun(own, vec3f(0.0, 0.0, 1.0)),
        );
        for (var round = 0; round < NEAR_STEPS; round++) {
            if near_is_enough || length(off) < HOLD_EXACT * thick {
                break;
            }
            let step = within(back * off * -1.0, 2.0 * spacing);
            let next = hold_carry(hold, q + step) - p;
            let turned = back * (next - off);
            let along = dot(step, turned);
            if abs(along) > 1e-12 {
                let row = transpose(back) * step;
                let column = (step - turned) / along;
                back += mat3x3f(column * row.x, column * row.y, column * row.z);
            }
            if length(next) < length(off) {
                q += step;
                off = next;
            }
        }
        let far_off = select(length(off), 0.0, near_is_enough);
        if far_off < HOLD_EXACT * thick {
            q -= back * off;
        }
        let flesh = resting_flesh(hold, q);
        var away = max(flesh, -0.5 * thick * rooms[i] * rooms[i]);
        if far_off > HOLD_LOST * thick || rooms[i] <= 0.0 {
            away = max(flesh, 0.0) + far_off;
        }
        if away < nearest.w {
            nearest = vec4f(q, away);
        }
    }
    return nearest;
}

struct Warp {
    place: vec3f,
    hold: u32,
    room: f32,
}

fn warp_at(page: u32, id: vec3u) -> Warp {
    let at = page + 4u * (id.x + CELL_WARPS * (id.y + CELL_WARPS * id.z));
    let last = map[at + 3u];
    return Warp(
        vec3f(map_number(at), map_number(at + 1u), map_number(at + 2u)),
        last & 0xffffu,
        f32(last >> 16u) / WARP_ROOM,
    );
}

// The same as `INSIDE` and `CREASE_REACH`, and how many numbers a crook takes.
const CREASE_INSIDE = vec2f(-0.2, 0.5);
const CREASE_REACH = 12.0;
const CROOK_SIZE = 8u;

// How much each bone keeps its own flesh, from 0 to 1, because a point is on the inside of a bent
// joint. See `Crook` in the kernel. The most of that up to `around` away, or somewhat more.
fn skin_crease(p: vec3f, around: f32) -> f32 {
    let at = u32(head_data[7]);
    let first = hold_at(u32(head_data[at]));
    let count = min(u32(head_data[at + 3u]), 2u * MOST_HOLDS);
    var most = 0.0;
    for (var i = 0u; i < count && spend(); i++) {
        let crook = head_four(first + i * CROOK_SIZE);
        let way = head_four(first + i * CROOK_SIZE + 4u);
        let off = (p - crook.xyz) / crook.w;
        let more = around / crook.w;
        let far = max(length(off) - more, 0.0) / CREASE_REACH;
        let fade = max(1.0 - far * far, 0.0);
        let inside = smoothstep(CREASE_INSIDE.x, CREASE_INSIDE.y, dot(off, way.xyz) + more);
        most = max(most, way.w * inside * fade * (2.0 - fade));
    }
    return most;
}

// There, clay stays more and more with the nearest bone.
fn crease_place(p: vec3f, crease: f32) {
    let count = min(u32(head_data[u32(head_data[7])]), MOST_HOLDS);
    var nearest = 1e12;
    var hold = 0u;
    for (var i = 0u; i < count && spend(); i++) {
        let away = hold_away_now(i, p) / hold_thick(i);
        if away < nearest {
            nearest = away;
            hold = i;
        }
    }
    if skin_place.w > 0.0 || crease >= 1.0 {
        let at = hold_at(hold);
        let stiff = unspun(head_four(at + 16u), p - head_vector(at + 8u)) + head_vector(at);
        skin_place = vec4f(mix(skin_place.xyz, stiff, crease), 1.0);
    }
}

// Distance to the flesh of the bones that bend as one piece, at the skin that comes from `p`.
// `cell` is that of where it is now, as for `flesh_in`.
fn one_skin(posed: vec3f, p: vec3f, cell: u32) -> f32 {
    var page = 0u;
    if cell != 0u {
        page = map[cell + CELL_NEAR] / CELL_PAGE;
    }
    var least = 1e6;
    skin_place = vec4f(0.0);
    is_least = false;
    skin_guess = 0.0;
    if page > 0u {
        let back = skin_near(posed, p, page);
        skin_place = vec4f(back.xyz, 1.0);
        least = back.w;
    } else if FINDS_ALL {
        let at = u32(head_data[7]);
        let count = min(u32(head_data[at]), MOST_HOLDS);
        for (var i = 0u; i < count && spend(); i++) {
            least = min(least, hold_away_now(i, p) - head_data[hold_at(i) + 15u]);
        }
        var far = head_data[at + 2u];
        if is_mapping {
            // Cells have to know for sure whether there is skin in them.
            far = max(far, 1.1 * map_number(MAP_EDGE));
        }
        let is_far = least > far;
        is_least = is_far;
        var needed = 0.0;
        if (clay_data[CLAY_STATE] & 3u) != 0u {
            // Clay stands out from it, and the grid is looked at a brick ahead.
            needed = clay_number(CLAY_REACH) + 8.0 * clay_number(CLAY_VOXEL);
        }
        if !is_far || least <= needed {
            let back = skin_back(p, false);
            skin_place = vec4f(back.xyz, 1.0);
            if !is_far {
                least = back.w;
            }
        }
    } else if cell != 0u {
        // There is no skin in the cell, so it is enough to know how far it is at least.
        let edge = map_number(MAP_EDGE);
        let spot = (posed - map_low()) / edge;
        let away = distance(spot, floor(spot) + 0.5) * edge * map_number(cell + CELL_STEEP);
        let middle = map_number(cell + CELL_DISTANCE);
        least = select(middle + away, max(middle - away, 0.1 * edge), middle > 0.0);
        if middle == CELL_FAR {
            let room = map_number(cell + CELL_ROOM);
            // Bones with rough skin leave little room, but the skin is over a cell away.
            let clear = select(room, max(room, edge), room > 0.0);
            least = clear - distance(spot, floor(spot) + 0.5) * edge;
            if room > 0.0 {
                least = max(least, 0.1 * edge);
            }
        }
        skin_guess = max(least, 0.0);
    }
    return least;
}

// The blended bones, what their folds push out, and plates, without scars. `slope` is that
// of the bones. Folds are steeper, but only slow a ray that is inside one.
fn flesh_near(p: vec3f, slope: f32) -> Flesh {
    return flesh_in(p, slope, cell_at(p).at);
}

// The same, where only the parts can matter that are marked in the cell whose words start at
// `cell`. All of them can if that is 0.
fn flesh_in(posed: vec3f, slope: f32, posed_cell: u32) -> Flesh {
    // Where the skin comes from, and what can matter there.
    let pulled = skin_source(posed);
    let p = pulled.at;
    let steep = drift_steep_from(posed);
    var cell = posed_cell;
    if pulled.stretch != 1.0 && cell != 0u {
        // Cells go by where skin is now. Which one has the marks for a place that skin came
        // from is not known.
        cell = select(cell_elsewhere(p), 0u, has_drift());
    }
    let web_count = sizes.webs;
    var start = 1e6;
    var crease = 0.0;
    var kind = WALKS_ALL;
    if is_one_skin() {
        kind = WALKS_MUSCLES;
        start = one_skin(posed, p, posed_cell);
        crease = skin_crease(p, 0.0);
        if crease > 0.0 {
            kind = WALKS_BONES;
            crease_place(p, crease);
        }
    }
    if makes_short && (pulled.stretch != 1.0 || has_drift() || is_one_skin()) {
        makes_short = false;
        short_at = vec3f(1e30);
    }
    var walked: Walked;
    // On the inside of a bend first the bones, and then the muscles on them. In one place, as
    // graphics cards copy a function to wherever it is called from.
    for (var i = 0; i < 2; i++) {
        walked = walk(p, select(start, 1e6, kind == WALKS_BONES), cell, sizes.segments, 0u, kind);
        if kind != WALKS_BONES {
            break;
        }
        start = mix(start, walked.distance, crease);
        kind = WALKS_MUSCLES;
    }
    var d = walked.distance;
    var steepest = slope + walked.slope * steep;
    for (var i = 0u; i < web_count && spend(); i++) {
        // Further away than this it does not reach past the flesh.
        let away = (distance(p, webs[i].center) - webs[i].radius) / webs[i].steep;
        if away < d + webs[i].softness {
            d = min(d, web_distance(i, p));
        }
    }
    let melted = with_heads(posed, pulled, d, steepest, 0u, sizes.heads);
    d = melted.distance - walked.relief - walked.pressed;
    steepest = melted.slope;
    // A fold cannot matter before the bones are closer than it is high.
    var horizon_from_here =
        max((walked.horizon + 1e-4) / steep, (d - walked.height) / steepest);
    // Plates stay where they are.
    var layers = plated(posed, d, steepest, posed_cell);
    if melted.hard < layers.hard {
        layers.hard = melted.hard;
        layers.plate = NO_PLATE;
    }
    horizon_from_here = min(horizon_from_here, min(melted.horizon, layers.clear));
    if head_data[1] > 0.0 {
        // Lids stay on their eyes, except for what pulls at them.
        let eyed = with_eyes(posed + (p - undrifted(posed)), layers.skin);
        layers.skin = eyed.skin;
        var ball = eyed.ball;
        if pulled.stretch != 1.0 {
            ball = with_eyes(posed, 1e6).ball;
        }
        is_ball = ball <= layers.hard;
        layers.hard = min(layers.hard, ball);
        layers.slope = max(layers.slope, head_data[6]);
    }
    if (sizes.clay & 3u) != 0u {
        var most = clay_number(CLAY_REACH);
        if cell != 0u {
            most = min(most, map_number(cell + CELL_CLAY));
        }
        let coated = clay_coat(p, layers.skin, layers.slope, most);
        let lids = posed + (p - undrifted(posed));
        layers.skin = reopened(lids, coated.distance, layers.skin - coated.distance);
        layers.slope += (coated.slope - layers.slope) * steep;
        horizon_from_here = min(horizon_from_here, coated.clear / steep);
    }
    if sizes.hide != 0u {
        let high = hide_number(8u);
        // Further out it does not matter which piece is near. All points that a normal is
        // measured from have to be on the same side of that, or it comes out bent.
        if layers.skin > 2.0 * high && clay_step <= 0.0 {
            horizon_from_here = min(horizon_from_here, (layers.skin - high) / layers.slope);
            layers.skin -= high;
        } else {
            layers.skin -= worn_at(p).height;
            layers.slope += hide_number(9u) * steep;
        }
    }
    let nearest = min(layers.skin, layers.hard);
    return Flesh(
        nearest,
        layers.skin,
        layers.hard,
        layers.raw,
        layers.torn,
        layers.slope * pulled.stretch,
        min(horizon_from_here / pulled.stretch, pulled.horizon / steep),
        layers.plate,
    );
}

fn flesh_distance(p: vec3f) -> f32 {
    return flesh_near(p, 1.0).distance;
}

struct Scarring {
    raised: f32,
    carved: f32,
    // The same as shares of a full scar, for color.
    swelling: f32,
    wound: f32,
    // How deep plates are cut, which do not swell.
    gouged: f32,
}

// The most links that a chunk has. The same as `CHUNK` in scar.rs.
const CHUNK_LINKS = 8u;

fn scarring(p: vec3f) -> Scarring {
    var most = Scarring(0.0, 0.0, 0.0, 0.0, 0.0);
    if sizes.scar_points < 2u {
        return most;
    }
    for (var i = 0u; i < sizes.scar_chunks && spend(); i++) {
        let chunk = scar_chunks[i];
        if distance(p, chunk.center) >= chunk.radius {
            continue;
        }
        // Counting to a fixed number, because some scars sent CPU Vulkan round and round
        // forever when this went by the chunk alone.
        for (var link = 0u; link < CHUNK_LINKS; link++) {
            if link >= chunk.links {
                break;
            }
            let j = chunk.first + link;
            let a = scar_points[j];
            let b = scar_points[j + 1u];
            let along = b.xyz - a.xyz;
            let from_a = p - a.xyz;
            let t = clamp(dot(from_a, along) / dot(along, along), 0.0, 1.0);
            let width = mix(a.w, b.w, t);
            let away = length(from_a - along * t) / width;
            if away < 2.0 && chunk.on_plate != 0u {
                most.gouged = max(most.gouged, width * 0.31 * exp(-away * away * 4.0));
            } else if away < 2.0 {
                let ring = away / 1.25;
                let ring2 = ring * ring;
                let swelling = exp(-ring2 * ring2 * ring2);
                let wound = exp(-away * away * 4.0);
                most.raised = max(most.raised, width * 0.2 * swelling);
                most.carved = max(most.carved, width * 0.62 * wound);
                most.swelling = max(most.swelling, swelling);
                most.wound = max(most.wound, wound);
            }
        }
    }
    return most;
}

// How many there are of each. CPU Vulkan crashes when it meets a buffer for the first time
// inside a loop, so every entry point has to call `count_all` before anything else.
struct Sizes {
    segments: u32,
    webs: u32,
    plates: u32,
    corners: u32,
    scar_points: u32,
    scar_chunks: u32,
    heads: u32,
    // Not sizes: whether there is any clay and hide.
    clay: u32,
    hide: u32,
    // How many words of the map have a bit for each segment.
    map: u32,
}
var<private> sizes: Sizes;

fn count_all() {
    sizes = Sizes(
        // Bones at rest come after these.
        u32(head_data[8]),
        arrayLength(&webs),
        arrayLength(&plates),
        arrayLength(&corners),
        arrayLength(&scar_points),
        arrayLength(&scar_chunks),
        u32(head_data[0]),
        clay_data[CLAY_STATE],
        hide_data[0],
        map[MAP_SEGMENT_WORDS],
    );
}

// The scars at a point of the skin, which go along when that is pulled, and those on plates.
fn skin_scarring(p: vec3f) -> Scarring {
    var scar = scarring(p);
    if head_data[4] > 0.0 || has_drift() {
        let source = skin_source(p).at;
        if any(source != p) {
            let gouged = scar.gouged;
            scar = scarring(source);
            scar.gouged = gouged;
        }
    }
    return scar;
}

fn field_distance(p: vec3f) -> f32 {
    let scar = skin_scarring(p);
    let flesh = flesh_near(p, 1.0);
    return min(flesh.skin - (scar.raised - scar.carved), flesh.hard + scar.gouged);
}
