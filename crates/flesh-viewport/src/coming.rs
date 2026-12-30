use std::{
    error::Error,
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
};

use crate::{
    Frame, Gpu, Light, Renderer, Small, SpaceMap, Studio, Tool,
    app::first_view,
    demo::clawed_arm,
    renderer::{Abilities, Body, Haste, body_pipeline},
};

/// A [`Renderer`] on its way. The first time ever, or after an update, a graphics card can
/// take most of a minute to get ready, and a window must not hang for that. This does it on
/// the side. After a few seconds there is one that draws roughly, and later it gets better.
pub struct Coming {
    format: wgpu::TextureFormat,
    rough: Receiver<(SpaceMap, wgpu::RenderPipeline)>,
    best: Receiver<wgpu::RenderPipeline>,
}

impl Coming {
    /// Starts. Calls `wake` from another thread each time there is something new.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        wake: impl Fn() + Clone + Send + 'static,
    ) -> Self {
        let (send_rough, rough) = channel();
        let (send_best, best) = channel();
        // It does not matter if nobody waits for them any more.
        let (device, wake_too) = (gpu.device.clone(), wake.clone());
        thread::spawn(move || {
            let quick = body_pipeline(&device, format, Body::Quick, Abilities::default());
            let _ = send_rough.send((SpaceMap::new(&device), quick));
            wake_too();
        });
        let gpu = gpu.clone();
        thread::spawn(move || {
            let best = body_pipeline(&gpu.device, format, Body::Bare, Abilities::default());
            let (map, program) = (SpaceMap::new(&gpu.device), (Body::Bare, best.clone()));
            draw_once(&gpu, format, map, program, Abilities::default());
            let _ = send_best.send(best);
            wake();
        });
        Self {
            format,
            rough,
            best,
        }
    }

    /// The renderer, as soon as there is one. Go on with [`improve`](Self::improve).
    pub fn start(&self, gpu: &Gpu, studio: &Studio) -> Result<Option<Renderer>, Box<dyn Error>> {
        let made = landed(&self.rough)?;
        Ok(made.map(|(map, quick)| {
            Renderer::with(
                gpu,
                self.format,
                studio,
                map,
                (Body::Quick, quick),
                Abilities::default(),
                Haste::Hurries,
            )
        }))
    }

    /// Whether that draws as well as it can from now on.
    pub fn improve(&self, renderer: &mut Renderer) -> Result<bool, Box<dyn Error>> {
        let best = landed(&self.best)?;
        let is_done = best.is_some();
        if let Some(best) = best {
            renderer.set_bald(best);
        }
        Ok(is_done)
    }
}

/// Some drivers only get a pipeline ready when it draws for the first time. This is that time,
/// so that no window has to wait for it.
pub(crate) fn draw_once(
    gpu: &Gpu,
    format: wgpu::TextureFormat,
    map: SpaceMap,
    program: (Body, wgpu::RenderPipeline),
    abilities: Abilities,
) {
    let studio = Studio::new(clawed_arm());
    let renderer = Renderer::with(gpu, format, &studio, map, program, abilities, Haste::Stays);
    let side = 8;
    let small = Small::new(gpu, [side; 2], format);
    let frame = Frame {
        camera: first_view(&studio, false),
        size: [side; 2],
        samples: 1,
        show_bones: false,
        bone_strength: 0.0,
        lit_bone: None,
        hot_handle: None,
        tool: Tool::default(),
        ground: None,
        light: Light::default(),
    };
    // It waits until that is done.
    renderer.draw(gpu, &small.view(), &frame);
}

fn landed<T>(from: &Receiver<T>) -> Result<Option<T>, Box<dyn Error>> {
    match from.try_recv() {
        Ok(thing) => Ok(Some(thing)),
        Err(TryRecvError::Empty) => Ok(None),
        Err(TryRecvError::Disconnected) => {
            Err("the graphics card could not get ready to draw".into())
        }
    }
}
