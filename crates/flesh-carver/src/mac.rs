//! The icon in the Dock, quitting from there, by logging out or by shutting down, and opening files from Finder.
//!
//! macOS asks for the first with an Apple event. AppKit answers it by ending the program on the
//! spot, and GPUI has no say in that, so the event is taken over here.

use std::path::PathBuf;

use async_channel::Receiver;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send, rc::Retained,
    runtime::NSObject, sel,
};
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSData};
use url::Url;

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

/// The files that Finder wants opened. They wait here until somebody takes them, because the
/// one that started the program comes before there is a window.
pub fn files_from_finder(application: &gpui::Application) -> Receiver<PathBuf> {
    let (tell, files) = async_channel::unbounded();
    application.on_open_urls(move |urls| {
        for path in urls.iter().filter_map(|url| file(url)) {
            // It fails if the window is gone, and then the program is ending anyway.
            let _ = tell.try_send(path);
        }
    });
    files
}

fn file(url: &str) -> Option<PathBuf> {
    Url::parse(url).ok()?.to_file_path().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_from_finder_can_have_any_name() {
        let path = file("file:///Users/me/My%20imps/gr%C3%BCn.flesh");
        assert_eq!(path, Some(PathBuf::from("/Users/me/My imps/grün.flesh")));
        assert_eq!(file("https://example.com/imp.flesh"), None);
    }
}
