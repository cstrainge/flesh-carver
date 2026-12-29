//! Tries the window out from the inside: presses and drags go through the system's own
//! event queue, and the picture is the one that the system put together.

use std::{ffi::c_void, path::Path};

use objc2::{AnyThread, MainThreadMarker, msg_send, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSEvent, NSEventModifierFlags,
    NSEventType, NSFloatingWindowLevel, NSWindow,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    // Apple has retired this one. It still works for an app's own windows, which take no
    // permission.
    fn CGWindowListCreateImage(area: NSRect, list: u32, window: u32, image: u32) -> *mut c_void;
    fn CGImageRelease(image: *mut c_void);
}

fn window() -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    app.windows().iter().find(|window| window.isVisible())
}

/// Keeps the window over all others. GPUI does not draw one that is covered.
pub fn stay_on_top() -> Option<()> {
    window()?.setLevel(NSFloatingWindowLevel);
    Some(())
}

/// Drags from one point to another, in points from the top left of the content.
pub fn drag(from: [f64; 2], to: [f64; 2]) -> Option<()> {
    const STEPS: usize = 12;
    let window = window()?;
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    let height = window.contentView()?.frame().size.height;
    for step in 0..=STEPS + 1 {
        let part = step.min(STEPS) as f64 / STEPS as f64;
        let [x, y] = [0, 1].map(|i| from[i] + (to[i] - from[i]) * part);
        let kind = match step {
            0 => NSEventType::LeftMouseDown,
            _ if step > STEPS => NSEventType::LeftMouseUp,
            _ => NSEventType::LeftMouseDragged,
        };
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            NSPoint::new(x, height - y),
            NSEventModifierFlags::empty(),
            0.0,
            window.windowNumber(),
            None,
            0,
            1,
            1.0,
        )?;
        app.postEvent_atStart(&event, false);
    }
    Some(())
}

/// Presses a key that types this. On an American keyboard it has this code.
pub fn key(text: &str, code: u16, held: NSEventModifierFlags) -> Option<()> {
    let window = window()?;
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    let text = NSString::from_str(text);
    for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind,
            NSPoint::ZERO,
            held,
            0.0,
            window.windowNumber(),
            None,
            &text,
            &text,
            false,
            code,
        )?;
        app.postEvent_atStart(&event, false);
    }
    Some(())
}

/// Writes the window to a PNG, the way it is on screen.
pub fn picture(path: &Path) -> Option<()> {
    const ONLY_THIS_WINDOW: u32 = 1 << 3;
    const WITHOUT_SHADOW: u32 = 1;
    let window = window()?;
    let anywhere = NSRect::new(
        NSPoint::new(f64::INFINITY, f64::INFINITY),
        NSSize::new(0.0, 0.0),
    );
    // SAFETY: The arguments are plain numbers. The image is released below, after the
    // bitmap has retained it.
    unsafe {
        let number = window.windowNumber() as u32;
        let image = CGWindowListCreateImage(anywhere, ONLY_THIS_WINDOW, number, WITHOUT_SHADOW);
        if image.is_null() {
            return None;
        }
        let bitmap: Option<Retained<NSBitmapImageRep>> = msg_send![
            NSBitmapImageRep::alloc(),
            initWithCGImage: image.cast::<AnyObject>()
        ];
        CGImageRelease(image);
        let data = bitmap?
            .representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())?;
        std::fs::write(path, data.to_vec()).ok()
    }
}
