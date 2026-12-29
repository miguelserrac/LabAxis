//! Una figura convertida en formas y textos. La ventana, el SVG y el PNG
//! dibujan la misma lista.

use crate::{
    document::PlotView,
    plot::{omitted, Axis, Figure, Mark, Plot, Trace},
};
use labaxis_chem::{num, Lang};

pub type Color = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Middle,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Rect {
        /// x, y, ancho y alto.
        rect: [f32; 4],
        radius: f32,
        fill: Color,
        stroke: Option<(f32, Color)>,
    },
    Line {
        points: Vec<[f32; 2]>,
        width: f32,
        color: Color,
        /// Trazo y hueco; vacío si es continua.
        dash: Vec<f32>,
    },
    Circle {
        center: [f32; 2],
        radius: f32,
        fill: Color,
        stroke: Option<(f32, Color)>,
    },
    Text {
        /// Punto de anclaje: `x` según `align`, `y` en el centro vertical.
        at: [f32; 2],
        align: Align,
        size: f32,
        color: Color,
        bold: bool,
        /// Girado 90° en sentido antihorario.
        vertical: bool,
        text: String,
    },
    /// Celdas de colores; la primera fila es la de abajo.
    Cells {
        rect: [f32; 4],
        side: usize,
        /// Parte visible: x0, x1, y0, y1 en fracciones del total.
        window: [f32; 4],
        cells: Vec<u8>,
        colors: Vec<Color>,
    },
}

/// Zona de una gráfica dentro de la escena.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub rect: [f32; 4],
    pub x: [f64; 2],
    pub y: [f64; 2],
    /// Entradas de la leyenda y la serie que ocultan.
    pub legend: Vec<([f32; 4], String)>,
}

impl Frame {
    pub fn px(&self, x: f64) -> f32 {
        let t = (x - self.x[0]) / (self.x[1] - self.x[0]);
        self.rect[0] + (t * f64::from(self.rect[2])) as f32
    }

    pub fn py(&self, y: f64) -> f32 {
        let t = (y - self.y[0]) / (self.y[1] - self.y[0]);
        self.rect[1] + self.rect[3] - (t * f64::from(self.rect[3])) as f32
    }

    pub fn at(&self, p: [f32; 2]) -> [f64; 2] {
        let tx = f64::from((p[0] - self.rect[0]) / self.rect[2]);
        let ty = f64::from((self.rect[1] + self.rect[3] - p[1]) / self.rect[3]);
        [
            self.x[0] + tx * (self.x[1] - self.x[0]),
            self.y[0] + ty * (self.y[1] - self.y[0]),
        ]
    }

    pub fn contains(&self, p: [f32; 2]) -> bool {
        let r = self.rect;
        p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] >= r[1] && p[1] <= r[1] + r[3]
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub size: [f32; 2],
    pub background: Option<Color>,
    pub prims: Vec<Prim>,
    pub frames: Vec<Frame>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub dark: bool,
    pub transparent: bool,
    pub lang: Lang,
    /// Escribe los títulos, como en una imagen que se exporta.
    pub titles: bool,
}

/// Series en claro y en oscuro. Contraste mínimo 3:1 con el fondo y pares
/// vecinos distinguibles con cualquier daltonismo.
pub const LIGHT: [[u8; 3]; 8] = [
    [0x6B, 0x3F, 0xA0],
    [0xD9, 0x69, 0x1E],
    [0x0F, 0x8F, 0x7F],
    [0xB0, 0x7D, 0x00],
    [0xC6, 0x3C, 0x7C],
    [0x5E, 0x85, 0x00],
    [0x13, 0x77, 0xC4],
    [0xD0, 0x40, 0x3C],
];
pub const DARK: [[u8; 3]; 8] = [
    [0x9A, 0x74, 0xD8],
    [0xD9, 0x74, 0x2F],
    [0x1F, 0xA0, 0x8C],
    [0xB5, 0x8A, 0x1E],
    [0xD8, 0x55, 0x8F],
    [0x78, 0x98, 0x1A],
    [0x3F, 0x8F, 0xDC],
    [0xDC, 0x5A, 0x5A],
];

impl Style {
    pub fn series(self, i: usize) -> Color {
        let c = if self.dark { DARK } else { LIGHT }[i % 8];
        [c[0], c[1], c[2], 255]
    }

    /// A partir de la novena serie cambia el trazo, no el color.
    pub fn dash(self, i: usize) -> Vec<f32> {
        match i / 8 {
            0 => Vec::new(),
            1 => vec![7.0, 4.0],
            _ => vec![2.0, 3.0],
        }
    }

    fn pick(self, light: u32, dark: u32) -> Color {
        let v = if self.dark { dark } else { light };
        [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]
    }

    pub fn surface(self) -> Color {
        self.pick(0xFFFFFF, 0x0B0D10)
    }

    pub fn text(self) -> Color {
        self.pick(0x1B1F24, 0xE6E9ED)
    }

    pub fn weak(self) -> Color {
        self.pick(0x5B6470, 0x9AA4B0)
    }

    pub fn grid(self) -> Color {
        self.pick(0xE6E9ED, 0x1D2229)
    }

    pub fn line(self) -> Color {
        self.pick(0xAAB2BC, 0x4A535E)
    }

    /// Relleno de las zonas: las de un sólido y las de una especie disuelta.
    pub fn zone(self, solid: bool) -> Color {
        if solid {
            self.pick(0xF3DCCB, 0x4A2F1E)
        } else {
            self.pick(0xE4DCF1, 0x2B2340)
        }
    }
}

const TICK: f32 = 12.0;
const LABEL: f32 = 13.0;
const TITLE: f32 = 14.0;

/// Ancho aproximado de un texto cuando no hay fuentes con que medirlo.
pub fn estimate(text: &str, size: f32) -> f32 {
    let w: f32 = text
        .chars()
        .map(|c| match c {
            'i' | 'l' | 'j' | '.' | ',' | ':' | '\'' | '|' | 'I' | ' ' => 0.29,
            'm' | 'w' | 'M' | 'W' => 0.88,
            '₀'..='₉' | '⁰'..='⁹' | '¹' | '²' | '³' | '⁺' | '⁻' => 0.4,
            c if c.is_uppercase() => 0.66,
            _ => 0.55,
        })
        .sum();
    w * size
}

/// Marcas redondas que caben en un intervalo.
pub fn ticks(r: [f64; 2], count: f64) -> (Vec<f64>, usize) {
    let d = r[1] - r[0];
    if !(d > 0.0 && d.is_finite()) || count < 1.0 {
        return (Vec::new(), 0);
    }
    let raw = d / count;
    let p = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|k| k * p)
        .find(|s| *s >= raw * 0.999)
        .unwrap_or(10.0 * p);
    let decimals = (-(step.log10() + 1e-9).floor()).max(0.0) as usize;
    let first = (r[0] / step - 1e-9).ceil();
    let n = (((r[1] / step + 1e-9).floor() - first) as usize).min(200);
    let v = (0..=n).map(|i| (first + i as f64) * step);
    (v.filter(|x| *x <= r[1] + d * 1e-9).collect(), decimals)
}

/// Rótulo de una marca del eje.
fn tick_text(x: f64, decimals: usize, a: &Axis, span: f64) -> String {
    if a.log {
        return power(x);
    }
    let big = a.range[0].abs().max(a.range[1].abs()).max(span);
    if big >= 1e6 || span < 1e-4 {
        return if x == 0.0 {
            "0".into()
        } else {
            scientific(x, span)
        };
    }
    num::fixed(if x.abs() < span * 1e-9 { 0.0 } else { x }, decimals).replace('-', "−")
}

fn sup(n: i32) -> String {
    n.to_string()
        .chars()
        .map(|c| match c {
            '-' => '⁻',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            d => char::from_u32(0x2070 + d as u32 - '0' as u32).unwrap_or(d),
        })
        .collect()
}

/// Potencia de diez de un eje logarítmico.
fn power(x: f64) -> String {
    let n = x.round();
    if (x - n).abs() < 1e-9 {
        format!("10{}", sup(n as i32))
    } else {
        num::sig(10f64.powf(x), 2)
    }
}

/// `1,2·10⁻⁵` con las cifras que distinguen dos marcas vecinas.
fn scientific(x: f64, span: f64) -> String {
    let e = x.abs().log10().floor();
    let m = x / 10f64.powf(e);
    let digits = (e - span.log10().floor() + 1.0).clamp(0.0, 6.0) as usize;
    let m = num::exact((m * 10f64.powi(digits as i32)).round() / 10f64.powi(digits as i32));
    format!("{m}·10{}", sup(e as i32))
}

/// Valor leído con el cursor, con las cifras que tienen sentido en `span`.
pub fn reading(x: f64, a: &Axis, span: f64) -> String {
    if a.log {
        return num::sig(10f64.powf(x), 4);
    }
    if !(x.is_finite() && span > 0.0) {
        return "—".into();
    }
    let d = (3.0 - span.log10().floor()).max(0.0);
    if d > 6.0 || span >= 1e6 {
        return num::sig(x, 4);
    }
    num::fixed(x, d as usize)
}

type Measure<'a> = &'a dyn Fn(&str, f32) -> f32;

struct Builder<'a> {
    prims: Vec<Prim>,
    style: Style,
    measure: Measure<'a>,
}

impl Builder<'_> {
    fn text(
        &mut self,
        at: [f32; 2],
        align: Align,
        size: f32,
        color: Color,
        text: impl Into<String>,
    ) {
        self.prims.push(Prim::Text {
            at,
            align,
            size,
            color,
            bold: false,
            vertical: false,
            text: text.into(),
        });
    }

    fn line(&mut self, points: Vec<[f32; 2]>, width: f32, color: Color, dash: Vec<f32>) {
        self.prims.push(Prim::Line {
            points,
            width,
            color,
            dash,
        });
    }

    /// Curva recortada al marco, partida en los huecos.
    fn curve(&mut self, f: &Frame, x: &[f64], y: &[f64], width: f32, color: Color, dash: Vec<f32>) {
        let mut run: Vec<[f32; 2]> = Vec::new();
        let mut last: Option<[f64; 2]> = None;
        let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
        for (x, y) in x.iter().zip(y) {
            if !(x.is_finite() && y.is_finite()) {
                last = None;
                out.push(std::mem::take(&mut run));
                continue;
            }
            let p = [*x, *y];
            if let Some((a, b)) = last.and_then(|q| clip(q, p, f)) {
                let (a, b) = ([f.px(a[0]), f.py(a[1])], [f.px(b[0]), f.py(b[1])]);
                let near = |p: &[f32; 2]| (p[0] - a[0]).abs() + (p[1] - a[1]).abs() < 0.01;
                if !run.last().is_some_and(near) {
                    out.push(std::mem::take(&mut run));
                    run.push(a);
                }
                run.push(b);
            }
            last = Some(p);
        }
        out.push(run);
        for points in out.into_iter().filter(|r| r.len() > 1) {
            self.line(thin(points), width, color, dash.clone());
        }
    }
}

/// Quita los puntos que caen casi en el mismo píxel.
fn thin(p: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    let n = p.len();
    let mut out: Vec<[f32; 2]> = Vec::with_capacity(n.min(2048));
    for (i, q) in p.iter().enumerate() {
        let far = out
            .last()
            .is_none_or(|l| (l[0] - q[0]).abs() + (l[1] - q[1]).abs() > 0.35);
        if far || i + 1 == n {
            out.push(*q);
        }
    }
    out
}

/// Parte del segmento dentro del marco.
fn clip(a: [f64; 2], b: [f64; 2], f: &Frame) -> Option<([f64; 2], [f64; 2])> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (k, r) in [(0, f.x), (1, f.y)] {
        let d = b[k] - a[k];
        for (q, p) in [(a[k] - r[0], -d), (r[1] - a[k], d)] {
            if p == 0.0 {
                if q < 0.0 {
                    return None;
                }
            } else if p < 0.0 {
                t0 = t0.max(q / p);
            } else {
                t1 = t1.min(q / p);
            }
        }
    }
    let at = |t: f64| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
    (t0 <= t1).then(|| (at(t0), at(t1)))
}

/// Coloca una figura en `size` puntos.
pub fn build(
    fig: &Figure,
    view: &PlotView,
    size: [f32; 2],
    style: Style,
    measure: Measure,
) -> Scene {
    let mut b = Builder {
        prims: Vec::new(),
        style,
        measure,
    };
    let visible = |p: &Plot, i: usize| !view.hidden.contains(&p.series[i].key);
    // Los márgenes son comunes para que los ejes queden alineados.
    let mut left: f32 = 0.0;
    let mut right: f32 = 24.0;
    let total: f32 = fig.plots.iter().map(|p| p.weight).sum::<f32>().max(0.01);
    let head = if style.titles { 26.0 } else { 10.0 };
    let foot = 44.0;
    let gap = 8.0;
    let n = fig.plots.len().max(1) as f32;
    let room = (size[1] - gap * (n - 1.0)).max(40.0);
    let mut spans = Vec::new();
    for (i, p) in fig.plots.iter().enumerate() {
        let x = view.x.unwrap_or(p.x.range);
        let mut y = view.y.filter(|_| i == 0).unwrap_or(p.y.range);
        let h = (room * p.weight / total - head - foot).max(20.0);
        if !p.rows.is_empty() {
            // Pocas filas no se separan más de lo cómodo para leerlas.
            y[1] = y[1].max(y[0] + f64::from(h / 38.0));
        }
        let mut count = f64::from(h / 42.0).clamp(2.5, 10.0);
        let (mut t, mut d) = ticks(y, count);
        // Un solo rótulo no deja leer la escala.
        while t.len() < 2 && count * 1.5 <= f64::from(h / 14.0) {
            count *= 1.5;
            (t, d) = ticks(y, count);
        }
        let w = if p.rows.is_empty() {
            let w = t
                .iter()
                .map(|v| measure(&tick_text(*v, d, &p.y, y[1] - y[0]), TICK));
            w.fold(0.0, f32::max) + 8.0 + 22.0
        } else {
            let w = p.rows.iter().map(|r| measure(&r.1, TICK));
            w.fold(0.0, f32::max).min(size[0] * 0.4) + 12.0
        };
        left = left.max(w + 8.0);
        if view.legend && legend_needed(p) {
            let w = p.series.iter().map(|s| measure(&s.label, TICK));
            let w = w.fold(0.0, f32::max) + 44.0;
            right = right.max(w.min(size[0] * 0.3));
        }
        spans.push((x, y, h, t, d));
    }
    let width = (size[0] - left - right).max(20.0);
    let mut top = 0.0;
    let mut frames = Vec::new();
    for (p, (x, y, h, yt, yd)) in fig.plots.iter().zip(spans) {
        let mut f = Frame {
            rect: [left, top + head, width, h],
            x,
            y,
            legend: Vec::new(),
        };
        if !p.rows.is_empty() {
            // La primera fila va arriba.
            f.y = [y[1], y[0]];
        }
        b.plot(p, &mut f, &yt, yd, &|i| visible(p, i));
        if view.legend && legend_needed(p) {
            b.legend(p, &mut f, &|i| visible(p, i), size[0]);
        }
        top += head + h + foot + gap;
        frames.push(f);
    }
    Scene {
        size,
        background: (!style.transparent).then(|| style.surface()),
        prims: b.prims,
        frames,
    }
}

fn legend_needed(p: &Plot) -> bool {
    p.rows.is_empty() && p.series.len() > 1
}

impl Builder<'_> {
    fn plot(
        &mut self,
        p: &Plot,
        f: &mut Frame,
        yt: &[f64],
        yd: usize,
        visible: &dyn Fn(usize) -> bool,
    ) {
        let s = self.style;
        let [x0, y0, w, h] = f.rect;
        let (x1, y1) = (x0 + w, y0 + h);
        if s.titles {
            self.prims.push(Prim::Text {
                at: [x0, y0 - 14.0],
                align: Align::Start,
                size: TITLE,
                color: s.text(),
                bold: true,
                vertical: false,
                text: p.title.clone(),
            });
        }
        if let Some(z) = &p.zones {
            let frac = |v: f64, r: [f64; 2]| ((v - r[0]) / (r[1] - r[0])) as f32;
            let mut colors: Vec<Color> = z.names.iter().map(|n| s.zone(n.solid)).collect();
            colors.resize(256, [0, 0, 0, 0]);
            self.prims.push(Prim::Cells {
                rect: f.rect,
                side: z.side,
                window: [
                    frac(f.x[0], z.x),
                    frac(f.x[1], z.x),
                    frac(f.y[0], z.y),
                    frac(f.y[1], z.y),
                ],
                cells: z.cells.clone(),
                colors,
            });
        }
        // Rejilla y rótulos horizontales.
        let widest = |t: &[f64], d: usize| {
            let t = t
                .iter()
                .map(|v| (self.measure)(&tick_text(*v, d, &p.x, f.x[1] - f.x[0]), TICK));
            t.fold(0.0, f32::max)
        };
        let mut count = f64::from(w / 70.0).clamp(1.0, 12.0);
        let (mut xt, mut xd) = ticks(f.x, count);
        while count > 1.0 && (widest(&xt, xd) + 14.0) * xt.len() as f32 > w {
            count *= 0.7;
            (xt, xd) = ticks(f.x, count.max(1.0));
        }
        if p.x.log {
            xt.retain(|v| (v - v.round()).abs() < 1e-9 || f.x[1] - f.x[0] < 1.5);
        }
        for v in &xt {
            let x = f.px(*v);
            self.line(vec![[x, y0], [x, y1]], 1.0, s.grid(), Vec::new());
            let t = tick_text(*v, xd, &p.x, f.x[1] - f.x[0]);
            self.text([x, y1 + 12.0], Align::Middle, TICK, s.weak(), t);
        }
        if p.rows.is_empty() {
            for v in yt {
                let y = f.py(*v);
                self.line(vec![[x0, y], [x1, y]], 1.0, s.grid(), Vec::new());
                let t = tick_text(*v, yd, &p.y, f.y[1] - f.y[0]);
                self.text([x0 - 8.0, y], Align::End, TICK, s.weak(), t);
            }
            self.prims.push(Prim::Text {
                at: [10.0, y0 + h / 2.0],
                align: Align::Middle,
                size: LABEL,
                color: s.text(),
                bold: false,
                vertical: true,
                text: p.y.label.clone(),
            });
        }
        self.text(
            [x0 + w / 2.0, y1 + 32.0],
            Align::Middle,
            LABEL,
            s.text(),
            p.x.label.clone(),
        );
        for m in &p.marks {
            if let Mark::Band { y, label } = m {
                let (a, b) = (f.py(y[1]).clamp(y0, y1), f.py(y[0]).clamp(y0, y1));
                // Un solo valor, como un E°, se ve como una línea gruesa.
                let (a, b) = if b - a < 3.0 {
                    (a - 1.5, a + 1.5)
                } else {
                    (a, b)
                };
                let c = s.series(4);
                self.prims.push(Prim::Rect {
                    rect: [x0, a, w, b - a],
                    radius: 0.0,
                    fill: [c[0], c[1], c[2], if s.dark { 56 } else { 40 }],
                    stroke: None,
                });
                let ty = if b - a > 16.0 { (a + b) / 2.0 } else { a - 9.0 };
                self.text([x0 + 8.0, ty], Align::Start, TICK, s.text(), label.clone());
            }
        }
        if let Some(z) = &p.zones {
            for l in &z.boundaries {
                let (x, y): (Vec<f64>, Vec<f64>) = l.iter().map(|p| (p[0], p[1])).unzip();
                self.curve(f, &x, &y, 1.5, s.text(), Vec::new());
            }
        }
        for m in &p.marks {
            if let Mark::Line { points, label } = m {
                let (x, y): (Vec<f64>, Vec<f64>) = points.iter().map(|p| (p[0], p[1])).unzip();
                self.curve(f, &x, &y, 1.25, s.weak(), vec![6.0, 4.0]);
                let [Some(a), Some(b)] = [points.first(), points.last()] else {
                    continue;
                };
                // Sobre la recta, a la altura que tiene donde empieza el texto.
                let w = (self.measure)(label, TICK) + 10.0;
                let x = f.at([x1 - w, 0.0])[0];
                let y = a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]);
                let q = [x1 - 6.0, f.py(y) - 10.0];
                if !label.is_empty() && f.contains(q) {
                    self.text(q, Align::End, TICK, s.text(), label.clone());
                }
            }
        }
        for (i, q) in p.series.iter().enumerate() {
            if !visible(i) {
                continue;
            }
            let c = s.series(q.color);
            match q.trace {
                Trace::Line => self.curve(f, &q.x, &q.y, 2.0, c, s.dash(q.color)),
                Trace::Dashed => self.curve(f, &q.x, &q.y, 2.0, c, vec![7.0, 4.0]),
                Trace::Points => {
                    for (x, y) in q.x.iter().zip(&q.y) {
                        let at = [f.px(*x), f.py(*y)];
                        if !(x.is_finite() && y.is_finite() && f.contains(at)) {
                            continue;
                        }
                        if !p.rows.is_empty() {
                            self.line(
                                vec![[x0, at[1]], at],
                                2.0,
                                [c[0], c[1], c[2], 110],
                                Vec::new(),
                            );
                        }
                        self.prims.push(Prim::Circle {
                            center: at,
                            radius: 4.0,
                            fill: c,
                            stroke: Some((1.5, s.surface())),
                        });
                    }
                }
            }
        }
        self.line(
            vec![[x0, y0], [x0, y1], [x1, y1]],
            1.0,
            s.line(),
            Vec::new(),
        );
        for (i, (_, label)) in p.rows.iter().enumerate() {
            let y = f.py(i as f64);
            if y > y0 && y < y1 {
                self.text([x0 - 8.0, y], Align::End, TICK, s.text(), label.clone());
            }
        }
        if !p.rows.is_empty() && p.omitted > 0 {
            let t = omitted(p.omitted);
            self.text(
                [x1 - 4.0, y1 - 10.0],
                Align::End,
                TICK,
                s.weak(),
                t.text(s.lang),
            );
        }
        if let Some(z) = &p.zones {
            for n in &z.names {
                let at = [f.px(n.at[0]), f.py(n.at[1])];
                // En una zona diminuta el rótulo taparía a las vecinas.
                if n.area < 0.004 || !f.contains(at) {
                    continue;
                }
                let w = (self.measure)(&n.label, LABEL) + 6.0;
                let [wide, tall] = z.room(n.at);
                let (l, r) = (f.px(wide[0]).max(x0), f.px(wide[1]).min(x1));
                let (t, u) = (f.py(tall[1]).max(y0), f.py(tall[0]).min(y1));
                // Una zona estrecha se rotula en vertical.
                let vertical = r - l < w && u - t > w;
                let at = if vertical {
                    [at[0], (t + u) / 2.0]
                } else {
                    [
                        at[0].clamp(x0 + w / 2.0, (x1 - w / 2.0).max(x0 + w / 2.0)),
                        at[1],
                    ]
                };
                self.prims.push(Prim::Text {
                    at,
                    align: Align::Middle,
                    size: LABEL,
                    color: s.text(),
                    bold: false,
                    vertical,
                    text: n.label.clone(),
                });
            }
        }
        for m in &p.marks {
            if let Mark::Point { at, label } = m {
                let q = [f.px(at[0]), f.py(at[1])];
                if !f.contains(q) {
                    continue;
                }
                self.prims.push(Prim::Circle {
                    center: q,
                    radius: 5.0,
                    fill: s.surface(),
                    stroke: Some((2.0, s.text())),
                });
                let w = (self.measure)(label, TICK);
                let (x, a) = if q[0] + 12.0 + w < x1 {
                    (q[0] + 12.0, Align::Start)
                } else {
                    (q[0] - 12.0, Align::End)
                };
                self.text([x, q[1]], a, TICK, s.text(), label.clone());
            }
        }
    }

    fn legend(&mut self, p: &Plot, f: &mut Frame, visible: &dyn Fn(usize) -> bool, width: f32) {
        let s = self.style;
        let x = f.rect[0] + f.rect[2] + 14.0;
        let row = 19.0;
        let fits = ((f.rect[3] + 8.0) / row).floor().max(1.0) as usize;
        let more = p.omitted + p.series.len().saturating_sub(fits);
        let shown = if more > 0 {
            fits.saturating_sub(1)
        } else {
            fits
        };
        let mut y = f.rect[1] + 6.0;
        for (i, q) in p.series.iter().enumerate().take(shown) {
            let on = visible(i);
            let mut c = s.series(q.color);
            let mut t = s.text();
            if !on {
                c[3] = 70;
                t = s.line();
            }
            match q.trace {
                Trace::Points => self.prims.push(Prim::Circle {
                    center: [x + 9.0, y],
                    radius: 4.0,
                    fill: c,
                    stroke: None,
                }),
                k => {
                    let d = if k == Trace::Dashed {
                        vec![5.0, 3.0]
                    } else {
                        s.dash(q.color)
                    };
                    self.line(vec![[x, y], [x + 18.0, y]], 2.0, c, d);
                }
            }
            let label = elide(&q.label, width - x - 26.0, self.measure);
            self.text([x + 24.0, y], Align::Start, TICK, t, label);
            f.legend
                .push(([x - 4.0, y - row / 2.0, width - x, row], q.key.clone()));
            y += row;
        }
        if more > 0 {
            let t = omitted(more);
            self.text([x + 24.0, y], Align::Start, TICK, s.weak(), t.text(s.lang));
        }
    }
}

fn elide(t: &str, room: f32, measure: Measure) -> String {
    if measure(t, TICK) <= room {
        return t.to_owned();
    }
    let mut s: String = t.to_owned();
    while !s.is_empty() && measure(&s, TICK) + 8.0 > room {
        s.pop();
    }
    s + "…"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{examples, jobs::run_all, plot::figure};

    #[test]
    fn round_ticks() {
        assert_eq!(
            ticks([0.0, 14.0], 7.0),
            (vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0], 0)
        );
        let (t, d) = ticks([-0.13, 0.42], 5.0);
        assert!(t.len() >= 3 && d == 1, "{t:?} {d}");
        assert!(ticks([1.0, 1.0], 5.0).0.is_empty());
        let a = Axis::default();
        assert_eq!(tick_text(2e-5, 6, &a, 6e-5), "2·10⁻⁵");
        assert_eq!(power(-3.0), "10⁻³");
    }

    #[test]
    fn every_example_is_drawn_inside_its_frame() {
        for e in examples::all() {
            let d = e.build(Lang::Es);
            let r = run_all(&d, d.module, &|| false);
            let Some(fig) = figure(&d, d.module, &r, Lang::Es) else {
                assert!(matches!(
                    d.module,
                    crate::Module::Calc | crate::Module::Thermo
                ));
                continue;
            };
            for dark in [false, true] {
                let style = Style {
                    dark,
                    transparent: false,
                    lang: Lang::Es,
                    titles: true,
                };
                let s = build(&fig, &d.view(d.module), [900.0, 600.0], style, &estimate);
                assert_eq!(s.frames.len(), fig.plots.len());
                let mut curves = 0;
                for p in &s.prims {
                    if let Prim::Line { points, width, .. } = p {
                        curves += usize::from(*width >= 1.5);
                        for q in points {
                            assert!(
                                q[0] >= -0.5 && q[0] <= 900.5 && q[1] >= -0.5 && q[1] <= 600.5,
                                "{}",
                                e.id
                            );
                        }
                    }
                    if let Prim::Text { at, text, .. } = p {
                        assert!(
                            at[0] >= 0.0 && at[0] <= 900.0 && at[1] >= 0.0 && at[1] <= 600.0,
                            "{}: {text}",
                            e.id
                        );
                    }
                }
                assert!(curves > 0, "{}", e.id);
            }
        }
    }

    #[test]
    fn clips_and_reads() {
        let f = Frame {
            rect: [0.0, 0.0, 100.0, 100.0],
            x: [0.0, 1.0],
            y: [0.0, 1.0],
            legend: Vec::new(),
        };
        let (a, b) = clip([-1.0, 0.5], [2.0, 0.5], &f).unwrap();
        assert!((a[0], b[0]) == (0.0, 1.0));
        assert!(clip([-1.0, 2.0], [2.0, 2.0], &f).is_none());
        let p = f.at([f.px(0.25), f.py(0.75)]);
        assert!((p[0] - 0.25).abs() < 1e-6 && (p[1] - 0.75).abs() < 1e-6);
    }
}
