use flesh_kernel::{Armature, Bone, CrossSection, Joint, Turning, Vec3};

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

    for (finger, place, length) in [
        ("pinky", -1.5, 0.88),
        ("ring", -0.5, 1.0),
        ("middle", 0.5, 0.97),
        ("index", 1.5, 0.78),
    ] {
        let name = |joint: &str| format!("{finger}.{joint}");
        let mut at = wrist_at + towards(place * 0.27, 0.05) * 0.125;
        let knuckle = arm.grow(
            wrist,
            name("knuckle"),
            Joint::new(at, 0.020, 0.010),
            bone(back_of_hand, palm[0], palm[1]),
        );
        at += towards(place * 0.20, 0.25) * 0.085 * length;
        let middle = arm.grow(
            knuckle,
            name("middle"),
            Joint::new(at, 0.0145, 0.008),
            bone(back_of_hand, palm[1], round),
        );
        at += towards(place * 0.12, 0.85) * 0.062 * length;
        let last = arm.grow(
            middle,
            name("last"),
            Joint::new(at, 0.0125, 0.006),
            Bone::default(),
        );
        at += towards(place * 0.06, 1.35) * 0.060 * length;
        arm.grow(
            last,
            name("tip"),
            Joint::new(at, 0.002, 0.0),
            Bone::default(),
        );
    }

    let mut at = wrist_at + towards(1.1, 0.5) * 0.075;
    let thumb = arm.grow(
        wrist,
        "thumb.knuckle",
        Joint::new(at, 0.021, 0.012),
        Bone::default(),
    );
    at += towards(0.9, 0.7) * 0.065;
    let last = arm.grow(
        thumb,
        "thumb.last",
        Joint::new(at, 0.0145, 0.006),
        Bone::default(),
    );
    at += towards(0.2, 1.0) * 0.062;
    arm.grow(
        last,
        "thumb.tip",
        Joint::new(at, 0.002, 0.0),
        Bone::default(),
    );

    let upper = Vec3::new(0.21, -0.16, 0.02);
    let lower = Vec3::new(0.11, 0.12, 0.03);
    let axis = upper.cross(lower);
    let turning = Turning::Hinge {
        way: arm.way_toward(elbow, axis.cross(lower)),
        range: [-1.15, 0.75],
        give: 0.0,
        twist: 0.0,
    };
    arm.set_turning(elbow, turning);
    arm
}
