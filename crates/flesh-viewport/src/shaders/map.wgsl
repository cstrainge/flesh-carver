// A map of the space around the creature: a grid of cells, in blocks of 4 by 4 by 4. Each
// says which parts can matter in it, so that nothing has to look at all of them, and how
// far the creature is at least. mapping.wgsl draws it, and `SpaceMap` in map.rs says how
// big it is. It leaves out nothing that could change a distance.
@group(0) @binding(10) var<storage, read> map: array<u32>;

// Where things are in the head of the map.
const MAP_LOW = 0u;
const MAP_EDGE = 3u;
const MAP_SIZE = 4u;
const MAP_SEGMENT_WORDS = 7u;
const MAP_CELL_WORDS = 8u;
const MAP_CELLS = 9u;
const MAP_SLOPE = 10u;
const MAP_SCARS = 11u;
const MAP_BOX = 12u;
// Where the blocks are drawn before it is known whether they changed, and how high all folds
// are together.
const MAP_FRESH = 15u;
const MAP_FOLDS = 16u;
// How far from its skin a part can still pull on others, and the least that anything counts as
// steep.
const MAP_PULL = 17u;
const MAP_LEAST_SLOPE = 18u;
const MAP_HEAD = 20u;

// The words of one cell or block: how far from its middle there is nothing, how far from the
// skin clay can matter, the distance at its middle, and how steep that gets inside of it as far as
// `solid` shows. Then whether `solid` is filled in here, how steep the flesh is at most around a
// block, and a bit for each segment, for each plate, for each web and for each bone that
// may be the nearest one with clay. A big creature has far more segments than are ever near one
// place, so one more word tells which bunches of their words have any bits at all.
const CELL_ROOM = 0u;
const CELL_CLAY = 1u;
const CELL_DISTANCE = 2u;
const CELL_STEEP = 3u;
const CELL_NEAR = 4u;
// Set in that word where there are thin parts, which the samples in `solid` can miss.
const CELL_THIN = 2u;
// Set there where the skin has wrinkles that are too fine for those samples.
const CELL_FINE = 4u;
const CELL_SLOPE = 5u;
const CELL_BUNCHES = 6u;
const CELL_MASKS = 7u;
// A block has these in place of the third and the fourth: whether anything in it has changed, and whether
// anything has in it or next to it.
const BLOCK_CHANGED = 3u;
const BLOCK_TOUCHED = 4u;

// How many samples of the distance there are along each side of a cell. The same as in map.rs.
const CELL_SAMPLES = 4u;

// What a cell says holds for this many cells further out.
const MAP_BEYOND = 2.0;

fn map_number(i: u32) -> f32 {
    return bitcast<f32>(map[i]);
}

// How many words there are for this many things with a bit each, and how many of those for segments
// share a bit in `CELL_BUNCHES`.
fn mark_words(count: u32) -> u32 {
    return (count + 31u) / 32u;
}

fn bunch_size(words: u32) -> u32 {
    return max(mark_words(words), 1u);
}

fn map_low() -> vec3f {
    return vec3f(map_number(MAP_LOW), map_number(MAP_LOW + 1u), map_number(MAP_LOW + 2u));
}

fn map_box() -> vec3f {
    return vec3f(map_number(MAP_BOX), map_number(MAP_BOX + 1u), map_number(MAP_BOX + 2u));
}

struct Cell {
    // Where its words start, or 0 outside of the map, where every part counts.
    at: u32,
    // A ball around the point at hand has nothing in it if it is this big.
    room: f32,
}

// Whether the map is being drawn, so that not all cells are there yet.
var<private> is_mapping: bool = false;

// Where the words of another cell start than the one at hand.
fn cell_elsewhere(p: vec3f) -> u32 {
    if is_mapping {
        return 0u;
    }
    return cell_at(p).at;
}

fn cell_at(p: vec3f) -> Cell {
    let size = vec3f(vec3u(map[MAP_SIZE], map[MAP_SIZE + 1u], map[MAP_SIZE + 2u]));
    let edge = map_number(MAP_EDGE);
    let spot = (p - map_low()) / edge;
    // Rays start right on the border.
    if any(spot < vec3f(-1e-3)) || any(spot > size + 1e-3) || size.x == 0.0 {
        return Cell(0u, -1.0);
    }
    let cell = clamp(floor(spot), vec3f(0.0), size - 1.0);
    let i = u32(cell.x + size.x * (cell.y + size.y * cell.z));
    let at = map[MAP_CELLS] + i * map[MAP_CELL_WORDS];
    return Cell(at, map_number(at + CELL_ROOM) - distance(spot, cell + 0.5) * edge);
}
