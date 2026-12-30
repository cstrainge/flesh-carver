//! Where a creature begins, and where ready parts come from: a grid of pictures, in tabs. What
//! is in it comes from the app as a list.

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, LazyLock},
};

use flesh_creature::Clay;
use flesh_viewport::{
    Tool,
    colors::{ALARM, BONE, DIM, EDGE, PANEL, RAISED},
    desk::{Action, Desk},
    prefabs::{Does, Picture, Prefab, Tab},
};
use gpui::{
    AnyElement, Context, FontWeight, Image, ImageFormat, MouseButton, ObjectFit, SharedString, div,
    img, prelude::*, px,
};

use crate::{
    look::{self, DEEP},
    paint::color as tint,
    window::{Shell, card},
};

type Pictures = HashMap<usize, (Arc<[u8]>, Arc<Image>)>;

/// What the grid remembers.
pub struct Grid {
    pub tab: Tab,
    /// By where their bytes are, which they keep so that nothing else gets that place.
    pictures: RefCell<Pictures>,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            tab: Tab::Bodies,
            pictures: RefCell::default(),
        }
    }
}

impl Grid {
    fn picture(&self, png: &Arc<[u8]>) -> Arc<Image> {
        let mut pictures = self.pictures.borrow_mut();
        let made = pictures.entry(png.as_ptr() as usize).or_insert_with(|| {
            let image = Image::from_bytes(ImageFormat::Png, png.to_vec());
            (png.clone(), Arc::new(image))
        });
        made.1.clone()
    }

    /// Lets go of the pictures while nobody looks at them.
    pub fn close(&mut self) {
        self.pictures.get_mut().clear();
    }
}

/// For a creature that nobody has worked on since pictures are kept.
static STEAK: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let png = include_bytes!("../pictures/steak.png").to_vec();
    Arc::new(Image::from_bytes(ImageFormat::Png, png))
});

/// How many creatures the artist can carry on with without another tab.
const LAST: usize = 3;

/// What the app itself can start with.
struct Start {
    more: &'static str,
    picture: Arc<Image>,
    action: Action,
}

/// The pictures come from `flesh-carver --shot`.
static STARTS: LazyLock<[Start; 3]> = LazyLock::new(|| {
    let png = |bytes: &[u8]| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
    [
        Start {
            more: "Finished, from muscle to claw. Pose it, sculpt it, wreck it.",
            picture: png(include_bytes!("../pictures/arm.png")),
            action: Action::Demo,
        },
        Start {
            more: "Hips, waist and chest, ready for limbs.",
            picture: png(include_bytes!("../pictures/torso.png")),
            action: Action::New(Clay::Torso),
        },
        Start {
            more: "Just a lump. Pull until you find who is in there.",
            picture: png(include_bytes!("../pictures/ball.png")),
            action: Action::New(Clay::Ball),
        },
    ]
});

fn nothing_in(tab: Tab) -> &'static str {
    match tab {
        Tab::Bodies | Tab::Parts => "Nothing here.",
        Tab::Yours => "Nothing yet. Keep as prefab, in the File menu, puts your creature here.",
        Tab::Recent => "Nothing yet. What you save shows up here.",
    }
}

impl Shell {
    /// The first thing that shows, and what New, Open and Prefabs lead back to.
    pub fn start(&self, desk: &Desk<'_>, cx: &mut Context<Self>) -> AnyElement {
        let open = self.grid.tab;
        let tabs = Tab::ALL.map(|tab| {
            look::button(tab.label(), tab == open)
                .child(tab.label())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.grid.tab = tab;
                    cx.notify();
                }))
        });
        let shown = desk.prefabs.iter().filter(|prefab| prefab.tab == open);
        let tiles: Vec<_> = shown
            .enumerate()
            .map(|(at, prefab)| self.tile(at, prefab, cx))
            .collect();
        let is_empty = tiles.is_empty();
        let recent = desk.prefabs.iter();
        let recent = recent.filter(|prefab| prefab.tab == Tab::Recent && prefab.problem.is_none());
        let recent = recent.take(if open == Tab::Bodies { LAST } else { 0 });
        let last: Vec<_> = recent
            .enumerate()
            .map(|(at, prefab)| {
                let action = prefab.action.clone();
                let name = div().min_w_0().truncate().child(prefab.name.clone());
                let button = look::button(("last", at), false)
                    .max_w(px(200.0))
                    .child(name);
                let path = prefab.path.as_ref();
                let path = path.map_or(String::new(), |path| path.display().to_string());
                look::with_tip(button, path).on_click(
                    cx.listener(move |this, _, window, cx| this.act(action.clone(), window, cx)),
                )
            })
            .collect();
        let press = |label: &'static str, action: Action| {
            look::button(label, false).child(label).on_click(
                cx.listener(move |this, _, window, cx| this.act(action.clone(), window, cx)),
            )
        };
        let foot = div()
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
        let grid = div()
            .id(("prefabs", open as usize))
            .flex()
            .flex_1()
            .flex_wrap()
            .content_start()
            .gap(px(12.0))
            .min_h_0()
            .overflow_y_scroll()
            .children(tiles)
            .children(is_empty.then(|| div().py_4().text_color(tint(DIM)).child(nothing_in(open))));
        // It stays as big as it is when a tab has less in it, so that nothing jumps.
        let high = (self.rooms_now().window[1] - 210.0).clamp(150.0, 460.0);
        let all = div()
            .flex()
            .flex_col()
            .min_h_0()
            .h(px(high + 90.0))
            .gap_2()
            .children(desk.message.map(|told| {
                div()
                    .flex_none()
                    .text_color(tint(ALARM))
                    .child(told.to_owned())
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(tabs),
            )
            .child(grid)
            .children((!last.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .text_color(tint(DIM))
                            .child("Carry on with"),
                    )
                    .children(last)
            }))
            .child(foot);
        let card = card("What are we making?".into(), String::new(), 746.0, all);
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

    /// One picture with its name, and what a click on it does.
    fn tile(&self, at: usize, prefab: &Prefab, cx: &mut Context<Self>) -> AnyElement {
        // A sheet of paper is taller than it is wide, and has to be large enough to see who is
        // on it.
        let height = match (self.rooms_now().is_low, prefab.does == Does::Opens) {
            (true, false) => 84.0,
            (true, true) => 124.0,
            (false, false) => 112.0,
            (false, true) => 180.0,
        };
        let start = STARTS.iter().find(|start| start.action == prefab.action);
        let picture = match &prefab.picture {
            Picture::Ready(png) => Some(self.grid.picture(png)),
            Picture::Missing if prefab.does == Does::Opens => Some(STEAK.clone()),
            _ => start.map(|start| start.picture.clone()),
        };
        // Those of creatures are on paper, and all of it has to be in sight.
        let is_whole = prefab.does == Does::Opens;
        let picture = match picture {
            Some(picture) => img(picture)
                .size_full()
                .object_fit(match is_whole {
                    true => ObjectFit::Contain,
                    false => ObjectFit::Cover,
                })
                .into_any_element(),
            None if matches!(prefab.picture, Picture::Soon) => {
                div().text_color(tint(DIM)).child("...").into_any_element()
            }
            None => {
                let tool = match prefab.does {
                    Does::Adds => Tool::Grow,
                    Does::Starts | Does::Opens => Tool::Shape,
                };
                look::icon(tool.card().icon, 34.0, DIM).into_any_element()
            }
        };
        let works = prefab.problem.is_none();
        let more = match (&prefab.problem, start) {
            (Some(problem), _) => problem.clone(),
            (None, Some(start)) => start.more.to_owned(),
            (None, None) => {
                let path = prefab.path.as_ref();
                path.map_or(String::new(), |path| path.display().to_string())
            }
        };
        let says = match &prefab.problem {
            Some(problem) => SharedString::from(problem.clone()),
            None => prefab.does.label().into(),
        };
        let action = prefab.action.clone();
        let tile = div()
            .id(("prefab", at))
            .flex()
            .flex_none()
            .flex_col()
            .w(px(164.0))
            .overflow_hidden()
            .rounded(px(8.0))
            .border_1()
            .border_color(tint(EDGE))
            .bg(tint(RAISED))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(px(height))
                    .when(is_whole, |place| place.p(px(8.0)))
                    .bg(tint(DEEP))
                    .when(!works, |picture| picture.opacity(0.4))
                    .child(picture),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tint(if works { BONE } else { DIM }))
                            .child(prefab.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(tint(DIM))
                            .child(says),
                    ),
            )
            .when(works, |tile| {
                tile.cursor_pointer()
                    .hover(|style| style.border_color(tint(BONE)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.act(action.clone(), window, cx);
                    }))
            });
        look::with_tip(tile, more).into_any_element()
    }
}
