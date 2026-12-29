//! Integración de `y' = f(t, y)`: Dormand-Prince de orden 5 y, si el sistema
//! resulta rígido, Radau IIA.

use crate::{
    lu::{Complex, Lu},
    radau::{self, End, Implicit},
};

/// Sistema con su jacobiano analítico, por filas.
pub trait System {
    fn rhs(&self, t: f64, y: &[f64], out: &mut [f64]);
    fn jacobian(&self, t: f64, y: &[f64], out: &mut [f64]);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    #[default]
    Auto,
    Explicit,
    Implicit,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub method: Method,
    pub rtol: f64,
    pub atol: f64,
    pub max_steps: usize,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            method: Method::Auto,
            rtol: 1e-9,
            atol: 1e-14,
            max_steps: 200_000,
        }
    }
}

/// Paso aceptado con los coeficientes de su salida densa.
pub struct Step<'s> {
    pub t0: f64,
    pub t1: f64,
    pub y1: &'s [f64],
    r: &'s [Vec<f64>; 5],
}

impl Step<'_> {
    pub fn at(&self, t: f64, out: &mut [f64]) {
        let a = (t - self.t0) / (self.t1 - self.t0);
        let b = 1.0 - a;
        let r = self.r;
        for (i, o) in out.iter_mut().enumerate() {
            *o = r[0][i] + a * (r[1][i] + b * (r[2][i] + a * (r[3][i] + b * r[4][i])));
        }
    }
}

#[derive(Clone, Debug)]
pub struct Report {
    pub end: End,
    pub t: f64,
    pub y: Vec<f64>,
    pub steps: usize,
    pub rejected: usize,
    /// Instante en el que se pasó al método implícito.
    pub switched: Option<f64>,
}

/// Avanza de `t0` a `t1` llamando a `each` tras cada paso; si devuelve `false`,
/// se detiene.
pub fn integrate(
    s: &dyn System,
    t0: f64,
    y0: &[f64],
    t1: f64,
    set: &Settings,
    cancelled: &dyn Fn() -> bool,
    each: &mut dyn FnMut(&Step) -> bool,
) -> Report {
    match set.method {
        Method::Explicit => explicit(s, t0, y0, t1, set, cancelled, false, each),
        Method::Implicit => implicit(s, t0, y0, t1, set, cancelled, each),
        Method::Auto => {
            let a = explicit(s, t0, y0, t1, set, cancelled, true, each);
            if a.switched.is_none() {
                return a;
            }
            let mut r = implicit(s, a.t, &a.y, t1, set, cancelled, each);
            r.switched = a.switched;
            r.steps += a.steps;
            r.rejected += a.rejected;
            r
        }
    }
}

struct Dense<'a> {
    s: &'a dyn System,
    n: usize,
    j: Vec<f64>,
    real: Lu<f64>,
    complex: Lu<Complex>,
    b: Vec<Complex>,
}

impl Implicit for Dense<'_> {
    fn rhs(&mut self, t: f64, y: &[f64], out: &mut [f64]) {
        self.s.rhs(t, y, out);
    }

    fn jacobian(&mut self, t: f64, y: &[f64], _: &[f64]) {
        self.s.jacobian(t, y, &mut self.j);
    }

    fn factor(&mut self, a: f64, b: f64, c: f64) -> bool {
        let (n, j) = (self.n, &self.j);
        let on = |i: usize, k: usize, x: f64| if i == k { x } else { 0.0 };
        self.real.factor(n, |i, k| on(i, k, a) - j[i * n + k], 0.0)
            && self.complex.factor(
                n,
                |i, k| Complex(on(i, k, b) - j[i * n + k], on(i, k, c)),
                0.0,
            )
    }

    fn solve_real(&mut self, x: &mut [f64]) {
        self.real.solve(x);
    }

    fn solve_complex(&mut self, re: &mut [f64], im: &mut [f64]) {
        self.b.clear();
        self.b
            .extend(re.iter().zip(im.iter()).map(|(a, b)| Complex(*a, *b)));
        self.complex.solve(&mut self.b);
        for (i, z) in self.b.iter().enumerate() {
            (re[i], im[i]) = (z.0, z.1);
        }
    }
}

fn implicit(
    s: &dyn System,
    t0: f64,
    y0: &[f64],
    t1: f64,
    set: &Settings,
    cancelled: &dyn Fn() -> bool,
    each: &mut dyn FnMut(&Step) -> bool,
) -> Report {
    let n = y0.len();
    let mut p = Dense {
        s,
        n,
        j: vec![0.0; n * n],
        real: Lu::default(),
        complex: Lu::default(),
        b: Vec::with_capacity(n),
    };
    let mut r: [Vec<f64>; 5] = std::array::from_fn(|_| vec![0.0; n]);
    let setup = radau::Setup {
        rtol: set.rtol,
        atol: set.atol,
        max_steps: set.max_steps,
        first: None,
    };
    let o = radau::integrate(&mut p, t0, y0, t1, &setup, cancelled, &mut |a| {
        a.dense(&mut r);
        each(&Step {
            t0: a.t0,
            t1: a.t1,
            y1: a.y1,
            r: &r,
        })
    });
    Report {
        end: o.end,
        t: o.t,
        y: o.y,
        steps: o.steps,
        rejected: o.rejected,
        switched: None,
    }
}

const C: [f64; 7] = [0.0, 0.2, 0.3, 0.8, 8.0 / 9.0, 1.0, 1.0];
const A: [[f64; 6]; 7] = [
    [0.0; 6],
    [0.2, 0.0, 0.0, 0.0, 0.0, 0.0],
    [3.0 / 40.0, 9.0 / 40.0, 0.0, 0.0, 0.0, 0.0],
    [44.0 / 45.0, -56.0 / 15.0, 32.0 / 9.0, 0.0, 0.0, 0.0],
    [
        19372.0 / 6561.0,
        -25360.0 / 2187.0,
        64448.0 / 6561.0,
        -212.0 / 729.0,
        0.0,
        0.0,
    ],
    [
        9017.0 / 3168.0,
        -355.0 / 33.0,
        46732.0 / 5247.0,
        49.0 / 176.0,
        -5103.0 / 18656.0,
        0.0,
    ],
    [
        35.0 / 384.0,
        0.0,
        500.0 / 1113.0,
        125.0 / 192.0,
        -2187.0 / 6784.0,
        11.0 / 84.0,
    ],
];
/// Diferencia entre las soluciones de orden 5 y 4.
const E: [f64; 7] = [
    71.0 / 57600.0,
    0.0,
    -71.0 / 16695.0,
    71.0 / 1920.0,
    -17253.0 / 339200.0,
    22.0 / 525.0,
    -1.0 / 40.0,
];
/// Salida densa de Hairer.
const D: [f64; 7] = [
    -12715105075.0 / 11282082432.0,
    0.0,
    87487479700.0 / 32700410799.0,
    -10690763975.0 / 1880347072.0,
    701980252875.0 / 199316789632.0,
    -1453857185.0 / 822651844.0,
    69997945.0 / 29380423.0,
];

/// Con `leave`, termina al reconocer un sistema rígido y anota el instante.
#[allow(clippy::too_many_arguments)]
fn explicit(
    s: &dyn System,
    t0: f64,
    y0: &[f64],
    t1: f64,
    set: &Settings,
    cancelled: &dyn Fn() -> bool,
    leave: bool,
    each: &mut dyn FnMut(&Step) -> bool,
) -> Report {
    let n = y0.len();
    let mut k: [Vec<f64>; 7] = std::array::from_fn(|_| vec![0.0; n]);
    let mut r: [Vec<f64>; 5] = std::array::from_fn(|_| vec![0.0; n]);
    let mut y = y0.to_vec();
    let (mut w, mut w6) = (vec![0.0; n], vec![0.0; n]);
    let mut t = t0;
    let mut rep = Report {
        end: End::Done,
        t,
        y: y.clone(),
        steps: 0,
        rejected: 0,
        switched: None,
    };
    s.rhs(t, &y, &mut k[0]);
    if k[0].iter().chain(&y).any(|v| !v.is_finite()) {
        rep.end = End::Undefined;
        return rep;
    }
    let scale = |a: f64, b: f64| set.atol + set.rtol * a.abs().max(b.abs());
    let rms = |v: &dyn Fn(usize) -> f64| {
        ((0..n).map(|i| v(i).powi(2)).sum::<f64>() / n.max(1) as f64).sqrt()
    };
    // Paso inicial de Hairer.
    let d0 = rms(&|i| y[i] / scale(y[i], y[i]));
    let d1 = rms(&|i| k[0][i] / scale(y[i], y[i]));
    let span = t1 - t0;
    let mut h = if d0 < 1e-5 || d1 < 1e-5 {
        1e-6 * span
    } else {
        0.01 * d0 / d1
    }
    .min(span);
    for i in 0..n {
        w[i] = y[i] + h * k[0][i];
    }
    s.rhs(t + h, &w, &mut k[1]);
    let d2 = rms(&|i| (k[1][i] - k[0][i]) / scale(y[i], y[i])) / h;
    let top = d1.max(d2);
    let h1 = if top > 1e-15 {
        (0.01 / top).powf(0.2)
    } else {
        h
    };
    let max_h = span / 10.0;
    h = (100.0 * h).min(h1).min(max_h);
    let mut old = 1e-4f64;
    let (mut stiff_hits, mut calm, mut tries) = (0, 0, 0usize);
    let mut rejected = false;
    while t < t1 {
        tries += 1;
        if tries.is_multiple_of(256) && cancelled() {
            rep.end = End::Cancelled;
            break;
        }
        if tries > set.max_steps {
            rep.end = End::TooManySteps;
            break;
        }
        if h <= 16.0 * f64::EPSILON * t.abs().max(1e-300) || h < 1e-290 {
            rep.end = End::MinStep;
            break;
        }
        let last = t + h * 1.01 >= t1;
        if last {
            h = t1 - t;
        }
        for q in 1..7 {
            for i in 0..n {
                let v: f64 = (0..q).map(|j| A[q][j] * k[j][i]).sum();
                w[i] = y[i] + h * v;
            }
            if q == 5 {
                w6.copy_from_slice(&w);
            }
            s.rhs(t + C[q] * h, &w, &mut k[q]);
        }
        let err = rms(&|i| {
            let e: f64 = (0..7).map(|q| E[q] * k[q][i]).sum();
            h * e / scale(y[i], w[i])
        });
        if !err.is_finite() {
            rep.rejected += 1;
            h *= 0.1;
            rejected = true;
            if h < 1e-13 * span {
                rep.end = End::Undefined;
                break;
            }
            continue;
        }
        let fac = (0.9 * err.max(1e-16).powf(-0.17) * old.powf(0.04)).clamp(0.2, 10.0);
        if err > 1.0 {
            rep.rejected += 1;
            rejected = true;
            h *= fac.min(1.0);
            continue;
        }
        old = err.max(1e-4);
        let mut stiff = false;
        if rep.steps.is_multiple_of(32) || stiff_hits > 0 {
            let num: f64 = (0..n).map(|i| (k[6][i] - k[5][i]).powi(2)).sum();
            let den: f64 = (0..n).map(|i| (w[i] - w6[i]).powi(2)).sum();
            if den > 0.0 && h * (num / den).sqrt() > 3.25 {
                calm = 0;
                stiff_hits += 1;
                stiff = stiff_hits >= 15;
            } else {
                calm += 1;
                if calm == 6 {
                    stiff_hits = 0;
                }
            }
        }
        for i in 0..n {
            let d = w[i] - y[i];
            let bs = h * k[0][i] - d;
            r[0][i] = y[i];
            r[1][i] = d;
            r[2][i] = bs;
            r[3][i] = d - h * k[6][i] - bs;
            r[4][i] = h * (0..7).map(|q| D[q] * k[q][i]).sum::<f64>();
        }
        let from = t;
        t = if last { t1 } else { t + h };
        y.copy_from_slice(&w);
        k.swap(0, 6);
        rep.steps += 1;
        rep.t = t;
        rep.y.copy_from_slice(&y);
        let go = each(&Step {
            t0: from,
            t1: t,
            y1: &y,
            r: &r,
        });
        if !go {
            rep.end = End::Asked;
            return rep;
        }
        if leave && stiff && !last {
            rep.switched = Some(t);
            return rep;
        }
        h = if rejected { h * fac.min(1.0) } else { h * fac }.min(max_h);
        rejected = false;
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Robertson;
    impl System for Robertson {
        fn rhs(&self, _: f64, y: &[f64], o: &mut [f64]) {
            let (a, b, c) = (0.04 * y[0], 3e7 * y[1] * y[1], 1e4 * y[1] * y[2]);
            o.copy_from_slice(&[-a + c, a - b - c, b]);
        }
        fn jacobian(&self, _: f64, y: &[f64], o: &mut [f64]) {
            let (b, c, d) = (6e7 * y[1], 1e4 * y[2], 1e4 * y[1]);
            o.copy_from_slice(&[-0.04, c, d, 0.04, -b - c, -d, 0.0, b, 0.0]);
        }
    }

    fn run(m: Method, t1: f64) -> Report {
        let set = Settings {
            method: m,
            rtol: 1e-10,
            atol: 1e-20,
            ..Default::default()
        };
        integrate(
            &Robertson,
            0.0,
            &[1.0, 0.0, 0.0],
            t1,
            &set,
            &|| false,
            &mut |_| true,
        )
    }

    /// Bari Test Set for IVP Solvers, problema ROBER, `solut` en t = 1e11
    /// (<https://archimede.uniba.it/~testset/src/problems/rober.f>).
    #[test]
    fn robertson_matches_the_published_reference() {
        let y = [
            2.083340149701255e-8,
            8.333360770334713e-14,
            0.999999979166505,
        ];
        for m in [Method::Implicit, Method::Auto] {
            let r = run(m, 1e11);
            assert_eq!(r.end, End::Done);
            for (a, b) in r.y.iter().zip(y) {
                assert!((a / b - 1.0).abs() < 1e-7, "{a} {b}");
            }
        }
        assert!(run(Method::Auto, 1e11).switched.is_some());
    }

    /// Salida publicada de CVODE, `cvRoberts_dns.out` de SUNDIALS, calculada con
    /// tolerancia relativa 1e-4.
    #[test]
    fn robertson_matches_cvode() {
        let table = [
            (0.4, [9.851641e-1, 3.386242e-5, 1.480205e-2]),
            (40.0, [7.158017e-1, 9.185037e-6, 2.841892e-1]),
            (4e3, [1.832299e-1, 8.944378e-7, 8.167692e-1]),
            (4e5, [4.936383e-3, 1.984224e-8, 9.950636e-1]),
        ];
        for (t, y) in table {
            for (a, b) in run(Method::Auto, t).y.iter().zip(y) {
                assert!((a / b - 1.0).abs() < 2e-3, "{t}: {a} {b}");
            }
        }
    }

    struct Oscillator;
    impl System for Oscillator {
        fn rhs(&self, _: f64, y: &[f64], o: &mut [f64]) {
            o.copy_from_slice(&[y[1], -y[0]]);
        }
        fn jacobian(&self, _: f64, _: &[f64], o: &mut [f64]) {
            o.copy_from_slice(&[0.0, 1.0, -1.0, 0.0]);
        }
    }

    #[test]
    fn dense_output_follows_the_solution() {
        for m in [Method::Explicit, Method::Implicit] {
            let set = Settings {
                method: m,
                ..Default::default()
            };
            let mut worst = 0.0f64;
            let mut v = [0.0; 2];
            let r = integrate(
                &Oscillator,
                0.0,
                &[0.0, 1.0],
                10.0,
                &set,
                &|| false,
                &mut |s| {
                    for k in 0..=4 {
                        let t = s.t0 + (s.t1 - s.t0) * f64::from(k) / 4.0;
                        s.at(t, &mut v);
                        worst = worst.max((v[0] - t.sin()).abs());
                    }
                    true
                },
            );
            assert_eq!(r.end, End::Done);
            assert!(worst < 1e-6, "{m:?} {worst}");
        }
    }
}
