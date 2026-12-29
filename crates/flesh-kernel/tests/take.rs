//! Moves with everything loose in them worked out.

use flesh_kernel::{Armature, Bone, Field, Joint, JointId, Move, Pose, Quat, Stance, Take, Vec3};

/// A thick body along x that turns around z, with a limp tail at its end.
fn beast(jiggle: f32, loose: f32) -> Armature {
    let joint = |x, radius| Joint::new(Vec3::new(x, 0.0, 0.0), radius, 0.03);
    let mut body = Armature::new("hip", joint(-0.3, 0.12));
    let mut last = body.grow(Armature::ROOT, "chest", joint(0.1, 0.13), Bone::default());
    for i in 1..4 {
        let shape = Joint {
            loose,
            ..joint(0.1 + 0.15 * i as f32, 0.04)
        };
        last = body.grow(last, format!("tail.{i}"), shape, Bone::default());
    }
    body.set_jiggle(jiggle);
    body
}

/// Shakes it from side to side, or once if it does not loop.
fn shake(body: &Armature, loops: bool) -> Move {
    let mut it = Move::new("shake", 30, loops);
    for (frame, angle) in [(0, 0.0), (8, 0.7), (16, -0.7), (24, 0.0)] {
        let mut pose = Pose::default();
        pose.bend(Armature::ROOT, Quat::from_rotation_z(angle));
        it.set_key(frame, Stance::of(body, &pose));
    }
    it
}

fn work_out(body: &Armature, of: &Move) -> Take {
    Take::work_out(body, of, None, None, |_| true).unwrap()
}

/// Where the tip of the tail is.
fn tip(body: &Armature, of: &Move, take: &Take, frame: f32) -> Vec3 {
    let pose = take
        .sway(frame)
        .pose(body, &of.at(body, None, frame).unwrap());
    let joints = body.joints(&pose);
    let find = |joint: JointId| joints.iter().find(|(own, _)| *own == joint).unwrap().1;
    find(body.find("tail.3").unwrap())
}

fn flesh(body: &Armature, of: &Move, take: &Take, frame: f32) -> Field {
    let pose = of.at(body, None, frame).unwrap();
    body.compile_swaying(&pose, &take.sway(frame)).unwrap()
}

/// How far the most loose flesh has gone from where the bones have it.
fn ripple(body: &Armature, of: &Move, take: &Take, frame: f32) -> f32 {
    let drift = take.drift(&flesh(body, of, take, frame), frame);
    drift.map_or(0.0, |drift| drift.most())
}

#[test]
fn firm_bodies_have_nothing_to_work_out() {
    assert!(!Take::has_any(&beast(0.0, 0.0)));
    assert!(Take::has_any(&beast(0.3, 0.0)));
    assert!(Take::has_any(&beast(0.0, 0.5)));
}

#[test]
fn it_comes_out_the_same_every_time() {
    let body = beast(0.6, 0.6);
    let it = shake(&body, true);
    let [a, b] = [work_out(&body, &it), work_out(&body, &it)];
    for frame in [0.0, 7.0, 12.5, 29.7] {
        assert_eq!(tip(&body, &it, &a, frame), tip(&body, &it, &b, frame));
        assert_eq!(ripple(&body, &it, &a, frame), ripple(&body, &it, &b, frame));
    }
    // Also with a skin that has been somewhere before.
    let again = Take::work_out(&body, &it, None, a.skin().cloned(), |_| true).unwrap();
    assert_eq!(
        ripple(&body, &it, &a, 11.0),
        ripple(&body, &it, &again, 11.0)
    );
}

#[test]
fn what_is_loose_comes_after() {
    let body = beast(0.6, 0.6);
    let it = shake(&body, false);
    let take = work_out(&body, &it);
    let stiff = |frame| {
        let at = body.joints(&it.at(&body, None, frame).unwrap());
        at.last().unwrap().1
    };
    assert!(tip(&body, &it, &take, 0.0).distance(stiff(0.0)) < 1e-3);
    let behind = tip(&body, &it, &take, 12.0).distance(stiff(12.0));
    assert!(behind > 0.05, "only {behind} m behind");
    let ripples = ripple(&body, &it, &take, 12.0);
    assert!(ripples > 0.005, "only {ripples} m of ripples");
}

#[test]
fn a_loop_has_no_seam() {
    let body = beast(0.6, 0.6);
    let it = shake(&body, true);
    let take = work_out(&body, &it);
    let step = |frame: f32| {
        let next = tip(&body, &it, &take, frame + 1.0);
        let last = tip(&body, &it, &take, frame - 1.0);
        (next + last - 2.0 * tip(&body, &it, &take, frame)).length()
    };
    let steps = (2..28).map(|frame| step(frame as f32));
    let most = steps.fold(0.0, f32::max);
    for frame in [29.0, 0.0, 1.0] {
        assert!(step(frame) <= most, "{} of {most}", step(frame));
    }
}

#[test]
fn it_knows_what_it_is_of_and_can_be_stopped() {
    let body = beast(0.0, 0.6);
    let it = shake(&body, true);
    let take = work_out(&body, &it);
    assert!(take.is_of(&it, None) && take.fits(&body));
    assert!(!take.is_of(&shake(&body, false), None));
    assert!(!take.is_of(&it, Some(&flesh_kernel::Floor::level(0.0))));
    assert!(!take.fits(&beast(0.0, 0.5)));
    let mut told = Vec::new();
    let stopped = Take::work_out(&body, &it, None, None, |done| {
        told.push(done);
        done < 0.5
    });
    assert!(stopped.is_none());
    assert!(told.windows(2).all(|pair| pair[0] < pair[1]));
    assert!((0.5..0.51).contains(told.last().unwrap()));
}

/// How far the flesh around the bone to the chest has gone.
fn lump(body: &Armature, of: &Move, take: &Take, frame: f32) -> Vec3 {
    let chest = body.find("chest").unwrap();
    take.lumps(body, &flesh(body, of, take, frame), &[chest], frame)[0]
}

#[test]
fn thick_flesh_is_a_lump_that_wobbles_as_the_skin_does() {
    let body = beast(0.8, 0.0);
    let lumps = body.lumps();
    let chest = body.find("chest").unwrap();
    // The tail is too thin for one.
    assert_eq!(lumps.len(), 1);
    assert_eq!(lumps[0].joint, chest);
    assert!(lumps[0].at.distance(Vec3::new(-0.1, 0.0, 0.0)) < 1e-5);
    assert!(lumps[0].reach > 0.17);
    assert_eq!(beast(0.0, 0.0).lumps(), lumps, "however loose it is");

    let it = shake(&body, true);
    let take = work_out(&body, &it);
    let away = |frame: f32| lump(&body, &it, &take, frame);
    let most = (0..30).map(|i| away(i as f32).length());
    let most = most.fold(0.0, f32::max);
    let skin = (0..30).map(|i| ripple(&body, &it, &take, i as f32));
    let skin = skin.fold(0.0, f32::max);
    println!("{most} of {skin}");
    assert!(most > 0.1 * skin && most <= skin, "{most} of {skin}");
    // The loop closes, and firm flesh stays.
    assert!(away(30.0).distance(away(0.0)) < 1e-6);
    let firm = beast(0.0, 0.5);
    let still = work_out(&firm, &it);
    assert_eq!(lump(&firm, &it, &still, 8.0), Vec3::ZERO);
}

#[test]
fn a_muscle_on_a_bone_does_not_make_two_lumps_of_it() {
    let joint = |x, y, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.03);
    let mut body = Armature::new("hip", joint(-0.3, 0.0, 0.12));
    let belly = joint(-0.1, 0.03, 0.12);
    let belly = body.grow(Armature::ROOT, "belly", belly, Bone::default());
    let chest = body.grow(belly, "chest", joint(0.1, 0.0, 0.13), Bone::default());
    body.add_muscle(belly, chest, 1.0);
    body.set_jiggle(0.8);
    let lumps = body.lumps();
    assert_eq!(lumps.len(), 1);
    assert!(lumps[0].at.distance(Vec3::new(-0.1, 0.0, 0.0)) < 1e-5);
    // Both halves of the bone count.
    let it = shake(&body, true);
    let take = work_out(&body, &it);
    let far = (0..30).map(|i| lump(&body, &it, &take, i as f32).length());
    assert!(far.fold(0.0, f32::max) > 1e-3);
}
