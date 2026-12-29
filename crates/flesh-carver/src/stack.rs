//! What the creature is made of, from the clothes down to the rig, at the left edge of the
//! view. A click or a drag along it goes that deep. Nothing ever has to be picked here.

use flesh_viewport::{
    Anatomy,
    colors::{BONE, DIM, OXBLOOD, PANEL, RAISED, WHITE},
    desk::{Action, Desk},
};
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, Window, div, prelude::*, px,
};

use crate::{look, paint::color as tint, rooms::Rooms, window::Shell};

/// The stack while the pointer is on it or holds it.
#[derive(Default)]
pub struct Stack {
    pub hot: Option<Anatomy>,
    is_held: bool,
}

impl Stack {
    /// Whether to show the names where there is only room for the colors.
    pub fn is_open(&self) -> bool {
        self.is_held || self.hot.is_some()
    }
}

/// Which of them is there, however far beside the stack.
fn at_height(rooms: &Rooms, at: Point<Pixels>) -> Anatomy {
    let [_, top, _, height] = rooms.stack();
    let count = Anatomy::ALL.len();
    let row = ((f32::from(at.y) - top) / height * count as f32).max(0.0) as usize;
    Anatomy::ALL[count - 1 - row.min(count - 1)]
}

impl Shell {
    pub fn stack_title(&self, rooms: &Rooms) -> Option<impl IntoElement + use<>> {
        let [left, top, width, height] = rooms.stack_title()?;
        let title = look::title("Anatomy")
            .id("anatomy title")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .px(px(6.0))
            .flex()
            .items_center()
            .occlude()
            .bg(tint(PANEL.faded(0.92)));
        Some(look::with_tip(
            title,
            "What the creature is made of. Click one to see and work that deep.",
        ))
    }

    pub fn stack(&self, rooms: &Rooms, desk: &Desk<'_>, cx: &mut Context<Self>) -> AnyElement {
        let [left, top, width, height] = rooms.stack();
        let row_height = height / Anatomy::ALL.len() as f32;
        let has_names = width > Rooms::STACK[0];
        let rows = Anatomy::ALL.into_iter().rev().map(|what| {
            let is_here = what == desk.depth;
            let is_away = what > desk.depth;
            let color = tint(what.color());
            let mark = div()
                .flex_none()
                .w(px(if has_names { 18.0 } else { width }))
                .h_full()
                .map(|mark| match is_away {
                    true => mark.border_1().border_color(color),
                    false => mark.bg(color),
                })
                .when(is_here && !has_names, |mark| {
                    mark.border_2().border_color(tint(WHITE))
                });
            let is_empty = !desk.has[what as usize];
            let words = if is_here {
                BONE
            } else if is_empty || is_away {
                DIM
            } else {
                BONE
            };
            div()
                .id(what.label())
                .flex()
                .items_center()
                .gap(px(8.0))
                .h(px(row_height))
                .text_color(tint(words))
                .when(is_here, |row| {
                    row.bg(tint(OXBLOOD)).font_weight(FontWeight::BOLD)
                })
                .when(!is_here && !is_empty, |row| {
                    row.font_weight(FontWeight::SEMIBOLD)
                })
                .when(!is_here && self.stack.hot == Some(what), |row| {
                    row.bg(tint(RAISED))
                })
                .child(mark)
                .when(has_names, |row| row.child(what.label()))
        });
        div()
            .id("anatomy")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .occlude()
            .flex()
            .flex_col()
            .bg(tint(PANEL.faded(0.92)))
            .text_size(px(if row_height < 20.0 { 11.5 } else { 13.0 }))
            .line_height(px(row_height.min(18.0)))
            .cursor(CursorStyle::ResizeUpDown)
            .children(rows)
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let hot = Some(at_height(this.rooms_now(), event.position));
                if hot != this.stack.hot {
                    this.stack.hot = hot;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, is_on, _, cx| {
                if !is_on {
                    this.stack.hot = None;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.stack.is_held = true;
                    this.pull_stack(event.position, window, cx);
                }),
            )
            .into_any_element()
    }

    /// Goes as deep as the pointer is. Returns whether the stack is held at all.
    pub fn pull_stack(
        &mut self,
        to: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.stack.is_held {
            return false;
        }
        let what = at_height(self.rooms_now(), to);
        self.stack.hot = Some(what);
        if what != self.app.desk().depth {
            self.act(Action::Depth(what), window, cx);
        }
        cx.notify();
        true
    }

    pub fn drop_stack(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let was_held = std::mem::take(&mut self.stack.is_held);
        if was_held {
            let [left, top, width, height] = self.rooms_now().stack();
            let [x, y] = [to.x, to.y].map(f32::from);
            let is_on = (left..left + width).contains(&x) && (top..top + height).contains(&y);
            self.stack.hot = self.stack.hot.filter(|_| is_on);
            cx.notify();
        }
        was_held
    }
}
