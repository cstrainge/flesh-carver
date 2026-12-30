use flesh_kernel::{PosedPelt, Tile, Vec3};

/// Words before the table, and words of a piece. The same as in `field.wgsl`.
const HEAD: usize = 12;
const TILE: usize = 18;

/// A pelt as `field.wgsl` reads it: a head, the table of cells, the lists of what is in
/// them, and then the pieces.
pub fn hide_words(hide: Option<&PosedPelt>) -> Vec<u32> {
    let mut words = vec![0; HEAD];
    let Some(hide) = hide.filter(|hide| !hide.tiles().is_empty()) else {
        return words;
    };
    let (low, cell, table, lists) = hide.grid();
    let at_lists = HEAD + 2 * table.len();
    let at_tiles = at_lists + lists.len();
    words[..HEAD].copy_from_slice(&[
        1,
        table.len() as u32 - 1,
        at_lists as u32,
        at_tiles as u32,
        low.x.to_bits(),
        low.y.to_bits(),
        low.z.to_bits(),
        cell.to_bits(),
        hide.high().to_bits(),
        hide.slope().to_bits(),
        hide.skin().is_some().into(),
        small(hide.skin().unwrap_or_default()),
    ]);
    words.reserve(2 * table.len() + lists.len() + TILE * hide.tiles().len());
    words.extend(table.iter().flatten());
    words.extend(lists);
    words.extend(hide.tiles().iter().flat_map(tile_words));
    words
}

fn tile_words(tile: &Tile) -> [u32; TILE] {
    let look = &tile.look;
    let [wide, long] = look.half;
    let bits = f32::to_bits;
    let half = |a: f32, b: f32| {
        let [a, b] = [a, b].map(|v| u32::from(half::f16::from_f32(v).to_bits()));
        a | b << 16
    };
    let rough = (15.0 * look.rough).round() as u32 | ((15.0 * look.seed).round() as u32) << 4;
    [
        bits(tile.at.x),
        bits(tile.at.y),
        bits(tile.at.z),
        bits(wide),
        bits(tile.along.x),
        bits(tile.along.y),
        bits(tile.along.z),
        bits(long),
        bits(tile.out.x),
        bits(tile.out.y),
        bits(tile.out.z),
        half(look.high, look.solid),
        half(look.square, look.dome),
        half(look.ridge, look.lean),
        half(look.gap, look.dirt),
        small(look.color) | rough << 24,
        small(look.mark) | ((255.0 * look.marked).round() as u32) << 24,
        signed(look.run[0])
            | signed(look.run[1]) << 8
            | signed(look.speckle) << 16
            | signed(look.keel) << 24,
    ]
}

/// A number from -1 to 1 in a byte.
fn signed(v: f32) -> u32 {
    u32::from((127.0 * v.clamp(-1.0, 1.0)).round() as i8 as u8)
}

/// A color in one word. Dark ones need more steps than there are, so they are squeezed.
fn small(color: Vec3) -> u32 {
    let shade = |v: f32| (255.0 * v.clamp(0.0, 1.0).sqrt()).round() as u32;
    shade(color.x) | shade(color.y) << 8 | shade(color.z) << 16
}
