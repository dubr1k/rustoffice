//! Ячейки листа: значения, формулы и сохранённые результаты.

use std::collections::HashMap;
use std::sync::Arc;

use ro_calc::{
    Annotation, Cell, CellKey, ErrorKind, Formula, FormulaKind, MAX_COLUMNS, MAX_ROWS, Range,
    SheetId, Value,
};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::{Language, Phrase};
use ro_opc::ns;
use ro_sheets::{SortBarrier, StyleId, Workbook};

use super::metadata::Metadata;
use super::rich::RichValues;
use super::strings::{Strings, is_rich, reading, string_text};
use super::{LoadedFormulas, number, position};
use crate::XlsxError;

const RICH: Phrase = Phrase::new(
    "текст, части которого оформлены по-разному",
    "text with formatting inside the cell",
);
const LINKED: Phrase = Phrase::new(
    "рисунок в ячейке или связанные данные",
    "a picture in the cell or linked data",
);
const DATA_TABLE: Phrase = Phrase::new("таблица данных «что если»", "a what-if data table");

/// Ячейка так, как она записана в файле.
pub(crate) struct RawCell {
    pub node: NodeId,
    pub cell: Cell,
    pub style: StyleId,
    pub formula: Option<NodeId>,
    /// `None`, если значения нет.
    pub value: Option<Value>,
    /// Номер метаданных `cm`.
    pub metadata: Option<u32>,
    /// Номер метаданных значения `vm`: поля и формат.
    pub rich: Option<u32>,
    /// Номер общей строки.
    pub shared: Option<usize>,
    /// Чтение японского текста.
    pub reading: Option<Arc<str>>,
    /// Содержимое, которое потеряется, если записать значение в другом месте.
    pub fragile: Option<Phrase>,
}

/// Атрибуты одной ячейки без повторных проходов по тегу.
pub(crate) fn raw_cell(
    tree: &XmlTree,
    node: NodeId,
    row: u32,
    next_column: u32,
    strings: &Strings,
) -> RawCell {
    let (mut reference, mut kind, mut style, mut metadata) = (None, None, 0, None);
    let (mut fragile, mut rich) = (None, None);
    for attribute in tree.attributes(node) {
        match attribute.local {
            "r" => reference = Some(attribute.value),
            "t" => kind = Some(attribute.value),
            "s" => style = attribute.value.parse().unwrap_or(0),
            "cm" => metadata = attribute.value.parse().ok(),
            "vm" => {
                fragile = Some(LINKED);
                rich = attribute.value.parse().ok();
            }
            _ => {}
        }
    }
    let (mut formula, mut text, mut inline) = (None, None, None);
    for child in tree.elements(node) {
        match tree.local_name(child) {
            "f" => formula = Some(child),
            "v" => text = Some(child),
            "is" => inline = Some(child),
            "extLst" => fragile = Some(LINKED),
            _ => {}
        }
    }
    let shared = match kind.as_deref() {
        Some("s") => text.and_then(|node| tree.text(node).trim().parse().ok()),
        _ => None,
    };
    let has_runs = match kind.as_deref() {
        Some("s") => shared.is_some_and(|index| strings.is_rich(index)),
        Some("inlineStr") => inline.is_some_and(|node| is_rich(tree, node)),
        _ => false,
    };
    if has_runs {
        fragile = Some(RICH);
    }
    let value = value(tree, kind.as_deref(), text, inline, strings);
    let reading = match (&value, inline) {
        (Some(Value::Text(text)), Some(node)) => reading(tree, node, text),
        _ => shared.and_then(|index| strings.reading(index)).cloned(),
    };
    RawCell {
        node,
        cell: position(reference.as_deref(), row, next_column),
        style: StyleId(style),
        formula,
        value,
        metadata,
        rich,
        shared,
        reading,
        fragile,
    }
}

fn value(
    tree: &XmlTree,
    kind: Option<&str>,
    text: Option<NodeId>,
    inline: Option<NodeId>,
    strings: &Strings,
) -> Option<Value> {
    if kind == Some("inlineStr") {
        return inline.map(|node| Value::text(string_text(tree, node)));
    }
    let raw = tree.text(text?);
    Some(match kind {
        Some("s") => Value::Text(strings.get(raw.trim().parse().ok()?)?),
        Some("str") => Value::text(crate::text::decode(&raw)),
        Some("b") => Value::Bool(matches!(raw.trim(), "1" | "true")),
        Some("e") => Value::Error(ErrorKind::parse(raw.trim()).unwrap_or(ErrorKind::Value)),
        Some("d") => Value::Number(iso_date(raw.trim())?),
        _ => Value::number(raw.trim().parse().ok()?),
    })
}

/// Дата ISO 8601 из книг в варианте Strict.
pub fn iso_date(text: &str) -> Option<f64> {
    let (date, time) = match text.split_once('T') {
        Some((date, time)) => (Some(date), Some(time)),
        None if text.contains(':') => (None, Some(text)),
        None => (Some(text), None),
    };
    let mut serial = 0.0;
    if let Some(date) = date {
        let mut parts = date.splitn(3, '-').map(|part| part.parse::<i64>().ok());
        serial += ro_calc::datetime::compose(parts.next()??, parts.next()??, parts.next()??)?;
    }
    if let Some(time) = time {
        let mut seconds = 0.0;
        let parts = time.trim_end_matches('Z').split(':');
        for (part, unit) in parts.zip([3600.0, 60.0, 1.0]) {
            seconds += part.parse::<f64>().ok()? * unit;
        }
        serial += seconds / 86_400.0;
    }
    Some(serial)
}

/// Обходит ячейки листа по порядку. Действие получает узел строки, её номер и
/// прочитанную ячейку.
pub(crate) fn for_each(
    tree: &XmlTree,
    strings: &Strings,
    mut action: impl FnMut(RawCell) -> Result<(), XlsxError>,
) -> Result<(), XlsxError> {
    let Some(data) = tree.child(tree.root(), ns::SHEET, "sheetData") else {
        return Ok(());
    };
    for (row, node) in rows(tree, data) {
        let mut next = 0;
        for child in tree.elements(node) {
            let cell = raw_cell(tree, child, row, next, strings);
            next = cell.cell.column + 1;
            if cell.cell.row < MAX_ROWS && cell.cell.column < MAX_COLUMNS {
                action(cell)?;
            }
        }
    }
    Ok(())
}

/// Строки листа с номерами от нуля.
pub(crate) fn rows(tree: &XmlTree, data: NodeId) -> impl Iterator<Item = (u32, NodeId)> + '_ {
    let mut next = 0;
    tree.elements(data).map(move |node| {
        let row = number::<u32>(tree, node, "r").map_or(next, |row| row.saturating_sub(1));
        next = row + 1;
        (row, node)
    })
}

/// Область массива и сохранённые в ней значения.
struct ArrayArea {
    owner: CellKey,
    range: Range,
    values: Vec<(Cell, Value)>,
}

pub(crate) struct Loader<'a> {
    pub workbook: &'a mut Workbook,
    pub strings: &'a Strings,
    pub metadata: &'a Metadata,
    pub rich: &'a RichValues,
    pub formulas: &'a mut LoadedFormulas,
}

impl Loader<'_> {
    pub fn load(&mut self, tree: &XmlTree, sheet: SheetId) -> Result<(), XlsxError> {
        let mut shared: HashMap<u32, CellKey> = HashMap::new();
        let mut arrays: Vec<ArrayArea> = Vec::new();
        let mut styles = Vec::new();
        let mut annotations = Vec::new();
        let strings = self.strings;
        let inherited = self.workbook.layout(sheet).is_some_and(|layout| {
            !layout.row_styles.is_empty() || !layout.column_styles.is_empty()
        });
        for_each(tree, strings, |mut raw| {
            let key = CellKey::new(sheet, raw.cell);
            if let (Some(vm), Some(value)) = (raw.rich, &raw.value) {
                // Для старых версий в ячейке записана ошибка, а не текст.
                let rich = self.rich.of(vm, value);
                if rich.is_entity() {
                    raw.value = Some(rich.plain().clone());
                }
                annotations.push((key, Annotation::Rich(rich)));
            } else if let Some(reading) = raw.reading.take() {
                annotations.push((key, Annotation::Reading(reading)));
            }
            // Стиль строки или столбца не действует на ячейку с собственной записью.
            if raw.style != StyleId::default() || raw.value.is_none() || inherited {
                styles.push((raw.cell, raw.style));
            }
            if let Some(reason) = raw.fragile {
                self.workbook.barriers.push(SortBarrier {
                    sheet,
                    range: Some(Range::cell(raw.cell)),
                    content: raw.value.clone(),
                    reason,
                });
            }
            let Some(node) = raw.formula else {
                if let Some(value) = raw.value {
                    let owner = arrays.iter_mut().find(|area| area.range.contains(raw.cell));
                    match owner {
                        Some(area) => area.values.push((raw.cell, value)),
                        None => self.workbook.book.load_value(key, value)?,
                    }
                }
                return Ok(());
            };
            let (formula, range) = self.formula(tree, node, key, raw.metadata, &mut shared);
            self.formulas.insert(key, Arc::clone(&formula));
            self.workbook.book.load_formula(key, formula, raw.value)?;
            if let Some(range) = range {
                arrays.push(ArrayArea {
                    owner: key,
                    range,
                    values: Vec::new(),
                });
            }
            Ok(())
        })?;
        for area in arrays {
            self.workbook
                .book
                .load_spilled(area.owner, area.range, &area.values);
        }
        for (key, annotation) in annotations {
            self.workbook.book.annotate(key, Arc::new(annotation));
        }
        if let Some(layout) = self
            .workbook
            .layouts
            .iter_mut()
            .find(|layout| layout.id == sheet)
        {
            layout.styles = styles.into_iter().collect();
        }
        Ok(())
    }

    /// Формула и область её результата, если она занимает несколько ячеек.
    fn formula(
        &mut self,
        tree: &XmlTree,
        node: NodeId,
        key: CellKey,
        metadata: Option<u32>,
        shared: &mut HashMap<u32, CellKey>,
    ) -> (Arc<Formula>, Option<Range>) {
        let text = tree.text(node);
        let range = tree
            .attribute(node, "ref")
            .and_then(|text| Range::parse(&text));
        let book = &self.workbook.book;
        let parse = |text: &str, kind| {
            let formula = Formula::parse(&format!("={text}"), Language::English, kind, key.cell);
            match formula {
                Ok(formula) => book.with_dots(Arc::new(formula), key.sheet),
                Err(_) => Arc::new(Formula::unparsed(text, kind)),
            }
        };
        match tree.attribute(node, "t").as_deref() {
            Some("shared") => {
                let group = number::<u32>(tree, node, "si").unwrap_or(0);
                if !text.is_empty() {
                    shared.insert(group, key);
                    return (parse(&text, FormulaKind::Legacy), None);
                }
                let from = shared.get(&group).copied();
                let copied = from.and_then(|from| self.workbook.book.formula_for(from, key.cell));
                (
                    copied.unwrap_or_else(|| Arc::new(Formula::unparsed("", FormulaKind::Legacy))),
                    None,
                )
            }
            Some("array") => {
                let range = range.unwrap_or(Range::cell(key.cell));
                let dynamic = self.metadata.is_dynamic(metadata);
                let kind = if dynamic {
                    FormulaKind::Dynamic
                } else {
                    FormulaKind::Array {
                        rows: range.rows(),
                        columns: range.columns(),
                    }
                };
                (
                    parse(&text, kind),
                    Some(range).filter(|range| !range.is_single()),
                )
            }
            Some("dataTable") => {
                self.workbook.barriers.push(SortBarrier {
                    sheet: key.sheet,
                    range: Some(range.unwrap_or(Range::cell(key.cell))),
                    content: None,
                    reason: DATA_TABLE,
                });
                (
                    Arc::new(Formula::unparsed("TABLE()", FormulaKind::Legacy)),
                    None,
                )
            }
            _ => (parse(&text, FormulaKind::Legacy), None),
        }
    }
}
