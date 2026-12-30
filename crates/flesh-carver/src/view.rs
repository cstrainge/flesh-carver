//! The creature in the window, whichever way it gets there.

use std::{
    error::Error,
    sync::Arc,
    time::{Duration, Instant},
};

use flesh_viewport::{
    Coming, Frame, Gpu, Light, OrbitCamera, Pace, Renderer, Small, Studio, clawed_arm,
    portrait::{Easel, Plate, Sitting},
    trip::Shutter,
};
use gpui::{Bounds, NativeView, Pixels, RenderImage, Window};

#[cfg(target_os = "macos")]
use crate::live::Live;
use crate::{copied::Copied, outline::Outline};

/// Something that has changed again within this time is moving. Once nothing has for as long,
/// the creature is drawn sharp.
const REST: Duration = Duration::from_millis(60);
/// The same while a button is held, because a hand that hesitates is about to go on.
const HESITATION: Duration = Duration::from_millis(250);
/// How long to go on with the sharp image before looking whether the hand has moved again.
const SPELL: Duration = Duration::from_millis(10);

/// An image that is not on the screen, and how to draw on it.
pub type Canvas = (wgpu::Texture, wgpu::TextureView);

/// What draws the creature.
pub struct Engine {
    pub gpu: Gpu,
    creature: Renderer,
    /// What draws better than that one, on its way. None once it is there.
    coming: Option<Coming>,
    pace: Pace,
    format: wgpu::TextureFormat,
    sharp: Option<Sharp>,
    outline: Outline,
    /// The small picture for the list of creatures, while it is being drawn.
    easel: Option<Easel>,
}

/// The sharp image, which takes too long to draw at once. It is drawn out of sight, a few rows
/// at a time.
struct Sharp {
    image: wgpu::Texture,
    view: wgpu::TextureView,
    /// What it shows as far as it is done. None if it has to start over.
    frame: Option<Frame>,
    /// How many of its rows are done.
    rows: u32,
    is_done: bool,
}

impl Engine {
    /// Gets ready to draw at once, if only roughly. The first time on a computer that can take
    /// the graphics driver a while, so do it on the side. Go on with
    /// [`improve`](View::improve).
    pub fn warm_up(gpu: Gpu, format: wgpu::TextureFormat) -> Result<Self, Box<dyn Error>> {
        // Any creature will do. The real one is loaded once this is done.
        let studio = Studio::new(clawed_arm());
        let (wake, news) = std::sync::mpsc::channel();
        let coming = Coming::new(&gpu, format, move || {
            // Nobody listens for the second one.
            let _ = wake.send(());
        });
        let mut creature = loop {
            // This ends at the latest when both are done or have failed.
            let is_over = news.recv().is_err();
            if let Some(creature) = coming.start(&gpu, &studio)? {
                break creature;
            }
            if is_over {
                return Err("the graphics card could not get ready to draw".into());
            }
        };
        // On most days both are there right away.
        let is_best = coming.improve(&mut creature)?;
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("warm up"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let frame = Frame {
            camera: flesh_viewport::app::first_view(&studio, false),
            size: [64; 2],
            samples: 1,
            show_bones: true,
            bone_strength: 1.0,
            lit_bone: None,
            hot_handle: None,
            tool: Default::default(),
            ground: None,
            light: Light::default(),
        };
        creature.draw(&gpu, &texture.create_view(&Default::default()), &frame);
        // If it fails, so will the first real image, which is where that is dealt with.
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let pace = Pace::new(&gpu.device, &gpu.queue);
        Ok(Self {
            gpu,
            creature,
            coming: (!is_best).then_some(coming),
            pace,
            format,
            sharp: None,
            outline: Outline::default(),
            easel: None,
        })
    }

    /// Draws as well as it can from now on, if it is ready for that. Returns whether everything
    /// looks different now.
    fn improve(&mut self) -> Result<bool, Box<dyn Error>> {
        let Some(coming) = &self.coming else {
            return Ok(false);
        };
        let is_better = coming.improve(&mut self.creature)?;
        if is_better {
            self.coming = None;
            // What it learned from the rough ones would be too much to ask for.
            self.pace = Pace::new(&self.gpu.device, &self.gpu.queue);
            self.outline.load();
            self.start_over();
        }
        Ok(is_better)
    }

    /// Catches up with a creature that has changed.
    pub fn load(&mut self, studio: &Studio) {
        self.creature.load(&self.gpu, studio);
        self.outline.load();
        self.start_over();
    }

    /// How many of the pixels along each side to draw while something moves.
    pub fn share(&self) -> f32 {
        self.pace.share()
    }

    /// Draws a whole image at once, which has this share of the pixels along each side.
    pub fn draw(&mut self, target: &wgpu::TextureView, frame: &Frame, share: f32) {
        // The renderer cannot go on with the sharp one after that.
        self.start_over();
        if self.coming.is_none() {
            self.creature.slim_down(&self.gpu);
        }
        self.creature
            .draw_at(&self.gpu, target, frame, &mut self.pace, share);
    }

    /// Takes a small picture of the creature for a mark in a recording.
    fn take(&mut self, frame: Frame, shutter: Shutter) {
        let share = (Shutter::WIDTH as f32 / frame.size[0].max(1) as f32).min(1.0);
        let frame = part(frame, share);
        let small = Small::new(&self.gpu, frame.size, self.format);
        self.draw(&small.view(), &frame, share);
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        small.copy(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);
        small.develop(&self.gpu, shutter);
    }

    /// Goes on with the sharp image for a moment, and returns it once it is done. It can be
    /// copied from.
    pub fn sharpen(&mut self, frame: &Frame) -> Option<&wgpu::Texture> {
        let [width, height] = frame.size;
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let sharp = match self.sharp.take() {
            Some(sharp) if sharp.image.size() == size => sharp,
            _ => {
                let image = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("sharp"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                Sharp {
                    view: image.create_view(&Default::default()),
                    image,
                    frame: None,
                    rows: 0,
                    is_done: false,
                }
            }
        };
        let sharp = self.sharp.insert(sharp);
        if sharp.frame != Some(*frame) {
            (sharp.frame, sharp.rows, sharp.is_done) = (Some(*frame), 0, false);
        }
        if !sharp.is_done {
            self.easel = None;
            let until = Some(Instant::now() + SPELL);
            sharp.is_done =
                self.creature
                    .draw_until(&self.gpu, &sharp.view, frame, &mut sharp.rows, until);
        }
        sharp.is_done.then_some(&sharp.image)
    }

    /// Brings the small outline up to date with this view of the creature. Returns when to call
    /// it again, if it is not there yet.
    fn draw_outline(
        &mut self,
        camera: OrbitCamera,
        now: Instant,
        window: &mut Window,
    ) -> Option<Instant> {
        if let Some(old) = self.outline.catch(&self.gpu) {
            // It only takes some memory if that fails.
            let _ = window.drop_image(old);
        }
        if let Err(later) = self.outline.wants(camera, now) {
            return later;
        }
        // The renderer cannot go on with the sharp image after that.
        self.start_over();
        self.outline.draw(&self.gpu, &self.creature, camera, now);
        Some(now)
    }

    /// Goes on for a moment with a small picture of the creature like that. Returns it once
    /// all of it is drawn. Anything else that is drawn meanwhile makes it start over.
    fn portray(&mut self, sitting: Sitting) -> Option<Arc<Plate>> {
        let easel = self.easel.take().filter(|easel| easel.sitting() == sitting);
        let mut easel = easel.unwrap_or_else(|| Easel::new(&self.gpu, &self.creature, sitting));
        if !easel.go_on(&self.gpu, &self.creature, Instant::now() + SPELL) {
            self.easel = Some(easel);
            return None;
        }
        let plate = Arc::new(Plate::default());
        easel.finish(&self.gpu, plate.clone());
        Some(plate)
    }

    /// Something to draw this frame on out of sight, which can be copied from. That is `old`
    /// if it fits.
    pub fn canvas(&self, size: [u32; 2], old: Option<Canvas>) -> Canvas {
        let [width, height] = size;
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if let Some(old) = old.filter(|(image, _)| image.size() == size) {
            return old;
        }
        let image = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("canvas"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = image.create_view(&Default::default());
        (image, view)
    }

    fn start_over(&mut self) {
        self.easel = None;
        if let Some(sharp) = &mut self.sharp {
            sharp.frame = None;
        }
    }
}

pub enum View {
    /// Straight from the graphics device, which GPUI can only do on a Mac so far.
    #[cfg(target_os = "macos")]
    Live(Box<Live>),
    Copied(Box<Copied>),
}

impl View {
    /// Catches up with a creature that has changed.
    pub fn load(&mut self, studio: &Studio) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Live(live) => live.load(studio),
            Self::Copied(copied) => copied.load(studio),
        }
    }

    fn engine(&self) -> &Engine {
        match self {
            #[cfg(target_os = "macos")]
            Self::Live(live) => &live.engine,
            Self::Copied(copied) => &copied.engine,
        }
    }

    fn engine_mut(&mut self) -> &mut Engine {
        match self {
            #[cfg(target_os = "macos")]
            Self::Live(live) => &mut live.engine,
            Self::Copied(copied) => &mut copied.engine,
        }
    }

    /// Whether it only draws roughly so far. Call [`improve`](Self::improve) now and then.
    pub fn is_rough(&self) -> bool {
        self.engine().coming.is_some()
    }

    /// Takes over what the card has got ready since. Returns whether to draw it all again.
    pub fn improve(&mut self) -> Result<bool, Box<dyn Error>> {
        let is_better = self.engine_mut().improve()?;
        if is_better {
            match self {
                #[cfg(target_os = "macos")]
                Self::Live(live) => live.forget(),
                Self::Copied(copied) => copied.forget(),
            }
        }
        Ok(is_better)
    }

    /// See [`Engine::take`].
    pub fn take(&mut self, frame: Frame, shutter: Shutter) {
        self.engine_mut().take(frame, shutter);
    }

    /// See [`Engine::draw_outline`].
    pub fn draw_outline(
        &mut self,
        camera: OrbitCamera,
        now: Instant,
        window: &mut Window,
    ) -> Option<Instant> {
        self.engine_mut().draw_outline(camera, now, window)
    }

    /// See [`Engine::portray`].
    pub fn portray(&mut self, sitting: Sitting) -> Option<Arc<Plate>> {
        self.engine_mut().portray(sitting)
    }

    pub fn outline(&self) -> Option<Arc<RenderImage>> {
        self.engine().outline.image.clone()
    }

    /// Gets ready to draw hair, on the side, because the graphics driver can take a while.
    pub fn expect_hair(&mut self) {
        let engine = self.engine_mut();
        engine.creature.expect_hair(&engine.gpu);
    }

    /// What is not to be seen yet, because the card is getting ready for it.
    pub fn awaits(&self) -> Option<&'static str> {
        let creature = &self.engine().creature;
        if self.is_rough() {
            Some("Still rough. The details are on their way.")
        } else if creature.waits_for_press() {
            Some("Working out where the floor presses the flesh. The first time can take a while.")
        } else if creature.waits_for_more() {
            Some("The hair is on its way. The first time can take a while.")
        } else {
            None
        }
    }

    pub fn waits_for_more(&self) -> bool {
        self.engine().creature.waits_for_more()
    }

    /// Whether more can be drawn now than before, once the creature is loaded again.
    pub fn has_more_come(&self) -> bool {
        self.engine().creature.has_more_come()
    }

    /// How many pictures the card still has to draw or is at.
    pub fn images_ahead(&self) -> usize {
        self.engine().gpu.images_ahead()
    }

    /// How long the program has waited for the card so far.
    pub fn waited(&self) -> Duration {
        self.engine().gpu.waited()
    }

    /// Whether a picture has arrived that the next [`draw`](Self::draw) will show.
    pub fn has_news(&self) -> bool {
        match self {
            #[cfg(target_os = "macos")]
            Self::Live(_) => false,
            Self::Copied(copied) => copied.has_news(),
        }
    }

    /// How many coarse pictures went to the card so far, without waiting for them.
    pub fn sent(&self) -> usize {
        match self {
            #[cfg(target_os = "macos")]
            Self::Live(_) => 0,
            Self::Copied(copied) => copied.sent,
        }
    }

    /// Which graphics card draws, and how.
    pub fn card(&self) -> String {
        let card = self.engine().gpu.adapter.get_info();
        let words = [card.name, card.backend.to_string(), card.driver_info];
        let words: Vec<_> = words.into_iter().filter(|word| !word.is_empty()).collect();
        words.join(", ")
    }

    /// Whether the graphics card has given up. Only a new view helps then.
    pub fn is_lost(&self) -> bool {
        self.engine().gpu.is_lost()
    }

    /// How many of the pixels along each side to draw while something moves.
    pub fn share(&self) -> f32 {
        match self {
            #[cfg(target_os = "macos")]
            Self::Live(live) => live.share(),
            Self::Copied(copied) => copied.share(),
        }
    }

    /// Goes under everything else in the window.
    pub fn element(&self) -> Option<NativeView> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Live(live) => Some(live.element.clone()),
            Self::Copied(_) => None,
        }
    }

    /// Shows the creature in this part of the window. Returns whether to call it again soon,
    /// because it does not show this image yet. If it `is_due`, the card may get this one while
    /// it is still at the last.
    pub fn draw(
        &mut self,
        want: Want,
        is_due: bool,
        area: Bounds<Pixels>,
        window: &mut Window,
    ) -> Result<bool, Box<dyn Error>> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Live(live) => live.draw(want, window.scale_factor()),
            Self::Copied(copied) => copied.draw(want, is_due, area, window),
        }
    }
}

/// Which image of the creature should show now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    /// Drawn at once, with this share of the frame's pixels along each side.
    Soon(Frame, f32),
    /// Drawn bit by bit, while the last one still shows.
    Sharp(Frame),
}

impl Want {
    /// The frame to draw, with as many pixels as it should have.
    pub fn frame(&self) -> Frame {
        match *self {
            Self::Soon(frame, share) => part(frame, share),
            Self::Sharp(frame) => frame,
        }
    }

    /// What there is to draw if this shows now. None if that will do.
    ///
    /// Something sharp does not get coarse only because the hand lets go or presses without
    /// moving, which changes how smooth the edges have to be, or because a mark goes away.
    pub fn after(self, shown: Option<Self>) -> Option<Self> {
        let Some(shown) = shown else {
            return Some(self);
        };
        let (Self::Soon(frame, _) | Self::Sharp(frame)) = self;
        let last = shown.frame();
        let is_as_good = last.samples >= frame.samples;
        if last == self.frame() || (is_as_good && last == with_samples(frame, last.samples)) {
            return None;
        }
        let without_marks = Frame {
            lit_bone: frame.lit_bone.and(last.lit_bone),
            hot_handle: frame.hot_handle.and(last.hot_handle),
            ..last
        };
        if without_marks == with_samples(frame, last.samples) {
            return Some(Self::Sharp(frame));
        }
        Some(self)
    }
}

fn with_samples(frame: Frame, samples: u32) -> Frame {
    Frame { samples, ..frame }
}

/// Decides when the creature is drawn with fewer pixels, to keep up with the hand.
#[derive(Default)]
pub struct Sharpness {
    /// The frame with all its pixels, and what share of them is enough for now.
    last: Option<(Frame, f32)>,
    changed_at: Option<Instant>,
    /// None if it is as sharp as it gets, or about to be.
    sharpens_at: Option<Instant>,
}

impl Sharpness {
    /// The creature itself has changed, so the next frame is a new one in any case.
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// `pace` is the share that is fast enough, and `is_still` is false while something moves
    /// for sure.
    ///
    /// A new frame is never drawn sharp at first, however long nothing has moved: a sharp image
    /// can take so long that the system restarts the graphics card.
    pub fn settle(&mut self, frame: Frame, is_still: bool, pace: f32, now: Instant) -> Want {
        let share = match self.last {
            Some((last, share)) if last == frame => share,
            _ => {
                let has_rested = self.changed_at.is_none_or(|at| now >= at + REST);
                let wait = match is_still {
                    true if has_rested => Duration::ZERO,
                    true => REST,
                    false => HESITATION,
                };
                self.last = Some((frame, pace));
                self.changed_at = Some(now);
                self.sharpens_at = (pace < 1.0).then_some(now + wait);
                return Want::Soon(frame, pace);
            }
        };
        if self.sharpens_at.is_some_and(|at| now >= at) {
            self.sharpens_at = None;
        }
        if share < 1.0 && self.sharpens_at.is_none() {
            Want::Sharp(frame)
        } else {
            Want::Soon(frame, share)
        }
    }

    /// The first picture of a creature, which is sharp at once.
    pub fn begin_with(&mut self, frame: Frame, pace: f32) -> Want {
        *self = Self {
            last: Some((frame, pace)),
            ..Self::default()
        };
        Want::Sharp(frame)
    }

    /// It took that long to draw what it was last settled on. The hand could not have been heard
    /// meanwhile, so that does not count as rest.
    pub fn held_up(&mut self, took: Duration, now: Instant) {
        if self.changed_at == Some(now) {
            self.changed_at = Some(now + took);
            self.sharpens_at = self.sharpens_at.map(|at| at + took);
        }
    }

    /// When to settle it again if nothing else happens.
    pub fn sharpens_at(&self) -> Option<Instant> {
        self.sharpens_at
    }
}

/// The same with this share of the pixels along each side.
fn part(frame: Frame, share: f32) -> Frame {
    let size = frame
        .size
        .map(|side| ((side as f32 * share).round() as u32).clamp(1, side.max(1)));
    Frame { size, ..frame }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(distance: f32) -> Frame {
        let mut camera = flesh_viewport::app::first_view(&Studio::new(clawed_arm()), false);
        camera.distance = distance;
        Frame {
            camera,
            size: [1000, 600],
            samples: 1,
            show_bones: true,
            bone_strength: 1.0,
            lit_bone: None,
            hot_handle: None,
            tool: Default::default(),
            ground: None,
            light: Light::default(),
        }
    }

    fn soon(distance: f32, share: f32) -> Want {
        Want::Soon(frame(distance), share)
    }

    #[test]
    fn it_is_coarse_while_it_moves_and_sharp_once_it_rests() {
        let mut sharpness = Sharpness::default();
        let start = Instant::now();
        let later = |millis| start + Duration::from_millis(millis);
        assert_eq!(part(frame(1.0), 0.5).size, [500, 300]);
        sharpness.settle(frame(1.0), true, 0.5, start);

        let want = sharpness.settle(frame(1.1), true, 0.5, later(16));
        assert_eq!(want, soon(1.1, 0.5));
        assert_eq!(sharpness.sharpens_at(), Some(later(76)));
        // The same view again is not a reason to wait longer, but it has not rested yet.
        let want = sharpness.settle(frame(1.1), true, 0.7, later(50));
        assert_eq!(want, soon(1.1, 0.5));
        let want = sharpness.settle(frame(1.1), true, 0.5, later(76));
        assert_eq!(want, Want::Sharp(frame(1.1)));
        assert_eq!(sharpness.sharpens_at(), None);
        // It goes on with that until something moves.
        let want = sharpness.settle(frame(1.1), true, 0.5, later(90));
        assert_eq!(want, Want::Sharp(frame(1.1)));
        let want = sharpness.settle(frame(1.2), true, 0.5, later(100));
        assert_eq!(want, soon(1.2, 0.5));
    }

    #[test]
    fn a_drag_waits_before_it_is_sharp() {
        let mut sharpness = Sharpness::default();
        let start = Instant::now();
        sharpness.settle(frame(1.0), true, 0.5, start);
        let later = start + Duration::from_secs(5);
        let want = sharpness.settle(frame(1.1), false, 0.5, later);
        assert_eq!(want, soon(1.1, 0.5));
        assert_eq!(sharpness.sharpens_at(), Some(later + HESITATION));
        // Drawing that took longer than the wait, and the hand went on meanwhile.
        let took = Duration::from_millis(400);
        sharpness.held_up(took, later);
        let want = sharpness.settle(frame(1.1), false, 0.5, later + took);
        assert_eq!(want, soon(1.1, 0.5));
        assert_eq!(sharpness.sharpens_at(), Some(later + took + HESITATION));
    }

    #[test]
    fn no_new_image_is_sharp_at_first() {
        let mut sharpness = Sharpness::default();
        let start = Instant::now();
        for (seconds, distance) in [(0, 1.0), (5, 1.1), (10, 1.2)] {
            let now = start + Duration::from_secs(seconds);
            let want = sharpness.settle(frame(distance), true, 0.35, now);
            assert_eq!(want, soon(distance, 0.35));
            // Nothing was moving, so it does not have to wait.
            let want = sharpness.settle(frame(distance), true, 0.35, now);
            assert_eq!(want, Want::Sharp(frame(distance)));
        }
        // The same view of a creature that has changed.
        sharpness.reset();
        let now = start + Duration::from_secs(15);
        let want = sharpness.settle(frame(1.2), true, 0.35, now);
        assert_eq!(want, soon(1.2, 0.35));
    }

    #[test]
    fn a_fast_card_has_nothing_to_sharpen() {
        let mut sharpness = Sharpness::default();
        let start = Instant::now();
        for seconds in [0, 5] {
            let now = start + Duration::from_secs(seconds);
            let want = sharpness.settle(frame(1.0), true, 1.0, now);
            assert_eq!(want, Want::Soon(frame(1.0), 1.0));
            assert_eq!(sharpness.sharpens_at(), None);
        }
    }
    #[test]
    fn letting_go_keeps_it_sharp() {
        let held = frame(1.0);
        let free = with_samples(held, 2);
        let sharp = Some(Want::Sharp(held));
        assert_eq!(Want::Soon(free, 0.5).after(sharp), Some(Want::Sharp(free)));
        assert_eq!(Want::Sharp(free).after(sharp), Some(Want::Sharp(free)));
        // A press that does not move anything has nothing to draw at all.
        let smooth = Some(Want::Sharp(free));
        assert_eq!(Want::Soon(held, 0.5).after(smooth), None);
        assert_eq!(Want::Sharp(held).after(smooth), None);
        // If it was still coarse, there is nothing to keep.
        let coarse = Some(Want::Soon(held, 0.5));
        let want = Want::Soon(free, 0.5);
        assert_eq!(want.after(coarse), Some(want));
        assert_eq!(want.after(None), Some(want));
    }

    #[test]
    fn a_mark_goes_away_without_a_coarse_image() {
        let plain = frame(1.0);
        let marked = Frame {
            lit_bone: Some(Default::default()),
            hot_handle: Some(3),
            ..plain
        };
        let want = Want::Soon(plain, 0.5);
        let sharp = Some(Want::Sharp(marked));
        assert_eq!(want.after(sharp), Some(Want::Sharp(plain)));
        // One that is new has to show at once.
        let want = Want::Soon(marked, 0.5);
        assert_eq!(want.after(Some(Want::Sharp(plain))), Some(want));
        let other = Frame {
            hot_handle: Some(4),
            ..marked
        };
        let want = Want::Soon(other, 0.5);
        assert_eq!(want.after(sharp), Some(want));
    }

    #[test]
    fn moving_gets_coarse_and_the_same_again_draws_nothing() {
        let sharp = Some(Want::Sharp(frame(1.0)));
        assert_eq!(soon(1.1, 0.5).after(sharp), Some(soon(1.1, 0.5)));
        assert_eq!(Want::Sharp(frame(1.0)).after(sharp), None);
        assert_eq!(soon(1.1, 0.5).after(Some(soon(1.1, 0.5))), None);
        // On a fast card everything is drawn at once, and that is sharp too.
        let whole = Some(soon(1.0, 1.0));
        assert_eq!(Want::Sharp(frame(1.0)).after(whole), None);
    }
}
