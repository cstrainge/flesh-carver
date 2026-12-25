/// Quadratic polynomial smooth minimum.
///
/// Equals `a.min(b)` once the inputs differ by `softness` or more. Where they
/// are equal the result dips `softness / 4` below both, which is the flesh that
/// fills a joint. Its slope is a weighted average of the input slopes, so it
/// never makes a distance bound worse.
pub fn smooth_min(a: f32, b: f32, softness: f32) -> f32 {
    if softness <= 0.0 {
        return a.min(b);
    }
    let overlap = (softness - (a - b).abs()).max(0.0);
    a.min(b) - overlap * overlap / (4.0 * softness)
}
