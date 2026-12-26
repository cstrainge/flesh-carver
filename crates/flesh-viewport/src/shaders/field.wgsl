// GPU mirror of flesh-kernel's Field. tests/parity.rs checks that the two agree,
// so change them together.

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
    // The piece of the bone that counts, from 0 to 1.
    span: vec2f,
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
    // 1 for a tube along the points, 0 for a sheet inside them.
    is_rod: u32,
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
// Without plates there is one unused corner and one unused plate.
@group(0) @binding(6) var<storage, read> corners: array<vec4f>;

// Without webs there is one that is infinitely far away.
@group(0) @binding(7) var<storage, read> webs: array<Web>;

// Segments to look at, one bit each. Any past the last bit always count. A ray
// only has to look at those that it passes close to.
const MASK_WORDS = 8u;
var<private> nearby: array<u32, MASK_WORDS> =
    array<u32, MASK_WORDS>(
        0xffffffffu, 0xffffffffu, 0xffffffffu, 0xffffffffu,
        0xffffffffu, 0xffffffffu, 0xffffffffu, 0xffffffffu,
    );

// The same for plates.
const PLATE_WORDS = 2u;
var<private> plates_nearby: array<u32, PLATE_WORDS> =
    array<u32, PLATE_WORDS>(0xffffffffu, 0xffffffffu);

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

// Distance to the ball of flesh that the segment starts from.
fn start_ball(index: u32, p: vec3f) -> f32 {
    let s = &segments[index];
    let q = in_frame(index, p);
    let away = length(q);
    let n = select(vec3f(0.0, 0.0, 1.0), q / max(away, 1e-20), away > 0.0);
    return away - (*s).radii.x * section_reach((*s).section0, n);
}

fn segment_distance(index: u32, p: vec3f) -> f32 {
    return segment_within(index, p, segments[index].span);
}

// Distance to the piece of a segment between two places along the bone.
fn segment_within(index: u32, p: vec3f, span: vec2f) -> f32 {
    let s = &segments[index];
    let q = in_frame(index, p);
    let t = clamp((q.y + length(q.xz) * (*s).lean) * (*s).inv_length, span.x, span.y);
    let from_bone = vec3f(q.x, q.y - t * (*s).length, q.z);
    let away = length(from_bone);
    let n = select(vec3f(0.0, 0.0, 1.0), from_bone / max(away, 1e-20), away > 0.0);
    let section = mix((*s).section0, (*s).section1, t * t * (3.0 - 2.0 * t));
    let curve = t * (1.0 - t) * ((*s).bend.x * (1.0 - t) - (*s).bend.y * t);
    let hump = 4.0 * t * (1.0 - t);
    return away - (mix((*s).radii.x, (*s).radii.y, t) + curve + (*s).swell * hump * hump) * section_reach(section, n);
}

// Mostly fills the crook between the shapes. `ball` is the joint they share.
fn smooth_min(a: f32, b: f32, softness: f32, ball: f32) -> f32 {
    let past_a = max(ball - a, 0.0);
    let past_b = max(ball - b, 0.0);
    let crook = 2.0 * past_a * past_b / max(past_a + past_b, 1e-20);
    let reach = softness * sqrt((crook + 0.02 * softness) / max(crook + 0.5 * softness, 1e-20));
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

// Distance to the hard surface of a plate, without the skin. `q` is in its frame.
fn plate_distance(index: u32, q: vec3f) -> f32 {
    var nearest = vec3f(1e6, 0.0, 0.0);
    var within = false;
    let first = plates[index].first;
    let count = plates[index].count;
    let is_rod = plates[index].is_rod != 0u;
    for (var i = 0u; i < count - plates[index].is_rod; i++) {
        let a = corners[first + i].xyz;
        let next = select(i + 1u, 0u, i + 1u == count);
        let along = corners[first + next].xyz - a;
        var offset = q - a;
        if !is_rod {
            offset.z = 0.0;
            if (offset.y < 0.0) != (offset.y < along.y) && offset.x < along.x * offset.y / along.y {
                within = !within;
            }
        }
        offset -= along * clamp(dot(offset, along) / max(dot(along, along), 1e-12), 0.0, 1.0);
        if dot(offset, offset) < dot(nearest, nearest) {
            nearest = offset;
        }
    }
    if !is_rod {
        if within {
            nearest = vec3f(0.0);
        }
        let c = q.xy - nearest.xy;
        let dome = plates[index].dome;
        nearest.z = q.z - 0.5 * (dome.x * c.x * c.x + dome.z * c.y * c.y) - dome.y * c.x * c.y;
    }
    return length(nearest) - plates[index].thickness;
}

// Uneven waves from -1 to 1.
fn tatter(q: vec3f) -> f32 {
    return 0.6 * sin(0.5 * q.x + 1.7 * sin(0.34 * q.y + 1.1) + 0.2 * q.z)
        + 0.4 * sin(1.05 * q.y + 1.9 * sin(0.55 * q.x + 0.25 * q.z));
}

struct Layers {
    skin: f32,
    // The nearest plate.
    hard: f32,
    // The most that either changes per unit travelled.
    slope: f32,
    // How torn the skin is here, for color.
    raw: f32,
    torn: f32,
}

// Drapes skin over the plates, or tears it open around them.
fn plated(p: vec3f, flesh: f32, slope: f32) -> Layers {
    var layers = Layers(flesh, 1e6, slope, 0.0, 0.0);
    if arrayLength(&corners) < 2u {
        return layers;
    }
    let count = arrayLength(&plates);
    for (var i = 0u; i < count; i++) {
        if i < PLATE_WORDS * 32u && (plates_nearby[i / 32u] & (1u << (i % 32u))) == 0u {
            continue;
        }
        let softness = plates[i].softness;
        let stray = plates[i].stray;
        let peel = plates[i].peel;
        // Further away than this it neither lifts the skin nor shows through.
        let margin = softness + stray - peel;
        if distance(p, plates[i].center) - plates[i].radius >= layers.skin + margin {
            continue;
        }
        let thickness = plates[i].thickness;
        let q = in_plate(i, p);
        let hard = plate_distance(i, q);
        if hard < layers.hard {
            layers.hard = hard;
            layers.torn = plates[i].torn;
        }
        layers.slope = max(layers.slope, plates[i].slope);
        layers.raw = max(layers.raw, plates[i].torn * (1.0 - smoothstep(0.3, 2.6, hard / thickness)));
        var held = hard + peel;
        if stray > 0.0 {
            held += stray * tatter(q / thickness);
        }
        let near = max(softness - abs(layers.skin - held), 0.0);
        layers.skin = min(layers.skin, held) - near * near / (4.0 * softness);
    }
    return layers;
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
}

// The blended bones, what their folds push out, and plates, without scars. `slope` is that
// of the bones. Folds are steeper, but only slow a ray that is inside one.
fn flesh_near(p: vec3f, slope: f32) -> Flesh {
    // The nearest of the groups before, and the one that is being melted together.
    var nearest_group = 1e6;
    var group = 0u;
    var d = 1e6;
    var pressed = 0.0;
    var steepest = slope;
    var relief = 0.0;
    var height = 0.0;
    var contact_height = 0.0;
    var contact_slope = 0.0;
    var horizon = 1e6;
    let count = arrayLength(&segments);
    // Counted up here, because CPU Vulkan crashed when the loop below did that itself.
    let web_count = arrayLength(&webs);
    var word = 0u;
    var bits = nearby[0];
    var past = MASK_WORDS * 32u;
    loop {
        // The next segment that is marked, and then all that have no mark.
        while bits == 0u && word + 1u < MASK_WORDS {
            word++;
            bits = nearby[word];
        }
        var i = past;
        if bits != 0u {
            i = word * 32u + countTrailingZeros(bits);
            bits &= bits - 1u;
        } else {
            past++;
        }
        if i >= count {
            break;
        }
        if segments[i].fold_height > 0.0 {
            let line = segments[i].fold_along;
            let from_center = p - segments[i].fold_center;
            let on_line = clamp(dot(from_center, line) / max(dot(line, line), 1e-20), -1.0, 1.0);
            let from_fold = from_center - line * on_line;
            let radius = segments[i].fold_radius;
            let away = length(from_fold);
            if away < radius {
                let near = 1.0 - away * away / (radius * radius);
                let across = dot(from_fold, segments[i].fold_normal) / segments[i].fold_width;
                let q = across * across;
                let profile = 2.0137 * (0.3 + q) * exp(-q);
                let pushed = segments[i].fold_height * profile * near * near;
                if segments[i].is_contact != 0u {
                    // Those that share a crease do not pile up.
                    pressed += pushed * pushed * pushed * pushed;
                    let steep = segments[i].fold_slope;
                    contact_slope += steep * steep * steep * steep;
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
        if segments[i].group != group {
            group = segments[i].group;
            nearest_group = min(nearest_group, d);
            d = 1e6;
        }
        let softness = segments[i].softness;
        // Too far beyond the flesh so far to change the blend.
        if length(p - segments[i].center) - segments[i].reach >= min(d + softness, nearest_group + 2.0 * softness) {
            continue;
        }
        d = smooth_min(d, segment_distance(i, p), softness, start_ball(i, p));
    }
    d = min(d, nearest_group);
    for (var i = 0u; i < web_count; i++) {
        // Further away than this it does not reach past the flesh.
        let away = (distance(p, webs[i].center) - webs[i].radius) / webs[i].steep;
        if away < d + webs[i].softness {
            d = min(d, web_distance(i, p));
        }
    }
    d -= relief + sqrt(sqrt(pressed));
    height += sqrt(sqrt(contact_height));
    steepest += sqrt(sqrt(contact_slope));
    // A fold cannot matter before the bones are closer than it is high.
    let horizon_from_here = max(horizon + 1e-4, (d - height) / steepest);
    let layers = plated(p, d, steepest);
    let nearest = min(layers.skin, layers.hard);
    return Flesh(
        nearest,
        layers.skin,
        layers.hard,
        layers.raw,
        layers.torn,
        layers.slope,
        horizon_from_here,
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
    if arrayLength(&scar_points) < 2u {
        return most;
    }
    for (var i = 0u; i < arrayLength(&scar_chunks); i++) {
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

fn field_distance(p: vec3f) -> f32 {
    let scar = scarring(p);
    let flesh = flesh_near(p, 1.0);
    return min(flesh.skin - (scar.raised - scar.carved), flesh.hard + scar.gouged);
}
