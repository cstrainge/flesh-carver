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
    // Aspect, pinch, flatten at each end.
    section0: vec3f,
    section1: vec3f,
    // Sphere around the whole segment.
    center: vec3f,
    reach: f32,
}

@group(0) @binding(0) var<storage, read> segments: array<Segment>;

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
    return away - mix((*s).radii.x, (*s).radii.y, t) * section_reach(section, n);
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

fn field_distance(p: vec3f) -> f32 {
    var d = segment_distance(0u, p);
    for (var i = 1u; i < arrayLength(&segments); i++) {
        let softness = segments[i].softness;
        // Too far beyond the flesh so far to change the blend.
        if length(p - segments[i].center) - segments[i].reach >= d + softness {
            continue;
        }
        d = smooth_min(d, segment_distance(i, p), softness, start_ball(i, p));
    }
    return d;
}
