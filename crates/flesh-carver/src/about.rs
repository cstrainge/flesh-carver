//! What this program is, with its icon. Whether that is showing is kept with the panels, as
//! nothing else depends on it.

use egui::{
    Color32, ColorImage, Context, Id, Margin, RichText, TextureHandle, TextureOptions, Ui, vec2,
};

use crate::{
    icon,
    ui::{DIM, PANEL, panel},
};

fn id() -> Id {
    Id::unique("about")
}

pub fn is_open(context: &Context) -> bool {
    context.data(|data| data.get_temp(id()).unwrap_or(false))
}

pub fn open(context: &Context) {
    context.data_mut(|data| data.insert_temp(id(), true));
}

pub fn close(context: &Context) {
    context.data_mut(|data| data.insert_temp(id(), false));
}

pub fn show(context: &Context) {
    if !is_open(context) {
        return;
    }
    let modal = egui::Modal::new(id())
        // Solid, or the start screen's words show between its own.
        .frame(panel().fill(PANEL).inner_margin(Margin::same(28)))
        .backdrop_color(Color32::from_black_alpha(140));
    let shown = modal.show(context, |ui| {
        ui.set_width(320.0);
        ui.vertical_centered(|ui| {
            picture(ui, 160.0);
            ui.label(RichText::new("Flesh Carver").size(28.0).strong());
            let version = concat!("Version ", env!("CARGO_PKG_VERSION"));
            ui.label(RichText::new(version).color(DIM));
            ui.add_space(4.0);
            ui.label(
                "An expressive creature design suite,\nfor your dreams as much as your nightmares.",
            );
            ui.hyperlink_to("Source code on GitHub", env!("CARGO_PKG_REPOSITORY"));
            let license = "Open source, under MIT or Apache 2.0";
            ui.label(RichText::new(license).small().color(DIM));
            ui.add_space(6.0);
            ui.button("Close").clicked()
        })
        .inner
    });
    if shown.inner || shown.backdrop_response.clicked() {
        close(context);
    }
}

/// The icon, this many points wide.
pub fn picture(ui: &mut Ui, side: f32) {
    // Shrunk to a quarter at once it would look jagged, so a small one starts from half.
    let is_small = side <= 64.0;
    let context = ui.ctx().clone();
    let id = Id::unique(("icon", is_small));
    let known = context.data(|data| data.get_temp::<TextureHandle>(id));
    let Some(texture) = known.or_else(|| {
        let texture = context.load_texture("icon", image(is_small)?, TextureOptions::LINEAR);
        context.data_mut(|data| data.insert_temp(id, texture.clone()));
        Some(texture)
    }) else {
        return;
    };
    ui.image((texture.id(), vec2(side, side)));
}

fn image(is_small: bool) -> Option<ColorImage> {
    let (pixels, size) = icon::pixels()?;
    let whole = ColorImage::from_rgba_unmultiplied(size.map(|side| side as usize), &pixels);
    if !is_small {
        return Some(whole);
    }
    let [width, height] = whole.resolution().map(|side| side / 2);
    let half = (0..width * height).map(|index| {
        let [x, y] = [index % width * 2, index / width * 2];
        let four = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)].map(|at| whole[at].to_array());
        let [r, g, b, a] = [0, 1, 2, 3].map(|channel| {
            let sum: u32 = four.iter().map(|color| u32::from(color[channel])).sum();
            (sum / 4) as u8
        });
        Color32::from_rgba_premultiplied(r, g, b, a)
    });
    Some(ColorImage::new([width, height], half.collect()))
}
