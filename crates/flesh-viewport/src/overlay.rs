//! Sorts the bones and joints that show over the creature into tiles of the image, so that no
//! pixel has to look at those that are nowhere near it.

use flesh_kernel::Vec3;

use crate::{Frame, Markers, OrbitCamera, Studio};

/// The words that the tiles, what is in them and the bones may take together.
pub const WORDS: usize = 1 << 17;
/// The words of a bone: its start, whether it is secondary or lit up, and the way to its end. The same as
/// in `viewport.wgsl`.
const BONE: usize = 7;
/// Marks a piece of a curved bone that is lit up. The same as in `viewport.wgsl`.
const LIT: u32 = 2;
/// Marks a joint in a tile. The same as in `viewport.wgsl`.
const JOINT: u32 = 1 << 31;
/// How many pixels a tile has along each side, at least.
const TILE: u32 = 32;
/// How far from the middle of a bone and of a joint anything of it shows, in the pixels of
/// `pixels_away`, with a little to spare. A square and a plus reach further at their corners.
const REACHES: [f32; 2] = [2.0, 12.5];
/// The same for a bone that is lit up.
const LIT_REACH: f32 = 3.0;
/// Nothing shows closer to the eye than this.
const CLOSE: f32 = 1e-4;

/// The bones and joints of a creature.
#[derive(Default)]
pub struct Overlay {
    bones: Vec<([Vec3; 2], bool)>,
    /// `None` for those on a part that is hidden.
    joints: Vec<Option<Vec3>>,
}

/// What goes into the buffer.
pub struct Tiles {
    /// First where each tile starts, and where the last one ends. Then what is in them: the
    /// first word of a bone, or the number of a joint. Then the bones.
    pub words: Vec<u32>,
    /// How many pixels a tile has along each side, and how many tiles there are in a row.
    pub side: u32,
    pub columns: u32,
}

impl Overlay {
    pub fn new(studio: &Studio) -> Self {
        let parts = studio.seen().parts().iter().filter(|part| !part.is_muscle);
        let bone = |part: &flesh_kernel::Part| {
            let is_secondary = part.is_secondary;
            let pieces = part.posed.line().pieces();
            pieces.map(move |[start, end]| ([start, end - start], is_secondary))
        };
        let joints = studio.handles().iter();
        let joints = joints.map(|h| studio.shows_joint(h.joint).then_some(h.position));
        Self {
            bones: parts.flat_map(bone).collect(),
            joints: joints.collect(),
        }
    }

    pub fn tiles(&self, frame: &Frame) -> Tiles {
        let mut side = TILE;
        loop {
            let tiles = self.sorted(frame, side);
            // Even with a single tile it cannot be more than everything there is.
            if tiles.words.len() <= WORDS || tiles.columns == 1 {
                return tiles;
            }
            side *= 2;
        }
    }

    fn sorted(&self, frame: &Frame, side: u32) -> Tiles {
        let [columns, rows] = frame.size.map(|long| long.div_ceil(side).max(1));
        let mut found: Vec<(u32, u32)> = Vec::new();
        let sheet = Sheet::new(frame);
        let mut add = |line: [Vec3; 2], reach: f32, what: u32| {
            sheet.cover(
                line,
                reach,
                [side as f32, columns as f32, rows as f32],
                |x, y| {
                    found.push((x + y * columns, what));
                },
            );
        };
        let shown = if frame.show_bones {
            &self.bones[..]
        } else {
            &[]
        };
        let lit = frame.lit_bone.filter(|bone| !bone.is_straight());
        let lit = lit.into_iter().flat_map(flesh_kernel::BoneLine::pieces);
        let lit = lit.map(|[start, end]| ([start, end - start], LIT));
        let shown = shown
            .iter()
            .map(|(line, is_secondary)| (*line, u32::from(*is_secondary)));
        let bones: Vec<_> = shown.chain(lit).collect();
        for (i, ([start, long], kind)) in bones.iter().enumerate() {
            let reach = if *kind == LIT { LIT_REACH } else { REACHES[0] };
            add([*start, *start + *long], reach, i as u32);
        }
        let shows_joints = frame.tool.markers() != Markers::None;
        for (i, joint) in self.joints.iter().enumerate().filter(|_| shows_joints) {
            let Some(joint) = joint else {
                continue;
            };
            if frame.show_bones || frame.hot_handle == Some(i) {
                add([*joint; 2], REACHES[1], JOINT | i as u32);
            }
        }
        let first = (columns * rows + 1) as usize;
        let bones_at = first + found.len();
        let mut words = vec![0; bones_at];
        for (tile, _) in &found {
            words[*tile as usize + 1] += 1;
        }
        words[0] = first as u32;
        for tile in 1..first {
            words[tile] += words[tile - 1];
        }
        let mut next = words[..first].to_vec();
        for (tile, what) in found {
            let at = &mut next[tile as usize];
            words[*at as usize] = match what & JOINT {
                0 => (bones_at + BONE * what as usize) as u32,
                _ => what,
            };
            *at += 1;
        }
        for ([start, long], kind) in bones {
            words.extend(start.to_array().map(f32::to_bits));
            words.push(kind);
            words.extend(long.to_array().map(f32::to_bits));
        }
        Tiles {
            words,
            side,
            columns,
        }
    }
}

/// Finds places in the image.
struct Sheet {
    eye: Vec3,
    axes: [Vec3; 3],
    /// Pixels from the middle of the image to its edges.
    half: [f32; 2],
    /// How many pixels something is wide that is as wide as it is far away.
    zoom: f32,
    /// How many pixels one of `pixels_away` is.
    scale: f32,
}

impl Sheet {
    fn new(frame: &Frame) -> Self {
        let half = frame.size.map(|long| 0.5 * long as f32);
        let zoom = half[1] / OrbitCamera::HALF_HEIGHT;
        // A pixel at the edge of the image covers less of an angle than one in its middle.
        let corner = half.map(|half| half / zoom);
        let stretch = 1.0 + corner[0] * corner[0] + corner[1] * corner[1];
        Self {
            eye: frame.camera.eye(),
            axes: frame.camera.axes(),
            half,
            zoom,
            scale: (2.0 * half[1] / 900.0).max(1.0) * stretch,
        }
    }

    /// Calls `found` for the column and row of every tile that a line can show in.
    fn cover(
        &self,
        line: [Vec3; 2],
        reach: f32,
        [side, columns, rows]: [f32; 3],
        mut found: impl FnMut(u32, u32),
    ) {
        let [right, up, forward] = self.axes;
        let [mut a, mut b] = line.map(|p| p - self.eye);
        let [from, to] = [a, b].map(|p| p.dot(forward));
        if from.max(to) < CLOSE {
            return;
        }
        // What is behind the eye would come out in front of it.
        let cut = |p: Vec3, q: Vec3, from: f32, to: f32| p.lerp(q, (CLOSE - from) / (to - from));
        if from < CLOSE {
            a = cut(a, b, from, to);
        } else if to < CLOSE {
            b = cut(b, a, to, from);
        }
        let place = |p: Vec3| {
            let zoom = self.zoom / p.dot(forward).max(CLOSE);
            [
                self.half[0] + p.dot(right) * zoom,
                self.half[1] - p.dot(up) * zoom,
            ]
        };
        let [mut a, mut b] = [place(a), place(b)];
        if a[1] > b[1] {
            std::mem::swap(&mut a, &mut b);
        }
        let reach = reach * self.scale + 1.0;
        let tile = |at: f32, count: f32| (at / side).floor().clamp(0.0, count - 1.0) as u32;
        if b[1] + reach < 0.0 || a[1] - reach > rows * side {
            return;
        }
        for y in tile(a[1] - reach, rows)..=tile(b[1] + reach, rows) {
            // The piece of the line that is close enough to this row of tiles.
            let [top, bottom] = [y as f32, y as f32 + 1.0].map(|y| y * side);
            let across = |at: f32| {
                let t = (at - a[1]) / (b[1] - a[1]).max(1e-6);
                a[0] + (b[0] - a[0]) * t.clamp(0.0, 1.0)
            };
            let [p, q] = [across(top - reach), across(bottom + reach)];
            let [left, right] = [p.min(q) - reach, p.max(q) + reach];
            if right < 0.0 || left > columns * side {
                continue;
            }
            for x in tile(left, columns)..=tile(right, columns) {
                found(x, y);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Light, Tool, clawed_arm};

    fn frame(studio: &Studio, distance: f32, yaw: f32) -> Frame {
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.distance *= distance;
        camera.yaw = yaw;
        Frame {
            camera,
            size: [1000, 600],
            samples: 1,
            show_bones: true,
            bone_strength: 1.0,
            lit_bone: None,
            hot_handle: None,
            tool: Tool::Pose,
            ground: None,
            light: Light::default(),
        }
    }

    /// Whether anything of a line shows in a pixel, going by the shader.
    fn shows(frame: &Frame, line: [Vec3; 2], reach: f32, at: [f32; 2]) -> bool {
        let [width, height] = frame.size.map(|long| long as f32);
        let from_middle = [
            (at[0] - 0.5 * width) / height,
            (0.5 * height - at[1]) / height,
        ];
        let ray = frame.camera.ray(from_middle[0], from_middle[1]);
        let [start, end] = line.map(|p| p - frame.camera.eye());
        let bone = end - start;
        let along = bone.dot(ray);
        let spread = (bone.dot(bone) - along * along).max(1e-9);
        let u = ((start.dot(ray) * along - start.dot(bone)) / spread).clamp(0.0, 1.0);
        let point = start + bone * u;
        let depth = point.dot(ray);
        let pixel = 2.0 * OrbitCamera::HALF_HEIGHT / height;
        depth > 0.0 && point.distance(ray * depth) / (depth * pixel) < reach
    }

    #[test]
    fn every_pixel_finds_the_bones_and_joints_that_it_shows() {
        let studio = Studio::new(clawed_arm());
        let overlay = Overlay::new(&studio);
        let mut seen = 0;
        // From afar, and from inside of the arm.
        for (distance, yaw) in [(1.0, 0.3), (0.3, 1.2), (0.02, 2.0), (0.01, 4.0)] {
            let frame = frame(&studio, distance, yaw);
            let tiles = overlay.tiles(&frame);
            let bones_at = tiles.words.len() - BONE * overlay.bones.len();
            for i in 0..6000 {
                let at = [(i * 37 % 1000) as f32 + 0.5, (i * 101 % 600) as f32 + 0.5];
                let tile = at.map(|at| at as u32 / tiles.side);
                let tile = (tile[0] + tile[1] * tiles.columns) as usize;
                let [from, to] = [tiles.words[tile], tiles.words[tile + 1]];
                let here = &tiles.words[from as usize..to as usize];
                for (i, ([start, long], _)) in overlay.bones.iter().enumerate() {
                    if shows(&frame, [*start, *start + *long], 1.5, at) {
                        assert!(here.contains(&((bones_at + BONE * i) as u32)), "bone {i}");
                        seen += 1;
                    }
                }
                for (i, joint) in overlay.joints.iter().enumerate() {
                    if shows(&frame, [joint.unwrap(); 2], 12.0, at) {
                        assert!(here.contains(&(JOINT | i as u32)), "joint {i}");
                        seen += 1;
                    }
                }
            }
        }
        assert!(seen > 200, "{seen}");
    }

    #[test]
    fn most_tiles_are_empty() {
        let studio = Studio::new(clawed_arm());
        let tiles = Overlay::new(&studio).tiles(&frame(&studio, 1.0, 0.3));
        let count = tiles.columns as usize * 600usize.div_ceil(tiles.side as usize);
        let empty = tiles.words[..=count]
            .windows(2)
            .filter(|w| w[0] == w[1])
            .count();
        assert!(2 * empty > count, "{empty} of {count}");
    }
}
