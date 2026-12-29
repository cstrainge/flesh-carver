//! Keeps the clay of saved creatures, so that opening one does not take doing all of its
//! strokes again.
//!
//! This is only ever a shortcut. The files of the creature hold everything, and whatever
//! is not exactly right in here is not used. There is one file for each creature, and
//! the ones that have not been used for longest go when there are too many.

use std::{
    fmt::{self, Debug, Write as _},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{Read, Write as _},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use flesh_kernel::{Clay, Field, Scar};
use rayon::prelude::*;

/// How many bytes all of them can take up.
const MOST: u64 = 2 << 30;
/// Before the first piece: what it is for, and how many pieces there are.
const HEAD: usize = 16;

/// Where the clay of one creature is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    file: PathBuf,
}

impl Shelf {
    /// `creature` is its file.
    pub fn new(folder: &Path, creature: &Path) -> Self {
        let creature = fs::canonicalize(creature).unwrap_or_else(|_| creature.to_owned());
        let mut hasher = DefaultHasher::new();
        creature.hash(&mut hasher);
        let name = format!("{:016x}.clay", hasher.finish());
        Self {
            file: folder.join(name),
        }
    }

    /// The clay that these strokes make on this body, if it is what was kept last.
    pub fn take(&self, rest: &Field, strokes: &[Vec<Scar>]) -> Option<Clay> {
        let bytes = fs::read(&self.file).ok()?;
        let number = |at: usize| Some(u64::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
        if number(0)? != label(rest, strokes)? {
            return None;
        }
        let count = usize::try_from(number(8)?).ok()?;
        let mut pieces = Vec::new();
        let mut at = HEAD;
        for _ in 0..count {
            let size = usize::try_from(number(at)?).ok()?;
            at += 8;
            pieces.push(bytes.get(at..at.checked_add(size)?)?);
            at += size;
        }
        let clay = Clay::unpack(rest, strokes, count, |i| {
            let mut piece = Vec::new();
            let mut decoder = DeflateDecoder::new(*pieces.get(i)?);
            decoder.read_to_end(&mut piece).ok()?;
            Some(piece)
        })?;
        // The one used last goes last.
        if let Ok(file) = fs::File::options().append(true).open(&self.file) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(clay)
    }

    /// Keeps the clay that these strokes make on this body, unless `is_off` says to stop.
    /// It is no loss if that does not work.
    pub fn put(&self, clay: &Clay, rest: &Field, strokes: &[Vec<Scar>], is_off: &AtomicBool) {
        // One at a time, or they would write into each other's files.
        static WRITING: Mutex<()> = Mutex::new(());
        let _turn = WRITING.lock();
        let Some(label) = label(rest, strokes) else {
            return;
        };
        let pack = |i| {
            if is_off.load(Ordering::Relaxed) {
                return None;
            }
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
            encoder.write_all(&clay.pack(i)).ok()?;
            encoder.finish().ok()
        };
        let pieces: Option<Vec<_>> = (0..clay.pieces()).into_par_iter().map(pack).collect();
        let Some(pieces) = pieces else {
            return;
        };
        // Nobody finds half a file.
        let half = self.file.with_extension("half");
        let write = || -> std::io::Result<()> {
            if let Some(folder) = self.file.parent() {
                fs::create_dir_all(folder)?;
            }
            let mut file = std::io::BufWriter::new(fs::File::create(&half)?);
            file.write_all(&label.to_le_bytes())?;
            file.write_all(&(pieces.len() as u64).to_le_bytes())?;
            for piece in &pieces {
                file.write_all(&(piece.len() as u64).to_le_bytes())?;
                file.write_all(piece)?;
            }
            file.into_inner()?.sync_all()?;
            fs::rename(&half, &self.file)
        };
        if write().is_err() {
            let _ = fs::remove_file(&half);
        }
        self.tidy();
    }

    /// Throws out the oldest until the rest are not too much.
    fn tidy(&self) {
        let files = self.file.parent().map(fs::read_dir);
        let files = files.into_iter().flatten().flatten().flatten();
        let mut files: Vec<_> = files
            .filter(|file| file.path().extension().is_some_and(|end| end == "clay"))
            .filter_map(|file| {
                let about = file.metadata().ok()?;
                Some((about.modified().ok()?, about.len(), file.path()))
            })
            .collect();
        files.sort();
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        for (_, size, path) in files {
            if total <= MOST || path == self.file {
                break;
            }
            let _ = fs::remove_file(path);
            total -= size;
        }
    }
}

/// The folder for all of them. Nobody has to look in there.
pub fn folder() -> Option<PathBuf> {
    Some(caches()?.join("Clay"))
}

/// Where everything goes that is only kept to save time.
pub(crate) fn caches() -> Option<PathBuf> {
    if cfg!(test) {
        // Tests leave the real one alone.
        let own = format!("flesh-caches-{}", std::process::id());
        return Some(std::env::temp_dir().join(own));
    }
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let home = || var("HOME").map(PathBuf::from);
    let caches = if cfg!(windows) {
        var("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library").join("Caches"))
    } else {
        let caches = var("XDG_CACHE_HOME").map(PathBuf::from);
        caches.or_else(|| Some(home()?.join(".cache")))
    };
    Some(caches?.join("FleshCarver"))
}

/// Tells apart all that the clay depends on: the body, the strokes, and the program, since
/// another version may do the same strokes in another way.
fn label(rest: &Field, strokes: &[Vec<Scar>]) -> Option<u64> {
    struct Text(DefaultHasher);
    impl fmt::Write for Text {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            self.0.write(text.as_bytes());
            Ok(())
        }
    }
    let program = fs::metadata(std::env::current_exe().ok()?).ok()?;
    let mut text = Text(DefaultHasher::new());
    program.len().hash(&mut text.0);
    program.modified().ok()?.hash(&mut text.0);
    let mut rest = rest.clone();
    rest.set_clay(None);
    let parts: [&dyn Debug; 2] = [&rest, &strokes];
    for part in parts {
        write!(text, "{part:?}").ok()?;
    }
    Some(text.0.finish())
}
