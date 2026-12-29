//! The ball in the corner that shows which way the view looks. Drag it to turn the view,
//! drag a bar at its rim to turn around one axis only, or click one of its ends to look
//! from there. Which part is where, for any toolkit to draw.

use std::f32::consts::PI;

use glam::{Vec2, vec2};

use crate::{
    Axis, Face, bearing,
    camera::OrbitCamera,
    colors::{BONE, Color, DIM, OUT, OXBLOOD, PANEL},
    desk::Desk,
    marks::Mark,
};

/// The size of it all, with the words under the ball.
pub const ROOM: [f32; 2] = [120.0, 138.0];
/// The ball turns once for this many points.
pub const PACE: f32 = 1.0 / 55.0;
const MIDDLE: Vec2 = vec2(60.0, 56.0);
const RADIUS: f32 = 55.0;
/// How far the ends are from the middle.
const ARM: f32 = 34.0;
const END: f32 = 10.5;
/// The same for a parked light.
const SUN: f32 = 46.0;
/// Where the bars run, and how far a grab can miss them.
const RIM: f32 = 49.0;
const RIM_REACH: [f32; 2] = [43.0, 58.0];
/// An end that points further away than this is hidden behind the others.
const HIDDEN: f32 = -0.35;

/// A part of the ball.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BallPart {
    End(Face),
    Bar(Axis),
    Middle,
}

impl BallPart {
    /// What a drag that starts here turns around.
    pub fn axis(self) -> Axis {
        match self {
            Self::Bar(axis) => axis,
            _ => Axis::Both,
        }
    }
}

/// The ends as they lie on the ball, the furthest one first, and how near they are.
fn ends(camera: &OrbitCamera) -> [(Face, Vec2, f32); 6] {
    let [right, up, forward] = camera.axes();
    let mut ends = Face::ALL.map(|face| {
        let way = face.way();
        let at = MIDDLE + ARM * vec2(way.dot(right), -way.dot(up));
        (face, at, -way.dot(forward))
    });
    ends.sort_by(|a, b| a.2.total_cmp(&b.2));
    ends
}

/// What is at this place, in points from the top left of it all.
pub fn part_at(camera: &OrbitCamera, at: [f32; 2]) -> Option<BallPart> {
    let at = Vec2::from(at);
    let end = ends(camera)
        .into_iter()
        .rev()
        .find(|(_, end, near)| *near > HIDDEN && at.distance(*end) < END);
    if let Some((face, ..)) = end {
        return Some(BallPart::End(face));
    }
    let off = at - MIDDLE;
    let [inner, outer] = RIM_REACH;
    match off.length() {
        away if away <= inner => Some(BallPart::Middle),
        away if away > outer => None,
        _ if off.x.abs() > 28.0 => Some(BallPart::Bar(Axis::Tilt)),
        _ if off.y > 0.0 => Some(BallPart::Bar(Axis::Around)),
        _ => None,
    }
}

/// What the words under it say.
pub fn words(desk: &Desk<'_>, hot: Option<BallPart>) -> String {
    match hot {
        Some(BallPart::End(face)) if desk.turns.is_none() => face.label().to_owned(),
        _ => bearing(&desk.camera, desk.turns),
    }
}

/// All but the letters on the ends, which are where [`letters`] says.
pub fn ball(desk: &Desk<'_>, hot: Option<BallPart>) -> Vec<Mark> {
    let disc = |middle, radius, fill: Color, edge| Mark::Disc {
        middle,
        radius,
        fill: Some(fill),
        edge,
    };
    let mut marks = vec![disc(MIDDLE, RADIUS, PANEL.faded(0.88), None)];
    let lit = |axis: Axis| match (desk.turns, hot) {
        (Some(turns), _) => turns == axis || turns == Axis::Both,
        (None, Some(BallPart::Bar(bar))) => bar == axis,
        (None, Some(BallPart::Middle)) => true,
        _ => false,
    };
    for (axis, from, to) in [
        (Axis::Around, 0.28, 0.72),
        (Axis::Tilt, -0.24, 0.2),
        (Axis::Tilt, 0.8, 1.24),
    ] {
        let stroke = match lit(axis) {
            true => (6.0, BONE),
            false => (3.5, BONE.faded(0.4)),
        };
        let points = (0..=20).map(|i| {
            let angle = PI * (from + (to - from) * i as f32 / 20.0);
            MIDDLE + RIM * Vec2::from_angle(angle)
        });
        marks.push(Mark::Line {
            points: points.collect(),
            stroke,
        });
    }
    for (face, at, near) in ends(&desk.camera) {
        let is_front = near > -0.05;
        if near > HIDDEN {
            marks.push(Mark::Line {
                points: vec![MIDDLE, at],
                stroke: (2.0, BONE.faded(if is_front { 0.6 } else { 0.2 })),
            });
        }
        let (size, fill) = match (hot == Some(BallPart::End(face)), is_front) {
            (true, _) => (11.0, BONE),
            (_, true) => (9.5, BONE),
            _ => (9.5, DIM.faded(0.55)),
        };
        marks.push(disc(at, size, fill, Some((1.0, PANEL))));
    }
    // Where a parked light comes from.
    if let Some(light) = &desk.parked {
        let [right, up, forward] = desk.camera.axes();
        let at = MIDDLE + SUN * vec2(light.lamp.dot(right), -light.lamp.dot(up));
        let is_behind = light.lamp.dot(forward) > 0.0;
        let fill = if is_behind { PANEL } else { OUT };
        marks.push(disc(at, 5.5, PANEL, None));
        marks.push(disc(at, 3.5, fill, Some((1.5, OUT))));
    }
    marks
}

/// The first letter of each end that is in front, and the middle of where it goes.
pub fn letters(camera: &OrbitCamera) -> impl Iterator<Item = (&'static str, [f32; 2])> {
    let ends = ends(camera).into_iter();
    ends.filter(|(.., near)| *near > -0.05)
        .map(|(face, at, _)| (&face.label()[..1], at.into()))
}

/// What the words lie on.
pub fn words_color(desk: &Desk<'_>) -> Color {
    match desk.turns {
        Some(_) => OXBLOOD,
        None => PANEL.faded(0.88),
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;

    #[test]
    fn every_end_that_shows_can_be_clicked() {
        let camera = OrbitCamera {
            target: Vec3::ZERO,
            yaw: 0.6,
            pitch: 0.4,
            distance: 3.0,
        };
        for (face, at, near) in ends(&camera) {
            if near > 0.0 {
                assert_eq!(part_at(&camera, at.into()), Some(BallPart::End(face)));
            }
        }
        let bottom = MIDDLE + vec2(0.0, RIM);
        let around = Some(BallPart::Bar(Axis::Around));
        assert_eq!(part_at(&camera, bottom.into()), around);
        let side = MIDDLE - vec2(RIM, 0.0);
        let tilt = Some(BallPart::Bar(Axis::Tilt));
        assert_eq!(part_at(&camera, side.into()), tilt);
        assert_eq!(part_at(&camera, ROOM), None);
    }
}
