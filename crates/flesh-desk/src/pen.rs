//! How hard a pen presses. GPUI only passes on where it is, as a mouse, so this listens in
//! on what the system tells the window, and passes everything on as it was.

use std::{cell::Cell, rc::Rc};

use gpui::Window;

/// A pen that touches the tablet or the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    /// From 0 to 1.
    pub pressure: f32,
    pub is_eraser: bool,
}

type Shared = Rc<Cell<Option<Touch>>>;

pub struct Pen {
    touch: Shared,
    /// Listens until it is dropped.
    _listener: system::Listener,
}

impl Pen {
    /// None if the system does not let us listen. The pen then works as a mouse.
    pub fn listen(window: &Window) -> Option<Self> {
        let touch = Shared::default();
        Some(Self {
            _listener: system::Listener::new(window, touch.clone())?,
            touch,
        })
    }

    /// What the pen is doing now. None with a mouse, or a pen in the air. It is up to date
    /// by the time GPUI reports the press or the move that came with it.
    pub fn touch(&self) -> Option<Touch> {
        self.touch.get()
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::{cell::Cell, ptr::NonNull};

    use block2::RcBlock;
    use gpui::Window;
    use objc2::{rc::Retained, runtime::AnyObject};
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventSubtype, NSEventType, NSPointingDeviceType};

    use super::{Shared, Touch};

    pub struct Listener(Retained<AnyObject>);

    impl Listener {
        pub fn new(_: &Window, touch: Shared) -> Option<Self> {
            let is_eraser = Cell::new(false);
            let hear = RcBlock::new(move |event: NonNull<NSEvent>| {
                // SAFETY: The system hands over a live event.
                learn(unsafe { event.as_ref() }, &is_eraser, &touch);
                event.as_ptr()
            });
            let kinds = NSEventMask::LeftMouseDown
                | NSEventMask::LeftMouseDragged
                | NSEventMask::LeftMouseUp
                | NSEventMask::TabletPoint
                | NSEventMask::TabletProximity;
            // SAFETY: The block returns the event it was given.
            let monitor =
                unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(kinds, &hear) };
            monitor.map(Self)
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // SAFETY: It came from adding a monitor, and is removed only here.
            unsafe { NSEvent::removeMonitor(&self.0) };
        }
    }

    fn learn(event: &NSEvent, is_eraser: &Cell<bool>, touch: &Shared) {
        let kind = event.r#type();
        if kind == NSEventType::TabletProximity {
            is_eraser.set(event.pointingDeviceType() == NSPointingDeviceType::Eraser);
            return touch.set(None);
        }
        // Mice have a pressure too, which is always 1, and trackpads have their own idea.
        let is_pen =
            kind == NSEventType::TabletPoint || event.subtype() == NSEventSubtype::TabletPoint;
        // The press itself can come before the pen has felt anything. Without a pressure it
        // would count as a mouse, which presses fully, and leave a blot.
        let is_held = matches!(
            kind,
            NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged
        );
        let is_down = is_held || kind == NSEventType::TabletPoint && event.pressure() > 0.0;
        touch.set((is_pen && is_down).then(|| Touch {
            pressure: event.pressure().clamp(0.0, 1.0),
            is_eraser: is_eraser.get(),
        }));
    }
}

/// Pens work as mice there.
#[cfg(target_os = "linux")]
mod system {
    use gpui::Window;

    use super::Shared;

    pub enum Listener {}

    impl Listener {
        pub fn new(_: &Window, _: Shared) -> Option<Self> {
            None
        }
    }
}

#[cfg(target_os = "windows")]
mod system {
    use std::rc::Rc;

    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Input::Pointer::{GetPointerPenInfo, GetPointerType, POINTER_PEN_INFO},
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                PEN_FLAG_ERASER, PEN_FLAG_INVERTED, PEN_MASK_PRESSURE, POINTER_INPUT_TYPE, PT_PEN,
                WM_NCDESTROY, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN, WM_POINTERLEAVE,
                WM_POINTERUP, WM_POINTERUPDATE,
            },
        },
    };

    use super::{Shared, Touch};

    /// Tells our listener from others on the same window.
    const ID: usize = 0x0F1E_5400;
    /// What Windows calls pressing as hard as one can.
    const HARDEST: f32 = 1024.0;

    pub struct Listener(HWND);

    impl Listener {
        pub fn new(window: &Window, touch: Shared) -> Option<Self> {
            let handle = HasWindowHandle::window_handle(window).ok()?;
            let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return None;
            };
            let window = HWND(handle.hwnd.get() as *mut _);
            let touch = Rc::into_raw(touch);
            // SAFETY: The window is live and belongs to this thread. `hear` gets a reference
            // of its own to `touch`, which it gives back when it is removed.
            let is_on = unsafe { SetWindowSubclass(window, Some(hear), ID, touch as usize) };
            if !is_on.as_bool() {
                // SAFETY: Nobody else took it.
                drop(unsafe { Rc::from_raw(touch) });
                return None;
            }
            Some(Self(window))
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            stop(self.0);
        }
    }

    /// Does nothing if it has already stopped, because the window went first.
    fn stop(window: HWND) {
        let mut touch = 0;
        // SAFETY: Whether it is still there is asked first, so its reference is given back
        // only once.
        unsafe {
            let is_on = windows::Win32::UI::Shell::GetWindowSubclass(
                window,
                Some(hear),
                ID,
                Some(&mut touch),
            );
            if is_on.as_bool() && RemoveWindowSubclass(window, Some(hear), ID).as_bool() {
                drop(Rc::from_raw(touch as *const std::cell::Cell<Option<Touch>>));
            }
        }
    }

    unsafe extern "system" fn hear(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        touch: usize,
    ) -> LRESULT {
        // SAFETY: `Listener::new` left a reference here until `stop`. This one is our own, in
        // case the window goes while the message is passed on.
        let touch = unsafe {
            let touch = touch as *const std::cell::Cell<Option<Touch>>;
            Rc::increment_strong_count(touch);
            Rc::from_raw(touch)
        };
        if matches!(message, WM_POINTERDOWN | WM_POINTERUPDATE) {
            touch.set(read((wparam.0 & 0xFFFF) as u32));
        }
        // Windows makes the mouse messages that GPUI listens to out of these, as long as they
        // are passed on.
        // SAFETY: The message is the one this was called with.
        let answer = unsafe { DefSubclassProc(window, message, wparam, lparam) };
        match message {
            WM_POINTERUP | WM_POINTERLEAVE | WM_POINTERCAPTURECHANGED => touch.set(None),
            WM_NCDESTROY => stop(window),
            _ => {}
        }
        answer
    }

    fn read(pointer: u32) -> Option<Touch> {
        let mut kind = POINTER_INPUT_TYPE::default();
        let mut pen = POINTER_PEN_INFO::default();
        // SAFETY: Both write to locals of the right type.
        unsafe {
            GetPointerType(pointer, &mut kind).ok()?;
            if kind != PT_PEN {
                return None;
            }
            GetPointerPenInfo(pointer, &mut pen).ok()?;
        }
        // A pen that cannot tell presses as hard as a mouse.
        let pressure = match pen.penMask & PEN_MASK_PRESSURE {
            0 => 1.0,
            _ => pen.pressure as f32 / HARDEST,
        };
        (pressure > 0.0).then(|| Touch {
            pressure: pressure.min(1.0),
            is_eraser: pen.penFlags & (PEN_FLAG_ERASER | PEN_FLAG_INVERTED) != 0,
        })
    }
}
