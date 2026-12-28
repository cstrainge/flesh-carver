//! The creature in the window, whichever way it gets there.

use std::{
    error::Error,
    time::{Duration, Instant},
};

use flesh_viewport::{Frame, Gpu, Pace, Renderer, Studio, clawed_arm};
use gpui::{Bounds, NativeView, Pixels, Window};

use crate::copied::Copied;
#[cfg(target_os = "macos")]
use crate::live::Live;

/// How long nothing has to move before the creature is drawn sharp.
const REST: Duration = Duration::from_millis(200);

/// What draws the creature.
pub struct Engine {
    pub gpu: Gpu,
    pub creature: Renderer,
    pub pace: Pace,
}

impl Engine {
    /// Gets everything ready to draw at once. The first time on a computer that can take the
    /// graphics driver a while, so do it on the side.
    pub fn warm_up(gpu: Gpu, format: wgpu::TextureFormat) -> Self {
        // Any creature will do. The real one is loaded once this is done.
        let studio = Studio::new(clawed_arm());
        let creature = Renderer::new(&gpu, format, &studio);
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
        };
        creature.draw(&gpu, &texture.create_view(&Default::default()), &frame);
        // If it fails, so will the first real image, which is where that is dealt with.
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let pace = Pace::new(&gpu.device, &gpu.queue);
        Self {
            gpu,
            creature,
            pace,
        }
    }

    /// Draws the creature with this share of the pixels along each side. With fewer than all
    /// it is moving, and hair gets rough edges to keep up.
    pub fn draw(&mut self, view: &wgpu::TextureView, frame: &Frame, share: f32) {
        let is_moving = share < 1.0;
        self.creature
            .draw_at(&self.gpu, view, frame, is_moving, &mut self.pace, share);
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

    /// Gets ready to draw hair, on the side, because the graphics driver can take a while.
    pub fn expect_hair(&mut self) {
        let engine = match self {
            #[cfg(target_os = "macos")]
            Self::Live(live) => &mut live.engine,
            Self::Copied(copied) => &mut copied.engine,
        };
        engine.creature.expect_hair(&engine.gpu);
    }

    pub fn waits_for_hair(&self) -> bool {
        self.engine().creature.waits_for_hair()
    }

    /// Whether hair can be drawn now that could not before, once the creature is loaded again.
    pub fn has_hair_come(&self) -> bool {
        self.engine().creature.has_hair_come()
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
    /// because it does not show this frame yet.
    pub fn draw(
        &mut self,
        frame: Frame,
        share: f32,
        area: Bounds<Pixels>,
        window: &mut Window,
    ) -> Result<bool, Box<dyn Error>> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Live(live) => live.draw(frame, share, window.scale_factor()),
            Self::Copied(copied) => copied.draw(frame, share, area, window),
        }
    }
}

/// Decides when the creature is drawn with fewer pixels, to keep up with the hand.
#[derive(Default)]
pub struct Sharpness {
    /// What it was decided for.
    frame: Option<Frame>,
    share: f32,
    changed_at: Option<Instant>,
}

impl Sharpness {
    /// The creature itself has changed, so the next frame is a new one in any case.
    pub fn reset(&mut self) {
        self.frame = None;
    }

    /// Returns the frame with as many pixels as it should have, and what share of them that
    /// is along each side. `pace` is the share that is fast enough, and `is_still` is false
    /// while something moves for sure.
    pub fn settle(
        &mut self,
        frame: Frame,
        is_still: bool,
        pace: f32,
        now: Instant,
    ) -> (Frame, f32) {
        let has_rested = self.changed_at.is_none_or(|at| now >= at + REST);
        if self.frame != Some(frame) {
            self.share = if is_still && has_rested { 1.0 } else { pace };
            self.frame = Some(frame);
            self.changed_at = Some(now);
        } else if has_rested {
            self.share = 1.0;
        }
        let share = self.share;
        let size = frame
            .size
            .map(|side| ((side as f32 * share).round() as u32).clamp(1, side.max(1)));
        (Frame { size, ..frame }, share)
    }

    /// When it gets sharp if nothing else happens.
    pub fn sharpens_at(&self) -> Option<Instant> {
        self.changed_at
            .filter(|_| self.share < 1.0)
            .map(|at| at + REST)
    }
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
        }
    }

    #[test]
    fn it_is_coarse_while_it_moves_and_sharp_once_it_rests() {
        let mut sharpness = Sharpness::default();
        let start = Instant::now();
        let later = |millis| start + Duration::from_millis(millis);
        assert_eq!(sharpness.settle(frame(1.0), true, 0.5, start).1, 1.0);
        assert_eq!(sharpness.sharpens_at(), None);

        let (part, share) = sharpness.settle(frame(1.1), true, 0.5, later(16));
        assert_eq!((part.size, share), ([500, 300], 0.5));
        assert_eq!(sharpness.sharpens_at(), Some(later(216)));
        // The same view again is not a reason to stay coarse, but it has not rested yet.
        assert_eq!(sharpness.settle(frame(1.1), true, 0.5, later(100)).1, 0.5);
        let (part, share) = sharpness.settle(frame(1.1), true, 0.5, later(216));
        assert_eq!((part.size, share), ([1000, 600], 1.0));
        assert_eq!(sharpness.sharpens_at(), None);
    }

    #[test]
    fn a_drag_is_coarse_from_its_first_image() {
        let mut sharpness = Sharpness::default();
        let start = Instant::now();
        sharpness.settle(frame(1.0), true, 0.5, start);
        let much_later = start + Duration::from_secs(5);
        assert_eq!(sharpness.settle(frame(1.1), false, 0.5, much_later).1, 0.5);
    }
}
