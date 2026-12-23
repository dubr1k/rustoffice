//! Общее для всех частей: список изменений и имена листов до них.

use ro_calc::{Range, SheetId};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_text};
use ro_i18n::Phrase;
use ro_sheets::{SheetRule, StructureChange, rewrite_formula, rewrite_name};

use super::track::Track;
use crate::XlsxError;
use crate::read::SheetPart;

const UNREADABLE: Phrase = Phrase::new(
    "формула правила, имени или диаграммы, которую RustOffice не распознал",
    "a rule, name or chart formula that RustOffice did not understand",
);
const BAD_RANGE: Phrase = Phrase::new(
    "диапазон правила или объекта листа, который RustOffice не распознал",
    "a range of a sheet rule or object that RustOffice did not understand",
);

pub(super) struct Context<'a> {
    changes: &'a [StructureChange],
    /// Листы с именами, какими они были в исходном файле.
    sheets: &'a [SheetPart],
}

impl<'a> Context<'a> {
    pub fn new(changes: &'a [StructureChange], sheets: &'a [SheetPart]) -> Self {
        Self { changes, sheets }
    }

    pub fn sheets(&self) -> &'a [SheetPart] {
        self.sheets
    }

    pub fn track(&self, sheet: SheetId) -> Track {
        Track::new(self.changes, sheet)
    }

    pub fn old_name(&self, sheet: SheetId) -> &str {
        let known = self.sheets.iter().find(|known| known.id == sheet);
        known.map_or("", |known| known.name.as_str())
    }

    /// Имя листа после всех изменений.
    pub fn new_name(&self, sheet: SheetId) -> &str {
        let renamed = self.changes.iter().rev().find_map(|change| match change {
            StructureChange::Rename { sheet: id, to, .. } if *id == sheet => Some(to.as_str()),
            _ => None,
        });
        renamed.unwrap_or_else(|| self.old_name(sheet))
    }

    pub fn sheet_by_name(&self, name: &str) -> Option<SheetId> {
        let wanted = name.to_lowercase();
        let mut sheets = self.sheets.iter();
        sheets
            .find(|known| known.name.to_lowercase() == wanted)
            .map(|known| known.id)
    }

    /// Запись формулы после изменений.
    pub fn formula(&self, text: &str, home: Option<SheetId>) -> Result<String, XlsxError> {
        let home = home.map(|id| (id, self.old_name(id)));
        rewrite_formula(text, home, self.changes).ok_or(XlsxError::Unsupported(UNREADABLE))
    }

    /// Запись определённого имени после изменений.
    pub fn name(&self, text: &str, scope: Option<SheetId>) -> Result<String, XlsxError> {
        let scope = scope.map(|id| (id, self.old_name(id)));
        rewrite_name(text, scope, self.changes).ok_or(XlsxError::Unsupported(UNREADABLE))
    }

    pub fn rule(&self, rule: &SheetRule, home: SheetId) -> Result<SheetRule, XlsxError> {
        rule.rewrite((home, self.old_name(home)), self.changes)
            .ok_or(XlsxError::Unsupported(UNREADABLE))
    }

    /// Обновляет формулу, записанную текстом элемента.
    pub fn text(
        &self,
        tree: &XmlTree,
        node: NodeId,
        home: Option<SheetId>,
        patch: &mut Patch,
    ) -> Result<(), XlsxError> {
        let text = tree.text(node);
        if !text.trim().is_empty() {
            set_text(tree, node, &self.formula(&text, home)?, patch);
        }
        Ok(())
    }

    /// Обновляет формулу в атрибуте.
    pub fn attribute(
        &self,
        tree: &XmlTree,
        node: NodeId,
        name: &str,
        home: Option<SheetId>,
        patch: &mut Patch,
    ) -> Result<(), XlsxError> {
        if let Some(text) = tree.attribute(node, name)
            && !text.trim().is_empty()
        {
            set(tree, node, name, &self.formula(&text, home)?, patch);
        }
        Ok(())
    }
}

/// Меняет атрибут, только если значение другое.
pub(super) fn set(tree: &XmlTree, node: NodeId, name: &str, value: &str, patch: &mut Patch) {
    if tree.attribute(node, name).as_deref() != Some(value) {
        patch.set_attribute(tree, node, name, Some(value));
    }
}

/// Меняет текст элемента, только если он другой.
pub(super) fn set_text(tree: &XmlTree, node: NodeId, text: &str, patch: &mut Patch) {
    if let Some(inner) = tree.inner(node)
        && tree.text(node) != text
    {
        patch.replace(inner, escape_text(text));
    }
}

/// Так записана область, ячейки которой удалили.
pub(super) const LOST: &str = "#REF!";

/// Области, записанные через пробел.
pub(super) fn ranges(text: &str) -> Result<Vec<Range>, XlsxError> {
    text.split_whitespace()
        .map(|part| Range::parse(part).ok_or(XlsxError::Unsupported(BAD_RANGE)))
        .collect()
}

pub(super) fn join(ranges: &[Range]) -> String {
    let parts: Vec<String> = ranges.iter().map(Range::to_string).collect();
    parts.join(" ")
}

/// Новая запись областей. `None`, если ни одной не осталось.
pub(super) fn moved(text: &str, track: &Track) -> Result<Option<String>, XlsxError> {
    // Область уже потеряна: двигать нечего.
    if text.trim() == LOST {
        return Ok(Some(text.to_owned()));
    }
    let left: Vec<Range> = ranges(text)?
        .into_iter()
        .filter_map(|range| track.range(range))
        .collect();
    Ok((!left.is_empty()).then(|| join(&left)))
}
