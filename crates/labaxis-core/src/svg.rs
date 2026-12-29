//! Escena en SVG.

use crate::scene::{Align, Color, Prim, Scene};
use std::fmt::Write;

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c if c < ' ' && c != '\n' && c != '\t' => {}
            c => o.push(c),
        }
    }
    o
}

/// Coordenada con dos decimales como mucho.
fn n(x: f32) -> String {
    let s = format!("{x:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0" } else { s }.to_owned()
}

fn paint(attr: &str, c: Color) -> String {
    let mut s = format!(" {attr}=\"#{:02x}{:02x}{:02x}\"", c[0], c[1], c[2]);
    if c[3] < 255 {
        let _ = write!(s, " {attr}-opacity=\"{}\"", n(f32::from(c[3]) / 255.0));
    }
    s
}

fn outline(stroke: &Option<(f32, Color)>) -> String {
    stroke.map_or(String::new(), |(w, c)| {
        format!("{} stroke-width=\"{}\"", paint("stroke", c), n(w))
    })
}

pub fn write(s: &Scene, title: &str) -> String {
    let mut o = String::new();
    let [w, h] = s.size;
    let _ = write!(
        o,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" font-family=\"'Segoe UI', 'Noto Sans', 'DejaVu Sans', sans-serif\" role=\"img\"><title>{}</title>",
        escape(title)
    );
    if let Some(c) = s.background {
        let _ = write!(
            o,
            "<rect width=\"{w}\" height=\"{h}\"{}/>",
            paint("fill", c)
        );
    }
    for p in &s.prims {
        prim(&mut o, p);
    }
    o.push_str("</svg>\n");
    o
}

fn prim(o: &mut String, p: &Prim) {
    let _ = match p {
        Prim::Rect {
            rect,
            radius,
            fill,
            stroke,
        } => write!(
            o,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"{}{}/>",
            n(rect[0]),
            n(rect[1]),
            n(rect[2]),
            n(rect[3]),
            n(*radius),
            paint("fill", *fill),
            outline(stroke)
        ),
        Prim::Line {
            points,
            width,
            color,
            dash,
        } => {
            let list: Vec<String> = points
                .iter()
                .map(|p| format!("{},{}", n(p[0]), n(p[1])))
                .collect();
            let dash = if dash.is_empty() {
                String::new()
            } else {
                let d: Vec<String> = dash.iter().map(|d| n(*d)).collect();
                format!(" stroke-dasharray=\"{}\"", d.join(" "))
            };
            write!(
                o,
                "<polyline points=\"{}\" fill=\"none\"{} stroke-width=\"{}\" stroke-linejoin=\"round\"{dash}/>",
                list.join(" "),
                paint("stroke", *color),
                n(*width)
            )
        }
        Prim::Circle {
            center,
            radius,
            fill,
            stroke,
        } => write!(
            o,
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\"{}{}/>",
            n(center[0]),
            n(center[1]),
            n(*radius),
            paint("fill", *fill),
            outline(stroke)
        ),
        Prim::Text {
            at,
            align,
            size,
            color,
            bold,
            vertical,
            text,
        } => {
            let anchor = match align {
                Align::Start => "start",
                Align::Middle => "middle",
                Align::End => "end",
            };
            let turn = if *vertical {
                format!(" transform=\"rotate(-90 {} {})\"", n(at[0]), n(at[1]))
            } else {
                String::new()
            };
            let weight = if *bold { " font-weight=\"600\"" } else { "" };
            write!(
                o,
                "<text x=\"{}\" y=\"{}\" font-size=\"{}\" text-anchor=\"{anchor}\" dominant-baseline=\"central\"{weight}{}{turn}>{}</text>",
                n(at[0]),
                n(at[1]),
                n(*size),
                paint("fill", *color),
                escape(text)
            )
        }
        Prim::Cells {
            rect,
            side,
            window,
            cells,
            colors,
        } => {
            for ([x, y, w, h], c) in blocks(*rect, *side, *window, cells, colors) {
                let _ = write!(
                    o,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{} shape-rendering=\"crispEdges\"/>",
                    n(x),
                    n(y),
                    n(w),
                    n(h),
                    paint("fill", c)
                );
            }
            Ok(())
        }
    };
}

/// Rectángulos del mismo color que cubren la parte visible del mapa.
fn blocks(
    rect: [f32; 4],
    side: usize,
    win: [f32; 4],
    cells: &[u8],
    colors: &[Color],
) -> Vec<([f32; 4], Color)> {
    let n = side as f32;
    let px = |i: usize| rect[0] + (i as f32 / n - win[0]) / (win[1] - win[0]) * rect[2];
    let py = |j: usize| rect[1] + rect[3] - (j as f32 / n - win[2]) / (win[3] - win[2]) * rect[3];
    // Tramos iguales de filas consecutivas se unen en un solo rectángulo.
    let mut open: Vec<(usize, usize, usize, Color)> = Vec::new();
    let mut out = Vec::new();
    let mut close = |(a, b, from, c): (usize, usize, usize, Color), to: usize| {
        let x0 = px(a).max(rect[0]);
        let x1 = px(b).min(rect[0] + rect[2]);
        let y0 = py(to).max(rect[1]);
        let y1 = py(from).min(rect[1] + rect[3]);
        if x1 > x0 && y1 > y0 && c[3] > 0 {
            out.push(([x0, y0, x1 - x0, y1 - y0], c));
        }
    };
    for j in 0..side {
        let row = &cells[j * side..(j + 1) * side];
        let color = |i: usize| colors[usize::from(row[i])];
        let mut runs = Vec::new();
        let mut a = 0;
        for i in 1..=side {
            if i == side || color(i) != color(a) {
                runs.push((a, i, color(a)));
                a = i;
            }
        }
        let mut next = Vec::new();
        for (a, b, c) in runs {
            match open.iter().position(|o| (o.0, o.1, o.3) == (a, b, c)) {
                Some(k) => next.push(open.swap_remove(k)),
                None => next.push((a, b, j, c)),
            }
        }
        for o in open.drain(..) {
            close(o, j);
        }
        open = next;
    }
    for o in open {
        close(o, side);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_cover_the_map_once() {
        let cells = vec![0, 0, 1, 0, 0, 1, 1, 1, 1];
        let colors = vec![[1, 1, 1, 255], [2, 2, 2, 255]];
        let b = blocks(
            [0.0, 0.0, 30.0, 30.0],
            3,
            [0.0, 1.0, 0.0, 1.0],
            &cells,
            &colors,
        );
        let area: f32 = b.iter().map(|(r, _)| r[2] * r[3]).sum();
        assert!((area - 900.0).abs() < 1e-3 && b.len() == 3, "{b:?}");
        // La primera fila de celdas está abajo.
        assert!(b
            .iter()
            .any(|(r, c)| r[1] == 0.0 && r[2] == 30.0 && c[0] == 2));
    }

    #[test]
    fn text_is_escaped() {
        let s = Scene {
            size: [10.0, 10.0],
            prims: vec![Prim::Text {
                at: [1.0, 2.5],
                align: Align::Middle,
                size: 12.0,
                color: [0, 0, 0, 128],
                bold: true,
                vertical: true,
                text: "a<b & \"c\"".into(),
            }],
            ..Default::default()
        };
        let t = write(&s, "<t>");
        assert!(t.contains("a&lt;b &amp; &quot;c&quot;") && t.contains("<title>&lt;t&gt;</title>"));
        assert!(t.contains("rotate(-90 1 2.5)") && t.contains("fill-opacity=\"0.5\""));
    }
}
