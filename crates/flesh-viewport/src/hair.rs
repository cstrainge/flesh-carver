use std::{borrow::Cow, cell::RefCell};

use bytemuck::{Pod, Zeroable};
use flesh_kernel::{Drift, Feather, Field, HairLook, Quat, Quill, Shades, Vec3};
use rayon::prelude::*;

use crate::Gpu;

/// Points along a [`Lock`], and steps along each strand in it. They match hair.wgsl.
const POINTS: usize = 16;
const STEPS: u32 = 12;
/// The same for fur, which is short.
const FUR_STEPS: u32 = 6;
/// How many steps one wave takes, and the most waves along a lock.
const PER_WAVE: f32 = 12.0;
const WAVES: f32 = 6.0;
/// How far away the body is, with 0 for nothing there.
pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const HIDING: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// For soft edges, and while something moves.
const SAMPLES: [u32; 2] = [4, 1];
/// Half the least width of a hair for each of those, in pixels. Four samples find thinner ones,
/// and fade them by how little of the pixel they fill.
const LEAST: [f64; 2] = [0.15, 0.25];
/// The most strands in a lock, and how far apart the numbers of their first strands are.
const STRIDE: u32 = 1024;
/// How many triangles all hair is drawn with at most. A graphics card that takes too long over
/// one image gets reset.
const TRIANGLES: u64 = 8_000_000;
/// How many strands there are in the fullest lock.
const FULL: f32 = 400.0;

/// A bundle of hair. The graphics card makes up the strands in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Lock {
    /// From the root to the tip.
    points: [(Vec3, f32); POINTS],
    strands: u32,
    look: HairLook,
    /// The same number always gives the same strands.
    seed: u32,
    vane: Option<Vane>,
}

/// What makes a lock a feather. Its first strand is the shaft, and the others go off to both
/// sides.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Vane {
    /// From 0 for loose fluff to 1 for a closed blade.
    zipped: f32,
    /// To the side of the shaft, in the flat of the feather.
    side: Vec3,
}

/// How many strands a closed feather is drawn with, how many more fluff has, and the fewest that
/// still show what it is.
const BARBS: u32 = 113;
const FLUFF: f32 = 260.0;
const FEWEST_BARBS: u32 = 17;
const BARB_STEPS: u32 = 5;
/// How much each feather is turned around its shaft, so that it lies over the next.
/// That has to be more than twice as much as its sides bend down in hair.wgsl.
const LAP: f32 = 0.16;
/// How far its tip bends down, compared with its length.
const SAG: f32 = 0.06;

impl Lock {
    /// The same on skin that has moved. It goes along with its root.
    pub(crate) fn carried(&self, drift: &Drift) -> Self {
        let root = self.points[0].0;
        let by = drift.carried(root) - root;
        let mut lock = self.clone();
        lock.points.iter_mut().for_each(|(at, _)| *at += by);
        lock
    }

    /// A lock along `run`, from its root to its tip, that lies on the body where it would go
    /// through it. How far any place is `away` from that must be right up to twice its width.
    /// `fill` is how much hair is in it, from 0 for a single one to 1.
    pub(crate) fn draped(
        away: &impl Fn(Vec3) -> f32,
        run: &[Vec3],
        width: f32,
        fill: f32,
        look: HairLook,
        seed: u32,
    ) -> Self {
        let run = evenly(run, POINTS);
        let mut points = [(run[0], 0.0); POINTS];
        let mut shift = Vec3::ZERO;
        for (i, point) in points.iter_mut().enumerate() {
            let thick = width * spread(i as f32 / (POINTS - 1) as f32, look.fur);
            let mut at = run[i] + shift;
            if i > 0 {
                at = pushed_off(away, at, 0.8 * thick);
                // What comes after it goes along, and finds its way back.
                shift = 0.5 * (at - run[i]);
            }
            *point = (at, thick);
        }
        // It comes out of the skin, and does not show where it ends.
        // Out is what it is for all the skin under the lock, and not for a bump in there.
        points[0].0 -= uphill(away, run[0], 12.0 * width) * (0.6 * width);
        Self {
            points,
            strands: 1 + (fill.clamp(0.0, 1.0).powi(2) * (FULL - 1.0)).round() as u32,
            look,
            seed,
            vane: None,
        }
    }

    /// The same lock after what holds it at `from` has turned and is at `to`.
    pub(crate) fn moved(&self, from: Vec3, turn: Quat, to: Vec3) -> Self {
        Self {
            points: self
                .points
                .map(|(p, thick)| (to + turn * (p - from), thick)),
            ..self.clone()
        }
    }

    /// A feather that lies over the one that is `next` to it, which is the way there.
    pub(crate) fn feather(
        feather: &Feather,
        next: Vec3,
        zipped: f32,
        look: HairLook,
        seed: u32,
    ) -> Self {
        let Quill { way, flat } = feather.quill;
        let long = way.length();
        let side = way.normalize_or(Vec3::Y).cross(flat);
        let side = side.normalize_or(way.normalize_or(Vec3::Y).any_orthonormal_vector());
        let side = if side.dot(next) < 0.0 { -side } else { side };
        let zipped = zipped.clamp(0.0, 1.0);
        let points = std::array::from_fn(|i| {
            let t = i as f32 / (POINTS - 1) as f32;
            let sag = flat * (SAG * long * t * t);
            (feather.root + way * t - sag, feather.width)
        });
        Self {
            points,
            strands: BARBS + (FLUFF * (1.0 - zipped).powi(2)) as u32,
            look,
            seed,
            vane: Some(Vane {
                zipped,
                side: side * LAP.cos() + flat * LAP.sin(),
            }),
        }
    }

    /// Hair that nobody colored is clay.
    pub(crate) fn wear_clay(&mut self, clay: &Shades) {
        self.look = self.look.in_clay(clay);
    }

    pub(crate) fn set_look(&mut self, look: HairLook) {
        self.look = look;
    }

    /// Places along it that are as far apart, from the root to the tip, and how thick it is
    /// there from its middle.
    pub fn points(&self) -> &[(Vec3, f32)] {
        &self.points
    }

    /// Locks all over the upper half of a creature, to see what hair costs, with so many
    /// strands together. They hang down and lie on the skin.
    pub fn trial(flesh: &Field, count: usize, strands: u32) -> Vec<Self> {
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
        let share = (strands / locks.len().max(1) as u32).clamp(1, STRIDE);
        for (i, lock) in locks.iter_mut().enumerate() {
            (lock.strands, lock.seed) = (share, i as u32);
        }
        locks
    }

    fn hanging(flesh: &Field, root: Vec3, length: f32, radius: f32) -> Self {
        let step = length / (POINTS - 1) as f32;
        let (mut at, mut way) = (root, out_of(flesh, root, radius));
        let mut points = [(root, 0.0); POINTS];
        for (i, point) in points.iter_mut().enumerate() {
            let t = i as f32 / (POINTS - 1) as f32;
            let thick = radius * thickness(t);
            if i > 0 {
                way = (way * 0.72 - Vec3::Y * 0.28).normalize_or(way);
                at += way * step;
                at = pushed_out(flesh, at, 0.8 * thick);
            }
            *point = (at, thick);
        }
        Self {
            points,
            strands: 1,
            look: HairLook::default(),
            seed: 0,
            vane: None,
        }
    }

    /// How many waves there are along it.
    fn waves(&self) -> f32 {
        if self.look.wave > 0.0 {
            1.0 + (WAVES - 1.0) * self.look.tight
        } else {
            0.0
        }
    }

    /// In how many steps its strands are drawn. Straight ones need few.
    fn steps(&self) -> u32 {
        if self.vane.is_some() {
            return BARB_STEPS;
        }
        let crooked = if self.look.frizz > 0.0 {
            2 * STEPS
        } else if self.look.fur >= 0.5 {
            FUR_STEPS
        } else {
            STEPS
        };
        crooked.max((PER_WAVE * self.waves()).ceil() as u32)
    }

    /// What hair.wgsl reads from the points, one number from each.
    pub(crate) fn told(&self) -> [f32; POINTS] {
        let look = &self.look;
        let [root, tip] = [look.root, look.tip];
        [
            self.strands as f32,
            (self.seed % (1 << 20)) as f32,
            self.steps() as f32,
            look.wave,
            self.waves(),
            look.clump,
            look.frizz,
            look.stray,
            root.x,
            root.y,
            root.z,
            tip.x,
            tip.y,
            tip.z,
            f32::from(u8::from(self.vane.is_some())),
            self.vane.map_or(look.fur, |vane| vane.zipped),
        ]
    }

    /// To the side of the shaft, if it is a feather.
    pub(crate) fn vane_side(&self) -> Option<Vec3> {
        self.vane.map(|vane| vane.side)
    }

    /// Away from the skin under a lock that lies on it, and how flat it lies, from 0 to 1. Its
    /// root is sunk in, so it rises there. Of one that stands up any side is as good, but it has
    /// to stay the same one while it moves.
    fn off_skin(&self) -> (Vec3, f32) {
        let [(root, _), (first, _), ..] = self.points;
        let along = (self.points[POINTS - 1].0 - first).normalize_or(Vec3::Y);
        let rise = (first - root).normalize_or_zero();
        let off = rise.reject_from_normalized(along);
        let any = along.any_orthonormal_vector();
        (
            (off + 0.1 * any).normalize_or(any),
            (2.0 * off.length()).min(1.0),
        )
    }

    fn packed(&self) -> [LockPoint; POINTS] {
        let (mut side, flat) = match self.vane {
            Some(vane) => (vane.side, 1.0),
            None => self.off_skin(),
        };
        let told = self.told();
        std::array::from_fn(|i| {
            let (center, radius) = self.points[i];
            let before = self.points[i.saturating_sub(1)].0;
            let after = self.points[(i + 1).min(POINTS - 1)].0;
            let along = (after - before).normalize_or(Vec3::Y);
            side = (side - along * side.dot(along)).normalize_or(along.any_orthonormal_vector());
            LockPoint {
                center: center.into(),
                radius,
                // The shader wants to know how flat it lies too.
                side: (side * flat.max(0.05)).into(),
                extra: told[i],
            }
        })
    }
}

/// The same locks with fewer strands in each if all of them are too much to draw. The strands
/// that stay are drawn fatter, so the locks are as full.
fn thinned(locks: &[Lock]) -> Cow<'_, [Lock]> {
    let triangles = |lock: &Lock| u64::from(lock.strands.min(STRIDE)) * u64::from(2 * lock.steps());
    let all: u64 = locks.iter().map(triangles).sum();
    if all <= TRIANGLES {
        return locks.into();
    }
    let share = TRIANGLES as f64 / all as f64;
    let mut fewer = locks.to_vec();
    for lock in &mut fewer {
        let strands = f64::from(lock.strands.min(STRIDE)) * share;
        let least = if lock.vane.is_some() { FEWEST_BARBS } else { 1 };
        lock.strands = (strands as u32).max(least);
    }
    fewer.into()
}

/// In which order locks hide the most of what is drawn after them, so that the card need not
/// work out its color.
fn nearest_first(middles: &[Vec3], eye: Vec3) -> Vec<usize> {
    let mut order: Vec<usize> = (0..middles.len()).collect();
    let away = |i: &usize| middles[*i].distance_squared(eye);
    order.sort_by(|a, b| away(a).total_cmp(&away(b)));
    order
}

/// How thick a lock is at a place from 0 at its root to 1 at its tip, relative to the most.
pub(crate) fn thickness(t: f32) -> f32 {
    (0.55 + 1.6 * t).min(1.0) * (1.0 - 0.9 * t.powi(3))
}

/// The same for a lock that is partly fur, which stays open.
fn spread(t: f32, fur: f32) -> f32 {
    let open = (0.8 + 0.8 * t).min(1.0) * (1.0 - 0.2 * t.powi(3));
    thickness(t) + (open - thickness(t)) * fur
}

/// The way out of the body.
pub(crate) fn out_of(flesh: &Field, p: Vec3, size: f32) -> Vec3 {
    uphill(&|p| flesh.distance(p).value, p, size)
}

/// The same, going by how far any place is `away` from the body.
pub(crate) fn uphill(away: &impl Fn(Vec3) -> f32, p: Vec3, size: f32) -> Vec3 {
    let h = 0.02 * size + 1e-4;
    let along = |e: Vec3| away(p + e * h) - away(p - e * h);
    Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)).normalize_or(Vec3::Y)
}

/// The same place, or if that is closer to the body than `least`, one that is not.
pub(crate) fn pushed_out(flesh: &Field, p: Vec3, least: f32) -> Vec3 {
    pushed_off(&|p| flesh.distance(p).value, p, least)
}

fn pushed_off(away: &impl Fn(Vec3) -> f32, mut p: Vec3, least: f32) -> Vec3 {
    for _ in 0..3 {
        let sunk = least - away(p);
        if sunk <= 0.05 * least {
            break;
        }
        p += uphill(away, p, least) * sunk;
    }
    p
}

/// Places on a smooth line through `run` that are as far apart.
pub(crate) fn evenly(run: &[Vec3], count: usize) -> Vec<Vec3> {
    let Some(&last) = run.last() else {
        return vec![Vec3::ZERO; count];
    };
    const PIECES: usize = 8;
    let at = |i: isize| run[i.clamp(0, run.len() as isize - 1) as usize];
    let mut line = vec![run[0]];
    for i in 0..run.len() as isize - 1 {
        let [a, b, c, d] = [i - 1, i, i + 1, i + 2].map(at);
        for step in 1..=PIECES {
            let t = step as f32 / PIECES as f32;
            let curve = 2.0 * b
                + (c - a) * t
                + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                + (3.0 * b - a - 3.0 * c + d) * t * t * t;
            line.push(0.5 * curve);
        }
    }
    let long: f32 = line.windows(2).map(|ends| ends[0].distance(ends[1])).sum();
    let mut places = Vec::with_capacity(count);
    let (mut i, mut gone) = (0, 0.0);
    for place in 0..count {
        let goal = long * place as f32 / (count.max(2) - 1) as f32;
        while i + 2 < line.len() && gone + line[i].distance(line[i + 1]) < goal {
            gone += line[i].distance(line[i + 1]);
            i += 1;
        }
        let next = line.get(i + 1).copied().unwrap_or(last);
        let step = line[i].distance(next);
        let t = if step > 0.0 {
            (goal - gone) / step
        } else {
            0.0
        };
        places.push(line[i].lerp(next, t.clamp(0.0, 1.0)));
    }
    places
}

/// `LockPoint` in hair.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LockPoint {
    center: [f32; 3],
    radius: f32,
    side: [f32; 3],
    extra: f32,
}

/// Draws hair over a body.
pub(crate) struct HairLayer {
    /// Those for the body and for the strands, for each of [`SAMPLES`].
    pipelines: [[wgpu::RenderPipeline; 2]; 2],
    layout: wgpu::BindGroupLayout,
    locks: wgpu::Buffer,
    /// How many strands are in each lock, and in how many steps each is drawn.
    strands: Vec<[u32; 2]>,
    /// The middle of each lock.
    middles: Vec<Vec3>,
    format: wgpu::TextureFormat,
    canvas: RefCell<Option<Canvas>>,
}

/// What the body is drawn on first, and what hair is drawn on with its soft edges.
struct Canvas {
    size: wgpu::Extent3d,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    smooth: wgpu::TextureView,
    /// For each of [`SAMPLES`].
    hiding: [wgpu::TextureView; 2],
    group: wgpu::BindGroup,
}

impl HairLayer {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hair"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/hair.wgsl").into()),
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
        let pipeline = |count, least, vertex, fragment, topology| {
            let constants = [("LEAST", least)];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipelines),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: if vertex == "strand" { &constants } else { &[] },
                        ..Default::default()
                    },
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
                    count,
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
        Self {
            pipelines: [0, 1].map(|kind| {
                let (count, least) = (SAMPLES[kind], LEAST[kind]);
                [
                    pipeline(
                        count,
                        least,
                        "cover",
                        "body",
                        wgpu::PrimitiveTopology::TriangleList,
                    ),
                    pipeline(
                        count,
                        least,
                        "strand",
                        "hair",
                        wgpu::PrimitiveTopology::TriangleStrip,
                    ),
                ]
            }),
            layout,
            locks: lock_buffer(device, 64),
            strands: Vec::new(),
            middles: Vec::new(),
            format,
            canvas: RefCell::default(),
        }
    }

    /// Shows these locks and no others.
    pub fn set(&mut self, gpu: &Gpu, locks: &[Lock]) {
        let locks = thinned(locks);
        let points: Vec<[LockPoint; POINTS]> = locks.par_iter().map(Lock::packed).collect();
        let bytes: &[u8] = bytemuck::cast_slice(&points);
        if bytes.len() as u64 > self.locks.size() {
            self.locks = lock_buffer(&gpu.device, locks.len().next_power_of_two());
            // It holds on to the old one.
            self.canvas.take();
        }
        crate::renderer::send(bytes.len());
        gpu.queue.write_buffer(&self.locks, 0, bytes);
        self.strands = locks
            .iter()
            .map(|lock| [lock.strands.min(STRIDE), lock.steps()])
            .collect();
        let middles = locks.iter().map(|lock| lock.points[POINTS / 2].0);
        self.middles = middles.collect();
    }

    pub fn is_empty(&self) -> bool {
        self.strands.is_empty()
    }

    /// Draws a body and then the hair on it. `body` draws into a pass with its color and how
    /// far away it is.
    #[expect(clippy::too_many_arguments)]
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

    /// Draws the hair over the body, which has to be there. Soft edges take longer.
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        [width, height]: [f32; 2],
        eye: Vec3,
        is_soft: bool,
        clock: Option<&wgpu::QuerySet>,
    ) {
        let canvas = self.canvas.borrow();
        let Some(canvas) = canvas.as_ref() else {
            return;
        };
        let kind = usize::from(!is_soft);
        let onto = if is_soft { &canvas.smooth } else { target };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hair"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: onto,
                depth_slice: None,
                resolve_target: is_soft.then_some(target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: match is_soft {
                        true => wgpu::StoreOp::Discard,
                        false => wgpu::StoreOp::Store,
                    },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &canvas.hiding[kind],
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
        let [body, strands] = &self.pipelines[kind];
        pass.set_pipeline(body);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(strands);
        for lock in nearest_first(&self.middles, eye) {
            let [count, steps] = self.strands[lock];
            let first = lock as u32 * STRIDE;
            pass.draw(0..2 * (steps + 1), first..first + count);
        }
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
            smooth: image(self.format, SAMPLES[0], wgpu::TextureUsages::empty()),
            hiding: SAMPLES.map(|count| image(HIDING, count, wgpu::TextureUsages::empty())),
            group,
        }
    }
}

fn lock_buffer(device: &wgpu::Device, locks: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("locks"),
        size: (locks * POINTS * size_of::<LockPoint>()) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Frame, Light, OrbitCamera, Renderer, SNAPSHOT, Studio, Tool, clawed_arm, pixels};

    /// A lock straight up and down.
    fn upright(middle: Vec3, length: f32, radius: f32) -> Lock {
        let point = |i: usize| {
            let t = i as f32 / (POINTS - 1) as f32 - 0.5;
            (middle + Vec3::Y * (length * t), radius)
        };
        Lock {
            look: HairLook::default(),
            points: std::array::from_fn(point),
            strands: 1000,
            seed: 0,
            vane: None,
        }
    }

    #[test]
    fn fur_stays_open_at_the_tip_and_hair_is_as_before() {
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            assert!((spread(t, 0.0) - thickness(t)).abs() < 1e-6);
        }
        assert!(spread(1.0, 1.0) > 0.7);
        let mut lock = upright(Vec3::ZERO, 0.1, 0.01);
        assert_eq!(lock.told()[15], 0.0);
        lock.look.fur = 1.0;
        assert_eq!(lock.told()[15], 1.0);
        assert!(lock.steps() < STEPS);
    }

    #[test]
    fn a_lock_knows_how_flat_it_lies() {
        let lying = |way: Vec3| {
            let mut lock = upright(Vec3::ZERO, 0.1, 0.01);
            for (i, (at, _)) in lock.points.iter_mut().enumerate() {
                *at = way * (0.1 * i as f32 / (POINTS - 1) as f32);
            }
            lock.points[0].0 -= 0.006 * Vec3::Y;
            Vec3::from(lock.packed()[8].side)
        };
        let flat = lying(Vec3::X);
        assert!(flat.y > 0.9 && flat.length() <= 1.001, "{flat}");
        // Next to upright it doesn't jump to another side for the smallest change.
        let upright = lying(Vec3::Y);
        let nearly = lying(Vec3::new(1e-3, 1.0, 0.0).normalize());
        assert!(upright.length() < 0.1, "{upright}");
        assert!(
            upright.normalize().dot(nearly.normalize()) > 0.9,
            "{upright} {nearly}"
        );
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
        let hidden = upright(hit + ray * 0.02, 0.02, 0.003);
        let locks = [hidden, upright(corner, 0.08, 0.01)];
        let mut renderer = Renderer::new(&gpu, SNAPSHOT, &studio);
        let bare = pixels(&gpu, &renderer, &frame).unwrap();
        renderer.set_hair(&gpu, &studio, &locks);
        let hairy = pixels(&gpu, &renderer, &frame).unwrap();
        let changed: Vec<usize> = (0..120 * 90)
            .filter(|i| (4 * i..4 * i + 4).any(|n| bare[n].abs_diff(hairy[n]) > 2))
            .collect();
        assert!(changed.len() > 5, "{} pixels of hair", changed.len());
        for i in changed {
            assert!(i % 120 < 40 && i / 120 < 30, "hair shows at pixel {i}");
        }
    }

    #[test]
    fn a_hair_thinner_than_a_pixel_is_faint() {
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
        let away = camera.eye().distance(studio.flesh().bounding_sphere().0);
        let corner = camera.eye() + camera.ray(-0.55, 0.4) * away;
        let pixel = away / 90.0;
        let mut renderer = Renderer::new(&gpu, SNAPSHOT, &studio);
        let bare = pixels(&gpu, &renderer, &frame).unwrap();
        let mut shows = |radius: f32| -> u32 {
            let mut lock = upright(corner, 12.0 * pixel, radius);
            lock.strands = 1;
            renderer.set_hair(&gpu, &studio, &[lock]);
            let hairy = pixels(&gpu, &renderer, &frame).unwrap();
            let off = bare.iter().zip(&hairy).map(|(a, b)| a.abs_diff(*b));
            off.map(u32::from).sum()
        };
        let (thin, wide) = (shows(0.01 * pixel), shows(pixel));
        assert!(thin > 0, "it is gone");
        assert!(4 * thin < wide, "{thin} of {wide}");
    }

    #[test]
    fn places_on_a_line_are_as_far_apart() {
        let run = [Vec3::ZERO, Vec3::X, Vec3::X * 1.5, Vec3::new(1.5, 2.0, 0.0)];
        let places = evenly(&run, 9);
        assert_eq!([places[0], places[8]], [run[0], run[3]]);
        let gaps: Vec<f32> = places.windows(2).map(|p| p[0].distance(p[1])).collect();
        for gap in &gaps {
            // Straight through a bend is shorter.
            assert!((gap / gaps[0] - 1.0).abs() < 0.2, "{gaps:?}");
        }
    }

    #[test]
    fn there_is_never_more_hair_than_a_card_can_take() {
        let look = HairLook {
            wave: 1.0,
            tight: 1.0,
            ..HairLook::default()
        };
        let mut lock = upright(Vec3::ZERO, 1.0, 0.1);
        lock.look = look;
        let triangles = |locks: &[Lock]| -> u64 {
            let each = locks.iter().map(|l| u64::from(l.strands * 2 * l.steps()));
            each.sum()
        };
        assert_eq!(*thinned(&[lock.clone()]), [lock.clone()]);
        let many = vec![lock; 3000];
        assert!(triangles(&many) > 50 * TRIANGLES);
        let fewer = thinned(&many);
        let left = triangles(&fewer);
        assert!(left <= TRIANGLES && left > TRIANGLES / 2, "{left}");
        assert_eq!(fewer.len(), many.len());
    }

    #[test]
    fn near_locks_are_drawn_before_those_behind_them() {
        let middles = [3.0, 1.0, 2.0].map(|z| Vec3::Z * z);
        assert_eq!(nearest_first(&middles, Vec3::ZERO), [1, 2, 0]);
        assert_eq!(nearest_first(&middles, Vec3::Z * 9.0), [0, 2, 1]);
    }

    #[test]
    fn trial_locks_stay_out_of_the_body() {
        let studio = Studio::new(clawed_arm());
        let locks = Lock::trial(studio.flesh(), 40, 4000);
        assert_eq!(locks.len(), 40);
        for (at, thick) in locks.iter().flat_map(|lock| &lock.points[1..]) {
            assert!(at.is_finite() && thick.is_finite());
            let away = studio.flesh().distance(*at).value;
            assert!(away > -0.5 * thick, "{away} from the skin at {at}");
        }
    }
}
