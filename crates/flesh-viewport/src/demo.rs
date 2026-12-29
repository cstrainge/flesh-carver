use std::f32::consts::TAU;

use flesh_kernel::{Armature, Bone, CrossSection, Joint, Plate, Root, Turning, Vec3, Web};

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

/// A plain ogre with a huge soft belly, muscles under its fat and nothing else to it. Close up
/// it fills an image with flesh that has every layer, which is the most that a pixel can cost.
pub fn fat_ogre() -> Armature {
    let bone = |front| Bone {
        front,
        ..Bone::default()
    };
    let joint =
        |x: f32, y: f32, z: f32, radius: f32| Joint::new(Vec3::new(x, y, z), radius, 0.5 * radius);
    let mut body = Armature::new("hips", joint(0.0, 1.0, 0.0, 0.34));
    let grow = |body: &mut Armature, from, name: &str, joint: Joint| {
        body.grow(from, name, joint, bone(Vec3::Z))
    };
    let belly = grow(
        &mut body,
        Armature::ROOT,
        "belly",
        joint(0.0, 1.3, 0.12, 0.5),
    );
    let chest = grow(&mut body, belly, "chest", joint(0.0, 1.75, 0.02, 0.36));
    let neck = grow(&mut body, chest, "neck", joint(0.0, 2.0, 0.02, 0.16));
    grow(&mut body, neck, "head", joint(0.0, 2.2, 0.05, 0.17));
    body.add_muscle(belly, chest, 1.0);
    for (side, name) in [(1.0, "left"), (-1.0, "right")] {
        let name = |joint: &str| format!("{name}.{joint}");
        let shoulder = grow(
            &mut body,
            chest,
            &name("shoulder"),
            joint(side * 0.42, 1.82, 0.0, 0.2),
        );
        let arm = grow(
            &mut body,
            shoulder,
            &name("arm"),
            joint(side * 0.62, 1.45, 0.02, 0.15),
        );
        let elbow = grow(
            &mut body,
            arm,
            &name("elbow"),
            joint(side * 0.7, 1.15, 0.05, 0.11),
        );
        let hand = grow(
            &mut body,
            elbow,
            &name("hand"),
            joint(side * 0.72, 0.8, 0.15, 0.1),
        );
        body.add_muscle(shoulder, arm, 1.6);
        body.add_muscle(arm, elbow, 2.0);
        body.add_muscle(elbow, hand, 1.2);
        let hip = grow(
            &mut body,
            Armature::ROOT,
            &name("hip"),
            joint(side * 0.24, 0.9, 0.0, 0.26),
        );
        let knee = grow(
            &mut body,
            hip,
            &name("knee"),
            joint(side * 0.28, 0.5, 0.04, 0.17),
        );
        let ankle = grow(
            &mut body,
            knee,
            &name("ankle"),
            joint(side * 0.28, 0.1, 0.0, 0.1),
        );
        grow(
            &mut body,
            ankle,
            &name("foot"),
            joint(side * 0.3, 0.05, 0.22, 0.08),
        );
        body.add_muscle(hip, knee, 1.8);
        body.add_muscle(knee, ankle, 1.4);
        for (joint, fat) in [(arm, 0.5), (hip, 0.7), (knee, 0.4)] {
            body.set_fat_at(joint, fat);
        }
    }
    body.set_fat(0.5);
    body.set_fat_at(belly, 1.0);
    body.set_fat_at(chest, 0.6);
    body.set_jiggle(0.7);
    body
}

/// A long dragon with about this many parts: a spine with spikes, a frill and ribs, legs with
/// clawed toes, wings with skin between their fingers, teeth, and plates along its back. It
/// is there to find out what gets slow when a creature has a great many parts.
pub fn dragon(parts: usize) -> Armature {
    // What does not get more with its length, and what each stretch of the spine has.
    const FIXED: usize = 190;
    const EACH: usize = 13;
    let length = (parts.saturating_sub(FIXED) / EACH).max(12);
    let bone = |front| Bone {
        front,
        ..Bone::default()
    };
    let hard = |front| Bone {
        front,
        solid: 1.0,
        ..Bone::default()
    };
    let gap = 0.16;
    // Thick in the middle, with a long neck and a longer tail.
    let girth = |i: usize| {
        let along = i as f32 / length as f32;
        0.03 + 0.11 * (along * TAU / 2.0).sin().max(0.0).powf(0.6)
    };
    let at = |i: f32| {
        let wave = 0.25 * (0.35 * i).sin();
        Vec3::new(wave, 0.9 + 0.12 * (0.2 * i).cos(), gap * i)
    };
    let joint = |at: Vec3, radius: f32| Joint::new(at, radius, 0.5 * radius);
    let mut body = Armature::new("spine.0", joint(at(0.0), girth(0)));
    let mut spine = vec![Armature::ROOT];
    for i in 1..=length {
        let name = format!("spine.{i}");
        let next = joint(at(i as f32), girth(i));
        spine.push(body.grow(spine[i - 1], name, next, bone(Vec3::Y)));
    }
    for i in 1..length {
        let (here, radius) = (at(i as f32 - 0.5), girth(i));
        let host = Some((spine[i], 0.5));
        let side = (at(i as f32) - at(i as f32 - 1.0))
            .cross(Vec3::Y)
            .normalize();
        // A spike on the back.
        let root = body.sprout(
            spine[i - 1],
            host,
            format!("spike.{i}"),
            joint(here + Vec3::Y * radius, 0.3 * radius),
        );
        let tip = joint(
            here + Vec3::new(0.0, 2.2 * radius, -0.6 * radius),
            0.04 * radius,
        );
        body.grow(root, format!("spike.{i}.tip"), tip, hard(Vec3::Z));
        // Thorns on both sides, and ribs where the body is thick.
        for (way, name) in [(1.0, "left"), (-1.0, "right")] {
            let out = side * way;
            let root = body.sprout(
                spine[i - 1],
                host,
                format!("thorn.{name}.{i}"),
                joint(here + out * radius, 0.2 * radius),
            );
            let tip = joint(
                here + out * 1.9 * radius + Vec3::Y * 0.3 * radius,
                0.03 * radius,
            );
            body.grow(root, format!("thorn.{name}.{i}.tip"), tip, hard(Vec3::Y));
            if i % 2 == 0 {
                let down = |share: f32| {
                    here + out * radius * (0.9 * (1.0 - share * share)) - Vec3::Y * radius * share
                };
                let mut last = body.sprout(
                    spine[i - 1],
                    host,
                    format!("rib.{name}.{i}"),
                    joint(down(0.0), 0.16 * radius),
                );
                for (part, share) in [(1, 0.5), (2, 0.9)] {
                    let next = joint(down(share), 0.14 * radius);
                    last = body.grow(last, format!("rib.{name}.{i}.{part}"), next, bone(Vec3::Z));
                }
            }
        }
        // A ray of the frill along the back, with skin to the one before it.
        if i % 2 == 1 {
            let root = body.sprout(
                spine[i - 1],
                host,
                format!("frill.{i}.0"),
                joint(here + Vec3::new(0.0, 0.8 * radius, 0.3 * gap), 0.1 * radius),
            );
            let middle = joint(
                here + Vec3::new(0.0, 1.6 * radius, 0.5 * gap),
                0.07 * radius,
            );
            let middle = body.grow(root, format!("frill.{i}.1"), middle, bone(Vec3::Z));
            let tip = joint(
                here + Vec3::new(0.0, 2.4 * radius, 0.8 * gap),
                0.04 * radius,
            );
            body.grow(middle, format!("frill.{i}.2"), tip, bone(Vec3::Z));
            if i >= 3 {
                let spot = |ray: usize, part: u32, along: f32| {
                    Root::on(format!("frill.{ray}.{part}"), along)
                };
                body.add_web(Web {
                    name: format!("frill.web.{i}").into(),
                    sides: [i - 2, i].map(|ray| vec![spot(ray, 1, 0.0), spot(ray, 2, 0.9)]),
                    thickness: 0.004,
                    hollow: 0.3,
                    hangs: false,
                });
            }
        }
    }

    // Legs with three clawed toes each, a third and two thirds along.
    for (leg, share) in [(0, 0.3), (1, 0.3), (2, 0.62), (3, 0.62)] {
        let i = ((length as f32 * share) as usize).clamp(1, length - 1);
        let way = if leg % 2 == 0 { 1.0 } else { -1.0 };
        let (from, radius) = (at(i as f32 - 0.5), girth(i));
        let out = |x: f32, y: f32, z: f32| from + Vec3::new(way * x, y, z);
        let name = |joint: &str| format!("leg{leg}.{joint}");
        let mut last = body.sprout(
            spine[i - 1],
            Some((spine[i], 0.5)),
            name("hip"),
            joint(out(radius, 0.0, 0.0), 0.6 * radius),
        );
        let mut joints = Vec::new();
        for (part, to, thick) in [
            ("thigh", out(0.3, -0.1, 0.05), 0.45),
            ("knee", out(0.45, -0.35, -0.05), 0.32),
            ("ankle", out(0.5, -0.7, 0.05), 0.2),
            ("foot", out(0.52, -0.82, 0.15), 0.16),
        ] {
            last = body.grow(last, name(part), joint(to, thick * radius), bone(Vec3::Z));
            joints.push(last);
        }
        body.add_muscle(joints[0], joints[1], 1.6);
        body.add_muscle(joints[1], joints[2], 1.3);
        for toe in 0..3 {
            let spread = 0.07 * (toe as f32 - 1.0);
            let mut last = joints[3];
            for (part, reach, thick) in [(0, 0.08, 0.1), (1, 0.15, 0.08)] {
                let to = out(0.52 + spread * reach * 10.0, -0.84, 0.15 + reach);
                last = body.grow(
                    last,
                    name(&format!("toe{toe}.{part}")),
                    joint(to, thick * radius),
                    bone(Vec3::Y),
                );
            }
            let claw = joint(out(0.52 + spread * 2.4, -0.88, 0.4), 0.01 * radius);
            body.grow(last, name(&format!("toe{toe}.claw")), claw, hard(Vec3::Y));
        }
    }

    // Wings: an arm with five fingers, and skin from each to the next.
    let shoulder = ((length as f32 * 0.38) as usize).clamp(1, length - 1);
    for (way, wing) in [(1.0, "left"), (-1.0, "right")] {
        let (from, radius) = (at(shoulder as f32 - 0.5), girth(shoulder));
        let out = |x: f32, y: f32, z: f32| from + Vec3::new(way * x, y, z);
        let name = |joint: &str| format!("wing.{wing}.{joint}");
        let mut last = body.sprout(
            spine[shoulder - 1],
            Some((spine[shoulder], 0.5)),
            name("root"),
            joint(out(0.5 * radius, radius, 0.0), 0.4 * radius),
        );
        for (part, to, thick) in [
            ("arm", out(0.5, 0.5, -0.1), 0.3),
            ("wrist", out(1.0, 0.75, 0.1), 0.2),
        ] {
            last = body.grow(last, name(part), joint(to, thick * radius), bone(Vec3::Y));
        }
        for finger in 0..5 {
            let turn = 0.5 * finger as f32;
            let reach = |far: f32| {
                out(
                    1.0 + far * turn.cos(),
                    0.75 - 0.3 * far * turn.sin(),
                    0.1 + far * turn.sin(),
                )
            };
            let mut last = last;
            for (part, far) in [(0, 0.05), (1, 0.6), (2, 1.2), (3, 1.7)] {
                let thick = 0.1 - 0.02 * part as f32;
                last = body.grow(
                    last,
                    name(&format!("finger{finger}.{part}")),
                    joint(reach(far), thick * radius),
                    bone(Vec3::Y),
                );
            }
            if finger > 0 {
                let spot = |finger: usize, part: u32, along: f32| {
                    Root::on(name(&format!("finger{finger}.{part}")), along)
                };
                body.add_web(Web {
                    name: name(&format!("web{finger}")).into(),
                    sides: [finger - 1, finger]
                        .map(|finger| vec![spot(finger, 1, 0.0), spot(finger, 3, 0.9)]),
                    thickness: 0.005,
                    hollow: 0.35,
                    hangs: false,
                });
            }
        }
    }

    // Teeth along both sides of the snout, and two horns.
    let head = at(length as f32);
    for tooth in 0..20 {
        let (way, row) = (if tooth % 2 == 0 { 1.0 } else { -1.0 }, (tooth / 2) as f32);
        let radius = girth(length);
        let from = head + Vec3::new(way * 0.7 * radius, -0.6 * radius, -0.05 * row);
        let root = body.sprout(
            spine[length - 1],
            Some((spine[length], 0.9)),
            format!("tooth.{tooth}"),
            joint(from, 0.15 * radius),
        );
        let tip = joint(from - Vec3::Y * 0.8 * radius, 0.02 * radius);
        body.grow(root, format!("tooth.{tooth}.tip"), tip, hard(Vec3::Z));
    }
    for (way, horn) in [(1.0, "left"), (-1.0, "right")] {
        let radius = girth(length);
        let from = head + Vec3::new(way * 0.6 * radius, 0.7 * radius, -0.1);
        let mut last = body.sprout(
            spine[length - 1],
            Some((spine[length], 0.8)),
            format!("horn.{horn}"),
            joint(from, 0.4 * radius),
        );
        for part in 1..=3 {
            let reach = part as f32;
            let to = from
                + Vec3::new(
                    way * 0.03 * reach,
                    0.12 * reach,
                    -0.1 * reach * reach.sqrt(),
                );
            last = body.grow(
                last,
                format!("horn.{horn}.{part}"),
                joint(to, (0.4 - 0.12 * reach) * radius),
                hard(Vec3::Y),
            );
        }
    }

    // A plate on the back of every other stretch of the spine.
    let bare = body.compile().expect("it is valid");
    for i in (2..length).step_by(2) {
        let (here, radius) = (at(i as f32), girth(i));
        let stroke = (0..24).map(|step| {
            let (sin, cos) = (step as f32 * TAU / 23.0).sin_cos();
            let above = here + Vec3::new(0.5 * radius * cos, 3.0 * radius, 0.3 * gap * sin);
            bare.raycast(above, -Vec3::Y)
        });
        let stroke: Vec<Vec3> = stroke.flatten().collect();
        if let Some(plate) = Plate::drawn(format!("scute.{i}"), &bare, &stroke) {
            body.add_plate(plate);
        }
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

    #[test]
    fn the_ogre_and_the_dragon_are_whole() {
        let ogre = fat_ogre().compile().unwrap();
        assert!(ogre.parts().len() > 15);
        let dragon = dragon(2000);
        let flesh = dragon.compile().unwrap();
        let count = flesh.parts().len() + flesh.plates().len();
        assert!((1700..=2400).contains(&count), "{count} parts");
        assert!(dragon.webs().len() > 40 && flesh.plates().len() > 40);
    }
}
