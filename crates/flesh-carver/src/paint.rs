//! Paints the marks over the creature with GPUI.

use flesh_viewport::{
    colors::Color,
    marks::{Mark, Stroke},
};
use gpui::{
    App, FillOptions, FillRule, LineJoin, PathBuilder, PathStyle, Pixels, Point, Rgba,
    StrokeOptions, TextAlign, Window, point, px,
};

/// The same color for GPUI.
pub fn color(Color { rgb, strength }: Color) -> Rgba {
    let [r, g, b] = rgb.map(|part| f32::from(part) / 255.0);
    Rgba {
        r,
        g,
        b,
        a: strength,
    }
}

/// `origin` is where the marks count from.
pub fn paint(marks: &[Mark], origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let place = |at: [f32; 2]| origin + point(px(at[0]), px(at[1]));
    for mark in marks {
        match mark {
            Mark::Line { points, stroke } => {
                let points: Vec<_> = points.iter().map(|at| place((*at).into())).collect();
                line(*stroke, None, window, |path| {
                    path.add_polygon(&points, false);
                });
            }
            Mark::Dashes {
                ends,
                stroke,
                dash,
                gap,
            } => {
                let ends = ends.map(|at| place(at.into()));
                line(*stroke, Some([*dash, *gap]), window, |path| {
                    path.add_polygon(&ends, false);
                });
            }
            Mark::Disc {
                middle,
                radius,
                fill: inside,
                edge,
            } => {
                let middle = place((*middle).into());
                if let Some(of) = inside {
                    fill(*of, window, |path| disc(path, middle, *radius));
                }
                if let Some((width, of)) = edge {
                    let radius = radius + 0.5 * width;
                    line((*width, *of), None, window, |path| {
                        disc(path, middle, radius)
                    });
                }
            }
            Mark::Shape {
                corners,
                fill: of,
                edge,
            } => {
                let corners: Vec<_> = corners.iter().map(|at| place((*at).into())).collect();
                fill(*of, window, |path| path.add_polygon(&corners, true));
                if let Some(edge) = edge {
                    line(*edge, None, window, |path| path.add_polygon(&corners, true));
                }
            }
            Mark::Fan {
                middle,
                edge,
                fill: of,
            } => {
                let corners = std::iter::once(middle).chain(edge);
                let corners: Vec<_> = corners.map(|at| place((*at).into())).collect();
                fill(*of, window, |path| path.add_polygon(&corners, true));
            }
            Mark::Box {
                corners,
                round,
                fill: of,
                edge,
            } => {
                let corners = corners.map(|at| place(at.into()));
                fill(*of, window, |path| rounded(path, corners, *round));
                if let Some(edge) = edge {
                    line(*edge, None, window, |path| rounded(path, corners, *round));
                }
            }
            // All in one path, so that none of their seams show.
            Mark::Rows { boxes, fill: of } => fill(*of, window, |path| {
                for corners in boxes {
                    rounded(path, corners.map(|at| place(at.into())), 0.0);
                }
            }),
            Mark::Text {
                at,
                text,
                size,
                color: of,
            } => {
                let mut run = window.text_style().to_run(text.len());
                run.color = color(*of).into();
                let height = px(size * 1.3);
                let line =
                    window
                        .text_system()
                        .shape_line(text.clone().into(), px(*size), &[run], None);
                let start = place((*at).into()) - point(px(0.0), 0.5 * height);
                // It fails if a letter cannot be drawn, and the rest is still worth showing.
                let _ = line.paint(start, height, TextAlign::Left, None, window, cx);
            }
        }
    }
}

fn fill(of: Color, window: &mut Window, draw: impl FnOnce(&mut PathBuilder)) {
    let style = PathStyle::Fill(FillOptions {
        fill_rule: FillRule::NonZero,
    });
    finish(PathBuilder::fill().with_style(style), of, window, draw);
}

fn line(
    (width, of): Stroke,
    dash: Option<[f32; 2]>,
    window: &mut Window,
    draw: impl FnOnce(&mut PathBuilder),
) {
    let style = PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_join: LineJoin::Round,
        ..Default::default()
    });
    let mut path = PathBuilder::stroke(px(width)).with_style(style);
    if let Some(dash) = dash {
        path = path.dash_array(&dash.map(px));
    }
    finish(path, of, window, draw);
}

fn finish(
    mut path: PathBuilder,
    of: Color,
    window: &mut Window,
    draw: impl FnOnce(&mut PathBuilder),
) {
    draw(&mut path);
    // It fails if there is nothing to see, such as a line from a point to itself.
    if let Ok(path) = path.build() {
        window.paint_path(path, color(of));
    }
}

fn disc(path: &mut PathBuilder, middle: Point<Pixels>, radius: f32) {
    let reach = point(px(radius), px(0.0));
    let radii = point(px(radius), px(radius));
    path.move_to(middle - reach);
    path.arc_to(radii, px(0.0), false, true, middle + reach);
    path.arc_to(radii, px(0.0), false, true, middle - reach);
    path.close();
}

fn rounded(path: &mut PathBuilder, [from, to]: [Point<Pixels>; 2], round: f32) {
    let most = 0.5 * f32::from((to.x - from.x).min(to.y - from.y));
    let round = px(round.min(most).max(0.0));
    let radii = point(round, round);
    path.move_to(point(from.x + round, from.y));
    // Along each side, and around the corner after it.
    for [side, corner] in [
        [point(to.x - round, from.y), point(to.x, from.y + round)],
        [point(to.x, to.y - round), point(to.x - round, to.y)],
        [point(from.x + round, to.y), point(from.x, to.y - round)],
        [point(from.x, from.y + round), point(from.x + round, from.y)],
    ] {
        path.line_to(side);
        if round > px(0.0) {
            path.arc_to(radii, px(0.0), false, true, corner);
        }
    }
    path.close();
}
