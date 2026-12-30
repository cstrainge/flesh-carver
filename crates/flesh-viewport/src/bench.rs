//! Times how long the creature takes to draw, pose and sculpt on this computer.

use std::{
    error::Error,
    fmt,
    time::{Duration, Instant},
};

use flesh_kernel::{Follow, Vec3};

use crate::renderer::sent as sent_so_far;
use crate::{Frame, Gpu, Ground, LOST, Light, Lock, OrbitCamera, Renderer, Studio, Tool};

/// How many images of each kind. All versions of the program have to draw the same ones, or
/// a faster one would get further around the creature and into another pose.
const FRAMES: usize = 48;
/// When to stop all the same.
const PATIENCE: Duration = Duration::from_secs(30);
/// How many locks of hair to try.
const LOCKS: usize = 120;

/// How long something took each time it was done, shortest first.
pub struct Times(Vec<Duration>);

impl Times {
    fn new(mut times: Vec<Duration>) -> Self {
        times.sort();
        Self(times)
    }

    /// The time that this share of them stayed within.
    pub fn within(&self, share: f32) -> Duration {
        let last = self.0.len().saturating_sub(1);
        let at = (last as f32 * share).round() as usize;
        self.0.get(at).copied().unwrap_or_default()
    }
}

/// A line of the [`Report`].
pub struct Row {
    pub what: &'static str,
    /// Work on the processor before there is anything to draw.
    pub thinking: Times,
    /// Getting what changed to the graphics card, and how many bytes that was.
    pub sending: Times,
    pub sent: u64,
    /// The card works out anew where there is flesh.
    pub mapping: Times,
    /// The card draws the image.
    pub drawing: Times,
    pub whole: Times,
    /// From a move of the hand until there is an image that shows it. The one before has to
    /// be finished first, and on average half of that is still to do. The screen adds a
    /// little.
    pub behind: Times,
}

pub struct Report {
    pub card: String,
    pub size: [u32; 2],
    /// Getting a finished image from the card to memory, and from there to the card again. The
    /// window needs both for each one, except on a Mac.
    pub copying: [Times; 2],
    /// Until there was something that draws every creature, and then something faster that only
    /// draws what this one has. Much shorter once the driver knows both.
    pub ready: [Duration; 2],
    pub rows: Vec<Row>,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [width, height] = self.size;
        writeln!(f, "{}, {width}x{height} pixels", self.card)?;
        writeln!(
            f,
            "{:<16}{:>9}{:>9}{:>9}{:>9}{:>9}{:>9}{:>6}{:>9}{:>9}",
            "milliseconds",
            "thinking",
            "sending",
            "mapping",
            "drawing",
            "all",
            "worst 5%",
            "fps",
            "lag",
            "kB sent"
        )?;
        for row in &self.rows {
            let ms = |time: Duration| 1000.0 * time.as_secs_f32();
            let both = ms(row.whole.within(0.5));
            writeln!(
                f,
                "{:<16}{:>9.1}{:>9.1}{:>9.1}{:>9.1}{both:>9.1}{:>9.1}{:>6.0}{:>9.1}{:>9.1}",
                row.what,
                ms(row.thinking.within(0.5)),
                ms(row.sending.within(0.5)),
                ms(row.mapping.within(0.5)),
                ms(row.drawing.within(0.5)),
                ms(row.whole.within(0.95)),
                1000.0 / both.max(1e-3),
                ms(row.behind.within(0.5)),
                row.sent as f32 / 1000.0,
            )?;
        }
        let [out, back] = [0, 1].map(|i| 1000.0 * self.copying[i].within(0.5).as_secs_f32());
        writeln!(
            f,
            "Not in there: each image also goes to memory ({out:.1} ms) and to the card again \
             ({back:.1} ms) in a window, except on a Mac."
        )?;
        let [whole, slim] = self.ready.map(|time| time.as_secs_f32());
        writeln!(
            f,
            "The card took {whole:.1} s to get ready, and {slim:.1} s for a faster version that \
             leaves out what this creature does not have. The window makes that one on the side."
        )
    }
}

/// Draws the creature out of sight while it turns, is posed and is sculpted. It ends up
/// changed.
pub fn bench(
    gpu: &Gpu,
    studio: &mut Studio,
    camera: OrbitCamera,
    size: [u32; 2],
) -> Result<Report, Box<dyn Error>> {
    // Or it would time a creature that does not wear its sculpting yet.
    studio.finish_clay();
    studio.finish_tint();
    let start = Instant::now();
    let mut stage = Stage::new(gpu, studio, size)?;
    let whole = start.elapsed();
    // As in the window, where nothing slow keeps the hand waiting.
    studio.hurry();
    // Or it would be drawn without its hair until that is ready.
    let own = studio.all_hair().into_owned();
    if !own.is_empty() {
        stage.renderer.set_hair(gpu, studio, &own);
    }
    let start = Instant::now();
    stage.renderer.slim_down_now(gpu);
    let slim = start.elapsed();
    let frame = Frame {
        camera,
        size,
        samples: 1,
        show_bones: true,
        bone_strength: 1.0,
        lit_bone: None,
        hot_handle: None,
        tool: Tool::Pose,
        // It shows unless someone turns it off.
        ground: Some(Ground::under(studio.flesh())),
        light: Light::following(&camera),
    };
    let mut rows = Vec::new();

    let turned = |i: usize| {
        let mut camera = camera;
        camera.yaw -= i as f32 / FRAMES as f32 * std::f32::consts::TAU;
        let light = Light::following(&camera);
        Frame {
            camera,
            light,
            ..frame
        }
    };
    rows.push(stage.time("turning", studio, |_, i| turned(i))?);
    let smooth = |i| Frame {
        samples: 2,
        ..turned(i)
    };
    rows.push(stage.time("smooth edges", studio, |_, i| smooth(i))?);

    // What hair costs is how much longer this takes than turning without it.
    for (what, strands) in [("20,000 hairs", 20_000), ("100,000 hairs", 100_000)] {
        let locks = Lock::trial(studio.flesh(), LOCKS, strands);
        stage.renderer.set_hair(gpu, studio, &locks);
        rows.push(stage.time(what, studio, |_, i| turned(i))?);
    }
    stage.renderer.set_hair(gpu, studio, &[]);
    if !own.is_empty() {
        rows.push(stage.time("without hair", studio, |_, i| turned(i))?);
        stage.renderer.set_hair(gpu, studio, &own);
    }

    // The joint that is furthest out moves little else, and the one in the middle moves the
    // most.
    let middle = camera.target;
    let away = |i: &usize| studio.handles()[*i].position.distance(middle);
    let mut handles: Vec<usize> = (0..studio.handles().len()).collect();
    handles.sort_by(|a, b| away(a).total_cmp(&away(b)));
    // The one that takes the most others with it.
    let gives = handles.iter().max_by_key(|i| studio.neighbor_count(**i));
    let ends = [
        ("posing a tip", handles.last(), Tool::Pose),
        ("posing a lot", handles.first(), Tool::Pose),
        ("stretching", gives.or(handles.last()), Tool::Stretch),
    ];
    for (what, handle, tool) in ends {
        let Some(handle) = handle else {
            continue;
        };
        let position = studio.handles()[*handle].position;
        let eye = camera.eye();
        let reach = 0.3 * position.distance(middle).max(0.2 * camera.distance);
        studio.grab(*handle, &camera, (position - eye).normalize(), tool);
        let row = stage.time(what, studio, |studio, i| {
            let angle = i as f32 * 0.1;
            let [right, up, _] = camera.axes();
            let to = position + (right * angle.sin() + up * (1.0 - angle.cos())) * reach;
            studio.pull(eye, (to - eye).normalize(), Follow::Limb);
            studio.wobble(1.0 / 60.0);
            studio.press_flat();
            frame
        })?;
        rows.push(row);
        studio.drop_joint();
        // The next one starts from the same creature.
        studio.undo();
        studio.finish_clay();
        stage.renderer.load(gpu, studio);
    }

    if let Some(at) = skin_near_middle(studio, &camera) {
        let sculpting = Frame {
            tool: Tool::Sculpt,
            ..frame
        };
        let ray = |i: usize| {
            let angle = i as f32 * 0.15;
            camera.ray(
                at[0] + 0.02 * angle.cos() - 0.02,
                at[1] + 0.02 * angle.sin(),
            )
        };
        if studio.sculpt_press(&camera, ray(0), false, false) {
            let row = stage.time("sculpting", studio, |studio, i| {
                studio.sculpt_drag(camera.eye(), ray(i));
                sculpting
            })?;
            rows.push(row);
            studio.sculpt_release();
        }
    }
    let info = gpu.adapter.get_info();
    Ok(Report {
        card: format!("{} ({})", info.name, info.backend),
        size,
        copying: copying(gpu, size)?,
        ready: [whole, slim],
        rows,
    })
}

/// Goes closer until nearly all of the image is creature.
pub(crate) fn fill(studio: &Studio, camera: &mut OrbitCamera) {
    let hit = |camera: &OrbitCamera, x: f32, y: f32| {
        studio.flesh().raycast(camera.eye(), camera.ray(x, y))
    };
    let Some(at) = skin_near_middle(studio, camera).and_then(|[x, y]| hit(camera, x, y)) else {
        return;
    };
    camera.target = at;
    for _ in 0..16 {
        let spots = (-4..=4).flat_map(|y| (-4..=4).map(move |x| [x, y].map(|n| n as f32 / 9.0)));
        // Images are wider than high.
        let empty = spots.filter(|[x, y]| hit(camera, 1.6 * x, *y).is_none());
        if empty.count() <= 8 {
            break;
        }
        camera.zoom(0.2);
    }
}

/// Times what a window that takes images from memory does with each finished one.
fn copying(gpu: &Gpu, [width, height]: [u32; 2]) -> Result<[Times; 2], Box<dyn Error>> {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let image = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("copied"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let row = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(row),
        rows_per_image: None,
    };
    let [mut out, mut back] = [const { Vec::new() }; 2];
    for _ in 0..FRAMES / 2 {
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        let start = Instant::now();
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("copy"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let to = wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout,
        };
        encoder.copy_texture_to_buffer(image.as_image_copy(), to, size);
        gpu.queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        let pixels = buffer.get_mapped_range(..)?.to_vec();
        out.push(start.elapsed());
        let start = Instant::now();
        gpu.queue
            .write_texture(image.as_image_copy(), &pixels, layout, size);
        gpu.queue.submit([]);
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        back.push(start.elapsed());
    }
    Ok([Times::new(out), Times::new(back)])
}

/// Where in the image there is skin, as close to the middle as can be.
fn skin_near_middle(studio: &Studio, camera: &OrbitCamera) -> Option<[f32; 2]> {
    let mut spots: Vec<[f32; 2]> = (-10..=10)
        .flat_map(|y| (-10..=10).map(move |x| [x, y].map(|n| n as f32 * 0.04)))
        .collect();
    spots.sort_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
    let is_skin = |hit: Vec3| !studio.flesh().is_hard_at(hit);
    spots.into_iter().find(|[x, y]| {
        let hit = studio.flesh().raycast(camera.eye(), camera.ray(*x, *y));
        hit.is_some_and(is_skin)
    })
}

struct Stage<'a> {
    gpu: &'a Gpu,
    renderer: Renderer,
    target: wgpu::TextureView,
}

impl<'a> Stage<'a> {
    fn new(gpu: &'a Gpu, studio: &Studio, size: [u32; 2]) -> Result<Self, Box<dyn Error>> {
        const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
        let limit = gpu.device.limits().max_texture_dimension_2d;
        if size.iter().any(|side| *side == 0 || *side > limit) {
            return Err(format!("image sides must be between 1 and {limit} pixels").into());
        }
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bench"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Ok(Self {
            gpu,
            renderer: Renderer::new(gpu, FORMAT, studio),
            target: texture.create_view(&Default::default()),
        })
    }

    /// Changes the creature with `step` and draws it, over and over.
    fn time(
        &mut self,
        what: &'static str,
        studio: &mut Studio,
        mut step: impl FnMut(&mut Studio, usize) -> Frame,
    ) -> Result<Row, Box<dyn Error>> {
        let changes = what.starts_with("posing") || what == "stretching" || what == "sculpting";
        let [
            mut thinking,
            mut sending,
            mut mapping,
            mut drawing,
            mut whole,
        ] = [const { Vec::new() }; 5];
        let mut sent = Vec::new();
        let mut started = Instant::now();
        for i in 0..FRAMES {
            let start = Instant::now();
            let frame = step(studio, i);
            let thought = Instant::now();
            let before = sent_so_far();
            let programs = self.renderer.programs();
            if changes {
                self.renderer.load(self.gpu, studio);
            }
            let loaded = Instant::now();
            let is_slimmer = self.renderer.slim_down_now(self.gpu);
            let waited = self.renderer.settle(self.gpu);
            let waited = if changes { waited } else { Duration::ZERO };
            let mapped = Instant::now();
            self.renderer.draw(self.gpu, &self.target, &frame);
            self.gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
            if self.gpu.is_lost() {
                return Err(LOST.into());
            }
            // The first one also gets everything ready, and so does the first that is pressed by
            // the floor. The window does that on the side.
            if i == 0 || is_slimmer || self.renderer.programs() != programs {
                started += start.elapsed();
            } else {
                thinking.push(thought - start);
                sending.push((loaded - thought).saturating_sub(waited));
                mapping.push(mapped - loaded + waited);
                drawing.push(mapped.elapsed());
                sent.push(sent_so_far() - before);
                whole.push(start.elapsed());
                if started.elapsed() > PATIENCE {
                    break;
                }
            }
        }
        let behind = whole.windows(2).map(|two| two[0] / 2 + two[1]);
        let behind = behind.collect();
        Ok(Row {
            what,
            behind: Times::new(behind),
            thinking: Times::new(thinking),
            sending: Times::new(sending),
            sent: {
                sent.sort();
                sent.get(sent.len() / 2).copied().unwrap_or(0)
            },
            mapping: Times::new(mapping),
            drawing: Times::new(drawing),
            whole: Times::new(whole),
        })
    }
}
