//! The marks over the creature: handles, strings, pins, the brush and the rest.
//!
//! [`marks`] turns a [`Desk`] into lines, discs and boxes, from the back to the front. Whatever
//! paints them needs to know nothing about joints or muscles.

use std::f32::consts::PI;

use glam::{Vec2, vec2};

use crate::{
    Grip, TurnGrip,
    colors::{
        ALARM, ALONG, AROUND, BONE, Color, DIM, NOD, OUT, OXBLOOD, PANEL, STUCK, SWAY, TRIM, TWIST,
        WHITE,
    },
    desk::{Desk, Dot, FaceMark, Ghost, Handles, Heart, Limits, Line, Look, Ring, Spindle, Sun},
    studio::shaft,
};

/// How wide a line is, and its color.
pub type Stroke = (f32, Color);

/// Everything is in points of the window, not in pixels. Outlines lie half inside of the edge
/// and half outside, unless it says something else.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Line {
        points: Vec<Vec2>,
        stroke: Stroke,
    },
    Dashes {
        ends: [Vec2; 2],
        stroke: Stroke,
        dash: f32,
        gap: f32,
    },
    /// The outline lies outside of the radius.
    Disc {
        middle: Vec2,
        radius: f32,
        fill: Option<Color>,
        edge: Option<Stroke>,
    },
    /// A shape without dents.
    Shape {
        corners: Vec<Vec2>,
        fill: Color,
        edge: Option<Stroke>,
    },
    /// Triangles from the middle to each piece of the edge, which stays open.
    Fan {
        middle: Vec2,
        edge: Vec<Vec2>,
        fill: Color,
    },
    /// From its top left to its bottom right.
    Box {
        corners: [Vec2; 2],
        round: f32,
        fill: Color,
        edge: Option<Stroke>,
    },
    /// Boxes that touch and must not show any seams.
    Rows {
        boxes: Vec<[Vec2; 2]>,
        fill: Color,
    },
    /// Starts at `at`, halfway up its height.
    Text {
        at: Vec2,
        text: String,
        size: f32,
        color: Color,
    },
}

/// All of them for a window with `scale` pixels to a point. What a click would cut off is only
/// crossed out while the pointer `is_on_creature`.
pub fn marks(desk: &Desk<'_>, scale: f32, is_on_creature: bool) -> Vec<Mark> {
    let mut sheet = Sheet {
        scale,
        marks: Vec::new(),
    };
    if let Some(ghost) = &desk.ghost {
        sheet.ghost(ghost);
    }
    for line in &desk.strings {
        sheet.string(line);
    }
    for heart in &desk.hearts {
        sheet.heart(heart);
    }
    sheet.selection(desk);
    if let Some(gizmo) = &desk.gizmo {
        sheet.gizmo(gizmo);
    }
    for ends in &desk.bonds {
        sheet.outlined(ends, 3.0, OXBLOOD);
    }
    for (lock, stands_out) in &desk.locks {
        sheet.padlock(*lock, OXBLOOD, if *stands_out { 1.0 } else { 0.35 });
    }
    sheet.outlined(&desk.glides, 2.0, OUT);
    if let Some(face) = &desk.face {
        sheet.face(face);
    }
    if let Some(limits) = &desk.limits {
        sheet.limits(limits);
    }
    sheet.outlined(&desk.drawn, 2.0, BONE);
    for pin in &desk.pins {
        sheet.pin(*pin);
    }
    for joint in &desk.stopped {
        let at = sheet.place(*joint);
        sheet.circle(at, 11.0, (6.0, PANEL));
        sheet.circle(at, 11.0, (3.0, ALARM));
    }
    for crack in &desk.cracks {
        sheet.crack(*crack);
    }
    for dot in &desk.dots {
        sheet.dot(dot);
    }
    if let Some(ring) = &desk.ring {
        sheet.ring(ring);
    }
    sheet.sketch(&desk.sketch);
    if let Some(spindle) = &desk.spindle {
        sheet.spindle(spindle);
    }
    if let Some(sun) = &desk.sun {
        sheet.sun(sun);
    }
    if is_on_creature {
        for doomed in &desk.doomed {
            sheet.cross(*doomed);
        }
    }
    sheet.marks
}

/// How big a mark on the dial of a joint is, its color, and what it does.
fn look(grip: TurnGrip) -> (f32, Color, &'static str) {
    match grip {
        TurnGrip::Nod => (8.5, NOD, "Bend"),
        TurnGrip::Sway => (6.0, SWAY, "Lean"),
        TurnGrip::Twist => (6.0, TWIST, "Twist"),
        TurnGrip::Open | TurnGrip::Closed => (7.0, NOD, "How far it bends"),
        TurnGrip::Aside | TurnGrip::OtherSide => (6.5, SWAY, "How far it leans"),
        TurnGrip::Spin | TurnGrip::OtherSpin => (6.5, TWIST, "How far it twists"),
        TurnGrip::Way => (6.5, AROUND, "Which way it bends"),
        TurnGrip::Middle => (6.5, OUT, "Where the middle is"),
        TurnGrip::Edge => (7.0, ALONG, "How far it swings"),
    }
}

struct Sheet {
    scale: f32,
    marks: Vec<Mark>,
}

impl Sheet {
    fn place(&self, [x, y]: [f32; 2]) -> Vec2 {
        vec2(x / self.scale, y / self.scale)
    }

    fn places(&self, points: &[[f32; 2]]) -> Vec<Vec2> {
        points.iter().map(|at| self.place(*at)).collect()
    }

    fn line(&mut self, points: Vec<Vec2>, width: f32, color: Color) {
        if points.len() > 1 {
            let stroke = (width, color);
            self.marks.push(Mark::Line { points, stroke });
        }
    }

    /// A line with a dark edge, which shows on any skin.
    /// The edge of a mouth or eye that a drag would open, and an arrow for the way it goes.
    fn face(&mut self, face: &FaceMark) {
        self.outlined(&face.edge, 2.5, OUT);
        self.outlined(&face.way, 2.5, OUT);
        let way = self.places(&face.way);
        let [.., before, end] = way[..] else {
            return;
        };
        let along = (end - before).normalize_or_zero();
        let wing = |side: f32| end - 11.0 * along + side * 7.0 * along.perp();
        for (width, color) in [(4.5, PANEL), (2.5, OUT)] {
            self.line(vec![wing(1.0), end, wing(-1.0)], width, color);
        }
        self.disc(way[0], 6.0, OUT, Some((2.0, PANEL)));
    }

    fn outlined(&mut self, points: &[[f32; 2]], width: f32, color: Color) {
        let points = self.places(points);
        self.line(points.clone(), width + 2.0, PANEL);
        self.line(points, width, color);
    }

    fn disc(&mut self, middle: Vec2, radius: f32, fill: Color, edge: Option<Stroke>) {
        self.marks.push(Mark::Disc {
            middle,
            radius,
            fill: Some(fill),
            edge,
        });
    }

    fn circle(&mut self, middle: Vec2, radius: f32, edge: Stroke) {
        self.marks.push(Mark::Disc {
            middle,
            radius,
            fill: None,
            edge: Some(edge),
        });
    }

    fn shape(&mut self, corners: impl Into<Vec<Vec2>>, fill: Color, edge: Option<Stroke>) {
        self.marks.push(Mark::Shape {
            corners: corners.into(),
            fill,
            edge,
        });
    }

    fn square(&mut self, middle: Vec2, size: Vec2, round: f32, fill: Color, edge: Option<Stroke>) {
        self.marks.push(Mark::Box {
            corners: [middle - 0.5 * size, middle + 0.5 * size],
            round,
            fill,
            edge,
        });
    }

    fn string(&mut self, line: &Line) {
        let color = if line.pull < 0.0 { ALARM } else { BONE };
        let points = self.places(&line.points);
        let bunch = self.places(&line.bunch);
        for (width, color) in [(4.5, PANEL), (2.0, color)] {
            self.line(bunch.clone(), width, color);
            self.line(points.clone(), width, color);
        }
        for at in bunch {
            self.disc(at, 3.5, color, None);
        }
        let Some(bead) = line.bead else {
            return;
        };
        // The middle, where it does nothing.
        if let Some(middle) = points.get(points.len() / 2) {
            self.disc(*middle, 3.0, PANEL, Some((1.5, color)));
        }
        self.disc(self.place(bead), 7.5, color, Some((2.0, PANEL)));
    }

    /// The bones where the weight wants them, and the weight itself over the floor.
    fn ghost(&mut self, ghost: &Ghost) {
        let color = if ghost.bones.is_empty() { SWAY } else { ALARM };
        for ends in &ghost.bones {
            self.outlined(ends, 2.0, WHITE.faded(0.6));
        }
        let [weight, below] = ghost.weight.map(|at| self.place(at));
        self.marks.push(Mark::Dashes {
            ends: [weight, below],
            stroke: (2.0, color),
            dash: 6.0,
            gap: 4.0,
        });
        self.disc(below, 3.0, color, Some((1.5, PANEL)));
        self.disc(weight, 7.0, color, Some((2.0, PANEL)));
    }

    fn heart(&mut self, heart: &Heart) {
        let at = self.place(heart.at);
        let size = heart.size / self.scale * (1.0 + 0.45 * heart.full);
        let (edge, fill) = match heart {
            Heart { is_spare: true, .. } => (DIM, PANEL),
            Heart { is_held: true, .. } => (BONE, ALARM),
            _ => (BONE, OXBLOOD),
        };
        for (size, color) in [(size + 2.0, edge), (size, fill)] {
            // Two lobes and a point.
            for side in [-1.0, 1.0] {
                let lobe = vec2(0.5 * side, -0.3) * size;
                self.disc(at + lobe, 0.62 * size, color, None);
            }
            let corners = [[-1.02, 0.03], [0.0, -0.6], [1.02, 0.03], [0.0, 1.15]];
            let corners = corners.map(|corner| at + Vec2::from(corner) * size);
            self.shape(corners, color, None);
        }
        if heart.is_spare {
            for arm in [vec2(4.0, 0.0), vec2(0.0, 4.0)] {
                self.line(vec![at - arm, at + arm], 2.0, DIM);
            }
        }
    }

    /// What is selected together, and the box that selects.
    fn selection(&mut self, desk: &Desk<'_>) {
        let faint = desk.faint.iter().map(|line| (line, 3.5, 1.5, BONE));
        let marks = desk.marks.iter().map(|mark| (mark, 5.0, 2.5, OUT));
        for (mark, edge, line, color) in faint.chain(marks) {
            let points = self.places(mark);
            for (width, color) in [(edge, PANEL), (line, color)] {
                match &points[..] {
                    [joint] => self.circle(*joint, 11.0, (width, color)),
                    _ => self.line(points.clone(), width, color),
                }
            }
        }
        if let Some(cut) = desk.cut {
            for (width, color) in [(6.0, PANEL), (3.0, ALARM)] {
                self.line(self.places(&cut), width, color);
            }
        }
        if let Some([a, b, way]) = desk.trim {
            let [from, to] = [self.place(a), self.place(b)];
            let way = Vec2::from_array(way);
            // Paler and paler towards what goes.
            for far in [16.0, 32.0, 48.0] {
                self.marks.push(Mark::Shape {
                    corners: vec![from, to, to + way * far, from + way * far],
                    fill: TRIM.faded(0.12),
                    edge: None,
                });
            }
            for (width, color) in [(5.0, PANEL), (2.5, TRIM)] {
                self.line(vec![from, to], width, color);
            }
        }
        if let Some([from, to]) = desk.frame {
            let [from, to] = [self.place(from), self.place(to)];
            self.marks.push(Mark::Box {
                corners: [from.min(to), from.max(to)],
                round: 0.0,
                fill: OUT.faded(0.12),
                edge: Some((1.5, OUT)),
            });
        }
    }

    /// The arrows, the ring and the square for exact moves.
    fn gizmo(&mut self, gizmo: &Handles) {
        let paint = |grip: Grip, color: Color| match gizmo.hot {
            Some(hot) if hot == grip => (3.5, WHITE),
            _ => (2.5, color),
        };
        let [middle, knob] = [gizmo.middle, gizmo.knob].map(|at| self.place(at));
        let (width, color) = paint(Grip::Turn, BONE);
        for (width, color) in [(width + 2.0, PANEL), (width - 1.0, color)] {
            match gizmo.ring {
                Some(ring) => self.circle(middle, ring / self.scale, (width, color)),
                None => self.line(vec![middle, knob], width, color),
            }
        }
        for (grip, line) in &gizmo.arrows {
            let color = match grip {
                Grip::Along => ALONG,
                Grip::Around => AROUND,
                _ => OUT,
            };
            let (width, color) = paint(*grip, color);
            let points = self.places(&shaft(line));
            let [.., before, tip] = points[..] else {
                continue;
            };
            let way = (tip - before).normalize_or_zero();
            let side = way.perp();
            for (more, color) in [(2.0, PANEL), (0.0, color)] {
                self.line(points.clone(), width + more, color);
                let head = [
                    tip + way * (9.0 + more),
                    tip - side * (6.0 + more) - way * (3.0 + more),
                    tip + side * (6.0 + more) - way * (3.0 + more),
                ];
                self.shape(head, color, None);
            }
        }
        if let Some(aim) = gizmo.aim {
            let (width, color) = paint(Grip::Aim, BONE);
            let aim = self.place(aim);
            self.line(vec![middle, aim], width + 1.0, PANEL);
            self.line(vec![middle, aim], width - 1.0, color);
            self.disc(aim, width + 5.5, PANEL, None);
            self.disc(aim, width + 4.0, color, None);
        }
        for (grip, dot) in &gizmo.dots {
            let color = if *grip == Grip::Hook { ALONG } else { AROUND };
            let (width, color) = paint(*grip, color);
            let dot = self.place(*dot);
            self.disc(dot, width + 5.5, PANEL, None);
            self.disc(dot, width + 4.0, color, None);
        }
        let (width, color) = paint(Grip::Size, BONE);
        self.square(knob, Vec2::splat(width + 12.5), 2.0, PANEL, None);
        self.square(knob, Vec2::splat(width + 9.5), 1.0, color, None);
    }

    /// How far a joint turns.
    fn limits(&mut self, limits: &Limits) {
        let middle = self.place(limits.middle);
        let needle = self.place(limits.needle);
        let edge = self.places(&limits.edge);
        let ring = self.places(&limits.ring);
        let twist = self.places(&limits.twist);
        // As the dots that set it.
        let reach = if limits.is_cone { ALONG } else { NOD };
        // All that the limb can reach.
        if edge.len() > 1 {
            self.marks.push(Mark::Fan {
                middle,
                edge: edge.clone(),
                fill: reach.faded(0.22),
            });
        }
        let mut sides = edge.clone();
        if !limits.is_cone {
            sides.insert(0, middle);
            sides.push(middle);
        }
        for (width, colors) in [(4.0, [PANEL; 4]), (2.0, [AROUND, TWIST, reach, BONE])] {
            self.line(ring.clone(), width, colors[0]);
            self.line(twist.clone(), width, colors[1]);
            self.line(sides.clone(), width, colors[2]);
            if !edge.is_empty() {
                self.line(vec![middle, needle], width, colors[3]);
            }
        }
        for lock in &limits.stuck {
            self.padlock(*lock, STUCK, 1.0);
        }
        for (grip, way) in &limits.bends {
            // Bending is what most joints are for, so it stands out.
            let (width, color) = match grip {
                TurnGrip::Nod => (3.5, NOD),
                _ => (2.0, SWAY),
            };
            self.outlined(way, width, color);
        }
        let hot = limits.hot.map(|grip| look(grip).1);
        for bone in &limits.ghosts {
            let bone = self.places(bone);
            self.line(bone, 2.0, hot.unwrap_or(BONE).faded(0.45));
        }
        for (grip, at) in &limits.grips {
            let (size, color, _) = look(*grip);
            let (size, color) = match limits.hot {
                Some(hot) if hot == *grip => (size + 1.5, WHITE),
                _ => (size, color),
            };
            self.disc(self.place(*at), size, color, Some((2.0, PANEL)));
        }
        // On top of everything, or another dot could cover it.
        let hot = limits.hot.and_then(|hot| {
            let mut grips = limits.grips.iter();
            grips.find(|(grip, _)| *grip == hot)
        });
        if let Some((grip, at)) = hot {
            let (size, color, word) = look(*grip);
            // About as wide as the word, whatever font the window has.
            let wide = 8.0 * word.len() as f32;
            let middle = self.place(*at) - vec2(0.0, size + 20.0);
            let edge = Some((1.0, color));
            self.square(middle, vec2(wide + 16.0, 24.0), 6.0, PANEL, edge);
            self.label(middle - vec2(0.5 * wide, 0.0), word, color);
        }
    }

    /// A word that is easy to read on any skin.
    fn label(&mut self, at: Vec2, text: &str, color: Color) {
        for (offset, color) in [(1.0, PANEL), (0.0, color)] {
            self.marks.push(Mark::Text {
                at: at + Vec2::splat(offset),
                text: text.to_owned(),
                size: 15.0,
                color,
            });
        }
    }

    fn padlock(&mut self, at: [f32; 2], color: Color, strength: f32) {
        let [panel, bone, color] = [PANEL, BONE, color].map(|color| color.faded(strength));
        let at = self.place(at);
        let shackle: Vec<Vec2> = (0..=12)
            .map(|i| PI * i as f32 / 12.0)
            .map(|angle| at + vec2(-4.5 * angle.cos(), -3.0 - 6.0 * angle.sin()))
            .collect();
        self.line(shackle.clone(), 6.0, panel);
        self.line(shackle, 2.5, bone);
        let body = at + vec2(0.0, 3.0);
        self.square(body, vec2(15.0, 11.0), 2.5, color, Some((2.0, bone)));
        self.disc(body, 1.8, bone, None);
    }

    /// A map pin with its tip on the joint.
    fn pin(&mut self, at: [f32; 2]) {
        let at = self.place(at);
        let head = at + vec2(6.0, -15.0);
        self.line(vec![at, head], 4.5, PANEL);
        self.line(vec![at, head], 2.0, BONE);
        self.disc(head, 5.5, OXBLOOD, Some((2.0, BONE)));
    }

    /// A jagged line across a joint that is forced too far.
    fn crack(&mut self, at: [f32; 2]) {
        let at = self.place(at);
        let corners = [
            (-11.0, -3.0),
            (-4.0, 4.0),
            (0.0, -5.0),
            (5.0, 5.0),
            (11.0, -3.0),
        ];
        let line: Vec<Vec2> = corners.map(|corner| at + Vec2::from(corner)).into();
        self.line(line.clone(), 5.0, PANEL);
        self.line(line, 2.5, OXBLOOD);
    }

    fn dot(&mut self, dot: &Dot) {
        let at = self.place(dot.at);
        let more = if dot.is_hot { 1.5 } else { 0.0 };
        let (size, fill, edge) = match dot.look {
            Look::Point => {
                let size = 5.5 + more;
                let ends = [[size, 0.0], [0.0, size], [-size, 0.0], [0.0, -size]];
                let ends = ends.map(|end| at + Vec2::from(end));
                return self.shape(ends, BONE, Some((1.5, PANEL)));
            }
            Look::Bend | Look::BendMore => {
                let size = match dot.look {
                    Look::Bend => 8.5,
                    _ => 7.0,
                };
                let size = size + more;
                let ends = [[size, 0.0], [0.0, size], [-size, 0.0], [0.0, -size]];
                let ends = ends.map(|end| at + Vec2::from(end));
                let fill = if dot.is_hot { WHITE } else { OUT };
                return self.shape(ends, fill, Some((1.5, PANEL)));
            }
            Look::Thick => {
                let size = if dot.is_hot { 10.0 } else { 7.0 };
                self.square(at, Vec2::splat(size + 3.0), 2.0, PANEL, None);
                self.square(at, Vec2::splat(size), 1.0, BONE, None);
                return;
            }
            Look::Wide => {
                let more = if dot.is_hot { 3.0 } else { 0.0 };
                let size = vec2(15.0 + more, 5.0 + more);
                self.square(at, size + Vec2::splat(3.0), 4.0, PANEL, None);
                self.square(at, size, 2.5, BONE, None);
                return;
            }
            Look::Touching => {
                // Two drops side by side.
                let size = if dot.is_hot { 8.0 } else { 6.5 };
                for side in [-1.0, 1.0] {
                    let drop = at + vec2(side * (size + 1.0), 0.0);
                    self.disc(drop, size, BONE, Some((2.0, PANEL)));
                }
                return;
            }
            Look::Fused => {
                // One that both ran into.
                let size: f32 = if dot.is_hot { 8.0 } else { 6.5 };
                let drop = vec2(3.6 * size, 2.0 * size);
                return self.square(at, drop, size.floor(), OXBLOOD, Some((2.0, BONE)));
            }
            Look::End => (5.5, OXBLOOD, (2.0, BONE)),
            Look::Bulge => (5.5, BONE, (1.5, PANEL)),
            Look::Between if dot.is_hot => (3.5, BONE, (1.5, PANEL)),
            Look::Between => (2.5, BONE.faded(0.55), (1.0, PANEL)),
            Look::Doomed => (6.0, ALARM, (2.0, BONE)),
        };
        self.disc(at, size + more, fill, Some(edge));
    }

    /// The brush: as large as the circle, and as strong as it is full.
    fn ring(&mut self, ring: &Ring) {
        let middle = self.place(ring.middle);
        let radius = ring.radius / self.scale;
        // It grows inward from the edge, and what is under it still shows.
        let color = ring.color.faded(0.2);
        let hole = (1.0 - ring.strength) * radius;
        if hole < 0.5 {
            self.disc(middle, radius, color, None);
        } else {
            self.circle(middle, hole, (radius - hole, color));
        }
        // The dark one keeps it in sight on bright skin.
        self.circle(middle, radius, (3.6, PANEL.faded(0.45)));
        self.circle(middle, radius, (1.8, ring.color));
        for (middle, radius) in &ring.echoes {
            let (middle, radius) = (self.place(*middle), radius / self.scale);
            self.circle(middle, radius, (1.4, ring.color.faded(0.8)));
        }
        if let Some(label) = &ring.label {
            self.label(middle + vec2(radius + 10.0, 0.0), label, ring.color);
        }
    }

    /// Fills in the plate that letting go would make.
    fn sketch(&mut self, edge: &[[f32; 2]]) {
        let [Some(first), Some(last)] = [edge.first(), edge.last()] else {
            return;
        };
        let boxes = rows(edge).into_iter();
        self.marks.push(Mark::Rows {
            boxes: boxes.map(|ends| ends.map(|at| self.place(at))).collect(),
            fill: BONE.faded(0.45),
        });
        self.marks.push(Mark::Dashes {
            ends: [self.place(*last), self.place(*first)],
            stroke: (2.0, BONE),
            dash: 6.0,
            gap: 5.0,
        });
    }

    /// While the view turns: what it turns around, standing in the scene.
    fn spindle(&mut self, spindle: &Spindle) {
        for axis in &spindle.axes {
            for stroke in [(5.0, PANEL.faded(0.5)), (2.2, WHITE)] {
                self.marks.push(Mark::Dashes {
                    ends: axis.map(|at| self.place(at)),
                    stroke,
                    dash: 7.0,
                    gap: 7.0,
                });
            }
        }
        self.disc(self.place(spindle.around), 5.0, WHITE, Some((1.5, PANEL)));
    }

    /// The way that the light shines, on a globe around the creature. The sun is hollow while
    /// it is behind it.
    fn sun(&mut self, sun: &Sun) {
        let (middle, at) = (self.place(sun.middle), self.place(sun.at));
        self.circle(middle, sun.radius / self.scale, (3.5, PANEL.faded(0.5)));
        self.circle(middle, sun.radius / self.scale, (1.5, OUT.faded(0.6)));
        let way = (middle - at).normalize_or_zero();
        let side = vec2(-way.y, way.x);
        for (width, color) in [(6.0, PANEL), (2.5, OUT)] {
            self.marks.push(Mark::Dashes {
                ends: [at, middle],
                stroke: (width, color),
                dash: 9.0,
                gap: if sun.is_behind { 7.0 } else { 0.01 },
            });
            let barbs = [1.0, -1.0].map(|to| middle - 13.0 * way + to * 7.0 * side);
            self.line(vec![barbs[0], middle, barbs[1]], width, color);
        }
        for (width, color) in [(6.0, PANEL), (2.5, OUT)] {
            for i in 0..8 {
                let ray = Vec2::from_angle(PI * i as f32 / 4.0);
                self.line(vec![at + 13.0 * ray, at + 18.0 * ray], width, color);
            }
        }
        let fill = if sun.is_behind { PANEL } else { OUT };
        self.disc(at, 10.0, PANEL, None);
        self.disc(at, 7.0, fill, Some((2.5, OUT)));
    }

    fn cross(&mut self, at: [f32; 2]) {
        let at = self.place(at);
        for (width, color) in [(6.0, PANEL), (3.0, ALARM)] {
            for tilt in [1.0, -1.0] {
                let arm = vec2(8.0, 8.0 * tilt);
                self.line(vec![at - arm, at + arm], width, color);
            }
        }
    }
}

/// Cuts a closed shape into flat boxes, given by their corners.
fn rows(edge: &[[f32; 2]]) -> Vec<[[f32; 2]; 2]> {
    const HIGH: f32 = 2.0;
    let heights = || edge.iter().map(|at| at[1]);
    let top = heights().fold(f32::INFINITY, f32::min);
    let bottom = heights().fold(f32::NEG_INFINITY, f32::max);
    let count = ((bottom - top) / HIGH).clamp(0.0, 4000.0) as usize;
    let mut rows = Vec::new();
    for row in 0..count {
        let y = top + row as f32 * HIGH;
        let middle = y + 0.5 * HIGH;
        let sides = edge.iter().zip(edge.iter().cycle().skip(1));
        let crossed = sides.filter(|(a, b)| (a[1] > middle) != (b[1] > middle));
        let mut crossings: Vec<f32> = crossed
            .map(|(a, b)| a[0] + (b[0] - a[0]) * (middle - a[1]) / (b[1] - a[1]))
            .collect();
        crossings.sort_by(f32::total_cmp);
        let (pairs, _) = crossings.as_chunks();
        rows.extend(pairs.iter().map(|[a, b]| [[*a, y], [*b, y + HIGH]]));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::table;

    #[test]
    fn a_strong_brush_is_a_full_circle_and_a_weak_one_is_empty() {
        let app = table();
        let ring = |strength| {
            let mut desk = app.desk();
            desk.ring = Some(Ring {
                at: Vec2::ZERO.extend(0.0),
                middle: [80.0, 60.0],
                radius: 40.0,
                strength,
                color: crate::colors::CLAY,
                echoes: Vec::new(),
                label: None,
            });
            marks(&desk, 2.0, true)
        };
        let full = &ring(1.0)[..];
        let [
            Mark::Disc {
                middle,
                radius,
                fill: Some(_),
                ..
            },
            ..,
        ] = full
        else {
            panic!("{full:?}");
        };
        // In points, of which one has two pixels here.
        assert_eq!((*middle, *radius), (vec2(40.0, 30.0), 20.0));
        let empty = &ring(0.0)[..];
        let [
            Mark::Disc {
                edge: Some((width, _)),
                ..
            },
            ..,
        ] = empty
        else {
            panic!("{empty:?}");
        };
        assert_eq!(*width, 0.0);
    }

    #[test]
    fn nothing_is_crossed_out_while_the_pointer_is_on_a_panel() {
        let app = table();
        let mut desk = app.desk();
        let before = marks(&desk, 1.0, true).len();
        desk.doomed = vec![[10.0, 10.0]];
        assert_eq!(marks(&desk, 1.0, false).len(), before);
        assert!(marks(&desk, 1.0, true).len() > before);
    }
}
