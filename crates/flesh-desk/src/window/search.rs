//! The search for commands, over everything else: type, pick with the arrows, Enter.

use flesh_viewport::{
    colors::{BONE, DIM, EDGE, OXBLOOD, PANEL},
    commands::{self, Command, Sight},
    desk::Action,
};
use gpui::{
    AnyElement, Context, Entity, ScrollHandle, SharedString, Subscription, Window, div, prelude::*,
    px, rgba,
};
use gpui_component::input::{Escape, Input, InputEvent, InputState, MoveDown, MoveUp};

use super::Shell;
use crate::paint::color as tint;

const ROW: f32 = 30.0;
/// How many rows show at once, if the window is high enough.
const ROWS: f32 = 12.0;

/// It is there as long as the search is open, so it starts empty each time.
pub struct Search {
    pub field: Entity<InputState>,
    /// Which of the commands that were found is picked.
    pub marked: usize,
    list: ScrollHandle,
    _typed: Subscription,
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

    pub fn found(&self, cx: &Context<Self>) -> Vec<Command> {
        let Some(search) = &self.search else {
            return Vec::new();
        };
        let desk = self.app.desk();
        let all = commands::all(&desk);
        let text = search.field.read(cx).value();
        let found = commands::find(&all, &text, desk.recent);
        let place = |one: &&Command| all.iter().position(|other| std::ptr::eq(other, *one));
        let places: Vec<usize> = found.iter().filter_map(place).collect();
        let mut all: Vec<_> = all.into_iter().map(Some).collect();
        places.into_iter().filter_map(|i| all[i].take()).collect()
    }

    fn run_found(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let command = self.found(cx).into_iter().nth(at);
        let Some(command) = command.filter(|command| command.why_not.is_none()) else {
            return;
        };
        let shows = command.shows;
        let mut actions = vec![Action::Ran(command.label)];
        actions.extend(command.run);
        // Closed first, or what the command does would wait for the field.
        self.app.answer(actions.drain(..1).collect(), None, false);
        self.follow_search(window, cx);
        self.act_all(actions, window, cx);
        match shows {
            Some(Sight::Setting(name)) => {
                self.show_side();
                self.point_at(&name);
            }
            Some(Sight::Settings) => self.show_side(),
            // There is no place for it yet.
            Some(Sight::About) | None => {}
        }
        cx.notify();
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
                None => "Nothing is called that. Try another word for it.",
            };
            div().p_2().text_color(tint(DIM)).child(text)
        });
        let mut rows = Vec::new();
        for (i, command) in found.into_iter().enumerate() {
            rows.push(row(i, command, i == marked, cx));
        }
        let room = window.viewport_size();
        let height = (room.height - px(110.0)).min(px(ROWS * ROW));
        let list = div()
            .id("found")
            .max_h(height)
            .overflow_y_scroll()
            .track_scroll(&search.list)
            .children(rows);
        let card = div()
            .id("search")
            .occlude()
            .w((room.width - px(24.0)).min(px(580.0)))
            .p(px(10.0))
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
            .pt(px(12.0))
            .bg(rgba(0x0000003C))
            .on_click(cx.listener(|this, _, window, cx| {
                this.act(Action::Search(false), window, cx);
            }))
            // A click on the card is not one beside it.
            .child(card.on_click(|_, _, cx| cx.stop_propagation()));
        Some(behind.into_any_element())
    }
}

/// Its name, what it does, and its keys.
fn row(
    at: usize,
    command: Command,
    is_marked: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let can = command.why_not.is_none();
    let (color, dim) = match (can, is_marked) {
        (true, true) => (BONE, BONE.faded(0.8)),
        (true, false) => (BONE, DIM),
        (false, _) => (DIM, DIM),
    };
    let on = command.is_on.then(|| "on".to_owned());
    let keys = command.keys.first().map(|keys| keys.label());
    let keys: Vec<String> = on.into_iter().chain(keys).collect();
    let more = command.why_not.map_or(command.more, str::to_owned);
    div()
        .id(at)
        .h(px(ROW))
        .flex_none()
        .flex()
        .items_center()
        .gap_3()
        .px(px(10.0))
        .rounded_md()
        .when(is_marked, |row| row.bg(tint(OXBLOOD)))
        .cursor_pointer()
        .child(
            div()
                .flex_none()
                .text_color(tint(color))
                .child(SharedString::from(command.label)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(tint(dim))
                .child(SharedString::from(more)),
        )
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(tint(dim))
                .child(SharedString::from(keys.join("   "))),
        )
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
