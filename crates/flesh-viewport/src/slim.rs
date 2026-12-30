//! Versions of the shaders without what a creature does not have.
//!
//! On a card, code costs time even where it finds nothing to do. So the sample arm turned almost
//! twice as fast without the code for heads, plates and webs. What can draw everything is
//! always there, and stays in use until a slimmer version is ready, so nothing waits for that,
//! and nobody who adds a first head notices.

use std::thread::JoinHandle;

use flesh_kernel::Field;

use crate::{
    Gpu,
    coming::draw_once,
    map::{MapPrograms, SpaceMap},
    renderer::{Abilities, Body, body_pipeline},
};

/// What a creature has none of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Lacks {
    /// Neither those nor lips that something pulls at.
    pub heads: bool,
    pub eyes: bool,
    pub webs: bool,
    pub plates: bool,
    pub hide: bool,
}

impl Lacks {
    pub fn of(field: &Field) -> Self {
        Self {
            heads: field.heads().is_empty() && field.tugs().is_empty(),
            eyes: field.eyes().is_empty(),
            webs: field.webs().is_empty(),
            plates: field.plates().is_empty(),
            hide: field.hide().is_none(),
        }
    }

    /// Each with its `const` in `field.wgsl`.
    pub fn switches(self) -> [(&'static str, bool); 5] {
        [
            ("HAS_HEADS", self.heads),
            ("HAS_EYES", self.eyes),
            ("HAS_WEBS", self.webs),
            ("HAS_PLATES", self.plates),
            ("HAS_HIDE", self.hide),
        ]
    }

    pub fn count(self) -> usize {
        let switches = self.switches();
        switches.into_iter().filter(|(_, lacks)| *lacks).count()
    }

    /// Whether what leaves this out can draw a creature that lacks `other`.
    pub fn suits(self, other: Self) -> bool {
        let both = self.switches().into_iter().zip(other.switches());
        both.into_iter()
            .all(|((_, is_out), (_, lacks))| !is_out || lacks)
    }
}

/// Which version of the program that draws bodies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Version {
    pub abilities: Abilities,
    pub is_hairy: bool,
}

impl Version {
    fn suits(self, other: Self) -> bool {
        let lacks = other.abilities.lacks;
        let as_other = Abilities {
            lacks,
            ..self.abilities
        };
        self.is_hairy == other.is_hairy
            && as_other == other.abilities
            && self.abilities.lacks.suits(lacks)
    }
}

struct Coming {
    version: Version,
    made: JoinHandle<(wgpu::RenderPipeline, MapPrograms)>,
}

/// Those that there are so far.
#[derive(Default)]
pub(crate) struct Slims {
    ready: Vec<(Version, wgpu::RenderPipeline)>,
    coming: Option<Coming>,
    /// What the card could not make. It is not asked again.
    failed: Vec<Version>,
}

impl Slims {
    /// More than this are hardly ever in use, and each takes some memory.
    const MOST: usize = 6;

    /// The slimmest that draws all of this.
    pub fn find(&self, wanted: Version) -> Option<&wgpu::RenderPipeline> {
        let fitting = self.ready.iter().filter(|(there, _)| there.suits(wanted));
        let slimmest = fitting.max_by_key(|(there, _)| there.abilities.lacks.count());
        slimmest.map(|(_, pipeline)| pipeline)
    }

    /// Makes one for just this on the side, if there is none, and takes what is done. Waits for
    /// that if it `is_patient`. Returns whether there is a new one.
    pub fn follow(
        &mut self,
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        map: &mut SpaceMap,
        wanted: Version,
        is_patient: bool,
    ) -> bool {
        let is_there = self.ready.iter().any(|(there, _)| *there == wanted);
        let is_needed = wanted.abilities.lacks.count() > 0 && !is_there;
        if is_needed && self.coming.is_none() && !self.failed.contains(&wanted) {
            let (gpu, known) = (gpu.clone(), map.slim(wanted.abilities).cloned());
            let made = std::thread::spawn(move || make(&gpu, format, known, wanted));
            self.coming = Some(Coming {
                version: wanted,
                made,
            });
        }
        let is_due = |coming: &mut Coming| is_patient || coming.made.is_finished();
        let Some(Coming { version, made }) = self.coming.take_if(is_due) else {
            return false;
        };
        let Ok((pipeline, programs)) = made.join() else {
            self.failed.push(version);
            return false;
        };
        if self.ready.len() == Self::MOST {
            self.ready.remove(0);
        }
        self.ready.push((version, pipeline));
        map.add_slim(version.abilities, programs, Self::MOST);
        true
    }
}

fn make(
    gpu: &Gpu,
    format: wgpu::TextureFormat,
    known: Option<MapPrograms>,
    Version {
        abilities,
        is_hairy,
    }: Version,
) -> (wgpu::RenderPipeline, MapPrograms) {
    let body = if is_hairy { Body::Hairy } else { Body::Bare };
    let device = &gpu.device;
    let (pipeline, programs) = std::thread::scope(|scope| {
        let programs = scope.spawn(|| known.unwrap_or_else(|| MapPrograms::new(device, abilities)));
        let pipeline = body_pipeline(device, format, body, abilities);
        (pipeline, programs.join().expect("programs for the map"))
    });
    let map = SpaceMap::with(device, programs.clone());
    draw_once(gpu, format, map, (body, pipeline.clone()), abilities);
    (pipeline, programs)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use flesh_creature::Document;

    use super::*;
    use crate::{Frame, Light, OrbitCamera, Renderer, SNAPSHOT, Studio, Tool, clawed_arm, pixels};

    const EYES: Lacks = Lacks {
        heads: false,
        eyes: true,
        webs: false,
        plates: false,
        hide: false,
    };

    #[test]
    fn what_leaves_out_too_much_does_not_suit() {
        let all = Lacks::default();
        let more = Lacks { hide: true, ..EYES };
        assert!(all.suits(all) && all.suits(EYES) && EYES.suits(EYES) && EYES.suits(more));
        assert!(!EYES.suits(all) && !more.suits(EYES));
    }

    /// One renderer goes through several creatures and leaves out what each does not have. What
    /// it draws has to look the same as what one draws that can do everything, also right after
    /// another creature has come and nothing slim is ready for it.
    #[test]
    fn a_slim_version_draws_the_same() {
        let gpu = match Gpu::open(&wgpu::Instance::default(), None) {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("SKIPPED, no graphics device: {error}");
                return;
            }
        };
        let fixture = |name: &str| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
            let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
            studio.finish_clay();
            studio.finish_hide();
            studio
        };
        let arm = Studio::new(clawed_arm());
        let creatures = [
            ("deer", fixture("../flesh-creature/pieces/deer.flesh")),
            ("beast", fixture("tests/fixtures/beast.flesh")),
            ("scales", fixture("tests/fixtures/scaly.flesh")),
        ];
        let [mut slim, mut full] = [(); 2].map(|()| Renderer::new(&gpu, SNAPSHOT, &arm));
        let mut check = |name: &str, studio: &Studio| {
            for renderer in [&mut slim, &mut full] {
                renderer.load(&gpu, studio);
            }
            let frame = Frame {
                camera: OrbitCamera::framing(studio.flesh().bounding_sphere()),
                size: [160, 120],
                samples: 1,
                show_bones: false,
                bone_strength: 1.0,
                lit_bone: None,
                hot_handle: None,
                tool: Tool::Pose,
                ground: None,
                light: Light::default(),
            };
            let whole = pixels(&gpu, &full, &frame).unwrap();
            for is_slim in [false, true] {
                if is_slim {
                    slim.slim_down_now(&gpu);
                    // The map is slim too from now on.
                    slim.load_anew(&gpu, studio);
                }
                let image = pixels(&gpu, &slim, &frame).unwrap();
                let is_other = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 3;
                let count = image.iter().zip(&whole).filter(is_other).count();
                eprintln!("{name}, slim: {is_slim}: {count} numbers are different");
                assert!(
                    count < 20,
                    "{count} numbers of the {name} differ, slim: {is_slim}"
                );
            }
        };
        check("arm", &arm);
        for (name, studio) in &creatures {
            check(name, studio);
        }
        check("arm again", &arm);
    }
}
