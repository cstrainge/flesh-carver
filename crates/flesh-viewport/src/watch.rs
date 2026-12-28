//! Noticing that something else has written to the creature's file.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    time::{Duration, SystemTime},
};

/// When a file was last written, and how long it was then.
type Stamp = Option<(SystemTime, u64)>;

/// Looks at the file on the side, so that a window with nothing to do does not have to draw.
pub struct Watch {
    /// The creature's file, and the older kind that may go with it.
    files: [PathBuf; 2],
    /// How they were when they were last told about.
    told: Option<[Stamp; 2]>,
    /// How they were at the last look.
    last: Option<[Stamp; 2]>,
    /// Gone once nobody wants to know any more.
    wanted: Weak<()>,
}

impl Watch {
    /// How long to wait before each look.
    pub const PAUSE: Duration = Duration::from_millis(300);

    /// Watches until the other thing it returns is dropped.
    pub(crate) fn start(path: &Path) -> (Self, Arc<()>) {
        let wanted = Arc::new(());
        let watch = Self {
            files: [path.to_owned(), path.with_extension("carve")],
            told: None,
            last: None,
            wanted: Arc::downgrade(&wanted),
        };
        (watch, wanted)
    }

    pub fn is_over(&self) -> bool {
        self.wanted.strong_count() == 0
    }

    /// Whether the files may be others than the last time this said so. It says so once in
    /// the beginning. Files that are still being written have to wait for the next look.
    pub fn look(&mut self) -> bool {
        let now = [0, 1].map(|i| stamp(&self.files[i]));
        let is_still = self.last == Some(now);
        self.last = Some(now);
        let is_news = is_still && self.told != Some(now);
        if is_news {
            self.told = Some(now);
        }
        is_news
    }
}

fn stamp(path: &Path) -> Stamp {
    let file = fs::metadata(path).ok()?;
    Some((file.modified().ok()?, file.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_tells_once_when_the_file_is_done() {
        let path = std::env::temp_dir().join(format!("watch-{}.flesh", std::process::id()));
        fs::write(&path, "one").unwrap();
        let (mut watch, wanted) = Watch::start(&path);
        let mut looks = |count: usize| (0..count).map(|_| watch.look()).collect::<Vec<_>>();
        assert_eq!(looks(4), [false, true, false, false]);
        fs::write(&path, "one, tw").unwrap();
        assert_eq!(looks(1), [false], "it may still be written to");
        fs::write(&path, "one, two").unwrap();
        assert_eq!(looks(3), [false, true, false]);
        fs::remove_file(&path).unwrap();
        assert!(!watch.is_over());
        drop(wanted);
        assert!(watch.is_over());
    }
}
