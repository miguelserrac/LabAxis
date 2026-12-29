//! Dibujo sin tarjeta gráfica: convierte en píxeles los triángulos de `egui`.
//!
//! Con él se hacen las capturas y las imágenes exportadas, también sin ventana.

use crate::theme::{self, Accent};
use egui::{
    epaint::{ClippedPrimitive, ImageData, Mesh, Primitive, Vertex},
    vec2, Color32, ColorImage, Context, Event, FullOutput, Pos2, RawInput, Rect, TextureFilter,
    TextureId, Ui,
};
use std::collections::HashMap;

/// Lado máximo de una imagen, en píxeles.
pub const MAX_SIDE: u32 = 8192;

pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGBA sin premultiplicar.
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, self.width, self.height);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(&self.rgba).map_err(|e| e.to_string())?;
        w.finish().map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// Interfaz sin ventana.
pub struct Soft {
    pub ctx: Context,
    size: [f32; 2],
    scale: f32,
    textures: HashMap<TextureId, (ColorImage, bool)>,
    shapes: Vec<ClippedPrimitive>,
    time: f64,
    /// Rótulos del último fotograma, con su sitio.
    #[cfg(test)]
    pub texts: Vec<(Rect, String)>,
}

#[cfg(test)]
fn texts(s: &egui::Shape, out: &mut Vec<(Rect, String)>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
        egui::Shape::Text(t) => {
            let r = t.galley.rect.translate(t.pos.to_vec2());
            out.push((r, t.galley.text().to_owned()));
        }
        _ => {}
    }
}

impl Soft {
    pub fn new(size: [f32; 2], scale: f32, dark: bool, accent: Accent) -> Soft {
        let ctx = Context::default();
        theme::install(&ctx, accent);
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.all_styles_mut(|s| s.animation_time = 0.0);
        Soft {
            ctx,
            size,
            scale,
            textures: HashMap::new(),
            shapes: Vec::new(),
            time: 0.0,
            #[cfg(test)]
            texts: Vec::new(),
        }
    }

    /// Un fotograma con los sucesos dados.
    pub fn frame(&mut self, events: Vec<Event>, ui: impl FnMut(&mut Ui)) -> FullOutput {
        self.time += 0.1;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(self.size[0], self.size[1]),
            )),
            time: Some(self.time),
            max_texture_side: Some(4096),
            focused: true,
            events,
            ..Default::default()
        };
        if let Some(v) = input.viewports.get_mut(&input.viewport_id) {
            v.native_pixels_per_point = Some(self.scale);
        }
        let mut out = self.ctx.run_ui(input, ui);
        let set = &out.textures_delta.set;
        for (id, d) in set
            .iter()
            .flat_map(|(id, v)| v.iter().map(move |d| (id, d)))
        {
            let ImageData::Color(img) = &d.image;
            let linear = d.options.magnification == TextureFilter::Linear;
            match d.pos {
                None => {
                    self.textures.insert(*id, ((**img).clone(), linear));
                }
                Some([x, y]) => {
                    if let Some((t, _)) = self.textures.get_mut(id) {
                        let w = t.width();
                        for (j, row) in img.pixels().chunks(img.width().max(1)).enumerate() {
                            let a = (y + j) * w + x;
                            t.pixels_mut()[a..a + row.len()].copy_from_slice(row);
                        }
                    }
                }
            }
        }
        for id in &out.textures_delta.free {
            self.textures.remove(id);
        }
        out.textures_delta.clear();
        let shapes = std::mem::take(&mut out.shapes);
        #[cfg(test)]
        {
            self.texts.clear();
            for c in &shapes {
                let mut v = Vec::new();
                texts(&c.shape, &mut v);
                v.retain(|t| t.0.intersects(c.clip_rect));
                self.texts.append(&mut v);
            }
        }
        self.shapes = self.ctx.tessellate(shapes, out.pixels_per_point);
        out
    }

    /// Imagen del último fotograma sobre `back`.
    pub fn image(&self, back: Color32) -> Image {
        let [w, h] = self
            .size
            .map(|x| (x * self.scale).round().max(1.0) as usize);
        let mut px = vec![back.to_array().map(f32::from); w * h];
        for s in &self.shapes {
            let k = self.scale;
            let r = s.clip_rect;
            let lim = |v: f32, max: usize| (v * k).round().clamp(0.0, max as f32) as i64;
            let clip = [
                lim(r.min.x, w),
                lim(r.min.y, h),
                lim(r.max.x, w),
                lim(r.max.y, h),
            ];
            if let Primitive::Mesh(m) = &s.primitive {
                self.mesh(m, clip, w, &mut px);
            }
        }
        let rgba = px
            .iter()
            .flat_map(|p| {
                let a = p[3] / 255.0;
                let f = |v: f32| {
                    let v = if a > 0.0 { v / a } else { 0.0 };
                    v.round().clamp(0.0, 255.0) as u8
                };
                [f(p[0]), f(p[1]), f(p[2]), p[3].round() as u8]
            })
            .collect();
        Image {
            width: w as u32,
            height: h as u32,
            rgba,
        }
    }

    fn mesh(&self, m: &Mesh, clip: [i64; 4], w: usize, px: &mut [[f32; 4]]) {
        let Some((tex, linear)) = self.textures.get(&m.texture_id) else {
            return;
        };
        for t in m.indices.as_chunks::<3>().0 {
            let v = [0, 1, 2].map(|i| m.vertices[t[i] as usize]);
            triangle(v, self.scale, clip, w, px, |uv| sample(tex, *linear, uv));
        }
    }
}

fn sample(t: &ColorImage, linear: bool, uv: [f32; 2]) -> [f32; 4] {
    let [w, h] = t.resolution();
    let pixels = t.pixels();
    let at = |x: i64, y: i64| {
        let x = x.clamp(0, w as i64 - 1) as usize;
        let y = y.clamp(0, h as i64 - 1) as usize;
        pixels[y * w + x].to_array().map(f32::from)
    };
    let (x, y) = (uv[0] * w as f32, uv[1] * h as f32);
    if !linear {
        return at(x.floor() as i64, y.floor() as i64);
    }
    let (x, y) = (x - 0.5, y - 0.5);
    let (i, j) = (x.floor(), y.floor());
    let (fx, fy) = (x - i, y - j);
    let (i, j) = (i as i64, j as i64);
    let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
    std::array::from_fn(|k| {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bottom = c[k] + (d[k] - c[k]) * fx;
        top + (bottom - top) * fy
    })
}

/// Rellena un triángulo. Un píxel del borde común de dos triángulos se pinta
/// una sola vez.
fn triangle(
    v: [Vertex; 3],
    scale: f32,
    clip: [i64; 4],
    width: usize,
    px: &mut [[f32; 4]],
    tex: impl Fn([f32; 2]) -> [f32; 4],
) {
    // Coordenadas en 1/256 de píxel, exactas en enteros.
    let q = v.map(|v| {
        let f = |x: f32| (f64::from(x) * f64::from(scale) * 256.0).round() as i64;
        [f(v.pos.x), f(v.pos.y)]
    });
    let cross = |a: [i64; 2], b: [i64; 2], p: [i64; 2]| {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    let area = cross(q[0], q[1], q[2]);
    if area == 0 {
        return;
    }
    let (v, q) = if area < 0 {
        ([v[0], v[2], v[1]], [q[0], q[2], q[1]])
    } else {
        (v, q)
    };
    let area = area.abs() as f64;
    let span = |k: usize, lo: i64, hi: i64| {
        let (a, b) = (
            q.iter().map(|p| p[k]).min().unwrap_or(0),
            q.iter().map(|p| p[k]).max().unwrap_or(0),
        );
        (a.div_euclid(256).max(lo), (b.div_euclid(256) + 1).min(hi))
    };
    let (x0, x1) = span(0, clip[0], clip[2]);
    let (y0, y1) = span(1, clip[1], clip[3]);
    let top_left = |a: [i64; 2], b: [i64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        dy < 0 || (dy == 0 && dx > 0)
    };
    let e = [(q[1], q[2]), (q[2], q[0]), (q[0], q[1])];
    let bias = e.map(|(a, b)| i64::from(!top_left(a, b)));
    let flat = v[0].color == v[1].color && v[1].color == v[2].color;
    let same_uv = v[0].uv == v[1].uv && v[1].uv == v[2].uv;
    let c = v.map(|v| v.color.to_array().map(f32::from));
    let fixed = same_uv.then(|| tex([v[0].uv.x, v[0].uv.y]));
    for y in y0..y1 {
        for x in x0..x1 {
            let p = [x * 256 + 128, y * 256 + 128];
            let k = e.map(|(a, b)| cross(a, b, p));
            if (0..3).any(|i| k[i] < bias[i]) {
                continue;
            }
            let k = k.map(|k| (k as f64 / area) as f32);
            let mut s = if flat {
                c[0]
            } else {
                std::array::from_fn(|i| k[0] * c[0][i] + k[1] * c[1][i] + k[2] * c[2][i])
            };
            let t = fixed.unwrap_or_else(|| {
                let f = |g: fn(&Vertex) -> f32| k[0] * g(&v[0]) + k[1] * g(&v[1]) + k[2] * g(&v[2]);
                tex([f(|v| v.uv.x), f(|v| v.uv.y)])
            });
            for i in 0..4 {
                s[i] *= t[i] / 255.0;
            }
            // Colores premultiplicados y mezcla en espacio gamma, como `egui`.
            let d = &mut px[y as usize * width + x as usize];
            let rest = 1.0 - s[3] / 255.0;
            for i in 0..4 {
                d[i] = s[i] + d[i] * rest;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_edges_are_painted_once() {
        let v = |x, y| Vertex {
            pos: egui::pos2(x, y),
            uv: Pos2::ZERO,
            color: Color32::from_rgba_premultiplied(64, 0, 0, 128),
        };
        let mut px = vec![[0.0; 4]; 100];
        let c = [v(1.0, 1.0), v(8.0, 1.0), v(8.0, 9.0), v(1.0, 9.0)];
        for t in [[0, 1, 2], [0, 2, 3]] {
            triangle(t.map(|i| c[i]), 1.0, [0, 0, 10, 10], 10, &mut px, |_| {
                [255.0; 4]
            });
        }
        for (i, p) in px.iter().enumerate() {
            let inside = (1..8).contains(&(i % 10)) && (1..9).contains(&(i / 10));
            assert_eq!(p[3], if inside { 128.0 } else { 0.0 }, "{i}");
        }
    }

    #[test]
    fn text_and_colors_reach_the_image() {
        let mut s = Soft::new([80.0, 40.0], 2.0, false, None);
        for _ in 0..2 {
            s.frame(Vec::new(), |ui| {
                ui.painter().rect_filled(
                    Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(20.0, 20.0)),
                    0,
                    Color32::RED,
                );
                ui.painter().text(
                    egui::pos2(30.0, 10.0),
                    egui::Align2::LEFT_TOP,
                    "Hola",
                    egui::FontId::proportional(14.0),
                    Color32::BLACK,
                );
            });
        }
        let i = s.image(Color32::WHITE);
        assert_eq!((i.width, i.height), (160, 80));
        let at = |x: usize, y: usize| &i.rgba[(y * 160 + x) * 4..][..4];
        assert_eq!(at(10, 10), [255, 0, 0, 255]);
        assert_eq!(at(150, 70), [255, 255, 255, 255]);
        let dark = (60..160).flat_map(|x| (20..60).map(move |y| (x, y)));
        assert!(dark.filter(|(x, y)| at(*x, *y)[0] < 100).count() > 60);
        assert!(i.png().unwrap().starts_with(b"\x89PNG"));
    }
}
