//! Factorización LU con pivote parcial, real y compleja, para matrices de unas
//! decenas de filas.

/// Número que admite la factorización.
pub trait Scalar: Copy {
    const ZERO: Self;
    fn mul(self, o: Self) -> Self;
    fn sub(self, o: Self) -> Self;
    fn div(self, o: Self) -> Self;
    fn size(self) -> f64;
}

impl Scalar for f64 {
    const ZERO: f64 = 0.0;
    fn mul(self, o: f64) -> f64 {
        self * o
    }
    fn sub(self, o: f64) -> f64 {
        self - o
    }
    fn div(self, o: f64) -> f64 {
        self / o
    }
    fn size(self) -> f64 {
        self.abs()
    }
}

/// Complejo con parte real e imaginaria.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex(pub f64, pub f64);

impl Scalar for Complex {
    const ZERO: Complex = Complex(0.0, 0.0);
    fn mul(self, o: Complex) -> Complex {
        Complex(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn sub(self, o: Complex) -> Complex {
        Complex(self.0 - o.0, self.1 - o.1)
    }
    fn div(self, o: Complex) -> Complex {
        let m = o.0 * o.0 + o.1 * o.1;
        Complex(
            (self.0 * o.0 + self.1 * o.1) / m,
            (self.1 * o.0 - self.0 * o.1) / m,
        )
    }
    fn size(self) -> f64 {
        self.0.abs() + self.1.abs()
    }
}

/// Matriz cuadrada por filas y su factorización en el mismo sitio.
#[derive(Clone, Debug)]
pub struct Lu<T> {
    n: usize,
    a: Vec<T>,
    p: Vec<usize>,
}

impl<T: Scalar> Default for Lu<T> {
    fn default() -> Lu<T> {
        Lu {
            n: 0,
            a: Vec::new(),
            p: Vec::new(),
        }
    }
}

impl<T: Scalar> Lu<T> {
    /// Factoriza; `false` si un pivote es menor que `tiny` veces el mayor
    /// elemento de su columna original.
    pub fn factor(&mut self, n: usize, a: impl Fn(usize, usize) -> T, tiny: f64) -> bool {
        self.n = n;
        self.a.clear();
        self.a.extend((0..n * n).map(|k| a(k / n, k % n)));
        self.p.clear();
        let m = &mut self.a;
        for c in 0..n {
            let mut scale = 0.0f64;
            let mut best = c;
            for r in 0..n {
                scale = scale.max(a(r, c).size());
            }
            for r in c..n {
                if m[r * n + c].size() > m[best * n + c].size() {
                    best = r;
                }
            }
            if !(m[best * n + c].size() > tiny * scale) {
                return false;
            }
            self.p.push(best);
            if best != c {
                for k in 0..n {
                    m.swap(c * n + k, best * n + k);
                }
            }
            for r in c + 1..n {
                let f = m[r * n + c].div(m[c * n + c]);
                m[r * n + c] = f;
                if f.size() != 0.0 {
                    for k in c + 1..n {
                        m[r * n + k] = m[r * n + k].sub(f.mul(m[c * n + k]));
                    }
                }
            }
        }
        true
    }

    pub fn solve(&self, x: &mut [T]) {
        let n = self.n;
        for c in 0..n {
            x.swap(c, self.p[c]);
        }
        for r in 1..n {
            for k in 0..r {
                x[r] = x[r].sub(self.a[r * n + k].mul(x[k]));
            }
        }
        for r in (0..n).rev() {
            for k in r + 1..n {
                x[r] = x[r].sub(self.a[r * n + k].mul(x[k]));
            }
            x[r] = x[r].div(self.a[r * n + r]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solves_real_and_complex_systems() {
        let a = [[0.0, 2.0, 1.0], [1.0, 1.0, 0.0], [3.0, 0.0, 4.0]];
        let mut lu = Lu::default();
        assert!(lu.factor(3, |i, j| a[i][j], 1e-14));
        let mut x = [5.0, 3.0, 11.0];
        lu.solve(&mut x);
        for (i, b) in [5.0, 3.0, 11.0].iter().enumerate() {
            let r: f64 = (0..3).map(|j| a[i][j] * x[j]).sum();
            assert!((r - b).abs() < 1e-14);
        }
        let mut z: Lu<Complex> = Lu::default();
        let m = |i: usize, j: usize| Complex(a[i][j], if i == j { 1.0 } else { 0.0 });
        assert!(z.factor(3, m, 1e-14));
        let mut x = [Complex(1.0, 0.0), Complex(0.0, 1.0), Complex(2.0, -1.0)];
        let b = x;
        z.solve(&mut x);
        for i in 0..3 {
            let r = (0..3).fold(b[i], |r, j| r.sub(m(i, j).mul(x[j])));
            assert!(r.size() < 1e-14);
        }
        assert!(!lu.factor(2, |_, _| 1.0, 1e-14));
    }
}
