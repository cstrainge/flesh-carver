//! Tells Windows Explorer and the file dialogs what a .flesh file looks like: the creature on
//! butcher paper.
//!
//! It never draws a creature itself. Flesh Carver leaves a picture of each one that it opens or
//! saves in its cache, and this only reads that. Without one it says so at once, and Windows shows
//! the icon. Windows runs it in a process of its own, away from Explorer.
#![cfg(windows)]

use std::{
    cell::Cell,
    ffi::c_void,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

use windows::{
    Win32::{
        Foundation::{
            CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_POINTER,
            ERROR_ALREADY_INITIALIZED, S_FALSE, S_OK,
        },
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP,
        },
        System::Com::{IClassFactory, IClassFactory_Impl, IStream},
        UI::Shell::{
            IThumbnailProvider, IThumbnailProvider_Impl,
            PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl},
            WTS_ALPHATYPE, WTSAT_ARGB,
        },
    },
    core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement},
};

#[path = "../../../../crates/flesh-viewport/src/paper.rs"]
mod paper;

/// The same is in flesh-carver.wxs.
const CLASS: GUID = GUID::from_u128(0x748b3ac8_5d9d_41b0_b5e8_2aaae51b1aa2);
/// Nobody has a creature that large, and reading more would only take time.
const MOST: usize = 256 << 20;

/// How many things of ours Windows still holds. It can put this library away at 0.
static HELD: AtomicU32 = AtomicU32::new(0);

struct Held;

impl Held {
    fn new() -> Self {
        HELD.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        HELD.fetch_sub(1, Ordering::SeqCst);
    }
}

#[implement(IThumbnailProvider, IInitializeWithStream)]
struct Thumbnail {
    /// Where the picture is.
    picture: Cell<Option<PathBuf>>,
    _held: Held,
}

impl IInitializeWithStream_Impl for Thumbnail_Impl {
    fn Initialize(&self, file: Ref<'_, IStream>, _mode: u32) -> Result<()> {
        // Safe to look, because it goes back right away.
        let before = self.picture.take();
        if before.is_some() {
            self.picture.set(before);
            return Err(ERROR_ALREADY_INITIALIZED.into());
        }
        self.picture.set(Some(place(&number(file.ok()?)?)?));
        Ok(())
    }
}

/// The number of what is in the file, which is the name of its picture. Has to be the same as in
/// crates/flesh-viewport/src/portrait.rs.
fn number(file: &IStream) -> Result<String> {
    let mut number = 0xcbf2_9ce4_8422_2325_u64;
    let mut piece = vec![0_u8; 1 << 16];
    let mut all = 0;
    loop {
        let mut read = 0;
        // SAFETY: it writes no more than fits into `piece`.
        unsafe {
            file.Read(
                piece.as_mut_ptr().cast(),
                piece.len() as u32,
                Some(&mut read),
            )
        }
        .ok()?;
        if read == 0 {
            return Ok(format!("{number:016x}.png"));
        }
        all += read as usize;
        if all > MOST {
            return Err(E_FAIL.into());
        }
        for byte in &piece[..read as usize] {
            number = (number ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

fn place(name: &str) -> Result<PathBuf> {
    let caches = std::env::var_os("LOCALAPPDATA").ok_or(E_FAIL)?;
    Ok(PathBuf::from(caches)
        .join("FleshCarver/Portraits/v1")
        .join(name))
}

/// Windows' `WTS_E_DATAFILEUNAVAILABLE`. It remembers every other failure until the file changes,
/// and would go on showing the steak after Flesh Carver has made the picture.
const NO_PICTURE_YET: HRESULT = HRESULT(0x8004_B204_u32.cast_signed());

impl IThumbnailProvider_Impl for Thumbnail_Impl {
    fn GetThumbnail(
        &self,
        side: u32,
        bitmap: *mut HBITMAP,
        alpha: *mut WTS_ALPHATYPE,
    ) -> Result<()> {
        if bitmap.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        let picture = self.picture.take().ok_or(E_FAIL)?;
        let png = std::fs::read(&picture);
        self.picture.set(Some(picture));
        let png = png.map_err(|_| NO_PICTURE_YET)?;
        let ([wide, high], pixels) = paper::lay(&png, side).ok_or(E_FAIL)?;
        let about = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wide as i32,
                // From the top down.
                biHeight: -(high as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut into: *mut c_void = std::ptr::null_mut();
        // SAFETY: `about` is complete, and `into` is written before it is read.
        let made = unsafe { CreateDIBSection(None, &about, DIB_RGB_COLORS, &mut into, None, 0) }?;
        if into.is_null() {
            return Err(E_FAIL.into());
        }
        // SAFETY: with 32 bits for each pixel, the bitmap has exactly as many bytes as `pixels`.
        let into = unsafe { std::slice::from_raw_parts_mut(into.cast::<u8>(), pixels.len()) };
        for (into, from) in into
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(pixels.as_chunks::<4>().0)
        {
            // Windows wants the colors multiplied by alpha.
            let color = |i: usize| (u16::from(from[i]) * u16::from(from[3]) / 255) as u8;
            into.copy_from_slice(&[color(2), color(1), color(0), from[3]]);
        }
        // SAFETY: neither is null, and Windows hands over places for these two.
        unsafe {
            bitmap.write(made);
            alpha.write(WTSAT_ARGB);
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory(#[allow(dead_code)] Held);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        kind: *const GUID,
        made: *mut *mut c_void,
    ) -> Result<()> {
        if kind.is_null() || made.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: it is not null.
        unsafe { made.write(std::ptr::null_mut()) };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let thumbnail: IUnknown = Thumbnail {
            picture: Cell::new(None),
            _held: Held::new(),
        }
        .into();
        // SAFETY: both come from Windows and are not null.
        unsafe { thumbnail.query(kind, made) }.ok()
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            HELD.fetch_add(1, Ordering::SeqCst);
        } else {
            HELD.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

/// Windows asks here for what makes thumbnails.
///
/// # Safety
/// The first two have to point to a GUID each, and the last to where a pointer can go.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    kind: *const GUID,
    made: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || kind.is_null() || made.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: they are not null, and the caller keeps to the rest.
    unsafe {
        made.write(std::ptr::null_mut());
        if *class != CLASS {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IUnknown = Factory(Held::new()).into();
        factory.query(kind, made)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if HELD.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}
