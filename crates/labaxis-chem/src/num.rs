//! Escritura y lectura de números.

/// Número con `n` cifras significativas; muy grande o muy pequeño, en notación
/// científica.
pub fn sig(x: f64, n: usize) -> String {
    if x == 0.0 {
        return "0".into();
    }
    if !x.is_finite() {
        return if x.is_nan() {
            "—".into()
        } else if x > 0.0 {
            "∞".into()
        } else {
            "−∞".into()
        };
    }
    let n = n.max(1);
    // El exponente se toma del número ya redondeado: 9.996 con tres cifras es 10.0.
    let s = format!("{:.*e}", n - 1, x);
    let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
    let e: i32 = e.parse().unwrap_or(0);
    if (-4..6).contains(&e) {
        let d = (n as i32 - 1 - e).max(0) as usize;
        format!("{x:.d$}")
    } else {
        format!("{m}e{e}")
    }
}

/// Decimales fijos, sin `-0`.
pub fn fixed(x: f64, d: usize) -> String {
    if !x.is_finite() {
        return sig(x, 1);
    }
    let s = format!("{x:.d$}");
    if s.starts_with('-') && s.bytes().all(|b| matches!(b, b'-' | b'0' | b'.')) {
        s[1..].to_owned()
    } else {
        s
    }
}

/// Representación más corta que se vuelve a leer igual, para archivos de datos.
pub fn exact(x: f64) -> String {
    if x != 0.0 && !(1e-4..1e15).contains(&x.abs()) {
        format!("{x:e}")
    } else {
        format!("{x}")
    }
}

/// Lee un número con punto o coma decimal y signo tipográfico.
pub fn parse(s: &str) -> Option<f64> {
    let s = s.trim().replace('\u{2212}', "-");
    let s = if s.contains(',') && !s.contains('.') && s.matches(',').count() == 1 {
        s.replace(',', ".")
    } else {
        s
    };
    s.parse().ok().filter(|x: &f64| x.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_numbers() {
        assert_eq!(sig(9.996, 3), "10.0");
        assert_eq!(sig(0.012345, 3), "0.0123");
        assert_eq!(sig(1.5e-9, 3), "1.50e-9");
        assert_eq!(sig(249.677, 5), "249.68");
        assert_eq!(fixed(-0.0004, 2), "0.00");
        assert_eq!(fixed(-1.26, 1), "-1.3");
        assert_eq!(parse("1,5"), Some(1.5));
        assert_eq!(parse("−2.5e-3"), Some(-0.0025));
        assert_eq!(parse("1,000.5"), None);
        for x in [1.0, 0.1 + 0.2, 1e-30, 6.02e23, -3.5e-7] {
            assert_eq!(parse(&exact(x)), Some(x));
        }
    }
}
