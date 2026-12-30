//! The numbers of muscles, plates, eyes, mouths and hides do not creep, and neither do poses,
//! moves and paint. See also `steady.rs`.
//!
//! `FLESH_STEADY` names another creature to try, besides the beast.

use std::fs;
use std::path::{Path, PathBuf};

use flesh_creature::{Carving, Document, MaskLabel};
use flesh_kernel::{Armature, Finish, Floor, Move, Places, Quat, Spread, Stance, Vec2, Vec3};

const ROUNDS: usize = 100;

/// What the beast does not have: guts, a frill, and plates that breathe and hang on a joint.
const EXTRAS: &str = "
    sac guts {
      parent = body.points[1.3]
      at = (0.12345, -0.05, 0.4321)
      size = (0.71234, 0.8, 0.61)
      full = 0.9
    }
    tarp crest {
      from = [body.points[3], body.points[4], body.points[5]]
      from_offsets = [(0, 0, -0.05), (0, 0, -0.045), (0, 0, -0.04)]
      edge = [(0, 0, -0.11), (0, 0.01, -0.13), (0, 0.02, -0.08)]
      thickness = 0.0043
      hollow = 0.2
    }
    beat breath {
      every = 3.6
      nerves = 0.1
    }
    string breathes {
      from = breath
      to = [rod1_left, plate1]
      pull = 1
      ripple = 0.18
      when = (1, 0, 0)
      slide = (0.0123, 0, 0.004)
      turn = (7.7, -13.3, 0)
      rise = 0.7
      swell = 0.4
    }
";

/// The beast with those.
fn with_extras(text: &str) -> String {
    text.replacen("  anatomy {", &format!("  anatomy {{{EXTRAS}"), 1)
}

fn creatures(test: &str) -> Vec<PathBuf> {
    let beast =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../flesh-viewport/tests/fixtures/beast.flesh");
    let other = std::env::var_os("FLESH_STEADY").map(PathBuf::from);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("steady-parts")
        .join(test);
    fs::create_dir_all(&folder).unwrap();
    let copy = |from: PathBuf| {
        let to = folder.join(from.file_name().unwrap());
        let mut text = with_odd_sliders(&from);
        if from.ends_with("beast.flesh") {
            text = with_extras(&text);
        }
        fs::write(&to, text).unwrap();
        let notices = Document::open(&to).unwrap().body().notices.clone();
        assert_eq!(notices, []);
        to
    };
    std::iter::once(beast).chain(other).map(copy).collect()
}

fn armature(document: &Document) -> Armature {
    document.body().armature.clone().unwrap()
}

/// The creature with sliders at odd places that work on its parts, and on the limbs that those
/// sit on.
fn with_odd_sliders(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap();
    let document = Document::open(path).unwrap();
    let flesh = armature(&document);
    let mut odd = String::new();
    let mut under = String::new();
    for strap in flesh.straps() {
        odd += &format!("      {}.thickness *= 1.37\n", strap.name);
        under += &format!("      {}.flat += 0.123\n", strap.name);
    }
    for plate in flesh.plates().iter() {
        odd += &format!("      {}.thickness *= 1.21\n", plate.name);
    }
    for eye in flesh.eyes() {
        odd += &format!("      {}.size *= 1.13\n", eye.name);
        under += &format!("      {}.tilt += 0.0777\n", eye.name);
    }
    let points = &document.body().points;
    let limbs = points.iter().filter_map(|p| p.joint.strip_suffix(".2"));
    for limb in limbs.take(3) {
        odd += &format!("      {limb}.radius *= 1.09\n");
        under += &format!("      {limb}.stretch *= 1.17\n");
    }
    let sliders = format!(
        "  sliders {{\n    odd {{\n      value = 0.37\n{odd}    }}\n    under {{\n      \
         value = -0.83\n{under}    }}\n  }}\n"
    );
    let end = text.find("\n}").unwrap() + 1;
    format!("{}\n{sliders}{}", &text[..end], &text[end..])
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// Opens a creature, does something to it, and saves it.
fn visit(path: &Path, edit: impl FnOnce(&mut Document, &mut Carving)) {
    let mut document = Document::open(path).unwrap();
    let mut carving = document.carving().clone();
    edit(&mut document, &mut carving);
    document.save_carving(&carving).unwrap();
}

/// The lines that are not the same.
fn changes(before: &str, now: &str) -> Vec<String> {
    let lines = before.lines().zip(now.lines()).filter(|(a, b)| a != b);
    let mut changes: Vec<_> = lines.map(|(a, b)| format!("{a} -> {b}")).collect();
    let counts = [before, now].map(|text| text.lines().count());
    if counts[0] != counts[1] {
        changes.truncate(5);
        changes.push(format!("{counts:?} lines"));
    }
    changes
}

type Set = Box<dyn Fn(&mut Document, f32) -> bool>;

/// Something about a part that has a number.
struct Number {
    what: String,
    get: Box<dyn Fn(&Armature) -> f32>,
    set: Set,
    to: [f32; 2],
}

macro_rules! number {
    ($all:ident, $list:ident, $set:ident, $part:ident, [$($field:tt)+], $to:expr) => {{
        let name = $part.name.clone();
        let find = move |flesh: &Armature| {
            flesh.$list().iter().find(|it| it.name == name).unwrap().clone()
        };
        let get = find.clone();
        $all.push(Number {
            what: format!("{} {}", $part.name, stringify!($($field)+)),
            get: Box::new(move |flesh| {
                let mut part = get(flesh);
                let part = &mut part;
                part.$($field)+
            }),
            set: Box::new(move |document, to| {
                let mut part = find(&armature(document));
                part.$($field)+ = to;
                document.$set(&part)
            }),
            to: $to,
        });
    }};
}

fn numbers(flesh: &Armature) -> Vec<Number> {
    let mut all = Vec::new();
    for strap in flesh.straps().iter().take(2) {
        number!(
            all,
            straps,
            set_strap,
            strap,
            [thickness],
            [0.0225, 0.01237]
        );
        number!(all, straps, set_strap, strap, [flat], [0.37, 0.12]);
        number!(all, straps, set_strap, strap, [tone], [0.37, 0.83]);
        let x = strap.ends[1].offset.x;
        number!(
            all,
            straps,
            set_strap,
            strap,
            [ends[1].offset.x],
            [x, x + 0.0123]
        );
        let along = strap.ends[1].along;
        number!(
            all,
            straps,
            set_strap,
            strap,
            [ends[1].along],
            [along, 0.4321]
        );
        if !strap.bulges.is_empty() {
            number!(all, straps, set_strap, strap, [bulges[0].at], [0.37, 0.613]);
        }
    }
    for plate in flesh.plates().iter().take(2) {
        number!(
            all,
            plates,
            set_plate,
            plate,
            [thickness],
            [0.0225, 0.01237]
        );
        number!(all, plates, set_plate, plate, [dome], [0.37, 0.12]);
        let x = plate.outline[0].x;
        number!(
            all,
            plates,
            set_plate,
            plate,
            [outline[0].x],
            [x, x + 0.0123]
        );
        let along = plate.along;
        number!(all, plates, set_plate, plate, [along], [along, 0.4321]);
    }
    for eye in flesh.eyes().iter().take(2) {
        number!(all, eyes, set_eye, eye, [size], [0.0225, 0.0123]);
        number!(all, eyes, set_eye, eye, [open], [0.37, 0.83]);
        number!(all, eyes, set_eye, eye, [tilt], [0.37, -0.12]);
        number!(all, eyes, set_eye, eye, [bulge], [0.37, 0.12]);
        number!(all, eyes, set_eye, eye, [look.x], [0.37, 0.12]);
    }
    for hide in flesh.hides().iter().take(2) {
        number!(all, hides, set_hide, hide, [mark_size], [0.0225, 0.0123]);
        number!(all, hides, set_hide, hide, [bands], [0.37, 0.12]);
    }
    for sac in flesh.sacs() {
        number!(all, sacs, set_sac, sac, [full], [0.37, 1.23]);
        number!(all, sacs, set_sac, sac, [size.y], [0.37, 1.23]);
        number!(all, sacs, set_sac, sac, [at.x], [0.1234, -0.37]);
    }
    let frills = flesh.webs().iter().filter(|web| web.is_free());
    for web in flesh.webs().iter().take(2).chain(frills.take(1)) {
        number!(all, webs, set_web, web, [thickness], [0.0225, 0.01237]);
        number!(all, webs, set_web, web, [hollow], [0.37, 0.12]);
        let along = web.sides[0][1].along;
        number!(
            all,
            webs,
            set_web,
            web,
            [sides[0][1].along],
            [along, 0.4321]
        );
        if web.is_free() {
            number!(
                all,
                webs,
                set_web,
                web,
                [sides[1][1].offset.z],
                [-0.13, -0.0987]
            );
        }
    }
    for beat in flesh.beats() {
        number!(all, beats, set_beat, beat, [every], [2.37, 4.12]);
        number!(all, beats, set_beat, beat, [nerves], [0.37, 0.12]);
    }
    for tie in flesh.ties() {
        number!(all, ties, set_tie, tie, [pull], [0.37, -1.12]);
        number!(all, ties, set_tie, tie, [ripple], [0.37, 0.12]);
        if tie.lesson.is_some() {
            number!(
                all,
                ties,
                set_tie,
                tie,
                [lesson.as_mut().unwrap().shift.rise],
                [0.37, 0.12]
            );
            number!(
                all,
                ties,
                set_tie,
                tie,
                [lesson.as_mut().unwrap().shift.turn.y],
                [7.4f32.to_radians(), -(21.2f32.to_radians())]
            );
        }
    }
    for (head, mouth) in flesh
        .heads()
        .iter()
        .filter_map(|h| Some((h, h.mouth.as_ref()?)))
    {
        let _ = mouth;
        macro_rules! mouth {
            ($field:ident, $to:expr) => {{
                let name = head.name.clone();
                let find = move |flesh: &Armature| {
                    let head = flesh.heads().iter().find(|head| head.name == name);
                    head.unwrap().mouth.clone().unwrap()
                };
                let (get, name) = (find.clone(), head.name.clone());
                all.push(Number {
                    what: format!("{} mouth {}", head.name, stringify!($field)),
                    get: Box::new(move |flesh| get(flesh).$field),
                    set: Box::new(move |document, to| {
                        let mut mouth = find(&armature(document));
                        mouth.$field = to;
                        document.set_mouth(&name, &mouth)
                    }),
                    to: $to,
                });
            }};
        }
        mouth!(open, [0.037, 0.123]);
        mouth!(smile, [0.37, 0.12]);
        mouth!(long, [0.0225, 0.0123]);
    }
    all
}

/// Each number goes back and forth, with everything saved and opened in between.
#[test]
fn the_numbers_of_parts_come_back_and_leave_no_trace() {
    for path in creatures("numbers") {
        // The strokes know where the limbs are that they are on, with the sliders.
        visit(&path, |_, _| ());
        let fresh = read(&path);
        for number in numbers(&armature(&Document::open(&path).unwrap())) {
            fs::write(&path, &fresh).unwrap();
            let mut texts: [Option<String>; 2] = [None, None];
            // There are many numbers, and one that creeps does it from the start.
            for round in 0..ROUNDS / 4 {
                let to = number.to[round % 2];
                visit(&path, |document, _| {
                    assert!((number.set)(document, to), "{}", number.what);
                    document.release();
                });
                let now = (number.get)(&armature(&Document::open(&path).unwrap()));
                let what = &number.what;
                assert!((now - to).abs() < 2e-4, "{what} {round}: {to} is {now}");
                let text = read(&path);
                // The first time there and back, numbers that somebody typed may get shorter.
                if round < 4 {
                    texts[round % 2] = Some(text);
                    continue;
                }
                let before = texts[round % 2].as_ref().unwrap();
                assert!(
                    *before == text,
                    "{what} {round}: {:?}",
                    changes(before, &text)
                );
            }
            // Nothing that was there before is written again but what was set.
            let first = texts[0].as_ref().unwrap();
            let kept = first.lines().collect::<std::collections::HashSet<_>>();
            let gone = fresh.lines().filter(|line| !kept.contains(line));
            let gone: Vec<_> = gone.collect();
            assert!(gone.len() <= 1, "{}: {gone:?}", number.what);
        }
    }
}

/// Turns that are all different, some of them tiny and some nearly half around.
fn turn(i: usize) -> Quat {
    let i = i as f32;
    let axis = Vec3::new((i * 1.7).sin(), (i * 2.3).cos(), (i * 0.9).sin() + 0.1);
    let angle = match i as usize % 5 {
        0 => 0.0003 * i,
        1 => std::f32::consts::PI - 0.00013 * i,
        _ => (i * 0.7).sin() * 3.0,
    };
    Quat::from_axis_angle(axis.normalize(), angle)
}

fn stance(joints: &[String], seed: usize) -> Stance {
    let i = seed as f32;
    let at = |j: usize| (j + 31 * seed) as f32;
    Stance {
        turns: (joints.iter().enumerate())
            .map(|(j, joint)| (joint.clone(), turn(j + 31 * seed)))
            .collect(),
        glides: (joints.iter().enumerate().take(2))
            .map(|(j, joint)| (joint.clone(), Vec2::new(at(j).sin(), at(j).cos()) * 0.0337))
            .collect(),
        stretches: (joints.iter().enumerate().skip(2).take(3))
            .map(|(j, joint)| (joint.clone(), 1.0 + 0.3 * at(j).sin()))
            .collect(),
        shift: Vec3::new(i.sin(), i.cos(), 0.1 * i) / 3.0,
        ..Stance::default()
    }
}

/// Poses, moves with many keys and paint layers, saved and opened again and again, with a
/// joint that turns away and back in between.
#[test]
fn poses_moves_and_paint_stay_as_they_are() {
    for path in creatures("carving") {
        let document = Document::open(&path).unwrap();
        let points = &document.body().points;
        let joints: Vec<_> = points.iter().map(|p| p.joint.clone()).collect();
        let joints: Vec<_> = joints.into_iter().filter(|j| !j.ends_with(".0")).collect();
        visit(&path, |_, carving| {
            *carving = Carving {
                strokes: carving.strokes.clone(),
                masks: carving.masks.clone(),
                floor: Some(Floor {
                    height: -0.123_456,
                    tilt: [0.012_345, -0.234_567],
                }),
                ..Carving::posed(stance(&joints, 0))
            };
            for name in ["walk", "roar"] {
                let mut it = Move::new(name, 91, true);
                for frame in 0..12 {
                    it.set_key(7 * frame, stance(&joints, 1 + frame as usize));
                }
                carving.moves.push(it);
            }
            for i in 0..100u8 {
                let mut mask = MaskLabel::new(format!("paint{i}"));
                mask.strength = i;
                mask.finish = Some(Finish {
                    color: [i, 2 * i, 255 - i],
                    shine: i,
                    pores: 100 - i,
                    metal: i,
                    wears: 100 - i,
                    places: Places {
                        folds: i,
                        edges: 100 - i,
                        patchy: i,
                        everywhere: i,
                        ..Places::default()
                    },
                    spread: Spread {
                        size: i,
                        contrast: 100 - i,
                        blotches: i,
                        seed: i,
                    },
                    raised: i as i8,
                    light: -(i as i8),
                    keeps_color: i % 2 == 1,
                    keeps_shine: i % 3 == 1,
                });
                carving.masks.push(mask);
            }
        });
        let first = read(&path);
        let begun = Document::open(&path).unwrap().carving().clone();
        for (i, mask) in begun
            .masks
            .iter()
            .filter(|mask| mask.name.starts_with("paint"))
            .enumerate()
        {
            let finish = mask.finish.unwrap();
            assert_eq!(
                (
                    mask.strength,
                    finish.shine,
                    finish.places.edges,
                    finish.spread.seed
                ),
                (i as u8, i as u8, 100 - i as u8, i as u8)
            );
            assert_eq!((finish.raised, finish.light), (i as i8, -(i as i8)));
            assert_eq!(
                (finish.keeps_color, finish.keeps_shine),
                (i % 2 == 1, i % 3 == 1)
            );
        }
        for (joint, now) in &begun.turns {
            let j = joints.iter().position(|it| it == joint).unwrap();
            // `angle_between` is too rough for angles this small.
            let off = now * turn(j).inverse();
            let off = (2.0 * off.xyz().length()).to_degrees();
            assert!(off < 0.02, "{joint} is {off} degrees off");
        }
        for round in 0..ROUNDS {
            visit(&path, |_, _| ());
            let now = read(&path);
            assert!(now == first, "{round}: {:?}", changes(&first, &now));
            // One joint of the pose and one of a key go away and come back.
            let j = round % begun.turns.len();
            let name = &begun.turns[j].0;
            let turn_of = |key: &mut Stance| {
                let at = key.turns.iter().position(|(joint, _)| joint == name);
                at.unwrap_or_else(|| {
                    key.turns.push((name.clone(), Quat::IDENTITY));
                    key.turns.len() - 1
                })
            };
            visit(&path, |_, carving| {
                carving.turns[j].1 *= Quat::from_rotation_y(0.4);
                let mut key = carving.moves[0].key(14).unwrap().clone();
                let at = turn_of(&mut key);
                key.turns[at].1 *= Quat::from_rotation_y(0.4);
                carving.moves[0].set_key(14, key);
            });
            visit(&path, |_, carving| {
                let back = Quat::from_rotation_y(-0.4);
                carving.turns[j].1 *= back;
                let mut key = carving.moves[0].key(14).unwrap().clone();
                let at = turn_of(&mut key);
                key.turns[at].1 *= back;
                carving.moves[0].set_key(14, key);
            });
            let now = read(&path);
            let changes = changes(&first, &now);
            let is_right = |line: &String| line.contains(&format!("turn {name} "));
            assert!(changes.iter().all(is_right), "{round}: {changes:?}");
            fs::write(&path, &first).unwrap();
        }
    }
}
