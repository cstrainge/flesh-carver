use flesh_kernel::Field;

use crate::renderer::FIELD_SHADER;

/// About how many cells there are, and the most words that they take.
const CELLS: f32 = 200_000.0;
const MOST_WORDS: usize = 16 << 20;
/// Cells along each side of a block.
const BLOCK: usize = 4;
/// The words of the head, and those of a cell before its marks. The same as in `map.wgsl`.
const HEAD: usize = 16;
const CELL: usize = 7;
/// The same as `CELL_SAMPLES` there.
const SAMPLES: usize = 4;
/// The words of the list of cells before the cells. The first of them say how many workgroups
/// there are, `LIST_ROW` to a row.
const LIST_HEAD: usize = 4;
const LIST_ROW: u32 = 256;

/// A map of the space around the creature on the graphics card. It says which parts can
/// matter where, and where there are none at all, so that rays leap over empty space and
/// only look at what is near. Without it everything looks the same, only slower. See
/// `map.wgsl`.
pub struct SpaceMap {
    layout: wgpu::BindGroupLayout,
    blocks: wgpu::ComputePipeline,
    cells: wgpu::ComputePipeline,
    near: wgpu::ComputePipeline,
    listing: wgpu::ComputePipeline,
    samples: wgpu::ComputePipeline,
    buffer: wgpu::Buffer,
    /// The cells near the skin.
    list: wgpu::Buffer,
    groups: wgpu::Buffer,
    /// Samples of the distance near the skin, and one for each cell.
    solid: wgpu::TextureView,
    rough: wgpu::TextureView,
    format: wgpu::TextureFormat,
}

impl SpaceMap {
    /// Without anything on it.
    pub fn new(device: &wgpu::Device) -> Self {
        let source = FIELD_SHADER.replace("var<storage, read> map", "var<storage, read_write> map");
        let mut drawing = include_str!("shaders/mapping.wgsl").to_owned();
        // Where a card cannot write to an image of single small numbers, this one takes up
        // four times the room.
        let mut format = wgpu::TextureFormat::R16Float;
        let own = wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        if !device.features().contains(own) {
            format = wgpu::TextureFormat::Rgba16Float;
            drawing = drawing.replace("r16float", "rgba16float");
        }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map"),
            source: wgpu::ShaderSource::Wgsl((source + &drawing).into()),
        });
        let buffers = [0, 2, 3, 5, 6, 7, 8, 9, 10, 13].map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage {
                    read_only: binding < 10,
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
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("map"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let pipeline = |name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            blocks: pipeline("map_blocks"),
            cells: pipeline("map_cells"),
            near: pipeline("map_near"),
            listing: pipeline("map_list"),
            samples: pipeline("map_samples"),
            layout,
            buffer: buffer(device, HEAD),
            list: buffer(device, LIST_HEAD),
            groups: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("map groups"),
                size: 12,
                usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            solid: solid(device, format, [1; 3]),
            rough: solid(device, format, [1; 3]),
            format,
        }
    }

    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// The distance to the flesh in the box of the map: blurred a little near the skin, and
    /// roughly everywhere. For `solid` and `rough` in `viewport.wgsl`.
    pub fn solid(&self) -> [&wgpu::TextureView; 2] {
        [&self.solid, &self.rough]
    }

    /// Draws it anew for a creature that has changed. `shape` has the buffers of that, each
    /// with its binding in `field.wgsl`, and `scar_height` is the most that scars raise it.
    /// The buffer and the image may be others afterwards.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        field: &Field,
        scar_height: f32,
        shape: &[(u32, &wgpu::Buffer)],
    ) {
        let members = field.groups().iter().flatten().count() + field.contacts().len();
        let marks = [members, field.plates().len()].map(|count| count.div_ceil(32));
        let words = CELL + marks[0] + marks[1];
        let (low, high) = field.bounding_box();
        let size = (high - low).max(flesh_kernel::Vec3::splat(1e-3));
        let mut edge = (size.element_product() / CELLS).cbrt();
        // For something long and thin.
        let most = device.limits().max_texture_dimension_3d as usize / SAMPLES - BLOCK;
        edge = edge.max(size.max_element() / most.min(512) as f32);
        let (blocks, all) = loop {
            let blocks = (size / (edge * BLOCK as f32)).ceil();
            let blocks = blocks.to_array().map(|n| (n as usize).max(1));
            let count: usize = blocks.iter().product();
            let all = HEAD + count * (1 + BLOCK.pow(3)) * words;
            if all <= MOST_WORDS {
                break (blocks, all);
            }
            edge *= 1.1;
        };
        let bytes = 4 * all as u64;
        if self.buffer.size() < bytes {
            // Some to spare, or every pull at a limb would need a new one.
            self.buffer = buffer(device, all + all / 4);
        }

        let cells = blocks.map(|n| n * BLOCK);
        let sides = cells.map(|n| (n * SAMPLES) as u32);
        let held = self.solid.texture().size();
        if [held.width, held.height, held.depth_or_array_layers] != sides {
            self.solid = solid(device, self.format, sides);
            self.rough = solid(device, self.format, cells.map(|n| n as u32));
        }
        let count: usize = blocks.iter().product();
        let listed = LIST_HEAD + count * BLOCK.pow(3);
        if self.list.size() < 4 * listed as u64 {
            self.list = buffer(device, listed + listed / 4);
        }
        queue.write_buffer(&self.list, 0, bytemuck::cast_slice(&[LIST_ROW, 0, 1, 0]));
        let first_cell = HEAD + count * words;
        let mut head = [0; HEAD];
        head[..3].copy_from_slice(&low.to_array().map(f32::to_bits));
        head[3] = edge.to_bits();
        head[4..7].copy_from_slice(&cells.map(|n| n as u32));
        head[7..10].copy_from_slice(&[marks[0], words, first_cell].map(|n| n as u32));
        head[10] = field.flesh_slope().to_bits();
        head[11] = scar_height.to_bits();
        head[12..15].copy_from_slice(&cells.map(|n| (n as f32 * edge).to_bits()));
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&head));

        let entries = shape
            .iter()
            .copied()
            .chain([(10, &self.buffer), (13, &self.list)]);
        let entries = entries.map(|(binding, buffer)| wgpu::BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        });
        let mut entries: Vec<_> = entries.collect();
        for (binding, view) in [(11, &self.solid), (12, &self.rough)] {
            entries.push(wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            });
        }
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map"),
            layout: &self.layout,
            entries: &entries,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_bind_group(0, &group, &[]);
            pass.set_pipeline(&self.blocks);
            let [x, y, z] = blocks.map(|n| n.div_ceil(BLOCK) as u32);
            pass.dispatch_workgroups(x, y, z);
            pass.set_pipeline(&self.cells);
            let [x, y, z] = blocks.map(|n| n as u32);
            pass.dispatch_workgroups(x, y, z);
            pass.set_pipeline(&self.near);
            pass.dispatch_workgroups(x, y, z);
            pass.set_pipeline(&self.listing);
            pass.dispatch_workgroups(x, y, z);
        }
        encoder.copy_buffer_to_buffer(&self.list, 0, &self.groups, 0, 12);
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_bind_group(0, &group, &[]);
            pass.set_pipeline(&self.samples);
            pass.dispatch_workgroups_indirect(&self.groups, 0);
        }
        queue.submit([encoder.finish()]);
    }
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
