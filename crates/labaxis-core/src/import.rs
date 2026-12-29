//! Lectura de datos medidos en CSV.

use labaxis_chem::{num, Msg};
use labaxis_solve::fitting::{Experiment, Observed};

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

fn value(s: &str) -> Option<f64> {
    num::parse(s.trim()).filter(|x| x.is_finite())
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

    fn text_column(&self, j: usize) -> bool {
        self.rows
            .iter()
            .any(|r| !r[j].trim().is_empty() && value(&r[j]).is_none())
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

/// Experimentos cinéticos en formato ancho (`tiempo, A, B…`) o largo
/// (`tiempo, especie, concentración`), con una columna opcional de experimento
/// y otra de temperatura.
pub fn kinetics(text: &str) -> Result<Vec<Experiment>, Msg> {
    let s = parse(text)?;
    let find = |names: &[&str]| {
        s.header.iter().position(|h| {
            let h = labaxis_data::fold(h);
            names.iter().any(|n| {
                h == *n || h.starts_with(&format!("{n}_")) || h.starts_with(&format!("{n} "))
            })
        })
    };
    let run = find(&["experimento", "experiment", "ensayo", "run"]);
    let temp = find(&["temperatura", "temperature", "t_c", "celsius"]);
    let time = find(&["tiempo", "time", "t", "t_s"])
        .filter(|t| Some(*t) != temp)
        .unwrap_or(0);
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
    if let Some(j) = rest.iter().find(|j| s.text_column(**j)) {
        s.numbers(*j)?;
    }
    let times = s.numbers(time)?;
    let kelvin = temp.map(|j| s.numbers(j)).transpose()?;
    let columns: Vec<Vec<Option<f64>>> = rest
        .iter()
        .map(|j| s.numbers(*j))
        .collect::<Result<_, _>>()?;
    let mut out: Vec<Experiment> = Vec::new();
    for (i, t) in times.iter().enumerate() {
        let Some(t) = t else { continue };
        let celsius = kelvin.as_ref().and_then(|k| k[i]);
        let name = match (run, celsius) {
            (Some(j), _) => s.rows[i][j].trim().to_owned(),
            (None, Some(c)) => format!("{} °C", num::exact(c)),
            _ => String::new(),
        };
        let k = out.iter().position(|e| e.name == name).unwrap_or_else(|| {
            out.push(Experiment {
                name: name.clone(),
                celsius,
                ..Default::default()
            });
            out.len() - 1
        });
        let e = &mut out[k];
        let row = e.t.iter().position(|x| x == t).unwrap_or_else(|| {
            e.t.push(*t);
            e.series.iter_mut().for_each(|s| s.y.push(None));
            e.t.len() - 1
        });
        for (c, j) in columns.iter().zip(&rest) {
            let n = match species {
                Some(k) => s.rows[i][k].trim(),
                None => s.header[*j].as_str(),
            };
            let len = e.t.len();
            let q = e
                .series
                .iter()
                .position(|s| s.species == n)
                .unwrap_or_else(|| {
                    e.series.push(Observed {
                        species: n.to_owned(),
                        y: vec![None; len],
                    });
                    e.series.len() - 1
                });
            if c[i].is_some() {
                e.series[q].y[row] = c[i];
            }
        }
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
