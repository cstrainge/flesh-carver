//! Paints the marks over the creature with egui.

use egui::{
    Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind,
    pos2,
};
use flesh_viewport::{colors::Color, marks::Mark};

/// The same color for egui.
pub const fn solid(Color { rgb: [r, g, b], .. }: Color) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn color(color: Color) -> Color32 {
    solid(color).gamma_multiply(color.strength)
}

fn stroke((width, of): (f32, Color)) -> Stroke {
    Stroke::new(width, color(of))
}

pub fn paint(painter: &Painter, marks: &[Mark]) {
    fn place(at: impl Into<[f32; 2]>) -> Pos2 {
        let [x, y] = at.into();
        pos2(x, y)
    }
    let edge_of = |edge: &Option<_>| edge.map_or(Stroke::NONE, stroke);
    for mark in marks {
        match mark {
            Mark::Line { points, stroke: of } => {
                let points: Vec<Pos2> = points.iter().map(|at| place(*at)).collect();
                match points[..] {
                    [from, to] => painter.line_segment([from, to], stroke(*of)),
                    _ => painter.line(points, stroke(*of)),
                };
            }
            Mark::Dashes {
                ends,
                stroke: of,
                dash,
                gap,
            } => {
                let ends = ends.map(place);
                painter.extend(Shape::dashed_line(&ends, stroke(*of), *dash, *gap));
            }
            Mark::Disc {
                middle,
                radius,
                fill,
                edge,
            } => {
                let fill = fill.map_or(Color32::TRANSPARENT, color);
                painter.circle(place(*middle), *radius, fill, edge_of(edge));
            }
            Mark::Shape {
                corners,
                fill,
                edge,
            } => {
                let corners = corners.iter().map(|at| place(*at)).collect();
                painter.add(Shape::convex_polygon(corners, color(*fill), edge_of(edge)));
            }
            Mark::Fan { middle, edge, fill } => {
                let fill = color(*fill);
                let mut fan = Mesh::default();
                fan.colored_vertex(place(*middle), fill);
                for at in edge {
                    fan.colored_vertex(place(*at), fill);
                }
                for i in 1..edge.len() as u32 {
                    fan.add_triangle(0, i, i + 1);
                }
                painter.add(fan);
            }
            Mark::Box {
                corners: [from, to],
                round,
                fill,
                edge,
            } => {
                let corners = Rect::from_min_max(place(*from), place(*to));
                let round = CornerRadius::from(*round);
                painter.rect(
                    corners,
                    round,
                    color(*fill),
                    edge_of(edge),
                    StrokeKind::Middle,
                );
            }
            Mark::Rows { boxes, fill } => {
                let mut rows = Mesh::default();
                for [from, to] in boxes {
                    let row = Rect::from_min_max(place(*from), place(*to));
                    rows.add_colored_rect(row, color(*fill));
                }
                painter.add(rows);
            }
            Mark::Text {
                at,
                text,
                size,
                color: of,
            } => {
                let font = FontId::proportional(*size);
                painter.text(place(*at), Align2::LEFT_CENTER, text, font, color(*of));
            }
        }
    }
}
