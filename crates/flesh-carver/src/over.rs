//! What lies over the creature: the brush, the ball that turns the view, and the outline of
//! the whole creature.

use std::{cell::Cell, rc::Rc};

use flesh_creature::EditLayer;
use flesh_viewport::{
    Tool,
    ball::{self, BallPart},
    colors::{ALARM, BONE, DIM, EDGE, OXBLOOD, PANEL},
    commands,
    desk::{Action, Desk, Spin},
    plain,
    settings::{About, BONE_STRENGTH, Group, Setting, Slide},
};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, ObjectFit, Pixels, Point, SharedString, Window, canvas, div, img, prelude::*,
    px,
};

use crate::{
    layers::TITLE,
    look::{self, with_tip},
    paint::{color as tint, paint},
    rooms::Rooms,
    window::Shell,
};

/// The ball while the pointer is on it or holds it.
#[derive(Default)]
pub struct Ball {
    hot: Option<BallPart>,
    /// Where it was pressed, on what, and whether it has moved from there.
    held: Option<(Point<Pixels>, BallPart, bool)>,
}

/// How far a press may slip and still be a click.
const SLIP: f32 = 3.0;

/// The sliders that the brush in hand has there, with the group that each comes from.
fn brush_sliders<'a>(
    desk: &Desk<'_>,
    groups: &'a [Group],
) -> impl Iterator<Item = (&'a Group, &'a Slide)> + use<'a> {
    let is_brush = matches!(desk.tool, Tool::Sculpt | Tool::Mask | Tool::Scar);
    let groups = groups
        .iter()
        .filter(move |group| is_brush && group.about == About::Tool);
    groups.flat_map(|group| {
        group
            .settings
            .iter()
            .filter_map(move |setting| match setting {
                Setting::Slide(slide)
                    if ["Size", "Width", "Strength"].contains(&slide.label.as_str()) =>
                {
                    Some((group, slide))
                }
                _ => None,
            })
    })
}

/// How wide the sliders and the switch are.
pub fn brush_width(desk: &Desk<'_>) -> f32 {
    let groups = plain::groups(desk);
    let sliders = 132.0 * brush_sliders(desk, &groups).count() as f32;
    let mirror = if desk.can_mirror { 82.0 } else { 0.0 };
    match sliders + mirror {
        0.0 => 0.0,
        width => width + 8.0,
    }
}

/// What the sign for the edit layer in hand says.
fn sign_text(desk: &Desk<'_>, shows_list: bool) -> Option<String> {
    let Some(layer) = &desk.layer else {
        if !desk.can_make_sliders {
            return None;
        }
        if desk.sliders.iter().any(|slider| slider.layer.is_some()) {
            return Some("Working on the plain creature".to_owned());
        }
        // Without the list in sight, this is the way to it.
        return (!shows_list).then(|| TITLE.to_owned());
    };
    let why = desk.why_not_on_layer.clone();
    Some(why.unwrap_or_else(|| format!("Working on {}", layer.label)))
}

/// About how wide it is. It covers no more of the creature than it has to.
pub fn sign_width(desk: &Desk<'_>, shows_list: bool) -> f32 {
    let wide = |text: &str| 26.0 + 8.0 * text.chars().count() as f32;
    let mend = mend(desk).map_or(0.0, |(word, _)| 6.0 + wide(word));
    sign_text(desk, shows_list).map_or(0.0, |text| wide(&text) + mend)
}

/// What makes it possible to work on the layer in hand, if it is not.
fn mend(desk: &Desk<'_>) -> Option<(&'static str, Action)> {
    let layer = desk.layer.as_ref()?;
    let state = layer.layer?;
    let (word, state) = match state {
        EditLayer {
            is_locked: true, ..
        } => (
            "Unlock it",
            EditLayer {
                is_locked: false,
                ..state
            },
        ),
        EditLayer {
            is_hidden: true, ..
        } => (
            "Show it",
            EditLayer {
                is_hidden: false,
                ..state
            },
        ),
        _ => return None,
    };
    Some((word, Action::SetLayer(layer.name.clone(), state)))
}

fn from_corner(at: Point<Pixels>, area: Bounds<Pixels>) -> [f32; 2] {
    let at = at - area.origin;
    [at.x, at.y].map(f32::from)
}

impl Shell {
    pub fn over(&self, rooms: &Rooms, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let desk = self.app.desk();
        if desk.choices.is_some() {
            return Vec::new();
        }
        let place = |[left, top, width, height]: [f32; 4]| {
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .h(px(height))
                .occlude()
        };
        let brush = rooms.brush().and_then(|room| {
            let inside = self.brush(&desk, cx)?;
            Some(place(room).child(inside).into_any_element())
        });
        let ball = rooms.ball().map(|room| {
            place(room)
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(self.ball(&desk, cx))
                .child(self.under_ball(&desk, cx))
                .into_any_element()
        });
        let outline = rooms.outline().map(|room| {
            place(room)
                .child(self.outline(&desk, cx))
                .into_any_element()
        });
        let sign = rooms.sign().and_then(|room| {
            let inside = self.sign(&desk, cx)?;
            Some(place(room).child(inside).into_any_element())
        });
        let stack = Some(self.stack(rooms, &desk, cx));
        let title = self.stack_title(rooms).map(IntoElement::into_any_element);
        [brush, sign, ball, outline, title, stack]
            .into_iter()
            .flatten()
            .collect()
    }

    /// The size and the strength of what is in hand, and whether it works on both sides.
    fn brush(&self, desk: &Desk<'_>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let groups = plain::groups(desk);
        let slides: Vec<_> = brush_sliders(desk, &groups)
            .map(|(group, slide)| {
                let id = format!("over {}", slide.label);
                div().w(px(118.0)).child(self.slide(&id, group, slide, cx))
            })
            .collect();
        let mirror = desk.can_mirror.then(|| {
            let is_on = desk.is_mirrored;
            let switch = look::button("mirror", is_on)
                .child("Mirror")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.act(Action::Mirror(!is_on), window, cx);
                }));
            with_tip(
                switch,
                desk.keymap
                    .tell("What you do on one side happens on the other too (`M`)"),
            )
        });
        if slides.is_empty() && mirror.is_none() {
            return None;
        }
        let bar = div()
            .flex()
            .items_center()
            .gap(px(14.0))
            .h_full()
            .px(px(10.0))
            .rounded(px(9.0))
            .bg(tint(PANEL.faded(0.88)))
            .children(slides)
            .children(mirror);
        Some(bar.into_any_element())
    }

    /// Which edit layer everything goes on, or why nothing can.
    fn sign(&self, desk: &Desk<'_>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = sign_text(desk, self.rooms_now().side > 0.0)?;
        let is_stuck = desk.why_not_on_layer.is_some();
        let color = if is_stuck { ALARM } else { BONE };
        let sign = look::button("edit layer in hand", false)
            .min_w_0()
            .justify_start()
            .text_color(tint(color))
            .child(div().min_w_0().truncate().child(text))
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_side();
                this.point_at("Edit layers: ");
                cx.notify();
            }));
        let more = match desk.layer {
            Some(_) => "Everything but poses goes on this edit layer. Click for all of them",
            None if desk.sliders.iter().any(|slider| slider.layer.is_some()) => {
                "What you do goes on the creature itself. Click for the edit layers"
            }
            None => "Keeps what you do apart, so that you can hide or fade it later",
        };
        let mend = mend(desk).map(|(word, action)| {
            look::button("mend edit layer", false)
                .flex_none()
                .child(word)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.act(action.clone(), window, cx);
                }))
        });
        let both = div().flex().max_w_full().gap(px(6.0));
        let both = both.child(with_tip(sign, more)).children(mend);
        Some(both.into_any_element())
    }

    fn ball(&self, desk: &Desk<'_>, cx: &mut Context<Self>) -> AnyElement {
        let [width, height] = ball::ROOM;
        let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let (placed, pressed) = (area.clone(), area.clone());
        let held = self.ball.held.map(|(_, part, _)| part);
        let hot = held.or(self.ball.hot);
        let marks = ball::ball(desk, hot);
        let cursor = match hot {
            Some(BallPart::Bar(flesh_viewport::Axis::Around)) => CursorStyle::ResizeLeftRight,
            Some(BallPart::Bar(_)) => CursorStyle::ResizeUpDown,
            Some(BallPart::End(_)) if desk.turns.is_none() => CursorStyle::PointingHand,
            _ if held.is_some() => CursorStyle::ClosedHand,
            Some(_) => CursorStyle::OpenHand,
            None => CursorStyle::Arrow,
        };
        let letters = ball::letters(&desk.camera).map(|(letter, [x, y])| {
            div()
                .absolute()
                .left(px(x - 10.0))
                .top(px(y - 10.0))
                .size(px(20.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::BOLD)
                .text_color(tint(PANEL))
                .child(letter)
        });
        let words = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .px(px(6.0))
                    .rounded(px(6.0))
                    .bg(tint(ball::words_color(desk)))
                    .text_size(px(12.5))
                    .whitespace_nowrap()
                    .child(SharedString::from(ball::words(desk, hot))),
            );
        div()
            .id("ball")
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .cursor(cursor)
            .child(
                canvas(
                    move |bounds, _, _| placed.set(bounds),
                    move |bounds, _, window, cx| paint(&marks, bounds.origin, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .children(letters)
            .child(words)
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let at = from_corner(event.position, area.get());
                let hot = ball::part_at(&this.app.desk().camera, at);
                if hot != this.ball.hot {
                    this.ball.hot = hot;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, is_on, _, cx| {
                if !is_on {
                    this.ball.hot = None;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let at = from_corner(event.position, pressed.get());
                    let part = ball::part_at(&this.app.desk().camera, at);
                    this.ball.held = part.map(|part| (event.position, part, false));
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// Goes on turning the view with the ball. Returns whether it is held at all.
    pub fn pull_ball(
        &mut self,
        to: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((from, part, has_moved)) = self.ball.held else {
            return false;
        };
        let by = [to.x - from.x, to.y - from.y].map(f32::from);
        if !has_moved && by[0].hypot(by[1]) < SLIP {
            return true;
        }
        let start = (!has_moved).then(|| Spin::Start(part.axis(), ball::PACE));
        self.ball.held = Some((from, part, true));
        let spins = start.into_iter().chain([Spin::By(by)]);
        self.act_all(spins.map(Action::Spin).collect(), window, cx);
        true
    }

    pub fn drop_ball(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((_, part, has_moved)) = self.ball.held.take() else {
            return false;
        };
        match (part, has_moved) {
            (_, true) => self.act(Action::Spin(Spin::End), window, cx),
            (BallPart::End(face), false) => self.act(Action::Face(face), window, cx),
            _ => cx.notify(),
        }
        true
    }

    fn under_ball(&self, desk: &Desk<'_>, cx: &mut Context<Self>) -> AnyElement {
        let back = match desk.can_look_back {
            true => look::button("back", false).on_click(
                cx.listener(|this, _, window, cx| this.act(Action::LookBack, window, cx)),
            ),
            false => look::dead_button("back", ""),
        };
        let shows = desk.shows_ground;
        let ground =
            look::button("ground", shows).on_click(cx.listener(move |this, _, window, cx| {
                this.act(Action::ShowGround(!shows), window, cx);
            }));
        let small = |button: gpui::Stateful<gpui::Div>, name: &'static str, tip: &str| {
            with_tip(button, desk.keymap.tell(tip))
                .flex_1()
                .h(px(26.0))
                .px(px(4.0))
                .text_size(px(12.5))
                .child(name)
        };
        let shows = desk.show_bones;
        let bones =
            look::button("bones", shows).on_click(cx.listener(move |this, _, window, cx| {
                this.act(Action::ShowBones(!shows), window, cx)
            }));
        let row = || div().flex().items_center().gap(px(4.0));
        let first = row()
            .child(small(back, "Back", "The view before this one (`,`)"))
            .child(small(
                ground,
                "Ground",
                "A grid under the creature that shows level (`G`)",
            ));
        let groups = plain::groups(desk);
        let strength = groups.iter().find_map(|group| {
            let slide = group.settings.iter().find_map(|setting| match setting {
                Setting::Slide(slide) if slide.label == BONE_STRENGTH => Some(slide),
                _ => None,
            })?;
            let track = self.track("over bones", group, slide, cx);
            let tip = "How strongly the bones cover the flesh";
            Some(with_tip(track, tip).flex_1())
        });
        let second = row()
            .child(small(
                bones,
                "Bones",
                "Shows the bones and joints, or hides them to see the creature as it is (`B`)",
            ))
            .children(strength);
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(first)
            .child(second)
            .into_any_element()
    }

    /// Always the whole creature, with a frame around what the view shows of it.
    fn outline(&self, desk: &Desk<'_>, cx: &mut Context<Self>) -> AnyElement {
        const SIDE: f32 = Rooms::OUTLINE;
        let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let placed = area.clone();
        let [_, _, width, height] = self.rooms_now().view();
        let frame = desk.is_close.then(|| {
            let [x, y] = desk.whole.locate(desk.camera.target);
            let tall = SIDE * desk.camera.distance / desk.whole.distance;
            let wide = tall * width / height;
            // It stays in the picture, however far away the view is.
            let [left, right] = [x * SIDE - 0.5 * wide, x * SIDE + 0.5 * wide]
                .map(|x| (x + 0.5 * SIDE).clamp(1.0, SIDE - 1.0));
            let [top, bottom] = [-y * SIDE - 0.5 * tall, -y * SIDE + 0.5 * tall]
                .map(|y| (y + 0.5 * SIDE).clamp(1.0, SIDE - 1.0));
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px((right - left).max(6.0)))
                .h(px((bottom - top).max(6.0)))
                .border_2()
                .border_color(tint(OXBLOOD))
        });
        let image = self.outline_image().map(|image| {
            img(image)
                .absolute()
                .size_full()
                .object_fit(ObjectFit::Fill)
        });
        let picture = div()
            .id("outline")
            .relative()
            .flex_none()
            .size(px(SIDE))
            .rounded(px(9.0))
            .overflow_hidden()
            .bg(tint(PANEL.faded(0.88)))
            .border_1()
            .border_color(tint(EDGE))
            .cursor_pointer()
            .child(
                canvas(move |bounds, _, _| placed.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .children(image)
            .children(frame)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let [x, y] = from_corner(event.position, area.get());
                    let at = [x / SIDE - 0.5, 0.5 - y / SIDE];
                    this.act(Action::GoTo(at), window, cx);
                }),
            );
        let key = commands::step_key(desk.keymap);
        let (words, can) = match (desk.is_close, desk.can_step_in, key) {
            (true, _, Some(key)) => (format!("{key} steps back"), true),
            (true, _, None) => ("Step back".to_owned(), true),
            (false, true, Some(key)) => (format!("{key} goes back in"), true),
            (false, true, None) => ("Go back in".to_owned(), true),
            (false, false, _) => ("Whole creature".to_owned(), false),
        };
        let step = div()
            .id("step")
            .h(px(20.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.5))
            .rounded(px(6.0))
            .bg(tint(PANEL.faded(0.88)))
            .text_color(tint(if can { BONE } else { DIM }))
            .child(words)
            .when(can, |step| {
                step.cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.act(Action::Step, window, cx)))
            });
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(with_tip(picture, "Click a spot to go there"))
            .child(step)
            .into_any_element()
    }
}
