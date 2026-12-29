//! Where a creature begins: something ready to change, a ball of clay, or one of the artist's
//! own. None of them is the main way in, so they stand side by side.

use std::{
    path::PathBuf,
    sync::{Arc, LazyLock},
};

use flesh_creature::Clay;
use flesh_viewport::{
    colors::{ALARM, DIM, EDGE, PANEL, RAISED},
    desk::{Action, Desk},
    shelf,
};
use gpui::{
    AnyElement, Context, FontWeight, Image, ImageFormat, MouseButton, ObjectFit, div, img,
    prelude::*, px,
};

use crate::{
    look::{self, DEEP},
    paint::color as tint,
    window::{Shell, card},
};

/// One thing to start from.
struct Start {
    name: &'static str,
    more: &'static str,
    picture: Arc<Image>,
    action: Action,
}

/// The pictures come from `flesh-carver --shot`.
static STARTS: LazyLock<[Start; 3]> = LazyLock::new(|| {
    let png = |bytes: &[u8]| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
    [
        Start {
            name: "Sample arm",
            more: "Finished, from muscle to claw. Pose it, sculpt it, wreck it.",
            picture: png(include_bytes!("../pictures/arm.png")),
            action: Action::Demo,
        },
        Start {
            name: "Bare torso",
            more: "Hips, waist and chest, ready for limbs.",
            picture: png(include_bytes!("../pictures/torso.png")),
            action: Action::New(Clay::Torso),
        },
        Start {
            name: "Ball of clay",
            more: "Just a lump. Pull until you find who is in there.",
            picture: png(include_bytes!("../pictures/ball.png")),
            action: Action::New(Clay::Ball),
        },
    ]
});

impl Shell {
    /// The first thing that shows, and what New and Open lead back to.
    pub fn start(
        &self,
        desk: &Desk<'_>,
        choices: &[PathBuf],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let height = if self.rooms_now().is_low { 70.0 } else { 124.0 };
        let starts = STARTS.iter().map(|start| {
            let action = start.action.clone();
            div()
                .id(start.name)
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(170.0))
                .overflow_hidden()
                .rounded_lg()
                .border_1()
                .border_color(tint(EDGE))
                .bg(tint(RAISED))
                .hover(|style| style.border_color(tint(DIM)))
                .cursor_pointer()
                .on_click(
                    cx.listener(move |this, _, window, cx| this.act(action.clone(), window, cx)),
                )
                .child(
                    img(start.picture.clone())
                        .w_full()
                        .h(px(height))
                        .object_fit(ObjectFit::Cover),
                )
                .child(
                    div()
                        .p_3()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(start.name))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(tint(DIM))
                                .child(start.more),
                        ),
                )
        });
        let starts: Vec<_> = starts.collect();
        let own = choices.iter().enumerate().map(|(i, path)| {
            let action = Action::Open(path.clone());
            let button = look::button(("own", i), false).max_w(px(240.0)).child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(shelf::name(path).to_string()),
            );
            look::with_tip(button, path.display().to_string()).on_click(
                cx.listener(move |this, _, window, cx| this.act(action.clone(), window, cx)),
            )
        });
        let own: Vec<_> = own.collect();
        let press = |label: &'static str, action: Action| {
            look::button(label, false).child(label).on_click(
                cx.listener(move |this, _, window, cx| this.act(action.clone(), window, cx)),
            )
        };
        let last = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .pt_2()
            .child(press("Open a file", Action::Browse))
            .child(
                look::button("About", false)
                    .bg(tint(PANEL))
                    .child("About")
                    .on_click(cx.listener(|this, _, _, cx| this.show_about(cx))),
            )
            .child(div().flex_1())
            .children(
                desk.can_go_back
                    .then(|| press("Never mind", Action::GoBack)),
            );
        let list = div()
            .id("choices")
            .flex()
            .flex_col()
            .gap_3()
            .min_h_0()
            .overflow_y_scroll()
            .children(
                desk.message
                    .map(|told| div().text_color(tint(ALARM)).child(told.to_owned())),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap_3()
                    .children(starts),
            )
            .children((!own.is_empty()).then(|| {
                div()
                    .flex_none()
                    .child(div().pb_2().text_color(tint(DIM)).child("Carry on with"))
                    .child(div().flex().flex_wrap().gap_2().children(own))
            }));
        let all = div()
            .flex()
            .flex_col()
            .min_h_0()
            .pt_1()
            .gap_1()
            .child(list)
            .child(last);
        let card = card("What are we making?".into(), String::new(), 720.0, all);
        let can_go_back = desk.can_go_back;
        div()
            .absolute()
            .inset_0()
            .bg(tint(DEEP.faded(0.4)))
            .child(card.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    if can_go_back {
                        this.act(Action::GoBack, window, cx);
                    }
                }),
            ))
            .into_any_element()
    }
}
