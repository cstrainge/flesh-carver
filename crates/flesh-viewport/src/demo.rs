use std::f32::consts::TAU;

use flesh_kernel::{Armature, Bone, CrossSection, Joint, Plate, Turning, Vec3};

/// A gaunt arm that ends in a clawed hand, in meters.
///
/// It stands in until armatures can be edited, and uses every control the
/// kernel has: taper, softness, aspect, pinch and flatten.
pub fn clawed_arm() -> Armature {
    let round = CrossSection::ROUND;
    let shaped = CrossSection::new;
    let bone = |front, start, end| Bone {
        front,
        sections: [start, end],
        ..Bone::default()
    };

    let mut arm = Armature::new(
        "shoulder",
        Joint::new(Vec3::new(-0.46, 0.22, -0.04), 0.086, 0.05),
    );
    let biceps = arm.grow(
        Armature::ROOT,
        "biceps",
        Joint::new(Vec3::new(-0.27, 0.06, -0.02), 0.074, 0.03),
        bone(Vec3::Y, round, shaped(0.8, 0.0, 0.0)),
    );
    let elbow = arm.grow(
        biceps,
        "elbow",
        Joint::new(Vec3::new(-0.06, -0.10, 0.0), 0.047, 0.045),
        bone(Vec3::Y, shaped(0.8, 0.0, 0.0), round),
    );
    let forearm = arm.grow(
        elbow,
        "forearm",
        Joint::new(Vec3::new(0.05, 0.02, 0.03), 0.062, 0.03),
        bone(Vec3::Z, round, shaped(1.15, 0.9, 0.0)),
    );
    let wrist = arm.grow(
        forearm,
        "wrist",
        Joint::new(Vec3::new(0.24, 0.22, 0.08), 0.031, 0.022),
        bone(Vec3::Z, shaped(1.15, 0.9, 0.0), shaped(1.4, 0.0, 0.1)),
    );

    // The biceps pulls on the forearm, so closing the elbow bunches it up.
    arm.add_muscle(biceps, forearm, 2.0);
    arm.add_muscle(forearm, wrist, 1.0);

    let wrist_at = Vec3::new(0.24, 0.22, 0.08);
    let ahead = Vec3::new(0.78, 0.60, 0.16).normalize();
    let back_of_hand = Vec3::new(-0.20, 0.0, 1.0)
        .reject_from_normalized(ahead)
        .normalize();
    // From the pinky to the thumb, which sits on the biceps' side of the arm. With
    // its back to +Z, that makes this a right hand.
    let across = back_of_hand.cross(ahead);
    // Curl bends each finger away from the back of the hand.
    let towards = |spread: f32, curl: f32| {
        (ahead * curl.cos() - back_of_hand * curl.sin() + across * spread).normalize()
    };
    // Starts out like the end of the forearm, so the wrist has no step.
    let palm = [shaped(1.4, 0.0, 0.1), shaped(1.2, 0.0, 0.15)];

    // As long as the bones of a human hand are to each other, but for the claws. The middle
    // finger is the longest, and the palm is as long as it is. The knuckles make an arch
    // that falls away to the pinky, and each finger is curled a little more than the next.
    for (finger, place, palm_bone, bones, low, curl) in [
        ("pinky", -1.5, 0.134, [0.056, 0.033, 0.045], 0.17, 0.52),
        ("ring", -0.5, 0.146, [0.070, 0.044, 0.049], 0.07, 0.42),
        ("middle", 0.5, 0.155, [0.076, 0.046, 0.050], 0.03, 0.34),
        ("index", 1.5, 0.157, [0.068, 0.040, 0.046], 0.08, 0.27),
    ] {
        let name = |joint: &str| format!("{finger}.{joint}");
        // The pinky is the thinnest.
        let thick = if finger == "pinky" { 0.87 } else { 1.0 };
        let mut at = wrist_at + towards(place * 0.215, low) * palm_bone;
        let knuckle = arm.grow(
            wrist,
            name("knuckle"),
            Joint::new(at, 0.0205 * thick, 0.010),
            bone(back_of_hand, palm[0], palm[1]),
        );
        at += towards(place * 0.13, curl) * bones[0];
        let middle = arm.grow(
            knuckle,
            name("middle"),
            Joint::new(at, 0.0155 * thick, 0.008),
            bone(back_of_hand, palm[1], round),
        );
        at += towards(place * 0.07, curl + 0.45) * bones[1];
        let last = arm.grow(
            middle,
            name("last"),
            Joint::new(at, 0.0135 * thick, 0.006),
            Bone::default(),
        );
        at += towards(place * 0.03, curl + 0.75) * bones[2];
        arm.grow(
            last,
            name("tip"),
            Joint::new(at, 0.002, 0.0),
            Bone::default(),
        );
    }

    // It starts at the side of the wrist, with the ball of the thumb on it, and reaches the
    // middle of the first bone of the index finger.
    let mut at = wrist_at + towards(0.85, 0.55) * 0.106;
    let thumb = arm.grow(
        wrist,
        "thumb.knuckle",
        Joint::new(at, 0.0215, 0.014),
        Bone::default(),
    );
    at += towards(0.62, 0.62) * 0.050;
    let last = arm.grow(
        thumb,
        "thumb.last",
        Joint::new(at, 0.0160, 0.007),
        Bone::default(),
    );
    at += towards(0.38, 0.85) * 0.046;
    arm.grow(
        last,
        "thumb.tip",
        Joint::new(at, 0.002, 0.0),
        Bone::default(),
    );

    // About as far as a human arm goes. The first angle is back from how it is here, and the
    // second is further the way that the joint closes.
    let palm = -back_of_hand;
    let upper_arm = Vec3::new(-0.27, 0.06, -0.02) - Vec3::new(-0.06, -0.10, 0.0);
    let hinge = |toward: Vec3, joint, range: [f32; 2], give: f32, twist: f32| Turning::Hinge {
        way: arm.way_toward(joint, toward),
        range: range.map(f32::to_radians),
        give: Turning::even(give.to_radians()),
        twist: Turning::even(twist.to_radians()),
        follows: true,
    };
    let named = |joint: &str| arm.find(joint).expect("it was just grown");
    let mut turnings = vec![
        (
            Armature::ROOT,
            Turning::Cone {
                width: 85.0_f32.to_radians(),
                way: 0.0,
                lean: 0.0,
                twist: Turning::even(60.0_f32.to_radians()),
            },
        ),
        (elbow, hinge(upper_arm, elbow, [-82.0, 55.0], 0.0, 0.0)),
        // Here because the forearm turns the hand and not the elbow.
        (wrist, hinge(palm, wrist, [-60.0, 70.0], 20.0, 80.0)),
    ];
    for finger in ["pinky", "ring", "middle", "index"] {
        for (joint, range, give) in [
            ("knuckle", [-35.0, 70.0], 12.0),
            ("middle", [-25.0, 80.0], 0.0),
            ("last", [-17.0, 60.0], 0.0),
        ] {
            let joint = named(&format!("{finger}.{joint}"));
            turnings.push((joint, hinge(palm, joint, range, give, 0.0)));
        }
    }
    for (joint, range, give) in [
        ("thumb.knuckle", [-15.0, 50.0], 10.0),
        ("thumb.last", [-20.0, 70.0], 0.0),
    ] {
        let joint = named(joint);
        turnings.push((joint, hinge(palm, joint, range, give, 0.0)));
    }
    for (joint, turning) in turnings {
        arm.set_turning(joint, turning);
    }
    arm
}

/// Something long that crawls on so many legs, each with a muscle, a knee and a kneecap. It
/// is there to find out whether a creature gets slow when there is a lot of it.
pub fn many_knees(count: usize) -> Armature {
    let bone = |front| Bone {
        front,
        ..Bone::default()
    };
    let rows = count.div_ceil(2);
    let gap = 0.12;
    let at = |row: f32| Vec3::new(0.0, 0.1 * (0.5 * row).sin(), gap * row);
    let mut body = Armature::new("body", Joint::new(at(-1.0), 0.05, 0.03));
    let mut spine = vec![Armature::ROOT];
    for row in 0..=rows {
        let joint = Joint::new(at(row as f32), 0.075, 0.03);
        let last = spine[row];
        spine.push(body.grow(last, format!("body.{}", row + 1), joint, bone(Vec3::Y)));
    }
    for leg in 0..count {
        let (row, side) = (leg / 2, if leg % 2 == 0 { 1.0 } else { -1.0 });
        let name = |joint: &str| format!("leg{leg}.{joint}");
        let from = at(row as f32 + 0.5);
        let out = |x: f32, y: f32, z: f32| from + Vec3::new(side * x, y, z);
        let joint = |at, radius| Joint::new(at, radius, 0.6 * radius);
        let host = Some((spine[row + 2], 0.5));
        let hip = body.sprout(
            spine[row + 1],
            host,
            name("hip"),
            joint(out(0.05, 0.0, 0.0), 0.035),
        );
        let [thigh, knee, shin, ankle, toe] = [
            ("thigh", out(0.15, 0.08, 0.01), 0.034),
            ("knee", out(0.25, 0.16, 0.02), 0.026),
            ("shin", out(0.30, 0.03, 0.01), 0.023),
            ("ankle", out(0.35, -0.10, 0.0), 0.014),
            ("toe", out(0.41, -0.13, 0.02), 0.007),
        ]
        .map(|(joint_name, at, radius)| (name(joint_name), joint(at, radius)));
        let mut last = hip;
        let mut joints = Vec::new();
        for (name, joint) in [thigh, knee, shin, ankle, toe] {
            last = body.grow(last, name, joint, bone(Vec3::Y));
            joints.push(last);
        }
        body.add_muscle(joints[0], joints[1], 1.5);
        body.add_muscle(joints[2], joints[3], 1.2);
    }
    let bare = body.compile().expect("it is valid");
    for leg in 0..count {
        let knee = bare
            .parts()
            .iter()
            .find(|part| *part.name == *format!("leg{leg}.knee"));
        let knee = knee.expect("every leg has a knee").posed.end();
        let stroke = (0..40).map(|i| {
            let (sin, cos) = (i as f32 * TAU / 39.0).sin_cos();
            let above = knee + Vec3::new(0.014 * cos, 0.2, 0.014 * sin);
            bare.raycast(above, -Vec3::Y)
        });
        let stroke: Vec<Vec3> = stroke.flatten().collect();
        let cap = Plate::drawn(format!("kneecap{leg}"), &bare, &stroke);
        body.add_plate(cap.expect("there is room on a knee"));
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_leg_has_a_knee_and_a_kneecap() {
        let body = many_knees(45);
        let flesh = body.compile().unwrap();
        assert_eq!(flesh.plates().len(), 45);
        assert!(flesh.parts().len() > 45 * 5);
    }
}
