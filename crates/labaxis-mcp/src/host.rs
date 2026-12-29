//! Lo que las herramientas necesitan de la aplicación: dibujar e informar.

use labaxis_core::{jobs::Results, Document, Lang, Module};

/// Imagen pedida por un cliente.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// Tamaño en puntos; `scale` lo multiplica en píxeles.
    pub size: [u32; 2],
    pub scale: f32,
    /// `None` usa el tema de la ventana.
    pub dark: Option<bool>,
    pub transparent: bool,
    /// `None` usa el idioma de la ventana.
    pub lang: Option<Lang>,
}

/// Aplicación que atiende las herramientas. Los errores van en inglés.
pub trait Host: Send + Sync + 'static {
    /// Dibuja el módulo como se ve en la ventana y devuelve un PNG y su tamaño.
    fn png(
        &self,
        d: &Document,
        m: Module,
        r: &Results,
        s: &Shot,
    ) -> Result<(Vec<u8>, [u32; 2]), String>;
    /// La gráfica del módulo en vectores; falla si el módulo no tiene ninguna.
    fn svg(&self, d: &Document, m: Module, r: &Results, s: &Shot) -> Result<String, String>;
    /// Informe en HTML.
    fn report(&self, d: &Document, m: Module, r: &Results, lang: Option<Lang>) -> String;
    /// Idioma de la ventana.
    fn lang(&self) -> Lang;
}
