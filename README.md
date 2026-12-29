<p align="center">
  <img src="assets/icon.png" width="96" alt="Icono de LabAxis">
</p>

<h1 align="center">LabAxis</h1>

<p align="center">
  Laboratorio de escritorio para química de disoluciones y de reacciones: equilibrios, valoraciones, cinética y termoquímica.
</p>

<p align="center">
  <a href="https://github.com/miguelserrac/LabAxis/actions/workflows/ci.yml"><img src="https://github.com/miguelserrac/LabAxis/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/miguelserrac/LabAxis/releases/latest"><img src="https://img.shields.io/github/v/release/miguelserrac/LabAxis?color=6B3FA0&label=versi%C3%B3n" alt="Última versión"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licencia-MIT-6B3FA0" alt="Licencia MIT"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-6B3FA0" alt="Windows 10 y 11 x64">
  <img src="https://img.shields.io/badge/Rust-100%25-6B3FA0" alt="100 % Rust">
</p>

![Valoración de ácido acético en LabAxis](docs/labaxis-light.png)

Escribe lo que pones en el agua y LabAxis calcula qué especies se forman, a qué pH
queda, qué precipita y cómo cambia todo al valorar, calentar o esperar. Cada
constante enseña su reacción, sus condiciones y su fuente, y cada resultado dice si
se puede confiar en él. Es una aplicación nativa: funciona sin conexión, no incluye
navegador embebido ni telemetría y los datos no salen del equipo.

*LabAxis is a native solution and reaction chemistry laboratory for Windows:
speciation, Pourbaix diagrams, titrations, kinetics, thermochemistry and solution
preparation, with the source of every constant. The whole interface is available in
English: press **ES** in the top bar to switch.*

## Instalación

Descarga la última versión desde
[Releases](https://github.com/miguelserrac/LabAxis/releases/latest):

| Archivo | Uso |
| --- | --- |
| [`LabAxis-Setup.exe`](https://github.com/miguelserrac/LabAxis/releases/latest/download/LabAxis-Setup.exe) | Instalador con acceso directo, asociación de `.labaxis` y desinstalador |
| [`LabAxis-windows-x64-portable.zip`](https://github.com/miguelserrac/LabAxis/releases/latest/download/LabAxis-windows-x64-portable.zip) | Versión portable |
| `SHA256SUMS.txt` | Sumas de comprobación |

Requisitos: Windows 10 u 11 de 64 bits y una GPU con DirectX 12 o Vulkan.
Los binarios no están firmados digitalmente, por lo que SmartScreen puede pedir
confirmación la primera vez que se ejecutan: **Más información → Ejecutar de todas
formas**.

## Primeros pasos

1. Al abrirse por primera vez, LabAxis muestra la valoración de un ácido acético.
   Pasa el cursor por la curva para leer valores.
2. En **Ejemplos** hay 25 proyectos listos, al menos dos por módulo.
3. Para empezar de cero, pulsa **Nuevo**, escribe `NaCl` o `acético` en **Añadir** e
   indica la cantidad. Se admiten unidades: `5 mM`, `20 µM`.
4. Pulsa una curva o una fila de la tabla para ver de dónde sale su constante, y el
   signo **?** de cada sección para una explicación breve.

![Diagrama de Pourbaix del hierro en el tema oscuro](docs/labaxis-dark.png)

## Qué significa cada estado

| Estado | Significado |
| --- | --- |
| **Verificado** | El cálculo ha convergido y supera las comprobaciones numéricas: el error relativo del balance de masa es menor que 10⁻¹⁰ y la carga cuadra. **No** significa que las constantes sean exactas ni que la disolución real alcance el equilibrio |
| **Con avisos** | Hay un número, pero algo puede hacerlo poco fiable, y se explica: fuerza iónica fuera del modelo, un sólido que precipitaría, una entalpía que falta, carga sin compensar o parámetros correlacionados |
| **Sin solución** | No se muestra ningún número, solo la causa probable y cómo arreglarlo |

El estado aparece en pantalla, en todas las exportaciones y en las respuestas del
servidor MCP.

## Funciones

### Equilibrio

- Sustancias, iones, ácidos y complejos por fórmula o por nombre, en español o inglés.
- pH por balance de carga o fijado; pe y actividades fijas; gases con presión fija o
  en un volumen cerrado.
- Índice de saturación de todas las fases. Precipitan las que permitas, respetando la
  regla de las fases.
- Pares redox desacoplados por defecto, porque muchos son lentos; se acoplan por
  elemento.
- Actividades: ideal, Debye-Hückel límite, Debye-Hückel extendida y Davies.
- Especies y constantes propias, con la fuente obligatoria.

### Diagramas

- Fracciones y log C frente a pH, pe o pL, solubilidad y capacidad tampón.
- Pourbaix con sólidos, ligandos y líneas del agua, con las fronteras refinadas por
  bisección.

![Diagrama de distribución](docs/labaxis-diagram.png)

### Valoraciones

- Ácido-base, complexométricas, de precipitación y redox, con polipróticos y mezclas.
- Derivada, función de Gran, puntos de equivalencia e indicadores.
- Ajuste a datos medidos de la concentración, la Ka, el E°, el blanco y el error de
  cero del volumen.

### Cinética

- Reacciones en texto: `A + B -> C ; k1`, `A <-> B ; k1, k2`, con acción de masas u
  órdenes propios.
- Constantes fijas, de Arrhenius o de Eyring.
- Dormand-Prince o Radau IIA según la rigidez, con las leyes de conservación
  vigiladas.
- Ajuste simultáneo de uno o varios experimentos.

![Ajuste de Arrhenius](docs/labaxis-kinetics.png)

### Termoquímica y cálculos

- ΔH°, ΔS°, ΔG° y log K de una reacción por dos caminos: las tablas NBS y la base de
  equilibrios.
- K(T) por van 't Hoff, con ΔCp° opcional, y ajuste de ΔH° y ΔS° a datos K(T).
- Masas molares con hidratos y cargas, ajuste de ecuaciones iónicas y redox, reactivo
  limitante y rendimiento.
- Disoluciones desde un sólido o un reactivo concentrado, diluciones simples y
  seriadas, con hoja para imprimir.

![Preparación de una disolución de HCl](docs/labaxis-calc.png)

### Proyectos y exportación

- Proyectos `.labaxis`, Deshacer y Rehacer, y copia de recuperación automática.
- Interfaz en español e inglés, tema claro y oscuro y acento a elegir.

| Formato | Contenido |
| --- | --- |
| PNG y SVG | La gráfica, a partir de la misma descripción |
| CSV | Datos en formato largo: UTF-8, coma como separador, punto decimal y cabecera |
| JSON | Datos, avisos y constantes usadas |
| HTML | Informe sin scripts con resultados, constantes, fuentes y avisos |

En el CSV, un texto que una hoja de cálculo tomaría por una fórmula lleva delante un `'`.
Se importan CSV con datos de valoración (volumen y lectura) y de cinética, en formato
ancho o largo.

## De dónde salen los datos

Ninguna constante está escrita a mano: un conversor en Rust las lee de los ficheros
originales, que están en [`data/`](data/README.md) con sus avisos.

| Fuente | Uso |
| --- | --- |
| MINTEQ v4, distribuida con PHREEQC por el USGS | 1934 constantes de equilibrio |
| Tablas NBS digitalizadas por el NIST, con erratas | ΔfH°, ΔfG°, S° y Cp° a 25 °C |
| Pesos atómicos abreviados de la CIAAW | Masas molares |
| Wikipedia (CC BY-SA 4.0) | Intervalos orientativos de los indicadores |

Lo que una fuente no registra aparece como «no registrado». La CI comprueba que las
tablas compiladas se regeneran sin diferencias y compara el motor con PHREEQC en 94
casos, con tolerancias de 0,002 en pH y 0,005 en log c.

## Límites conocidos

- No hay moléculas 3D, química cuántica, dinámica molecular ni simulación de plantas.
- No incluye los modelos Pitzer y SIT, la adsorción, el intercambio iónico, las
  disoluciones no acuosas o sólidas, las presiones distintas de 1 bar ni la cinética
  acoplada a equilibrios rápidos.
- El modelo de Davies vale hasta unos 0,5 mol/kg. Por encima se calcula, hasta una
  fuerza iónica de 6 mol/kg, y se marca **Con avisos**.
- Las constantes están en escala molal. Se toma 1 L ≈ 1 kg de agua, válido solo en
  disoluciones diluidas, y la masa de agua no cambia durante el cálculo.
- La temperatura va de 0 a 100 °C y el pH fijado, de −3 a 17. Si la base no registra la
  entalpía de una constante, se deja como está a 25 °C y se avisa.
- La base no contiene oxalato, perclorato ni cerio, y del cobre con amoniaco solo tiene
  el primer complejo. Se pueden añadir como especies propias. Quedan fuera los
  polisulfuros, la materia orgánica disuelta y las superficies.
- El punto de equivalencia es el máximo de la derivada. Si el salto es asimétrico o poco
  brusco se aparta de la equivalencia estequiométrica, y se avisa.
- Los ajustes no llevan pesos, y el cinético usa concentraciones, no absorbancias. El
  mínimo encontrado puede ser local: conviene mirar los residuos.
- Una gráfica muestra como mucho 16 series; la tabla las tiene todas.

## Atajos

| Atajo | Acción |
| --- | --- |
| `Ctrl+K` | Buscar sustancias, ejemplos y acciones |
| `Ctrl+N` / `Ctrl+O` | Nuevo / abrir |
| `Ctrl+S` / `Ctrl+Mayús+S` | Guardar / guardar como |
| `Ctrl+Z` / `Ctrl+Y` | Deshacer / rehacer |
| `Ctrl+1` … `Ctrl+6` | Cambiar de módulo |
| `Ctrl+I` / `Ctrl+E` | Importar datos medidos / exportar |
| `Ctrl+P` | Hoja para imprimir |
| `Ctrl+B` / `Ctrl+J` | Datos de entrada / panel inferior |
| `F` / `+` / `−` | Encuadrar / acercar / alejar |
| `L` | Leyenda |
| `F1` | Lista de atajos |

## Servidor MCP

LabAxis incluye un servidor [MCP](https://modelcontextprotocol.io) para que los
clientes MCP compatibles calculen y controlen la ventana. Escucha solo en
`127.0.0.1`; el puerto, un token opcional, las carpetas permitidas y su activación
se configuran desde el indicador **MCP** de la barra superior, donde también se
copia la configuración con un clic.

**Streamable HTTP**

```json
{
  "mcpServers": {
    "labaxis": {
      "type": "http",
      "url": "http://127.0.0.1:47861/mcp"
    }
  }
}
```

**stdio**, mediante el puente `labaxis-mcp.exe`. LabAxis debe estar abierto:

```json
{
  "mcpServers": {
    "labaxis": {
      "command": "C:\\Program Files\\LabAxis\\labaxis-mcp.exe",
      "args": []
    }
  }
}
```

Los cambios se ven en vivo, quedan en la pestaña **Registro MCP** y se deshacen con
`Ctrl+Z`. Cada respuesta incluye el estado, los avisos y las constantes usadas con su
fuente.

| Grupo | Herramientas |
| --- | --- |
| Proyecto | `get_project`, `new_project`, `open_project`, `save_project`, `load_example`, `batch`, `undo`, `redo` |
| Base | `search_species`, `get_reaction`, `get_provenance` |
| Sistema | `define_system`, `update_system`, `add_custom_reaction` |
| Equilibrio | `solve_equilibrium`, `speciation_diagram`, `pourbaix_diagram` |
| Valoración | `simulate_titration`, `fit_titration` |
| Cinética | `define_kinetics`, `simulate_kinetics`, `fit_kinetics` |
| Termoquímica | `reaction_thermo`, `vant_hoff` |
| Cálculos | `molar_mass`, `balance_equation`, `reaction_yield`, `prepare_solution`, `dilution` |
| Vista | `show_plot`, `set_axes`, `capture_view` |
| Datos | `import_data`, `export_data`, `export_plot`, `export_report` |

## Compilar desde el código

Necesitas [Rust](https://rustup.rs) estable y, en Windows, las Build Tools de
Visual Studio con C++.

```powershell
git clone https://github.com/miguelserrac/LabAxis.git
cd LabAxis
cargo build --release --workspace
```

Los ejecutables quedan en `target\release`. Para generar el instalador, copia
`LabAxis.exe` y `labaxis-mcp.exe` en `dist` y compila `installer\LabAxis.iss` con
Inno Setup 6.

| Crate | Contenido |
| --- | --- |
| `labaxis-chem` | Fórmulas, masas molares, unidades, ajuste de ecuaciones y disoluciones |
| `labaxis-data` | Constantes compiladas, procedencia y conversor de las fuentes |
| `labaxis-numeric` | Radau IIA, Dormand-Prince y mínimos cuadrados |
| `labaxis-solve` | Actividad, equilibrio, diagramas, valoraciones, cinética y termoquímica |
| `labaxis-core` | Documento, órdenes reversibles, proyectos y exportación |
| `labaxis-mcp` | Estado compartido, servidor MCP y puente stdio |
| `labaxis-app` | Interfaz de escritorio |

Comprobaciones previas a un cambio:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p labaxis-data --bin labaxis-convert -- --check
```

Un proyecto también se puede dibujar sin abrir la ventana:

```powershell
LabAxis.exe --captura proyecto.labaxis imagen.png
```

## Rendimiento

Medido en el equipo de Windows de GitHub Actions (Windows Server 2025, sin GPU, con
DirectX 12 por software) al probar el instalador y la versión portable. Son las cifras
más altas de tres ensayos:

| Medida | Objetivo | Resultado |
| --- | --- | --- |
| Memoria con un proyecto vacío | < 90 MB | 77 MB |
| Memoria con un proyecto grande | < 150 MB | 103 MB |
| Arranque hasta ver la ventana | < 1 s | 0,5 a 0,7 s; hasta 1,2 s la primera vez |
| Consumo en reposo | 0 % | 0,0 % de un núcleo |
| `LabAxis.exe` | < 30 MB | 25,1 MB |

La memoria es la residente, la que ocupa en la RAM; la reservada por el proceso llega a
106 y 147 MB. El primer arranque tras copiar el programa puede pasar de un segundo, seguramente
porque Windows aún no tiene el ejecutable en memoria y lo analiza. Con una tarjeta gráfica
real las cifras cambian según su controlador. Aquí 1 MB son 1024² bytes.

## Privacidad y seguridad

LabAxis no envía datos ni comprueba actualizaciones. El modelo de seguridad y la
forma de comunicar vulnerabilidades están en [SECURITY.md](SECURITY.md).

## Autor y licencia

Creado por **Miguel Serra Cortés** ([@miguelserrac](https://github.com/miguelserrac)).
Publicado con licencia [MIT](LICENSE). Para citarlo, usa [CITATION.cff](CITATION.cff).

Los datos conservan sus propias condiciones, reunidas en
[assets/licenses.txt](assets/licenses.txt) junto a las licencias de las bibliotecas.
La aplicación las muestra en **Ajustes → Acerca de**.
