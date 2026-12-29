# Datos de LabAxis

Los datos de esta carpeta no son obra de LabAxis y conservan sus propios avisos.
La licencia MIT del repositorio cubre solo el código. Ninguna constante se escribe
a mano: `labaxis-convert` lee estos ficheros y genera las tablas de
`crates/labaxis-data/compiled`.

```text
cargo run -p labaxis-data --bin labaxis-convert            # regenera
cargo run -p labaxis-data --bin labaxis-convert -- --check # solo comprueba
```

| Carpeta | Contenido | Origen | Condiciones |
|---|---|---|---|
| `minteq/` | Constantes de equilibrio (MINTEQ v4) | [`minteq.v4.dat`](https://github.com/usgs-coupled/phreeqc3/blob/ad051df9e511c5d3636386b4cf19fa0f8dd1903d/database/minteq.v4.dat) de PHREEQC, USGS | [Aviso de derechos de USGS](minteq/Phreeqc_UserRightsNotice.txt) y [nota de cambios](minteq/CAMBIOS.md) |
| `ciaaw/` | Pesos atómicos estándar abreviados 2024 | [CIAAW](https://ciaaw.org/abridged-atomic-weights.htm) | Se cita la fuente |
| `nbs/` | ΔfH°, ΔfG°, S° y Cp a 298,15 K y 1 bar | [NIST, mds2-2124](https://data.nist.gov/od/id/mds2-2124) | [Aviso de NIST](nbs/AVISO.md) |
| `indicadores/` | Virajes y colores de indicadores | Wikipedia en inglés, [«pH indicator» y «Redox indicator»](indicadores/AVISO.md) | [CC BY-SA 4.0](indicadores/AVISO.md) |
| `nombres/` | Nombres, fórmulas visibles y reactivos | LabAxis | MIT. Sin constantes |
