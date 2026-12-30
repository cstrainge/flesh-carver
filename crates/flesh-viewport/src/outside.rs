//! Lets file managers know of the picture of a creature. How they show it on butcher paper is up
//! to [`paper`](crate::paper).
//!
//! On Linux they look in a folder that all programs share. In Windows Explorer a helper that
//! comes with the installer reads our own cache, and only has to be told to look again. On a Mac
//! the app has such helpers inside, and Finder asks them by itself.

use std::path::Path;

/// Shows this picture for a creature whose file has just been saved or opened. It takes a moment,
/// so not where somebody waits.
#[cfg_attr(target_os = "macos", expect(unused_variables))]
pub(crate) fn show(creature: &Path, png: &[u8]) {
    #[cfg(target_os = "linux")]
    // Without one, the icon shows, which is fine too.
    let _ = linux::leave(creature, png);
    #[cfg(windows)]
    windows::look_again(creature, png);
}

/// The way that <https://specifications.freedesktop.org/thumbnail-spec/latest/> has it.
#[cfg(target_os = "linux")]
mod linux {
    use std::{
        fs::{self, DirBuilder, OpenOptions},
        io::{self, Write},
        os::unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        },
        path::{Path, PathBuf},
    };

    use md5::{Digest, Md5};

    use crate::{larder, paper};

    const SIZES: [(&str, u32); 3] = [("normal", 128), ("large", 256), ("x-large", 512)];

    pub fn leave(creature: &Path, png: &[u8]) -> io::Result<()> {
        let folder = folder().ok_or(io::ErrorKind::NotFound)?;
        let creature = std::path::absolute(creature)?;
        // Thumbnails of thumbnails would never end.
        if creature.starts_with(&folder) {
            return Ok(());
        }
        let address = address(&creature);
        let changed = fs::metadata(&creature)?.mtime().to_string();
        let name = format!("{}.png", hex(&Md5::digest(&address)));
        for (size, high) in SIZES {
            let (sides, pixels) = paper::lay(png, high).ok_or(io::ErrorKind::InvalidData)?;
            let thumbnail = pack(sides, &pixels, &address, &changed)?;
            // Nobody else has to see what somebody works on.
            let folder = folder.join(size);
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&folder)?;
            let draft = folder.join(format!("{name}.{}", std::process::id()));
            let written = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&draft)
                .and_then(|mut file| file.write_all(&thumbnail))
                .and_then(|()| fs::rename(&draft, folder.join(&name)));
            if written.is_err() {
                let _ = fs::remove_file(&draft);
            }
            written?;
        }
        Ok(())
    }

    pub fn folder() -> Option<PathBuf> {
        let own = larder::caches()?;
        // Tests leave the real one alone.
        let shared = if cfg!(test) { &own } else { own.parent()? };
        Some(shared.join("thumbnails"))
    }

    /// As GLib writes it, because the name of the thumbnail comes from exactly this.
    pub fn address(file: &Path) -> String {
        let mut address = String::from("file://");
        for byte in file.as_os_str().as_bytes() {
            match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => address.push(char::from(*byte)),
                byte if b"!$&'()*+,-./:=@_~".contains(byte) => address.push(char::from(*byte)),
                byte => address.push_str(&format!("%{byte:02X}")),
            }
        }
        address
    }

    pub fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn pack(sides: [u32; 2], pixels: &[u8], address: &str, changed: &str) -> io::Result<Vec<u8>> {
        let mut packed = Vec::new();
        let mut encoder = png::Encoder::new(&mut packed, sides[0], sides[1]);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        for (key, value) in [
            ("Thumb::URI", address),
            ("Thumb::MTime", changed),
            ("Software", "Flesh Carver"),
        ] {
            encoder.add_text_chunk(key.into(), value.into())?;
        }
        let mut writer = encoder.write_header()?;
        writer.write_image_data(pixels)?;
        writer.finish()?;
        Ok(packed)
    }
}

#[cfg(windows)]
mod windows {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, ptr::null};

    const UPDATED: i32 = 0x2000;
    const A_PATH: u32 = 0x5;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, item: *const c_void, other: *const c_void);
    }

    pub fn look_again(creature: &Path, _: &[u8]) {
        let Ok(creature) = std::path::absolute(creature) else {
            return;
        };
        let name: Vec<u16> = creature.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: with these flags it reads a path that ends in 0, and is done with it once it
        // comes back.
        unsafe { SHChangeNotify(UPDATED, A_PATH, name.as_ptr().cast(), null()) };
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::{fs, io::BufReader, os::unix::fs::MetadataExt};

    use super::*;

    #[test]
    fn a_file_manager_finds_the_picture() {
        let folder = std::env::temp_dir().join(format!("Chloë's flesh {}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let creature = folder.join("my arm.flesh");
        fs::write(&creature, "anything").unwrap();
        let mut picture = Vec::new();
        for _ in 0..40 * 20 {
            picture.extend([200, 30, 30, 255]);
        }
        show(
            &creature,
            &crate::snapshot::png([40, 20], &picture).unwrap(),
        );

        let address = linux::address(&creature);
        assert!(address.contains("/Chlo%C3%AB's%20flesh%20"), "{address}");
        let name = md5::Digest::finalize(<md5::Md5 as md5::Digest>::new_with_prefix(&address));
        let name = format!("large/{}.png", linux::hex(&name));
        let file = fs::File::open(linux::folder().unwrap().join(name)).unwrap();
        let mut reader = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
        assert_eq!((reader.info().width, reader.info().height), (205, 256));
        let changed = fs::metadata(&creature).unwrap().mtime().to_string();
        for (key, value) in [("Thumb::URI", address), ("Thumb::MTime", changed)] {
            let mut texts = reader.info().uncompressed_latin1_text.iter();
            assert!(texts.any(|it| it.keyword == key && it.text == value));
        }
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        let at =
            |x: usize, y: usize| <[u8; 4]>::try_from(&pixels[4 * (y * 205 + x)..][..4]).unwrap();
        assert_eq!(at(102, 140), [200, 30, 30, 255], "the creature");
        let [red, green, blue, there] = at(20, 230);
        assert!(there == 255 && red > green && green > blue, "the paper");
        assert_eq!(at(204, 0)[3], 0, "nothing beside the bent corner");
        fs::remove_dir_all(folder).unwrap();
    }
}
