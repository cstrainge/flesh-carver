//! The two examples from section 7 of the specification.

use flesh_syntax::ast::{AssignOp, Creature, Expr, File, Item, Scatter};
use flesh_syntax::{Node, Tree, parse};

const STALKER: &str = include_str!("fixtures/gaunt_stalker.flesh");
const TEETH: &str = include_str!("fixtures/upper_teeth.flesh");

fn parse_clean(source: &str) -> Tree {
    let parsed = parse(source);
    assert!(parsed.errors.is_empty(), "{:#?}", parsed.errors);
    parsed.tree
}

fn creature(tree: &Tree) -> Creature<'_> {
    match File::new(tree).items().next() {
        Some(Item::Creature(c)) => c,
        other => panic!("expected a creature, got {other:?}"),
    }
}

fn scatter(tree: &Tree) -> Scatter<'_> {
    match File::new(tree).items().next() {
        Some(Item::Scatter(s)) => s,
        other => panic!("expected a scatter, got {other:?}"),
    }
}

fn number(node: Node<'_>) -> f64 {
    match node.expr() {
        Some(Expr::Number { value, .. }) => value,
        other => panic!("expected a number, got {other:?}"),
    }
}

fn pair(range: Option<(Node<'_>, Node<'_>)>) -> Option<(f64, f64)> {
    range.map(|(low, high)| (number(low), number(high)))
}

#[test]
fn examples_round_trip() {
    for source in [STALKER, TEETH] {
        assert_eq!(parse_clean(source).text(), source);
        let crlf = source.replace('\n', "\r\n");
        assert_eq!(parse_clean(&crlf).text(), crlf);
    }
}

#[test]
fn stalker_bases_and_params() {
    let tree = parse_clean(STALKER);
    let stalker = creature(&tree);
    assert_eq!(stalker.name(), Some("gaunt_stalker"));
    let bases: Vec<_> = stalker.bases().collect();
    assert_eq!(
        bases,
        ["base_biped", "trait_emaciated", "trait_exposed_skull"]
    );

    let params: Vec<_> = stalker
        .params()
        .map(|p| {
            (
                p.name().unwrap(),
                number(p.default().unwrap()),
                pair(p.bounds()),
                pair(p.rand()),
            )
        })
        .collect();
    assert_eq!(
        params,
        [
            ("starvation", 0.72, Some((0.0, 1.0)), Some((0.4, 0.95))),
            ("mutation", 0.35, Some((0.0, 1.0)), Some((0.0, 0.8))),
            ("jaw_gape", 0.15, Some((0.0, 1.0)), None),
            ("spine_hunch", 0.60, Some((0.1, 1.0)), Some((0.3, 0.85))),
            ("snarl_left", 0.40, Some((0.0, 1.0)), Some((0.0, 0.7))),
        ]
    );
}

#[test]
fn stalker_materials_and_anatomy() {
    let tree = parse_clean(STALKER);
    let stalker = creature(&tree);

    let materials: Vec<_> = stalker.materials().map(|m| m.name().unwrap()).collect();
    assert_eq!(materials, ["pale_skin", "wet_fascia", "aged_bone"]);
    let skin = stalker.materials().next().unwrap();
    let color = skin.properties().next().unwrap().value().unwrap();
    assert!(matches!(color.expr(), Some(Expr::Color(0xC9B7A8))));

    let primitives: Vec<_> = stalker
        .primitives()
        .map(|p| (p.kind().unwrap(), p.name().unwrap(), p.properties().count()))
        .collect();
    assert_eq!(
        primitives,
        [
            ("spline", "spine", 5),
            ("pin_line", "spinal_ridge", 3),
            ("plate", "cranium", 3),
            ("void", "cheek_necrosis", 5),
            ("tarp", "jaw_membrane", 4),
        ]
    );

    let points = stalker
        .primitives()
        .next()
        .unwrap()
        .properties()
        .next()
        .unwrap();
    let Some(Expr::List(points)) = points.value().unwrap().expr() else {
        panic!()
    };
    assert_eq!(points.len(), 3);
    assert!(
        points
            .iter()
            .all(|p| matches!(p.expr(), Some(Expr::Tuple(t)) if t.len() == 3))
    );
}

#[test]
fn stalker_reactions() {
    let tree = parse_clean(STALKER);
    let reactions: Vec<_> = creature(&tree)
        .reactions()
        .map(|r| {
            (
                r.target().unwrap().text(),
                r.op().unwrap(),
                r.value().unwrap().text(),
            )
        })
        .collect();
    let expected = [
        ("spine.radius[1]", AssignOp::Sub, "starvation * 0.045"),
        ("cranium.mandible.pitch", AssignOp::Set, "jaw_gape * 42deg"),
        (
            "layer(\"rib_prominence\")",
            AssignOp::Set,
            "clamp(starvation * 1.2, 0.0, 1.0)",
        ),
        ("layer(\"mutated_growths\")", AssignOp::Set, "mutation"),
        (
            "layer(\"brow_furrow\")",
            AssignOp::Set,
            "smoothstep(0.2, 0.9, snarl_left)",
        ),
    ];
    assert_eq!(
        reactions,
        expected.map(|(t, op, v)| (t.to_owned(), op, v.to_owned()))
    );
}

#[test]
fn teeth_scatter() {
    let tree = parse_clean(TEETH);
    let teeth = scatter(&tree);
    assert_eq!(teeth.name(), Some("upper_teeth"));
    assert_eq!(teeth.host().unwrap().text(), "cranium.jaw_arc");
    assert_eq!(teeth.properties().count(), 6);

    let names: Vec<_> = teeth.params().map(|p| p.target().unwrap().text()).collect();
    assert_eq!(names, ["fang_length", "cusp_count", "inward_hook", "wear"]);

    let overrides: Vec<_> = teeth.overrides().collect();
    let positions: Vec<_> = overrides
        .iter()
        .map(|o| number(o.position().unwrap()))
        .collect();
    assert_eq!(positions, [0.25, 0.62]);
    let options: Vec<_> = overrides[0]
        .options()
        .iter()
        .map(|a| (a.name, a.value.text()))
        .collect();
    assert_eq!(
        options,
        [
            (Some("side"), "left".into()),
            (Some("falloff"), "0.04".into())
        ]
    );
    let ops: Vec<_> = overrides[0]
        .adjustments()
        .map(|a| a.op().unwrap())
        .collect();
    assert_eq!(
        ops,
        [AssignOp::Mul, AssignOp::Set, AssignOp::Set, AssignOp::Set]
    );
    let tilt = overrides[1].adjustments().nth(1).unwrap().value().unwrap();
    assert!(matches!(
        tilt.expr(),
        Some(Expr::Number {
            value: 14.0,
            degrees: true
        })
    ));
}

/// Broken input must neither panic nor lose text, wherever the break falls.
/// Each kind of damage runs on its own thread, since there are many positions.
#[test]
fn damaged_examples_keep_every_byte() {
    fn check(damage: impl Fn(&str, usize) -> String) {
        for source in [STALKER, TEETH] {
            for i in 0..source.len() {
                let text = damage(source, i);
                assert_eq!(parse(&text).tree.text(), text);
            }
        }
    }
    std::thread::scope(|scope| {
        scope.spawn(|| check(|s, i| s[..i].to_owned()));
        scope.spawn(|| check(|s, i| [&s[..i], &s[i + 1..]].concat()));
        for insert in ["{", "}", "(", "]", "\"", "#", "\n", "é", "."] {
            scope.spawn(move || check(|s, i| [&s[..i], insert, &s[i..]].concat()));
        }
    });
}
