//! Lectura de datos medidos en CSV.

use crate::document::MAX_DATA;
use labaxis_chem::{num, Msg};
use labaxis_solve::fitting::{Experiment, Observed};
use std::collections::HashMap;

/// Tabla leída de un CSV, con sus celdas en texto.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

fn bad(es: impl Into<String>, en: impl Into<String>) -> Msg {
    Msg::new("csv", es, en)
}

/// Separa un CSV. Admite coma, punto y coma o tabulador y, si no es la coma la
/// que separa, también la coma decimal.
pub fn parse(text: &str) -> Result<Sheet, Msg> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let sep = ['\t', ';', ',']
        .into_iter()
        .find(|c| first.contains(*c))
        .unwrap_or(',');
    let mut rows = split(text, sep);
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    if sep != ',' {
        for c in rows.iter_mut().flatten() {
            let t = c.trim().replace(',', ".");
            if c.contains(',') && t.parse::<f64>().is_ok() {
                *c = t;
            }
        }
    }
    let Some(top) = rows.first() else {
        return Err(bad(
            "El archivo no contiene datos.",
            "The file contains no data.",
        ));
    };
    let width = top.len();
    if let Some(i) = rows.iter().position(|r| r.len() != width) {
        return Err(bad(
            format!(
                "La fila {} tiene {} columnas y la primera, {width}.",
                i + 1,
                rows[i].len()
            ),
            format!(
                "Row {} has {} columns and the first one has {width}.",
                i + 1,
                rows[i].len()
            ),
        ));
    }
    let named = top
        .iter()
        .any(|c| !c.trim().is_empty() && value(c).is_none());
    let header = if named {
        rows.remove(0).iter().map(|c| c.trim().to_owned()).collect()
    } else {
        (1..=width).map(|i| format!("col{i}")).collect()
    };
    if rows.is_empty() {
        return Err(bad(
            "El archivo solo tiene la cabecera.",
            "The file only has a header.",
        ));
    }
    Ok(Sheet { header, rows })
}

fn split(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                cell.push('"');
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// `1,200` puede ser 1,2 o mil doscientos: no se adivina.
fn ambiguous(s: &str) -> bool {
    s.rsplit_once(',').is_some_and(|(a, b)| {
        !s.contains('.')
            && b.len() == 3
            && b.bytes().all(|x| x.is_ascii_digit())
            && !a.trim_start_matches(['-', '+', '0']).is_empty()
    })
}

fn value(s: &str) -> Option<f64> {
    num::parse(s.trim()).filter(|_| !ambiguous(s.trim()))
}

impl Sheet {
    /// Números de una columna; las celdas vacías quedan como `None`.
    fn numbers(&self, j: usize) -> Result<Vec<Option<f64>>, Msg> {
        self.rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let t = r[j].trim();
                if t.is_empty() {
                    return Ok(None);
                }
                if ambiguous(t) {
                    return Err(bad(
                        format!("«{t}» puede llevar una coma decimal o de millares. Escríbelo con punto decimal y sin separador de millares."),
                        format!("The comma in \"{t}\" may be decimal or a thousands separator. Write it with a decimal point and no thousands separator."),
                    ));
                }
                value(t).map(Some).ok_or_else(|| {
                    bad(
                        format!(
                            "«{t}» no es un número (columna «{}», dato {}).",
                            self.header[j],
                            i + 1
                        ),
                        format!(
                            "\"{t}\" is not a number (column \"{}\", row {}).",
                            self.header[j],
                            i + 1
                        ),
                    )
                })
            })
            .collect()
    }
}

/// Dos columnas de números, sin las filas incompletas.
pub fn pairs(text: &str) -> Result<Vec<[f64; 2]>, Msg> {
    let s = parse(text)?;
    if s.header.len() < 2 {
        return Err(bad("Hacen falta dos columnas.", "Two columns are needed."));
    }
    let (a, b) = (s.numbers(0)?, s.numbers(1)?);
    let v: Vec<[f64; 2]> = a
        .into_iter()
        .zip(b)
        .filter_map(|(a, b)| Some([a?, b?]))
        .collect();
    if v.is_empty() {
        return Err(bad(
            "No hay ninguna fila completa.",
            "There is no complete row.",
        ));
    }
    Ok(v)
}

/// Volúmenes y señal de una valoración, ordenados por volumen.
pub fn titration(text: &str) -> Result<(Vec<f64>, Vec<f64>), Msg> {
    let mut v = pairs(text)?;
    v.sort_by(|a, b| a[0].total_cmp(&b[0]));
    Ok(v.into_iter().map(|p| (p[0], p[1])).unzip())
}

/// Nombre de una cabecera y su unidad: `tiempo_min`, `T (K)`.
fn unit_of<'a>(h: &'a str, names: &[&str]) -> Option<&'a str> {
    let named = |n: &&str| {
        let rest = h.strip_prefix(*n)?;
        let edge = rest.is_empty() || rest.starts_with(['_', ' ', '(', '[', '/', ',']);
        edge.then(|| rest.trim_matches(|c: char| "_ ()[]/,°".contains(c)))
    };
    names.iter().find_map(named)
}

/// Segundos de cada unidad de tiempo.
fn seconds(unit: &str) -> Option<f64> {
    Some(match unit {
        "" | "s" | "seg" | "sec" | "segundos" | "seconds" => 1.0,
        "ms" => 1e-3,
        "min" | "minutos" | "minutes" => 60.0,
        "h" | "hr" | "horas" | "hours" => 3600.0,
        "d" | "dias" | "days" => 86_400.0,
        _ => return None,
    })
}

/// Experimentos cinéticos en formato ancho (`tiempo, A, B…`) o largo
/// (`tiempo, especie, concentración`), con una columna opcional de experimento
/// y otra de temperatura. El tiempo sale en segundos y la temperatura en °C.
pub fn kinetics(text: &str) -> Result<Vec<Experiment>, Msg> {
    let s = parse(text)?;
    let heads: Vec<String> = s.header.iter().map(|h| labaxis_data::fold(h)).collect();
    let find = |names: &[&str]| heads.iter().position(|h| unit_of(h, names).is_some());
    let run = find(&["experimento", "experiment", "ensayo", "run"]);
    // `T` es la temperatura si hay otra columna que pueda ser el tiempo.
    let degrees = |u: &str| matches!(u, "c" | "k" | "celsius" | "kelvin");
    let warm = &["temperatura", "temperature", "temp", "celsius", "kelvin"];
    let lone = || {
        let t = s.header.iter().position(|h| h.trim() == "T")?;
        let mut others = heads.iter().enumerate().filter(|x| x.0 != t);
        others
            .any(|(_, h)| unit_of(h, &["tiempo", "time", "t"]).is_some_and(|u| !degrees(u)))
            .then_some(t)
    };
    let temp = find(warm)
        .or_else(|| {
            let t = |h: &String| unit_of(h, &["t"]).is_some_and(degrees);
            heads.iter().position(t)
        })
        .or_else(lone);
    let clock = &["tiempo", "time", "t"];
    let time = (0..heads.len())
        .find(|j| Some(*j) != temp && unit_of(&heads[*j], clock).is_some())
        .or_else(|| (0..heads.len()).find(|j| ![temp, run].contains(&Some(*j))))
        .unwrap_or(0);
    let unit = unit_of(&heads[time], clock).unwrap_or("");
    let scale = seconds(unit).ok_or_else(|| {
        bad(
            format!(
                "No se reconoce la unidad de tiempo de «{}». Usa s, min, h o d.",
                s.header[time]
            ),
            format!(
                "The time unit of \"{}\" is not known. Use s, min, h or d.",
                s.header[time]
            ),
        )
    })?;
    let kelvin = temp.is_some_and(|j| {
        let h = &heads[j];
        h.starts_with("kelvin")
            || unit_of(h, &["temperatura", "temperature", "temp", "t"])
                .is_some_and(|u| matches!(u, "k" | "kelvin"))
    });
    let species = find(&["especie", "species"]);
    let rest: Vec<usize> = (0..s.header.len())
        .filter(|j| ![run, temp, Some(time), species].contains(&Some(*j)))
        .collect();
    if rest.is_empty() {
        return Err(bad(
            "Hace falta una columna de tiempo y al menos una de concentraciones.",
            "A time column and at least one concentration column are needed.",
        ));
    }
    if species.is_some() && rest.len() > 1 {
        let list: Vec<&str> = rest.iter().map(|j| s.header[*j].as_str()).collect();
        let list = list.join(", ");
        return Err(bad(
            format!("Con una columna de especie solo puede haber una de valores, y hay varias: {list}. Quita las que sobren."),
            format!("With a species column there can be only one column of values, and there are several: {list}. Remove the extra ones."),
        ));
    }
    let many = || {
        bad(
            format!("Hay más de {MAX_DATA} datos, el máximo que admite un proyecto."),
            format!("There are more than {MAX_DATA} values, the most a project takes."),
        )
    };
    // Antes de recorrerlos: el trabajo crece con el cuadrado de las filas.
    if s.rows.len() * rest.len() > MAX_DATA {
        return Err(many());
    }
    let times = s.numbers(time)?;
    let degrees = temp.map(|j| s.numbers(j)).transpose()?;
    let columns: Vec<Vec<Option<f64>>> = rest
        .iter()
        .map(|j| s.numbers(*j))
        .collect::<Result<_, _>>()?;
    let mut out: Vec<Experiment> = Vec::new();
    let mut keys: Vec<(String, Option<f64>)> = Vec::new();
    // Filas de cada experimento que hay en cada instante.
    let mut at_time: HashMap<(usize, u64), Vec<usize>> = HashMap::new();
    for (i, t) in times.iter().enumerate() {
        let Some(t) = t.map(|t| t * scale) else {
            if columns.iter().all(|c| c[i].is_none()) {
                continue;
            }
            return Err(bad(
                format!("Al dato {} le falta el tiempo.", i + 1),
                format!("Row {} has no time.", i + 1),
            ));
        };
        let celsius = degrees.as_ref().and_then(|k| k[i]).map(|x| {
            if kelvin {
                ((x - 273.15) * 1e6).round() / 1e6
            } else {
                x
            }
        });
        // El mismo ensayo a otra temperatura es otro experimento.
        let label = run.map_or("", |j| s.rows[i][j].trim());
        let same = |e: &(String, Option<f64>)| e.0 == label && e.1 == celsius;
        let k = keys.iter().position(same).unwrap_or_else(|| {
            keys.push((label.to_owned(), celsius));
            out.push(Experiment {
                celsius,
                ..Default::default()
            });
            out.len() - 1
        });
        let e = &mut out[k];
        // Serie y valor de cada celda de la fila.
        let mut cells = Vec::new();
        for (c, j) in columns.iter().zip(&rest) {
            let n = match species {
                Some(k) => s.rows[i][k].trim(),
                None => s.header[*j].as_str(),
            };
            let len = e.t.len();
            let at = e.series.iter().position(|s| s.species == n);
            cells.push((
                at.unwrap_or_else(|| {
                    e.series.push(Observed {
                        species: n.to_owned(),
                        y: vec![None; len],
                    });
                    e.series.len() - 1
                }),
                c[i],
            ));
        }
        // Una réplica en el mismo instante es otra medida, no la sustituye.
        let free = |row: &usize| {
            cells
                .iter()
                .all(|(q, v)| v.is_none() || e.series[*q].y[*row].is_none())
        };
        // El 0 y el −0 son el mismo instante.
        let rows = at_time.entry((k, (t + 0.0).to_bits())).or_default();
        let row = rows.iter().copied().find(free).unwrap_or_else(|| {
            rows.push(e.t.len());
            e.t.push(t);
            e.series.iter_mut().for_each(|s| s.y.push(None));
            e.t.len() - 1
        });
        for (q, v) in cells {
            if v.is_some() {
                e.series[q].y[row] = v;
            }
        }
        if e.t.len() * e.series.len() > MAX_DATA {
            return Err(many());
        }
    }
    // Nombres: el del ensayo, con la temperatura si hace falta para distinguirlos.
    for (i, e) in out.iter_mut().enumerate() {
        let (label, c) = &keys[i];
        let twin = keys.iter().filter(|k| k.0 == *label).count() > 1;
        let degrees = c.map(|c| format!("{} °C", num::exact(c)));
        e.name = match (label.is_empty(), degrees) {
            (true, Some(d)) => d,
            (false, Some(d)) if twin => format!("{label} · {d}"),
            (false, _) => label.clone(),
            (true, None) => String::new(),
        };
    }
    if out.iter().all(|e| e.t.is_empty()) {
        return Err(bad(
            "No hay ninguna fila con tiempo.",
            "There is no row with a time.",
        ));
    }
    let many = out.len() > 1;
    for (i, e) in out.iter_mut().enumerate() {
        if e.name.is_empty() {
            e.name = if many {
                format!("{}", i + 1)
            } else {
                "1".into()
            };
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titration_with_any_separator() {
        let want = (vec![0.0, 1.5, 3.0], vec![2.88, 3.9, 4.2]);
        for t in [
            "V,pH\n0,2.88\n3,4.2\n1.5,3.9\n",
            "V;pH\r\n0;2,88\r\n1,5;3,9\r\n3;4,2",
            "\u{feff}0\t2.88\n1.5\t3.9\n\n3\t4.2\n",
        ] {
            assert_eq!(titration(t).unwrap(), want, "{t}");
        }
        assert!(titration("a,b\n1,x\n").unwrap_err().es.contains("«x»"));
        assert!(titration("1,2\n1\n").is_err() && titration("").is_err());
    }

    #[test]
    fn kinetics_wide_and_long() {
        let wide = kinetics("tiempo_s,A,B\n0,1,0\n10,0.5,\n20,0.2,0.8\n").unwrap();
        assert_eq!(wide.len(), 1);
        assert_eq!(wide[0].series[1].y, vec![Some(0.0), None, Some(0.8)]);
        let long = kinetics(
            "time_s,species,concentration_mol_L\n0,A,1\n0,B,0\n10,A,0.5\n20,A,0.2\n20,B,0.8\n",
        )
        .unwrap();
        assert_eq!(long[0].series, wide[0].series);
        let runs = kinetics("temperature,t,A\n25,0,1\n25,5,0.5\n35,0,1\n35,5,0.2\n").unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(
            (runs[1].name.as_str(), runs[1].celsius),
            ("35 °C", Some(35.0))
        );
        assert_eq!(runs[1].t, vec![0.0, 5.0]);
    }

    #[test]
    fn too_many_values_are_refused_at_once() {
        let long = |n: usize| "t,A\n".to_owned() + &"0,1\n".repeat(n);
        assert!(kinetics(&long(400_000)).unwrap_err().en.contains("20000"));
        // Un instante y una especie nuevos en cada fila.
        let mut t = "t,especie,c\n".to_owned();
        (0..5000).for_each(|i| t += &format!("{i},S{i},1\n"));
        assert!(kinetics(&t).unwrap_err().en.contains("20000"));
    }

    #[test]
    fn nothing_is_lost_or_guessed() {
        let one = |t: &str| kinetics(t).unwrap().remove(0);
        // Réplicas en el mismo instante, en ancho y en largo.
        let e = one("tiempo_s,A\n0,1.00\n0,0.90\n10,0.50\n10,0.60\n");
        assert_eq!(e.t, [0.0, 0.0, 10.0, 10.0]);
        assert_eq!(e.series[0].y.iter().flatten().count(), 4);
        let e = one("t,especie,c\n0,A,1\n0,A,0.9\n0,B,0\n0,B,0.1\n");
        assert_eq!((e.t.len(), e.series.len()), (2, 2));
        assert!(e.series.iter().all(|s| s.y.iter().all(Option::is_some)));
        // Una columna de errores no es una concentración.
        assert!(kinetics("tiempo,especie,c,error\n0,A,1,0.01\n").is_err());
        // El mismo ensayo a dos temperaturas.
        let v = kinetics("ensayo,temperatura,t,A\n1,25,0,1\n1,35,0,1\n1,35,5,0.2\n").unwrap();
        assert_eq!((v.len(), v[1].t.len(), v[1].celsius), (2, 2, Some(35.0)));
        assert_eq!(v[1].name, "1 · 35 °C");
        // La temperatura no es el tiempo, y las unidades cuentan.
        for h in ["T_C,t_s,A", "T,t,A", "T (°C),t (s),A", "temp,time,A"] {
            let e = one(&format!("{h}\n25,0,1\n25,60,0.5\n"));
            assert_eq!((e.celsius, &e.t[..]), (Some(25.0), &[0.0, 60.0][..]), "{h}");
            assert_eq!(e.series.len(), 1);
        }
        assert_eq!(one("T_K,t_min,A\n298.15,2,1\n").celsius, Some(25.0));
        for (h, want) in [
            ("tiempo_min", 120.0),
            ("tiempo (min)", 120.0),
            ("t_h", 7200.0),
            ("t", 2.0),
        ] {
            assert_eq!(one(&format!("{h},A\n2,1\n")).t, [want], "{h}");
        }
        assert!(kinetics("tiempo_lustros,A\n2,1\n").is_err());
        assert!(kinetics("t,A\n0,1\n,0.5\n").is_err());
        // Millares.
        assert!(pairs("V,y\n\"1,200\",5\n").is_err());
        assert_eq!(pairs("V,y\n\"0,125\",5\n").unwrap(), [[0.125, 5.0]]);
        assert_eq!(pairs("V;y\n1,200;5\n").unwrap(), [[1.2, 5.0]]);
    }

    #[test]
    fn reads_its_own_export() {
        use crate::{examples, jobs::run_all, table::tables, Lang};
        let d = examples::find("consecutive").unwrap().build(Lang::Es);
        let r = run_all(&d, d.module, &|| false);
        let t = &tables(&d, &r, Lang::Es)[0];
        let e = kinetics(&t.csv()).unwrap();
        assert_eq!(e[0].series.len(), 3);
        assert_eq!(e[0].t.len(), t.rows.len());
    }
}
