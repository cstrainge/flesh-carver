//! The search for commands, over everything else: type, pick with the arrows, Enter.

use flesh_viewport::{
    colors::{BONE, DIM, EDGE, OXBLOOD, PANEL},
    commands::{self, Command},
    desk::Action,
    find,
};
use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, ScrollHandle, SharedString, Subscription, Window,
    div, prelude::*, px, rgba,
};
use gpui_component::input::{Escape, Input, InputEvent, InputState, MoveDown, MoveUp};

use super::Shell;
use crate::{help::rich, paint::color as tint};

const ROW: f32 = 46.0;
/// How many rows show at once, if the window is high enough.
const ROWS: f32 = 10.0;

/// It is there as long as the search is open, so it starts empty each time.
pub struct Search {
    pub field: Entity<InputState>,
    /// Which of the commands that were found is picked.
    pub marked: usize,
    list: ScrollHandle,
    _typed: Subscription,
}

/// What was found, the tag it was found by, and the title it is under in the whole list.
pub struct Hit {
    pub command: Command,
    why: Option<String>,
    title: Option<String>,
}

impl Search {
    fn open(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("What do you want to do?"));
        field.update(cx, |field, cx| field.focus(window, cx));
        let typed = cx.subscribe_in(&field, window, |shell, _, event, window, cx| match event {
            InputEvent::Change => {
                if let Some(search) = &mut shell.search {
                    search.marked = 0;
                    search.list.scroll_to_item(0);
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let marked = shell.search.as_ref().map(|search| search.marked);
                shell.run_found(marked.unwrap_or_default(), window, cx);
            }
            _ => {}
        });
        Self {
            field,
            marked: 0,
            list: ScrollHandle::new(),
            _typed: typed,
        }
    }
}

impl From<Command> for Hit {
    fn from(command: Command) -> Self {
        Self {
            command,
            why: None,
            title: None,
        }
    }
}

impl Shell {
    /// Opens or closes the search if the app wants that.
    pub fn follow_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_open = self.search.is_some();
        if self.app.searches() == is_open {
            return;
        }
        if is_open {
            self.search = None;
            window.focus(&self.focus, cx);
        } else {
            self.search = Some(Search::open(window, cx));
        }
        self.app.set_panels(!is_open, !is_open);
        cx.notify();
    }

    pub fn found(&self, cx: &Context<Self>) -> Vec<Hit> {
        let Some(search) = &self.search else {
            return Vec::new();
        };
        let desk = self.app.desk();
        let all = commands::all(&desk).into_iter();
        let all: Vec<_> = all.map(|command| self.marked(command)).collect();
        let text = search.field.read(cx).value();
        let found = find::find(&all, &text, desk.recent).into_iter();
        let own = found.map(|found| Hit {
            command: found.command.clone(),
            why: found.why,
            title: found.title,
        });
        own.collect()
    }

    fn run_found(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let command = self.found(cx).into_iter().nth(at).map(|hit| hit.command);
        let Some(command) = command.filter(|command| command.why_not.is_none()) else {
            return;
        };
        // Closed first, or what the command does would wait for the field.
        let close = vec![Action::Ran(command.label.clone())];
        self.app.answer(close, None, false);
        self.follow_search(window, cx);
        self.run(command, window, cx);
    }

    fn mark(&mut self, is_down: bool, cx: &mut Context<Self>) {
        let count = self.found(cx).len();
        let Some(search) = self.search.as_mut().filter(|_| count > 0) else {
            return;
        };
        let step = if is_down { 1 } else { count - 1 };
        search.marked = (search.marked.min(count - 1) + step) % count;
        search.list.scroll_to_item(search.marked);
        cx.notify();
    }

    pub fn show_search(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let search = self.search.as_ref()?;
        let found = self.found(cx);
        let marked = search.marked.min(found.len().saturating_sub(1));
        let nothing = found.is_empty().then(|| {
            let text = match self.app.desk().choices {
                Some(_) => "Start or open a creature first. Then all tools are in here too.",
                None => {
                    "I don't know that one. Try other words, or empty the box to see everything."
                }
            };
            div().p_2().text_color(tint(DIM)).child(text)
        });
        let mut rows = Vec::new();
        let mut above = None;
        for (i, hit) in found.into_iter().enumerate() {
            // It belongs to the row, so that rows can be counted.
            let title = hit
                .title
                .clone()
                .filter(|title| above.as_ref() != Some(title));
            let title = title.map(|title| {
                above = Some(title.clone());
                heading(title)
            });
            let row = row(i, hit, i == marked, cx);
            rows.push(div().flex_none().children(title).child(row));
        }
        let room = window.viewport_size();
        let height = (room.height - px(90.0)).min(px(ROWS * ROW));
        let list = div()
            .id("found")
            .max_h(height)
            .overflow_y_scroll()
            .track_scroll(&search.list)
            .children(rows);
        let card = div()
            .id("search")
            .occlude()
            .w((room.width - px(24.0)).min(px(600.0)))
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap_1()
            .rounded_xl()
            .border_1()
            .border_color(tint(EDGE))
            .bg(tint(PANEL))
            // Before the field takes them for itself.
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                this.mark(true, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                this.mark(false, cx);
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                cx.stop_propagation();
                this.act(Action::Search(false), window, cx);
            }))
            .child(Input::new(&search.field).appearance(false).text_lg())
            .children(nothing)
            .child(list);
        let behind = div()
            .id("behind the search")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(4.0))
            .bg(rgba(0x0000003C))
            .on_click(cx.listener(|this, _, window, cx| {
                this.act(Action::Search(false), window, cx);
            }))
            // A click on the card is not one beside it.
            .child(card.on_click(|_, _, cx| cx.stop_propagation()));
        Some(behind.into_any_element())
    }
}

pub fn heading(title: String) -> impl IntoElement {
    div()
        .px(px(10.0))
        .pt(px(10.0))
        .pb(px(2.0))
        .text_size(px(12.0))
        .text_color(tint(DIM))
        .child(SharedString::from(title))
}

/// Its name, its keys, and under them what it does. The menus have the same.
pub fn told(hit: &Hit, is_marked: bool) -> Div {
    let command = &hit.command;
    let can = command.why_not.is_none();
    let (color, dim) = match (can, is_marked) {
        (true, true) => (BONE, BONE.faded(0.8)),
        (true, false) => (BONE, DIM),
        (false, _) => (DIM, DIM),
    };
    let name = command.name(hit.title.as_deref()).to_owned();
    let keys = command.keys.first().map(|keys| keys.label());
    let on = command.is_on.then_some("on");
    let more = command.why_not.unwrap_or(&command.more);
    let small = |text: String| {
        let text = div()
            .flex_none()
            .text_size(px(12.0))
            .child(SharedString::from(text));
        text.font_weight(FontWeight::SEMIBOLD).text_color(tint(dim))
    };
    let first = div()
        .flex()
        .items_baseline()
        .gap_2()
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::BOLD)
                .text_color(tint(color))
                .child(SharedString::from(name)),
        )
        .children(keys.map(small))
        .children(on.map(|on| small(on.to_owned())))
        .child(div().flex_1())
        // So that it is clear why it is here, and what we call it.
        .children(hit.why.clone().map(|why| {
            let why = SharedString::from(format!("\u{201C}{why}\u{201D}"));
            let why = div().min_w_0().truncate().text_size(px(12.0)).child(why);
            why.text_color(tint(dim))
        }));
    let second = (!more.is_empty()).then(|| {
        let more = rich(more);
        let second = div().w_full().truncate().text_size(px(12.0));
        second.text_color(tint(dim)).child(more)
    });
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(first)
        .children(second)
}

fn row(at: usize, hit: Hit, is_marked: bool, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    div()
        .id(at)
        .h(px(ROW))
        .flex_none()
        .flex()
        .items_center()
        .px(px(10.0))
        .rounded_md()
        .when(is_marked, |row| row.bg(tint(OXBLOOD)))
        .cursor_pointer()
        .child(told(&hit, is_marked))
        // Only if the mouse moves, and not when the list moves under it.
        .on_mouse_move(cx.listener(move |this, _, _, cx| {
            if let Some(search) = this.search.as_mut().filter(|search| search.marked != at) {
                search.marked = at;
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.run_found(at, window, cx);
        }))
}
