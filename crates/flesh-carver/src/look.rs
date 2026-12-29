//! What all panels look like: the letters, the buttons and the small pictures.

use std::{borrow::Cow, sync::Arc};

use flesh_viewport::{
    Icon,
    colors::{BONE, Color, DIM, EDGE, OXBLOOD, PANEL, RAISED},
    marks::Mark,
};
use gpui::{
    App, Context, Div, ElementId, FontWeight, IntoElement, Render, RenderImage, SharedString,
    Stateful, Window, canvas, div, prelude::*, px,
};

use crate::paint::{color as tint, paint};

pub const FONT: &str = "Schibsted Grotesk";
/// Behind the panels.
pub const DEEP: Color = Color {
    rgb: [0x0D, 0x0F, 0x13],
    strength: 1.0,
};

/// Without them everything shows in the system's own letters, which is fine too.
pub fn load_fonts(cx: &App) {
    let fonts: [&[u8]; 3] = [
        include_bytes!("../fonts/SchibstedGrotesk_400Regular.ttf"),
        include_bytes!("../fonts/SchibstedGrotesk_600SemiBold.ttf"),
        include_bytes!("../fonts/SchibstedGrotesk_700Bold.ttf"),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts.map(Cow::Borrowed).into()) {
        eprintln!("flesh-carver: {error}");
    }
}

/// A picture made of lines and dots.
pub fn icon(icon: Icon, side: f32, color: Color) -> impl IntoElement {
    let Icon { lines, dots } = icon;
    canvas(
        |_, _, _| {},
        move |area, _, window, cx| {
            let scale = side / 24.0;
            let at = |[x, y]: [f32; 2]| [x * scale, y * scale].into();
            let lines = lines.iter().map(|line| Mark::Line {
                points: line.iter().map(|end| at(*end)).collect(),
                stroke: (1.9 * scale.max(0.8), color),
            });
            let dots = dots.iter().map(|dot| Mark::Disc {
                middle: at(*dot),
                radius: 2.6 * scale,
                fill: Some(color),
                edge: None,
            });
            let marks: Vec<Mark> = lines.chain(dots).collect();
            paint(&marks, area.origin, window, cx);
        },
    )
    .flex_none()
    .size(px(side))
}

/// What shows while the pointer rests on something.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p_2().child(
            div()
                .max_w(px(280.0))
                .px_3()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(tint(EDGE))
                .bg(tint(DEEP))
                .font_family(FONT)
                .text_size(px(13.0))
                .text_color(tint(BONE))
                .child(self.0.clone()),
        )
    }
}

pub fn with_tip(on: Stateful<Div>, tip: impl Into<SharedString>) -> Stateful<Div> {
    let tip = tip.into();
    if tip.is_empty() {
        return on;
    }
    on.tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
}

/// What a box is for, at its top.
pub fn title(words: &'static str) -> Div {
    div()
        .text_size(px(13.0))
        .line_height(px(16.0))
        .font_weight(FontWeight::BOLD)
        .text_color(tint(BONE))
        .child(words)
}

/// Something to click, bright while it `is_on`.
pub fn button(id: impl Into<ElementId>, is_on: bool) -> Stateful<Div> {
    let (ground, hover) = if is_on {
        (OXBLOOD, OXBLOOD)
    } else {
        (RAISED, EDGE)
    };
    still_button(id)
        .bg(tint(ground))
        .hover(move |style| style.bg(tint(hover)))
        .cursor_pointer()
}

/// The shape of a button. GPUI takes only one style for under the pointer, so it has none.
fn still_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_2()
        .h(px(30.0))
        .px(px(11.0))
        .rounded(px(7.0))
        .font_weight(FontWeight::SEMIBOLD)
}

/// One that cannot be used now, and says why.
pub fn dead_button(id: impl Into<ElementId>, why: impl Into<SharedString>) -> Stateful<Div> {
    let button = still_button(id)
        .bg(tint(PANEL))
        .cursor_default()
        .text_color(tint(DIM.faded(0.55)));
    with_tip(button, why)
}

/// A ball of clay with the mark of a brush on it, in the color that its ring has, as GPUI wants
/// its pictures.
pub fn clay_ball(name: &str, color: Option<Color>) -> Option<Arc<RenderImage>> {
    const SIDE: u32 = 72;
    let height = relief(name)?;
    let surface = |x: f32, y: f32| (1.0 - x * x - y * y).max(0.0001).sqrt() + height(x, y);
    let unit = |[x, y, z]: [f32; 3]| {
        let length = (x * x + y * y + z * z).sqrt();
        [x / length, y / length, z / length]
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let [light, glint] = [[-0.5, -0.65, 0.6], [-0.3, -0.42, 0.86]].map(unit);
    let picture = image::RgbaImage::from_fn(SIDE, SIDE, |column, row| {
        const STEP: f32 = 0.02;
        let [x, y] =
            [column, row].map(|i| (i as f32 + 0.5 - 0.5 * SIDE as f32) / (0.48 * SIDE as f32));
        let far = x.hypot(y);
        let shrink = if far > 0.96 { 0.96 / far } else { 1.0 };
        let [u, v] = [x * shrink, y * shrink];
        let normal = unit([
            (surface(u - STEP, v) - surface(u + STEP, v)) / (2.0 * STEP),
            (surface(u, v - STEP) - surface(u, v + STEP)) / (2.0 * STEP),
            1.0,
        ]);
        let lit = dot(normal, light).max(0.0);
        let shine = dot(normal, glint).max(0.0).powi(40);
        let is_masked = name == "Mask" && (x + 0.15).hypot(y - 0.1) < 0.55;
        let clay = if is_masked {
            [70.0, 84.0, 80.0]
        } else {
            color.map_or([226.0, 164.0, 138.0], |color| color.rgb.map(f32::from))
        };
        let [red, green, blue] =
            clay.map(|part| (part * (0.3 + 0.78 * lit) + 90.0 * shine).min(255.0) as u8);
        let cover = ((1.03 - far) * 30.0).clamp(0.0, 1.0);
        // GPUI takes blue first.
        image::Rgba([blue, green, red, (255.0 * cover) as u8])
    });
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
}

/// How high the clay stands at a point of the ball. New brushes do without one until somebody
/// draws it.
fn relief(name: &str) -> Option<fn(f32, f32) -> f32> {
    fn bell(at: f32) -> f32 {
        (-at * at).exp()
    }
    Some(match name {
        "Clay" => |x, y| 0.34 * bell((y + 0.25 * (3.0 * x).sin()) / 0.24) * bell(x / 0.75),
        "Crease" => |x, y| -0.3 * bell((y + 0.3 * x) / 0.09) * bell(x / 0.7),
        "Move" => |x, y| 0.55 * bell((x - 0.18) / 0.26) * bell((y + 0.22) / 0.3),
        "Smooth" => |x, y| {
            let rough = 0.1 * (19.0 * x).sin() * (17.0 * y).cos();
            rough * (-4.0 * x).clamp(0.0, 1.0)
        },
        "Inflate" => |x, y| 0.5 * bell(x.hypot(y) / 0.45),
        "Bone" => |x, y| {
            let knob = |at: f32| bell((x - at).hypot(y) / 0.2);
            0.3 * (knob(-0.42) + knob(0.42)) + 0.16 * bell(y / 0.12) * bell(x / 0.5)
        },
        "Folds" => |x, y| 0.1 * (17.0 * (y + 0.16 * (5.0 * x).sin())).sin() * bell(x / 0.8),
        "Edge" => |x, y| 0.5 * (1.0 - (y + 0.2 * x).abs() / 0.3).max(0.0) * bell(x / 0.8),
        "Scar" => |x, y| {
            let off = y - 0.5 * x;
            let gash = -0.3 * bell(off / 0.08) + 0.16 * bell((off.abs() - 0.2) / 0.1);
            let stitch = 0.12 * bell(off / 0.32) * (15.0 * x).cos().max(0.0).powi(6);
            (gash + stitch) * bell(x / 0.62)
        },
        "Flatten" => |x, y| 0.16 * bell((x.abs().max(y.abs()) / 0.5).powi(4)),
        "Fill" => |x, y| -0.3 * bell(x.hypot(y) / 0.5).min(0.4),
        "Pinch" => |x, y| 0.34 * bell(y / (0.05 + 0.25 * x.abs())) * bell(x / 0.7),
        "Spread" => |x, y| 0.16 * bell(y / (0.35 - 0.2 * x.abs()).max(0.1)) * bell(x / 0.7),
        // A slice is off, as flat as a cut apple.
        "Trim" => |x, y| {
            let cut = (0.74 - 0.42 * x + 0.5 * y) / 0.76;
            (cut - (1.0 - x * x - y * y).max(0.0).sqrt()).min(0.0)
        },
        "Mask" => |_, _| 0.0,
        "Dig" => |x, y| -0.3 * bell((y + 0.25 * (3.0 * x).sin()) / 0.24) * bell(x / 0.75),
        "Deflate" => |x, y| -0.45 * bell(x.hypot(y) / 0.4),
        "Ridge" => |x, y| 0.3 * bell((y + 0.3 * x) / 0.09) * bell(x / 0.7),
        "Bury" => |x, y| {
            let knob = |at: f32| bell((x - at).hypot(y) / 0.3);
            0.1 * (knob(-0.42) + knob(0.42))
        },
        // A lump dragged to the right, thin where it came from.
        "Tug" => |x, y| {
            let along = ((x + 0.7) / 1.1).clamp(0.0, 1.0);
            let head = ((x - 0.4) / 0.22).max(0.0);
            0.5 * along * bell(y / (0.07 + 0.22 * along)) * bell(head)
        },
        "Twist" => |x, y| {
            let far = x.hypot(y);
            let arms = (3.0 * (y.atan2(x) + 3.2 * far)).sin();
            0.16 * arms * (far / 0.25).min(1.0) * bell((far / 0.75).powi(3))
        },
        // A whole lump that stands off its surroundings, and the same one gone small in its place.
        "Swell" => |x, y| {
            let far = x.hypot(y);
            0.42 * bell((far / 0.55).powi(3)) - 0.12 * bell((far - 0.68) / 0.1)
        },
        "Shrink" => |x, y| {
            let far = x.hypot(y);
            0.42 * bell((far / 0.22).powi(2)) - 0.3 * bell((far / 0.6).powi(3))
        },
        "Blunt" => |x, y| -0.5 * ((0.3 * x + y + 0.35) * -4.0).clamp(0.0, 1.0) * 0.4,
        _ => return None,
    })
}
