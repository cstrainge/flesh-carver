//! What a cut opens, and what other brushes only dent.

use flesh_kernel::{Armature, Bone, Brush, Clay, Cuts, Field, Gash, Joint, Scar, Vec3};
use std::sync::Arc;

/// A straight limb along x.
fn limb() -> Field {
    let joint = |x: f32| Joint::new(Vec3::new(x, 0.0, 0.0), 0.1, 0.02);
    let mut armature = Armature::new("root", joint(-0.4));
    armature.grow(Armature::ROOT, "tip", joint(0.8), Bone::default());
    armature.compile().unwrap()
}

/// Goes over the top of the limb around `x`, and over it again.
fn groove(clay: &Clay, body: &Field, brush: Brush, strength: f32, x: f32) -> Vec<Vec<Scar>> {
    let mut stroke = Scar::sculpting(brush, 0.05, strength);
    for i in 0..12 {
        let from = Vec3::new(x, 1.0, -0.03 + 0.005 * i as f32);
        stroke.extend(clay.bind(body.raycast(from, -Vec3::Y).unwrap()));
    }
    vec![vec![stroke]; 5]
}

fn cut(strokes: &[Vec<Scar>]) -> Vec<Vec<Scar>> {
    let cut = |stroke: &Vec<Scar>| stroke.iter().map(|scar| scar.with_cut(true)).collect();
    strokes.iter().map(cut).collect()
}

/// How deep the cuts are on top of the limb at `x`, and how far down the surface is there.
fn depth(body: &Field, strokes: &[Vec<Scar>], x: f32) -> [f32; 2] {
    let mut clay = Clay::new(body.clone());
    clay.follow(body, strokes);
    let mut worn = body.clone();
    worn.set_clay(Some(Arc::new(clay)));
    let [from, way] = [Vec3::new(x, 1.0, 0.0), -Vec3::Y];
    let [was, now] = [body, &worn].map(|field| field.raycast(from, way).unwrap());
    let cuts = Cuts::new(body, strokes).expect("something was cut");
    [cuts.on(&worn).depth(now, None), was.y - now.y]
}

#[test]
fn only_a_cut_opens_the_skin() {
    let body = limb();
    let clay = Clay::new(body.clone());
    let dents = groove(&clay, &body, Brush::Clay, -1.0, -0.2);
    assert!(Cuts::new(&body, &dents).is_none());
    let mut strokes = dents;
    strokes.extend(cut(&groove(&clay, &body, Brush::Clay, -1.0, 0.2)));

    let [open, down] = depth(&body, &strokes, 0.2);
    assert!(down > 0.01, "{down}");
    assert!((open - down).abs() < 0.1 * down, "{open} of {down}");
    let [open, down] = depth(&body, &strokes, -0.2);
    assert!(down > 0.01 && open == 0.0, "{open} of {down}");
    let [open, _] = depth(&body, &strokes, 0.0);
    assert_eq!(open, 0.0);
}

#[test]
fn a_cut_in_a_dent_starts_at_the_bottom_of_it() {
    let body = limb();
    let clay = Clay::new(body.clone());
    let mut strokes = groove(&clay, &body, Brush::Clay, -1.0, 0.0);
    let [_, dent] = {
        let mut all = strokes.clone();
        // Far away, only to have a cut.
        all.extend(cut(&groove(&clay, &body, Brush::Clay, -0.5, 0.3)));
        depth(&body, &all, 0.0)
    };
    strokes.extend(cut(&groove(&clay, &body, Brush::Inflate, -1.0, 0.0)));
    let [open, down] = depth(&body, &strokes, 0.0);
    assert!(down > dent + 0.003, "{down} after {dent}");
    let own = down - dent;
    assert!((open - own).abs() < 0.15 * own, "{open} of {own}");
}

#[test]
fn a_cut_goes_away_with_its_slider() {
    let body = limb();
    let clay = Clay::new(body.clone());
    let mut strokes = cut(&groove(&clay, &body, Brush::Clay, -1.0, 0.0));
    for scar in strokes.iter_mut().flatten() {
        *scar = scar.on_slider(Some("wounded".into()));
        scar.set_dose(0.0);
    }
    assert!(Cuts::new(&body, &strokes).is_none());
}

#[test]
fn a_cut_looks_like_the_last_brush_that_made_it() {
    let body = limb();
    let clay = Clay::new(body.clone());
    let with = |x: f32, gash: Gash| -> Vec<Vec<Scar>> {
        let strokes = cut(&groove(&clay, &body, Brush::Clay, -1.0, x));
        let look = |stroke: Vec<Scar>| stroke.iter().map(|scar| scar.with_gash(gash)).collect();
        strokes.into_iter().map(look).collect()
    };
    let burnt = |burnt| Gash {
        burnt,
        ..Gash::default()
    };
    let mut strokes = with(-0.2, burnt(60));
    strokes.extend(with(0.2, burnt(100)));
    let look = |strokes: &[Vec<Scar>], x: f32| {
        let top = body.raycast(Vec3::new(x, 1.0, 0.0), -Vec3::Y).unwrap();
        let cuts = Cuts::new(&body, strokes).unwrap();
        cuts.on(&body).gash(top, None)
    };
    // Many strokes are no more burnt than one.
    let [ragged, wet, some] = look(&strokes, -0.2);
    assert!(
        ragged == 0.0 && wet == 0.0 && (some - 0.6).abs() < 0.05,
        "{some}"
    );
    assert!(look(&strokes, 0.2)[2] > 0.95);
    assert_eq!(look(&strokes, 0.0), [0.0; 3]);
    strokes.extend(with(0.2, Gash::default()));
    let left = look(&strokes, 0.2)[2];
    assert!(left < 0.05, "{left}");
}
