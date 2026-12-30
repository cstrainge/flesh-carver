//! Lays the cut-out picture of a creature on a sheet of butcher paper, with its shadow under it.
//!
//! The helper for Windows Explorer has this file in it too (packaging/windows/explorer), so it needs
//! nothing but `png`. The Mac app draws the same in packaging/mac/preview/preview.m.

/// Like the steak that creatures have without a picture, so that both look alike in a list.
const PAPER: &[u8] = include_bytes!("../pictures/paper.png");
/// How much of the paper's width and height the creature can take up.
const ROOM: [f32; 2] = [0.86, 0.72];
/// The rest is in parts of the paper's height. The corner that is folded over takes room at the
/// top, so the creature lies a little below the middle.
const LOWER: f32 = 0.035;
/// How far away its shadow falls, to the right and down, and how soft that is.
const FALLS: [f32; 2] = [0.016, 0.023];
const SOFT: f32 = 0.014;
const SHADOW: [f32; 3] = [26.0, 8.0, 4.0];
const DARK: f32 = 0.6;

/// Red, green, blue and alpha, where the colors count as much as there is of them.
struct Sheet {
    size: [usize; 2],
    pixels: Vec<[f32; 4]>,
}

impl Sheet {
    fn read(png: &[u8]) -> Option<Self> {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .ok()?;
        // Nothing of ours is larger, and whatever else this is may not take up all memory.
        if reader.info().width.max(reader.info().height) > 2048 {
            return None;
        }
        let mut bytes = vec![0; reader.output_buffer_size()?];
        let about = reader.next_frame(&mut bytes).ok()?;
        if (about.color_type, about.bit_depth) != (png::ColorType::Rgba, png::BitDepth::Eight) {
            return None;
        }
        let size = [about.width as usize, about.height as usize];
        let pixels = bytes.as_chunks::<4>().0.iter().map(|pixel| {
            let there = f32::from(pixel[3]) / 255.0;
            let [red, green, blue, _] = pixel.map(|v| f32::from(v) * there);
            [red, green, blue, there]
        });
        Some(Self {
            size,
            pixels: pixels.take(size[0] * size[1]).collect(),
        })
    }

    /// Smaller, so that it fits in there. It never gets larger.
    fn fitted(&self, room: [f32; 2]) -> Self {
        let [wide, high] = [0, 1].map(|i| room[i] / self.size[i] as f32);
        let share = wide.min(high).min(1.0);
        let size = self
            .size
            .map(|side| ((side as f32 * share).round() as usize).max(1));
        let across = |i: usize| parts(self.size[i], size[i]);
        let [columns, rows] = [across(0), across(1)];
        let mut pixels = Vec::with_capacity(size[0] * size[1]);
        for row in &rows {
            for column in &columns {
                let mut sum = [0.0; 4];
                for (y, high) in row {
                    for (x, wide) in column {
                        let pixel = self.pixels[y * self.size[0] + x];
                        for (sum, v) in sum.iter_mut().zip(pixel) {
                            *sum += high * wide * v;
                        }
                    }
                }
                pixels.push(sum);
            }
        }
        Self { size, pixels }
    }

    /// Puts something on top. Its corner goes there. Nothing hangs over the edge of this one.
    fn cover(&mut self, top: &Self, corner: [f32; 2]) {
        let corner = corner.map(|at| at.round() as i64);
        let [wide, high] = top.size;
        for (i, pixel) in top.pixels.iter().enumerate() {
            let x = corner[0] + (i % wide) as i64;
            let y = corner[1] + (i / wide % high) as i64;
            let size = self.size.map(|side| side as i64);
            if (0..size[0]).contains(&x) && (0..size[1]).contains(&y) {
                let under = &mut self.pixels[(y * size[0] + x) as usize];
                let paper = under[3];
                for (under, top) in under.iter_mut().zip(pixel) {
                    *under = *under * (1.0 - pixel[3]) + top * paper;
                }
            }
        }
    }

    /// The shadow of this, with room for its soft edges: so much on each side.
    fn shadow(&self, soft: f32) -> (Self, usize) {
        let reach = (3.0 * soft).ceil() as usize;
        let weights: Vec<f32> = (0..=2 * reach)
            .map(|i| (-0.5 * ((i as f32 - reach as f32) / soft).powi(2)).exp())
            .collect();
        let all: f32 = weights.iter().sum();
        let [wide, high] = self.size;
        // First to the sides and then up and down, which comes to the same as both at once.
        let size = [wide + 2 * reach, high + 2 * reach];
        let mut across = vec![0.0; size[0] * high];
        for (i, pixel) in self.pixels.iter().enumerate() {
            for (to, weight) in weights.iter().enumerate() {
                across[i / wide * size[0] + i % wide + to] += pixel[3] * weight / all;
            }
        }
        let mut cover = vec![0.0; size[0] * size[1]];
        for (i, there) in across.iter().enumerate() {
            for (to, weight) in weights.iter().enumerate() {
                cover[i + to * size[0]] += there * weight / all;
            }
        }
        let [red, green, blue] = SHADOW;
        let pixels = cover.iter().map(|cover| {
            let there = DARK * cover;
            [red * there, green * there, blue * there, there]
        });
        let pixels = pixels.collect();
        (Self { size, pixels }, reach)
    }

    fn bytes(&self) -> Vec<u8> {
        let bytes = self.pixels.iter().flat_map(|&[red, green, blue, there]| {
            let color = |v: f32| (v / there.max(1e-6)).round() as u8;
            let there_too = (there * 255.0).round() as u8;
            [color(red), color(green), color(blue), there_too]
        });
        bytes.collect()
    }
}

/// Which of so many pixels go into each of fewer ones, and what share of it each is.
fn parts(from: usize, to: usize) -> Vec<Vec<(usize, f32)>> {
    let each = from as f32 / to as f32;
    let part = |i: usize| {
        let [start, end] = [i as f32 * each, (i + 1) as f32 * each];
        let last = (end.ceil() as usize).min(from);
        (start as usize..last)
            .map(|at| {
                let share = end.min((at + 1) as f32) - start.max(at as f32);
                (at, share.max(0.0) / each)
            })
            .collect()
    };
    (0..to).map(part).collect()
}

/// The creature from this PNG on paper that is at most so many pixels high: its size, and red,
/// green, blue and alpha of each pixel. This takes a moment, so do it away from the window. None
/// if there is something wrong with the picture.
pub(crate) fn lay(creature: &[u8], high: u32) -> Option<([u32; 2], Vec<u8>)> {
    let mut paper = Sheet::read(PAPER)?.fitted([f32::INFINITY, high.max(1) as f32]);
    let [wide, high] = paper.size.map(|side| side as f32);
    let creature = Sheet::read(creature)?.fitted([ROOM[0] * wide, ROOM[1] * high]);
    let [x, y] = [(0, wide), (1, high)].map(|(i, room)| (room - creature.size[i] as f32) / 2.0);
    let y = y + LOWER * high;
    let (shadow, reach) = creature.shadow(SOFT * high);
    let [right, down] = FALLS.map(|fall| fall * high - reach as f32);
    paper.cover(&shadow, [x + right, y + down]);
    paper.cover(&creature, [x, y]);
    Some((paper.size.map(|side| side as u32), paper.bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::png;

    fn wrap(creature: &[u8]) -> Option<Vec<u8>> {
        let (size, pixels) = lay(creature, u32::MAX)?;
        png(size, &pixels).ok()
    }

    #[test]
    fn a_creature_lies_whole_on_the_paper_with_a_shadow() {
        // As wide as they get, and with nothing in its upper half.
        let size = [512, 256];
        let green = |i: usize| {
            if i / 512 < 128 {
                [0; 4]
            } else {
                [0, 200, 0, 255]
            }
        };
        let pixels: Vec<u8> = (0..512 * 256).flat_map(green).collect();
        let wrapped = wrap(&png(size, &pixels).unwrap()).unwrap();
        let [paper, wrapped] = [PAPER, &wrapped].map(|png| Sheet::read(png).unwrap());
        assert_eq!(paper.size, wrapped.size);
        let [wide, high] = paper.size;
        let is_green = |pixel: &[f32; 4]| pixel[1] > 199.0 && pixel[0] < 1.0;
        let count = wrapped
            .pixels
            .iter()
            .filter(|pixel| is_green(pixel))
            .count() as f32;
        let expected = (ROOM[0] * wide as f32).powi(2) / 4.0;
        assert!(
            (count / expected - 1.0).abs() < 0.02,
            "{count} of {expected}"
        );
        // The paper keeps its shape, and is dark just under the creature only.
        let brightness = |sheet: &Sheet, x: usize, y: usize| sheet.pixels[y * wide + x][0];
        for (a, b) in paper.pixels.iter().zip(&wrapped.pixels) {
            assert!((a[3] - b[3]).abs() < 0.01);
        }
        let end = wrapped.pixels.iter().rposition(is_green).unwrap() / wide;
        let [before, after] = [&paper, &wrapped].map(|it| brightness(it, wide / 2, end + 4));
        assert!(after < 0.8 * before, "{before} {after}");
        let [before, after] = [&paper, &wrapped].map(|it| brightness(it, wide / 2, high - 9));
        assert!((before - after).abs() < 1.5);
        assert!(wrap(b"not a picture").is_none());
    }
}
