//! Quitting from the Dock, by logging out or by shutting down.
//!
//! macOS asks for that with an Apple event. AppKit answers it by ending the program on the
//! spot, and GPUI has no say in that, so the event is taken over here.

use objc2::{
    AnyThread, DefinedClass, define_class, msg_send, rc::Retained, runtime::NSObject, sel,
};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};

/// `kCoreEventClass` and `kAEQuitApplication`.
const QUIT: [u32; 2] = [u32::from_be_bytes(*b"aevt"), u32::from_be_bytes(*b"quit")];

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and `Quitter` has no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = Box<dyn Fn()>]
    struct Quitter;

    impl Quitter {
        #[unsafe(method(quit:reply:))]
        fn quit(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            (self.ivars())();
        }
    }
);

/// Calls this when macOS wants the program to quit, and leaves the quitting to it. A log out
/// waits for that, and is called off if it takes too long.
///
/// AppKit sets its own handler while it starts, so call this once that is done.
pub fn catch_quit(tell: impl Fn() + 'static) {
    let quitter = Quitter::alloc().set_ivars(Box::new(tell));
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
