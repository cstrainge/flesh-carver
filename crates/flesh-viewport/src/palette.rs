//! The search for commands, over everything else: type, pick with the arrows, Enter.

use egui::{
    Align, Align2, Color32, Context, FontId, Id, Key, Margin, Modifiers, RichText, ScrollArea,
    Sense, Ui, text::LayoutJob, vec2,
};

use flesh_viewport::commands::{self, Command, Sight};

use crate::{
    about, side,
    ui::{Action, BONE, DIM, Desk, GAP, OXBLOOD, panel},
};

/// What was typed, and which of the commands is marked.
#[derive(Clone, Default)]
struct Search {
    text: String,
    marked: usize,
}

const ROW: f32 = 30.0;

pub fn show(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let id = Id::unique("search");
    if !desk.searches {
        // It starts empty the next time.
        context.data_mut(|data| data.remove::<Search>(id));
        return;
    }
    let mut search: Search = context.data(|data| data.get_temp(id)).unwrap_or_default();
    let window = context.content_rect();
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, GAP));
    let modal = egui::Modal::new(id)
        .area(area)
        .frame(
            panel()
                .fill(crate::ui::PANEL)
                .inner_margin(Margin::same(10)),
        )
        .backdrop_color(Color32::from_black_alpha(60));
    let shown = modal.show(context, |ui| {
        ui.set_width((window.width() - 2.0 * GAP - 22.0).min(560.0));
        // Before the field takes them.
        let pressed = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        let [down, up, enter] = [Key::ArrowDown, Key::ArrowUp, Key::Enter].map(pressed);
        let field = Id::unique("search field");
        ui.memory_mut(|memory| memory.request_focus(field));
        let typed = egui::TextEdit::singleline(&mut search.text)
            .id(field)
            .hint_text("What do you want to do?")
            .font(FontId::proportional(18.0))
            .desired_width(f32::INFINITY);
        if ui.add(typed).changed() {
            search.marked = 0;
        }
        let list = commands::all(desk);
        let found = commands::find(&list, &search.text, desk.recent);
        let last = found.len().saturating_sub(1);
        if down {
            search.marked = if search.marked >= last {
                0
            } else {
                search.marked + 1
            };
        }
        if up {
            search.marked = search.marked.checked_sub(1).unwrap_or(last);
        }
        search.marked = search.marked.min(last);
        ui.add_space(4.0);
        if found.is_empty() {
            let text = match desk.choices {
                Some(_) => "Start or open a creature first. Then all tools are in here too.",
                None => "Nothing is called that. Try another word for it.",
            };
            ui.label(RichText::new(text).color(DIM));
        }
        let mut run = found.get(search.marked).copied().filter(|_| enter);
        ui.spacing_mut().scroll = egui::style::ScrollStyle::thin();
        let height = (window.height() - 110.0).min(12.0 * ROW);
        ScrollArea::vertical()
            .max_height(height)
            // Or it stays as low as it was with less in it.
            .min_scrolled_height(height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, command) in found.iter().enumerate() {
                    let is_marked = i == search.marked;
                    let row = row(ui, command, is_marked);
                    if is_marked && (up || down) {
                        row.scroll_to_me(None);
                    }
                    let has_moved = ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
                    if row.hovered() && has_moved {
                        search.marked = i;
                    }
                    if row.clicked() {
                        run = Some(command);
                    }
                }
            });
        if let Some(command) = run.filter(|command| command.why_not.is_none()) {
            actions.push(Action::Ran(command.label.clone()));
            actions.extend(command.run.iter().cloned());
            match &command.shows {
                Some(Sight::Settings) => side::fold(ui.ctx(), false),
                Some(Sight::Setting(name)) => side::point_at(ui.ctx(), name),
                Some(Sight::About) => about::open(ui.ctx()),
                None => {}
            }
        }
    });
    context.data_mut(|data| data.insert_temp(id, search));
    if shown.should_close() {
        actions.push(Action::Search(false));
    }
}

/// Its name, what it does, and its keys.
fn row(ui: &mut Ui, command: &Command, is_marked: bool) -> egui::Response {
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    if is_marked {
        ui.painter().rect_filled(rect, 6.0, OXBLOOD);
    }
    let inner = rect.shrink2(vec2(10.0, 0.0));
    let can = command.why_not.is_none();
    let (color, dim) = match (can, is_marked) {
        (true, true) => (BONE, BONE.gamma_multiply(0.8)),
        (true, false) => (BONE, DIM),
        (false, _) => (DIM, DIM),
    };
    let keys: Vec<String> = command.keys.iter().map(|keys| keys.label()).collect();
    let keys = match (keys.first(), command.is_on) {
        (Some(keys), true) => format!("on   {keys}"),
        (Some(keys), false) => keys.clone(),
        (None, true) => "on".to_owned(),
        (None, false) => String::new(),
    };
    let small = FontId::proportional(12.5);
    let at = inner.right_center();
    let keys = ui
        .painter()
        .text(at, Align2::RIGHT_CENTER, keys, small.clone(), dim);
    // The rest gets what room there is, and ends in dots if that is too little.
    let mut job = LayoutJob::default();
    let format = |font: &FontId, color| egui::TextFormat {
        valign: Align::Center,
        ..egui::TextFormat::simple(font.clone(), color)
    };
    job.append(
        &command.label,
        0.0,
        format(&FontId::proportional(14.5), color),
    );
    let more = command.why_not.unwrap_or(&command.more);
    job.append(more, 12.0, format(&small, dim));
    job.wrap = egui::text::TextWrapping::truncate_at_width(keys.left() - inner.left() - 12.0);
    let galley = ui.painter().layout_job(job);
    let at = inner.left_center() - vec2(0.0, 0.5 * galley.size().y);
    ui.painter().galley(at, galley, color);
    response
}
