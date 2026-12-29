# Historial de cambios

El formato sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y
el proyecto usa [versionado semántico](https://semver.org/lang/es/).

## [0.1.0] - 2026-12-29

Primera versión.

### Añadido

- **Equilibrios**: especiación con pH, pe o actividades fijos o calculados, gases en
  sistema abierto o cerrado, sólidos que precipitan según la regla de las fases y
  cuatro modelos de actividad.
- **Diagramas**: fracciones y log C frente a pH, pe o pL, solubilidad, capacidad
  tampón y Pourbaix con sólidos, ligandos y líneas del agua.
- **Valoraciones** ácido-base, complexométricas, de precipitación y redox, con
  derivada, Gran, indicadores y puntos de equivalencia, y ajuste a datos medidos.
- **Cinética** a partir de reacciones en texto, con constantes fijas, de Arrhenius o
  de Eyring, y ajuste a uno o varios experimentos.
- **Termoquímica**: ΔH°, ΔS°, ΔG° y log K de una reacción, K(T) y ajuste de ΔH° y ΔS°.
- **Cálculos**: masas molares, ajuste de ecuaciones, reactivo limitante, preparación de
  disoluciones y diluciones, con hoja para imprimir.
- Base de 1934 constantes de equilibrio (MINTEQ v4) y tablas NBS, cada valor con su
  fuente, sus condiciones y su nivel de revisión.
- Estado visible en cada resultado: **Verificado**, **Con avisos** o **Sin solución**.
- Proyectos `.labaxis`, Deshacer y Rehacer, copia de recuperación y ejemplos.
- Exportación a PNG, SVG, CSV, JSON e informe HTML; importación de CSV.
- Servidor MCP local con 36 herramientas y puente stdio.
- Interfaz en español e inglés, con tema claro y oscuro.

[0.1.0]: https://github.com/miguelserrac/LabAxis/releases/tag/v0.1.0
