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
// Where the pages about bent skin start, and how many fit.
const MAP_WARPS = 19u;
const MAP_PAGES = 20u;
const MAP_HEAD = 24u;

// The words of one cell or block: how far from its middle there is nothing, how far from the
// skin clay can matter, the distance at its middle, and how steep that gets inside of it as far as `solid` shows.
// Then whether `solid` is filled in here, how steep the flesh is at most around a block, a bit for each segment, and a bit for each plate.
const CELL_ROOM = 0u;
const CELL_CLAY = 1u;
const CELL_DISTANCE = 2u;
const CELL_STEEP = 3u;
const CELL_NEAR = 4u;
// Set in that word where there are thin parts, which the samples in `solid` can miss.
const CELL_THIN = 2u;
// Set there where the skin has wrinkles that are too fine for those samples.
const CELL_FINE = 4u;
// The rest of that word is where its page about bent skin starts, or 0 if it has none.
const CELL_PAGE = 8u;
const CELL_SLOPE = 5u;
const CELL_MASKS = 6u;
// A block has these in place of the third and the fourth: whether anything in it has changed, and whether
// anything has in it or next to it.
const BLOCK_CHANGED = 3u;
const BLOCK_TOUCHED = 4u;

// How many samples of the distance there are along each side of a cell. The same as in map.rs.
const CELL_SAMPLES = 4u;

// A page says where the places in a cell that has skin in it were on the resting body, if that
// bends as one piece. `CELL_NEAR` of the cell says where it starts then. There are this many
// places along each side, from one face to the other. Each takes 4 words: the place, and the
// number of the bone that holds it with how much room the skin has there.
const CELL_WARPS = 2u;
const WARP_WORDS = 32u;
const WARP_ROOM = 20000.0;
// What `CELL_DISTANCE` is far from the skin, where nobody measured it.
const CELL_FAR = 1e5;

// What a cell says holds for this many cells further out.
const MAP_BEYOND = 2.0;

fn map_number(i: u32) -> f32 {
    return bitcast<f32>(map[i]);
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
