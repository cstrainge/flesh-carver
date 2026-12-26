use flesh_kernel::{Coat, Field, PAGE, TaperedCapsule};
use half::f16;

/// Words of the head, of a bone, of a cell and of a page. The same as in `field.wgsl`.
const HEAD: usize = 16;
const BONE: usize = 32;
const CELL: usize = 66;
const PAGE_WORDS: usize = PAGE.div_ceil(2);

/// The sculpted clay on the graphics card. All of it is in one buffer, since there are
/// only so many that a shader can have. In order, that is
///
/// - a head that says where the rest is, see `CLAY_STATE` and on in `field.wgsl`,
/// - the bones, as they are now and as they were on the mold, and lists of which of them
///   pull on the skin of which,
/// - the cell of each coarse brick, and then how steep the clay is around each
///   or how far off,
/// - the pages of each cell: the mold's distance, the clay, and the fine clay in it,
/// - the pages, as numbers of half the size.
pub struct ClayBuffer {
    buffer: wgpu::Buffer,
    /// How many words there is room for in the bones, the index, the cells and the pages.
    room: [usize; 4],
    /// The clay that is in it, and what is known to be up to date.
    made: u64,
    clock: u64,
    pages: usize,
}

impl ClayBuffer {
    /// Without any clay.
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            buffer: buffer(device, HEAD),
            room: [0; 4],
            made: 0,
            clock: 0,
            pages: 0,
        }
    }

    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// Copies what has changed. The buffer may be another one afterwards.
    pub fn update(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, flesh: &Field) {
        let Some(coat) = flesh.coat() else {
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&[0u32; HEAD]));
            return;
        };
        let clay = coat.clay();
        let (low, size, index) = clay.index();
        let bones = bone_words(coat);
        let need = [
            bones.len(),
            2 * index.len(),
            clay.cells().len() * CELL,
            clay.pages().len() * PAGE_WORDS,
        ];
        let most = device.limits().max_storage_buffer_binding_size as usize / 4;
        if need.iter().zip(self.room).any(|(need, room)| *need > room) {
            // Some to spare, or every dab would need a new one.
            self.room = [need[0], need[1], need[2] * 3 / 2, need[3] * 3 / 2];
            if HEAD + self.room.iter().sum::<usize>() > most {
                self.room = need;
            }
            let words = HEAD + self.room.iter().sum::<usize>();
            if words > most {
                eprintln!("The sculpting is too much for this graphics card, so it is not shown.");
                *self = Self::new(device);
                return;
            }
            self.buffer = buffer(device, words);
            self.made = 0;
        }
        let is_new = self.made != clay.made();
        let write = |word: usize, words: &[u32]| {
            queue.write_buffer(&self.buffer, 4 * word as u64, bytemuck::cast_slice(words));
        };
        let at_index = HEAD + self.room[0];
        let at_cells = at_index + self.room[1];
        let at_pages = at_cells + self.room[2];
        let stretch = if coat.is_still() { 1.0 } else { 1.3 };
        let mut head = [0; HEAD];
        head[0] = if coat.is_still() { 1 } else { 2 };
        head[1] = coat.bones().len() as u32;
        head[2] = at_index as u32;
        head[3] = at_cells as u32;
        head[4] = at_pages as u32;
        head[5] = (at_index + index.len()) as u32;
        head[11] = f32::to_bits(stretch);
        head[6] = coat.reach().to_bits();
        head[7] = clay.voxel().to_bits();
        head[8..11].copy_from_slice(&low.to_array().map(f32::to_bits));
        head[12..15].copy_from_slice(&size.map(|n| n as u32));
        head[15] = coat.rises(flesh).others.to_bits();
        write(0, &head);
        write(HEAD, &bones);
        if is_new || self.clock != clay.clock() {
            // Steeper places are too small to slow what is around them down for.
            let slopes = clay.outlook().into_iter();
            let slopes: Vec<_> = slopes.map(|slope| slope.min(2.0).to_bits()).collect();
            write(at_index + index.len(), &slopes);
        }
        if is_new || self.pages != clay.pages().len() {
            write(at_index, index);
            let cells = clay.cells().iter();
            let cells =
                cells.flat_map(|cell| [cell.base, cell.height].into_iter().chain(cell.fine));
            write(at_cells, &cells.collect::<Vec<_>>());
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
