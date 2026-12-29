//! Idioma de la interfaz y mensajes en los dos idiomas.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Es,
    En,
}

impl Lang {
    pub fn t<'a>(self, es: &'a str, en: &'a str) -> &'a str {
        match self {
            Lang::Es => es,
            Lang::En => en,
        }
    }
}

/// Mensaje con su código estable y su texto en español e inglés.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Msg {
    pub code: String,
    pub es: String,
    pub en: String,
}

impl Msg {
    pub fn new(code: &str, es: impl Into<String>, en: impl Into<String>) -> Msg {
        Msg {
            code: code.to_owned(),
            es: es.into(),
            en: en.into(),
        }
    }

    pub fn text(&self, l: Lang) -> &str {
        l.t(&self.es, &self.en)
    }
}

impl std::fmt::Display for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.es)
    }
}
