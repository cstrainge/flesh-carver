use std::error::Error;

use bytemuck::{Pod, Zeroable};
use flesh_kernel::{CrossSection, Field, Part};
use wgpu::util::DeviceExt;

use crate::OrbitCamera;

/// WGSL that evaluates a [`Field`]. Expects [`Segment`]s at group 0, binding 0.
pub const FIELD_SHADER: &str = include_str!("shaders/field.wgsl");
const VIEWPORT_SHADER: &str = include_str!("shaders/viewport.wgsl");

/// A graphics device and its queue.
pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// Opens the best device, limited to those that can draw to `surface`.
    pub fn open(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, Box<dyn Error>> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        }))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                ..Default::default()
            }))?;
        Ok(Self {
            adapter,
            device,
            queue,
        })
    }
}

/// One [`Part`], laid out for `Segment` in `field.wgsl`. Sculpted detail is not
/// drawn yet, so it is left behind here.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Segment {
    start: [f32; 3],
    inv_length: f32,
    side: [f32; 3],
    lean: f32,
    axis: [f32; 3],
    length: f32,
    front: [f32; 3],
    softness: f32,
    radii: [f32; 2],
    pad0: [f32; 2],
    section0: [f32; 3],
    pad1: f32,
    section1: [f32; 3],
    pad2: f32,
    center: [f32; 3],
    reach: f32,
}

impl From<&Part> for Segment {
    fn from(part: &Part) -> Self {
        let capsule = &part.posed;
        let (center, reach) = capsule.bounding_sphere();
        let [side, axis, front] = capsule.frame();
        let [section0, section1] = capsule
            .sections()
            .map(|s: CrossSection| [s.aspect, s.pinch, s.flatten]);
        Self {
            start: capsule.start().into(),
            inv_length: capsule.inv_length(),
            side: side.into(),
            lean: capsule.lean(),
            axis: axis.into(),
            length: capsule.length(),
            front: front.into(),
            softness: part.softness,
            radii: capsule.radii(),
            pad0: [0.0; 2],
            section0,
            pad1: 0.0,
            section1,
            pad2: 0.0,
            center: center.into(),
            reach,
        }
    }
}

/// `View` in `viewport.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct View {
    eye: [f32; 3],
    slope_bound: f32,
    right: [f32; 3],
    bounds_radius: f32,
    up: [f32; 3],
    pixel: f32,
    forward: [f32; 3],
    samples: u32,
    bounds_center: [f32; 3],
    show_bones: u32,
    size: [f32; 2],
    pad: [f32; 2],
}

/// Everything that can change between two images of the same field.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub camera: OrbitCamera,
    pub size: [u32; 2],
    /// Samples along each side of a pixel, so cost grows with its square.
    pub samples: u32,
    pub show_bones: bool,
}

/// Draws one [`Field`] by sphere tracing it in a fragment shader.
pub struct Renderer {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    view_buffer: wgpu::Buffer,
    slope_bound: f32,
    bounds: (flesh_kernel::Vec3, f32),
}

impl Renderer {
    /// `format` must be an sRGB format, because the shader outputs linear color.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, field: &Field) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viewport"),
            source: wgpu::ShaderSource::Wgsl(format!("{FIELD_SHADER}{VIEWPORT_SHADER}").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viewport"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });

        let segments: Vec<Segment> = field.parts().iter().map(Segment::from).collect();
        let segment_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("segments"),
            contents: bytemuck::cast_slice(&segments),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view"),
            size: size_of::<View>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewport"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: segment_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: view_buffer.as_entire_binding(),
                },
            ],
        });
        Self {
            pipeline,
            bind_group,
            view_buffer,
            slope_bound: field.slope_bound(),
            bounds: field.bounding_sphere(),
        }
    }

    pub fn draw(&self, gpu: &Gpu, target: &wgpu::TextureView, frame: &Frame) {
        let [width, height] = frame.size.map(|side| side as f32);
        let [right, up, forward] = frame.camera.axes();
        let half_height = OrbitCamera::HALF_HEIGHT;
        let (center, radius) = self.bounds;
        let view = View {
            eye: frame.camera.eye().into(),
            slope_bound: self.slope_bound,
            right: (right * half_height * width / height).into(),
            bounds_radius: radius,
            up: (up * half_height).into(),
            pixel: 2.0 * half_height / height,
            forward: forward.into(),
            samples: frame.samples.max(1),
            bounds_center: center.into(),
            show_bones: frame.show_bones.into(),
            size: [width, height],
            pad: [0.0; 2],
        };
        gpu.queue
            .write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&view));

        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}
