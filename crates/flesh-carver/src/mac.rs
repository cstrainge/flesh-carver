//! The icon in the Dock, and quitting from there, by logging out or by shutting down.
//!
//! macOS asks for the latter with an Apple event. AppKit answers it by ending the program on
//! the spot, and winit has no say in that, so the event is taken over here.

use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send, rc::Retained,
    runtime::NSObject, sel,
};
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSData};
use winit::event_loop::EventLoopProxy;

use flesh_viewport::app::Picked;

/// `kCoreEventClass` and `kAEQuitApplication`.
const QUIT: [u32; 2] = [u32::from_be_bytes(*b"aevt"), u32::from_be_bytes(*b"quit")];

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and `Quitter` has no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = EventLoopProxy<Picked>]
    struct Quitter;

    impl Quitter {
        #[unsafe(method(quit:reply:))]
        fn quit(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            // It fails if the window is gone, and then the program is ending anyway.
            let _ = self.ivars().send_event(Picked::Quit);
        }
    }
);

/// A program that is not in an app bundle has no icon until it sets one.
pub fn show_icon() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let file = NSData::with_bytes(include_bytes!("../icon/mac.png"));
    let icon = NSImage::initWithData(NSImage::alloc(), &file);
    // SAFETY: it is told of an image or of none, and both are allowed.
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(icon.as_deref()) };
}

/// Sends [`Picked::Quit`] when macOS wants the program to quit, and leaves the quitting to
/// whoever gets it. A log out waits for that, and is called off if it takes too long.
///
/// AppKit sets its own handler while it starts, so call this once that is done.
pub fn catch_quit(events: EventLoopProxy<Picked>) {
    let quitter = Quitter::alloc().set_ivars(events);
    // SAFETY: this is how NSObject is initialized.
    let quitter: Retained<Quitter> = unsafe { msg_send![super(quitter), init] };
    let [class, id] = QUIT;
    // SAFETY: the method exists and takes the two descriptors that such a handler gets.
    let _: () = unsafe {
        msg_send![
            &*NSAppleEventManager::sharedAppleEventManager(),
            setEventHandler: &*quitter,
            andSelector: sel!(quit:reply:),
            forEventClass: class,
            andEventID: id,
        ]
    };
    // The manager does not hold on to it, and it is needed until the end.
    std::mem::forget(quitter);
}
