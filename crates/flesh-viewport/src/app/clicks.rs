//! What a click takes hold of, all over a creature with hundreds of small parts.

use std::path::Path;

use super::{App, first_view, start_in};
use crate::{
    desk::Action,
    hand::{Point, Sheet},
    shelf::Creature,
    tools::Tool,
};

/// `FLESH_CLICKS` names another creature to try.
fn mantis() -> App {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/mantis.flesh");
    let path = std::env::var_os("FLESH_CLICKS").map_or(here, Into::into);
    let creature = Creature::open(&path, &[]).unwrap();
    let camera = first_view(&creature.studio, false);
    let mut app = start_in(None, creature, camera, false);
    app.act(Action::GoBack);
    app.set_sheet(Sheet {
        size: [1200, 900],
        scale: 1.0,
    });
    app
}

/// Points all over the creature from three sides, with the hard part that is there.
fn everywhere(app: &mut App, mut look: impl FnMut(&mut App, &str)) {
    for (yaw, pitch) in [(0.0, 0.0), (0.65, 0.05), (-0.9, 0.5)] {
        app.camera = first_view(&app.studio, false);
        app.camera.yaw += yaw;
        app.camera.pitch += pitch;
        for x in (0..1200).step_by(12) {
            for y in (0..900).step_by(12) {
                let at = Point::new(f64::from(x), f64::from(y));
                app.moved(at);
                let hit = app.studio.seen().raycast(app.camera.eye(), app.ray(at));
                let part = hit.and_then(|hit| Some(app.studio.flesh().plate_at(hit)?.name.clone()));
                if let Some(part) = part {
                    look(app, &part);
                }
            }
        }
    }
}

fn limb(joint: &str) -> &str {
    joint.rsplit_once('.').unwrap().0
}

#[test]
fn pose_moves_the_limb_under_the_pointer_and_never_a_spine() {
    let mut app = mantis();
    app.act(Action::Pick(Tool::Pose));
    let limbs = [
        "coxa",
        "thigh",
        "shin",
        "mid_thigh",
        "hind_shin",
        "neck_shield",
    ];
    let small = ["spine", "ridge", "tooth", "claw", "hook", "spur", "plate"];
    let mut counts = [0; 2];
    everywhere(&mut app, |app, part| {
        let handle = app.joint_under_cursor().unwrap();
        let Some(turns) = app.studio.pivot_name(handle) else {
            return;
        };
        let turns = limb(&turns);
        let part = limb(part);
        let is_small = |name: &str| small.iter().any(|small| name.contains(small));
        assert!(!is_small(turns), "{turns} by a click on {part}");
        let is_limb = limbs.iter().any(|limb| {
            part.strip_prefix(limb)
                .is_some_and(|side| ["_left", "_right", ""].contains(&side))
        });
        if is_limb {
            assert_eq!(turns, part);
        } else if ["shin_spine", "hook"]
            .iter()
            .any(|small| part.starts_with(small))
        {
            assert!(turns.starts_with("shin"), "{turns} by a click on {part}");
        }
        counts[0] += usize::from(is_limb);
        counts[1] += usize::from(is_small(part));
    });
    assert!(counts[0] > 50 && counts[1] > 30, "{counts:?}");
}

#[test]
fn a_drag_on_a_leg_bends_that_part_of_it() {
    let mut app = mantis();
    app.act(Action::Pick(Tool::Pose));
    let mut spot = None;
    everywhere(&mut app, |app, part| {
        if part == "shin_left.0" && spot.is_none() {
            spot = Some((app.camera, app.cursor));
        }
    });
    let (camera, from) = spot.unwrap();
    app.camera = camera;
    let names = [
        "shin_left.0",
        "thigh_left.0",
        "coxa_left.0",
        "neck_shield.0",
        "shin_spine5_left.0",
    ];
    let before = names.map(|name| app.studio.turn_of(name));
    super::tests::drag(&mut app, from, Point::new(from.x + 40.0, from.y + 25.0));
    let after = names.map(|name| app.studio.turn_of(name));
    let far: Vec<_> = before
        .iter()
        .zip(after)
        .map(|(a, b)| a.angle_between(b))
        .collect();
    assert!(
        far[0] > 0.05 && far[1..].iter().all(|far| *far < 1e-3),
        "{far:?}"
    );
    // Its limits show, and not those of some spine.
    let turned = app.turned().unwrap();
    assert_eq!(app.studio.handle_name(turned), "shin_left.0");
}

/// The gizmo of a part of a leg used to sit on the chest, because only flesh counted as skin.
#[test]
fn the_handles_of_a_part_are_where_it_starts() {
    let mut app = mantis();
    app.act(Action::Pick(Tool::Select));
    let mut spots = std::collections::BTreeMap::new();
    everywhere(&mut app, |app, part| {
        let place = (app.camera, app.cursor);
        spots.entry(limb(part).to_owned()).or_insert(place);
    });
    let legs = ["coxa", "thigh", "shin", "hook", "mid_shin", "hind_thigh"];
    let mut count = 0;
    for (name, (camera, at)) in spots {
        let Some(kind) = name.strip_suffix("_left") else {
            continue;
        };
        if !legs.contains(&kind) {
            continue;
        }
        count += 1;
        app.act(Action::Deselect);
        app.camera = camera;
        app.moved(at);
        super::tests::drag(&mut app, at, at);
        let first = app.limb_in_hand().unwrap();
        assert_eq!(limb(app.studio.armature().name(first)), name);
        let line = app.studio.limb_outline(first, &app.camera);
        assert!(line.len() > 10);
        let gizmo = app.studio.limb_gizmo(first, &app.camera).unwrap();
        let start = app.camera.locate(app.studio.start_of(first));
        let off = (gizmo.middle[0] - start[0]).hypot(gizmo.middle[1] - start[1]);
        assert!(off < 0.05, "{name}: {off}");
        // A drag takes it along with the pointer, and it stays on the leg.
        let was = app.studio.start_of(first);
        let to = Point::new(at.x + 18.0, at.y + 12.0);
        super::tests::drag(&mut app, at, to);
        let first = app.studio.armature().find(&format!("{name}.0")).unwrap();
        // Or it turned, where a dot was closer.
        let [old, new] = [was, app.studio.start_of(first)].map(|p| app.camera.locate(p));
        let far = (new[0] - old[0]).hypot(new[1] - old[1]);
        assert!(far < 0.04, "{name} went {far}");
        app.act(Action::Undo);
        let first = app.studio.armature().find(&format!("{name}.0")).unwrap();
        assert!(app.studio.start_of(first).distance(was) < 1e-4);
    }
    assert!(count > 3, "{count}");
}
