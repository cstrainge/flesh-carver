//! Small pictures of creatures, for the list of those to open. Each shows the creature by
//! itself on nothing, so that whatever is under it can change without drawing it again.
//!
//! They are kept in the cache folder of the system, under the number of what is in the file.
//! So a file that has changed never shows how it looked before, wherever it goes. Any of them
//! can vanish at any time. Other programs may read them too, so a change to the names or to
//! what they show needs another [`FOLDER`].

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime},
};

use crate::{
    Gpu, Light, OrbitCamera, Renderer, Small, Studio, base_clay, larder, outside,
    snapshot::png_with,
};

/// In the folder for everything that is kept only to save time. The Mac app looks in there for
/// Finder: packaging/mac/preview.
const FOLDER: &str = "Portraits/v1";
/// How many pixels the longer side of one has.
const SIDE: u32 = 512;
/// How many it is drawn with. Most creatures leave a lot of room around them, which is cut off,
/// and the rest makes the edges smooth.
const CANVAS: u32 = 1280;
/// From the front, and from slightly above.
const PITCH: f32 = 0.25;
/// How long one stays that nobody has looked at.
const LONGEST: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// How many bytes all of them can take up.
const MOST: u64 = 100 << 20;

/// Where a creature is looked at from: halfway between its front and its side, with all of it
/// in sight.
pub fn view(studio: &Studio) -> OrbitCamera {
    let (target, radius) = studio.seen().bounding_sphere();
    // As far away as the ball around it needs, and a little more.
    let slope = OrbitCamera::HALF_HEIGHT;
    let away = (1.0 + slope * slope).sqrt() / slope;
    OrbitCamera {
        target,
        yaw: std::f32::consts::FRAC_PI_4,
        pitch: PITCH,
        distance: 1.02 * radius * away,
    }
}

/// What a picture shows besides the creature itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sitting {
    pub camera: OrbitCamera,
    /// The color of clay that nobody has painted. It is a preference, so the file says nothing
    /// about it, and the picture has to.
    pub clay: [u8; 3],
}

/// Under what the clay is noted in the picture.
const CLAY: &str = "Clay";
/// Raise this when creatures come to look different by themselves, such as with other claws or
/// eyes. Then the pictures are made again.
pub(crate) const LOOK: &str = "2";

/// The note about how unpainted things look in a picture.
pub(crate) fn note(clay: [u8; 3]) -> String {
    format!("{} {LOOK}", base_clay::text(clay))
}

/// One that is being drawn, a little at a time.
pub struct Easel {
    sitting: Sitting,
    /// Its colors, and where it is.
    sheets: [Small; 2],
    done: [u32; 2],
}

impl Easel {
    pub fn new(gpu: &Gpu, renderer: &Renderer, sitting: Sitting) -> Self {
        let sheet = || Small::new(gpu, [CANVAS; 2], renderer.format());
        Self {
            sitting,
            sheets: [sheet(), sheet()],
            done: [0; 2],
        }
    }

    pub fn sitting(&self) -> Sitting {
        self.sitting
    }

    /// Goes on until then, and returns whether that was all of it. Nothing else can be drawn
    /// with this renderer in between.
    pub fn go_on(&mut self, gpu: &Gpu, renderer: &Renderer, until: Instant) -> bool {
        let camera = self.sitting.camera;
        let light = Light::following(&camera);
        let mut parts = self.sheets.iter().zip(&mut self.done).zip([false, true]);
        parts.all(|((sheet, done), is_outline)| {
            let look = (camera, light, is_outline);
            renderer.portray(gpu, &sheet.view(), look, CANVAS, done, until)
        })
    }

    /// Hands it over once the graphics card is done, without waiting for that.
    pub fn finish(self, gpu: &Gpu, plate: Arc<Plate>) {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for sheet in &self.sheets {
            sheet.copy(&mut encoder);
        }
        gpu.queue.submit([encoder.finish()]);
        let gpu = gpu.device.clone();
        let clay = note(self.sitting.clay);
        std::thread::spawn(move || {
            let [colors, cover] = self.sheets.map(|sheet| sheet.read(&gpu));
            let cut = colors
                .zip(cover)
                .and_then(|(colors, cover)| cut_out(&colors, &cover, CANVAS as usize));
            if let Some((size, pixels)) = cut
                && let Ok(png) = png_with(size, &pixels, &[(CLAY, &clay)])
            {
                plate.expose(png);
            }
        });
    }
}

/// Only the creature, without the room around it and with smooth edges. None if there is
/// nothing in the picture.
fn cut_out(colors: &[u8], cover: &[u8], side: usize) -> Option<([u32; 2], Vec<u8>)> {
    let is_there = |x: usize, y: usize| cover[4 * (y * side + x) + 3] > 127;
    let mut low = [side; 2];
    let mut high = [0; 2];
    for y in 0..side {
        for x in (0..side).filter(|x| is_there(*x, y)) {
            low = [low[0].min(x), low[1].min(y)];
            high = [high[0].max(x + 1), high[1].max(y + 1)];
        }
    }
    if high[0] == 0 {
        return None;
    }
    let from = [high[0] - low[0], high[1] - low[1]];
    // Never larger than it was drawn.
    let step = (from[0].max(from[1]) as f32 / SIDE as f32).max(1.0);
    let size = from.map(|side| ((side as f32 / step).round() as usize).max(1));
    let light: Vec<f32> = (0..=255)
        .map(|v| {
            let v = v as f32 / 255.0;
            match v <= 0.04045 {
                true => v / 12.92,
                false => ((v + 0.055) / 1.055).powf(2.4),
            }
        })
        .collect();
    let shown = |v: f32| {
        let v = match v <= 0.003_130_8 {
            true => v * 12.92,
            false => 1.055 * v.powf(1.0 / 2.4) - 0.055,
        };
        (v * 255.0).round() as u8
    };
    // Which pixels go into one, and how much of each.
    let into = |axis: usize, to: usize| {
        let each = from[axis] as f32 / size[axis] as f32;
        let [start, end] = [to as f32 * each, (to + 1) as f32 * each];
        let last = (end.ceil() as usize).min(from[axis]);
        let corner = low[axis];
        (start as usize..last).map(move |i| {
            let part = end.min((i + 1) as f32) - start.max(i as f32);
            (corner + i, part.max(0.0))
        })
    };
    let mut pixels = Vec::with_capacity(4 * size[0] * size[1]);
    for y in 0..size[1] {
        for x in 0..size[0] {
            let (mut sum, mut there, mut all) = ([0.0; 3], 0.0, 0.0);
            for (y, high) in into(1, y) {
                for (x, wide) in into(0, x) {
                    let part = high * wide;
                    all += part;
                    if is_there(x, y) {
                        there += part;
                        let at = 4 * (y * side + x);
                        for (sum, v) in sum.iter_mut().zip(&colors[at..]) {
                            *sum += part * light[usize::from(*v)];
                        }
                    }
                }
            }
            pixels.extend(sum.map(|sum| shown(sum / f32::max(there, 1e-9))));
            pixels.push((255.0 * there / all).round() as u8);
        }
    }
    Some((size.map(|side| side as u32), pixels))
}

/// What a picture is taken on. It can be developed and get its name in either order.
#[derive(Default)]
pub struct Plate(Mutex<Exposure>);

#[derive(Default)]
struct Exposure {
    png: Option<Arc<[u8]>>,
    /// Where it goes, and the file with the creature.
    file: Option<[PathBuf; 2]>,
}

impl Plate {
    pub(crate) fn expose(&self, png: Vec<u8>) {
        let png: Arc<[u8]> = png.into();
        let file = {
            let mut inside = self.0.lock().expect("nobody panics");
            inside.png = Some(png.clone());
            inside.file.take()
        };
        if let Some([file, creature]) = file {
            write(&file, &png);
            outside::show(&creature, &png);
        }
    }

    /// Keeps it in this file, now or as soon as it is developed, and shows it to file managers.
    /// The writing happens on the side.
    pub fn keep_in(&self, file: PathBuf, creature: PathBuf) -> Option<JoinHandle<()>> {
        let mut inside = self.0.lock().expect("nobody panics");
        let Some(png) = inside.png.clone() else {
            inside.file = Some([file, creature]);
            return None;
        };
        Some(std::thread::spawn(move || {
            write(&file, &png);
            outside::show(&creature, &png);
        }))
    }
}

/// Where the picture goes of a creature with this in its file.
pub(crate) fn place(text: &[u8]) -> Option<PathBuf> {
    Some(folder()?.join(name(text)))
}

/// What other programs have to work out as well, so it is a simple number: FNV-1a with 64 bits.
fn name(text: &[u8]) -> String {
    let number = text.iter().fold(0xcbf2_9ce4_8422_2325_u64, |number, byte| {
        (number ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{number:016x}.png")
}

fn folder() -> Option<PathBuf> {
    Some(larder::caches()?.join(FOLDER))
}

/// The picture of a creature as its file is now, if there is one.
pub(crate) fn of(creature: &Path) -> Option<Arc<[u8]>> {
    look_at(&place(&fs::read(creature).ok()?)?)
}

/// Shows one that is there already to file managers. The file may have moved since.
pub(crate) fn show_outside(picture: PathBuf, creature: PathBuf) {
    std::thread::spawn(move || {
        if let Some(png) = look_at(&picture) {
            outside::show(&creature, &png);
        }
    });
}

/// Reads a picture, and notes that somebody wanted to see it.
pub(crate) fn look_at(picture: &Path) -> Option<Arc<[u8]>> {
    let png = fs::read(picture).ok()?;
    if let Ok(file) = fs::File::options().append(true).open(picture) {
        let _ = file.set_modified(SystemTime::now());
    }
    Some(png.into())
}

/// Whether there is a picture with this clay in it, and with claws and eyes as they are now. One from before that was noted may show
/// anything.
pub(crate) fn shows(picture: &Path, clay: [u8; 3]) -> bool {
    let noted = || {
        let file = io::BufReader::new(fs::File::open(picture).ok()?);
        let reader = png::Decoder::new(file).read_info().ok()?;
        let mut notes = reader.info().uncompressed_latin1_text.iter();
        Some(notes.find(|note| note.keyword == CLAY)?.text.clone())
    };
    noted() == Some(note(clay))
}

fn write(file: &Path, png: &[u8]) {
    let Some(folder) = file.parent() else {
        return;
    };
    // Whoever looks meanwhile must not find half of it.
    let draft = file.with_extension(format!("{}.draft", std::process::id()));
    let is_written = fs::create_dir_all(folder)
        .and_then(|()| fs::write(&draft, png))
        .and_then(|()| fs::rename(&draft, file));
    if is_written.is_err() {
        let _ = fs::remove_file(&draft);
    }
    tidy(folder, SystemTime::now(), MOST);
}

/// Throws out the pictures in a folder that nobody has looked at for a long time, and then the
/// oldest until the rest are not too much.
pub(crate) fn tidy(folder: &Path, now: SystemTime, most: u64) {
    let mut files: Vec<_> = pictures(folder)
        .filter_map(|path| {
            let about = path.metadata().ok()?;
            Some((about.modified().ok()?, about.len(), path))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    for (seen, size, path) in files {
        let is_forgotten = now.duration_since(seen).is_ok_and(|ago| ago > LONGEST);
        if !is_forgotten && total <= most {
            break;
        }
        let _ = fs::remove_file(path);
        total -= size;
    }
}

/// Also those that were never finished.
fn pictures(folder: &Path) -> impl Iterator<Item = PathBuf> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    files.map(|file| file.path()).filter(|path| {
        path.extension()
            .is_some_and(|end| end == "png" || end == "draft")
    })
}

/// Throws out all pictures that can be made again, and returns how many bytes they had.
pub fn empty() -> io::Result<u64> {
    let mut freed = 0;
    for folder in folders() {
        freed += clear(&folder)?;
    }
    Ok(freed)
}

/// How many bytes those have. This asks the disk about each one.
pub fn size() -> u64 {
    let all = folders().flat_map(|folder| pictures(&folder).collect::<Vec<_>>());
    all.filter_map(|picture| Some(picture.metadata().ok()?.len()))
        .sum()
}

fn folders() -> impl Iterator<Item = PathBuf> {
    [folder(), crate::prefabs::pictures()].into_iter().flatten()
}

pub(crate) fn clear(folder: &Path) -> io::Result<u64> {
    let mut freed = 0;
    for picture in pictures(folder) {
        let size = picture.metadata().map_or(0, |about| about.len());
        match fs::remove_file(picture) {
            Ok(()) => freed += size,
            // Somebody else was faster.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_name_is_the_same_everywhere() {
        // From the page about FNV by the people who made it up.
        assert_eq!(name(b""), "cbf29ce484222325.png");
        assert_eq!(name(b"a"), "af63dc4c8601ec8c.png");
        assert_eq!(name(b"foobar"), "85944171f73967e8.png");
    }

    #[test]
    fn only_the_creature_is_left_with_smooth_edges() {
        // Red, two columns wide and three rows high, on blue.
        let side = 8;
        let (mut colors, mut cover) = (Vec::new(), Vec::new());
        for y in 0..side {
            for x in 0..side {
                let is_there = (3..5).contains(&x) && (2..5).contains(&y);
                colors.extend(if is_there {
                    [200, 0, 0, 255]
                } else {
                    [0, 0, 200, 255]
                });
                cover.extend([255, 255, 255, if is_there { 255 } else { 0 }]);
            }
        }
        let (size, pixels) = cut_out(&colors, &cover, side).unwrap();
        assert_eq!(size, [2, 3]);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|it| *it == [200, 0, 0, 255])
        );
        assert!(cut_out(&colors, &vec![0; cover.len()], side).is_none());

        // A larger one with a slanted edge: what is half covered is as red as the rest.
        let side = 1280;
        let (mut colors, mut cover) = (Vec::new(), Vec::new());
        for y in 0..side {
            for x in 0..side {
                let is_there = x <= y;
                colors.extend(if is_there {
                    [200, 0, 0, 255]
                } else {
                    [0, 0, 200, 255]
                });
                cover.extend([0, 0, 0, if is_there { 255 } else { 0 }]);
            }
        }
        let (size, pixels) = cut_out(&colors, &cover, side).unwrap();
        assert_eq!(size, [SIDE; 2]);
        let pixels = pixels.as_chunks::<4>().0;
        assert!(pixels.iter().any(|it| (50..200).contains(&it[3])));
        let seen = pixels.iter().filter(|it| it[3] > 0);
        assert!(seen.clone().all(|it| it[0].abs_diff(200) < 2 && it[2] == 0));
    }

    #[test]
    fn a_plate_is_kept_whichever_comes_first() {
        let folder = scratch("plates");
        let [early, late] = ["early.png", "late.png"].map(|name| folder.join(name));
        let plate = Plate::default();
        assert!(plate.keep_in(early.clone(), PathBuf::new()).is_none());
        assert!(!early.exists());
        plate.expose(b"creature".to_vec());
        assert_eq!(fs::read(&early).unwrap(), b"creature");
        plate
            .keep_in(late.clone(), PathBuf::new())
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(look_at(&late).as_deref(), Some(&b"creature"[..]));
        assert_eq!(pictures(&folder).count(), 2, "no drafts are left");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_nobody_looks_at_goes_and_so_does_what_is_too_much() {
        let folder = scratch("tidy");
        let now = SystemTime::now();
        let day = Duration::from_secs(24 * 60 * 60);
        for (name, days) in [("a", 40), ("b", 20), ("c", 10), ("d", 0)] {
            let path = folder.join(format!("{name}.png"));
            fs::write(&path, [0; 100]).unwrap();
            let file = fs::File::options().append(true).open(path).unwrap();
            file.set_modified(now - day * days).unwrap();
        }
        fs::write(folder.join("notes.txt"), "not a picture").unwrap();
        let left = || {
            let mut left: Vec<_> = pictures(&folder)
                .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
                .collect();
            left.sort();
            left.concat()
        };
        tidy(&folder, now, 1000);
        assert_eq!(left(), "bcd");
        // Looking at one keeps it.
        look_at(&folder.join("b.png")).unwrap();
        tidy(&folder, now, 250);
        assert_eq!(left(), "bd");
        assert_eq!(clear(&folder).unwrap(), 200);
        assert_eq!(left(), "");
        assert!(folder.join("notes.txt").exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_creature_is_cut_out_whole_a_little_at_a_time() {
        let gpu = Gpu::open(&wgpu::Instance::default(), None).unwrap();
        let studio = Studio::new(crate::clawed_arm());
        let renderer = Renderer::for_pictures(&gpu, &studio);
        let mut easel = Easel::new(
            &gpu,
            &renderer,
            Sitting {
                camera: view(&studio),
                clay: [1, 2, 3],
            },
        );
        let mut bites = 1;
        while !easel.go_on(&gpu, &renderer, Instant::now()) {
            bites += 1;
        }
        assert!(bites > 4, "the window goes on in between");
        let folder = scratch("cut-out");
        let file = folder.join("arm.png");
        let plate = Arc::new(Plate::default());
        assert!(plate.keep_in(file.clone(), PathBuf::new()).is_none());
        easel.finish(&gpu, plate);
        let start = Instant::now();
        while !file.exists() && start.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(shows(&file, [1, 2, 3]) && !shows(&file, base_clay::STANDARD));
        assert!(!shows(&folder.join("none.png"), [1, 2, 3]));
        let decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(&file).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let about = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(about.width.max(about.height), SIDE);
        let pixels = pixels.as_chunks::<4>().0;
        let share = |what: &dyn Fn(u8) -> bool| {
            pixels.iter().filter(|it| what(it[3])).count() as f32 / pixels.len() as f32
        };
        assert!(share(&|alpha| alpha == 255) > 0.1);
        assert!(share(&|alpha| alpha == 0) > 0.1);
        fs::remove_dir_all(folder).unwrap();
    }
}
