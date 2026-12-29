# Cambios sobre `minteq.v4.dat`

`minteq.v4.dat` se distribuye sin modificar. SHA-256:
`499955bb9fa076feabca3b79c28caf90ba0f80a38664ac4d58a881258b9dfe89`.

LabAxis usa una versión derivada, `crates/labaxis-data/compiled/minteq.tsv`.
Autor de los cambios: Miguel Serra Cortés. Fecha: diciembre de 2026.

- Cada reacción se escribe en función de las especies maestras. Los valores de
  log K no cambian.
- `delta_h 0` pasa a «no registrado». El manual de MINTEQA2 v4 (p. 31) indica
  que se escribe cero cuando la entalpía no está disponible, así que no se
  distingue de un cero real.
- Las tres entalpías en kcal/mol (H2, NO2- y NH4+) se convierten a kJ/mol con
  1 cal = 4,184 J.
- El campo rotulado `T and ionic strength` contiene la fuerza iónica y después
  la temperatura (manual, p. 76), y se lee en ese orden.
- Si una especie está definida dos veces vale la última, como en PHREEQC.
- Se excluyen las reacciones que la propia base declara sin ajustar
  (polisulfuros), la materia orgánica disuelta sin composición (`Dom_a`,
  `Dom_b` y `Dom_c`) y las superficies de adsorción. La lista, con el motivo de
  cada exclusión, está en `crates/labaxis-data/compiled/excluidas.tsv`.

Las correcciones de valores, si las hay, están en `correcciones.tsv`, cada una
con su cita. En la versión 0.1.0 no hay ninguna.

## Qué son estas constantes

Según el manual (US EPA, *MINTEQA2/PRODEFA2, User Manual Supplement for Version
4.0*, 1998, revisado en 1999), los log K se corrigieron a fuerza iónica cero con
la ecuación de Davies y a 25 °C con la de van 't Hoff. Si no había entalpía, la
constante se incorporó sin corregir la temperatura (p. 31). Las fichas muestran
la fuerza iónica y la temperatura originales cuando constan.
