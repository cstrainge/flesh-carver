use std::{
    error::Error,
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
};

use crate::{
    Gpu, Renderer, SpaceMap, Studio,
    renderer::{Abilities, Body, body_pipeline},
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
        let device = gpu.device.clone();
        thread::spawn(move || {
            let _ = send_best.send(body_pipeline(
                &device,
                format,
                Body::Bare,
                Abilities::default(),
            ));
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

fn landed<T>(from: &Receiver<T>) -> Result<Option<T>, Box<dyn Error>> {
    match from.try_recv() {
        Ok(thing) => Ok(Some(thing)),
        Err(TryRecvError::Empty) => Ok(None),
        Err(TryRecvError::Disconnected) => {
            Err("the graphics card could not get ready to draw".into())
        }
    }
}
