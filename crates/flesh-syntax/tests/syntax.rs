//! Behaviour the specification's examples do not reach.

use flesh_syntax::ast::{AssignOp, BinaryOp, Expr, File, Item};
use flesh_syntax::{Element, Kind, Node, parse};

/// Parses `value` as a property and renders its structure with full brackets.
fn shape(value: &str) -> String {
    let source = format!("creature c {{ anatomy {{ bone b {{ x = {value}\n }} }} }}");
    let parsed = parse(&source);
    assert!(parsed.errors.is_empty(), "{value}: {:?}", parsed.errors);
    let Some(Item::Creature(c)) = File::new(&parsed.tree).items().next() else {
        panic!()
    };
    let property = c.primitives().next().unwrap().properties().next().unwrap();
    render(property.value().unwrap())
}

fn render(node: Node<'_>) -> String {
    match node.expr().unwrap() {
        Expr::Paren(inner) => render(inner),
        Expr::Neg(inner) => format!("(-{})", render(inner)),
        Expr::Binary { op, lhs, rhs } => {
            let op = match op {
                BinaryOp::Add => '+',
                BinaryOp::Sub => '-',
                BinaryOp::Mul => '*',
                BinaryOp::Div => '/',
            };
            format!("({} {op} {})", render(lhs), render(rhs))
        }
        Expr::Field { base, name } => format!("{}.{name}", render(base)),
        Expr::Index { base, index } => format!("{}[{}]", render(base), render(index)),
        Expr::Call { callee, args } => {
            let args: Vec<_> = args.iter().map(|a| render(a.value)).collect();
            format!("{}({})", render(callee), args.join(", "))
        }
        Expr::Tuple(items) => format!("tuple{}", items.len()),
        Expr::List(items) => format!("list{}", items.len()),
        _ => node.text(),
    }
}

/// Every error, formatted as `line:column: message`.
fn errors(source: &str) -> Vec<String> {
    let parsed = parse(source);
    assert_eq!(parsed.tree.text(), source);
    parsed.errors.iter().map(ToString::to_string).collect()
}

#[test]
fn precedence() {
    for (value, expected) in [
        ("a + b * c", "(a + (b * c))"),
        ("a - b - c", "((a - b) - c)"),
        ("a / b * c + d", "(((a / b) * c) + d)"),
        ("(a + b) * c", "((a + b) * c)"),
        ("-a * b", "((-a) * b)"),
        ("a - -b.c", "(a - (-b.c))"),
        ("-f(x)[1].y", "(-f(x)[1].y)"),
        ("(a, b,)", "tuple2"),
        ("[]", "list0"),
        ("1e3 + 2E-4deg", "(1e3 + 2E-4deg)"),
    ] {
        assert_eq!(shape(value), expected, "{value}");
    }
}

#[test]
fn line_breaks_inside_brackets_and_after_operators() {
    assert_eq!(shape("[\n 1, // first\n 2\n]"), "list2");
    assert_eq!(shape("a +\n b"), "(a + b)");
    assert_eq!(
        errors("creature c { react { a = 1\n + 2\n b = 3 } }"),
        ["2:2: expected a property path or `layer(...)`, found `+`"]
    );
}

#[test]
fn brackets_after_a_param_default_are_bounds() {
    let source = "creature c { params { a = b.c [0..1] rand(-1 .. 1) } }";
    let parsed = parse(source);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let Some(Item::Creature(c)) = File::new(&parsed.tree).items().next() else {
        panic!()
    };
    let param = c.params().next().unwrap();
    assert_eq!(param.default().unwrap().text(), "b.c");
    assert_eq!(param.bounds().unwrap().1.text(), "1");
    assert_eq!(param.rand().unwrap().0.text(), "-1");
}

#[test]
fn parens_after_an_override_position_are_options() {
    let source = "scatter s on arc { override at t = peak (side: left) { a += 1 } }";
    let parsed = parse(source);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let Some(Item::Scatter(s)) = File::new(&parsed.tree).items().next() else {
        panic!()
    };
    let over = s.overrides().next().unwrap();
    assert_eq!(over.position().unwrap().text(), "peak");
    assert_eq!(over.options()[0].name, Some("side"));
}

#[test]
fn keywords_are_ordinary_names_elsewhere() {
    let source = "creature params { params { react = 1\n rand = 2\n t = 3 }
        anatomy { scatter on on spine { override = 1\n params = 2 } } }";
    assert_eq!(errors(source), [""; 0]);
}

#[test]
fn comments_stay_beside_the_statement_they_annotate() {
    let source = "// top\ncreature c {\n  params {\n    // why\n    a = 1 // how\n  }\n}\n// end";
    let parsed = parse(source);
    assert!(parsed.errors.is_empty());
    assert_eq!(parsed.tree.text(), source);
    let creature = parsed.tree.root().children().next().unwrap();
    let section = creature.children().next().unwrap();
    let comments: Vec<_> = section
        .elements()
        .filter_map(|e| match e {
            Element::Token(t) if t.kind() == Kind::Comment => Some(t.text()),
            _ => None,
        })
        .collect();
    assert_eq!(comments, ["// why", "// how"]);
}

#[test]
fn errors_give_line_and_column() {
    for (source, expected) in [
        ("creature {}", "1:10: expected a creature name, found `{`"),
        (
            "creature c {\n  parms {\n a = 1 }\n}",
            "2:3: expected `params`, `materials`, `anatomy`, `sliders`, `size` or `react`, found `parms`",
        ),
        (
            "creature c {\n  params {\n    a 1\n  }\n}",
            "3:7: expected `=`, found `1`",
        ),
        (
            "creature c {\n  params {\n    a = 1 [0 1]\n  }\n}",
            "3:14: expected `..`, found `1`",
        ),
        (
            "creature c { params { a = 1 b = 2 } }",
            "1:29: expected the end of the line, found `b`",
        ),
        (
            "creature c { react { a =\n b = 1 } }",
            "2:2: expected a value before the end of the line, found `b`",
        ),
        (
            "creature c { react { \"é\" = 1 } }",
            "1:22: expected a property path or `layer(...)`, found `\"é\"`",
        ),
        (
            "creature c { react { @ = 1 } }",
            "1:22: unexpected character `@`",
        ),
        (
            "creature c { react { f(\"é\") 1 } }",
            "1:29: expected `=`, `+=`, `-=`, `*=` or `/=`, found `1`",
        ),
        (
            "creature c { react { a = #12345 } }",
            "1:26: expected a color with six hex digits, such as `#C9B7A8`, or three, such as `#FFF`",
        ),
        (
            "creature c { react { a = 3px } }",
            "1:26: unknown unit `px` on a number; there are `deg`, `mm`, `cm`, `m`, `in` and `ft`",
        ),
        (
            "creature c { react { a = 1e999 } }",
            "1:26: number is too large",
        ),
        (
            "creature c { react { a = f(\"x)\n } }",
            "1:28: string is missing its closing `\"`",
        ),
        (
            "creature c {\n  params {\n",
            "3:1: expected `}` to close the block opened at 2:10, found the end of the file",
        ),
        (
            "}",
            "1:1: expected `creature`, `trait` or `scatter`, found `}`",
        ),
        (
            "scatter s on a { params(u) {} }",
            "1:25: expected `t`, found `u`",
        ),
    ] {
        assert_eq!(errors(source), [expected], "{source}");
    }
}

#[test]
fn one_mistake_does_not_hide_the_next() {
    let source = "creature c {
  params {
    a = [1, 2
    b = 2
    c = = 3
  }
  oops { x { } }
  react { d = 4 }
}";
    assert_eq!(
        errors(source),
        [
            "4:5: expected `,` or `]`, found `b`",
            "5:9: expected a value, found `=`",
            "7:3: expected `params`, `materials`, `anatomy`, `sliders`, `size` or `react`, found `oops`",
        ]
    );
    let parsed = parse(source);
    let Some(Item::Creature(c)) = File::new(&parsed.tree).items().next() else {
        panic!()
    };
    assert_eq!(c.params().nth(1).unwrap().default().unwrap().text(), "2");
    assert_eq!(c.reactions().count(), 1);
}

#[test]
fn extreme_expressions_do_not_overflow_the_stack() {
    let nested = format!("creature c {{ react {{ a = {} }} }}", "(".repeat(100_000));
    let errors = errors(&nested);
    assert!(errors[0].contains("nested too deeply"), "{}", errors[0]);

    let chain = format!(
        "creature c {{ react {{ a = 1{} }} }}",
        " + 1".repeat(100_000)
    );
    let parsed = parse(&chain);
    assert!(parsed.errors.is_empty());
    assert_eq!(parsed.tree.text(), chain);
}

#[test]
fn empty_and_marked_files() {
    for source in ["", "\n\n", "// nothing\n", "\u{feff}creature c {}"] {
        assert_eq!(errors(source), [""; 0]);
    }
}

#[test]
fn traits_and_inherited_tweaks() {
    let source = "trait trait_emaciated {
  params { starvation = 0.9 [0 .. 1] }
  materials { pale_skin { roughness += 0.1 } }
  anatomy {
    spline spine { radius *= 0.8 }
    scatter teeth on jaw { trauma /= 2\n params(t) { wear -= t } }
  }
}
creature ghoul : base_biped + trait_emaciated {}";
    let parsed = parse(source);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    assert_eq!(parsed.tree.text(), source);
    let items: Vec<_> = File::new(&parsed.tree).items().collect();
    let [Item::Trait(emaciated), Item::Creature(ghoul)] = items[..] else {
        panic!("{items:?}")
    };
    assert_eq!(emaciated.name(), Some("trait_emaciated"));
    assert_eq!(emaciated.params().count(), 1);
    assert_eq!(ghoul.bases().count(), 2);

    let skin = emaciated
        .materials()
        .next()
        .unwrap()
        .properties()
        .next()
        .unwrap();
    assert_eq!(skin.op(), Some(AssignOp::Add));
    let radius = emaciated
        .primitives()
        .next()
        .unwrap()
        .properties()
        .next()
        .unwrap();
    assert_eq!(radius.op(), Some(AssignOp::Mul));
    let teeth = emaciated.scatters().next().unwrap();
    assert_eq!(teeth.properties().next().unwrap().op(), Some(AssignOp::Div));
    assert_eq!(teeth.params().next().unwrap().op(), Some(AssignOp::Sub));

    assert_eq!(
        errors("trait a : b {}"),
        ["1:9: expected `{`, because a trait cannot inherit, found `:`"]
    );
}

#[test]
fn forgiving_spellings() {
    let source = "creature Chloë {
  params {
    a = .5 rand(.2 .. 1.) [0..1]
    b = 1. [0...5]
  }
  materials { skin { tint = #FA3 } }
}";
    let parsed = parse(source);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    assert_eq!(parsed.tree.text(), source);
    let Some(Item::Creature(c)) = File::new(&parsed.tree).items().next() else {
        panic!()
    };
    assert_eq!(c.name(), Some("Chloë"));

    let params: Vec<_> = c.params().collect();
    assert_eq!(params[0].default().unwrap().text(), ".5");
    assert_eq!(params[0].rand().unwrap().1.text(), "1.");
    assert_eq!(params[0].bounds().unwrap().1.text(), "1");
    assert_eq!(params[1].bounds().unwrap().1.text(), ".5");

    let tint = c.materials().next().unwrap().properties().next().unwrap();
    assert!(matches!(
        tint.value().unwrap().expr(),
        Some(Expr::Color(0xFFAA33))
    ));
}
