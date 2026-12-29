//! Diagramas de Pourbaix: especie o sólido predominante según el pH y el
//! potencial.
//!
//! Se resuelve el equilibrio en una malla gruesa, se subdividen solo las celdas
//! cuyas esquinas no coinciden y la frontera se afina por bisección.

use crate::{
    build::{Constant, Problem},
    diagram::{cancelled, component_of, Cancel},
    equilibrium::Solver,
    report::{coefficient, used, volts_per_pe, Checked, Watch},
    system::{Pe, Ph, System},
};
use labaxis_chem::Msg;
use labaxis_data::base;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pourbaix {
    /// Elemento que se representa, como `Fe`.
    pub element: String,
    pub ph: [f64; 2],
    /// Potencial frente al electrodo normal de hidrógeno, en V.
    pub eh: [f64; 2],
    /// Celdas por lado en el nivel más fino; potencia de dos.
    pub resolution: usize,
}

impl Default for Pourbaix {
    fn default() -> Pourbaix {
        Pourbaix {
            element: "Fe".into(),
            ph: [0.0, 14.0],
            eh: [-1.0, 1.5],
            resolution: 256,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Region {
    pub name: String,
    pub solid: bool,
    /// Punto interior para el rótulo (pH, V).
    pub at: [f64; 2],
    /// Fracción del área del diagrama.
    pub area: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Map {
    pub regions: Vec<Region>,
    /// Región de cada celda, por filas desde el potencial más bajo; 255 si no
    /// hay solución.
    #[serde(skip)]
    pub cells: Vec<u8>,
    pub side: usize,
    /// Fronteras como líneas quebradas de puntos (pH, V).
    pub boundaries: Vec<Vec<[f64; 2]>>,
    /// Límites de estabilidad del agua a 1 bar: oxígeno e hidrógeno.
    pub water: [[[f64; 2]; 2]; 2],
    pub constants: Vec<Constant>,
    /// Equilibrios resueltos.
    pub solved: usize,
}

const NONE: u8 = 255;
const COARSE: usize = 32;

struct Grid<'a> {
    p: &'a Problem,
    solver: Solver<'a>,
    /// Componente del elemento representado.
    target: usize,
    names: Vec<(String, bool)>,
    known: HashMap<(usize, usize), u8>,
    volts: f64,
    solved: usize,
    watch: Watch,
    constants: Vec<Constant>,
}

impl Grid<'_> {
    /// Predominante en un punto.
    fn label(&mut self, ph: f64, eh: f64) -> u8 {
        self.solved += 1;
        self.solver.set_ph(ph);
        self.solver.set_pe(eh / self.volts);
        let Ok(r) = self.solver.solve() else {
            return NONE;
        };
        let j = self.target;
        let p = self.p;
        self.watch.see(p, &r);
        // Si hay sólidos del elemento manda el más abundante; si no, la especie
        // disuelta que más elemento contiene.
        let solid = r
            .solids
            .iter()
            .map(|(k, q)| (*k, q * coefficient(&p.phases[*k].nu, j).abs()))
            .filter(|x| x.1 > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let (name, is_solid) = match solid {
            Some((k, _)) => (&p.phases[k].name, true),
            None => {
                let best = (0..p.species.len())
                    .map(|i| (i, r.c[i] * coefficient(&p.species[i].nu, j)))
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                match best {
                    Some((i, _)) => (&p.species[i].name, false),
                    None => return NONE,
                }
            }
        };
        let found = self
            .names
            .iter()
            .position(|n| n.0 == *name && n.1 == is_solid);
        found.unwrap_or_else(|| {
            for c in used(p, &r) {
                if !self
                    .constants
                    .iter()
                    .any(|x| x.name == c.name && x.kind == c.kind)
                {
                    self.constants.push(c);
                }
            }
            self.names.push((name.clone(), is_solid));
            self.names.len() - 1
        }) as u8
    }
}

pub fn compute(s: &System, d: &Pourbaix, cancel: Cancel) -> Checked<Map> {
    Checked::from_result(run(s, d, cancel))
}

fn run(s: &System, d: &Pourbaix, cancel: Cancel) -> Result<Checked<Map>, Msg> {
    let valid = |r: [f64; 2]| r[0].is_finite() && r[1].is_finite() && r[1] - r[0] > 1e-3;
    if !valid(d.ph) || !valid(d.eh) || d.ph[0] < -3.0 || d.ph[1] > 17.0 {
        return Err(Msg::new(
            "axes",
            "Los intervalos de pH o de potencial no son válidos.",
            "The pH or potential ranges are not valid.",
        ));
    }
    if d.element == "O" || d.element == "H" {
        return Err(Msg::new(
            "element",
            "El oxígeno y el hidrógeno son los del agua: sus límites ya se dibujan en cualquier diagrama. Elige otro elemento, como Fe, Mn, Cu o Cr.",
            "Oxygen and hydrogen belong to the water: their limits are drawn on every diagram. Choose another element, such as Fe, Mn, Cu or Cr.",
        ));
    }
    let states = base()
        .masters
        .iter()
        .filter(|m| m.element == d.element && !m.state.is_empty())
        .count();
    if states < 2 {
        return Err(Msg::new(
            "element",
            format!("{} no tiene varios estados de oxidación en la base. Elige otro elemento, como Fe, Mn, Cu o Cr.", d.element),
            format!("{} does not have several oxidation states in the database. Choose another element, such as Fe, Mn, Cu or Cr.", d.element),
        ));
    }
    let mut sys = s.clone();
    sys.ph = Ph::Fixed(7.0);
    sys.pe = Pe::Fixed(4.0);
    if !sys.coupled.contains(&d.element) {
        sys.coupled.push(d.element.clone());
    }
    let p = Problem::build(&sys)?;
    let master = base().masters.iter().find(|m| m.element == d.element);
    let target = master.and_then(|m| component_of(&p, &m.species));
    let target = target.filter(|j| p.totals[*j] > 0.0).ok_or_else(|| {
        Msg::new(
            "element",
            format!(
                "Añade {} al sistema, con su concentración total.",
                d.element
            ),
            format!(
                "Add {} to the system, with its total concentration.",
                d.element
            ),
        )
    })?;
    let volts = volts_per_pe(s.celsius);
    let side = d.resolution.clamp(64, 1024).next_power_of_two();
    let mut g = Grid {
        p: &p,
        solver: Solver::new(&p),
        target,
        names: Vec::new(),
        known: HashMap::new(),
        volts,
        solved: 0,
        watch: Watch::new(&p),
        constants: Vec::new(),
    };
    let at = |i: usize, k: usize| {
        [
            d.ph[0] + (d.ph[1] - d.ph[0]) * i as f64 / side as f64,
            d.eh[0] + (d.eh[1] - d.eh[0]) * k as f64 / side as f64,
        ]
    };
    let node = |g: &mut Grid, i: usize, k: usize| -> u8 {
        if let Some(l) = g.known.get(&(i, k)) {
            return *l;
        }
        let [x, y] = at(i, k);
        let l = g.label(x, y);
        g.known.insert((i, k), l);
        l
    };
    // Malla gruesa en zigzag, para que cada punto parta de su vecino.
    let step = side / COARSE;
    for a in 0..=COARSE {
        if cancel() {
            return Err(cancelled());
        }
        for b in 0..=COARSE {
            let b = if a % 2 == 0 { b } else { COARSE - b };
            node(&mut g, a * step, b * step);
        }
    }
    let mut cells = vec![NONE; side * side];
    let mut fine: Vec<(usize, usize)> = Vec::new();
    let mut stack: Vec<(usize, usize, usize)> = Vec::new();
    for a in 0..COARSE {
        for b in 0..COARSE {
            stack.push((a * step, b * step, step));
        }
    }
    let mut n = 0;
    while let Some((i, k, w)) = stack.pop() {
        n += 1;
        if n % 64 == 0 && cancel() {
            return Err(cancelled());
        }
        let corner = [
            node(&mut g, i, k),
            node(&mut g, i + w, k),
            node(&mut g, i + w, k + w),
            node(&mut g, i, k + w),
        ];
        let same = corner.iter().all(|c| *c == corner[0]);
        // En las celdas grandes también se mira el centro, por si hay una
        // región pequeña dentro.
        let uniform = same && (w < 4 || node(&mut g, i + w / 2, k + w / 2) == corner[0]);
        if uniform || w == 1 {
            for y in k..k + w {
                for x in i..i + w {
                    cells[y * side + x] = corner[0];
                }
            }
            if !uniform {
                fine.push((i, k));
            }
        } else {
            let h = w / 2;
            for (x, y) in [(i, k), (i + h, k), (i, k + h), (i + h, k + h)] {
                stack.push((x, y, h));
            }
        }
    }
    // Cortes de la frontera con los lados de las celdas más finas.
    let mut cuts: HashMap<(usize, usize, bool), [f64; 2]> = HashMap::new();
    let mut segments: Vec<[[f64; 2]; 2]> = Vec::new();
    fine.sort_unstable();
    for (n, (i, k)) in fine.iter().enumerate() {
        if n % 64 == 0 && cancel() {
            return Err(cancelled());
        }
        let (i, k) = (*i, *k);
        let mut points = Vec::new();
        for (a, b, key) in [
            ((i, k), (i + 1, k), (i, k, false)),
            ((i, k + 1), (i + 1, k + 1), (i, k + 1, false)),
            ((i, k), (i, k + 1), (i, k, true)),
            ((i + 1, k), (i + 1, k + 1), (i + 1, k, true)),
        ] {
            let (la, lb) = (node(&mut g, a.0, a.1), node(&mut g, b.0, b.1));
            if la == lb {
                continue;
            }
            let cut = match cuts.get(&key) {
                Some(c) => *c,
                None => {
                    let (mut u, mut v) = (at(a.0, a.1), at(b.0, b.1));
                    for _ in 0..7 {
                        let m = [0.5 * (u[0] + v[0]), 0.5 * (u[1] + v[1])];
                        if g.label(m[0], m[1]) == la {
                            u = m;
                        } else {
                            v = m;
                        }
                    }
                    let c = [0.5 * (u[0] + v[0]), 0.5 * (u[1] + v[1])];
                    cuts.insert(key, c);
                    c
                }
            };
            points.push(cut);
        }
        match points[..] {
            [a, b] => segments.push([a, b]),
            // Punto triple: los cortes se unen en su centro.
            [_, _, _] | [_, _, _, _] => {
                let n = points.len() as f64;
                let c = [
                    points.iter().map(|p| p[0]).sum::<f64>() / n,
                    points.iter().map(|p| p[1]).sum::<f64>() / n,
                ];
                segments.extend(points.iter().map(|p| [*p, c]));
            }
            _ => {}
        }
    }
    let width = [d.ph[1] - d.ph[0], d.eh[1] - d.eh[0]];
    let boundaries = simplify(join(segments), width, 0.25 / side as f64);
    let regions = regions(&g.names, &cells, side, d);
    // O2 + 4H+ + 4e- = 2H2O, con la constante de la base, y el potencial cero
    // por convenio de 2H+ + 2e- = H2.
    let o2 = base().phase("O2(g)").ok_or_else(cancelled)?;
    let k = crate::build::constant_at(o2, s.celsius);
    let line = |pe0: f64| [d.ph[0], d.ph[1]].map(|ph| [ph, (pe0 - ph) * volts]);
    let holes = cells.iter().filter(|c| **c == NONE).count();
    g.watch.ignore_water(&p);
    let mut warnings = g.watch.messages(&p);
    if holes == cells.len() {
        return Err(Msg::new(
            "no_solution",
            "Ningún punto del diagrama tiene solución. Prueba con concentraciones menores o con el modelo ideal.",
            "No point of the diagram has a solution. Try lower concentrations or the ideal model.",
        ));
    }
    if holes > 0 {
        let pct = 100.0 * holes as f64 / cells.len() as f64;
        warnings.push(Msg::new(
            "gaps",
            format!("El {pct:.1} % del diagrama no tiene solución y queda en blanco."),
            format!("{pct:.1}% of the diagram has no solution and is left blank."),
        ));
    }
    let notes = vec![Msg::new(
        "convention",
        "Se muestra el sólido del elemento si precipita y, si no, la especie disuelta que contiene más cantidad del elemento.",
        "The solid of the element is shown if it precipitates; otherwise, the dissolved species holding most of the element.",
    )];
    Ok(Checked::new(
        Map {
            regions,
            cells,
            side,
            boundaries,
            water: [line(k.abs() / 4.0), line(0.0)],
            constants: g.constants,
            solved: g.solved,
        },
        warnings,
        notes,
    ))
}

/// Rótulo de cada región: la celda más alejada de su borde.
fn regions(names: &[(String, bool)], cells: &[u8], side: usize, d: &Pourbaix) -> Vec<Region> {
    // Distancia al borde, en dos pasadas.
    let n = side as i32;
    let mut dist = vec![0i32; cells.len()];
    let get = |x: i32, y: i32| (0..n).contains(&x) && (0..n).contains(&y);
    let index = |x: i32, y: i32| (y * n + x) as usize;
    for pass in [1, -1] {
        for a in 0..n {
            for b in 0..n {
                let (x, y) = if pass == 1 {
                    (b, a)
                } else {
                    (n - 1 - b, n - 1 - a)
                };
                let me = index(x, y);
                let mut best = if pass == 1 { n } else { dist[me] };
                for (dx, dy) in [(-pass, 0), (0, -pass), (-pass, -pass), (pass, -pass)] {
                    let (u, v) = (x + dx, y + dy);
                    let near = if get(u, v) && cells[index(u, v)] == cells[me] {
                        dist[index(u, v)]
                    } else {
                        0
                    };
                    best = best.min(near + 1);
                }
                dist[me] = best;
            }
        }
    }
    names
        .iter()
        .enumerate()
        .map(|(l, (name, solid))| {
            let mut area = 0;
            let mut best = (0, 0);
            for (i, c) in cells.iter().enumerate() {
                if usize::from(*c) == l {
                    area += 1;
                    if dist[i] > best.0 {
                        best = (dist[i], i);
                    }
                }
            }
            let (x, y) = (best.1 % side, best.1 / side);
            let f = |v: usize, r: [f64; 2]| r[0] + (r[1] - r[0]) * (v as f64 + 0.5) / side as f64;
            Region {
                name: name.clone(),
                solid: *solid,
                at: [f(x, d.ph), f(y, d.eh)],
                area: f64::from(area) / cells.len() as f64,
            }
        })
        .collect()
}

/// Une los segmentos que comparten extremos.
fn join(segments: Vec<[[f64; 2]; 2]>) -> Vec<Vec<[f64; 2]>> {
    let key = |p: &[f64; 2]| (p[0].to_bits(), p[1].to_bits());
    let mut ends: HashMap<(u64, u64), Vec<usize>> = HashMap::new();
    for (i, s) in segments.iter().enumerate() {
        for p in s {
            ends.entry(key(p)).or_default().push(i);
        }
    }
    let mut used = vec![false; segments.len()];
    let mut out = Vec::new();
    // Primero desde los nudos y los extremos; después, los contornos cerrados.
    let mut order: Vec<usize> = (0..segments.len()).collect();
    order.sort_by_key(|i| segments[*i].iter().all(|p| ends[&key(p)].len() == 2));
    for i in order {
        if used[i] {
            continue;
        }
        used[i] = true;
        let [mut a, mut b] = segments[i];
        if ends[&key(&a)].len() == 2 && ends[&key(&b)].len() != 2 {
            (a, b) = (b, a);
        }
        let mut line = vec![a, b];
        loop {
            let tip = line[line.len() - 1];
            let next = &ends[&key(&tip)];
            if next.len() != 2 {
                break;
            }
            let Some(j) = next.iter().copied().find(|j| !used[*j]) else {
                break;
            };
            used[j] = true;
            let [u, v] = segments[j];
            line.push(if key(&u) == key(&tip) { v } else { u });
        }
        out.push(line);
    }
    out
}

/// Quita los puntos que no cambian la línea más de `tol` del ancho.
fn simplify(lines: Vec<Vec<[f64; 2]>>, width: [f64; 2], tol: f64) -> Vec<Vec<[f64; 2]>> {
    fn keep(l: &[[f64; 2]], w: [f64; 2], tol: f64, out: &mut Vec<[f64; 2]>) {
        let (a, b) = (l[0], l[l.len() - 1]);
        let (dx, dy) = ((b[0] - a[0]) / w[0], (b[1] - a[1]) / w[1]);
        let len = dx.hypot(dy);
        let far = (1..l.len().saturating_sub(1))
            .map(|i| {
                let (x, y) = ((l[i][0] - a[0]) / w[0], (l[i][1] - a[1]) / w[1]);
                let d = if len > 0.0 {
                    (x * dy - y * dx).abs() / len
                } else {
                    x.hypot(y)
                };
                (i, d)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match far {
            Some((i, d)) if d > tol => {
                keep(&l[..=i], w, tol, out);
                keep(&l[i..], w, tol, out);
            }
            _ => out.push(b),
        }
    }
    lines
        .iter()
        .map(|l| {
            let mut out = vec![l[0]];
            keep(l, width, tol, &mut out);
            out
        })
        .collect()
}

/// Potencial normal, en V, de un par con `n` electrones y log K dado.
pub fn standard_potential(log_k: f64, n: f64, celsius: f64) -> f64 {
    log_k * volts_per_pe(celsius) / n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{activity::Activity, system::Solids};

    fn iron(solids: Solids) -> System {
        System {
            activity: Activity::Ideal,
            solids,
            ..System::with(&[("Fe+2", 1e-6)])
        }
    }

    #[test]
    fn iron_without_solids_has_the_couple_at_its_potential() {
        let s = iron(Solids::None);
        let r = compute(
            &s,
            &Pourbaix {
                resolution: 128,
                ..Default::default()
            },
            &|| false,
        );
        let m = r.value.unwrap();
        // A pH bajo la frontera Fe2+/Fe3+ es horizontal, a E°.
        let e0 = standard_potential(base().species("Fe+2").unwrap().log_k, 1.0, 25.0);
        let near = m
            .boundaries
            .iter()
            .flatten()
            .filter(|p| p[0] < 0.5 && p[1] > 0.0);
        let y: Vec<f64> = near.map(|p| p[1]).collect();
        assert!(
            !y.is_empty() && y.iter().all(|v| (v - e0).abs() < 0.002),
            "{y:?} {e0}"
        );
        let area: f64 = m.regions.iter().map(|r| r.area).sum();
        assert!((area - 1.0).abs() < 1e-12);
        assert!((m.water[0][0][1] - 1.229).abs() < 0.001, "{:?}", m.water);
        assert_eq!(m.water[1][0][1], 0.0);
    }

    #[test]
    fn iron_with_solids() {
        let s = iron(Solids::List(vec!["Ferrihydrite".into(), "Fe(OH)2".into()]));
        let r = compute(&s, &Pourbaix::default(), &|| false);
        // La hematites y la goethita son más estables que lo que se permite.
        let codes: Vec<&str> = r.warnings.iter().map(|m| m.code.as_str()).collect();
        assert_eq!(codes, ["oversaturated"]);
        let m = r.value.unwrap();
        for n in ["Fe+2", "Fe+3", "Ferrihydrite"] {
            assert!(m.regions.iter().any(|r| r.name == n), "{n}");
        }
        // El refinado evita la mayor parte de los puntos de la malla completa.
        assert!(m.solved < 256 * 256 / 3, "{}", m.solved);
        assert!(m.boundaries.iter().map(Vec::len).sum::<usize>() < 2000);
    }

    #[test]
    fn explains_what_is_missing() {
        let r = compute(
            &System::with(&[("NaCl", 0.1)]),
            &Pourbaix::default(),
            &|| false,
        );
        assert_eq!(r.warnings[0].code, "element");
        let d = Pourbaix {
            element: "Na".into(),
            ..Default::default()
        };
        assert_eq!(
            compute(&System::default(), &d, &|| false).warnings[0].code,
            "element"
        );
        assert_eq!(
            compute(&iron(Solids::None), &Pourbaix::default(), &|| true).warnings[0].code,
            "cancelled"
        );
    }
}
