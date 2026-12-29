//! The timeline under the creature, with the key poses of a move.

use std::{cell::Cell, rc::Rc};

use flesh_kernel::Move;
use flesh_viewport::{
    colors::{BONE, Color, DIM, EDGE, OUT, OXBLOOD, PANEL},
    desk::{Action, Desk, Timeline},
    marks::Mark,
};
use gpui::{
    AnyElement, Bounds, Context, Entity, MouseButton, MouseDownEvent, Pixels, Point, Subscription,
    Window, canvas, div, prelude::*, px,
};
use gpui_component::input::{Escape, Input, InputEvent, InputState};

use crate::{
    look::{DEEP, button, dead_button, with_tip},
    paint::{color as tint, paint},
    rooms::Rooms,
    window::Shell,
};

/// How far the ends of the line stay from the edges, so that a key fits there.
const INSET: f32 = 14.0;
/// How big a key is, from its middle.
const KEY: f32 = 7.0;
/// How close the pointer has to be to a key to grab it.
const REACH: f32 = 10.0;
/// How far the keys are from the bottom of the line.
const KEYS_UP: f32 = 13.0;
/// How far the hand goes for one more frame, and how far before it is a drag at all.
const FRAME: f32 = 3.0;

/// What the timeline remembers.
#[derive(Default)]
pub struct Time {
    held: Option<Held>,
    /// The key under the pointer.
    hot: Option<u32>,
    typing: Option<Typing>,
    /// Whether the list of moves is open.
    pub shows_moves: bool,
    /// Where the rows of buttons are, and everything on them.
    #[cfg(test)]
    pub places: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
}

/// What the hand is on.
#[derive(Clone, Copy)]
enum Held {
    /// The line itself, to go to a frame.
    Line(Track),
    Key {
        track: Track,
        from: u32,
        to: u32,
    },
    /// The number of frames, as it was, from where on the screen, and as it is now.
    Length {
        was: u32,
        start: f32,
        now: u32,
    },
}

/// Where the line is, and how many frames there are on it.
#[derive(Clone, Copy)]
struct Track {
    left: f32,
    width: f32,
    frames: u32,
}

impl Track {
    fn new(area: Bounds<Pixels>, frames: u32) -> Self {
        Self {
            left: f32::from(area.left()) + INSET,
            width: (f32::from(area.size.width) - 2.0 * INSET).max(1.0),
            frames,
        }
    }

    fn place(&self, frame: f32) -> f32 {
        self.left + self.width * frame / self.frames.max(1) as f32
    }

    fn frame_at(&self, x: f32) -> u32 {
        let share = ((x - self.left) / self.width).clamp(0.0, 1.0);
        (share * self.frames as f32).round() as u32
    }

    /// The key that is close enough to grab.
    fn key_at(&self, x: f32, keys: &[u32]) -> Option<u32> {
        let away = |key: &u32| (self.place(*key as f32) - x).abs();
        let near = keys.iter().copied();
        near.min_by(|a, b| away(a).total_cmp(&away(b)))
            .filter(|key| away(key) < REACH)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Name,
    Length,
}

/// What is typed right in the timeline.
struct Typing {
    what: What,
    was: String,
    field: Entity<InputState>,
    _heard: Subscription,
}

/// How many frames from one mark to the next, so that their numbers have room.
fn step(frames_per_point: f32) -> u32 {
    let least = 34.0 * frames_per_point;
    let nice = [1, 2, 5, 10, 15, 30, 60, 150, 300, 600];
    let mut nice = nice.into_iter();
    nice.find(|step| *step as f32 >= least).unwrap_or(1500)
}

impl Shell {
    pub fn timeline(&self, rooms: &Rooms, cx: &mut Context<Self>) -> Option<AnyElement> {
        let desk = self.app.desk();
        let timeline = desk.timeline.as_ref()?;
        let [left, top, width, height] = rooms.time()?;
        let all = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .occlude()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(6.0))
            .bg(tint(PANEL))
            .border_t_1()
            .border_color(tint(EDGE))
            .child(self.time_buttons(&desk, timeline, rooms.has_long_timeline(), cx))
            .child(self.line(&desk, timeline, cx));
        Some(all.into_any_element())
    }

    fn time_buttons(
        &self,
        desk: &Desk<'_>,
        timeline: &Timeline,
        is_long: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let press = |button: gpui::Stateful<gpui::Div>,
                     tip: &str,
                     action: Action,
                     cx: &mut Context<Self>| {
            let button = button.on_click(cx.listener(move |this, _, window, cx| {
                this.act(action.clone(), window, cx);
            }));
            with_tip(button, desk.keymap.tell(tip))
        };
        let label = if desk.is_playing { "Stop" } else { "Play" };
        let play = button("play the move", desk.is_playing)
            .w(px(54.0))
            .child(label);
        let play = press(play, "Plays the move, or stops it (`P`)", Action::Play, cx);
        let loops = button("loop the move", timeline.loops).child("Loop");
        let more = "Go back to the start when it is over, and on from there";
        let loops = press(loops, more, Action::LoopMove(!timeline.loops), cx);
        let key = if timeline.has_key() && !desk.is_playing {
            let more = "Takes out the key at this frame (`Delete`)";
            let delete = Action::DeleteKey(timeline.frame.round() as u32);
            press(
                button("delete the key", false).child("Delete key"),
                more,
                delete,
                cx,
            )
        } else {
            let more = "Keeps how it stands at this frame (`I`). Posing it does that too";
            press(
                button("set a key", false).child("Set key"),
                more,
                Action::SetKey,
                cx,
            )
        };
        let weight = button("show the weight", timeline.shows_weight).child("Weight");
        let more = "Shows where its weight is, and a ghost where that wants the body to go";
        let weight = press(weight, more, Action::ShowWeight(!timeline.shows_weight), cx);
        let take = (timeline.shows_weight && timeline.wants_elsewhere).then(|| {
            let more = "Puts the keys where the ghost is. Undo brings them back";
            let take = button("take the weight", false).child("Take it");
            press(take, more, Action::TakeWeight, cx)
        });
        let done = button("close the timeline", false).child("Done");
        let done = press(
            done,
            "Closes the timeline (`N`)",
            Action::Animate(false),
            cx,
        );

        let length = match self.typing_field(What::Length, cx) {
            Some(field) => field.w(px(92.0)).into_any_element(),
            None => {
                let now = match self.time.held {
                    Some(Held::Length { now, .. }) => now,
                    _ => timeline.frames,
                };
                let was = timeline.frames;
                let seconds = now as f32 / Move::RATE;
                let more = format!(
                    "How long the move takes, {seconds:.2} seconds. Drag it, or click to type"
                );
                let number = button("how many frames", false)
                    .cursor_ew_resize()
                    .child(format!("{now} {}", if is_long { "frames" } else { "fr" }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.end_typing(true, window, cx);
                            let start = f32::from(event.position.x);
                            let now = was;
                            this.time.held = Some(Held::Length { was, start, now });
                            cx.notify();
                        }),
                    );
                with_tip(number, more).into_any_element()
            }
        };
        let name = match self.typing_field(What::Name, cx) {
            Some(field) => field.w(px(130.0)).into_any_element(),
            None => {
                let shows = self.time.shows_moves;
                let name = button("which move", shows)
                    .flex_shrink_1()
                    .min_w(px(44.0))
                    .child(div().min_w_0().truncate().child(match is_long {
                        true => format!("Move: {}", timeline.name),
                        false => timeline.name.to_string(),
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.leave_field(window, cx);
                        this.time.shows_moves = !shows;
                        cx.notify();
                    }));
                with_tip(name, "Which move this is. Click for the others").into_any_element()
            }
        };
        // On a short row the name needs all the room there is while it is typed.
        let is_naming = matches!(&self.time.typing, Some(typing) if typing.what == What::Name);
        let weight = (is_long || !is_naming).then_some(weight);
        let take = take.filter(|_| is_long || !is_naming);
        let row = || self.row();
        let first = row().child(play).child(loops).child(key);
        let gap = || div().flex_1();
        if is_long {
            let all = first.children(weight).children(take).child(length);
            return all.child(gap()).child(name).child(done);
        }
        let second = row().children(weight).children(take).child(length);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(6.0))
            .child(first.child(gap()).child(done))
            .child(second.child(gap()).child(name))
    }

    /// A row of buttons.
    fn row(&self) -> gpui::Div {
        let row = div().flex().flex_none().items_center().gap(px(6.0));
        #[cfg(test)]
        let row = {
            let places = self.time.places.clone();
            row.on_children_prepainted(move |all, _, _| places.borrow_mut().extend(all))
        };
        row
    }

    /// The field, if that is being typed.
    fn typing_field(&self, what: What, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let typing = self.time.typing.as_ref();
        let typing = typing.filter(|typing| typing.what == what)?;
        let field = div()
            .flex_none()
            .rounded(px(7.0))
            .bg(tint(DEEP))
            // Before the field takes it for itself.
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.end_typing(false, window, cx);
            }))
            .child(Input::new(&typing.field).appearance(false));
        Some(field)
    }

    fn type_in_timeline(&mut self, what: What, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_field(window, cx);
        self.time.shows_moves = false;
        let was = match (&self.app.desk().timeline, what) {
            (Some(timeline), What::Name) => timeline.name.to_string(),
            (Some(timeline), What::Length) => timeline.frames.to_string(),
            (None, _) => return,
        };
        let text = was.clone();
        let field = cx.new(|cx| {
            let mut field = InputState::new(window, cx);
            field.set_value(text, window, cx);
            field
        });
        field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        let heard = cx.subscribe_in(&field, window, |this, _, event, window, cx| {
            // A click elsewhere keeps it too.
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.end_typing(true, window, cx);
            }
        });
        self.time.typing = Some(Typing {
            what,
            was,
            field,
            _heard: heard,
        });
        self.app.set_panels(true, true);
        cx.notify();
    }

    #[cfg(test)]
    pub fn type_length(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.type_in_timeline(What::Length, window, cx);
    }

    #[cfg(test)]
    pub fn type_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.type_in_timeline(What::Name, window, cx);
    }

    pub fn is_typing_time(&self) -> bool {
        self.time.typing.is_some()
    }

    /// Ends the typing in the timeline, if there is any, and `keeps` what was typed or not.
    pub fn end_typing(&mut self, keeps: bool, window: &mut Window, cx: &mut Context<Self>) {
        // First, or losing the keyboard would end it once more.
        let Some(typing) = self.time.typing.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        self.app.set_panels(false, false);
        cx.notify();
        let text = typing.field.read(cx).value().trim().to_owned();
        if !keeps || text == typing.was {
            return;
        }
        let action = match typing.what {
            What::Name => Some(Action::NameMove(text)),
            // "2s" and the like are no number of frames, so everything stays as it was.
            What::Length => text.parse().ok().map(Action::MoveLength),
        };
        self.app.answer(action.into_iter().collect(), None, false);
        self.follow(window, cx);
    }

    fn line(
        &self,
        desk: &Desk<'_>,
        timeline: &Timeline,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // Where it is, known once it is laid out.
        let place: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let [placed, hovered] = [place.clone(), place.clone()];
        let shown = Shown {
            frame: timeline.frame,
            frames: timeline.frames,
            worked_out: timeline.worked_out,
            keys: timeline.keys.clone(),
            hot: self.time.hot,
            held: match self.time.held {
                Some(Held::Key { from, to, .. }) => Some((from, to)),
                _ => None,
            },
        };
        let is_playing = desk.is_playing;
        let keys = timeline.keys.clone();
        let frames = timeline.frames;
        let is_on_key = |event: Point<Pixels>, area: Bounds<Pixels>| {
            (f32::from(area.bottom() - event.y) - KEYS_UP).abs() < REACH
        };
        let is_hot = self.time.hot.is_some();
        div()
            .id("line of time")
            .flex_1()
            .min_h_0()
            .rounded(px(5.0))
            .bg(tint(DEEP))
            .when(is_hot, |line| line.cursor_ew_resize())
            .child(
                canvas(
                    move |bounds, _, _| placed.set(bounds),
                    move |area, _, window, cx| paint(&shown.marks(area), area.origin, window, cx),
                )
                .size_full(),
            )
            .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
                if !is_over && this.time.hot.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener({
                let keys = keys.clone();
                move |this, event: &gpui::MouseMoveEvent, _, cx| {
                    let area = hovered.get();
                    let track = Track::new(area, frames);
                    let hot = is_on_key(event.position, area)
                        .then(|| track.key_at(event.position.x.into(), &keys))
                        .flatten();
                    if this.time.hot != hot {
                        this.time.hot = hot;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.leave_field(window, cx);
                    let area = place.get();
                    let track = Track::new(area, frames);
                    let x = f32::from(event.position.x);
                    let key = is_on_key(event.position, area)
                        .then(|| track.key_at(x, &keys))
                        .flatten();
                    let (held, frame) = match key {
                        Some(from) => (
                            Held::Key {
                                track,
                                from,
                                to: from,
                            },
                            from,
                        ),
                        None => (Held::Line(track), track.frame_at(x)),
                    };
                    this.time.held = Some(held);
                    if is_playing {
                        this.app.answer(vec![Action::Play], None, false);
                    }
                    this.go_to_frame(frame, window, cx);
                }),
            )
    }

    fn go_to_frame(&mut self, frame: u32, window: &mut Window, cx: &mut Context<Self>) {
        let desk = self.app.desk();
        let is_there = desk
            .timeline
            .as_ref()
            .is_some_and(|it| it.frame == frame as f32);
        if !is_there {
            self.app.answer(vec![Action::GoToFrame(frame)], None, false);
            self.follow(window, cx);
        }
        cx.notify();
    }

    /// Moves what the hand has on the timeline. Returns whether there is anything.
    pub fn pull_time(
        &mut self,
        to: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let x = f32::from(to.x);
        match &mut self.time.held {
            None => return false,
            Some(Held::Line(track)) => {
                let frame = track.frame_at(x);
                self.go_to_frame(frame, window, cx);
            }
            Some(Held::Key { track, to, .. }) => *to = track.frame_at(x),
            Some(Held::Length { was, start, now }) => {
                let by = ((x - *start) / FRAME).trunc();
                *now = (*was as f32 + by).clamp(1.0, Move::LONGEST as f32) as u32;
            }
        }
        cx.notify();
        true
    }

    /// The hand lets go, and all it did is one step to undo.
    pub fn drop_time(&mut self, copies: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(held) = self.time.held.take() else {
            return false;
        };
        cx.notify();
        let action = match held {
            Held::Key { from, to, .. } if from != to => Action::SlideKey { from, to, copies },
            Held::Length { was, now, .. } if was != now => Action::MoveLength(now),
            Held::Length { .. } => {
                self.type_in_timeline(What::Length, window, cx);
                return true;
            }
            _ => return true,
        };
        self.app.answer(vec![action], None, false);
        self.follow(window, cx);
        true
    }

    /// The list of moves, over the timeline.
    pub fn moves(&self, rooms: &Rooms, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.time.shows_moves {
            return None;
        }
        let desk = self.app.desk();
        let timeline = desk.timeline.as_ref()?;
        let [left, top, width, _] = rooms.time()?;
        let row = |id: gpui::ElementId, is_on: bool| {
            button(id, is_on)
                .justify_start()
                .when(!is_on, |row| row.bg(tint(PANEL)))
        };
        let shell = cx.entity();
        let act = |action: Action| {
            let shell = shell.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                shell.update(cx, |this, cx| {
                    this.time.shows_moves = false;
                    this.act(action.clone(), window, cx);
                });
            }
        };
        let names = timeline.names.iter().enumerate().map(|(i, name)| {
            row(("move", i).into(), *name == timeline.name)
                .child(div().min_w_0().truncate().child(name.to_string()))
                .on_click(act(Action::PickMove(name.to_string())))
        });
        let names: Vec<_> = names.collect();
        let has_names = !names.is_empty();
        let is_there = timeline.names.contains(&timeline.name);
        let delete = format!("Delete {}", timeline.name);
        let list = div()
            .id("moves")
            .occlude()
            .absolute()
            .right(px(rooms.window[0] - left - width + 6.0))
            .bottom(px(rooms.window[1] - top + 4.0))
            .w(px(220.0))
            .max_h(px((top - rooms.top - 12.0).max(80.0)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(px(5.0))
            .rounded(px(9.0))
            .border_1()
            .border_color(tint(EDGE))
            .bg(tint(PANEL))
            .shadow_lg()
            // A click in here is not one beside it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(names)
            .children(has_names.then(|| div().flex_none().h(px(1.0)).m(px(5.0)).bg(tint(EDGE))))
            .child(
                row("new move".into(), false)
                    .child("+ New move")
                    .on_click(act(Action::NewMove)),
            )
            .child(if is_there {
                row("rename move".into(), false).child("Rename").on_click(
                    cx.listener(|this, _, window, cx| {
                        this.type_in_timeline(What::Name, window, cx)
                    }),
                )
            } else {
                dead_button("rename move", "It has no key yet")
                    .justify_start()
                    .child("Rename")
            })
            .child(if is_there {
                row("delete move".into(), false)
                    .child(delete)
                    .on_click(act(Action::DeleteMove))
            } else {
                dead_button("delete move", "It has no key yet")
                    .justify_start()
                    .child(delete)
            });
        let behind = div()
            .id("behind the moves")
            .absolute()
            .inset_0()
            .occlude()
            .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.time.shows_moves = false;
                cx.notify();
            }))
            .child(list);
        Some(behind.into_any_element())
    }
}

/// All that the line shows.
struct Shown {
    frame: f32,
    frames: u32,
    /// How much is worked out of what is loose, while that is under way.
    worked_out: Option<f32>,
    keys: Vec<u32>,
    hot: Option<u32>,
    /// Where the key in hand comes from, and where it is.
    held: Option<(u32, u32)>,
}

impl Shown {
    fn marks(&self, area: Bounds<Pixels>) -> Vec<Mark> {
        // The marks are counted from the top left of the line.
        let track = Track {
            left: INSET,
            ..Track::new(area, self.frames)
        };
        let height = f32::from(area.size.height);
        let middle = height - KEYS_UP;
        let number = |frame: u32, y: f32, color: Color| {
            let text = frame.to_string();
            let half = 3.1 * text.len() as f32;
            Mark::Text {
                at: [track.place(frame as f32) - half, y].into(),
                text,
                size: 11.0,
                color,
            }
        };
        let upright = |x: f32, top: f32, width: f32, color: Color| Mark::Line {
            points: vec![[x, top].into(), [x, height].into()],
            stroke: (width, color),
        };
        let diamond = |frame: u32, fill: Color| {
            let x = track.place(frame as f32);
            let corners = [(0.0, -KEY), (KEY, 0.0), (0.0, KEY), (-KEY, 0.0)];
            Mark::Shape {
                corners: corners
                    .map(|(dx, dy)| [x + dx, middle + dy].into())
                    .to_vec(),
                fill,
                edge: Some((1.0, DEEP)),
            }
        };
        let mut marks = Vec::new();
        let step = step(self.frames as f32 / track.width);
        for frame in (0..=self.frames).step_by(step as usize) {
            let x = track.place(frame as f32);
            marks.push(upright(x, 17.0, 1.0, DIM.faded(0.35)));
            marks.push(number(frame, 8.0, DIM));
        }
        if let Some(part) = self.worked_out {
            let ends = [0.0, self.frames as f32 * part];
            marks.push(Mark::Line {
                points: ends
                    .map(|frame| [track.place(frame), height - 1.0].into())
                    .to_vec(),
                stroke: (2.0, OXBLOOD),
            });
        }
        marks.push(upright(track.place(self.frame), 0.0, 2.0, OUT));
        for key in &self.keys {
            // One in hand leaves an empty place behind.
            let is_held = self.held.is_some_and(|(from, _)| from == *key);
            let is_bright = self.frame == *key as f32 || self.hot == Some(*key);
            let color = if is_bright { OUT } else { BONE };
            marks.push(diamond(
                *key,
                if is_held { color.faded(0.35) } else { color },
            ));
        }
        if let Some((_, to)) = self.held {
            marks.push(diamond(to, OXBLOOD));
            marks.push(number(to, 8.0, BONE));
        }
        marks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_comes_back_from_where_it_is_shown() {
        let track = Track {
            left: 300.0,
            width: 471.0,
            frames: 120,
        };
        for frame in 0..=120 {
            assert_eq!(track.frame_at(track.place(frame as f32)), frame);
        }
        assert_eq!([track.frame_at(0.0), track.frame_at(9000.0)], [0, 120]);
        let keys = [0, 12, 14, 120];
        assert_eq!(track.key_at(track.place(12.4), &keys), Some(12));
        assert_eq!(track.key_at(track.place(60.0), &keys), None);
    }
}
