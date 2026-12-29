//! An experiment: a fine net over the skin, drawn first to tell each ray where to start.
use std::{cell::RefCell, collections::HashMap};

use flesh_kernel::{Field, Vec3};
use glam::IVec3;
use rayon::prelude::*;

use crate::Gpu;

const SHADER: &str = "
struct Out { @builtin(position) at: vec4f, @location(0) p: vec3f }
@vertex fn vertex(@location(0) p: vec3f) -> Out {
    let d = p - view.eye;
    let w = dot(d, view.forward);
    return Out(vec4f(dot(d, view.right) / dot(view.right, view.right), dot(d, view.up) / dot(view.up, view.up), 0.001, w), p);
}
@fragment fn fragment(in: Out) -> @location(0) vec4f { return vec4f(distance(in.p, view.eye), 0.0, 0.0, 1.0); }
";

pub struct Net {
    pub layout: wgpu::BindGroupLayout,
    pipeline: Option<wgpu::RenderPipeline>,
    mesh: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    cell: f32,
    target: RefCell<Target>,
}

struct Target {
    size: [u32; 2],
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    group: wgpu::BindGroup,
}

pub fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("net"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

/// How many cells there are along the longest side, if there is a net.
fn wanted() -> Option<i32> {
    std::env::var("FLESH_NET").ok()?.parse().ok()
}

impl Target {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, size: [u32; 2]) -> Self {
        let make = |format, usage| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("net"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                view_formats: &[],
            });
            texture.create_view(&Default::default())
        };
        let color = make(wgpu::TextureFormat::R32Float, wgpu::TextureUsages::TEXTURE_BINDING);
        let depth = make(wgpu::TextureFormat::Depth32Float, wgpu::TextureUsages::empty());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("net"),
            layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color) }],
        });
        Self { size, color, depth, group }
    }
}

impl Net {
    pub fn new(device: &wgpu::Device, view_struct: &str) -> Self {
        let layout = layout(device);
        let pipeline = wanted().map(|_| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("net"),
                source: wgpu::ShaderSource::Wgsl(format!("{view_struct}{SHADER}").into()),
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("net"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 12,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                    })],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::TextureFormat::R32Float.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        let target = RefCell::new(Target::new(device, &layout, [1; 2]));
        Self { layout, pipeline, mesh: None, cell: 0.0, target }
    }

    pub fn lay(&mut self, device: &wgpu::Device, flesh: &Field) {
        let Some(n) = wanted() else { return };
        let (points, faces, cell) = net(flesh, n);
        self.cell = cell;
        let make = |contents: &[u8], usage| {
            use wgpu::util::DeviceExt;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("net"), contents, usage })
        };
        let points: Vec<[f32; 3]> = points.into_iter().map(Vec3::into).collect();
        let vertices = make(bytemuck::cast_slice(&points), wgpu::BufferUsages::VERTEX);
        let indices = make(bytemuck::cast_slice(&faces), wgpu::BufferUsages::INDEX);
        self.mesh = Some((vertices, indices, faces.len() as u32));
    }

    pub fn group(&self) -> wgpu::BindGroup {
        self.target.borrow().group.clone()
    }

    pub fn cell(&self) -> f32 {
        self.cell
    }

    pub fn draw(&self, gpu: &Gpu, view: &wgpu::Buffer, size: [u32; 2]) {
        let (Some(pipeline), Some((vertices, indices, count))) = (&self.pipeline, &self.mesh) else {
            return;
        };
        if self.target.borrow().size != size {
            *self.target.borrow_mut() = Target::new(&gpu.device, &self.layout, size);
        }
        let target = self.target.borrow();
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("net view"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 1, resource: view.as_entire_binding() }],
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("net"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..*count, 0, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}

/// Points on the skin, triangles between them, and how large the cells are.
fn net(f: &Field, n: i32) -> (Vec<Vec3>, Vec<u32>, f32) {
    let (lo, hi) = f.bounding_box();
    let h = (hi - lo).max_element() / n as f32;
    let lo = lo - Vec3::splat(2.0 * h);
    let corner = |i: usize| IVec3::new((i & 1) as i32, (i >> 1 & 1) as i32, (i >> 2 & 1) as i32);
    let d = |p: Vec3| f.distance(p).value;
    let mut side = (n as u32 + 4).next_power_of_two() as i32;
    let mut boxes = vec![IVec3::ZERO];
    while side > 1 {
        side /= 2;
        let edge = side as f32 * h;
        boxes = boxes
            .par_iter()
            .flat_map_iter(|b| (0..8).map(move |i| *b * 2 + corner(i)))
            .filter(|b| d(lo + (b.as_vec3() + 0.5) * edge).abs() < edge * 0.87 * 1.5)
            .collect();
    }
    let mut corners: Vec<IVec3> = boxes.par_iter().flat_map_iter(|b| (0..8).map(move |i| *b + corner(i))).collect();
    corners.par_sort_unstable_by_key(|c| c.to_array());
    corners.dedup();
    let at: HashMap<IVec3, f32> = corners.par_iter().map(|c| (*c, d(lo + c.as_vec3() * h))).collect();
    let made: Vec<(IVec3, Vec3)> = boxes
        .par_iter()
        .filter_map(|b| {
            let v: [f32; 8] = std::array::from_fn(|i| at[&(*b + corner(i))]);
            let (mut sum, mut k) = (Vec3::ZERO, 0.0);
            for i in 0..8 {
                for j in [i | 1, i | 2, i | 4] {
                    if j != i && (v[i] < 0.0) != (v[j] < 0.0) {
                        sum += corner(i).as_vec3().lerp(corner(j).as_vec3(), v[i] / (v[i] - v[j]));
                        k += 1.0;
                    }
                }
            }
            if k == 0.0 {
                return None;
            }
            let mut p = lo + (b.as_vec3() + sum / k) * h;
            let mut g = Vec3::ZERO;
            for w in [Vec3::ONE, Vec3::new(1.0, -1.0, -1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(-1.0, -1.0, 1.0)] {
                g += w * d(p + w * 0.1 * h) / (0.4 * h);
            }
            p -= g.normalize_or_zero() * d(p).clamp(-h, h) / g.length().max(0.5);
            Some((*b, p))
        })
        .collect();
    let ids: HashMap<IVec3, u32> = made.iter().zip(0..).map(|((b, _), i)| (*b, i)).collect();
    let mut faces = Vec::new();
    for c in &corners {
        for (along, a, b) in [(IVec3::X, IVec3::Y, IVec3::Z), (IVec3::Y, IVec3::Z, IVec3::X), (IVec3::Z, IVec3::X, IVec3::Y)] {
            let Some(next) = at.get(&(*c + along)) else { continue };
            if (at[c] < 0.0) == (*next < 0.0) {
                continue;
            }
            let four = [*c, *c - a, *c - a - b, *c - b].map(|b| ids.get(&b).copied());
            if let [Some(p), Some(q), Some(r), Some(s)] = four {
                faces.extend([p, q, r, p, r, s]);
            }
        }
    }
    (made.into_iter().map(|(_, p)| p).collect(), faces, h)
}
