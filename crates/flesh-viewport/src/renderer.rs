use std::{
    borrow::Cow,
    cell::Cell,
    collections::HashMap,
    error::Error,
    ops::Range,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use bytemuck::{Pod, Zeroable};
use flesh_kernel::{
    Bow, Contour, CrossSection, Detail, Field, Fold, HeadMap, Hold, Mask, Part, Rises, ScarRelief,
    Shades, Stuff, Vec3, quantized,
};
use wgpu::util::DeviceExt;

use crate::{
    Change, ClayBuffer, Ground, Light, Lock, Markers, OrbitCamera, Pace, SpaceMap, Studio, Tool,
    change::Shape,
    drift::{self, MovedSkin},
    hair::{self, HairLayer},
    hide::hide_words,
    later::Later,
    overlay::{self, Overlay},
    slim::{Lacks, Slims, Version},
    strips::{Piece, Strips},
    tint::TintLayer,
};

/// WGSL that evaluates a [`Field`] and its scars. Expects [`Segment`]s at group 0,
/// binding 0, the two halves of [`ScarBuffers`] at bindings 2 and 3, and those of
/// [`PlateBuffers`] at bindings 5 and 6, [`web_buffer`] at binding 7, [`head_buffer`] at binding 9, [`ClayBuffer`]
/// at binding 8, a [`SpaceMap`] of all that at binding 10, and [`hide_buffer`] at binding 16.
pub const FIELD_SHADER: &str = concat!(
    include_str!("shaders/map.wgsl"),
    include_str!("shaders/field.wgsl")
);

/// What a version of the shader can do. On a card, code costs time even where it finds nothing to
/// do, so what few creatures need is left out until one does. Each is a `const` in `field.wgsl`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Abilities {
    /// Presses flesh flat on the floor.
    pub presses: bool,
    /// Bends skin as one piece.
    pub bends: bool,
    /// Lets the samples of a pixel share their steps, for pictures in files. A few slow rays in
    /// one pixel would keep a card busy for too long. The window has few samples, and this would
    /// slow it down.
    pub shares_steps: bool,
    /// Lights smooth skin by the flesh too, and not by samples of it. That is slow, and shows
    /// what the quick way gets wrong.
    pub asks_flesh: bool,
    /// What it leaves out.
    pub lacks: Lacks,
    /// Gives rays so few steps that many run out, to see what becomes of those.
    pub runs_out: bool,
}

impl Abilities {
    /// [`FIELD_SHADER`], which can do everything, with only these.
    pub fn shader(self) -> String {
        let switches = [
            ("PRESSES", self.presses),
            ("CAN_BEND", self.bends),
            ("SHARES_STEPS", self.shares_steps),
            ("ASKS_FLESH", self.asks_flesh),
        ];
        let lacks = self.lacks.switches();
        let has = lacks.map(|(name, lacks)| (name, !lacks));
        switches
            .into_iter()
            .chain(has)
            .fold(FIELD_SHADER.to_owned(), |shader, (name, is_on)| {
                let all = format!("const {name}: bool = true;");
                debug_assert!(shader.contains(&all), "{name} is no switch");
                shader.replace(&all, &format!("const {name}: bool = {is_on};"))
            })
            .replace(
                "const MOST_STEPS = 60000u;",
                match self.runs_out {
                    true => "const MOST_STEPS = 80u;",
                    false => "const MOST_STEPS = 60000u;",
                },
            )
    }

    /// Those that it takes to draw this.
    pub fn for_flesh(field: &Field) -> Self {
        Self {
            presses: field.press().is_some(),
            bends: field.one_skin().is_some(),
            ..Self::default()
        }
    }

    /// Those that are in both.
    pub fn within(self, most: Self) -> Self {
        Self {
            presses: self.presses && most.presses,
            bends: self.bends && most.bends,
            shares_steps: self.shares_steps && most.shares_steps,
            // Those that leave something out are picked apart from this.
            lacks: Lacks::default(),
            runs_out: self.runs_out && most.runs_out,
            asks_flesh: self.asks_flesh && most.asks_flesh,
        }
    }
}

const VIEWPORT_SHADER: &str = include_str!("shaders/viewport.wgsl");

/// A graphics device and its queue. A clone is the same device.
#[derive(Clone)]
pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    is_lost: Arc<AtomicBool>,
    /// How many images are under way.
    images: Arc<AtomicUsize>,
    /// How many microseconds anything waited for the card so far.
    waited: Arc<AtomicU64>,
    /// Whether the rest of the screen is drawn by the same chip that has little to spare. macOS
    /// drops what takes long there, and before long everything after it.
    is_shared: bool,
    receipts: Arc<Receipts>,
}

/// Tells whether the card has really done something. Metal drops work that takes too long, and
/// wgpu takes that for done.
struct Receipts {
    /// The numbers from 1 on.
    numbers: wgpu::Buffer,
    /// The number of the last work that was done.
    last: wgpu::Buffer,
    next: AtomicU32,
    /// Held from asking for a receipt until it was read. The buffer cannot be written while
    /// another thread reads it.
    turn: Mutex<()>,
}

impl Receipts {
    const COUNT: u32 = 256;

    fn new(device: &wgpu::Device) -> Self {
        let numbers: Vec<u32> = (1..=Self::COUNT).collect();
        Self {
            numbers: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("numbers"),
                contents: bytemuck::cast_slice(&numbers),
                usage: wgpu::BufferUsages::COPY_SRC,
            }),
            last: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("receipt"),
                size: 4,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            next: AtomicU32::new(0),
            turn: Mutex::new(()),
        }
    }

    /// Asks for a receipt at the end of this work, and returns its number.
    fn ask(&self, encoder: &mut wgpu::CommandEncoder) -> u32 {
        let next = self.next.fetch_add(1, Ordering::Relaxed) % Self::COUNT;
        encoder.copy_buffer_to_buffer(&self.numbers, 4 * u64::from(next), &self.last, 0, 4);
        next + 1
    }

    /// Waits for everything that was submitted, and returns the number of the last receipt.
    fn read(&self, device: &wgpu::Device) -> Option<u32> {
        let has_come = Arc::new(AtomicBool::new(false));
        let came = has_come.clone();
        self.last.map_async(wgpu::MapMode::Read, .., move |result| {
            came.store(result.is_ok(), Ordering::Release);
        });
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        if !has_come.load(Ordering::Acquire) {
            return None;
        }
        let number = bytemuck::pod_read_unaligned(&self.last.get_mapped_range(..).ok()?);
        self.last.unmap();
        Some(number)
    }
}

/// What to tell the artist when nothing else helps.
pub const LOST: &str = "the graphics card gave up, and has been started again";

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
        // Sculpting takes as much room as there is.
        let most = adapter.limits();
        let limits = wgpu::Limits {
            max_storage_buffers_per_shader_stage: most.max_storage_buffers_per_shader_stage.min(16),
            max_storage_buffer_binding_size: most.max_storage_buffer_binding_size,
            max_buffer_size: most.max_buffer_size,
            ..wgpu::Limits::default()
        };
        let limits = limits.using_resolution(most);
        // To write the distances of a [`SpaceMap`] as small numbers.
        let small = adapter.get_texture_format_features(wgpu::TextureFormat::R16Float);
        let mut features = wgpu::Features::empty();
        if small
            .allowed_usages
            .contains(wgpu::TextureUsages::STORAGE_BINDING)
        {
            features =
                adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        }
        // For a [`Pace`].
        features |= adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_features: features,
                required_limits: limits,
                ..Default::default()
            }))?;
        let is_lost = Arc::new(AtomicBool::new(false));
        let lost = is_lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            // Closing the program counts as well.
            if reason != wgpu::DeviceLostReason::Destroyed {
                eprintln!("flesh-carver: the graphics card gave up: {message}");
            }
            lost.store(true, Ordering::Release);
        });
        let lost = is_lost.clone();
        device.on_uncaptured_error(Arc::new(move |error| {
            // Whatever is asked of a card that is gone fails, and that is dealt with elsewhere.
            // Anything else is a mistake of ours.
            let is_gone = lost.load(Ordering::Acquire) || error.to_string().contains("is lost");
            assert!(is_gone, "wgpu error: {error}");
            lost.store(true, Ordering::Release);
        }));
        let info = adapter.get_info();
        let is_shared = info.backend == wgpu::Backend::Metal
            || info.device_type == wgpu::DeviceType::IntegratedGpu;
        let receipts = Arc::new(Receipts::new(&device));
        Ok(Self {
            adapter,
            device,
            queue,
            is_lost,
            images: Arc::default(),
            waited: Arc::default(),
            is_shared,
            receipts,
        })
    }

    pub(crate) fn is_shared(&self) -> bool {
        self.is_shared
    }

    /// Has the card do this, and waits until it is done. If it was dropped, the card counts as
    /// lost: whatever this was to draw is missing, and macOS soon drops everything else too.
    pub(crate) fn run(&self, mut encoder: wgpu::CommandEncoder) {
        let turn = self.receipts.turn.lock();
        let turn = turn.unwrap_or_else(PoisonError::into_inner);
        let number = self.receipts.ask(&mut encoder);
        self.queue.submit([encoder.finish()]);
        let done = self.receipts.read(&self.device);
        drop(turn);
        if done != Some(number) && !self.is_lost.swap(true, Ordering::AcqRel) {
            eprintln!("flesh-carver: the graphics card dropped a piece of work");
        }
    }

    /// Whether the card is still at the last image that nobody waited for. Until it is done,
    /// leave the creature as it is: whatever the hand does by then goes into the next one. Any
    /// more images would only queue up, and go on moving long after the hand has stopped.
    pub fn is_busy(&self) -> bool {
        self.images_ahead() > 0
    }

    /// How many images the card still has to draw or is at.
    pub fn images_ahead(&self) -> usize {
        let is_there = self.device.poll(wgpu::PollType::Poll).is_ok();
        match is_there && !self.is_lost() {
            true => self.images.load(Ordering::Acquire),
            false => 0,
        }
    }

    /// Waits until the card is done with everything.
    pub(crate) fn wait(&self) {
        let start = Instant::now();
        // This only fails if the card is lost, which `is_lost` tells.
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        self.count_wait(start.elapsed());
    }

    pub(crate) fn count_wait(&self, time: Duration) {
        let time = u64::try_from(time.as_micros()).unwrap_or(u64::MAX);
        self.waited.fetch_add(time, Ordering::Relaxed);
    }

    /// How long this program has waited for the card so far, all in all.
    pub fn waited(&self) -> Duration {
        Duration::from_micros(self.waited.load(Ordering::Relaxed))
    }

    /// Whether the graphics card has given up. Everything on it is gone then, and only opening
    /// it again helps. Images come out empty until then.
    pub fn is_lost(&self) -> bool {
        self.is_lost.load(Ordering::Acquire)
    }
}

/// One [`Part`], laid out for `Segment` in `field.wgsl`. A bone's own detail is
/// not drawn yet, so it is left behind here.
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
    bend: [f32; 2],
    section0: [f32; 3],
    is_muscle: u32,
    section1: [f32; 3],
    swell: f32,
    center: [f32; 3],
    reach: f32,
    fold_center: [f32; 3],
    fold_radius: f32,
    fold_normal: [f32; 3],
    fold_height: f32,
    fold_width: f32,
    fold_slope: f32,
    group: u32,
    is_contact: u32,
    fold_along: [f32; 3],
    rise: f32,
    span: [f32; 2],
    strand: u32,
    is_bowed: u32,
    /// Sideways and to the front at the start, and then at the end.
    bow: [f32; 4],
    twist: [f32; 2],
    /// Which of the shaped bones this is, counting from 1. 0 for a bone without a shape.
    contour: u32,
    is_secondary: u32,
    seam: f32,
    /// Which part it is, because one can be in many groups.
    part: u32,
    /// How far its flesh is wrung about it at each end.
    wring: [f32; 2],
    /// How much the distance to it changes at most per unit travelled.
    steep: f32,
    pad: [f32; 3],
}

impl Segment {
    /// Every part of a field, in blend order, group by group, and then the places where
    /// parts touch. Where the skin bends as one piece, the bones at rest come after all that.
    pub fn all(field: &Field) -> Vec<Self> {
        let mut segments = Self::of(field, 0);
        segments.extend(Self::resting(field));
        segments
    }

    /// How many there are of a field, without its bones at rest.
    pub fn count(field: &Field) -> usize {
        field.groups().iter().flatten().count() + field.contacts().len()
    }

    /// The bones at rest of skin that bends as one piece.
    pub(crate) fn resting(field: &Field) -> Vec<Self> {
        let Some(skin) = field.one_skin() else {
            return Vec::new();
        };
        let shaped = field.parts().iter();
        let shaped = shaped.filter(|part| part.posed.shape().is_some()).count();
        let resting = Self::of(skin.rest(), shaped as u32).into_iter();
        // Only the bones as they are now are to be seen.
        let hidden = resting.map(|resting| Self {
            is_muscle: 1,
            ..resting
        });
        hidden.collect()
    }

    /// `contours` is how many shaped bones there are before these.
    pub(crate) fn of(field: &Field, mut contours: u32) -> Vec<Self> {
        let rises = rises(field).parts;
        let mut folds = field.folds().to_vec();
        let mut has_bone = vec![false; field.parts().len()];
        let contours = field.parts().iter().map(|part| {
            let is_shaped = part.posed.shape().is_some();
            contours += u32::from(is_shaped);
            if is_shaped { contours } else { 0 }
        });
        let contours: Vec<_> = contours.collect();
        let apart = field.slopes_apart();
        let steep = |part: usize| apart.map_or(field.flesh_slope(), |(slopes, _)| slopes[part]);
        let mut segments = Vec::new();
        for (group, members) in (0..).zip(field.groups()) {
            for member in members {
                let part = &field.parts()[member.part];
                // A part that is in several groups has its bone and its fold once.
                let mut segment = Self::new(part, folds[member.part].take());
                segment.group = group;
                segment.part = member.part as u32;
                segment.steep = steep(member.part);
                segment.rise = rises[member.part];
                segment.span = member.span;
                segment.strand = field.strands()[member.part];
                segment.contour = contours[member.part];
                let is_repeat = std::mem::replace(&mut has_bone[member.part], true);
                segment.is_muscle |= u32::from(is_repeat);
                segments.push(segment);
            }
        }
        segments.extend(field.contacts().iter().map(|contact| Self {
            is_muscle: 1,
            is_contact: 1,
            // It lies between two parts, and which ones is not known here.
            rise: rises.iter().copied().fold(0.0, f32::max),
            ..Self::new(&field.parts()[0], Some(*contact))
        }));
        segments
    }

    /// One that is not there.
    pub(crate) fn nothing() -> Self {
        Self {
            is_muscle: 1,
            is_contact: 1,
            ..Self::zeroed()
        }
    }

    pub(crate) fn in_group(self, group: u32) -> Self {
        Self { group, ..self }
    }

    pub(crate) fn contour(&self) -> u32 {
        self.contour
    }

    fn new(part: &Part, fold: Option<Fold>) -> Self {
        let slope = fold.map_or(0.0, |fold| fold.slope());
        let fold = fold.unwrap_or(Fold {
            center: Vec3::ZERO,
            along: Vec3::ZERO,
            radius: 0.0,
            normal: Vec3::ZERO,
            height: 0.0,
            width: 1.0,
        });
        let capsule = &part.posed;
        let bow = capsule.bow();
        let is_bowed = bow != Bow::default();
        // A bone that is shaped is not bowed, so its miter goes in the same place.
        let miter = capsule.miter();
        let (slopes, twist) = if is_bowed {
            (bow.slopes, bow.twist)
        } else {
            (miter.slopes, [miter.tip, 0.0])
        };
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
            bend: capsule.bend(),
            section0,
            is_muscle: part.is_muscle.into(),
            section1,
            swell: capsule.swell(),
            center: center.into(),
            reach,
            fold_center: fold.center.into(),
            fold_radius: fold.radius,
            fold_normal: fold.normal.into(),
            fold_height: fold.height,
            fold_width: fold.width,
            fold_slope: slope,
            group: 0,
            is_contact: 0,
            fold_along: fold.along.into(),
            rise: 0.0,
            span: [0.0, 1.0],
            strand: 0,
            is_bowed: is_bowed.into(),
            bow: [slopes[0].x, slopes[0].y, slopes[1].x, slopes[1].y],
            twist,
            contour: 0,
            is_secondary: part.is_secondary.into(),
            seam: part.seam(),
            part: 0,
            steep: 1.0,
            pad: [0.0; 3],
            wring: capsule.wring(),
        }
    }
}

/// How far clay can stand out from each part and each plate, at least.
fn rises(field: &Field) -> Rises {
    let none = || Rises {
        parts: vec![0.0; field.parts().len()],
        plates: vec![0.0; field.plates().len()],
        others: 0.0,
    };
    let mut rises = field.coat().map_or_else(none, |coat| coat.rises(field));
    for (rise, clay) in rises.plates.iter_mut().zip(field.shells()) {
        // That on the plate itself.
        *rise = rise.max(clay.as_ref().map_or(0.0, |clay| clay.reach()));
    }
    for rise in rises.parts.iter_mut().chain(&mut rises.plates) {
        *rise = quantized(*rise);
    }
    rises
}

/// `ScarChunk` in `field.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Chunk {
    center: [f32; 3],
    radius: f32,
    first: u32,
    links: u32,
    on_plate: u32,
    pad: u32,
}

/// A [`ScarRelief`], laid out for the shader.
pub struct ScarBuffers {
    pub chunks: wgpu::Buffer,
    pub points: wgpu::Buffer,
}

impl ScarBuffers {
    pub fn new(device: &wgpu::Device, relief: &ScarRelief) -> Self {
        Self::of(
            &mut |label, contents| storage(device, label, contents),
            relief,
        )
    }

    fn of(make: Make, relief: &ScarRelief) -> Self {
        let mut chunks: Vec<Chunk> = relief
            .chunks()
            .iter()
            .map(|chunk| Chunk {
                center: chunk.center.into(),
                radius: chunk.radius,
                first: chunk.first,
                links: chunk.links,
                on_plate: chunk.on_plate.into(),
                pad: 0,
            })
            .collect();
        let mut points: Vec<[f32; 4]> = relief
            .points()
            .iter()
            .map(|point| point.position.extend(point.width).into())
            .collect();
        // Buffers cannot be empty. The shader takes a single point for no scars.
        if chunks.is_empty() {
            chunks.push(Chunk::zeroed());
            points.push([0.0; 4]);
        }
        Self {
            chunks: make("scar chunks", bytemuck::cast_slice(&chunks)),
            points: make("scar points", bytemuck::cast_slice(&points)),
        }
    }
}

/// `Plate` in `field.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct PlateShape {
    center: [f32; 3],
    radius: f32,
    origin: [f32; 3],
    thickness: f32,
    side: [f32; 3],
    peel: f32,
    along: [f32; 3],
    softness: f32,
    front: [f32; 3],
    stray: f32,
    first: u32,
    count: u32,
    slope: f32,
    torn: f32,
    dome: [f32; 3],
    is_rod: u32,
    rise: f32,
    narrow: f32,
    hollow: f32,
    shine: f32,
    color: [f32; 3],
    bulge: f32,
    collar: f32,
    ridge: f32,
    rings: f32,
    fade: f32,
    tip_color: [f32; 3],
    mottle: f32,
}

impl PlateShape {
    /// Where its corners are.
    pub fn corners(&self) -> Range<usize> {
        self.first as usize..(self.first + self.count) as usize
    }

    /// The same but for that, and for its colors.
    pub fn is_like(&self, other: &Self) -> bool {
        let own = Self {
            first: self.first,
            color: self.color,
            tip_color: self.tip_color,
            ..*other
        };
        bytemuck::bytes_of(self) == bytemuck::bytes_of(&own)
    }
}

/// The plates of a [`Field`], laid out for the shader.
pub struct PlateBuffers {
    pub plates: wgpu::Buffer,
    pub corners: wgpu::Buffer,
}

impl PlateBuffers {
    pub fn new(device: &wgpu::Device, field: &Field) -> Self {
        let (plates, corners) = plate_shapes(field);
        Self::of(
            &mut |label, contents| storage(device, label, contents),
            &plates,
            &corners,
        )
    }

    fn of(make: Make, plates: &[PlateShape], corners: &[[f32; 4]]) -> Self {
        // Buffers cannot be empty. The shader takes a single corner for no plates.
        let none = [PlateShape::zeroed()];
        let is_empty = plates.is_empty();
        let plates = if is_empty { &none } else { plates };
        let corners = if is_empty { &[[0.0; 4]] } else { corners };
        Self {
            plates: make("plates", bytemuck::cast_slice(plates)),
            corners: make("plate corners", bytemuck::cast_slice(corners)),
        }
    }
}

pub(crate) fn plate_shapes(field: &Field) -> (Vec<PlateShape>, Vec<[f32; 4]>) {
    let posed = field.plates();
    let rises = rises(field).plates;
    let mut plates = Vec::with_capacity(posed.len());
    let mut corners: Vec<[f32; 4]> = Vec::new();
    for (plate, rise) in posed.iter().zip(rises) {
        plates.push(PlateShape {
            center: plate.center.into(),
            radius: plate.radius,
            origin: plate.origin.into(),
            thickness: plate.thickness,
            side: (plate.turn * Vec3::X).into(),
            peel: plate.peel,
            along: (plate.turn * Vec3::Y).into(),
            softness: plate.softness,
            front: (plate.turn * Vec3::Z).into(),
            stray: plate.stray(),
            first: corners.len() as u32,
            count: plate.path.len() as u32,
            slope: plate.slope(),
            torn: plate.torn,
            dome: plate.dome,
            is_rod: u32::from(plate.is_rod) + u32::from(plate.is_limb),
            rise,
            narrow: plate.narrow,
            hollow: plate.hollow,
            shine: plate.shine,
            color: plate.light(field.shades()).into(),
            bulge: plate.bulge,
            collar: plate.collar,
            ridge: plate.ridge,
            rings: plate.rings,
            fade: plate.fade,
            tip_color: plate.tip_light(field.shades()).into(),
            mottle: plate.mottle,
        });
        let start = corners.len();
        let points = plate.path.iter();
        corners.extend(points.map(|p| <[f32; 4]>::from(p.extend(0.0))));
        if plate.is_rod {
            for (i, corner) in corners[start..].iter_mut().enumerate() {
                corner[3] = plate.radius_at(i);
            }
        } else {
            for (i, next) in plate.links() {
                corners[start + i][3] = next as f32;
            }
        }
    }
    (plates, corners)
}

/// `Web` in `field.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct WebShape {
    a0: [f32; 3],
    thick0: f32,
    a1: [f32; 3],
    thick1: f32,
    b0: [f32; 3],
    pleat0: f32,
    b1: [f32; 3],
    pleat1: f32,
    center: [f32; 3],
    radius: f32,
    bones: [u32; 4],
    hang: f32,
    steep: f32,
    softness: f32,
    pad: f32,
}

impl WebShape {
    /// Where it changes the flesh.
    pub fn reach(&self) -> (Vec3, f32) {
        let radius = self.radius + 2.0 * self.steep * self.softness;
        (self.center.into(), radius)
    }
}

/// The skin between the bones of a [`Field`], laid out for the shader next to
/// [`Segment::all`] of the same field.
pub fn web_buffer(device: &wgpu::Device, field: &Field) -> wgpu::Buffer {
    let members: Vec<usize> = field.groups().iter().flatten().map(|m| m.part).collect();
    let webs = web_shapes(field, |part| {
        members.iter().position(|there| *there == part)
    });
    storage(device, "webs", bytemuck::cast_slice(&webs))
}

/// The same, where `segment` tells which one is that of a part.
pub(crate) fn web_shapes(field: &Field, segment: impl Fn(usize) -> Option<usize>) -> Vec<WebShape> {
    let webs = field.webs().iter().filter_map(|web| {
        let panel = &web.panel;
        let [a0, a1, b0, b1] = panel.corners.map(<[f32; 3]>::from);
        let mut bones = [0; 4];
        for (bone, part) in bones.iter_mut().zip(web.bones) {
            *bone = segment(part)? as u32;
        }
        Some(WebShape {
            a0,
            thick0: panel.thick[0],
            a1,
            thick1: panel.thick[1],
            b0,
            pleat0: panel.pleat[0],
            b1,
            pleat1: panel.pleat[1],
            center: panel.center.into(),
            radius: panel.radius,
            bones,
            hang: panel.hang,
            steep: panel.steep,
            softness: web.softness,
            pad: 0.0,
        })
    });
    let mut webs: Vec<_> = webs.collect();
    // Buffers cannot be empty.
    if webs.is_empty() {
        webs.push(WebShape {
            radius: -1e9,
            steep: 1.0,
            ..WebShape::zeroed()
        });
    }
    webs
}

/// The same as `HOLD_SIZE`.
pub(crate) const HOLD_NUMBERS: usize = 31;
/// The same as `CROOK_SIZE`, and how many of those there is room for with each hold.
pub(crate) const CROOK: usize = 8;
pub(crate) const CROOKS: usize = 2;
/// The hair that shows, in the clay where nobody colored it.
fn hair_in_clay(studio: &Studio) -> Cow<'_, [Lock]> {
    let mut locks = studio.seen_hair();
    let clay = studio.shades();
    if *clay != Shades::STANDARD {
        let locks = locks.to_mut();
        locks.iter_mut().for_each(|lock| lock.wear_clay(clay));
    }
    locks
}

/// How many numbers a skin takes in the shader: its rows, its spokes and the grid.
fn map_size(map: &HeadMap) -> usize {
    map.radii().len() + 2
}

/// The same as `HEAD_START`, `HEAD_SIZE`, `EYE_SIZE` and `TUG_SIZE` in `field.wgsl`.
pub(crate) const HEADS_START: usize = 9;
pub(crate) const HEAD_NUMBERS: usize = 76;
pub(crate) const EYE_NUMBERS: usize = 167;
/// Those of a head and of an eye that only say what it looks like: colors, and whether an eye is
/// clay.
pub(crate) const HEAD_COLORS: [Range<usize>; 2] = [53..56, 57..60];
pub(crate) const EYE_COLORS: Range<usize> = 26..33;
/// Added to the shape of the pupil of an eye that nobody painted. The same as in viewport.wgsl.
const EYE_OF_CLAY: f32 = 4.0;
pub(crate) const TUG_NUMBERS: usize = 9;

/// The heads and eyes of a [`Field`], laid out for the shader.
pub fn head_buffer(device: &wgpu::Device, field: &Field) -> wgpu::Buffer {
    storage(
        device,
        "heads",
        bytemuck::cast_slice(&head_numbers(field, Segment::count(field))),
    )
}

/// `segments` is how many of them there are for the body as it is now.
pub(crate) fn head_numbers(field: &Field, segments: usize) -> Vec<f32> {
    const SIZE: usize = HEAD_NUMBERS;
    let clay = field.shades();
    let heads = field.heads();
    const TOOTH: usize = 12;
    const EYE: usize = EYE_NUMBERS;
    const START: usize = HEADS_START;
    let skin = field.one_skin();
    // Those that bend with the skin are there once more, at rest.
    let resting = skin.map_or(&[][..], |skin| skin.rest().heads());
    let own = heads.len();
    let heads: Vec<_> = heads.iter().chain(resting).collect();
    const TUG: usize = TUG_NUMBERS;
    let maps = START + heads.len() * SIZE;
    let mut map = maps;
    let mut teeth = maps + heads.iter().map(|head| map_size(&head.map)).sum::<usize>();
    let eyes = teeth + heads.iter().map(|head| head.teeth.len()).sum::<usize>() * TOOTH;
    let tugs = eyes + field.eyes().len() * EYE;
    let contours = tugs + field.tugs().len() * TUG;
    let counts = [
        own,
        field.eyes().len(),
        eyes,
        contours,
        field.tugs().len(),
        tugs,
    ];
    let mut numbers = counts.map(|count| count as f32).to_vec();
    let slopes = field.eyes().iter().map(|eye| eye.slope());
    numbers.push(slopes.fold(0.0, f32::max));
    numbers.extend([0.0, segments as f32]);
    for (i, head) in heads.iter().enumerate() {
        let place = head.posed;
        numbers.extend(place.origin.to_array());
        numbers.push(place.length);
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            numbers.extend((place.turn * axis).to_array());
        }
        numbers.extend([
            head.softness * place.length,
            head.slope(),
            head.reach() * place.length,
        ]);
        numbers.extend(head.map.ends());
        numbers.push(map as f32);
        map += map_size(&head.map);
        if let Some(mouth) = head.mouth {
            numbers.extend([1.0, mouth.line, mouth.corner, mouth.open, mouth.smile]);
            numbers.extend([teeth, head.teeth.len()].map(|n| n as f32));
            numbers.extend([head.overbite(), head.rest_open]);
            numbers.extend([mouth.hinge.x, mouth.hinge.y]);
            numbers.extend([mouth.steepness(), mouth.bends as f32]);
            numbers.extend(mouth.lips);
            numbers.push(mouth.tongue);
            numbers.extend(clay.worn(Stuff::Mouth, mouth.color).to_array());
            numbers.push(head.lip() / place.length);
            numbers.extend(clay.worn(Stuff::Tooth, mouth.ivory).to_array());
            numbers.extend([mouth.cheeks, mouth.throat, mouth.round_corners]);
            numbers.push(mouth.gums);
            numbers.extend(mouth.arch);
            numbers.push(mouth.ridges);
            numbers.push(mouth.gullet_wide);
            numbers.extend(mouth.gullet_ends().map(|end| end.to_array()).concat());
            numbers.extend([mouth.folds, mouth.fold_edge(), mouth.sockets]);
            teeth += head.teeth.len() * TOOTH;
        }
        numbers.resize(START + (i + 1) * SIZE, 0.0);
    }
    for head in &heads {
        let radii = head.map.radii();
        let spokes = head.map.spokes();
        numbers.extend([radii.len() / spokes, spokes].map(|n| n as f32));
        numbers.extend(radii);
    }
    for tooth in heads.iter().flat_map(|head| &head.teeth) {
        numbers.extend(tooth.root.to_array());
        numbers.push(tooth.radius);
        numbers.extend(tooth.tip.to_array());
        numbers.push(f32::from(tooth.is_lower) + 2.0 * f32::from(tooth.is_outside));
        numbers.extend((tooth.thin * tooth.flat).to_array());
        numbers.push(tooth.blunt);
    }
    for (i, eye) in field.eyes().iter().enumerate() {
        numbers.extend(eye.center.to_array());
        numbers.push(eye.size);
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            numbers.extend((eye.turn * axis).to_array());
        }
        numbers.push(if eye.has_ball { 1.0 } else { 0.0 });
        numbers.push(eye.floor);
        numbers.push(eye.lids.len() as f32);
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            numbers.extend((eye.gaze * axis).to_array());
        }
        let (colors, is_clay) = eye.colors(clay);
        let pupil = eye.pupil as u32 as f32 + if is_clay { EYE_OF_CLAY } else { 0.0 };
        numbers.extend([eye.cornea(), pupil]);
        numbers.extend(colors.into_iter().flat_map(|color| color.to_array()));
        numbers.extend(eye.rim);
        for lid in &eye.lids {
            numbers.extend([lid.way.x, lid.way.y, lid.open, lid.shut]);
        }
        numbers.resize(eyes + (i + 1) * EYE - 54, 0.0);
        numbers.extend([eye.least, eye.skin]);
        numbers.extend(eye.lift);
        let is_round = if eye.is_round { 1.0 } else { 0.0 };
        numbers.extend([eye.most_lift, eye.mean_lift, is_round, eye.back]);
    }
    for tug in field.tugs() {
        numbers.extend(tug.center.to_array());
        numbers.push(tug.reach);
        numbers.extend(tug.pull.to_array());
        let lip = tug
            .lip
            .map_or(0, |lip| 1 + 2 * lip.head + usize::from(lip.is_lower));
        numbers.push(lip as f32);
        numbers.push(field.strain_of(tug));
    }
    // For each shaped bone, where its contour starts and which piece of it the bone has,
    // and how much closer the rows are before and after it. The
    // bones of a limb share one contour.
    let resting = skin.map_or(&[][..], |skin| skin.rest().parts());
    let shapes = field.parts().iter().chain(resting).filter_map(|part| {
        let shaped = part.posed.shape()?;
        Some((shaped, part.posed.miter().paces))
    });
    let shapes: Vec<_> = shapes.collect();
    let mut place = contours + shapes.len() * 5;
    let mut written: Vec<(&Arc<Contour>, usize)> = Vec::new();
    for (shaped, paces) in &shapes {
        let known = written
            .iter()
            .find(|(contour, _)| Arc::ptr_eq(contour, &shaped.contour));
        let start = known.map_or(place, |(_, start)| *start);
        if known.is_none() {
            written.push((&shaped.contour, start));
            place += 2 + shaped.contour.means().len() + shaped.contour.numbers().len();
        }
        numbers.extend([start as f32, shaped.span[0], shaped.span[1]]);
        numbers.extend(paces);
    }
    for (contour, _) in written {
        numbers.extend([contour.means().len(), contour.spokes()].map(|n| n as f32));
        numbers.extend(contour.means());
        numbers.extend(contour.numbers());
    }
    if let Some(skin) = skin {
        const HOLD: usize = HOLD_NUMBERS;
        let start = numbers.len();
        numbers[7] = start as f32;
        let holds = skin.holds();
        numbers.extend([holds.len(), skin.rest().heads().len()].map(|n| n as f32));
        numbers.push(skin.far());
        // As many places in every pose, or everything would have to be drawn anew.
        let places = CROOKS * holds.len();
        let crooks = skin.crooks();
        numbers.push(crooks.len().min(places) as f32);
        // Which of the resting segments can matter to the flesh around each bone.
        let resting = Segment::of(skin.rest(), 0);
        let near = |hold: &Hold| {
            let own = hold.reach.max(2.2 * hold.thick) + skin.far().min(hold.thick);
            // How far a line is from the bone.
            let away = |from: Vec3, to: Vec3| {
                let steps = (0..=8).map(|i| hold.away(from.lerp(to, i as f32 / 8.0)));
                steps.fold(f32::INFINITY, f32::min) - from.distance(to) / 16.0
            };
            let matters = |segment: &Segment| {
                let [start, axis, fold, along] = [
                    segment.start,
                    segment.axis,
                    segment.fold_center,
                    segment.fold_along,
                ]
                .map(Vec3::from_array);
                let end = start + axis * segment.length;
                let wide = segment.reach - 0.5 * segment.length + segment.softness;
                segment.is_contact == 0 && away(start, end) < own + wide
                    || segment.fold_height > 0.0
                        && away(fold - along, fold + along) < own + segment.fold_radius
            };
            // Bones can be in several groups. What is left of one here is often all in another.
            let mut groups: Vec<Vec<usize>> = Vec::new();
            for (i, segment) in resting.iter().enumerate().filter(|(_, s)| matters(s)) {
                let is_next = |group: &&mut Vec<usize>| {
                    let first = &resting[group[0]];
                    (first.group, first.is_contact) == (segment.group, segment.is_contact)
                };
                match groups.last_mut().filter(is_next) {
                    Some(group) => group.push(i),
                    None => groups.push(vec![i]),
                }
            }
            let same = |a: usize, b: usize| {
                let [a, b] = [&resting[a], &resting[b]];
                (a.start, a.axis, a.length, a.span) == (b.start, b.axis, b.length, b.span)
                    && (a.fold_height, b.fold_height) == (0.0, 0.0)
                    && (a.is_contact, b.is_contact) == (0, 0)
            };
            let is_in = |some: &[usize], all: &[usize]| {
                let mut all = all.iter();
                some.iter().all(|a| all.any(|b| same(*a, *b)))
            };
            let mut kept: Vec<Vec<usize>> = Vec::new();
            for group in groups {
                if kept.iter().any(|other| is_in(&group, other)) {
                    continue;
                }
                kept.retain(|other| !is_in(other, &group));
                kept.push(group);
            }
            kept.into_iter()
                .flatten()
                .map(|i| (segments + i) as f32)
                .collect::<Vec<_>>()
        };
        let near: Vec<_> = holds.iter().map(near).collect();
        let mut around = start + 4 + holds.len() * HOLD + places * CROOK;
        for (hold, near) in holds.iter().zip(&near) {
            for (place, more) in [
                (hold.start, hold.length),
                (hold.axis, hold.thick),
                (hold.posed_start, hold.posed_length),
                (hold.posed_axis, hold.reach),
            ] {
                numbers.extend(place.extend(more).to_array());
            }
            numbers.extend(hold.turn.to_array());
            numbers.extend(hold.shift.to_array());
            let listed = around + hold.around.len();
            numbers.extend([around, hold.around.len(), hold.kin].map(|n| n as f32));
            numbers.extend([listed, near.len()].map(|n| n as f32));
            numbers.extend(hold.wring);
            around = listed + near.len();
        }
        let lists = numbers.len() + places * CROOK;
        for crook in crooks.iter().take(places) {
            numbers.extend(crook.at.extend(crook.thick).to_array());
            numbers.extend(crook.way.extend(crook.sharp).to_array());
        }
        numbers.resize(lists, 0.0);
        for (hold, near) in holds.iter().zip(&near) {
            numbers.extend(hold.around.iter().map(|i| *i as f32));
            numbers.extend(near);
        }
    }
    numbers
}

/// The scales and the like on a [`Field`], laid out for the shader.
pub fn hide_buffer(device: &wgpu::Device, field: &Field) -> wgpu::Buffer {
    let words = hide_words(field.hide());
    storage(device, "hide", bytemuck::cast_slice(&words))
}

/// How many bytes have gone to graphics cards so far, for the benchmark.
static SENT: AtomicU64 = AtomicU64::new(0);

/// Notes that this many bytes are sent.
pub(crate) fn send(bytes: usize) {
    SENT.fetch_add(bytes as u64, Ordering::Relaxed);
}

pub(crate) fn sent() -> u64 {
    SENT.load(Ordering::Relaxed)
}

fn storage(device: &wgpu::Device, label: &str, contents: &[u8]) -> wgpu::Buffer {
    send(contents.len());
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    })
}

/// Gets a buffer with this name and these contents to the card.
type Make<'a> = &'a mut dyn FnMut(&'static str, &[u8]) -> wgpu::Buffer;

/// The buffers that went to the card last, and what is in them. Most of a creature stays as it is
/// while something is pulled, and does not have to be sent again.
#[derive(Default)]
struct Kept(HashMap<&'static str, (wgpu::Buffer, Vec<u8>)>);

impl Kept {
    fn make(&mut self, gpu: &Gpu, label: &'static str, contents: &[u8]) -> wgpu::Buffer {
        if let Some((buffer, before)) = self.0.get_mut(label)
            && before.len() == contents.len()
        {
            for bytes in changed(before, contents) {
                send(bytes.len());
                let at = bytes.start as u64;
                gpu.queue.write_buffer(buffer, at, &contents[bytes.clone()]);
                before[bytes.clone()].copy_from_slice(&contents[bytes]);
            }
            return buffer.clone();
        }
        let buffer = storage(&gpu.device, label, contents);
        self.0.insert(label, (buffer.clone(), contents.to_vec()));
        buffer
    }
}

/// Where two contents of the same length differ, a few hundred bytes at a time.
fn changed(before: &[u8], after: &[u8]) -> Vec<Range<usize>> {
    const STEP: usize = 512;
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (i, (old, new)) in before.chunks(STEP).zip(after.chunks(STEP)).enumerate() {
        if old == new {
            continue;
        }
        let start = i * STEP;
        match runs.last_mut() {
            Some(last) if last.end == start => last.end += new.len(),
            _ => runs.push(start..start + new.len()),
        }
    }
    runs
}

/// `View` in `viewport.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct View {
    eye: [f32; 3],
    scar_slope: f32,
    right: [f32; 3],
    bounds_radius: f32,
    up: [f32; 3],
    pixel: f32,
    forward: [f32; 3],
    samples: u32,
    lamp: [f32; 3],
    /// Whether the creature is only its bones.
    is_bone: u32,
    sky: [f32; 3],
    sky_pad: u32,
    bounds_center: [f32; 3],
    show_bones: u32,
    size: [f32; 2],
    flesh_slope: f32,
    scar_height: f32,
    hot_handle: u32,
    handle_shape: u32,
    show_plates: u32,
    lights_bone: u32,
    ground_middle: [f32; 2],
    ground_height: f32,
    ground_square: f32,
    ground_up: [f32; 3],
    ground_reach: f32,
    bone_strength: f32,
    tile_side: u32,
    tile_columns: u32,
    share: f32,
    lit_start: [f32; 3],
    line: f32,
    lit_end: [f32; 3],
    is_outline: u32,
    flesh: [f32; 4],
    mouth: [f32; 4],
    raw: [f32; 4],
    stain: [f32; 4],
}

/// The colors of the masks, one after the other, as the screen takes them. None of them looks
/// like flesh or bone.
pub const MASK_COLORS: [[u8; 3]; 6] = [
    [0x2F, 0xD0, 0xC0],
    [0xF5, 0xB8, 0x2E],
    [0x8E, 0x7C, 0xFF],
    [0x7E, 0xD9, 0x4B],
    [0xFF, 0x6F, 0xC8],
    [0x4B, 0x9C, 0xFF],
];

/// Everything that can change between two images of the same creature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub camera: OrbitCamera,
    pub size: [u32; 2],
    /// Samples along each side of a pixel, so cost grows with its square.
    pub samples: u32,
    pub show_bones: bool,
    /// How strongly the bones cover what is behind them, from 0 to 1.
    pub bone_strength: f32,
    /// A bone to light up. It shows even if the others do not.
    pub lit_bone: Option<flesh_kernel::BoneLine>,
    /// Index of the [`Handle`](crate::Handle) to light up. It shows even if the bones do not.
    pub hot_handle: Option<usize>,
    /// Picks the shape of the handles.
    pub tool: Tool,
    /// The grid under the creature, if it shows.
    pub ground: Option<Ground>,
    pub light: Light,
}

/// What to do about programs that the card has not got ready yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Haste {
    /// Wait for what the creature needs.
    Waits,
    /// Leave out what cannot be drawn until it is there.
    Hurries,
    /// Never make any but those that are there.
    Stays,
}

/// Draws the creature in a [`Studio`] by sphere tracing it in a fragment shader.
pub struct Renderer {
    format: wgpu::TextureFormat,
    strips: Strips,
    /// Those of images that are drawn bit by bit, while the window waits.
    bites: Strips,
    /// Those of outlines, which are drawn in between.
    outlines: Strips,
    /// Those of portraits, which must not mix up what is known about the image in the window.
    portraits: Strips,
    /// How far the camera was from what it looks at.
    distance: Cell<f32>,
    /// How many segments the creature has.
    parts: usize,
    hair: HairLayer,
    /// What draws the body, each made when it is first needed. The first one always stays.
    bodies: HashMap<Version, Later<wgpu::RenderPipeline>>,
    /// Which of them the creature is bound to, and which one it needs.
    body: Version,
    needs: Version,
    /// What all of them can do besides that.
    base: Abilities,
    /// Versions of these without what the creature does not have.
    slims: Slims,
    lacks: Lacks,
    haste: Haste,
    bind_group: wgpu::BindGroup,
    kept: Kept,
    view_buffer: wgpu::Buffer,
    overlay: Overlay,
    tiles: wgpu::Buffer,
    clay: ClayBuffer,
    tint: TintLayer,
    map: SpaceMap,
    shape: Shape,
    flesh_slope: f32,
    scar_slope: f32,
    scar_height: f32,
    is_bone: bool,
    /// What it is made of where nobody painted it.
    shades: Shades,
    bounds: (Vec3, f32),
}

impl Renderer {
    /// `format` must be an sRGB format, because the shader outputs linear color.
    ///
    /// The first time ever, a card can take long to get ready for this.
    /// [`Coming`](crate::Coming) does not wait for that.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, studio: &Studio) -> Self {
        Self::build(gpu, format, studio, [true, false])
    }

    /// The same for pictures in files, where each pixel has many samples.
    pub fn for_pictures(gpu: &Gpu, studio: &Studio) -> Self {
        Self::build(gpu, crate::SNAPSHOT, studio, [true, true])
    }

    /// One for a window. The first creature with skin that bends as one piece takes a while to
    /// get ready for, and this draws it with stiff limbs until then.
    pub fn hasty(gpu: &Gpu, format: wgpu::TextureFormat, studio: &Studio) -> Self {
        Self::build(gpu, format, studio, [false, false])
    }

    fn build(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        studio: &Studio,
        [is_patient, shares_steps]: [bool; 2],
    ) -> Self {
        let abilities = Abilities {
            shares_steps,
            ..Abilities::default()
        };
        let haste = if is_patient {
            Haste::Waits
        } else {
            Haste::Hurries
        };
        Self::able(gpu, format, studio, abilities, haste)
    }

    fn able(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        studio: &Studio,
        abilities: Abilities,
        haste: Haste,
    ) -> Self {
        let device = &gpu.device;
        let body = if studio.all_hair().is_empty() {
            Body::Bare
        } else {
            Body::Hairy
        };
        let (map, pipeline) = std::thread::scope(|scope| {
            let map = scope.spawn(|| SpaceMap::new(device));
            let pipeline = body_pipeline(device, format, body, abilities);
            (map.join().expect("the map"), pipeline)
        });
        Self::with(gpu, format, studio, map, (body, pipeline), abilities, haste)
    }

    pub(crate) fn with(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        studio: &Studio,
        mut map: SpaceMap,
        (body, pipeline): (Body, wgpu::RenderPipeline),
        abilities: Abilities,
        haste: Haste,
    ) -> Self {
        let device = &gpu.device;
        let body = Version {
            is_hairy: matches!(body, Body::Hairy),
            abilities: Abilities::default(),
        };
        let strips = || Strips::new(gpu.is_shared());
        let mut hair = HairLayer::new(gpu, format);
        hair.set(gpu, &hair_in_clay(studio));

        let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view"),
            size: size_of::<View>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tiles = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tiles"),
            size: 4 * overlay::WORDS as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut tint = TintLayer::new(device, &gpu.queue);
        tint.update(device, &gpu.queue, studio.tint(), studio.seen());
        let mut clay = ClayBuffer::new(device);
        let bones = studio.bones_for_looks();
        let paint = paint(studio);
        clay.update(device, &gpu.queue, studio.seen(), paint, bones.as_ref());
        let shape = Shape::new(studio.seen());
        map.set_limit(Abilities::default());
        let mut kept = Kept::default();
        let mut renderer = Self {
            bind_group: bind(
                gpu,
                &mut kept,
                [&view_buffer, &tiles],
                (&clay, &tint),
                (&mut map, &shape, &Change::all()),
                studio,
            ),
            bodies: Default::default(),
            body,
            needs: body,
            base: abilities,
            slims: Slims::default(),
            lacks: Lacks::of(studio.seen()),
            haste,
            kept,
            shape,
            format,
            strips: strips(),
            bites: Strips::for_bites(),
            outlines: strips(),
            portraits: strips(),
            distance: Cell::new(0.0),
            parts: studio.seen().parts().len(),
            hair,
            clay,
            tint,
            map,
            view_buffer,
            overlay: Overlay::default(),
            tiles,
            flesh_slope: 1.0,
            scar_slope: 0.0,
            scar_height: 0.0,
            is_bone: false,
            shades: Shades::STANDARD,
            bounds: (Vec3::ZERO, 0.0),
        };
        renderer.bodies.insert(body, Later::ready(pipeline));
        renderer.show(gpu, studio, &Change::all());
        renderer
    }

    /// Puts other locks on the creature than its own, until it is loaded again. A creature
    /// without hair costs no more to draw than before.
    pub fn set_hair(&mut self, gpu: &Gpu, studio: &Studio, locks: &[Lock]) {
        self.load(gpu, studio);
        self.hair.set(gpu, locks);
        self.show(gpu, studio, &Change::default());
    }

    /// Gets ready for hair on the side, because that takes a while the first time.
    pub fn expect_hair(&mut self, gpu: &Gpu) {
        let abilities = Abilities::default();
        self.expect(
            gpu,
            Version {
                is_hairy: true,
                abilities,
            },
        );
    }

    /// From now on nothing waits for the card to get ready. What it cannot draw yet is left out
    /// until [`has_more_come`](Self::has_more_come).
    pub fn hurry(&mut self) {
        self.haste = Haste::Hurries;
    }

    /// Whether something is left out because it cannot be drawn yet.
    pub fn waits_for_more(&self) -> bool {
        self.body != self.needs
            && (self.needs.is_hairy || self.body.abilities != self.needs.abilities)
    }

    /// Whether that is how the floor presses the flesh.
    pub fn waits_for_press(&self) -> bool {
        self.needs.abilities.presses && !self.body.abilities.presses
    }

    /// Whether loading the creature again would bring some of that.
    pub fn has_more_come(&self) -> bool {
        self.waits_for_more() && self.best() != self.body
    }

    fn follow_hair(&mut self, gpu: &Gpu, studio: &Studio) {
        let locks = hair_in_clay(studio);
        match studio.seen().drift() {
            Some(drift) => {
                let carried = locks.iter().map(|lock| lock.carried(drift));
                self.hair.set(gpu, &carried.collect::<Vec<_>>());
            }
            None => self.hair.set(gpu, &locks),
        }
    }

    /// Starts to make what draws such a body, if nobody has.
    fn expect(&mut self, gpu: &Gpu, body: Version) {
        let (device, format) = (gpu.device.clone(), self.format);
        if self.haste == Haste::Stays {
            return;
        }
        let abilities = self.with_base(body.abilities);
        self.bodies.entry(body).or_insert_with(|| {
            Later::new(move || {
                let hair = if body.is_hairy {
                    Body::Hairy
                } else {
                    Body::Bare
                };
                body_pipeline(&device, format, hair, abilities)
            })
        });
        self.map.expect(&gpu.device, body.abilities);
    }

    fn is_ready(&self, body: Version) -> bool {
        self.bodies.get(&body).is_some_and(Later::is_ready) && self.map.is_ready(body.abilities)
    }

    /// How many versions of its programs the card has got ready so far.
    pub(crate) fn programs(&self) -> usize {
        let ready = self.bodies.values().filter(|body| body.is_ready());
        ready.count()
    }

    /// The best one for what the creature needs that is ready.
    fn best(&self) -> Version {
        let Version {
            is_hairy,
            abilities,
        } = self.needs;
        let only = |presses, bends| {
            abilities.within(Abilities {
                presses,
                bends,
                ..abilities
            })
        };
        // Hair that is missing shows less than flesh in the wrong place.
        let by_worth = [(true, true), (false, true), (true, false), (false, false)];
        let by_worth = by_worth.into_iter().flat_map(|(presses, bends)| {
            [is_hairy, !is_hairy].map(|is_hairy| Version {
                is_hairy,
                abilities: only(presses, bends),
            })
        });
        let ready = by_worth.into_iter().find(|&body| self.is_ready(body));
        ready.expect("the first one stays")
    }

    /// These, with what all versions can do.
    fn with_base(&self, abilities: Abilities) -> Abilities {
        Abilities {
            presses: abilities.presses,
            bends: abilities.bends,
            ..self.base
        }
    }

    /// The one that leaves out all that it can.
    fn version(&self) -> Version {
        Version {
            abilities: Abilities {
                lacks: self.lacks,
                ..self.with_base(self.body.abilities)
            },
            is_hairy: self.body.is_hairy,
        }
    }

    /// Gets a version ready on the side that leaves out what the creature does not have, and
    /// draws with it from when it is there. That is a lot faster. Call it before each image in a
    /// window, once what draws all has come.
    pub fn slim_down(&mut self, gpu: &Gpu) {
        self.follow_slim(gpu, false);
    }

    /// The same, but waits for it. Returns whether that took any time.
    pub(crate) fn slim_down_now(&mut self, gpu: &Gpu) -> bool {
        self.follow_slim(gpu, true)
    }

    fn follow_slim(&mut self, gpu: &Gpu, is_patient: bool) -> bool {
        if !is_patient && self.waits_for_more() {
            // This one is not for long.
            return false;
        }
        let version = self.version();
        let slims = &mut self.slims;
        let is_new = slims.follow(gpu, self.format, &mut self.map, version, is_patient);
        if is_new {
            self.strips.doubt_a_little();
            self.bites.doubt_a_little();
        }
        is_new
    }

    fn pipeline(&self) -> &wgpu::RenderPipeline {
        if let Some(slim) = self.slims.find(self.version()) {
            return slim;
        }
        let made = self.bodies.get(&self.body).and_then(Later::made);
        made.expect("only what is there is picked")
    }

    /// Draws a body without hair with something better from now on.
    pub(crate) fn set_bald(&mut self, pipeline: wgpu::RenderPipeline) {
        let bald = Version {
            is_hairy: false,
            abilities: Abilities::default(),
        };
        self.bodies.insert(bald, Later::ready(pipeline));
        // It may take far longer than the last one did.
        self.strips.doubt();
        self.bites.doubt();
    }

    /// Catches up with a creature that has changed.
    pub fn load(&mut self, gpu: &Gpu, studio: &Studio) {
        self.follow_hair(gpu, studio);
        self.follow_looks(gpu, studio);
        let change = self.shape.update(studio.seen());
        self.show(gpu, studio, &change);
    }

    /// The same, but forgets all it knew about the creature. It takes longer.
    pub fn load_anew(&mut self, gpu: &Gpu, studio: &Studio) {
        self.follow_hair(gpu, studio);
        self.clay = ClayBuffer::new(&gpu.device);
        self.follow_looks(gpu, studio);
        self.shape = Shape::new(studio.seen());
        self.show(gpu, studio, &Change::all());
    }

    /// Catches up with the clay and all that colors it.
    fn follow_looks(&mut self, gpu: &Gpu, studio: &Studio) {
        let (device, queue, flesh) = (&gpu.device, &gpu.queue, studio.seen());
        self.tint.update(device, queue, studio.tint(), flesh);
        let bones = studio.bones_for_looks();
        self.clay
            .update(device, queue, flesh, paint(studio), bones.as_ref());
    }

    fn show(&mut self, gpu: &Gpu, studio: &Studio, change: &Change) {
        let flesh = studio.seen();
        let lacks = Lacks::of(flesh);
        if std::mem::replace(&mut self.lacks, lacks) != lacks {
            // What draws it now may take longer.
            self.strips.doubt();
            self.bites.doubt();
        }
        self.needs = Version {
            is_hairy: !self.hair.is_empty(),
            abilities: Abilities::for_flesh(flesh),
        };
        if !self.is_ready(self.needs) {
            self.expect(gpu, self.needs);
            // Good enough until then.
            let abilities = Abilities::default();
            self.expect(
                gpu,
                Version {
                    abilities,
                    ..self.needs
                },
            );
        }
        if flesh
            .parts()
            .iter()
            .any(|part| part.posed.shape().is_some())
        {
            // It bends as soon as someone poses it.
            let mut soon = self.needs;
            soon.abilities.bends = true;
            self.expect(gpu, soon);
        }
        if self.haste == Haste::Waits {
            self.wait_for(self.needs);
        }
        let body = self.best();
        self.wait_for(body);
        self.map.set_limit(body.abilities);
        let everything = Change::all();
        let change = match body.abilities == self.body.abilities {
            true => change,
            false => &everything,
        };
        self.body = body;
        let parts = flesh.parts().len();
        if change.is_other || parts > self.parts + self.parts / 4 {
            self.strips.doubt();
            self.bites.doubt();
        } else if change.is_all {
            self.strips.doubt_a_little();
            self.bites.doubt_a_little();
        }
        self.parts = parts;
        self.bind_group = bind(
            gpu,
            &mut self.kept,
            [&self.view_buffer, &self.tiles],
            (&self.clay, &self.tint),
            (&mut self.map, &self.shape, change),
            studio,
        );
        self.measure(studio);
    }

    fn wait_for(&mut self, body: Version) {
        if let Some(made) = self.bodies.get_mut(&body) {
            made.get();
        }
    }

    /// Waits until everything that the creature needs can be drawn. It shows once the creature
    /// is [loaded](Self::load) again.
    pub fn get_ready(&mut self) {
        for body in self.bodies.values_mut() {
            body.get();
        }
        self.map.get_ready();
    }

    fn measure(&mut self, studio: &Studio) {
        let (flesh, scars) = (studio.seen(), studio.scars());
        self.overlay = Overlay::new(studio);
        let steep = drift::steep(flesh);
        self.flesh_slope = flesh.flesh_slope() * steep;
        self.scar_slope = scars.slope() * steep;
        self.scar_height = scars.max_relief();
        self.is_bone = flesh.is_bones();
        self.shades = *flesh.shades();
        let (center, radius) = flesh.bounding_sphere();
        self.bounds = (center, radius + self.scar_height);
    }

    /// What the images that it draws to have to be.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Waits until the card has caught up with the creature, which [`load`](Self::load) only
    /// asks for, and returns how long loading already waited for it. For timing.
    pub fn settle(&self, gpu: &Gpu) -> Duration {
        wait(gpu);
        self.map.waited()
    }

    /// Fills as much of the target as the size of the frame, from its top left corner. Returns
    /// once it is done, because it never leaves the card with more than one short piece.
    pub fn draw(&self, gpu: &Gpu, target: &wgpu::TextureView, frame: &Frame) {
        let mut done = 0;
        while !self.draw_until(gpu, target, frame, &mut done, None) {}
    }

    /// Goes on with an image, and stops soon after `until`. Its pieces are small then, because
    /// the hand has to wait for the last one. Returns whether it is finished.
    /// `done` keeps track of how far it is, and starts at 0. Nothing else may be drawn with this renderer in between.
    pub fn draw_until(
        &self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        frame: &Frame,
        done: &mut u32,
        until: Option<Instant>,
    ) -> bool {
        self.go_on(gpu, target, (frame, 1.0), done, until)
    }

    /// Does what [`draw_until`](Self::draw_until) says, for an image with this share of the
    /// pixels of a sharp one along each side.
    fn go_on(
        &self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        (frame, share): (&Frame, f32),
        done: &mut u32,
        until: Option<Instant>,
    ) -> bool {
        let samples = frame.samples.max(1);
        let strips = match until {
            Some(_) => &self.bites,
            None => &self.strips,
        };
        self.look(gpu, frame, share, false);
        // What is still under way would count as time for the first piece.
        wait(gpu);
        while let Some(piece) = strips.next(done, frame.size, samples) {
            let start = Instant::now();
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            self.draw_piece(gpu, &mut encoder, target, frame, piece, true, [None, None]);
            gpu.run(encoder);
            strips.learn(piece.samples(samples), start.elapsed());
            if gpu.is_lost() {
                // Nothing that it is told now makes a difference.
                *done = u32::MAX;
            }
            if until.is_some_and(|until| Instant::now() >= until) {
                break;
            }
        }
        let is_done = *done >= frame.size[0] * frame.size[1];
        if is_done {
            strips.finish();
        }
        is_done
    }

    /// Draws a whole image without waiting for it, and lets `pace` know how long it takes. It
    /// has this share of the pixels that a sharp one has along each side. With fewer than all
    /// something moves faster than the card can follow, so hair does without soft edges.
    pub fn draw_at(
        &self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        frame: &Frame,
        pace: &mut Pace,
        share: f32,
    ) {
        // This may find that nobody knows any more how long pieces take.
        self.look(gpu, frame, share, false);
        if !pace.has_clock() || self.strips.is_new() {
            // Otherwise nobody would know how large the pieces can be.
            let mut done = 0;
            while !self.go_on(gpu, target, (frame, share), &mut done, None) {}
            return;
        }
        if gpu.is_shared() {
            // Each piece has to be over, and known to be done, before there is another.
            wait(gpu);
            let start = Instant::now();
            let mut done = 0;
            while !self.go_on(gpu, target, (frame, share), &mut done, None) {}
            pace.took(share, start.elapsed());
            return;
        }
        let samples = frame.samples.max(1);
        if let Some((count, took)) = pace.learn() {
            self.strips.learn_all(count, took);
        }
        let is_soft = share >= 1.0;
        let whole = Piece {
            corner: [0; 2],
            size: frame.size,
        };
        let mut done = 0;
        while let Some(piece) = self.strips.next(&mut done, frame.size, samples) {
            let clock = pace.queries();
            let is_last = piece.is_last(frame.size);
            let times = [
                clock.filter(|_| piece.is_first()),
                clock.filter(|_| is_last),
            ];
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            self.draw_piece(gpu, &mut encoder, target, frame, piece, is_soft, times);
            if is_last {
                pace.stop(&mut encoder);
            }
            // By itself, so that other programs get a turn as well.
            gpu.queue.submit([encoder.finish()]);
        }
        gpu.images.fetch_add(1, Ordering::AcqRel);
        let images = gpu.images.clone();
        gpu.queue.on_submitted_work_done(move || {
            images.fetch_sub(1, Ordering::AcqRel);
        });
        let count = whole.samples(samples);
        pace.submitted(share, count);
    }

    /// Draws where the creature is and nothing else: the alpha of each pixel is how much of it
    /// is covered. Meant for small images, so it does not wait for anything.
    pub fn draw_outline(
        &self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        camera: OrbitCamera,
        side: u32,
    ) {
        let frame = Frame {
            camera,
            size: [side; 2],
            samples: 1,
            show_bones: false,
            bone_strength: 0.0,
            lit_bone: None,
            hot_handle: None,
            tool: Tool::Scar,
            ground: None,
            light: Light::following(&camera),
        };
        self.look(gpu, &frame, 1.0, true);
        let mut done = 0;
        while let Some(piece) = self.outlines.next(&mut done, frame.size, 1) {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            self.draw_piece(
                gpu,
                &mut encoder,
                target,
                &frame,
                piece,
                false,
                [None, None],
            );
            gpu.queue.submit([encoder.finish()]);
        }
    }

    /// Goes on with a small square image of the creature by itself, or with one of where it is,
    /// until then or until all rows are `done`. Returns whether they are. Both have the same
    /// pixels covered, because each looks through the middle of a pixel only.
    pub(crate) fn portray(
        &self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        (camera, light, is_outline): (OrbitCamera, Light, bool),
        side: u32,
        done: &mut u32,
        until: Instant,
    ) -> bool {
        if *done >= side * side {
            return true;
        }
        let frame = Frame {
            camera,
            size: [side; 2],
            samples: 1,
            show_bones: false,
            bone_strength: 0.0,
            lit_bone: None,
            hot_handle: None,
            tool: Tool::Scar,
            ground: None,
            light,
        };
        if *done == 0 {
            // Another creature may take much longer than the last one.
            self.portraits.doubt();
        }
        // The distance does not count, because the window goes on from where it was.
        let distance = self.distance.get();
        self.look(gpu, &frame, 1.0, is_outline);
        self.distance.set(distance);
        wait(gpu);
        while let Some(piece) = self.portraits.next(done, frame.size, 1) {
            let start = Instant::now();
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            // Hair with soft edges would let through what is behind it.
            let clock = [None, None];
            self.draw_piece(gpu, &mut encoder, target, &frame, piece, false, clock);
            gpu.queue.submit([encoder.finish()]);
            wait(gpu);
            // Larger ones would be done sooner, but nobody waits for this, and a hand that comes
            // back should not have to either.
            if start.elapsed() > BITE {
                self.portraits.learn(piece.samples(1), start.elapsed());
            }
            if gpu.is_lost() {
                return false;
            }
            if Instant::now() >= until {
                break;
            }
        }
        *done >= side * side
    }

    /// Lets the shaders know what to look at.
    fn look(&self, gpu: &Gpu, frame: &Frame, share: f32, is_outline: bool) {
        // Close up each pixel can take many times as long. A step of the wheel is no jump.
        let distance = frame.camera.distance;
        if !is_outline && self.distance.replace(distance) > 1.5 * distance {
            self.strips.doubt();
            self.bites.doubt();
        }
        let [width, height] = frame.size.map(|side| side as f32);
        let [right, up, forward] = frame.camera.axes();
        let half_height = OrbitCamera::HALF_HEIGHT;
        let (center, radius) = self.bounds;
        // A curved one is among the tiles.
        let straight = frame.lit_bone.filter(|bone| bone.is_straight());
        let lit = straight.unwrap_or_default().ends;
        let tiles = self.overlay.tiles(frame);
        let words = &tiles.words[..tiles.words.len().min(overlay::WORDS)];
        gpu.queue
            .write_buffer(&self.tiles, 0, bytemuck::cast_slice(words));
        let shade = |stuff| self.shades.of_kind(stuff).extend(0.0).into();
        let view = View {
            eye: frame.camera.eye().into(),
            scar_slope: self.scar_slope,
            right: (right * half_height * width / height).into(),
            bounds_radius: radius,
            up: (up * half_height).into(),
            pixel: 2.0 * half_height / height,
            forward: forward.into(),
            samples: frame.samples.max(1),
            lamp: frame.light.lamp.into(),
            is_bone: self.is_bone.into(),
            sky: frame.light.sky.into(),
            sky_pad: 0,
            bounds_center: center.into(),
            show_bones: frame.show_bones.into(),
            size: [width, height],
            flesh_slope: self.flesh_slope,
            scar_height: self.scar_height,
            hot_handle: frame.hot_handle.map_or(u32::MAX, |i| i as u32),
            handle_shape: match frame.tool.markers() {
                Markers::Rings => 0,
                Markers::Squares => 1,
                Markers::Pluses => 2,
                Markers::None => 3,
            },
            show_plates: matches!(
                frame.tool,
                Tool::Select | Tool::Plate | Tool::String | Tool::Cut
            )
            .into(),
            lights_bone: straight.is_some().into(),
            ground_middle: frame.ground.map_or([0.0; 2], |ground| ground.middle),
            ground_height: frame.ground.map_or(0.0, |ground| ground.floor.height),
            ground_square: frame.ground.map_or(1.0, |ground| ground.square),
            ground_up: frame
                .ground
                .map_or(Vec3::Y, |ground| ground.floor.up())
                .into(),
            ground_reach: frame.ground.map_or(0.0, |ground| ground.reach),
            bone_strength: frame.bone_strength,
            tile_side: tiles.side,
            tile_columns: tiles.columns,
            share,
            lit_start: lit[0].into(),
            // Lines keep their weight when the image is large, and when it is a rough one.
            line: (height / 900.0).max(share).max(0.5),
            lit_end: lit[1].into(),
            is_outline: is_outline.into(),
            flesh: shade(Stuff::Flesh),
            mouth: shade(Stuff::Mouth),
            raw: shade(Stuff::Raw),
            stain: shade(Stuff::Stain),
        };
        send(size_of::<View>());
        gpu.queue
            .write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&view));
    }

    /// Draws a piece of the image, and the hair along with the last one. `clock` notes when
    /// that starts and when it is done. The edges of hair can be soft.
    #[expect(clippy::too_many_arguments)]
    fn draw_piece(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        frame: &Frame,
        piece: Piece,
        is_soft: bool,
        clock: [Option<&wgpu::QuerySet>; 2],
    ) {
        let size = frame.size.map(|side| side as f32);
        let is_first = piece.is_first();
        let is_last = piece.is_last(frame.size);
        let draw_body = |pass: &mut wgpu::RenderPass<'_>| {
            pass.set_viewport(0.0, 0.0, size[0], size[1], 0.0, 1.0);
            let [[x, y], [width, height]] = [piece.corner, piece.size];
            pass.set_scissor_rect(x, y, width, height);
            pass.set_pipeline(self.pipeline());
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        };
        if self.body.is_hairy {
            self.hair.draw_body(
                gpu,
                encoder,
                target,
                &self.view_buffer,
                is_first,
                clock[0],
                draw_body,
            );
            if is_last {
                let eye = frame.camera.eye();
                self.hair
                    .draw(encoder, target, size, eye, is_soft, clock[1]);
            }
            return;
        }
        let load = if is_first {
            wgpu::LoadOp::Clear(wgpu::Color::BLACK)
        } else {
            wgpu::LoadOp::Load
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("viewport"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            timestamp_writes: clock[0].or(clock[1]).map(|query_set| {
                wgpu::RenderPassTimestampWrites {
                    query_set,
                    beginning_of_pass_write_index: clock[0].map(|_| 0),
                    end_of_pass_write_index: clock[1].map(|_| 1),
                }
            }),
            ..Default::default()
        });
        draw_body(&mut pass);
    }
}

/// Until the card has nothing left to do.
fn wait(gpu: &Gpu) {
    gpu.wait();
}

/// A way to draw the creature without its hair.
#[derive(Clone, Copy)]
pub(crate) enum Body {
    Bare,
    /// Also tells how far away it is.
    Hairy,
    /// Only roughly, but a card is ready for it at once.
    Quick,
}

/// What every [`Body`] can look at.
fn body_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let buffer = |ty| wgpu::BindingType::Buffer {
        ty,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let entries = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
    ]
    .map(|binding| {
        let ty = match binding {
            1 => buffer(wgpu::BufferBindingType::Uniform),
            18 => wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            11 | 12 | 15 | 17 | 19 | 20 => wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float {
                    filterable: !matches!(binding, 15 | 17),
                },
                view_dimension: MovedSkin::dimension(binding),
                multisampled: false,
            },
            13 => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            _ => buffer(wgpu::BufferBindingType::Storage { read_only: true }),
        };
        wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        }
    });
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("viewport"),
        entries: &entries,
    })
}

pub(crate) fn body_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    body: Body,
    abilities: Abilities,
) -> wgpu::RenderPipeline {
    // The map knows where the skin is.
    let field = abilities
        .shader()
        .replace("FINDS_ALL = true", "FINDS_ALL = false");
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("viewport"),
        source: wgpu::ShaderSource::Wgsl((field + VIEWPORT_SHADER).into()),
    });
    let targets = [Some(format.into()), Some(hair::DEPTH.into())];
    let (entry, targets) = match body {
        Body::Bare => ("fragment", &targets[..1]),
        Body::Hairy => ("deep_fragment", &targets[..]),
        Body::Quick => ("quick_fragment", &targets[..1]),
    };
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("viewport"),
        bind_group_layouts: &[Some(&body_layout(device))],
        ..Default::default()
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("viewport"),
        layout: Some(&layout),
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
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The mask that shows, and what it is drawn with.
fn paint(studio: &Studio) -> Option<(&Mask, Vec3)> {
    let mask = studio.shown_mask()?;
    if studio.shows_look_of(studio.picked_mask()?) {
        return None;
    }
    let color = MASK_COLORS[studio.picked_mask()? % MASK_COLORS.len()];
    // From what screens take to amounts of light.
    let light = color.map(|v| (f32::from(v) / 255.0).powf(2.2));
    Some((mask, light.into()))
}

/// A piece of a portrait that takes longer than this may have to be smaller.
const BITE: Duration = Duration::from_millis(100);

/// Where a joint goes that does not show.
const NOWHERE: [f32; 4] = [1e6, 1e6, 1e6, 0.0];

fn bind(
    gpu: &Gpu,
    kept: &mut Kept,
    [view, tiles]: [&wgpu::Buffer; 2],
    (clay, tint): (&ClayBuffer, &TintLayer),
    (map, shape, change): (&mut SpaceMap, &Shape, &Change),
    studio: &Studio,
) -> wgpu::BindGroup {
    let device = &gpu.device;
    let mut make = |label, contents: &[u8]| kept.make(gpu, label, contents);
    let segments = make("segments", bytemuck::cast_slice(&shape.segments));
    let scars = ScarBuffers::of(&mut make, studio.scars());
    let handles: Vec<[f32; 4]> = studio
        .handles()
        .iter()
        .enumerate()
        .map(|(i, handle)| {
            if studio.is_tucked(i) {
                return NOWHERE;
            }
            let is_secondary = studio.armature().is_secondary(handle.joint);
            handle.position.extend(f32::from(is_secondary)).into()
        })
        .collect();
    let handles = make("handles", bytemuck::cast_slice(&handles));
    let plates = PlateBuffers::of(&mut make, &shape.plates, &shape.corners);
    let webs = make("webs", bytemuck::cast_slice(&shape.webs));
    let heads = make("heads", bytemuck::cast_slice(&shape.heads));
    let words = hide_words(studio.seen().hide());
    let hide = make("hide", bytemuck::cast_slice(&words));
    let shape = [
        (0, &segments),
        (2, &scars.chunks),
        (3, &scars.points),
        (5, &plates.plates),
        (6, &plates.corners),
        (7, &webs),
        (8, clay.buffer()),
        (9, &heads),
        (16, &hide),
    ];
    let moved = match MovedSkin::is_needed(studio.seen()) {
        true => MovedSkin::new(device, &gpu.queue, studio.seen()),
        false => map.still().clone(),
    };
    let scar_height = studio.scars().max_relief();
    map.update(gpu, studio.seen(), scar_height, (&shape, &moved), change);
    let rest = [(1, view), (4, &handles), (10, map.buffer()), (14, tiles)];
    let entries = shape.into_iter().chain(rest);
    let entries = entries.map(|(binding, buffer)| wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    });
    let mut entries: Vec<_> = entries.collect();
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("solid"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    for (binding, view) in (11..).zip(map.solid()).chain(moved.views()) {
        entries.push(wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        });
    }
    for (binding, view) in (18..).zip(tint.views()) {
        entries.push(wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        });
    }
    entries.push(wgpu::BindGroupEntry {
        binding: 13,
        resource: wgpu::BindingResource::Sampler(&sampler),
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("viewport"),
        layout: &body_layout(device),
        entries: &entries,
    })
}

#[cfg(test)]
mod tests {
    use flesh_kernel::Brush;

    use super::*;
    use crate::{
        clawed_arm,
        snapshot::{SNAPSHOT, pixels},
    };

    fn gpu() -> Gpu {
        Gpu::open(&wgpu::Instance::default(), None).expect("a graphics device")
    }

    #[test]
    fn two_at_a_time_do_not_get_in_each_others_way() {
        let gpu = gpu();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..200 {
                        gpu.run(gpu.device.create_command_encoder(&Default::default()));
                    }
                });
            }
        });
        assert!(!gpu.is_lost());
    }

    #[test]
    fn work_that_the_card_drops_does_not_count_as_done() {
        let gpu = gpu();
        for _ in 0..2 * Receipts::COUNT + 3 {
            gpu.run(gpu.device.create_command_encoder(&Default::default()));
        }
        assert!(!gpu.is_lost());
        // This one never gets there.
        let mut dropped = gpu.device.create_command_encoder(&Default::default());
        let number = gpu.receipts.ask(&mut dropped);
        assert_ne!(gpu.receipts.read(&gpu.device), Some(number));
    }

    #[test]
    fn a_shared_card_draws_the_same() {
        let studio = Studio::new(clawed_arm());
        let frame = Frame {
            camera: crate::app::first_view(&studio, false),
            size: [240, 180],
            samples: 1,
            show_bones: true,
            bone_strength: 1.0,
            lit_bone: None,
            hot_handle: None,
            tool: Tool::Select,
            ground: None,
            light: Light::default(),
        };
        let mut gpu = gpu();
        let [own, shared] = [false, true].map(|is_shared| {
            gpu.is_shared = is_shared;
            let renderer = Renderer::new(&gpu, crate::snapshot::SNAPSHOT, &studio);
            pixels(&gpu, &renderer, &frame).expect("a picture")
        });
        assert!(own == shared);
        assert!(!gpu.is_lost());
    }

    #[test]
    fn only_what_differs_is_sent() {
        let before = vec![0u8; 2000];
        assert!(changed(&before, &before).is_empty());
        let mut after = before.clone();
        after[600] = 1;
        after[1023] = 1;
        after[1999] = 1;
        assert_eq!(changed(&before, &after), [512..1024, 1536..2000]);
    }

    /// An arm with wrinkles across it in the middle of the image.
    fn wrinkled(camera: &OrbitCamera) -> Studio {
        let mut studio = Studio::new(clawed_arm());
        studio.set_mirror(false);
        let widest = studio.sculpt_width() / studio.brushes().width();
        let mut brushes = studio.brushes();
        brushes.picked = Brush::Crease;
        brushes.set_width(0.004 / widest);
        brushes.set_strength(0.5);
        studio.set_brushes(brushes);
        for i in -3..=3 {
            // At a slant, or every sample along a wrinkle would be as far off.
            let ray = |k: i32| camera.ray(0.2 * i as f32 + 0.004 * (k * i) as f32, 0.04 * k as f32);
            studio.sculpt_press(camera, ray(-10), false, false);
            for k in -9..=10 {
                studio.sculpt_drag(camera.eye(), ray(k));
            }
            studio.sculpt_release();
        }
        studio
    }

    /// The samples in the map know nothing of what is finer than they are.
    #[test]
    fn fine_wrinkles_are_lit_as_they_are() {
        let gpu = match Gpu::open(&wgpu::Instance::default(), None) {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("SKIPPED, no graphics device: {error}");
                return;
            }
        };
        let limb = Studio::new(clawed_arm())
            .flesh()
            .part("elbow")
            .unwrap()
            .posed
            .clone();
        let mut camera = OrbitCamera::framing((limb.start().lerp(limb.end(), 0.5), 0.06));
        let studio = wrinkled(&camera);
        let renderers = [false, true].map(|asks_flesh| {
            let abilities = Abilities {
                asks_flesh,
                ..Abilities::default()
            };
            Renderer::able(&gpu, SNAPSHOT, &studio, abilities, Haste::Waits)
        });
        for turn in [0.0, 0.3] {
            camera.yaw += turn;
            let frame = Frame {
                camera,
                size: [300, 300],
                samples: 1,
                show_bones: false,
                bone_strength: 1.0,
                lit_bone: None,
                hot_handle: None,
                tool: Tool::Pose,
                ground: None,
                light: Light::default(),
            };
            let [quick, exact] = [&renderers[0], &renderers[1]]
                .map(|renderer| pixels(&gpu, renderer, &frame).unwrap());
            let is_other = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 12;
            let count = quick.iter().zip(&exact).filter(is_other).count();
            assert!(
                count < 30,
                "{count} numbers are different after turning by {turn}"
            );
        }
    }

    /// A ray that skims an edge can take more steps than it has. Behind the edge there is flesh.
    #[test]
    fn rays_that_run_out_of_steps_leave_no_holes() {
        let gpu = match Gpu::open(&wgpu::Instance::default(), None) {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("SKIPPED, no graphics device: {error}");
                return;
            }
        };
        let mut studio = Studio::new(clawed_arm());
        // With the hand bent back, the palm is behind its edge.
        for (joint, turn) in [("wrist", 0.6), ("elbow", 0.4)] {
            assert!(
                studio
                    .turn_joint(joint, glam::Quat::from_rotation_z(turn))
                    .is_some(),
                "{joint}"
            );
        }
        // Flesh pressed flat on the ground takes more steps everywhere.
        for on_ground in [false, true] {
            if on_ground {
                let mut floor = studio.standing_on();
                floor.height += 0.02;
                studio.set_floor(floor);
                studio.release_floor();
                assert!(studio.press_flat() && studio.flesh().press().is_some());
            }
            let wrist = studio.flesh().part("wrist").unwrap().posed.end();
            let renderers = [false, true].map(|runs_out| {
                let abilities = Abilities {
                    runs_out,
                    ..Abilities::default()
                };
                Renderer::able(&gpu, SNAPSHOT, &studio, abilities, Haste::Waits)
            });
            for yaw in [1.6, 2.8] {
                let mut camera = OrbitCamera::framing((wrist, 0.16));
                camera.yaw = yaw;
                let frame = Frame {
                    camera,
                    size: [160, 160],
                    samples: 1,
                    show_bones: false,
                    bone_strength: 1.0,
                    lit_bone: None,
                    hot_handle: None,
                    tool: Tool::Pose,
                    ground: None,
                    light: Light::default(),
                };
                // Flesh is far redder than what is behind it.
                let covers = |renderer| -> Vec<bool> {
                    let image = pixels(&gpu, renderer, &frame).unwrap();
                    image
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|pixel| pixel[0] > pixel[2])
                        .collect()
                };
                let [whole, short] = [covers(&renderers[0]), covers(&renderers[1])];
                let flesh = whole.iter().filter(|covers| **covers).count();
                assert!(
                    flesh > 5000,
                    "only {flesh} pixels of flesh at {yaw}, {on_ground}"
                );
                // The outline may be off by a pixel, but nothing further in.
                let is_inside = |i: usize| {
                    let [x, y] = [i % 160, i / 160];
                    (2..158).contains(&x)
                        && (2..158).contains(&y)
                        && (0..25).all(|k| whole[(y + k / 5 - 2) * 160 + x + k % 5 - 2])
                };
                let holes = (0..short.len())
                    .filter(|&i| !short[i] && is_inside(i))
                    .count();
                assert!(
                    holes < 10,
                    "{holes} holes in {flesh} pixels at {yaw}, {on_ground}"
                );
            }
        }
    }
}
