//! Edits must do what they say and leave the rest of the file untouched.

use flesh_syntax::ast::{Creature, Expr, File, Item};
use flesh_syntax::{Edit, EditError, Node, Num, Tree, parse};

const STALKER: &str = include_str!("fixtures/gaunt_stalker.flesh");

fn tree(source: &str) -> Tree {
    let parsed = parse(source);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    parsed.tree
}

fn creature(tree: &Tree) -> Creature<'_> {
    let Some(Item::Creature(c)) = File::new(tree).items().next() else {
        panic!()
    };
    c
}

fn primitive<'t>(tree: &'t Tree, name: &str) -> Node<'t> {
    creature(tree)
        .primitives()
        .find(|p| p.name() == Some(name))
        .unwrap()
        .node()
}

fn property<'t>(tree: &'t Tree, part: &str, name: &str) -> Node<'t> {
    let part = creature(tree)
        .primitives()
        .find(|p| p.name() == Some(part))
        .unwrap();
    part.properties()
        .find(|a| a.target().unwrap().text() == name)
        .unwrap()
        .value()
        .unwrap()
}

fn items(node: Node<'_>) -> Vec<Node<'_>> {
    match node.expr() {
        Some(Expr::List(items) | Expr::Tuple(items)) => items,
        other => panic!("{other:?}"),
    }
}

/// Applies one edit to a property written as `x = value` and returns the value.
fn nudge(value: &str, delta: impl Into<Num>) -> Option<String> {
    let tree = tree(&format!(
        "creature c {{ anatomy {{ bone b {{ x = {value} }} }} }}"
    ));
    let edit = Edit::nudge(property(&tree, "b", "x"), delta)?;
    let edited = tree.apply(vec![edit]).unwrap();
    Some(property(&edited, "b", "x").text())
}

#[test]
fn nudging_keeps_formulas() {
    for (value, delta, expected) in [
        ("0.1", 0.2, "0.3"),
        ("0.60", -0.7, "-0.1"),
        ("-0.03", 0.03, "0"),
        ("hunch", 0.02, "hunch + 0.02"),
        ("-0.08 * hunch", -0.02, "-0.08 * hunch - 0.02"),
        ("-0.08 * hunch - 0.02", 0.05, "-0.08 * hunch + 0.03"),
        ("a + 0.3", -0.3, "a"),
        ("a + -0.1", 0.3, "a + 0.2"),
        ("a - (b * 2)", 0.1, "a - (b * 2) + 0.1"),
        ("f(a)", 0.00001234, "f(a) + 0.0000123"),
    ] {
        assert_eq!(
            nudge(value, delta).as_deref(),
            Some(expected),
            "{value} by {delta}"
        );
    }
    assert_eq!(
        nudge("14deg", Num::degrees(-20.0)).as_deref(),
        Some("-6deg")
    );
    assert_eq!(
        nudge("jaw * 42deg", Num::degrees(5.0)).as_deref(),
        Some("jaw * 42deg + 5deg")
    );
}

#[test]
fn impossible_nudges_are_refused() {
    for value in ["(1, 2)", "[1]", "\"a\"", "true", "#FFFFFF", "14deg"] {
        assert_eq!(nudge(value, 1.0), None, "{value}");
    }
    assert_eq!(nudge("1", f64::NAN), None);
    assert_eq!(nudge("a", f64::INFINITY), None);

    // Changing part of a formula could change what the rest means.
    let tree = tree("creature c { anatomy { bone b { x = a * 2 } } }");
    let Some(Expr::Binary { rhs, .. }) = property(&tree, "b", "x").expr() else {
        panic!()
    };
    assert_eq!(Edit::nudge(rhs, 1.0), None);
    assert_eq!(Edit::replace(rhs, "3 + 4"), None);
}

#[test]
fn numbers_look_hand_written() {
    for (value, text) in [
        (0.1 + 0.2, "0.3"),
        (1.0, "1"),
        (100.0, "100"),
        (-0.00000000000001_f64 * 0.0, "0"),
        (0.123456, "0.1235"),
        (0.000123456, "0.000123"),
        (99999.99999, "100000"),
    ] {
        assert_eq!(Num::from(value).to_string(), text);
    }
}

#[test]
fn dragging_a_joint_changes_one_line() {
    let tree = tree(STALKER);
    let middle = items(items(property(&tree, "spine", "points"))[1]);
    let edits = [0.05, 0.1, -0.02]
        .iter()
        .zip(&middle)
        .map(|(d, n)| Edit::nudge(*n, *d).unwrap());
    let edited = tree.apply(edits.collect()).unwrap();
    assert_eq!(
        edited.text(),
        STALKER.replace(
            "(0, 1.35, -0.08 * spine_hunch)",
            "(0.05, 1.45, -0.08 * spine_hunch - 0.02)"
        )
    );
}

#[test]
fn setting_a_property_replaces_or_adds_a_line() {
    let old = tree(STALKER);
    let spine = primitive(&old, "spine");
    let edits = vec![
        Edit::set_property(spine, "softness", Num::from(0.12)).unwrap(),
        Edit::set_property(spine, "elasticity", 0.5).unwrap(),
    ];
    let expected = STALKER
        .replace("softness        = 0.08", "softness        = 0.12")
        .replacen(
            "      material        = pale_skin\n",
            "      material        = pale_skin\n      elasticity      = 0.5\n",
            1,
        );
    assert_eq!(old.apply(edits).unwrap().text(), expected);

    for (before, after) in [
        ("bone b {}", "bone b {\n  x = 1\n}"),
        ("bone b { y = 2 }", "bone b { y = 2\n  x = 1\n}"),
        (
            "bone b {\n  y = 2 // why\n}",
            "bone b {\n  y = 2 // why\n  x = 1\n}",
        ),
        (
            "bone b {\n  long *= 2\n}",
            "bone b {\n  long *= 2\n  x     = 1\n}",
        ),
        ("bone b {\n  x *= 2\n}", "bone b {\n  x = 1\n}"),
        ("bone b { // hi\n}", "bone b { // hi\n  x = 1\n}"),
    ] {
        for newline in ["\n", "\r\n"] {
            let wrap = |part: &str| {
                format!("creature c {{ anatomy {{\n{part}\n}} }}").replace('\n', newline)
            };
            let old = tree(&wrap(before));
            let edit = Edit::set_property(primitive(&old, "b"), "x", 1).unwrap();
            assert_eq!(old.apply(vec![edit]).unwrap().text(), wrap(after));
        }
    }
}

#[test]
fn adding_a_primitive() {
    let props = [("parent", "cranium"), ("r0", "0.04")];
    let old = tree(STALKER);
    let edit = Edit::add_primitive(creature(&old), "bone", "horn", &props).unwrap();
    let expected = STALKER.replace(
        "      material        = wet_fascia\n    }\n  }\n",
        "      material        = wet_fascia\n    }\n\n    bone horn {\n      parent = cranium\n      r0     = 0.04\n    }\n  }\n",
    );
    assert_ne!(expected, STALKER);
    assert_eq!(old.apply(vec![edit]).unwrap().text(), expected);

    let bare = tree("creature c : base {}\n");
    let edit = Edit::add_primitive(creature(&bare), "bone", "horn", &props[..1]).unwrap();
    assert_eq!(
        bare.apply(vec![edit]).unwrap().text(),
        "creature c : base {\n  anatomy {\n    bone horn {\n      parent = cranium\n    }\n  }\n}\n"
    );
}

#[test]
fn removing_a_part() {
    let old = tree(STALKER);
    let start = STALKER.find("    void cheek_necrosis").unwrap();
    let end = STALKER.find("    tarp jaw_membrane").unwrap();
    let expected = [&STALKER[..start], &STALKER[end..]].concat();
    let edited = old
        .apply(vec![Edit::remove(primitive(&old, "cheek_necrosis"))])
        .unwrap();
    assert_eq!(edited.text(), expected);

    for (before, after) in [
        (
            "// keep\n\n// horn\nbone b {} // spiky\n\nbone c {}",
            "// keep\n\nbone c {}",
        ),
        ("bone b {}\n\nbone c {}", "bone c {}"),
        ("bone c {}\n\nbone b {}", "bone c {}"),
        ("bone b {} bone c {}", " bone c {}"),
    ] {
        let wrap = |body: &str| format!("creature x {{ anatomy {{\n{body}\n}} }}");
        let old = tree(&wrap(before));
        let edited = old.apply(vec![Edit::remove(primitive(&old, "b"))]).unwrap();
        assert_eq!(edited.text(), wrap(after), "{before}");
    }
}

#[test]
fn harmful_edits_are_refused() {
    let old = tree(STALKER);
    let softness = property(&old, "spine", "softness");
    let broken = vec![Edit::replace(softness, "0.1 }").unwrap()];
    assert!(matches!(old.apply(broken), Err(EditError::Invalid(_))));
    let twice = vec![
        Edit::set(softness, 1.0).unwrap(),
        Edit::set(softness, 2.0).unwrap(),
    ];
    assert!(matches!(old.apply(twice), Err(EditError::Overlap)));
}

#[test]
fn numbers_change_like_in_a_file_that_is_read_again() {
    let source = "creature c {\n  anatomy {\n    bone b {\n      x = [(0, -0.25, 1), (2cm, - 3, 4)] // é\n      \
                  y = 1 + 2 * -0.5\n      z = f(0.5, 2)\n    }\n  }\n}\n";
    let old = tree(source);
    let rows = items(property(&old, "b", "x"));
    let numbers: Vec<Node<'_>> = rows.into_iter().flat_map(items).collect();
    for (first, second) in [
        ("0.125", "-7"),
        ("-1", "2"),
        ("3cm", "-0.5"),
        ("a", "1"),
        ("1.", "1e3"),
        ("12", "(1)"),
    ] {
        let edits = [(0, first), (1, second), (4, second)];
        let edits = edits.map(|(i, text)| Edit::replace(numbers[i], text).unwrap());
        let new = old.apply(edits.to_vec()).unwrap();
        let read = tree(&new.text());
        assert_eq!(format!("{new:?}"), format!("{read:?}"), "{first} {second}");
        // Again on top of that.
        let numbers = items(items(property(&new, "b", "x"))[0]);
        let more = new.apply(vec![Edit::replace(numbers[2], "1.75").unwrap()]);
        let more = more.unwrap();
        assert_eq!(format!("{more:?}"), format!("{:?}", tree(&more.text())));
    }
}
