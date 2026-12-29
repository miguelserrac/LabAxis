//! Dibuja con `egui` las escenas de `labaxis_core`.

use crate::theme;
use egui::{
    epaint::TextShape, pos2, vec2, Color32, ColorImage, Context, FontId, Painter, Pos2, Rect,
    Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2,
};
use labaxis_core::scene::{Align, Color, Prim, Scene};

pub fn color(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

pub fn rect(r: [f32; 4], by: Vec2) -> Rect {
    Rect::from_min_size(pos2(r[0], r[1]) + by, vec2(r[2], r[3]))
}

/// Ancho de un texto con las fuentes de la ventana.
pub fn measure(ctx: &Context) -> impl Fn(&str, f32) -> f32 + '_ {
    move |t, size| {
        ctx.fonts_mut(|f| {
            f.layout_no_wrap(t.to_owned(), FontId::proportional(size), Color32::WHITE)
                .size()
                .x
        })
    }
}

/// Mapa de zonas como textura, con la primera fila arriba.
pub fn texture(ctx: &Context, s: &Scene) -> Option<TextureHandle> {
    s.prims.iter().find_map(|p| {
        let Prim::Cells {
            side,
            cells,
            colors,
            ..
        } = p
        else {
            return None;
        };
        let pixels = (0..*side).rev().flat_map(|j| {
            let row = &cells[j * side..(j + 1) * side];
            row.iter()
                .map(|c| colors.get(usize::from(*c)).copied().unwrap_or_default())
                .map(color)
        });
        let image = ColorImage::new([*side; 2], pixels.collect());
        Some(ctx.load_texture("zones", image, TextureOptions::NEAREST))
    })
}

/// Dibuja la escena desplazada a `at`.
pub fn paint(p: &Painter, s: &Scene, at: Pos2, zones: Option<&TextureHandle>) {
    let by = at.to_vec2();
    let line = |s: Option<(f32, Color)>| s.map_or(Stroke::NONE, |(w, c)| Stroke::new(w, color(c)));
    if let Some(c) = s.background {
        p.rect_filled(
            Rect::from_min_size(at, vec2(s.size[0], s.size[1])),
            0,
            color(c),
        );
    }
    for x in &s.prims {
        match x {
            Prim::Rect {
                rect: r,
                radius,
                fill,
                stroke,
            } => {
                let r = rect(*r, by);
                p.rect(r, *radius, color(*fill), line(*stroke), StrokeKind::Middle);
            }
            Prim::Line {
                points,
                width,
                color: c,
                dash,
            } => {
                let pts: Vec<Pos2> = points.iter().map(|q| pos2(q[0], q[1]) + by).collect();
                let st = Stroke::new(*width, color(*c));
                match dash[..] {
                    [a, b] => {
                        p.extend(Shape::dashed_line(&pts, st, a, b));
                    }
                    _ => {
                        p.add(Shape::line(pts, st));
                    }
                }
            }
            Prim::Circle {
                center,
                radius,
                fill,
                stroke,
            } => {
                let c = pos2(center[0], center[1]) + by;
                p.circle(c, *radius, color(*fill), line(*stroke));
            }
            Prim::Text {
                at,
                align,
                size,
                color: c,
                bold,
                vertical,
                text,
            } => {
                let font = if *bold {
                    theme::strong(*size)
                } else {
                    FontId::proportional(*size)
                };
                let g = p.layout_no_wrap(text.clone(), font, color(*c));
                let (at, w, h) = (pos2(at[0], at[1]) + by, g.size().x, g.size().y);
                let k = match align {
                    Align::Start => 0.0,
                    Align::Middle => 0.5,
                    Align::End => 1.0,
                };
                if *vertical {
                    let from = at + vec2(-h / 2.0, w * k);
                    let t = TextShape::new(from, g, color(*c));
                    p.add(t.with_angle(-std::f32::consts::FRAC_PI_2));
                } else {
                    p.galley(at - vec2(w * k, h / 2.0), g, color(*c));
                }
            }
            Prim::Cells {
                rect: r, window: w, ..
            } => {
                if let Some(t) = zones {
                    let uv = Rect::from_min_max(pos2(w[0], 1.0 - w[3]), pos2(w[1], 1.0 - w[2]));
                    p.image(t.id(), rect(*r, by), uv, Color32::WHITE);
                }
            }
        }
    }
}
