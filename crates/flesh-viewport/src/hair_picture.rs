//! Paints hair and feathers on a flat picture, for the strips in files. It works out every
//! strand as hair.wgsl does, on a lock that is straight.

use flesh_kernel::{Vec2, Vec3};
use flesh_mesh::{Kind, Texture};
use rayon::prelude::*;

use crate::hair::Lock;

/// How many places along a strand are worked out.
const STEPS: usize = 96;
/// The most strands of one lock in a picture. Fewer are drawn fatter.
const MOST_STRANDS: f32 = 160.0;
/// The most locks next to each other on a picture for several.
const NEIGHBORS: u32 = 12;
/// The point of a lock where it is as thick as it gets.
pub(crate) const THICKEST: usize = 5;
/// How thick the hairs of fur are, relative to others. The same as in hair.wgsl.
const FINE: f32 = 0.12;
/// How many of them are left in a picture.
const OPEN: f32 = 0.5;
/// Empty pixels around each picture, so that they don't run into each other from afar.
const MARGIN: f32 = 6.0;

/// What a part of the picture shows.
#[derive(Clone, Debug)]
pub(crate) struct Tile {
    pub lock: Lock,
    /// Whether it shows several like it.
    pub group: Option<Group>,
}

/// Some locks next to each other.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Group {
    pub count: u32,
    /// How wide one of them is, compared with all of it.
    pub narrow: f32,
}

impl Group {
    fn tamed(self) -> Self {
        Self {
            count: self.count.clamp(2, NEIGHBORS),
            narrow: self.narrow.clamp(0.02, 0.6),
        }
    }
}

/// Where a [`Tile`] is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    /// The corner at the root and the one at the tip, from 0 to 1.
    pub low: Vec2,
    pub high: Vec2,
    /// How far it reaches to the side, in radii of the lock where that is thickest.
    pub reach: f32,
    /// How far up it goes, in lengths of the lock.
    pub up: f32,
}

/// A strand on its way up the picture.
struct Strand {
    dots: Vec<Dot>,
    /// What is further to the front is drawn over the rest.
    depth: f32,
}

#[derive(Clone, Copy)]
struct Dot {
    at: Vec2,
    half: f32,
    color: Vec3,
    /// How much its surface faces to the side.
    lean: f32,
}

#[derive(Clone, Copy)]
struct Pixel {
    color: Vec3,
    lean: f32,
    cover: f32,
}

fn mixed(n: u32) -> u32 {
    let x = n.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    (x >> 22) ^ x
}

fn chance(n: u32) -> f32 {
    (mixed(n) >> 8) as f32 / 16_777_216.0
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn spot(seed: u32) -> Vec2 {
    Vec2::from_angle(std::f32::consts::TAU * chance(seed)) * chance(seed.wrapping_add(2)).sqrt()
}

/// How far a strand is from the middle of its lock, in radii. The same as `strand_at` there.
/// `radius` is how thick the lock is at that place, relative to where it is thickest.
fn off(told: &[f32; 16], seed: u32, t: f32, spread: f32, radius: f32) -> Vec2 {
    use std::f32::consts::TAU;
    let [_, number, _, wave, waves, clump, frizz, stray, ..] = *told;
    let fur = told[15];
    let luck = |i: u32| chance(seed.wrapping_add(i));
    let turn = 0.8 * (1.0 - 0.75 * fur) * (5.0 * t + TAU * luck(1)).sin();
    let own = spot(seed);
    let mut off = Vec2::from_angle(turn).rotate(own);
    let whole = (number as u32).wrapping_mul(1024).wrapping_add(1023);
    let group = mixed(whole).wrapping_add(16 * (mixed(seed.wrapping_add(6)) % 7));
    off = off.lerp(
        0.85 * spot(group) + 0.12 * own,
        clump * smoothstep(0.0, 0.7, t),
    );
    if luck(7) < 0.3 * stray {
        off += own * (mix(1.0, 1.0 / radius.max(1e-9), fur) * t * (1.0 + 3.0 * luck(8)));
    }
    off *= spread;
    let kink = |n: f32, i: u32| (n * t + TAU * luck(i)).sin();
    off += 0.45
        * frizz
        * t
        * Vec2::new(
            kink(19.0, 9) + 0.6 * kink(37.0, 10),
            kink(23.0, 11) + 0.6 * kink(41.0, 12),
        );
    let phase =
        TAU * (waves * t + chance(whole) + 0.12 * chance(group.wrapping_add(1))) + 0.5 * luck(13);
    off + 1.5 * wave * smoothstep(0.0, 0.3, t) * Vec2::new(phase.sin(), wave * phase.cos())
}

fn long(lock: &Lock) -> f32 {
    let points = lock.points().windows(2);
    points
        .map(|p| p[0].0.distance(p[1].0))
        .sum::<f32>()
        .max(1e-6)
}

fn colors(told: &[f32; 16]) -> [Vec3; 2] {
    [
        Vec3::from_slice(&told[8..11]),
        Vec3::from_slice(&told[11..14]),
    ]
}

/// The strands of a lock with its root at zero. To the side one is its radius, and up its length.
fn hairs(lock: &Lock, number: u32) -> Vec<Strand> {
    let mut told = lock.told();
    told[1] += (number * 7919) as f32;
    let [root, tip] = colors(&told);
    let share = told[0].clamp(1.0, MOST_STRANDS);
    let fur = told[15];
    let spread = 1.0 - 1.0 / share.sqrt();
    let full = lock.points()[THICKEST].1.max(1e-9);
    // Strips are as wide all the way, so it gets thinner in here.
    let radius = |t: f32| {
        let at = t * 15.0;
        let i = (at as usize).min(14);
        mix(lock.points()[i].1, lock.points()[i + 1].1, at - i as f32) / full
    };
    let strand = |index: u32| {
        let first = (told[1] as u32).wrapping_mul(1024);
        let seed = mixed(first.wrapping_add(index));
        let luck = |i: u32| chance(seed.wrapping_add(i));
        // On a strip of its own a lock of fur would look like a leaf if they all went to its end.
        let ragged = mix(1.0, mix(0.55, 1.0, luck(14).sqrt()), fur * spread);
        let reach = (1.0 - 0.3 * luck(3) * luck(4) * spread) * ragged;
        let front = off(&told, seed, 0.5, spread, radius(0.5)).y;
        let thick = mix(1.0, 1.3, spread) / share.sqrt();
        let thick = thick * mix(1.0, FINE, fur * spread);
        let dots = (0..=STEPS).map(|i| {
            let t = i as f32 / STEPS as f32;
            let away = off(&told, seed, t * reach, spread, radius(t * reach));
            let shade = mix(mix(0.5, 0.75, fur), 1.0, smoothstep(-1.0, 0.8, away.y))
                * mix(mix(0.6, 0.8, fur), 1.0, smoothstep(0.0, 0.25, t))
                * mix(mix(0.7, 0.9, fur), mix(1.3, 1.1, fur), luck(5));
            Dot {
                at: Vec2::new(away.x * radius(t * reach), t * reach),
                half: thick * (1.0 - mix(0.7, 0.95, fur.max(1.0 - spread)) * t * t),
                color: root.lerp(tip, t) * shade,
                lean: (0.6 * away.x).clamp(-0.8, 0.8),
            }
        });
        Strand {
            dots: dots.collect(),
            depth: front,
        }
    };
    // All hairs of fur would run together into one lump, with no gaps but at the ends.
    let count = share * mix(1.0, OPEN, fur * spread);
    (0..count.ceil() as u32).map(strand).collect()
}

/// The same for a feather. See `barb` in hair.wgsl.
fn barbs(lock: &Lock) -> Vec<Strand> {
    let told = lock.told();
    let [root, tip] = colors(&told);
    let zipped = told[15];
    let loose = 1.0 - zipped;
    let pairs = ((told[0] as u32).saturating_sub(1) / 2).max(1);
    // One is as wide as the feather to the side, and as long as it is up.
    let wide = lock.points()[0].1.max(1e-9) / long(lock);
    let paint = |s: f32, open: f32, own: f32| root.lerp(tip, s) * mix(0.7, 1.4, own) * open;
    let shaft = (0..=STEPS).map(|i| {
        let t = i as f32 / STEPS as f32;
        Dot {
            at: Vec2::new(0.0, 0.97 * t),
            half: mix(0.07, 0.4, loose * loose) * mix(1.0, 0.25, loose) * (1.0 - 0.85 * t),
            color: paint(t, 1.0, 1.0),
            lean: 0.0,
        }
    });
    let shaft = Strand {
        dots: shaft.collect(),
        depth: 0.5,
    };
    let barb = |index: u32| {
        let seed = mixed((told[1] as u32).wrapping_mul(1024).wrapping_add(index));
        let luck = |i: u32| chance(seed.wrapping_add(i));
        let s = mix(0.07, 1.0, (((index - 1) / 2) as f32 + 0.5) / pairs as f32);
        let hand = (index & 1) as f32 * 2.0 - 1.0;
        let around = std::f32::consts::PI * loose * loose * (luck(4) - 0.5);
        let reach = smoothstep(0.0, 0.3, s).sqrt()
            * (1.0 - s.powi(5)).max(0.0).sqrt()
            * (1.0 - 0.45 * loose * luck(0));
        let lean = 0.8 + 0.9 * loose * (luck(1) - 0.5);
        let own = mix(0.5, luck(5), 0.15 + 0.85 * loose);
        let curl = loose * 2.4 * (luck(2) - 0.5);
        let dots = (0..=8).map(|i| {
            let t = i as f32 / 8.0;
            let open = 1.0 - if hand < 0.0 { 0.45 } else { 0.15 } * t * zipped;
            let half = 0.5 / pairs as f32 * mix(0.22, 1.0, zipped * (2.0 - zipped));
            Dot {
                at: Vec2::new(
                    reach * (hand * t * around.cos() - around.sin() * curl * t * t),
                    s + reach * wide * lean * t * (0.6 + 0.4 * t),
                ),
                // Up is longer than to the side.
                half: half * (1.0 - 0.7 * loose * t) / wide,
                color: paint(s, open, own),
                lean: 0.25 * hand,
            }
        });
        Strand {
            dots: dots.collect(),
            depth: hand * around.sin() - 0.01 * s,
        }
    };
    let mut all: Vec<_> = (1..=2 * pairs).map(barb).collect();
    all.push(shaft);
    all
}

/// Makes a tuft of fur pointed at both ends, or strips of it look like cut paper: its hairs start
/// one above the other, and those at its sides are short. To the side `reach` is as far as it goes.
fn point(hairs: &mut [Strand], fur: f32, reach: f32, seed: u32) {
    for (i, hair) in hairs.iter_mut().enumerate() {
        let luck = |n: u32| chance(mixed(seed.wrapping_add(i as u32)).wrapping_add(n));
        let middle = hair.dots[hair.dots.len() / 2].at.x;
        let aside = (middle.abs() / reach).min(1.0).powi(2);
        let start = fur * (0.22 * luck(0) + 0.22 * aside);
        let end = 1.0 - fur * (0.1 * luck(1) + 0.4 * aside);
        let last = hair.dots.len() as f32 - 1.0;
        for (k, dot) in hair.dots.iter_mut().enumerate() {
            dot.at.y = start + dot.at.y * (end - start);
            dot.half *= mix(1.0, smoothstep(-0.05, 0.3, k as f32 / last), fur);
        }
    }
}

impl Tile {
    fn strands(&self) -> Vec<Strand> {
        let told = self.lock.told();
        let fur = told[15] * (1.0 - 1.0 / told[0].max(1.0).sqrt());
        let mut all = match (self.lock.vane_side(), self.group.map(Group::tamed)) {
            (Some(_), _) => barbs(&self.lock),
            (None, None) => {
                let mut hairs = hairs(&self.lock, 0);
                point(&mut hairs, fur, 1.0, 0);
                hairs
            }
            (None, Some(Group { count, narrow })) => {
                let mut hairs: Vec<_> = (0..count)
                    .flat_map(|n| {
                        let mut hairs = hairs(&self.lock, n);
                        let t = (n as f32 + 0.5) / count as f32;
                        let aside = (1.0 - narrow) * (2.0 * t - 1.0);
                        let back = chance(n);
                        let most = mix(0.8, 1.0, chance(n + 64));
                        for (i, hair) in hairs.iter_mut().enumerate() {
                            // Or it would end like something cut from paper.
                            let own = chance(4096 * (n + 1) + i as u32).sqrt();
                            let short = most * mix(0.45, 1.0, own);
                            hair.depth += 1.5 * back;
                            for dot in &mut hair.dots {
                                dot.at = Vec2::new(aside + narrow * dot.at.x, short * dot.at.y);
                                dot.half *= narrow;
                            }
                        }
                        hairs
                    })
                    .collect();
                point(&mut hairs, fur, 1.0, 4096);
                hairs
            }
        };
        all.sort_by(|a, b| a.depth.total_cmp(&b.depth));
        all
    }
}

/// Paints the tiles on one square picture. Returns where each is, with the color, the normals
/// and the opacity.
pub(crate) fn paint(tiles: &[Tile], side: usize) -> (Vec<Place>, Vec<Texture>) {
    // Each is about twice as high as wide.
    let rows = (1..).find(|rows| 2 * rows * rows >= tiles.len());
    let rows = rows.unwrap_or(1).max(1);
    let columns = tiles.len().div_ceil(rows).max(1);
    let [wide, high] = [side / columns, side / rows];
    let painted: Vec<_> = tiles
        .par_iter()
        .map(|tile| painted(tile, [wide, high]))
        .collect();
    let mut places = Vec::new();
    let mut color = vec![0; 3 * side * side];
    let mut normal = [128, 128, 255].repeat(side * side);
    let mut opacity = vec![0; side * side];
    for (i, (pixels, reach, up)) in painted.into_iter().enumerate() {
        let (left, top) = (i % columns * wide, i / columns * high);
        for (k, pixel) in pixels.iter().enumerate() {
            let at = (top + k / wide) * side + left + k % wide;
            let shade = |v: f32| {
                let v = v.clamp(0.0, 1.0);
                let v = match v <= 0.003_130_8 {
                    true => 12.92 * v,
                    false => 1.055 * v.powf(1.0 / 2.4) - 0.055,
                };
                (255.0 * v).round() as u8
            };
            for (c, v) in pixel.color.to_array().into_iter().enumerate() {
                color[3 * at + c] = shade(v);
            }
            let out = Vec3::new(pixel.lean, 0.0, 1.0).normalize();
            for (c, v) in out.to_array().into_iter().enumerate() {
                normal[3 * at + c] = (127.5 * v + 127.5).round() as u8;
            }
            opacity[at] = (255.0 * pixel.cover).round() as u8;
        }
        let whole = side as f32;
        places.push(Place {
            low: Vec2::new(left as f32 + MARGIN, whole - (top + high) as f32 + MARGIN) / whole,
            high: Vec2::new((left + wide) as f32 - MARGIN, whole - top as f32 - MARGIN) / whole,
            reach,
            up,
        });
    }
    let picture = |shows: &str, channels, pixels| Texture {
        kind: Kind::Hair,
        shows: shows.into(),
        side,
        channels,
        pixels,
    };
    let pictures = vec![
        picture("color", 3, color),
        picture("normal", 3, normal),
        picture("opacity", 1, opacity),
    ];
    (places, pictures)
}

fn painted(tile: &Tile, [wide, high]: [usize; 2]) -> (Vec<Pixel>, f32, f32) {
    let strands = tile.strands();
    let dots = || strands.iter().flat_map(|strand| &strand.dots);
    // A few that stand out the most may be cut off. Else the rest would get few pixels.
    let mut aside: Vec<f32> = dots().map(|dot| dot.at.x.abs() + dot.half).collect();
    aside.sort_by(f32::total_cmp);
    let reach = match &tile.group {
        Some(_) => 1.0,
        None => aside[(aside.len() - 1) * 99 / 100].clamp(0.3, 4.0),
    };
    let up = dots().fold(1.0, |up: f32, dot| up.max(dot.at.y)).min(1.4);
    let [root, tip] = colors(&tile.lock.told());
    let inner = Vec2::new(wide as f32, high as f32) - 2.0 * MARGIN;
    // Between the strands is their color too, or they would get dark edges from afar.
    let bare = (0..wide * high).map(|k| {
        let t = 1.0 - ((k / wide) as f32 - MARGIN) / inner.y;
        Pixel {
            color: root.lerp(tip, (t * up).clamp(0.0, 1.0)) * 0.85,
            lean: 0.0,
            cover: 0.0,
        }
    });
    let mut pixels: Vec<_> = bare.collect();
    // How large the lock is next to its own width, so that strands are as thick any way they go.
    let slim = tile.lock.points()[THICKEST].1.max(1e-9) / long(&tile.lock);
    let slim = tile.group.map_or(slim, |group| slim / group.tamed().narrow);
    let slim = match tile.lock.vane_side() {
        Some(_) => tile.lock.points()[0].1 / long(&tile.lock),
        None => slim,
    };
    let real = Vec2::new(1.0, 1.0 / slim.max(1e-6));
    // How much of that one pixel is.
    let step = Vec2::new(2.0 * reach, up) / inner * real;
    for strand in &strands {
        for pair in strand.dots.windows(2) {
            draw(&mut pixels, [wide, high], pair, real, step, reach);
        }
    }
    (pixels, reach, up)
}

/// Draws a piece of a strand. `real` turns places on the lock into widths of it.
fn draw(
    pixels: &mut [Pixel],
    [wide, high]: [usize; 2],
    pair: &[Dot],
    real: Vec2,
    step: Vec2,
    reach: f32,
) {
    let (a, b) = (pair[0], pair[1]);
    let from = a.at * real;
    let way = b.at * real - from;
    let thick = a.half.max(b.half);
    // From the low left corner, in pixels.
    let on = |p: Vec2| (p + Vec2::new(reach, 0.0)) / step + MARGIN;
    let low = on(from.min(from + way) - thick) - 1.0;
    let low = low.max(Vec2::splat(MARGIN - 2.0));
    let top = on(from.max(from + way) + thick) + 1.0;
    let top = top.min(Vec2::new(wide as f32, high as f32) - MARGIN + 2.0);
    for y in low.y as usize..top.y.max(0.0) as usize {
        for x in low.x as usize..top.x.max(0.0) as usize {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let p = (p - MARGIN) * step - Vec2::new(reach, 0.0) - from;
            let t = (p.dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0);
            let off = p - way * t;
            let away = off.length();
            // How large a pixel is on the way there.
            let pixel = match away > 1e-9 {
                true => (off / away * step).length(),
                false => step.min_element(),
            };
            let half = mix(a.half, b.half, t).max(0.6 * pixel);
            let cover = ((half - away) / pixel + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let round = off.x / half;
            let under = &mut pixels[(high - 1 - y) * wide + x];
            under.color = under.color.lerp(a.color.lerp(b.color, t), cover);
            let lean = mix(a.lean, b.lean, t) + 0.4 * round;
            under.lean = mix(under.lean, lean, cover);
            under.cover = mix(under.cover, 1.0, cover);
        }
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::HairLook;

    use super::*;

    #[test]
    fn a_tuft_of_fur_is_pointed_and_has_no_square_end() {
        let run = [Vec3::ZERO, 0.03 * Vec3::Y];
        let covered = |fur: f32| {
            let look = HairLook {
                fur,
                ..HairLook::default()
            };
            let lock = Lock::draped(&|_| 1.0, &run, 0.005, 0.3, look, 7);
            let group = Some(Group {
                count: 3,
                narrow: 0.4,
            });
            let (pixels, ..) = painted(&Tile { lock, group }, [128, 256]);
            // How much of the tile is covered in each row, from the root up.
            let rows = pixels.chunks(128).rev();
            let rows = rows.map(|row| row.iter().map(|pixel| pixel.cover).sum::<f32>() / 128.0);
            rows.collect::<Vec<_>>()
        };
        let (fur, hair) = (covered(1.0), covered(0.0));
        let middle = fur[128];
        assert!(middle > 0.25, "{middle}");
        assert!(fur[12] < 0.4 * middle && fur[235] < 0.4 * middle);
        // Long hair still covers the skin that it grows from.
        assert!(hair[12] > 2.0 * fur[12], "{} {}", hair[12], fur[12]);
    }
}
