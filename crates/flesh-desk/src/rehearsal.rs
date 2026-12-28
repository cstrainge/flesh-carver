//! Works with the window the way an artist would, and tells what came of it.
//!
//! Give it a `HOME` of its own, because unsaved work is kept there. On 28 December 2026 it made
//! the graphics card of a MacBook with an A18 Pro restart, which disturbs every other program.
//! Nobody knows yet why, so ask whoever uses the computer first.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use flesh_viewport::{app::Picked, desk::Action};
use gpui::{
    AnyWindowHandle, AsyncApp, ExternalPaths, FileDropEvent, InputEvent, PinchEvent, PlatformInput,
    ScrollDelta, ScrollEvent, WindowHandle, point, px,
};
use objc2_app_kit::NSEventModifierFlags;

use super::Shell;
use crate::check;

async fn wait(cx: &AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

pub async fn run(window: WindowHandle<Shell>, folder: &Path, cx: &mut AsyncApp) {
    check::stay_on_top();
    // Events cannot come in while the shell is in use.
    let any = AnyWindowHandle::from(window);
    let start = Instant::now();
    let snap = |name: &str| {
        let is_saved = check::picture(&folder.join(format!("{name}.png"))).is_some();
        println!("picture of {name}: {is_saved}");
    };
    wait(cx, 50).await;
    snap("waiting");
    while start.elapsed() < Duration::from_secs(60) {
        let is_ready = window.update(cx, |this, _, _| this.view.is_some());
        if is_ready.unwrap_or(true) {
            break;
        }
        wait(cx, 10).await;
    }
    println!("ready after {:?}", start.elapsed());
    wait(cx, 1000).await;
    snap("choices");

    let act = |cx: &mut AsyncApp, action| {
        let _ = window.update(cx, |this, window, cx| this.act(action, window, cx));
    };
    act(cx, Action::Demo);
    wait(cx, 1200).await;
    tell(window, "sample arm", cx);
    check::drag([1100.0, 200.0], [900.0, 260.0]);
    wait(cx, 1000).await;
    tell(window, "after a drag beside it", cx);
    snap("turned");

    let middle = point(px(640.0), px(400.0));
    let _ = any.update(cx, |_, window, cx| {
        let scroll = ScrollEvent {
            position: middle,
            delta: ScrollDelta::Pixels(point(px(0.0), px(40.0))),
            ..Default::default()
        };
        window.dispatch_event(scroll.to_platform_input(), cx);
    });
    wait(cx, 300).await;
    tell(window, "after scrolling", cx);
    let _ = any.update(cx, |_, window, cx| {
        let pinch = PinchEvent {
            position: middle,
            delta: -0.2,
            modifiers: Default::default(),
            phase: Default::default(),
        };
        window.dispatch_event(pinch.to_platform_input(), cx);
    });
    wait(cx, 300).await;
    tell(window, "after a pinch", cx);
    for (name, text, code) in [
        ("shape", "4", 21),
        ("muscles", "6", 22),
        ("strings", "9", 25),
        ("pose", "2", 19),
    ] {
        check::key(text, code, NSEventModifierFlags::empty());
        wait(cx, 700).await;
        tell(window, name, cx);
        snap(name);
    }

    check::key("s", 1, NSEventModifierFlags::empty());
    wait(cx, 300).await;
    tell(window, "after S", cx);
    // Along the skin between two joints, if it is where the camera says.
    let on_skin = window.update(cx, |this, window, _| {
        let room = window.viewport_size();
        let camera = this.app.frame().0.camera;
        let handles = this.app.studio().handles();
        let ends = [handles[0].position, handles[1].position].map(|at| {
            let [x, y] = camera.locate(at);
            let height = f64::from(room.height);
            [
                0.5 * f64::from(room.width) + f64::from(x) * height,
                0.5 * height - f64::from(y) * height,
            ]
        });
        let part = |t: f64| [0, 1].map(|i| ends[0][i] + (ends[1][i] - ends[0][i]) * t);
        [part(0.3), part(0.7)]
    });
    let Ok([from, to]) = on_skin else { return };
    println!("stroke from {from:?} to {to:?}");
    check::drag(from, to);
    wait(cx, 1500).await;
    tell(window, "after a stroke", cx);
    snap("sculpted");

    check::key("q", 12, NSEventModifierFlags::Command);
    wait(cx, 500).await;
    tell(window, "after Cmd+Q", cx);
    snap("question");
    check::key("\u{1b}", 53, NSEventModifierFlags::empty());
    wait(cx, 500).await;
    tell(window, "after Escape", cx);
    check::key("z", 6, NSEventModifierFlags::Command);
    wait(cx, 800).await;
    tell(window, "after Cmd+Z", cx);

    // As if a file had been picked in the dialog.
    let file = folder.join("kept.flesh");
    let _ = window.update(cx, |this, window, cx| {
        this.pick_up(Picked::SaveAs(file.clone()), window, cx);
    });
    wait(cx, 500).await;
    println!("saved: {}", file.exists());
    tell(window, "after saving", cx);
    // Under another name, to tell whether it was opened.
    let other = folder.join("dropped.flesh");
    for end in ["flesh", "carve"] {
        let _ = std::fs::copy(file.with_extension(end), other.with_extension(end));
    }
    let _ = any.update(cx, |_, window, cx| {
        let entered = FileDropEvent::Entered {
            position: middle,
            paths: ExternalPaths([other.clone()].into_iter().collect()),
        };
        window.dispatch_event(PlatformInput::FileDrop(entered), cx);
        let dropped = FileDropEvent::Submit { position: middle };
        window.dispatch_event(PlatformInput::FileDrop(dropped), cx);
    });
    wait(cx, 1500).await;
    tell(window, "after dropping that file", cx);
}

fn tell(window: WindowHandle<Shell>, when: &str, cx: &mut AsyncApp) {
    let _ = window.update(cx, |this, _, _| {
        let camera = this.app.frame().0.camera;
        let desk = this.app.desk();
        let strokes = this.app.studio().strokes();
        println!(
            "{when}: {} {:?}, yaw {:.2}, distance {:.3}, {:?} strokes and points, unsaved {}, can undo {}, asks to save {}, says {:?}",
            desk.name,
            desk.tool,
            camera.yaw,
            camera.distance,
            (strokes.len(), strokes.iter().map(Vec::len).sum::<usize>()),
            this.app.is_unsaved(),
            desk.can_undo,
            desk.asks_to_save,
            desk.message,
        );
    });
}
