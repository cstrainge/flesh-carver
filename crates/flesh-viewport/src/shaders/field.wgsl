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
}

struct ScarChunk {
    center: vec3f,
    radius: f32,
    first: u32,
    links: u32,
}

@group(0) @binding(0) var<storage, read> segments: array<Segment>;
@group(0) @binding(2) var<storage, read> scar_chunks: array<ScarChunk>;
// Position and width. Without scars there is one unused point, since buffers
// cannot be empty.
@group(0) @binding(3) var<storage, read> scar_points: array<vec4f>;

// Segments to look at, one bit each. Any past the last bit always count. A ray
// only has to look at those that it passes close to.
const MASK_WORDS = 4u;
var<private> nearby: array<u32, MASK_WORDS> =
    array<u32, MASK_WORDS>(0xffffffffu, 0xffffffffu, 0xffffffffu, 0xffffffffu);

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
    let s = &segments[index];
    let q = in_frame(index, p);
    let t = clamp((q.y + length(q.xz) * (*s).lean) * (*s).inv_length, 0.0, 1.0);
    let from_bone = vec3f(q.x, q.y - t * (*s).length, q.z);
    let away = length(from_bone);
    let n = select(vec3f(0.0, 0.0, 1.0), from_bone / max(away, 1e-20), away > 0.0);
    let section = mix((*s).section0, (*s).section1, t * t * (3.0 - 2.0 * t));
    let curve = t * (1.0 - t) * ((*s).bend.x * (1.0 - t) - (*s).bend.y * t);
    return away - (mix((*s).radii.x, (*s).radii.y, t) + curve) * section_reach(section, n);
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

struct Flesh {
    distance: f32,
    // The most that the distance changes per unit travelled around here, and how
    // far away that still holds.
    slope: f32,
    horizon: f32,
}

// The blended bones and what their folds push out, without scars. `slope` is that
// of the bones. Folds are steeper, but only slow a ray that is inside one.
fn flesh_near(p: vec3f, slope: f32) -> Flesh {
    var d = 1e6;
    var steepest = slope;
    var relief = 0.0;
    var height = 0.0;
    var horizon = 1e6;
    let count = arrayLength(&segments);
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
            let from_fold = p - segments[i].fold_center;
            let radius = segments[i].fold_radius;
            let away = length(from_fold);
            if away < radius {
                let near = 1.0 - away * away / (radius * radius);
                let across = dot(from_fold, segments[i].fold_normal) / segments[i].fold_width;
                let q = across * across;
                let profile = 2.0137 * (0.3 + q) * exp(-q);
                relief += segments[i].fold_height * profile * near * near;
                steepest += segments[i].fold_slope;
            } else {
                horizon = min(horizon, away - radius);
                height += segments[i].fold_height;
            }
        }
        let softness = segments[i].softness;
        // Too far beyond the flesh so far to change the blend.
        if length(p - segments[i].center) - segments[i].reach >= d + softness {
            continue;
        }
        d = smooth_min(d, segment_distance(i, p), softness, start_ball(i, p));
    }
    d -= relief;
    // A fold cannot matter before the bones are closer than it is high.
    return Flesh(d, steepest, max(horizon + 1e-4, (d - height) / steepest));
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
}

// The most links that a chunk has. The same as `CHUNK` in scar.rs.
const CHUNK_LINKS = 8u;

fn scarring(p: vec3f) -> Scarring {
    var most = Scarring(0.0, 0.0, 0.0, 0.0);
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
            if away < 2.0 {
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
    return flesh_distance(p) - (scar.raised - scar.carved);
}
