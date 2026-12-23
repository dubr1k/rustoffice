//! Запись формулы для обмена между участниками совместной работы.
//!
//! Передаётся текст, а не разобранное выражение: разбор проверяет вложенность,
//! поэтому чужая запись не переполнит стек.

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{Formula, FormulaKind};
use crate::Cell;
use crate::syntax::Expr;
use ro_i18n::Language;

/// Длиннее формул не бывает: предел Excel 8192 знака, запас на имена книг.
const MAX_SOURCE: usize = 256 * 1024;

#[derive(Serialize, Deserialize)]
struct Written {
    text: String,
    kind: FormulaKind,
    /// Эту запись движок не разобрал ещё при открытии файла.
    is_foreign: bool,
}

impl Serialize for Formula {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let foreign = match &*self.expr {
            Expr::Unparsed(text) => Some(text.clone()),
            _ => None,
        };
        let written = Written {
            is_foreign: foreign.is_some(),
            text: foreign.unwrap_or_else(|| self.source.clone()),
            kind: self.kind,
        };
        written.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Formula {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let written = Written::deserialize(deserializer)?;
        if written.text.len() > MAX_SOURCE {
            return Err(D::Error::custom("formula is too long"));
        }
        if written.is_foreign {
            return Ok(Self::unparsed(&written.text, written.kind));
        }
        let text = format!("={}", written.text);
        let parsed = Self::parse(&text, Language::English, written.kind, Cell::default());
        // Обе стороны прочитают одинаково: запись останется как есть.
        Ok(parsed.unwrap_or_else(|_| Self::unparsed(&written.text, written.kind)))
    }
}
