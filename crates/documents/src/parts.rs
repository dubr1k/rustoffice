//! Сравнение двух файлов по частям.

use std::collections::BTreeSet;
use std::sync::Arc;

use ro_codecs::Limits;
use ro_opc::Package;

use crate::{DocumentError, DocumentKind};

/// Чем копия отличается от исходника на уровне файла.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartChanges {
    /// Части, перенесённые байт в байт.
    pub unchanged: usize,
    pub changed: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// Сравнивает части пакета Office. У PDF частью считается исходный файл
/// целиком: правка только дописывается в конец. Markdown и LaTeX — одна часть.
pub fn part_changes(
    kind: DocumentKind,
    before: &Arc<[u8]>,
    after: &Arc<[u8]>,
    limits: Limits,
) -> Result<PartChanges, DocumentError> {
    let mut output = PartChanges::default();
    if let DocumentKind::Markdown | DocumentKind::Latex | DocumentKind::Pdf = kind {
        let is_kept = match kind {
            DocumentKind::Pdf => after.starts_with(before),
            _ => after == before,
        };
        if is_kept {
            output.unchanged = 1;
        } else {
            output.changed.push("document".into());
        }
        return Ok(output);
    }
    let before = Package::open(Arc::clone(before), limits)?;
    let after = Package::open(Arc::clone(after), limits)?;
    let names: BTreeSet<&str> = before.part_names().chain(after.part_names()).collect();
    for name in names {
        let list = match (before.contains(name), after.contains(name)) {
            (true, true) if before.part(name)? == after.part(name)? => {
                output.unchanged += 1;
                continue;
            }
            (true, true) => &mut output.changed,
            (false, _) => &mut output.added,
            (_, false) => &mut output.removed,
        };
        list.push(name.to_owned());
    }
    Ok(output)
}
