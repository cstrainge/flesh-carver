use std::cell::RefCell;

use bytemuck::{Pod, Zeroable};
use flesh_kernel::{Field, Vec3};
use wgpu::util::DeviceExt;

use crate::Gpu;

/// Points along a [`Lock`], and steps along each strand in it. They match hair.wgsl.
const POINTS: usize = 16;
const STEPS: u32 = 12;
/// How far away the body is, with 0 for nothing there.
pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const HIDING: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

/// A bundle of hair. The graphics card makes up the strands in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Lock {
    /// From the root to the tip.
    points: [(Vec3, f32); POINTS],
}

impl Lock {
    /// Locks all over the upper half of a creature, to see what hair costs. They hang down
    /// and lie on the skin.
    pub fn trial(flesh: &Field, count: usize) -> Vec<Self> {
        let (center, reach) = flesh.bounding_sphere();
        let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
        let mut locks = Vec::new();
        // Some look past the creature.
        for i in 0..20 * count {
            if locks.len() == count {
                break;
            }
            let spot = (i as f32 * 0.754_877_7).fract();
            let turn = golden * i as f32;
            let flat = (1.0 - spot * spot).sqrt();
            let out = Vec3::new(flat * turn.cos(), spot, flat * turn.sin());
            // Not all toward the same point, or only what is around it grows hair.
            let aim = center + Vec3::Y * (0.8 * reach * ((i as f32 * 0.569_84).fract() - 0.3));
            if let Some(root) = flesh.raycast(aim + out * 2.5 * reach, -out) {
                locks.push(Self::hanging(flesh, root, 0.3 * reach, 0.022 * reach));
            }
        }
        locks
    }

    fn hanging(flesh: &Field, root: Vec3, length: f32, radius: f32) -> Self {
        let away = |p: Vec3| flesh.distance(p).value;
        let out = |p: Vec3| {
            let h = 0.02 * radius + 1e-4;
            let along = |e: Vec3| away(p + e * h) - away(p - e * h);
            Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)).normalize_or(Vec3::Y)
        };
        let step = length / (POINTS - 1) as f32;
        let (mut at, mut way) = (root, out(root));
        let mut points = [(root, 0.0); POINTS];
        for (i, point) in points.iter_mut().enumerate() {
            let t = i as f32 / (POINTS - 1) as f32;
            let thick = radius * (0.55 + 1.6 * t).min(1.0) * (1.0 - 0.9 * t.powi(3));
            if i > 0 {
                way = (way * 0.72 - Vec3::Y * 0.28).normalize_or(way);
                at += way * step;
                let sunk = 0.8 * thick - away(at);
                if sunk > 0.0 {
                    at += out(at) * sunk;
                }
            }
            *point = (at, thick);
        }
        Self { points }
    }

    fn packed(&self) -> [LockPoint; POINTS] {
        let mut side = Vec3::ZERO;
        std::array::from_fn(|i| {
            let (center, radius) = self.points[i];
            let before = self.points[i.saturating_sub(1)].0;
            let after = self.points[(i + 1).min(POINTS - 1)].0;
            let along = (after - before).normalize_or(Vec3::Y);
            if i == 0 {
                side = along.any_orthonormal_vector();
            }
            side = (side - along * side.dot(along)).normalize_or(along.any_orthonormal_vector());
            LockPoint {
                center: center.into(),
                radius,
                side: side.into(),
                spare: 0.0,
            }
        })
    }
}

/// `LockPoint` in hair.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LockPoint {
    center: [f32; 3],
    radius: f32,
    side: [f32; 3],
    spare: f32,
}

/// Draws hair over a body.
pub(crate) struct HairLayer {
    body: wgpu::RenderPipeline,
    strands: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    locks: wgpu::Buffer,
    hairs: u32,
    format: wgpu::TextureFormat,
    canvas: RefCell<Option<Canvas>>,
}

/// What the body is drawn on first, and what hair is drawn on with its soft edges.
struct Canvas {
    size: wgpu::Extent3d,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    smooth: wgpu::TextureView,
    hiding: wgpu::TextureView,
    group: wgpu::BindGroup,
}

impl HairLayer {
    /// `locks` must not be empty.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, locks: &[Lock], hairs: u32) -> Self {
        let device = &gpu.device;
        let source = format!(
            "const HAIRS = {hairs}u;\n{}",
            include_str!("shaders/hair.wgsl")
        );
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hair"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let buffer = |ty| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let image = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hair"),
            entries: &[
                entry(
                    0,
                    wgpu::ShaderStages::VERTEX_FRAGMENT,
                    buffer(wgpu::BufferBindingType::Uniform),
                ),
                entry(1, wgpu::ShaderStages::VERTEX, buffer(read)),
                entry(2, wgpu::ShaderStages::FRAGMENT, image),
                entry(3, wgpu::ShaderStages::FRAGMENT, image),
            ],
        });
        let pipelines = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hair"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vertex, fragment, topology| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipelines),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: HIDING,
                    depth_write_enabled: Some(true),
                    // What is near has the larger number.
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let points: Vec<LockPoint> = locks.iter().flat_map(Lock::packed).collect();
        Self {
            body: pipeline("cover", "body", wgpu::PrimitiveTopology::TriangleList),
            strands: pipeline("strand", "hair", wgpu::PrimitiveTopology::TriangleStrip),
            layout,
            locks: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("locks"),
                contents: bytemuck::cast_slice(&points),
                usage: wgpu::BufferUsages::STORAGE,
            }),
            hairs,
            format,
            canvas: RefCell::default(),
        }
    }

    /// Draws a body and then the hair on it. `body` draws into a pass with its color and how
    /// far away it is.
    pub fn draw_body(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        view: &wgpu::Buffer,
        is_first: bool,
        clock: Option<&wgpu::QuerySet>,
        body: impl FnOnce(&mut wgpu::RenderPass<'_>),
    ) {
        let size = target.texture().size();
        let mut canvas = self.canvas.borrow_mut();
        if canvas.as_ref().is_none_or(|canvas| canvas.size != size) {
            *canvas = Some(self.canvas(gpu, size, view));
        }
        let Some(canvas) = canvas.as_ref() else {
            return;
        };
        let load = if is_first {
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
        } else {
            wgpu::LoadOp::Load
        };
        let keep = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("body under hair"),
            color_attachments: &[keep(&canvas.color), keep(&canvas.depth)],
            timestamp_writes: clock.map(|query_set| wgpu::RenderPassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: None,
            }),
            ..Default::default()
        });
        body(&mut pass);
    }

    /// Draws the hair over the body, which has to be there.
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        [width, height]: [f32; 2],
        clock: Option<&wgpu::QuerySet>,
    ) {
        let canvas = self.canvas.borrow();
        let Some(canvas) = canvas.as_ref() else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hair"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &canvas.smooth,
                depth_slice: None,
                resolve_target: Some(target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &canvas.hiding,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: clock.map(|query_set| wgpu::RenderPassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: None,
                end_of_pass_write_index: Some(1),
            }),
            ..Default::default()
        });
        pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
        pass.set_bind_group(0, &canvas.group, &[]);
        pass.set_pipeline(&self.body);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.strands);
        pass.draw(0..2 * (STEPS + 1), 0..self.hairs);
    }

    fn canvas(&self, gpu: &Gpu, size: wgpu::Extent3d, view: &wgpu::Buffer) -> Canvas {
        let image = |format, sample_count, usage| {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("under hair"),
                size,
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                view_formats: &[],
            });
            texture.create_view(&Default::default())
        };
        let color = image(self.format, 1, wgpu::TextureUsages::TEXTURE_BINDING);
        let depth = image(DEPTH, 1, wgpu::TextureUsages::TEXTURE_BINDING);
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hair"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: view.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.locks.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&color),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&depth),
                },
            ],
        });
        Canvas {
            size,
            color,
            depth,
            smooth: image(self.format, SAMPLES, wgpu::TextureUsages::empty()),
            hiding: image(HIDING, SAMPLES, wgpu::TextureUsages::empty()),
            group,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Frame, Light, OrbitCamera, Studio, Tool, clawed_arm, snapshot};

    /// A lock straight up and down.
    fn upright(middle: Vec3, length: f32, radius: f32) -> Lock {
        let point = |i: usize| {
            let t = i as f32 / (POINTS - 1) as f32 - 0.5;
            (middle + Vec3::Y * (length * t), radius)
        };
        Lock {
            points: std::array::from_fn(point),
        }
    }

    fn image(gpu: &Gpu, studio: &Studio, frame: &Frame, locks: &[Lock], name: &str) -> Vec<u8> {
        let name = format!("flesh-hair-{}-{name}.png", std::process::id());
        let path = std::env::temp_dir().join(name);
        snapshot(gpu, studio, frame, locks, 2000, &path).unwrap();
        let file = std::io::BufReader::new(std::fs::File::open(&path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        std::fs::remove_file(path).unwrap();
        pixels
    }

    #[test]
    fn the_body_hides_the_hair_behind_it_and_looks_the_same() {
        let Ok(gpu) = Gpu::open(&wgpu::Instance::default(), None) else {
            eprintln!("skipped: no graphics device");
            return;
        };
        let studio = Studio::new(clawed_arm());
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let frame = Frame {
            camera,
            size: [120, 90],
            samples: 1,
            show_bones: false,
            bone_strength: 1.0,
            lit_bone: None,
            hot_handle: None,
            tool: Tool::Pose,
            ground: None,
            light: Light::default(),
        };
        let eye = camera.eye();
        // Somewhere in the middle of the body, by looking all over it.
        let spots = (0..400).map(|i| [i % 20, i / 20].map(|n| (n as f32 - 9.5) * 0.04));
        let hits = spots.filter_map(|[x, y]| {
            let ray = camera.ray(x, y);
            studio.flesh().raycast(eye, ray).map(|hit| (ray, hit))
        });
        let deepest = |(ray, hit): &(Vec3, Vec3)| studio.flesh().distance(*hit + *ray * 0.02).value;
        let (ray, hit) = hits
            .min_by(|a, b| deepest(a).total_cmp(&deepest(b)))
            .unwrap();
        // One inside the body, where none of it may show, and one off in the top left corner.
        let corner = eye + camera.ray(-0.55, 0.4) * eye.distance(hit);
        let locks = [hit + ray * 0.02, corner].map(|middle| upright(middle, 0.02, 0.003));
        let bare = image(&gpu, &studio, &frame, &[], "bare");
        let hairy = image(&gpu, &studio, &frame, &locks, "hairy");
        let changed: Vec<usize> = (0..120 * 90)
            .filter(|i| (4 * i..4 * i + 4).any(|n| bare[n].abs_diff(hairy[n]) > 2))
            .collect();
        assert!(changed.len() > 5, "{} pixels of hair", changed.len());
        for i in changed {
            assert!(i % 120 < 40 && i / 120 < 30, "hair shows at pixel {i}");
        }
    }

    #[test]
    fn trial_locks_stay_out_of_the_body() {
        let studio = Studio::new(clawed_arm());
        let locks = Lock::trial(studio.flesh(), 40);
        assert_eq!(locks.len(), 40);
        for (at, thick) in locks.iter().flat_map(|lock| &lock.points[1..]) {
            assert!(at.is_finite() && thick.is_finite());
            let away = studio.flesh().distance(*at).value;
            assert!(away > -0.5 * thick, "{away} from the skin at {at}");
        }
    }
}
