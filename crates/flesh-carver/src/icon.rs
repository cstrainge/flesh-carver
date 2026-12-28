//! The icon of the window and in the task bar. The one in the Dock is in `mac`.

use winit::window::{Icon, WindowAttributes};

/// Puts the icon on a window that is about to open.
#[cfg(not(windows))]
pub fn on(attributes: WindowAttributes) -> WindowAttributes {
    attributes.with_window_icon(picture())
}

/// Windows shows a small one in the title and a bigger one in the task bar. Both come out of
/// the program file, which has one drawn for each size.
#[cfg(windows)]
pub fn on(attributes: WindowAttributes) -> WindowAttributes {
    use winit::{
        dpi::PhysicalSize,
        platform::windows::{IconExtWindows, WindowAttributesExtWindows},
    };

    // build.rs gives it this number.
    let sized = |side| {
        Icon::from_resource(1, Some(PhysicalSize::new(side, side)))
            .ok()
            .or_else(picture)
    };
    attributes
        .with_window_icon(sized(24))
        .with_taskbar_icon(sized(48))
}

/// None if it cannot be read, as a window without an icon is still of use.
fn picture() -> Option<Icon> {
    let (pixels, [width, height]) = pixels()?;
    Icon::from_rgba(pixels, width, height).ok()
}

/// Red, green, blue and alpha of each pixel, and how many there are along the sides.
pub fn pixels() -> Option<(Vec<u8>, [u32; 2])> {
    let file = std::io::Cursor::new(include_bytes!("../icon/window.png"));
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    Some((pixels, [info.width, info.height]))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_picture_can_be_read() {
        assert!(super::picture().is_some());
    }
}
