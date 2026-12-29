//! Ajuste por mínimos cuadrados no lineales: Levenberg-Marquardt con límites,
//! errores estándar, intervalos de confianza y correlaciones.

use crate::lu::Lu;

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub start: f64,
    pub min: f64,
    pub max: f64,
    /// Positivo y de varios órdenes de magnitud: se busca en su logaritmo.
    pub log: bool,
    /// Tamaño típico, para el paso de las derivadas cuando vale cero.
    pub scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub values: Vec<f64>,
    /// Error estándar; infinito si los datos no determinan el parámetro.
    pub errors: Vec<f64>,
    /// Semiancho del intervalo de confianza del 95 %.
    pub half: Vec<f64>,
    pub correlation: Vec<Vec<f64>>,
    /// Observado menos calculado, sin pesos.
    pub residuals: Vec<f64>,
    pub sse: f64,
    pub dof: usize,
    /// Número de condición de la matriz normal escalada.
    pub condition: f64,
    pub iterations: usize,
    pub converged: bool,
    /// Parámetros que han quedado en uno de sus límites.
    pub at_limit: Vec<bool>,
    /// Parámetros que solo pueden ser positivos.
    pub positive: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Hacen falta más datos que parámetros.
    TooFewData,
    /// El modelo no se puede calcular con los valores iniciales.
    Start,
    Cancelled,
}

const MAX_ITERATIONS: usize = 200;

/// Minimiza la suma de cuadrados de `residuals(p)`, observado menos calculado.
/// `None` indica que el modelo no se puede calcular en ese punto.
pub fn fit(
    params: &[Param],
    residuals: &mut dyn FnMut(&[f64]) -> Option<Vec<f64>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Fit, Failure> {
    let n = params.len();
    // Variables internas.
    let inside = |p: &Param, v: f64| if p.log { v.ln() } else { v };
    let outside = |u: &[f64]| -> Vec<f64> {
        let it = u.iter().zip(params);
        it.map(|(u, p)| if p.log { u.exp() } else { *u }).collect()
    };
    let clamp = |u: &mut [f64]| {
        for (u, p) in u.iter_mut().zip(params) {
            let (a, b) = (
                if p.log { p.min.max(1e-300).ln() } else { p.min },
                inside(p, p.max),
            );
            *u = u.clamp(a, b);
        }
    };
    let mut u: Vec<f64> = params.iter().map(|p| inside(p, p.start)).collect();
    clamp(&mut u);
    let mut r = residuals(&outside(&u)).ok_or(Failure::Start)?;
    let m = r.len();
    if m <= n {
        return Err(Failure::TooFewData);
    }
    let sum = |r: &[f64]| r.iter().map(|x| x * x).sum::<f64>();
    let mut s = sum(&r);
    if !s.is_finite() {
        return Err(Failure::Start);
    }
    let steps: Vec<f64> = params
        .iter()
        .map(|p| if p.log { 1.0 } else { p.scale })
        .collect();
    let mut lambda = 1e-3;
    let mut converged = false;
    let mut iterations = 0;
    let mut lu = Lu::default();
    while iterations < MAX_ITERATIONS && !converged {
        iterations += 1;
        if cancelled() {
            return Err(Failure::Cancelled);
        }
        let Some(j) = jacobian(&u, &steps, &r, &mut |u| residuals(&outside(u))) else {
            break;
        };
        // Un parámetro en su límite que quiere salir se deja fijo.
        let g: Vec<f64> = (0..n).map(|a| dot(&j[a], &r)).collect();
        let d: Vec<f64> = (0..n).map(|a| dot(&j[a], &j[a]).max(1e-300)).collect();
        let blocked: Vec<bool> = (0..n)
            .map(|a| {
                let mut t = u.clone();
                t[a] += g[a].signum() * 1e-6 * u[a].abs().max(steps[a]);
                let want = t[a];
                clamp(&mut t);
                t[a] != want
            })
            .collect();
        let mut improved = false;
        for _ in 0..25 {
            if cancelled() {
                return Err(Failure::Cancelled);
            }
            let ok = lu.factor(
                n,
                |a, b| {
                    if blocked[a] || blocked[b] {
                        return f64::from(a == b);
                    }
                    let v = dot(&j[a], &j[b]) / (d[a] * d[b]).sqrt();
                    if a == b {
                        v + lambda
                    } else {
                        v
                    }
                },
                1e-15,
            );
            if ok {
                let mut x: Vec<f64> = (0..n)
                    .map(|a| if blocked[a] { 0.0 } else { g[a] / d[a].sqrt() })
                    .collect();
                lu.solve(&mut x);
                // Un parámetro en logaritmo no cambia más de diez veces por paso:
                // más lejos la aproximación lineal no dice nada.
                let far = (0..n)
                    .filter(|a| params[*a].log)
                    .map(|a| (x[a] / d[a].sqrt()).abs())
                    .fold(0.0, f64::max);
                let cut = (std::f64::consts::LN_10 / far).min(1.0);
                let mut t: Vec<f64> = (0..n).map(|a| u[a] + cut * x[a] / d[a].sqrt()).collect();
                clamp(&mut t);
                let step = (0..n)
                    .map(|a| (t[a] - u[a]).abs() / (u[a].abs() + steps[a].abs()))
                    .fold(0.0, f64::max);
                if let Some(q) = residuals(&outside(&t)) {
                    let v = sum(&q);
                    if v.is_finite() && v <= s {
                        converged = step < 1e-9 || (s - v) <= 1e-14 * s;
                        (u, r, s) = (t, q, v);
                        lambda = (lambda * 0.1).max(1e-12);
                        improved = true;
                        break;
                    }
                }
                if step < 1e-11 {
                    converged = true;
                    improved = true;
                    break;
                }
            }
            lambda = (lambda * 8.0).max(1e-9);
        }
        if !improved {
            // Ni con pasos minúsculos baja la suma: es un mínimo si el gradiente
            // ya es ortogonal a los residuos.
            let cos = (0..n)
                .filter(|a| !blocked[*a])
                .map(|a| (g[a] / (d[a] * s.max(1e-300)).sqrt()).abs())
                .fold(0.0, f64::max);
            converged = cos < 1e-4 || s < 1e-24;
            break;
        }
        converged |= s == 0.0;
    }
    // Precisión en las variables originales.
    let values = outside(&u);
    let natural: Vec<f64> = (params.iter().zip(&values))
        .map(|(p, v)| if p.log { *v } else { p.scale })
        .collect();
    let j = jacobian(&values, &natural, &r, &mut |v| residuals(v)).ok_or(Failure::Start)?;
    let d: Vec<f64> = (0..n).map(|a| dot(&j[a], &j[a]).sqrt()).collect();
    let normal: Vec<Vec<f64>> = (0..n)
        .map(|a| {
            (0..n)
                .map(|b| {
                    if a == b {
                        1.0
                    } else {
                        dot(&j[a], &j[b]) / (d[a] * d[b])
                    }
                })
                .collect()
        })
        .collect();
    let dof = m - n;
    let variance = s / dof as f64;
    let flat = d.iter().any(|x| !(*x > 0.0));
    let (condition, cov) = if flat {
        (f64::INFINITY, None)
    } else {
        let e = eigenvalues(normal.clone());
        let (lo, hi) = e
            .iter()
            .fold((f64::INFINITY, 0.0f64), |a, x| (a.0.min(*x), a.1.max(*x)));
        let c = if lo > 0.0 { hi / lo } else { f64::INFINITY };
        let ok = c < 1e13 && lu.factor(n, |a, b| normal[a][b], 1e-14);
        (c, ok.then(|| inverse(&lu, n)))
    };
    let mut errors = vec![f64::INFINITY; n];
    let mut correlation = vec![vec![f64::NAN; n]; n];
    if let Some(c) = &cov {
        for a in 0..n {
            errors[a] = (c[a][a] * variance).sqrt() / d[a];
            for b in 0..n {
                correlation[a][b] = c[a][b] / (c[a][a] * c[b][b]).sqrt();
            }
        }
    }
    let t = student(0.975, dof as f64);
    let at_limit: Vec<bool> = values
        .iter()
        .zip(params)
        .map(|(v, p)| {
            let near = |x: f64| x.is_finite() && (v - x).abs() <= 1e-9 * x.abs().max(1e-12);
            near(p.min) || near(p.max)
        })
        .collect();
    // Un paso diminuto no basta: en un mínimo el gradiente es ortogonal a los
    // residuos, o ya no mueve ningún parámetro.
    let settled = (0..n).filter(|a| !at_limit[*a] && d[*a] > 0.0).all(|a| {
        let g = dot(&j[a], &r).abs() / d[a];
        g <= 1e-3 * s.sqrt() || g / d[a] <= 1e-6 * natural[a].abs()
    });
    Ok(Fit {
        positive: params.iter().map(|p| p.log).collect(),
        half: errors.iter().map(|e| e * t).collect(),
        values,
        errors,
        correlation,
        residuals: r,
        sse: s,
        dof,
        condition,
        iterations,
        converged: converged && settled,
        at_limit,
    })
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Derivadas del modelo (con signo opuesto a las de los residuos), por
/// diferencias centradas; una columna por parámetro.
fn jacobian(
    u: &[f64],
    scale: &[f64],
    r: &[f64],
    f: &mut dyn FnMut(&[f64]) -> Option<Vec<f64>>,
) -> Option<Vec<Vec<f64>>> {
    let mut out = Vec::with_capacity(u.len());
    let mut t = u.to_vec();
    for a in 0..u.len() {
        let h = 1e-5 * u[a].abs().max(scale[a].abs());
        t[a] = u[a] + h;
        let up = f(&t);
        t[a] = u[a] - h;
        let down = f(&t);
        t[a] = u[a];
        let col: Vec<f64> = match (up, down) {
            (Some(p), Some(q)) => q.iter().zip(&p).map(|(q, p)| (q - p) / (2.0 * h)).collect(),
            (Some(p), None) => r.iter().zip(&p).map(|(r, p)| (r - p) / h).collect(),
            (None, Some(q)) => q.iter().zip(r).map(|(q, r)| (q - r) / h).collect(),
            (None, None) => return None,
        };
        if col.iter().any(|x| !x.is_finite()) {
            return None;
        }
        out.push(col);
    }
    Some(out)
}

fn inverse(lu: &Lu<f64>, n: usize) -> Vec<Vec<f64>> {
    (0..n)
        .map(|a| {
            let mut e = vec![0.0; n];
            e[a] = 1.0;
            lu.solve(&mut e);
            e
        })
        .collect()
}

/// Autovalores de una matriz simétrica pequeña, por rotaciones de Jacobi.
fn eigenvalues(mut m: Vec<Vec<f64>>) -> Vec<f64> {
    let n = m.len();
    for _ in 0..60 {
        let off: f64 = (0..n)
            .flat_map(|a| (0..a).map(move |b| (a, b)))
            .map(|(a, b)| m[a][b].powi(2))
            .sum();
        if off < 1e-30 {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if m[p][q].abs() < 1e-300 {
                    continue;
                }
                let th = (m[q][q] - m[p][p]) / (2.0 * m[p][q]);
                let t = th.signum() / (th.abs() + (th * th + 1.0).sqrt());
                let t = if th == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for row in &mut m {
                    let (a, b) = (row[p], row[q]);
                    (row[p], row[q]) = (c * a - s * b, s * a + c * b);
                }
                for k in 0..n {
                    let (a, b) = (m[p][k], m[q][k]);
                    (m[p][k], m[q][k]) = (c * a - s * b, s * a + c * b);
                }
            }
        }
    }
    (0..n).map(|a| m[a][a]).collect()
}

/// Cuantil de la t de Student.
pub fn student(p: f64, dof: f64) -> f64 {
    let cdf = |t: f64| 1.0 - 0.5 * incomplete_beta(0.5 * dof, 0.5, dof / (dof + t * t));
    let (mut a, mut b) = (0.0, 1e4);
    for _ in 0..200 {
        let m = 0.5 * (a + b);
        if cdf(m) < p {
            a = m;
        } else {
            b = m;
        }
    }
    0.5 * (a + b)
}

/// ln Γ con la aproximación de Lanczos.
fn ln_gamma(x: f64) -> f64 {
    const G: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    let x = x - 1.0;
    let t = x + 7.5;
    let s = G[0] + (1..9).map(|i| G[i] / (x + i as f64)).sum::<f64>();
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + s.ln()
}

/// Beta incompleta regularizada, con la fracción continua de Lentz.
fn incomplete_beta(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    if x > (a + 1.0) / (a + b + 2.0) {
        return 1.0 - incomplete_beta(b, a, 1.0 - x);
    }
    let front =
        (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp() / a;
    let tiny = 1e-300;
    let fix = |v: f64| if v.abs() < tiny { tiny } else { v };
    let mut c = 1.0;
    let mut d = 1.0 / fix(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    for k in 1..500 {
        let m = f64::from(k);
        let e = m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m));
        d = 1.0 / fix(1.0 + e * d);
        c = fix(1.0 + e / c);
        h *= d * c;
        let o = -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0));
        d = 1.0 / fix(1.0 + o * d);
        c = fix(1.0 + o / c);
        h *= d * c;
        if (d * c - 1.0).abs() < 1e-15 {
            break;
        }
    }
    front * h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free(start: f64) -> Param {
        Param {
            start,
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
            log: false,
            scale: 1e-4,
        }
    }

    #[test]
    fn student_quantiles() {
        // Con un grado de libertad es la de Cauchy; con dos hay forma cerrada.
        assert!((student(0.975, 1.0) - (0.475 * std::f64::consts::PI).tan()).abs() < 1e-8);
        let q = 0.95f64;
        assert!((student(0.975, 2.0) - (2.0 * q * q / (1.0 - q * q)).sqrt()).abs() < 1e-8);
        assert!((student(0.975, 1e6) - 1.95996).abs() < 1e-4);
    }

    /// NIST StRD, Misra1a: y = b1 (1 − e^(−b2 x)), valores certificados en
    /// <https://www.itl.nist.gov/div898/strd/nls/data/LINKS/DATA/Misra1a.dat>.
    #[test]
    fn misra1a_certified_values() {
        let x = [
            77.6, 114.9, 141.1, 190.8, 239.9, 289.0, 332.8, 378.4, 434.8, 477.3, 536.8, 593.1,
            689.1, 760.0,
        ];
        let y = [
            10.07, 14.73, 17.94, 23.93, 29.61, 35.18, 40.02, 44.82, 50.76, 55.05, 61.01, 66.40,
            75.47, 81.78,
        ];
        let mut f = |p: &[f64]| {
            let g = |x: f64| p[0] * (1.0 - (-p[1] * x).exp());
            Some(x.iter().zip(y).map(|(x, y)| y - g(*x)).collect())
        };
        let r = fit(&[free(500.0), free(1e-4)], &mut f, &|| false).unwrap();
        assert!(r.converged);
        let near = |a: f64, b: f64| (a / b - 1.0).abs() < 1e-6;
        assert!(
            near(r.values[0], 2.3894212918e2) && near(r.values[1], 5.5015643181e-4),
            "{:?}",
            r.values
        );
        assert!(
            near(r.errors[0], 2.7070075241) && near(r.errors[1], 7.2668688436e-6),
            "{:?}",
            r.errors
        );
        assert!(near(r.sse, 1.2455138894e-1));
        assert!(r.correlation[0][1] < -0.95);
    }

    #[test]
    fn unidentifiable_and_limits() {
        let x: Vec<f64> = (0..10).map(f64::from).collect();
        // Solo se determina la suma.
        let mut f = |p: &[f64]| Some(x.iter().map(|x| 3.0 * x - (p[0] + p[1]) * x).collect());
        let r = fit(&[free(1.0), free(1.0)], &mut f, &|| false).unwrap();
        assert!(r.condition > 1e10);
        let mut f = |p: &[f64]| Some(x.iter().map(|x| 3.0 * x - p[0] * x).collect());
        let q = Param {
            max: 2.0,
            ..free(1.0)
        };
        let r = fit(&[q], &mut f, &|| false).unwrap();
        assert!(r.at_limit[0] && r.values[0] == 2.0);
        assert_eq!(
            fit(&[free(1.0)], &mut |_| Some(vec![1.0]), &|| false),
            Err(Failure::TooFewData)
        );
    }
}
