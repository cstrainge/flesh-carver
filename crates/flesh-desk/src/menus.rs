//! The menus along the top. What is in them comes from the list of commands.

use flesh_viewport::{
    colors::{BONE, DIM, EDGE, OXBLOOD, PANEL},
    commands::{Command, Menu, Sight, search_keys},
    desk::Action,
};
use gpui::{
    AnyElement, Context, FontWeight, MouseButton, ScrollHandle, SharedString, Window, deferred,
    div, prelude::*, px,
};

use crate::{
    look::{self, with_tip},
    paint::color as tint,
    rooms::Rooms,
    window::Shell,
};

const ROW: f32 = 28.0;

pub struct Open {
    /// `None` is all of them in one, for a window without room for their names.
    menu: Option<Menu>,
    /// Which row the arrows are on.
    marked: Option<usize>,
    list: ScrollHandle,
}

impl Open {
    fn new(menu: Option<Menu>) -> Self {
        Self {
            menu,
            marked: None,
            list: ScrollHandle::new(),
        }
    }
}

impl Shell {
    fn open_menu(&mut self, menu: Option<Menu>, window: &mut Window, cx: &mut Context<Self>) {
        // Or the arrows would go to the field.
        self.leave_field(window, cx);
        self.menu = Some(Open::new(menu));
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    pub fn rows(&self, menu: Option<Menu>) -> Vec<Command> {
        let menus = Menu::ALL.into_iter();
        let shown = menus.filter(|one| menu.is_none_or(|menu| menu == *one));
        shown.flat_map(|one| self.parts(one)).flatten().collect()
    }

    /// What is in a menu, between its lines.
    fn parts(&self, menu: Menu) -> Vec<Vec<Command>> {
        let parts = menu.parts(&self.app.desk()).into_iter();
        let marked = |part: Vec<_>| part.into_iter().map(|one| self.marked(one)).collect();
        parts.map(marked).collect()
    }

    /// Says what only the window knows: whether the panel on the right is open.
    pub fn marked(&self, command: Command) -> Command {
        match command.shows {
            Some(Sight::Settings) => command.on(self.shows_side()),
            _ => command,
        }
    }

    /// Whether an open menu took the key.
    pub fn menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((menu, marked)) = self.menu.as_ref().map(|open| (open.menu, open.marked)) else {
            return false;
        };
        match key {
            "escape" => self.close_menu(cx),
            "up" | "down" => {
                let rows = self.rows(menu);
                let can = |at: &usize| rows[*at].why_not.is_none();
                let count = rows.len();
                let next = match (key, marked) {
                    ("down", None) => (0..count).find(can),
                    ("down", Some(at)) => (1..=count).map(|by| (at + by) % count).find(can),
                    (_, at) => {
                        let at = at.unwrap_or(count);
                        (1..=count).map(|by| (at + count - by) % count).find(can)
                    }
                };
                if let Some(open) = &mut self.menu {
                    open.marked = next;
                    if let Some(at) = next {
                        open.list.scroll_to_item(at);
                    }
                }
                cx.notify();
            }
            "left" | "right" => {
                if let Some(menu) = menu {
                    let count = Menu::ALL.len();
                    let step = if key == "right" { 1 } else { count - 1 };
                    let at = (menu as usize + step) % count;
                    self.open_menu(Some(Menu::ALL[at]), window, cx);
                    self.menu_key("down", window, cx);
                }
            }
            "enter" => {
                let command = marked.and_then(|at| self.rows(menu).into_iter().nth(at));
                if let Some(command) = command {
                    self.run(command, window, cx);
                }
            }
            // The other keys do what they always do.
            _ => {
                self.close_menu(cx);
                return false;
            }
        }
        true
    }

    /// Does what a command says, and shows what it wants to show.
    pub fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if command.why_not.is_some() {
            return;
        }
        let mut actions = vec![Action::Ran(command.label)];
        actions.extend(command.run);
        self.act_all(actions, window, cx);
        match command.shows {
            Some(Sight::Setting(name)) => {
                self.show_side();
                self.point_at(&name);
            }
            Some(Sight::Settings) => self.turn_side(),
            Some(Sight::About) => self.shows_about = true,
            None => {}
        }
        cx.notify();
    }

    pub fn menu_bar(&self, rooms: &Rooms, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if rooms.has_all_menus {
            let menus = Menu::ALL.into_iter();
            menus
                .map(|menu| self.title(Some(menu), rooms, cx))
                .collect()
        } else {
            vec![self.title(None, rooms, cx)]
        }
    }

    fn title(&self, menu: Option<Menu>, rooms: &Rooms, cx: &mut Context<Self>) -> AnyElement {
        let name = menu.map_or("Menu", Menu::label);
        let open = self.menu.as_ref().filter(|open| open.menu == menu);
        let is_open = open.is_some();
        let another_is_open = self.menu.is_some() && !is_open;
        let list = open.map(|open| self.list(open, rooms, cx));
        div()
            .relative()
            .flex_none()
            .child(
                div()
                    .id(name)
                    .h(px(30.0))
                    .px(px(9.0))
                    .flex()
                    .items_center()
                    .rounded(px(7.0))
                    .when(is_open, |title| title.bg(tint(EDGE)))
                    .hover(|style| style.bg(tint(EDGE)))
                    .cursor_pointer()
                    .child(name)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            match is_open {
                                true => this.close_menu(cx),
                                false => this.open_menu(menu, window, cx),
                            }
                        }),
                    )
                    // With one open, the others open as the pointer gets to them.
                    .on_mouse_move(cx.listener(move |this, _, window, cx| {
                        if another_is_open {
                            this.open_menu(menu, window, cx);
                        }
                    })),
            )
            .children(list)
            .into_any_element()
    }

    fn list(&self, open: &Open, rooms: &Rooms, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = Vec::new();
        let menus = Menu::ALL.into_iter();
        for menu in menus.filter(|menu| open.menu.is_none_or(|own| own == *menu)) {
            let mut title = open.menu.is_none().then(|| menu.label());
            for (i, part) in self.parts(menu).into_iter().enumerate() {
                let mut has_line = i > 0;
                for command in part {
                    let at = rows.len();
                    let is_marked = open.marked == Some(at);
                    let row = row(at, command, is_marked, cx);
                    // They belong to the row, so that rows can be counted.
                    let line = std::mem::take(&mut has_line)
                        .then(|| div().h(px(1.0)).mx(px(8.0)).my(px(5.0)).bg(tint(EDGE)));
                    let title = title.take().map(|title| {
                        div()
                            .px(px(10.0))
                            .pt(px(8.0))
                            .pb(px(2.0))
                            .text_size(px(12.0))
                            .text_color(tint(DIM))
                            .child(title)
                    });
                    rows.push(div().flex_none().children(title).children(line).child(row));
                }
            }
        }
        let list = div()
            .id("menu")
            .occlude()
            .absolute()
            .top(px(33.0))
            .left_0()
            .w(px(280.0))
            .max_h(px((rooms.window[1] - rooms.top - 12.0).max(80.0)))
            .overflow_y_scroll()
            .track_scroll(&open.list)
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
            .children(rows);
        deferred(list).into_any_element()
    }

    /// Between an open menu and everything else, so that a click there only closes it.
    pub fn behind_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.menu.as_ref()?;
        let behind = div()
            .id("behind the menu")
            .absolute()
            .inset_0()
            .occlude()
            .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.close_menu(cx);
            }));
        Some(behind.into_any_element())
    }

    /// Opens the search, and says how to get there without the mouse.
    pub fn find_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = look::button("find", false).child("Find").on_click(
            cx.listener(|this, _, window, cx| this.act(Action::Search(true), window, cx)),
        );
        let keys = search_keys()[0].label();
        // What it opens is right under it.
        let tip = match self.is_searching() {
            false => format!("Search everything the app can do ({keys})"),
            true => String::new(),
        };
        with_tip(button, tip)
    }
}

fn row(
    at: usize,
    command: Command,
    is_marked: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let can = command.why_not.is_none();
    let label = command.label.trim_start_matches("Tool: ").to_owned();
    let keys = command.keys.first().map(|keys| keys.label());
    let tip = command.why_not.map_or(command.more.clone(), str::to_owned);
    let is_on = command.is_on;
    let row = div()
        .id(at)
        .h(px(ROW))
        .flex()
        .items_center()
        .gap_2()
        .px(px(10.0))
        .rounded(px(6.0))
        .when(is_marked, |row| row.bg(tint(OXBLOOD)))
        .when(can, |row| {
            row.cursor_pointer()
                .hover(|style| style.bg(tint(OXBLOOD)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.run(command.clone(), window, cx);
                }))
        })
        .text_color(tint(if can { BONE } else { DIM.faded(0.6) }))
        .child(
            div()
                .flex_none()
                .size(px(6.0))
                .rounded_full()
                .when(is_on, |dot| dot.bg(tint(BONE))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(is_on, |label| label.font_weight(FontWeight::SEMIBOLD))
                .child(SharedString::from(label)),
        )
        .children(keys.map(|keys| {
            div()
                .flex_none()
                .text_size(px(12.0))
                .text_color(tint(DIM))
                .child(SharedString::from(keys))
        }));
    with_tip(row, tip)
}
