//! What this program is, and which version, to copy into a bug report.

use gpui::{ClipboardItem, FontWeight, ObjectFit};

use super::*;

/// The picture is made for this size, with room for the words from `WORDS` on, and for the
/// buttons under `LINE`.
const SIZE: [f32; 2] = [720.0, 440.0];
const WORDS: f32 = 324.0;
const LINE: f32 = 374.0;
/// What stays free around it.
const EDGES: f32 = 32.0;

pub fn picture() -> Arc<gpui::Image> {
    let bytes = include_bytes!("../../pictures/about.jpg").to_vec();
    Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, bytes))
}

impl Shell {
    pub fn show_about(&mut self, cx: &mut Context<Self>) {
        self.shows_about = true;
        self.has_copied = false;
        cx.notify();
    }

    fn hide_about(&mut self, cx: &mut Context<Self>) {
        self.shows_about = false;
        cx.notify();
    }

    /// Everything that somebody who looks for a mistake has to know first.
    pub(super) fn report(&self) -> String {
        let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
        let mut report = format!("Flesh Carver {}, {system}", self.app.version());
        if let Some(view) = &self.view {
            report += &format!(", {}", view.card());
        }
        report
    }

    pub(super) fn about(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.shows_about {
            return None;
        }
        let window = self.rooms.window;
        let has_picture = [0, 1].iter().all(|i| window[*i] >= SIZE[*i] + EDGES);
        let words = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_size(px(if has_picture { 56.0 } else { 32.0 }))
                    .line_height(gpui::relative(1.0))
                    .font_weight(FontWeight::BOLD)
                    .child("Flesh Carver"),
            )
            .child(
                "An expressive creature design suite, for your dreams as much as your nightmares.",
            )
            .child(
                div()
                    .text_color(tint(DIM))
                    .child(format!("Version {}", self.app.version()))
                    .child("Open source, under MIT or Apache 2.0"),
            );
        let copy = if self.has_copied {
            "Copied"
        } else {
            "Copy version"
        };
        let copy = button_like(copy.into(), RAISED).on_click(cx.listener(|this, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(this.report()));
            this.has_copied = true;
            cx.notify();
        }));
        let copy = look::with_tip(
            copy,
            "Copies the version, your system and your graphics card, for a bug report",
        );
        let source = button_like("Source code on GitHub".into(), RAISED)
            .on_click(|_, _, cx| cx.open_url(env!("CARGO_PKG_REPOSITORY")));
        let close = button_like("Close".into(), OXBLOOD)
            .on_click(cx.listener(|this, _, _, cx| this.hide_about(cx)));
        let buttons = div()
            .flex()
            .flex_wrap()
            .flex_none()
            .gap_2()
            .child(copy)
            .child(source)
            .child(close);
        let all = if has_picture {
            div()
                .relative()
                .w(px(SIZE[0]))
                .h(px(SIZE[1]))
                .rounded_xl()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    gpui::img(self.about_picture.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded_xl()
                        .object_fit(ObjectFit::Fill),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(WORDS))
                        .right(px(24.0))
                        .top_0()
                        .h(px(LINE))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(words),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right(px(24.0))
                        .top(px(LINE))
                        .bottom_0()
                        .flex()
                        .items_center()
                        .justify_end()
                        .child(buttons),
                )
        } else {
            let words = div().id("about").min_h_0().overflow_y_scroll().child(words);
            plate(500.0).gap_4().child(words).child(buttons)
        };
        let hide = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.hide_about(cx));
        let all = over_all().on_mouse_down(MouseButton::Left, hide).child(all);
        Some(all.into_any_element())
    }
}
