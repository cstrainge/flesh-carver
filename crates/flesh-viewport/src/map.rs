use std::{
    cell::Cell,
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use flesh_kernel::{Field, Vec3};
use wgpu::util::DeviceExt;

use crate::renderer::Gpu;
use crate::{
    Change,
    drift::{self, MovedSkin},
    later::Later,
    renderer::{Abilities, Segment},
    slim::Lacks,
};

/// About how many cells there are, and the most words that they take.
const CELLS: f32 = 200_000.0;
const MOST_WORDS: usize = 16 << 20;
/// Cells along each side of a block.
const BLOCK: usize = 4;
/// The words of the head, and those of a cell before its marks. The same as in `map.wgsl`.
const HEAD: usize = 24;
const CELL: usize = 6;
/// The same as `WARP_WORDS` there, and the most of those pages.
const WARP: usize = 32;
const MOST_WARPS: usize = 60_000;
/// The same as `CELL_SAMPLES` there.
const SAMPLES: usize = 4;
/// The words of the list of cells before the cells. The first of them say how many workgroups
/// there are, `LIST_ROW` to a row.
const LIST_HEAD: usize = 4;
const LIST_ROW: u32 = 256;
/// Where the shader finds which row of the list and which layer of blocks come first.
const FIRST_ROW: u64 = 8;
const FIRST_LAYER: u64 = 12;
/// How long the card may be busy with a part of the map.
const BUDGET: Duration = Duration::from_millis(25);
/// If all of the map takes longer than this, the card gets it in parts from then on.
const SLOW: Duration = Duration::from_millis(200);
/// The same for a card that the rest of the screen is drawn with too.
const SLOW_SHARED: Duration = Duration::from_millis(40);

/// A map of the space around the creature on the graphics card. It says which parts can
/// matter where, and where there are none at all, so that rays leap over empty space and
/// only look at what is near. Without it everything looks the same, only slower. See
/// `map.wgsl`.
pub struct SpaceMap {
    /// One for each set of abilities that something needed so far. The plain one is always there.
    programs: HashMap<Abilities, Later<MapPrograms>>,
    /// Those without what some creature does not have.
    slims: Vec<(Abilities, MapPrograms)>,
    /// The most that may be drawn, if not everything that a creature needs.
    limit: Option<Abilities>,
    /// How many pages about bent skin there are, and which are free again.
    pages: wgpu::Buffer,
    buffer: wgpu::Buffer,
    /// The cells near the skin.
    list: wgpu::Buffer,
    groups: wgpu::Buffer,
    /// For reading how many rows the list has.
    rows: wgpu::Buffer,
    /// How long it took the last time to draw all of it.
    whole: Cell<Duration>,
    /// How long the last update waited for the card, when it went in slices.
    waited: Cell<Duration>,
    /// Samples of the distance near the skin, and one for each cell.
    solid: wgpu::TextureView,
    rough: wgpu::TextureView,
    format: wgpu::TextureFormat,
    /// For a creature whose skin is where it belongs.
    still: MovedSkin,
    grid: Option<Grid>,
}

/// Where the cells are. It stays the same while a creature moves inside of it, so that what
/// does not move stays in the same cells.
#[derive(Clone, PartialEq)]
struct Grid {
    low: Vec3,
    edge: f32,
    blocks: [usize; 3],
    /// Words of marks for segments and for plates.
    marks: [usize; 2],
    /// At least as steep and as high as everything is.
    slope: f32,
    scars: f32,
}

/// What draws a [`SpaceMap`], step by step.
#[derive(Clone)]
pub(crate) struct MapPrograms {
    layout: wgpu::BindGroupLayout,
    blocks: wgpu::ComputePipeline,
    touched: wgpu::ComputePipeline,
    cells: wgpu::ComputePipeline,
    near: wgpu::ComputePipeline,
    listing: wgpu::ComputePipeline,
    warps: wgpu::ComputePipeline,
    samples: wgpu::ComputePipeline,
}

impl MapPrograms {
    pub fn new(device: &wgpu::Device, abilities: Abilities) -> Self {
        let source = abilities.shader();
        let source = source.replace("var<storage, read> map", "var<storage, read_write> map");
        let mut drawing = include_str!("shaders/mapping.wgsl").to_owned();
        let format = solid_format(device);
        if format != wgpu::TextureFormat::R16Float {
            drawing = drawing.replace("r16float", "rgba16float");
        }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map"),
            source: wgpu::ShaderSource::Wgsl((source + &drawing).into()),
        });
        let layout = map_layout(device, format);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let pipeline = &|name: &'static str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        // All at once, because a card can take seconds over each the first time.
        let names = [
            "map_blocks",
            "map_touched",
            "map_cells",
            "map_near",
            "map_list",
            "map_warps",
            "map_samples",
        ];
        let made = std::thread::scope(|scope| {
            names
                .map(|name| scope.spawn(move || pipeline(name)))
                .map(|made| made.join().expect("a program for the map"))
        });
        let [blocks, touched, cells, near, listing, warps, samples] = made;
        Self {
            layout,
            blocks,
            touched,
            cells,
            near,
            listing,
            warps,
            samples,
        }
    }
}

fn map_layout(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::BindGroupLayout {
    let buffers =
        [0, 2, 3, 5, 6, 7, 8, 9, 10, 13, 14, 16, 18].map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage {
                    read_only: ![10, 13, 18].contains(&binding),
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    let mut entries = buffers.to_vec();
    entries.extend([11, 12].map(|binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format,
            view_dimension: wgpu::TextureViewDimension::D3,
        },
        count: None,
    }));
    entries.extend([15, 17].map(|binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: MovedSkin::dimension(binding),
            multisampled: false,
        },
        count: None,
    }));
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("map"),
        entries: &entries,
    })
}

/// How a card can store the samples.
fn solid_format(device: &wgpu::Device) -> wgpu::TextureFormat {
    // Where a card cannot write to an image of single small numbers, this one takes up
    // four times the room.
    let own = wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
    if device.features().contains(own) {
        wgpu::TextureFormat::R16Float
    } else {
        wgpu::TextureFormat::Rgba16Float
    }
}

impl SpaceMap {
    /// Without anything on it.
    pub fn new(device: &wgpu::Device) -> Self {
        Self::with(device, MapPrograms::new(device, Abilities::default()))
    }

    /// The same, drawn with these programs where nothing special is needed.
    pub(crate) fn with(device: &wgpu::Device, programs: MapPrograms) -> Self {
        let format = solid_format(device);
        Self {
            programs: HashMap::from([(Abilities::default(), Later::ready(programs))]),
            slims: Vec::new(),
            limit: None,
            pages: buffer(device, 3),
            buffer: buffer(device, HEAD),
            list: buffer(device, LIST_HEAD),
            groups: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("map groups"),
                size: 12,
                usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            rows: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("map rows"),
                size: 4,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            whole: Cell::new(Duration::ZERO),
            waited: Cell::new(Duration::ZERO),
            solid: solid(device, format, [1; 3]),
            rough: solid(device, format, [1; 3]),
            format,
            still: MovedSkin::none(device),
            grid: None,
        }
    }

    /// Gets ready in the background for something that needs these abilities.
    pub(crate) fn expect(&mut self, device: &wgpu::Device, abilities: Abilities) {
        self.programs.entry(abilities).or_insert_with(|| {
            let device = device.clone();
            Later::new(move || MapPrograms::new(&device, abilities))
        });
    }

    /// Whether it got ready for that.
    pub(crate) fn is_ready(&self, abilities: Abilities) -> bool {
        self.programs.get(&abilities).is_some_and(Later::is_ready)
    }

    /// Waits until it is ready for all that it was told to expect.
    pub fn get_ready(&mut self) {
        for programs in self.programs.values_mut() {
            programs.get();
        }
    }

    /// Leaves out what needs other abilities than these: limbs only bend stiffly, or there is no
    /// floor. Without this it waits until it can draw everything.
    pub(crate) fn set_limit(&mut self, limit: Abilities) {
        self.limit = Some(limit);
    }

    /// How long the last update waited for the card itself. For timing.
    pub fn waited(&self) -> Duration {
        self.waited.get()
    }

    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// What draws the map with these abilities, if it leaves something out.
    pub(crate) fn slim(&self, abilities: Abilities) -> Option<&MapPrograms> {
        let slim = self.slims.iter().find(|(there, _)| *there == abilities);
        slim.map(|(_, programs)| programs)
    }

    /// Draws with these from now on where they do, and forgets the oldest of too many.
    pub(crate) fn add_slim(&mut self, abilities: Abilities, programs: MapPrograms, most: usize) {
        if self.slim(abilities).is_none() {
            if self.slims.len() == most {
                self.slims.remove(0);
            }
            self.slims.push((abilities, programs));
        }
    }

    /// The distance to the flesh in the box of the map: blurred a little near the skin, and
    /// roughly everywhere. For `solid` and `rough` in `viewport.wgsl`.
    pub fn solid(&self) -> [&wgpu::TextureView; 2] {
        [&self.solid, &self.rough]
    }

    pub(crate) fn still(&self) -> &MovedSkin {
        &self.still
    }

    /// Catches up with a creature that has changed, as `change` says since the last time. `shape` has the buffers of that, each
    /// with its binding in `field.wgsl`, and its [`MovedSkin`], and `scar_height` is the most that scars raise it.
    /// The buffer and the image may be others afterwards.
    pub fn update(
        &mut self,
        gpu: &Gpu,
        field: &Field,
        scar_height: f32,
        (shape, moved): (&[(u32, &wgpu::Buffer)], &MovedSkin),
        change: &Change,
    ) {
        let Gpu { device, queue, .. } = gpu;
        let segments = shape.iter().find(|(binding, _)| *binding == 0);
        let segments = segments.map_or(0, |(_, buffer)| buffer.size() as usize);
        // Bones at rest have no marks.
        let resting = field
            .one_skin()
            .map_or(0, |skin| Segment::count(skin.rest()));
        let marks = [
            segments / size_of::<Segment>() - resting,
            field.plates().len(),
        ];
        let marks = marks.map(|count| count.div_ceil(32));
        let held = self.grid.take();
        let kept = held.as_ref().filter(|grid| {
            grid.marks == marks && grid.holds(field) && grid.is_right_for(field, scar_height)
        });
        let grid = kept.cloned().unwrap_or_else(|| {
            let most = device.limits().max_texture_dimension_3d as usize / SAMPLES - BLOCK;
            Grid::new(field, scar_height, marks, held.is_some(), most)
        });
        let mut is_all = change.is_all || held.as_ref() != Some(&grid);
        let Grid {
            low, edge, blocks, ..
        } = grid;
        let words = grid.words();
        let first_page = grid.all_words();
        let pages = pages(field, edge);
        let all = first_page + WARP * pages;
        if self.buffer.size() < 4 * all as u64 {
            // Some to spare, or every pull at a limb would need a new one.
            self.buffer = buffer(device, all + all / 4);
            is_all = true;
        }

        let cells = blocks.map(|n| n * BLOCK);
        let sides = cells.map(|n| (n * SAMPLES) as u32);
        let there = self.solid.texture().size();
        if [there.width, there.height, there.depth_or_array_layers] != sides {
            self.solid = solid(device, self.format, sides);
            self.rough = solid(device, self.format, cells.map(|n| n as u32));
            is_all = true;
        }
        let count: usize = blocks.iter().product();
        let listed = LIST_HEAD + count * BLOCK.pow(3);
        if self.list.size() < 4 * listed as u64 {
            self.list = buffer(device, listed + listed / 4);
        }
        queue.write_buffer(&self.list, 0, bytemuck::cast_slice(&[LIST_ROW, 0, 1, 0]));
        let first_cell = HEAD + 2 * count * words;
        let mut head = [0; HEAD];
        head[..3].copy_from_slice(&low.to_array().map(f32::to_bits));
        head[3] = edge.to_bits();
        head[4..7].copy_from_slice(&cells.map(|n| n as u32));
        head[7..10].copy_from_slice(&[marks[0], words, first_cell].map(|n| n as u32));
        head[10] = grid.slope.to_bits();
        head[11] = grid.scars.to_bits();
        head[12..15].copy_from_slice(&cells.map(|n| (n as f32 * edge).to_bits()));
        head[15] = (HEAD + count * words) as u32;
        let folds: f32 = field.folds().iter().flatten().map(|fold| fold.height).sum();
        let creases = field.contacts().iter().map(|fold| fold.height.powi(4));
        head[19..21].copy_from_slice(&[first_page, pages].map(|n| n as u32));
        head[16] = (folds + creases.sum::<f32>().sqrt().sqrt()).to_bits();
        let (pull, least) = match field.slopes_apart() {
            Some((_, pull)) => (pull, 1.0),
            None => (0.0, grid.slope),
        };
        head[17] = pull.to_bits();
        head[18] = f32::to_bits(least);
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&head));

        if self.pages.size() < 4 * (2 + pages) as u64 {
            self.pages = buffer(device, 2 + pages);
            is_all = true;
        }
        if !is_all && change.is_none() {
            // A color, for example. All of the map still holds.
            self.grid = Some(grid);
            self.waited.set(Duration::ZERO);
            return;
        }
        self.grid = Some(grid);
        if is_all {
            queue.write_buffer(&self.pages, 0, &[0; 8]);
        }

        let mut changes = vec![u32::from(is_all), change.spheres.len() as u32, 0, 0];
        for (bits, count) in [&change.segments, &change.plates].into_iter().zip(marks) {
            changes.extend((0..count).map(|i| bits.get(i).copied().unwrap_or(0)));
        }
        changes.extend(change.spheres.as_flattened().iter().map(|n| n.to_bits()));
        crate::renderer::send(4 * changes.len());
        let changes = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("changes"),
            contents: bytemuck::cast_slice(&changes),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let entries = shape.iter().copied().chain([
            (10, &self.buffer),
            (13, &self.list),
            (14, &changes),
            (18, &self.pages),
        ]);
        let entries = entries.map(|(binding, buffer)| wgpu::BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        });
        let mut entries: Vec<_> = entries.collect();
        let solids = [(11, &self.solid), (12, &self.rough)];
        for (binding, view) in solids.into_iter().chain(moved.views()) {
            entries.push(wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            });
        }
        let needs = Abilities::for_flesh(field);
        let abilities = self.limit.map_or(needs, |limit| needs.within(limit));
        let is_bent = abilities.bends;
        let lacks = Lacks::of(field);
        let slims = self.slims.iter();
        let slims = slims.filter(|(there, _)| {
            [there.presses, there.bends] == [abilities.presses, abilities.bends]
                && there.lacks.suits(lacks)
        });
        let slimmest = slims.max_by_key(|(there, _)| there.lacks.count());
        let programs = match slimmest {
            Some((_, programs)) => programs,
            None => {
                let make = || Later::ready(MapPrograms::new(device, abilities));
                self.programs.entry(abilities).or_insert_with(make).get()
            }
        };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map"),
            layout: &programs.layout,
            entries: &entries,
        });
        let of_blocks = blocks.map(|n| n.div_ceil(BLOCK) as u32);
        let of_cells = blocks.map(|n| n as u32);
        let add = |encoder: &mut wgpu::CommandEncoder, pipeline, [x, y, z]: [u32; 3]| {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_bind_group(0, &group, &[]);
            pass.set_pipeline(pipeline);
            pass.dispatch_workgroups(x, y, z);
        };
        let encoder = || device.create_command_encoder(&Default::default());
        let slow = if gpu.is_shared() { SLOW_SHARED } else { SLOW };
        if is_all || self.whole.get() > slow {
            // All at once could keep the card busy for longer than it stands.
            let wait = || {
                // This only fails if the card is lost, which `Gpu::is_lost` tells.
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
            };
            let run = |pipeline, groups| {
                let mut encoder = encoder();
                add(&mut encoder, pipeline, groups);
                gpu.run(encoder);
            };
            wait();
            let start = Instant::now();
            run(&programs.blocks, of_blocks);
            run(&programs.touched, of_blocks);
            let [x, y, layers] = of_cells;
            in_parts(layers, |first, count| {
                queue.write_buffer(&changes, FIRST_LAYER, bytemuck::bytes_of(&first));
                run(&programs.cells, [x, y, count]);
            });
            run(&programs.near, of_cells);
            run(&programs.listing, of_cells);
            let rows = listed_rows(device, queue, [&self.list, &self.rows]).unwrap_or(0);
            for pipeline in is_bent
                .then_some(&programs.warps)
                .into_iter()
                .chain([&programs.samples])
            {
                in_parts(rows, |first, count| {
                    queue.write_buffer(&changes, FIRST_ROW, bytemuck::bytes_of(&first));
                    run(pipeline, [LIST_ROW, count, 1]);
                });
            }
            if is_all {
                self.whole.set(start.elapsed());
            }
            self.waited.set(start.elapsed());
            return;
        }
        self.waited.set(Duration::ZERO);
        let mut encoder = encoder();
        for (pipeline, groups) in [
            (&programs.blocks, of_blocks),
            (&programs.touched, of_blocks),
            (&programs.cells, of_cells),
            (&programs.near, of_cells),
            (&programs.listing, of_cells),
        ] {
            add(&mut encoder, pipeline, groups);
        }
        encoder.copy_buffer_to_buffer(&self.list, 0, &self.groups, 0, 12);
        if is_bent {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_bind_group(0, &group, &[]);
            pass.set_pipeline(&programs.warps);
            pass.dispatch_workgroups_indirect(&self.groups, 0);
        }
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_bind_group(0, &group, &[]);
            pass.set_pipeline(&programs.samples);
            pass.dispatch_workgroups_indirect(&self.groups, 0);
        }
        queue.submit([encoder.finish()]);
    }
}

/// How many rows of cells are on the list. None if the card is lost.
fn listed_rows(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    [list, rows]: [&wgpu::Buffer; 2],
) -> Option<u32> {
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(list, 4, rows, 0, 4);
    queue.submit([encoder.finish()]);
    let has_come = Arc::new(AtomicBool::new(false));
    let came = has_come.clone();
    rows.map_async(wgpu::MapMode::Read, .., move |result| {
        came.store(result.is_ok(), Ordering::Release);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    if !has_come.load(Ordering::Acquire) {
        return None;
    }
    let count = bytemuck::pod_read_unaligned(&rows.get_mapped_range(..).ok()?);
    rows.unmap();
    Some(count)
}

/// Runs over all of `count` in parts that take about as long as the budget. `run` gets the first
/// one and how many, and returns once they are done.
fn in_parts(count: u32, run: impl Fn(u32, u32)) {
    let mut first = 0;
    let mut most = 1;
    while first < count {
        let part = most.min(count - first);
        let start = Instant::now();
        run(first, part);
        first += part;
        let share = BUDGET.as_secs_f32() / start.elapsed().as_secs_f32().max(1e-6);
        most = ((part as f32 * share.min(2.0)) as u32).max(1);
    }
}

/// How many cells with an edge this long can have skin in them that bends as one piece.
fn pages(field: &Field, edge: f32) -> usize {
    let Some(skin) = field.one_skin() else {
        return 0;
    };
    // The skin of each bone as if it were alone, in a layer several cells thick.
    let area = skin.holds().iter().map(|hold| {
        let around = std::f32::consts::TAU * (1.5 * hold.thick + 2.0 * edge);
        around * (hold.posed_length + 2.0 * hold.thick + 4.0 * edge)
    });
    let layers = 5.0;
    ((layers * area.sum::<f32>() / (edge * edge)) as usize).clamp(64, MOST_WARPS)
}

impl Grid {
    /// One that fits the creature. If it `grew` out of the last one, it may go on.
    fn new(field: &Field, scars: f32, marks: [usize; 2], grew: bool, most: usize) -> Self {
        let (low, high) = field.bounding_box();
        let size = (high - low).max(Vec3::splat(1e-3));
        let room = if grew { 0.06 } else { 0.01 } * size.max_element();
        let (low, size) = (low - room, size + 2.0 * room);
        let mut edge = (size.element_product() / CELLS).cbrt();
        // For something long and thin.
        edge = edge.max(size.max_element() / most.min(512) as f32);
        loop {
            let blocks = (size / (edge * BLOCK as f32)).ceil();
            let grid = Self {
                low,
                edge,
                blocks: blocks.to_array().map(|n| (n as usize).max(1)),
                marks,
                slope: 1.05 * steepest(field),
                scars,
            };
            if grid.all_words() <= MOST_WORDS {
                return grid;
            }
            edge *= 1.1;
        }
    }

    /// The words of a cell.
    fn words(&self) -> usize {
        CELL + self.marks[0] + self.marks[1]
    }

    fn all_words(&self) -> usize {
        let count: usize = self.blocks.iter().product();
        HEAD + count * (2 + BLOCK.pow(3)) * self.words()
    }

    /// Whether the creature is in it, and not lost in there.
    fn holds(&self, field: &Field) -> bool {
        let size = Vec3::from(self.blocks.map(|n| (n * BLOCK) as f32)) * self.edge;
        let (low, high) = field.bounding_box();
        low.cmpge(self.low).all()
            && high.cmple(self.low + size).all()
            && (high - low).element_product() > 0.4 * size.element_product()
    }

    fn is_right_for(&self, field: &Field, scars: f32) -> bool {
        let slope = steepest(field);
        slope <= self.slope && slope > 0.8 * self.slope && scars == self.scars
    }
}

/// How steep the flesh is at most, also where its skin has moved, but not where the floor
/// presses it.
fn steepest(field: &Field) -> f32 {
    field.flesh_slope() * drift::steep_unpressed(field)
}

fn buffer(device: &wgpu::Device, words: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("map"),
        size: 4 * words as u64,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

fn solid(device: &wgpu::Device, format: wgpu::TextureFormat, sides: [u32; 3]) -> wgpu::TextureView {
    let [width, height, depth_or_array_layers] = sides;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("solid"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&Default::default())
}
