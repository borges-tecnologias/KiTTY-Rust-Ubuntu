//! Idioma da interface. Cada texto fica escrito nos dois idiomas no próprio
//! lugar em que é usado: `t("Salvar", "Save")`. Trocar o idioma tem efeito
//! imediato, sem reiniciar.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    #[serde(rename = "pt-BR")]
    Pt,
    #[serde(rename = "en")]
    En,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store((lang == Lang::En) as u8, Ordering::Relaxed);
}

/// Devolve o texto no idioma atual.
pub fn t(pt: &'static str, en: &'static str) -> &'static str {
    if CURRENT.load(Ordering::Relaxed) == 0 {
        pt
    } else {
        en
    }
}

/// Como `t`, trocando `{}` por um valor.
pub fn tf(pt: &'static str, en: &'static str, value: impl std::fmt::Display) -> String {
    t(pt, en).replacen("{}", &value.to_string(), 1)
}
