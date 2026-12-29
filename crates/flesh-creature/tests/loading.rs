use flesh_creature::{Body, Library, LoadError};
use flesh_kernel::{TaperedCapsule, Vec3};
use std::path::Path;

const STALKER: &str = "../flesh-syntax/tests/fixtures/gaunt_stalker.flesh";

fn library(source: &str) -> Library {
    let mut library = Library::default();
    library.add("test.flesh", source).unwrap();
    library
}

fn build(source: &str, name: &str) -> Body {
    library(source).creature(name).unwrap().build()
}

fn messages(body: &Body) -> Vec<String> {
    body.notices.iter().map(|n| n.message.clone()).collect()
}

/// Every bone's name and resting shape, from the root outward.
fn bones(body: &Body) -> Vec<(String, TaperedCapsule)> {
    let field = body.armature.as_ref().unwrap().compile().unwrap();
    field
        .parts()
        .iter()
        .map(|p| (p.name.to_string(), p.rest.clone()))
        .collect()
}

fn bone(body: &Body, name: &str) -> TaperedCapsule {
    bones(body)
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

#[track_caller]
fn assert_near(a: Vec3, b: Vec3) {
    assert!(a.distance(b) < 1e-5, "{a} is not {b}");
}

/// A spline from the origin to (0, 1, 0), with extra lines in its block.
fn stick(name: &str, extra: &str) -> String {
    format!("spline {name} {{\n points = [(0, 0, 0), (0, 1, 0)]\n radius = 0.1\n {extra}\n }}\n")
}

#[test]
fn the_stalker_grows_a_spine() {
    let mut library = Library::default();
    let name = library.open(Path::new(STALKER)).unwrap();
    assert_eq!(name, "gaunt_stalker");
    let mut stalker = library.creature(&name).unwrap();
    let sliders: Vec<_> = stalker.sliders().iter().map(|s| s.name()).collect();
    assert_eq!(
        sliders,
        [
            "starvation",
            "mutation",
            "jaw_gape",
            "spine_hunch",
            "snarl_left"
        ]
    );

    let body = stalker.build();
    assert_eq!(bones(&body).len(), 12);
    let middle = bone(&body, "spine.1");
    assert_near(middle.end(), Vec3::new(0.0, 1.35, -0.08 * 0.6));
    // The formula thins the middle, and then so does the reaction.
    let radius = 0.16 - 0.04 * 0.72 - 0.72 * 0.045;
    assert!((middle.radii()[1] - radius).abs() < 1e-6);
    assert!((middle.sections()[1].aspect - 1.35).abs() < 1e-6);
    assert_near(
        bone(&body, "spine.2").end(),
        Vec3::new(0.0, 1.72, 0.14 * 0.6),
    );

    // Straightening the back stops at the slider's lower bound of 0.1.
    assert!(stalker.set_slider("spine_hunch", 0.0));
    assert_near(
        bone(&stalker.build(), "spine.2").end(),
        Vec3::new(0.0, 1.72, 0.014),
    );
    assert!(!stalker.set_slider("wings", 1.0));
}

#[test]
fn the_stalker_says_what_is_missing() {
    let mut library = Library::default();
    let name = library.open(Path::new(STALKER)).unwrap();
    let body = library.creature(&name).unwrap().build();
    assert_eq!(
        messages(&body),
        [
            "`base_biped` was not found, so `gaunt_stalker` is built without it",
            "`trait_emaciated` was not found, so `gaunt_stalker` is built without it",
            "`trait_exposed_skull` was not found, so `gaunt_stalker` is built without it",
            "`spinal_ridge` is a pin_line, which cannot be drawn yet",
            "`cranium` is a plate, which cannot be drawn yet",
            "`cheek_necrosis` is a void, which cannot be drawn yet",
            "`jaw_membrane` is a tarp, which cannot be drawn yet",
            "`cranium.mandible.pitch` cannot react yet",
            "`layer(\"rib_prominence\")` cannot react yet",
            "`layer(\"mutated_growths\")` cannot react yet",
            "`layer(\"brow_furrow\")` cannot react yet",
        ]
    );
    assert!(body.notices[3].to_string().ends_with(
        "gaunt_stalker.flesh:41:5: `spinal_ridge` is a pin_line, which cannot be drawn yet"
    ));
}

#[test]
fn layers_stack_in_order() {
    let source = format!(
        "creature kid : parent + thin + thinner {{
            params {{ girth = 0.5 }}
            anatomy {{ spline spine {{ radius += 0.01 }} }}
        }}
        creature parent {{
            params {{ girth = 1 [0 .. 0.4] }}
            anatomy {{ {} }}
        }}
        trait thin {{ anatomy {{ spline spine {{ radius *= 0.5\n aspect = 2 }} }} }}
        trait thinner {{ anatomy {{ spline spine {{ radius *= 0.5\n aspect = girth }} }} }}",
        stick("spine", "")
    );
    let body = build(&source, "kid");
    assert_eq!(messages(&body), [""; 0]);
    let spine = bone(&body, "spine.1");
    assert!((spine.radii()[1] - 0.0275).abs() < 1e-6);
    // The last trait wins, and the inherited bounds still hold the slider.
    assert!((spine.sections()[1].aspect - 0.4).abs() < 1e-6);
}

#[test]
fn a_base_inherited_twice_counts_once() {
    let source = format!(
        "creature a {{ anatomy {{ {} }} }}
        trait half {{ anatomy {{ spline spine {{ radius *= 0.5 }} }} }}
        creature b : a + half {{}}
        creature c : b + half {{}}",
        stick("spine", "")
    );
    assert!((bone(&build(&source, "c"), "spine.1").radii()[0] - 0.05).abs() < 1e-6);
}

#[test]
fn a_trait_works_on_the_body_that_lists_it() {
    let source = format!(
        "creature a : skinny {{ anatomy {{ {} }} }}
        trait skinny {{ anatomy {{ spline spine {{ radius *= 0.5\n aspect = 3 }} }} }}",
        stick("spine", "aspect = 2")
    );
    let body = build(&source, "a");
    assert_eq!(messages(&body), [""; 0]);
    let spine = bone(&body, "spine.1");
    assert!((spine.radii()[1] - 0.05).abs() < 1e-6);
    // What the creature sets for itself beats what a trait sets.
    assert!((spine.sections()[1].aspect - 2.0).abs() < 1e-6);
}

#[test]
fn a_trait_fits_a_creature_without_its_parts() {
    let source = format!(
        "creature blob : skinny {{ anatomy {{ {} }} }}
        trait skinny {{ anatomy {{ spline tail {{ radius *= 0.5 }}\n plate body {{ x = 1 }} }} }}",
        stick("body", "")
    );
    let body = build(&source, "blob");
    assert_eq!(
        messages(&body),
        [
            "this spline replaces the plate called `body`",
            "there is no spline `tail` with a `radius` to adjust, so this is ignored",
        ]
    );
    assert_eq!(bones(&body).len(), 6);
}

#[test]
fn limbs_follow_their_parent() {
    // The horn comes before the spine it grows from.
    let source = format!(
        "creature c {{ anatomy {{
            spline horn {{ parent = spine.tip\n points = [(0, 0, 0), (0.5, 0, 0)]\n radius = [0.05, 0] }}
            spline rib {{ parent = spine.points[1]\n points = [(0, 0, 0.1)]\n radius = 0.02 }}
            {}
            spline lost {{ parent = tail.tip\n points = [(0, 0, 0)]\n radius = 1 }}
            spline loose {{ points = [(0, 0, 0)]\n radius = 1 }}
        }} }}",
        stick("spine", "points = [(0, 0, 0), (0, 1, 0), (0, 2, 0)]")
    );
    let body = build(&source, "c");
    assert_near(bone(&body, "horn.0").end(), Vec3::new(0.0, 2.0, 0.0));
    assert_near(bone(&body, "horn.1").end(), Vec3::new(0.5, 2.0, 0.0));
    assert_near(bone(&body, "rib.0").end(), Vec3::new(0.0, 1.0, 0.1));
    assert_eq!(
        messages(&body),
        [
            "`lost` cannot find its parent `tail.tip`, so it is not drawn",
            "`loose` has no parent to join it to the body, so it is not drawn",
        ]
    );
}

#[test]
fn formulas() {
    let radius = |formula: &str| {
        let body = build(
            &format!(
                "creature c {{ params {{ s = 0.5\n u = s * 2 }} anatomy {{ {} }} }}",
                stick("spine", &format!("radius = {formula}"))
            ),
            "c",
        );
        match body.notices.first() {
            Some(notice) => Err(notice.message.clone()),
            None => Ok(bone(&body, "spine.1").radii()[1]),
        }
    };
    for (formula, expected) in [
        ("lerp(0.1, 0.3, s)", 0.2),
        ("clamp(s, 0, 0.2)", 0.2),
        ("smoothstep(0, 1, s)", 0.5),
        ("min(s, 0.3) + max(0, -1)", 0.3),
        ("floor(1.9) - abs(-s)", 0.5),
        ("u / 4", 0.25),
        ("[1, 2, 3] * 0.1", 0.3),
        // A radius can never vanish or turn inside out.
        ("s - 9", 0.0005),
    ] {
        let result = radius(formula).unwrap();
        assert!((result - expected).abs() < 1e-6, "{formula} gave {result}");
    }
    for (formula, expected) in [
        ("s / 0", "this divides by zero"),
        ("hunger * 2", "there is no slider called `hunger`"),
        ("wobble(1)", "there is no function called `wobble`"),
        ("lerp(1, 2)", "`lerp` takes 3 plain values"),
        ("floor(\"a\")", "`\"a\"` is not a number"),
        (
            "[1, 2] + [1, 2, 3]",
            "a list of 2 does not match a list of 3",
        ),
    ] {
        assert_eq!(radius(formula), Err(expected.into()), "{formula}");
    }
}

#[test]
fn curves_pass_smoothly_through_their_points() {
    let points = "points = [(0, 0, 0), (0, 0.5, 0.2), (0, 0.6, 0.9)]\n radius = [0.1, 0.05]";
    let source = format!("creature c {{ anatomy {{ {} }} }}", stick("spine", points));
    let bones = bones(&build(&source, "c"));
    assert_near(bones[5].1.end(), Vec3::new(0.0, 0.5, 0.2));
    // Two radii spread over three points put the middle one halfway.
    assert!((bones[5].1.radii()[1] - 0.075).abs() < 1e-6);
    for pair in bones.windows(2) {
        let along = |b: &TaperedCapsule| (b.end() - b.start()).normalize();
        let turn = along(&pair[0].1)
            .angle_between(along(&pair[1].1))
            .to_degrees();
        assert!(turn < 25.0, "{} turns {turn} degrees", pair[1].0);
    }
}

#[test]
fn hopeless_files_are_refused() {
    let looped = library("creature a : b {} creature b : a {}");
    assert!(matches!(looped.creature("a"), Err(LoadError::Loop(name)) if name == "a"));
    assert!(matches!(looped.creature("z"), Err(LoadError::NotFound(_))));
    let error = Library::default()
        .add("bad.flesh", "creature {")
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "bad.flesh:1:10: expected a creature name, found `{`"
    );
    assert!(build("creature a {}", "a").armature.is_none());
}

#[test]
fn bases_are_found_in_the_same_folder() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bases");
    std::fs::create_dir_all(&folder).unwrap();
    let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
    write("imp.flesh", "creature imp : middle {}");
    write("middle.flesh", "creature middle : base {}");
    write(
        "base.flesh",
        &format!("creature base {{ anatomy {{ {} }} }}", stick("spine", "")),
    );
    let mut library = Library::default();
    let name = library.open(&folder.join("imp.flesh")).unwrap();
    let body = library.creature(&name).unwrap().build();
    assert_eq!(messages(&body), [""; 0]);
    assert_eq!(bones(&body).len(), 6);
}

#[test]
fn fat_is_for_the_whole_creature_and_can_react() {
    let source = "creature a {
  params { hunger = 0.5 [0 .. 1] }
  anatomy {
    bone body { points = [(0, 0, 0), (0, 1, 0)]
      radius = 0.1
    }
    layer fat { amount = 0.3 }
    layer paint { amount = 0.3 }
  }
  react { fat.amount -= hunger * 2 }
}";
    let library = library(source);
    let mut creature = library.creature("a").unwrap();
    let fat = |body: &Body| body.armature.as_ref().unwrap().fat();
    let body = creature.build();
    assert!((fat(&body) + 0.7).abs() < 1e-6);
    // Other layers still cannot be drawn.
    assert_eq!(messages(&body).len(), 1);
    assert!(creature.set_slider("hunger", 1.0));
    assert_eq!(fat(&creature.build()), -1.0);
}

#[test]
fn flesh_can_be_loose() {
    let bone = "bone body { points = [(0, 0, 0), (0, 1, 0)]
      radius = 0.1
    }";
    let jiggle = |layer: &str, react: &str| {
        let source = format!(
            "creature a {{ params {{ age = 0.5 [0 .. 1] }}\n anatomy {{ {bone}\n {layer} }}\n {react} }}"
        );
        let body = build(&source, "a");
        (messages(&body).len(), body.armature.unwrap().jiggle())
    };
    assert_eq!(jiggle("", ""), (0, 0.0));
    assert_eq!(jiggle("layer fat { jiggle = 0.3 }", ""), (0, 0.3));
    assert_eq!(jiggle("layer fat { jiggle = 7 }", ""), (0, 1.0));
    assert_eq!(jiggle("layer fat { jiggle = [1, 2] }", ""), (1, 0.0));
    let old = jiggle("layer fat { jiggle = 0.25 }", "react { fat.jiggle += age }");
    assert_eq!(old, (0, 0.75));
}

#[test]
fn a_head_covers_the_end_of_a_limb() {
    let creature = |head: &str| {
        let neck = stick("neck", "");
        let snout = "bone snout {\n parent = neck.points[1]\n points = [(0, 0, 0), (0, 0, 0.3)]\n radius = 0.02\n }";
        build(
            &format!("creature a {{ anatomy {{ {neck} {snout}\n {head}\n }} }}"),
            "a",
        )
    };
    let body = creature("head face { parent = snout.points[1] }");
    assert_eq!(messages(&body), [""; 0]);
    let armature = body.armature.unwrap();
    assert_eq!(&*armature.heads()[0].home, "snout.1");
    let field = armature.compile().unwrap();
    // The cheeks are much wider than the bone.
    assert!(field.distance(Vec3::new(0.05, 1.0, 0.1)).value < 0.0);

    let body = creature("head face { parent = tail.points[1] }");
    let message = "`face` cannot find its parent `tail.points[1]`, so it is not drawn";
    assert_eq!(messages(&body), [message]);
    let body = creature("head face {\n parent = snout.points[1]\n shape = 3\n }");
    let message = "`face` needs the name of a piece for its `shape`, so it is not drawn";
    assert_eq!(messages(&body), [message]);
    let body = creature("head face {\n parent = snout.points[1]\n shape = unicorn\n }");
    let message = "`face` is not shown, because the ready-made piece `unicorn` is missing. It is \
                   still in the creature's file and comes back with `unicorn.flesh`";
    assert_eq!(messages(&body), [message]);
}

#[test]
fn a_head_can_have_any_skin() {
    let creature = |head: &str| {
        let neck = stick("neck", "");
        build(
            &format!(
                "creature a {{ anatomy {{ {neck}
                head face {{ parent = neck.points[1]\n {head}\n }} }} }}"
            ),
            "a",
        )
    };
    let skin = "skin = [[0.1, 0.1, 0.2, 0.1], [0.1, 0.1, 0.2, 0.1],
        [0.1, 0.1, 0.2, 0.1], [0.1, 0.1, 0.2, 0.1], [0.1, 0.1, 0.2, 0.1]]";
    let body = creature(&format!(
        "{skin}\n ends = [0.2, 0.1]\n overhang = [0, 0.1]\n teeth_upper = [1, 3]
        mouth_hinge = [0.1, 0.02]\n mouth_lips = [0, 0.01, 0.02, 0.01]
        mouth_color = #ff0000\n teeth_color = #ffff00"
    ));
    assert_eq!(messages(&body), [""; 0]);
    let armature = body.armature.unwrap();
    let head = &armature.heads()[0];
    assert_eq!([head.map.radii().len(), head.map.spokes()], [20, 4]);
    assert_eq!(head.map.ends(), [0.2, 0.1]);
    assert_eq!(head.overhang, [0.0, 0.1]);
    let mouth = head.mouth.unwrap();
    assert_eq!(mouth.hinge.to_array(), [0.1, 0.02]);
    assert_eq!(mouth.color.to_array(), [1.0, 0.0, 0.0]);
    assert_eq!(mouth.ivory.to_array(), [1.0, 1.0, 0.0]);
    assert_eq!([mouth.bends as f32, mouth.lips[2]], [4.0, 0.02]);
    // The last number goes for the rest of the teeth.
    assert_eq!(mouth.longer[0][..3], [1.0, 3.0, 3.0]);
    assert_eq!(mouth.longer[1][5], 1.0);

    for odd in ["[[1, 2], [1, 2]]", "[1, 2, 3]", "[[1, 1, 1, 1], [1]]", "[]"] {
        let body = creature(&format!("skin = {odd}"));
        let message = "`face` needs a `skin` of even rows of numbers above 0, so it is not drawn";
        assert_eq!(messages(&body), [message]);
    }
}
