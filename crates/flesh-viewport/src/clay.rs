use std::sync::Arc;

use flesh_kernel::{
    CHILDREN, Clay, Coat, Field, Mask, PAGE, Stiff, TaperedCapsule, Vec3, quantized,
};
use half::f16;

/// Words of the head, of a bone, of a cell and of a page. The same as in `field.wgsl`.
const HEAD: usize = 23;
/// Where the head of the first clay says where the mask that shows is, and its color, and
/// where the solid clay is.
const SHOWN: usize = 17;
const STIFF: usize = 21;
/// Where the head of the first clay says where the bones for looks are, if it has none itself.
const BONES_FOR_LOOKS: usize = 22;
/// No mask of the artist can be called that.
const LOOKS: &str = "looks for all";
/// Words of a patch of solid clay.
const PATCH: usize = 20;
const BONE: usize = 36;
const CELL: usize = 67;
const PAGE_WORDS: usize = PAGE.div_ceil(2);

/// The sculpted clay on the graphics card. All of it is in one buffer, since there are
/// only so many that a shader can have. The clay on the skin comes first, then a list of
/// where the clay of each plate starts, or 0 for none, and then the clay of the plates.
/// The mask that shows comes after that, laid out in the same way, and last what
/// [`Patches`] tells.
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
    patches: Patches,
}

/// Where the solid clay is in the buffer. First come the grids of all patches, then for each
/// bone where its list of patches starts and how long it is, then the patches, and then those
/// lists.
#[derive(Default)]
struct Patches {
    at: usize,
    /// How many words there is room for in the grids and in the rest.
    room: [usize; 2],
    /// Whose grids are in it.
    known: Option<Arc<Stiff>>,
}

/// One clay in the buffer.
struct Layer {
    /// The mask it is for, if it is paint.
    mask: Option<Arc<str>>,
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
    fn new(mask: Option<Arc<str>>, plate: Option<Arc<str>>) -> Self {
        Self {
            mask,
            plate,
            at: 0,
            room: [0; 5],
            made: 0,
            clock: 0,
            pages: 0,
        }
    }

    /// Whether a list of plates comes after it.
    fn has_list(&self) -> bool {
        self.plate.is_none()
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
            patches: Patches::default(),
        }
    }

    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// Copies what has changed. The buffer may be another one afterwards. `mask` shows on top
    /// in a color. `looks` has the bones for looks on a creature without clay.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        flesh: &Field,
        mask: Option<(&Mask, Vec3)>,
        looks: Option<&Coat>,
    ) {
        let skin = flesh.coat().map(|coat| {
            let mut load = coated(coat);
            load.head[15] = quantized(coat.rises(flesh).others).to_bits();
            load
        });
        let shells = flesh.shells().iter().flatten().map(|clay| shell(clay));
        // The skin keeps its place, even without clay.
        let mut loads: Vec<_> = [skin].into_iter().chain(shells.map(Some)).collect();
        let mut names = vec![None; loads.len()];
        let worn = mask.map(|(mask, _)| mask.on(flesh));
        if let (Some((mask, _)), Some(worn)) = (mask, &worn) {
            loads.push(worn.skin().map(coated));
            loads.extend(worn.plates().map(|clay| Some(shell(clay))));
            names.resize(loads.len(), Some(mask.name().clone()));
        }
        if let Some(coat) = looks {
            loads.push(Some(coated(coat)));
            names.push(Some(LOOKS.into()));
        }
        let coat = flesh.coat().or(worn.as_ref().and_then(|worn| worn.skin()));
        let held = coat.filter(|coat| coat.stiff().is_some());
        let need = held.map_or([0; 2], patch_need);
        let fits = need.iter().zip(self.patches.room);
        let has_room = fits.into_iter().all(|(need, room)| *need <= room);
        let plate = |load: &Option<Load>| load.as_ref().and_then(|load| load.clay.plate().cloned());
        let is_same = has_room
            && self.layers.len() == loads.len()
            && self.plates >= flesh.plates().len()
            && self
                .layers
                .iter()
                .zip(&loads)
                .zip(&names)
                .all(|((layer, load), mask)| {
                    let need = load.as_ref().map_or([0; 5], Load::need);
                    let fits = need
                        .iter()
                        .zip(layer.room)
                        .all(|(need, room)| *need <= room);
                    layer.plate == plate(load) && layer.mask == *mask && fits
                });
        if !is_same && !self.make_room(device, &loads, &names, flesh.plates().len(), need) {
            return;
        }

        let write = |word: usize, words: &[u32]| {
            crate::renderer::send(4 * words.len());
            queue.write_buffer(&self.buffer, 4 * word as u64, bytemuck::cast_slice(words));
        };
        // Where the plates start whose clay belongs with that of a layer on the skin.
        let starts = |skin: &Layer| -> Vec<u32> {
            let starts = flesh.plates().iter().map(|plate| {
                let layers = self.layers.iter().zip(&loads);
                let mut layers = layers.filter(|(_, load)| load.is_some());
                let on_it = layers.find(|(layer, _)| {
                    layer.plate.as_ref() == Some(&plate.name) && layer.mask == skin.mask
                });
                on_it.map_or(0, |(layer, _)| layer.at as u32)
            });
            starts.collect()
        };
        let lists = self.layers.iter().map(|layer| {
            if self.plates == 0 || !layer.has_list() {
                return 0;
            }
            let list = layer.at + layer.words();
            write(list, &starts(layer));
            // Its place is in the first word, above what else that says.
            (list as u32) << 2
        });
        let lists: Vec<_> = lists.collect();
        let is_looks = |name: &Option<Arc<str>>| name.as_deref() == Some(LOOKS);
        let place = |found: Option<usize>| found.map_or(0, |i| self.layers[i].at as u32);
        let shown = place(
            names
                .iter()
                .position(|name| name.is_some() && !is_looks(name)),
        );
        let bones = place(names.iter().position(is_looks));
        for ((layer, load), list) in self.layers.iter_mut().zip(&loads).zip(lists) {
            match load {
                Some(load) => layer.fill(load, list, &write),
                None => write(layer.at, &[list]),
            }
        }
        let color = mask.map_or(Vec3::ZERO, |(_, color)| color);
        let [r, g, b] = color.to_array().map(f32::to_bits);
        write(SHOWN, &[shown, r, g, b]);
        write(BONES_FOR_LOOKS, &[bones]);
        write(
            STIFF,
            &[held.map_or(0, |coat| self.patches.fill(coat, &write))],
        );
    }

    /// Lays everything out anew. Returns false if the graphics card cannot hold it.
    fn make_room(
        &mut self,
        device: &wgpu::Device,
        loads: &[Option<Load>],
        names: &[Option<Arc<str>>],
        plates: usize,
        patches: [usize; 2],
    ) -> bool {
        let most = device.limits().max_storage_buffer_binding_size as usize / 4;
        // Some to spare, or every dab would need a new one.
        for spare in [3, 2] {
            let mut at = 0;
            let layers = loads.iter().zip(names).map(|(load, mask)| {
                let clay = load.as_ref().map(|load| load.clay);
                let plate = clay.and_then(|clay| clay.plate().cloned());
                let mut layer = Layer::new(mask.clone(), plate);
                let need = load.as_ref().map_or([0; 5], Load::need);
                let [bones, index, rest @ ..] = need;
                let [cells, tables, pages] = rest.map(|need| need * spare / 2);
                // Each joint that bends adds something to hold the clay on it.
                layer.room = [2 * bones, index, cells, tables, pages];
                layer.at = at;
                at += layer.words();
                if layer.has_list() {
                    at += plates;
                }
                layer
            });
            let layers = layers.collect();
            let room = patches.map(|need| need * spare / 2);
            let start = at;
            at += room[0] + room[1];
            if at <= most {
                self.buffer = buffer(device, at);
                self.plates = plates;
                self.layers = layers;
                self.patches = Patches {
                    at: start,
                    room,
                    known: None,
                };
                return true;
            }
        }
        eprintln!("The sculpting is too much for this graphics card, so it is not shown.");
        *self = Self::new(device);
        false
    }
}

/// The clay on the skin, or paint.
fn coated(coat: &Coat) -> Load<'_> {
    let mut head = [0; HEAD];
    head[0] = if coat.is_still() { 1 } else { 2 };
    head[1] = coat.bones().len() as u32;
    head[11] = f32::to_bits(coat.stretch());
    Load {
        clay: coat.clay(),
        // They start after the head, and there is nothing before that.
        bones: bone_words(coat),
        head,
    }
}

/// The clay on a plate, or paint.
fn shell(clay: &Clay) -> Load<'_> {
    let mut head = [0; HEAD];
    head[0] = 1;
    head[11] = f32::to_bits(1.0);
    Load {
        clay,
        bones: Vec::new(),
        head,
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
        head[6] = clay.reach().to_bits();
        head[7] = clay.voxel().to_bits();
        head[8..11].copy_from_slice(&low.to_array().map(f32::to_bits));
        head[12..15].copy_from_slice(&size.map(|n| n as u32));
        write(self.at, &head);
        if !load.bones.is_empty() {
            write(at_bones, &load.bones);
        }
        // No ray has to slow down for paint.
        if self.mask.is_none() && (is_new || self.clock != clay.clock()) {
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

/// How many words the grids of all patches take, and the rest.
fn patch_need(coat: &Coat) -> [usize; 2] {
    let Some((stiff, _)) = coat.stiff() else {
        return [0; 2];
    };
    let grids = stiff.patches().iter();
    let grids = grids.map(|patch| patch.grid.len().div_ceil(4)).sum();
    let lists = coat.stiff_near().iter().map(Vec::len).sum::<usize>();
    let count = stiff.patches().len();
    [grids, 2 * coat.stiff_near().len() + PATCH * count + lists]
}

impl Patches {
    /// Copies what has changed, and returns where the lists of the bones start.
    fn fill(&mut self, coat: &Coat, write: &impl Fn(usize, &[u32])) -> u32 {
        let Some((stiff, held)) = coat.stiff() else {
            return 0;
        };
        let is_known = self
            .known
            .as_ref()
            .is_some_and(|known| Arc::ptr_eq(known, stiff));
        let mut grids = Vec::new();
        let mut patches = Vec::new();
        let mut at_grid = self.at;
        for (patch, now) in stiff.patches().iter().zip(held) {
            let [x, y, z] = patch.size.map(|n| n as u32);
            let floats = [
                now.center.extend(patch.radius).to_array(),
                patch.center.extend(patch.step).to_array(),
                now.turn.to_array(),
                patch.low.extend(0.0).to_array(),
            ];
            patches.extend(floats.as_flattened().iter().map(|x| x.to_bits()));
            patches.extend([x, y, z, at_grid as u32]);
            at_grid += patch.grid.len().div_ceil(4);
            if !is_known {
                grids.extend(patch.grid.chunks(4).map(|four| {
                    let bytes = four.iter().enumerate();
                    bytes.fold(0, |word, (i, byte)| word | u32::from(*byte) << (8 * i))
                }));
            }
        }
        if !is_known {
            write(self.at, &grids);
            self.known = Some(stiff.clone());
        }
        let start = self.at + self.room[0];
        let near = coat.stiff_near();
        let mut at_list = start + 2 * near.len() + patches.len();
        let mut words = Vec::new();
        for list in near {
            words.extend([at_list as u32, list.len() as u32]);
            at_list += list.len();
        }
        words.extend(patches);
        words.extend(near.iter().flatten());
        write(start, &words);
        start as u32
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
        words.extend(bone.now.wring().map(f32::to_bits));
        words.extend([bone.hold, bone.firm].map(f32::to_bits));
        lists.extend(bone.around.iter().map(|i| *i as u32));
    }
    words.extend(lists);
    words
}
