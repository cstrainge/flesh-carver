//! What a scar looks like across, for the brush that leaves them.

/// How far a scar stands out from the skin, in widths of the brush.
///
/// `side` is how far from its middle a place is, and `run` how far along the stroke it is,
/// both in widths of the brush. `gape` goes from 0, for a cut along the limb, to 1, for one
/// across it. Flesh pulls that one open, so it heals wide and puckered. `is_fresh` leaves
/// it open.
pub(crate) fn wound(side: f32, run: f32, gape: f32, is_fresh: bool) -> f32 {
    // Nothing that heals like this heals straight.
    let ragged = 1.0 + 0.2 * (run * 4.3).sin() + 0.13 * (run * 9.7 + 1.0).sin();
    let half = (0.06 + 0.1 * gape) * ragged * if is_fresh { 1.4 } else { 1.0 };
    let side = side + 0.03 * (run * 3.1).sin();
    let away = side.abs();
    let inside = (1.0 - away / half).max(0.0);
    let lips = bump((away - 1.35 * half) / (0.09 + 0.6 * half));
    if is_fresh {
        return 0.06 * lips - 0.2 * inside.sqrt() * inside;
    }

    // The skin around it is drawn in, in creases that run up to the edge.
    let way = side.signum();
    let row = run / 0.3 + 0.25 * way + 0.5 * away * (run * 2.0).sin();
    let line = row.round();
    let long = 0.24 + 0.16 * (line * 2.7 + way).sin() + 0.16 * gape;
    let crease = (1.0 - 2.0 * (row - line).abs()).powi(3);
    let shown = bump(((away - half) / long).max(0.0)) * (away / half).min(1.0).powi(2);
    let pucker = (0.045 + 0.04 * gape) * crease * shown;

    0.075 * lips - 0.085 * bump(away / half) - pucker - 0.03 * bump(away / 0.8)
}

/// From 1 at 0 down to 0 at 1 on both sides.
fn bump(x: f32) -> f32 {
    let y = 1.0 - x.clamp(-1.0, 1.0).powi(2);
    y * y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wound_never_jumps_and_ends_in_flat_skin() {
        for is_fresh in [false, true] {
            for i in 0..200 {
                let run = 0.05 * i as f32;
                assert!(wound(1.1, run, 1.0, is_fresh).abs() < 1e-6);
                for k in -1000..1000 {
                    let side = k as f32 * 1e-3;
                    let here = wound(side, run, 0.5, is_fresh);
                    for next in [
                        wound(side + 1e-3, run, 0.5, is_fresh),
                        wound(side, run + 1e-3, 0.5, is_fresh),
                    ] {
                        assert!((next - here).abs() < 6e-3, "{side} {run}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_cut_across_heals_wider_and_a_fresh_one_is_deeper() {
        // How much of a line across lies lower than the lips.
        let floor = |gape: f32| {
            let places = (-500..500).map(|k| wound(k as f32 * 1e-3, 1.0, gape, false));
            places.filter(|height| *height < -0.06).count()
        };
        assert!(floor(1.0) > floor(0.0) * 3 / 2);
        assert!(wound(0.0, 1.0, 0.5, true) < 1.5 * wound(0.0, 1.0, 0.5, false));
    }
}
