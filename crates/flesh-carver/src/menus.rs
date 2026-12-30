//! The menus along the top. What is in them comes from the list of commands.

use flesh_viewport::{
    colors::{DIM, EDGE, OXBLOOD, PANEL},
    commands::{Command, Menu, Sight, search_keys},
    desk::Action,
    prefabs::Tab,
};
use gpui::{
    AnyElement, Context, FontWeight, MouseButton, ScrollHandle, Window, deferred, div, prelude::*,
    px,
};

use crate::{
    paint::color as tint,
    rooms::Rooms,
    window::{
        Shell,
        search::{Hit, told},
    },
};

const ROW: f32 = 42.0;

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
        if let Some(sight) = command.shows {
            self.see(sight, window, cx);
        }
        cx.notify();
    }

    /// Brings something in sight.
    pub fn see(&mut self, sight: Sight, window: &mut Window, cx: &mut Context<Self>) {
        match sight {
            Sight::Setting(name) => {
                self.show_side();
                self.point_at(&name);
            }
            Sight::Settings => self.turn_side(),
            Sight::Bodies => self.grid.tab = Tab::Bodies,
            Sight::About => self.show_about(cx),
            Sight::Preferences => self.open_preferences(window, cx),
            Sight::BaseClay => self.open_base_clay(window, cx),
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
            .w(px(380.0f32.min(rooms.window[0] - 16.0)))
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

    /// The way to everything that the app can do. It is always in sight, with its keys, so that
    /// someone new finds it.
    pub fn find_box(&self, rooms: &Rooms, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let keys = search_keys(self.app.desk().keymap);
        let keys = keys.first().map(|keys| keys.label());
        // Half a question would only puzzle people.
        let text = match rooms.window[0] >= 1150.0 {
            true => "What do you want to do?",
            false => "Find",
        };
        div()
            .id("find")
            .h(px(30.0))
            .flex_1()
            .min_w(px(130.0))
            .max_w(px(420.0))
            .flex()
            .items_center()
            .gap_2()
            .px(px(12.0))
            .rounded(px(7.0))
            .border_1()
            .border_color(tint(EDGE))
            .bg(tint(PANEL))
            .hover(|style| style.bg(tint(EDGE)))
            .cursor_pointer()
            .text_color(tint(DIM))
            .child(div().flex_1().min_w_0().truncate().child(text))
            .children(keys.map(|keys| {
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(keys)
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                this.act(Action::Search(true), window, cx);
            }))
    }
}

fn row(
    at: usize,
    command: Command,
    is_marked: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let can = command.why_not.is_none();
    let hit = Hit::from(command.clone());
    div()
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
        .child(told(&hit, is_marked))
}
