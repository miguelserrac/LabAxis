//! Ayuda breve junto a cada sección, sin salir de la ventana.

use crate::{
    app::App,
    theme::{self, Tokens},
};
use egui::{
    vec2, Align2, FontId, Popup, PopupCloseBehavior, RichText, Role, Sense, Stroke, Ui, WidgetInfo,
};
use labaxis_core::Lang;

macro_rules! topics {
    ($($name:ident: $es_t:literal / $en_t:literal, $es:literal, $en:literal;)*) => {
        /// Tema de la ayuda contextual.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Topic { $($name),* }

        impl Topic {
            pub const ALL: &'static [Topic] = &[$(Topic::$name),*];

            /// Título y texto.
            pub fn text(self, l: Lang) -> (&'static str, &'static str) {
                match self { $(Topic::$name => (l.t($es_t, $en_t), l.t($es, $en))),* }
            }
        }
    };
}

topics! {
    Substances: "Sustancias" / "Substances",
        "Escribe lo que pones en el agua: una sal (NaCl), un ácido o un ion (Fe+3). La cantidad es el total, sin importar en qué especies se reparta después. Admite unidades: «5 mM» o «20 µM».\n\nSi añades solo un ion, la disolución queda con carga: LabAxis lo avisa y propone cómo compensarla.",
        "Type what you put in the water: a salt (NaCl), an acid or an ion (Fe+3). The amount is the total, whatever species it ends up as. Units are accepted: “5 mM” or “20 µM”.\n\nIf you add only one ion the solution carries a charge: LabAxis warns you and suggests how to compensate it.";
    Solids: "Sólidos" / "Solids",
        "Todas las fases de la base calculan su índice de saturación (SI). Con SI > 0 la disolución está sobresaturada, y el sólido solo se forma si lo permites aquí.\n\nLos sólidos muy cristalinos tardan días o años en aparecer: elegirlos a mano suele describir mejor un experimento que «Todos».",
        "Every phase in the database gets a saturation index (SI). With SI > 0 the solution is supersaturated, and the solid only forms if you allow it here.\n\nWell-crystallised solids take days or years to appear: choosing them by hand usually describes an experiment better than “All”.";
    Gases: "Gases" / "Gases",
        "Abierto: la presión parcial se mantiene fija, como en contacto con mucho gas. Cerrado: hay un volumen de gas que se reparte con la disolución y la presión final se calcula. Las presiones van en bar.",
        "Open: the partial pressure is held constant, as in contact with plenty of gas. Closed: a volume of gas is shared with the solution and the final pressure is calculated. Pressures are in bar.";
    Ph: "pH" / "pH",
        "Con el balance de carga, el pH es el que hace neutra la disolución: es lo que mediría un pH-metro en la mezcla que has escrito. Con pH fijo se supone que algo externo lo mantiene, y la carga que falta se indica.",
        "With the charge balance, the pH is the one that makes the solution neutral: what a pH meter would read in the mixture you wrote. With a fixed pH, something external is assumed to hold it, and the missing charge is reported.";
    Redox: "Redox" / "Redox",
        "pe = −log de la actividad del electrón. Está relacionado con el potencial: Eh = 0,0592·pe a 25 °C.\n\nPor defecto los estados de oxidación no se mezclan, porque muchos pares (nitrato y nitrógeno, sulfato y sulfuro) tardan años en equilibrarse. Marca solo los que de verdad estén en equilibrio.",
        "pe = −log of the electron activity. It is related to the potential: Eh = 0.0592·pe at 25 °C.\n\nBy default oxidation states do not mix, because many couples (nitrate and nitrogen, sulfate and sulfide) take years to equilibrate. Tick only those really at equilibrium.";
    Temperature: "Temperatura" / "Temperature",
        "Las constantes se llevan de 25 °C a esta temperatura con su entalpía (van 't Hoff). Si la base no la registra, la constante se queda como está y se avisa.",
        "Constants are taken from 25 °C to this temperature with their enthalpy (van 't Hoff). If the database does not record it, the constant is left as it is and you are warned.";
    Activity: "Actividades" / "Activities",
        "Los iones se estorban entre sí, y eso cambia los equilibrios. Cada modelo vale hasta una fuerza iónica: Debye-Hückel límite 0,005; extendida 0,1; Davies 0,5 mol/kg. Fuera de ahí el resultado se marca «Con avisos».\n\n«Ideal» sirve para comparar con los cálculos de clase.",
        "Ions interfere with each other, and that changes the equilibria. Each model holds up to an ionic strength: Debye-Hückel limiting law 0.005; extended 0.1; Davies 0.5 mol/kg. Beyond that the result is marked “With warnings”.\n\n“Ideal” is useful to compare with textbook calculations.";
    Fixed: "Actividades fijas" / "Fixed activities",
        "Mantiene constante la actividad libre de un ion, como si hubiera una reserva inagotable. Se escribe su logaritmo decimal.",
        "Holds the free activity of an ion constant, as if there were an endless supply. Write its decimal logarithm.";
    Excluded: "Especies excluidas" / "Excluded species",
        "Quita del cálculo especies de la base. Útil para comprobar cuánto pesa un complejo o para reproducir un problema de clase.",
        "Removes database species from the calculation. Useful to check how much a complex matters or to reproduce a textbook problem.";
    Constants: "Base de constantes" / "Constants database",
        "Las constantes vienen de MINTEQ v4, sin modificar. La ficha muestra la reacción, log K, entalpía, condiciones originales y fuente. Lo que la base no dice aparece como «no registrado».",
        "Constants come from MINTEQ v4, unmodified. The record shows the reaction, log K, enthalpy, original conditions and source. What the database does not say appears as “not recorded”.";
    Custom: "Constantes propias" / "Your own constants",
        "Añade una especie o un sólido que falte, o sustituye uno de la base usando su mismo nombre. La reacción debe contener lo que defines con coeficiente 1. La fuente es obligatoria: sin ella no se calcula.",
        "Add a missing species or solid, or replace one in the database by using its name. The reaction must contain what you define with coefficient 1. The source is required: without it nothing is calculated.";
    Curves: "Curvas" / "Curves",
        "Fracción α: qué parte del total está en cada forma. log C: cuánto hay de cada especie. Solubilidad: cuánto se disuelve de un sólido en exceso. Capacidad tampón: cuánto ácido o base hace falta para mover el pH.",
        "Fraction α: what part of the total is in each form. log C: how much there is of each species. Solubility: how much of an excess solid dissolves. Buffer capacity: how much acid or base it takes to move the pH.";
    Axes: "Ejes" / "Axes",
        "El intervalo es el que se calcula. Para mirar de cerca, usa la rueda sobre la gráfica; doble clic para volver a verlo todo.",
        "The range is what gets calculated. To look closer, use the wheel over the plot; double-click to see everything again.";
    Pourbaix: "Diagrama de Pourbaix" / "Pourbaix diagram",
        "Cada zona lleva el nombre de la especie disuelta o el sólido que contiene más cantidad del elemento. Entre las dos líneas discontinuas el agua es estable: por encima se oxida a O₂ y por debajo se reduce a H₂.",
        "Each area is named after the dissolved species or solid holding most of the element. Water is stable between the two dashed lines: above it is oxidised to O₂ and below it is reduced to H₂.";
    Titration: "Valoración" / "Titration",
        "Se resuelve un equilibrio completo por cada volumen añadido, contando la dilución. La composición de la muestra está en la pestaña «Muestra».",
        "A full equilibrium is solved for every added volume, dilution included. The composition of the sample is in the “Sample” tab.";
    Titrant: "Valorante" / "Titrant",
        "Lo que hay en la bureta. Puede tener varias sustancias; por ejemplo EDTA con un tampón.",
        "What is in the burette. It can hold several substances; for example EDTA with a buffer.";
    Signal: "Señal e indicador" / "Signal and indicator",
        "pH para ácidos y bases, potencial para redox, pX = −log de la concentración libre para complejos y precipitados.\n\nLos intervalos de los indicadores son orientativos: dependen de las condiciones y de quien mira.",
        "pH for acids and bases, potential for redox, pX = −log of the free concentration for complexes and precipitates.\n\nIndicator ranges are a guide only: they depend on the conditions and on the observer.";
    Gran: "Gráfica inferior" / "Lower plot",
        "La derivada tiene su máximo en el punto de equivalencia, o muy cerca si el salto es simétrico. La función de Gran se vuelve recta poco antes o poco después, y su corte con cero da el volumen. Solo se da ese volumen si es recta de verdad.",
        "The derivative peaks at the equivalence point, or very close to it if the jump is even. The Gran function becomes straight just before or after it, and its zero gives the volume. That volume is only given if it is truly straight.";
    FitTitration: "Datos de una valoración" / "Titration data",
        "Importa un CSV o pega dos columnas: volumen añadido en mL y lectura. La curva se calcula con la muestra y el valorante que has escrito, y los parámetros marcados se ajustan por mínimos cuadrados.",
        "Import a CSV or paste two columns: added volume in mL and reading. The curve is computed with the sample and titrant you wrote, and the ticked parameters are fitted by least squares.";
    Parameters: "Parámetros" / "Parameters",
        "Marca los menos posibles. Si dos parámetros tienen el mismo efecto sobre la curva, los datos no pueden distinguirlos: LabAxis lo avisa cuando su correlación pasa de 0,95.\n\nCada resultado lleva su intervalo de confianza del 95 %.",
        "Tick as few as possible. If two parameters have the same effect on the curve, the data cannot tell them apart: LabAxis warns you when their correlation exceeds 0.95.\n\nEach result carries its 95% confidence interval.";
    Mechanism: "Mecanismo" / "Mechanism",
        "«A + B -> C ; k1» sigue la ley de acción de masas: v = k1·[A]·[B]. Para órdenes propios escríbelos detrás: «A + B -> C ; k1 ; A^1 B^0.5». El signo # inicia un comentario.",
        "“A + B -> C ; k1” follows mass action: v = k1·[A]·[B]. For your own orders write them after it: “A + B -> C ; k1 ; A^1 B^0.5”. The # sign starts a comment.";
    Rates: "Constantes de velocidad" / "Rate constants",
        "En unidades de mol/L y segundos. Con Arrhenius o Eyring la constante sigue a la temperatura; al cambiar de ley se conserva el valor actual con una energía de partida de 50 kJ/mol.",
        "In units of mol/L and seconds. With Arrhenius or Eyring the constant follows the temperature; changing the law keeps the current value with a starting energy of 50 kJ/mol.";
    Initial: "Concentraciones iniciales" / "Initial concentrations",
        "Lo que hay en el reactor al empezar. El volumen es constante y no entra ni sale nada.",
        "What is in the reactor at the start. The volume is constant and nothing enters or leaves.";
    Time: "Tiempo" / "Time",
        "Admite «5 min» o «2 h». La escala logarítmica ayuda cuando unas reacciones son miles de veces más rápidas que otras.",
        "Accepts “5 min” or “2 h”. The logarithmic scale helps when some reactions are thousands of times faster than others.";
    FitKinetics: "Datos cinéticos" / "Kinetic data",
        "Concentraciones frente al tiempo, no absorbancias. Varios experimentos se ajustan a la vez con las mismas constantes, lo que separa mejor los parámetros.",
        "Concentrations against time, not absorbances. Several experiments are fitted at once with the same constants, which separates the parameters better.";
    Thermo: "Magnitudes de reacción" / "Reaction quantities",
        "ΔG° = −RT·ln K y ΔS° = (ΔH° − ΔG°)/T. Se calcula por dos caminos independientes: las tablas NBS y las constantes de MINTEQ v4. Si difieren, se ven los dos.",
        "ΔG° = −RT·ln K and ΔS° = (ΔH° − ΔG°)/T. It is calculated in two independent ways: the NBS tables and the MINTEQ v4 constants. If they differ, you see both.";
    Nbs: "Tablas NBS" / "NBS tables",
        "Valores a 25 °C y 1 bar de las tablas del NIST, con las erratas publicadas. En los iones se toma ΔfH° = ΔfG° = 0 para H⁺.",
        "Values at 25 °C and 1 bar from the NIST tables, with published errata. For ions, ΔfH° = ΔfG° = 0 is taken for H⁺.";
    VantHoff: "K frente a T" / "K against T",
        "La ecuación de van 't Hoff lleva K de una temperatura a otra con ΔH°. Si das ΔCp°, ΔH° también cambia con la temperatura. Lejos de la referencia el error crece.",
        "The van 't Hoff equation takes K from one temperature to another with ΔH°. If you give ΔCp°, ΔH° also changes with temperature. The error grows away from the reference.";
    FitThermo: "Ajuste de ΔH° y ΔS°" / "Fit of ΔH° and ΔS°",
        "De una serie de K a varias temperaturas se obtienen ΔH° y ΔS°. Hacen falta al menos tres temperaturas, y cuatro con ΔCp°.",
        "A series of K at several temperatures gives ΔH° and ΔS°. At least three temperatures are needed, and four with ΔCp°.";
    Formula: "Fórmulas" / "Formulas",
        "Los pesos atómicos son los abreviados de la CIAAW. Las mayúsculas importan: Co es cobalto y CO, monóxido de carbono.",
        "Atomic weights are the abridged CIAAW values. Capitals matter: Co is cobalt and CO is carbon monoxide.";
    Balance: "Ajuste de ecuaciones" / "Balancing equations",
        "Escribe los reactivos y productos sin coeficientes, separados por « + ». La opción de completar añade agua, protones o electrones si hacen falta.",
        "Write reactants and products without coefficients, separated by “ + ”. The complete option adds water, protons or electrons if needed.";
    Yield: "Rendimiento" / "Yield",
        "La ecuación se ajusta sola. Da las cantidades que conoces y deja «En exceso» lo demás. Con la masa obtenida del primer producto se calcula el rendimiento.",
        "The equation is balanced for you. Give the amounts you know and leave the rest “In excess”. With the mass obtained of the first product, the yield is calculated.";
    Prepare: "Preparar una disolución" / "Prepare a solution",
        "Escribe la fórmula tal como está en el frasco, con su agua de hidratación. La hoja para imprimir se abre en el navegador.",
        "Write the formula as on the bottle, with its water of hydration. The printable sheet opens in the browser.";
    Dilute: "Diluciones" / "Dilutions",
        "c₁·V₁ = c₂·V₂. En una serie, cada disolución se prepara con la anterior.",
        "c₁·V₁ = c₂·V₂. In a series, each solution is made from the previous one.";
    Status: "Qué significa el estado" / "What the status means",
        "Verificado: el cálculo ha convergido y cumple los balances de masa y de carga. No dice que las constantes sean exactas ni que la disolución real llegue al equilibrio.\n\nCon avisos: hay un número, pero algo puede hacerlo poco fiable; lee por qué.\n\nSin solución: no se muestra ningún número.",
        "Verified: the calculation converged and meets the mass and charge balances. It does not say that the constants are exact or that the real solution reaches equilibrium.\n\nWith warnings: there is a number, but something may make it unreliable; read why.\n\nNo solution: no number is shown.";
}

impl App {
    /// Título de sección con su «?».
    pub fn section(&self, ui: &mut Ui, title: &str, topic: Topic) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            crate::widgets::heading(ui, title);
            mark(ui, topic, self.lang());
        });
    }
}

/// Signo «?» que abre la explicación.
pub fn mark(ui: &mut Ui, topic: Topic, l: Lang) {
    let t = Tokens::of(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::click());
    let (title, text) = topic.text(l);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("? {title}")));
    let hot = resp.hovered() || resp.has_focus();
    let c = if hot { t.accent_text } else { t.muted };
    let p = ui.painter();
    p.circle_stroke(r.center(), 6.5, Stroke::new(1.0, c));
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        "?",
        FontId::proportional(10.0),
        c,
    );
    Popup::menu(&resp)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(300.0);
            ui.label(RichText::new(title).font(theme::strong(13.0)));
            ui.label(RichText::new(text).size(12.5));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_is_written_in_both_languages() {
        for t in Topic::ALL {
            let (es, en) = (t.text(Lang::Es), t.text(Lang::En));
            assert!(es.1.len() > 40 && en.1.len() > 40, "{t:?}");
            assert_ne!(es.1, en.1);
        }
    }
}
