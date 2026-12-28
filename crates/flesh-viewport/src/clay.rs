use std::sync::Arc;

use flesh_kernel::{CHILDREN, Clay, Coat, Field, PAGE, TaperedCapsule};
use half::f16;

use crate::renderer::quantized;

/// Words of the head, of a bone, of a cell and of a page. The same as in `field.wgsl`.
const HEAD: usize = 17;
const BONE: usize = 32;
const CELL: usize = 67;
const PAGE_WORDS: usize = PAGE.div_ceil(2);

/// The sculpted clay on the graphics card. All of it is in one buffer, since there are
/// only so many that a shader can have. The clay on the skin comes first, then a list of
/// where the clay of each plate starts, or 0 for none, and then the clay of the plates.
/// Each clay has
///
/// - a head that says where the rest is, see `CLAY_STATE` and on in `field.wgsl`,
/// - the bones, as they are now and as they were on the mold, and lists of which of them
///   pull on the skin of which. A plate has none,
/// - the cell of each coarse brick, and then how steep the clay is around each
///   or how far off,
/// - the pages of each cell: the mold's distance, the clay, and the fine clay in it, and
///   then which table says where the finest clay in it is,
/// - those tables,
/// - the pages, as numbers of half the size.
pub struct ClayBuffer {
    buffer: wgpu::Buffer,
    /// How many plates there is room for in the list.
    plates: usize,
    /// The one on the skin first.
    layers: Vec<Layer>,
}

/// One clay in the buffer.
struct Layer {
    /// The plate it is on, or `None` for the skin.
    plate: Option<Arc<str>>,
    /// Where it starts.
    at: usize,
    /// How many words there is room for in the bones, the index, the cells, the tables and the
    /// pages.
    room: [usize; 5],
    /// The clay that is in it, and what is known to be up to date.
    made: u64,
    clock: u64,
    pages: usize,
}

impl Layer {
    fn new(plate: Option<Arc<str>>) -> Self {
        Self {
            plate,
            at: 0,
            room: [0; 5],
            made: 0,
            clock: 0,
            pages: 0,
        }
    }

    fn words(&self) -> usize {
        HEAD + self.room.iter().sum::<usize>()
    }
}

/// What goes into a layer.
struct Load<'a> {
    clay: &'a Clay,
    bones: Vec<u32>,
    head: [u32; HEAD],
}

impl Load<'_> {
    fn need(&self) -> [usize; 5] {
        [
            self.bones.len(),
            2 * self.clay.index().2.len(),
            self.clay.cells().len() * CELL,
            self.clay.tables().len() * CHILDREN,
            self.clay.pages().len() * PAGE_WORDS,
        ]
    }
}

impl ClayBuffer {
    /// Without any clay.
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            buffer: buffer(device, HEAD),
            plates: 0,
            layers: Vec::new(),
        }
    }

    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// Copies what has changed. The buffer may be another one afterwards.
    pub fn update(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, flesh: &Field) {
        let skin = flesh.coat().map(|coat| {
            let mut head = [0; HEAD];
            head[0] = if coat.is_still() { 1 } else { 2 };
            head[1] = coat.bones().len() as u32;
            let stretch = if coat.is_still() { 1.0 } else { 1.3 };
            head[11] = f32::to_bits(stretch);
            head[15] = quantized(coat.rises(flesh).others).to_bits();
            Load {
                clay: coat.clay(),
                // They start after the head, and there is nothing before that.
                bones: bone_words(coat),
                head,
            }
        });
        let shells = flesh.shells().iter().flatten().map(|clay| {
            let mut head = [0; HEAD];
            head[0] = 1;
            head[11] = f32::to_bits(1.0);
            Load {
                clay,
                bones: Vec::new(),
                head,
            }
        });
        // The skin keeps its place, even without clay.
        let loads: Vec<_> = [skin].into_iter().chain(shells.map(Some)).collect();
        let plate = |load: &Option<Load>| load.as_ref().and_then(|load| load.clay.plate().cloned());
        let is_same = self.layers.len() == loads.len()
            && self.plates >= flesh.plates().len()
            && self.layers.iter().zip(&loads).all(|(layer, load)| {
                let need = load.as_ref().map_or([0; 5], Load::need);
                let fits = need
                    .iter()
                    .zip(layer.room)
                    .all(|(need, room)| *need <= room);
                layer.plate == plate(load) && fits
            });
        if !is_same && !self.make_room(device, &loads, flesh.plates().len()) {
            return;
        }

        let write = |word: usize, words: &[u32]| {
            queue.write_buffer(&self.buffer, 4 * word as u64, bytemuck::cast_slice(words));
        };
        let list = self.layers[0].words() as u32;
        // Its place is in the first word, above what else that says.
        let list = if self.plates == 0 { 0 } else { list << 2 };
        let starts = flesh.plates().iter().map(|plate| {
            let layers = self.layers.iter().zip(&loads);
            let mut layers = layers.filter(|(_, load)| load.is_some());
            let on_it = layers.find(|(layer, _)| layer.plate.as_ref() == Some(&plate.name));
            on_it.map_or(0, |(layer, _)| layer.at as u32)
        });
        let starts: Vec<_> = starts.collect();
        write(self.layers[0].words(), &starts);
        for (i, (layer, load)) in self.layers.iter_mut().zip(&loads).enumerate() {
            let more = if i == 0 { list } else { 0 };
            match load {
                Some(load) => layer.fill(load, more, &write),
                None => write(layer.at, &[more]),
            }
        }
    }

    /// Lays everything out anew. Returns false if the graphics card cannot hold it.
    fn make_room(&mut self, device: &wgpu::Device, loads: &[Option<Load>], plates: usize) -> bool {
        let most = device.limits().max_storage_buffer_binding_size as usize / 4;
        // Some to spare, or every dab would need a new one.
        for spare in [3, 2] {
            let mut at = 0;
            let layers = loads.iter().enumerate().map(|(i, load)| {
                let clay = load.as_ref().map(|load| load.clay);
                let mut layer = Layer::new(clay.and_then(|clay| clay.plate().cloned()));
                let need = load.as_ref().map_or([0; 5], Load::need);
                let [bones, index, rest @ ..] = need;
                let [cells, tables, pages] = rest.map(|need| need * spare / 2);
                layer.room = [bones, index, cells, tables, pages];
                layer.at = at;
                at += layer.words();
                if i == 0 {
                    at += plates;
                }
                layer
            });
            let layers = layers.collect();
            if at <= most {
                self.buffer = buffer(device, at);
                self.plates = plates;
                self.layers = layers;
                return true;
            }
        }
        eprintln!("The sculpting is too much for this graphics card, so it is not shown.");
        *self = Self::new(device);
        false
    }
}

impl Layer {
    /// Copies what has changed. `more` is added to the first word.
    fn fill(&mut self, load: &Load, more: u32, write: &impl Fn(usize, &[u32])) {
        let clay = load.clay;
        let (low, size, index) = clay.index();
        let is_new = self.made != clay.made();
        let at_bones = self.at + HEAD;
        let at_index = at_bones + self.room[0];
        let at_cells = at_index + self.room[1];
        let at_tables = at_cells + self.room[2];
        let at_pages = at_tables + self.room[3];
        let mut head = load.head;
        head[0] |= more;
        head[2] = at_index as u32;
        head[3] = at_cells as u32;
        head[4] = at_pages as u32;
        head[16] = at_tables as u32;
        head[5] = (at_index + index.len()) as u32;
        head[6] = quantized(clay.reach()).to_bits();
        head[7] = clay.voxel().to_bits();
        head[8..11].copy_from_slice(&low.to_array().map(f32::to_bits));
        head[12..15].copy_from_slice(&size.map(|n| n as u32));
        write(self.at, &head);
        if !load.bones.is_empty() {
            write(at_bones, &load.bones);
        }
        if is_new || self.clock != clay.clock() {
            // Steeper places are too small to slow what is around them down for.
            let slopes = clay.outlook().into_iter();
            let slopes: Vec<_> = slopes.map(|slope| slope.min(2.0).to_bits()).collect();
            write(at_index + index.len(), &slopes);
        }
        if is_new || self.clock < clay.laid() {
            write(at_index, index);
            let cells = clay.cells().iter();
            let cells = cells.flat_map(|cell| {
                [cell.base, cell.height]
                    .into_iter()
                    .chain(cell.fine)
                    .chain([cell.finest])
            });
            write(at_cells, &cells.collect::<Vec<_>>());
            write(at_tables, clay.tables().as_flattened());
        }
        let is_fresh = |i: usize| !is_new && i < self.pages && clay.stamps()[i] <= self.clock;
        let mut i = 0;
        while i < clay.pages().len() {
            if is_fresh(i) {
                i += 1;
                continue;
            }
            // Those in a row go together.
            let first = i;
            let mut words = Vec::new();
            while i < clay.pages().len() && !is_fresh(i) && i - first < 4096 {
                words.extend(clay.pages()[i].chunks(2).map(|pair| {
                    let [a, b] = [pair[0], *pair.get(1).unwrap_or(&0.0)].map(f16::from_f32);
                    u32::from(a.to_bits()) | u32::from(b.to_bits()) << 16
                }));
                i += 1;
            }
            write(at_pages + first * PAGE_WORDS, &words);
        }
        self.made = clay.made();
        self.clock = clay.clock();
        self.pages = clay.pages().len();
    }
}

fn buffer(device: &wgpu::Device, words: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("clay"),
        size: 4 * words as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn bone_words(coat: &Coat) -> Vec<u32> {
    let mut words = Vec::new();
    let mut lists = Vec::new();
    let first = HEAD + coat.bones().len() * BONE;
    for (bone, is_touched) in coat.bones().iter().zip(coat.touched()) {
        let shape = |bone: &TaperedCapsule, last: u32| {
            let [side, axis, front] = bone.frame();
            let [r0, r1] = bone.radii();
            let rows = [
                bone.start().extend(r0),
                side.extend(r1),
                axis.extend(bone.length()),
                front.extend(f32::from_bits(last)),
            ];
            rows.map(|row| row.to_array().map(f32::to_bits))
        };
        let list = (first + lists.len()) as u32;
        // The highest bit says that there is no clay near it.
        let list = if is_touched { list } else { list | 1 << 31 };
        words.extend(shape(&bone.now, bone.around.len() as u32).as_flattened());
        words.extend(shape(&bone.mold, list).as_flattened());
        lists.extend(bone.around.iter().map(|i| *i as u32));
    }
    words.extend(lists);
    words
}
