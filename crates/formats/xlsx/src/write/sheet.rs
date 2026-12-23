//! Сравнение листа с исходным и замена изменившихся ячеек.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use ro_calc::{Cell, CellKey, CellView, Formula, FormulaKind, MAX_COLUMNS, Range, Value};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_text};
use ro_opc::ns;
use ro_sheets::{SheetLayout, Workbook};

use super::cell::{CellXml, file_value};
use super::{Changes, after, columns, panes};
use crate::read::cells::{RawCell, raw_cell, rows};
use crate::read::sheet::read_layout;
use crate::read::strings::Strings;
use crate::read::{SheetPart, flag, number};
use crate::{XlsxError, XlsxFile};

struct SheetWriter<'a> {
    file: &'a XlsxFile,
    workbook: &'a Workbook,
    layout: &'a SheetLayout,
    tree: &'a XmlTree,
    strings: &'a Strings,
    dynamic: Option<u32>,
    changes: &'a mut Changes,
    data: NodeId,
    /// Индекс нужен только при встрече зависимой ячейки общей формулы.
    masters: OnceCell<HashMap<u32, CellKey>>,
    /// Крайняя добавленная ячейка.
    extent: Option<Range>,
    /// Изменился набор скрытых строк. Иначе атрибуты hidden не трогаем.
    rows_changed: bool,
}

/// Появилась ли формула, которую файл должен пометить динамическим массивом.
pub(super) fn needs_dynamic(file: &XlsxFile, workbook: &Workbook) -> bool {
    workbook.book.sheets().iter().any(|sheet| {
        sheet.formulas().any(|(cell, formula)| {
            let key = CellKey::new(sheet.id, cell);
            !is_loaded(file, key, formula) && workbook.book.needs_array(key)
        })
    })
}

fn is_loaded(file: &XlsxFile, key: CellKey, formula: &Arc<Formula>) -> bool {
    let known = file.formulas.get(&key);
    known.is_some_and(|known| Arc::ptr_eq(known, formula) || known == formula)
}

pub(super) fn changes(
    file: &XlsxFile,
    workbook: &Workbook,
    sheet: &SheetPart,
    tree: &XmlTree,
    strings: &Strings,
    dynamic: Option<u32>,
    changes: &mut Changes,
) -> Result<Patch, XlsxError> {
    let mut patch = Patch::new();
    let Some(layout) = workbook.layout(sheet.id) else {
        return Ok(patch);
    };
    let root = tree.root();
    let Some(data) = tree.child(root, ns::SHEET, "sheetData") else {
        return Ok(patch);
    };
    if sheet.rewrite_filter || layout.filter != sheet.filter {
        super::filter::write(tree, layout.filter.as_ref(), &mut patch, workbook, sheet.id);
    }
    let known_rows = rows(tree, data)
        .filter(|(_, node)| flag(tree, *node, "hidden") == Some(true))
        .map(|(row, _)| row);
    let hidden_rows = workbook.book.sheet(sheet.id).map(|sheet| {
        let filtered = sheet.filtered_rows.iter();
        filtered.chain(&sheet.hidden_rows).copied().collect()
    });
    let known_rows: BTreeSet<u32> = known_rows.collect();
    let mut known = SheetLayout::new(layout.id);
    let digit = crate::read::digit(workbook);
    read_layout(tree, &mut known, digit);
    let mut writer = SheetWriter {
        rows_changed: hidden_rows.is_some_and(|rows: BTreeSet<u32>| rows != known_rows),
        file,
        workbook,
        layout,
        tree,
        strings,
        dynamic,
        changes,
        data,
        masters: OnceCell::new(),
        extent: None,
    };
    writer.data(&mut patch);
    let extent = writer.extent;
    panes::write(tree, known.frozen, layout, &mut patch);
    columns::write(tree, &known, layout, digit, &mut patch);
    super::merges::write(tree, layout, &mut patch);
    if let Some(extent) = extent {
        update_dimension(tree, extent, &mut patch);
    }
    Ok(patch)
}

fn masters(tree: &XmlTree, data: NodeId, layout: &SheetLayout) -> HashMap<u32, CellKey> {
    let mut output = HashMap::new();
    for (row, node) in rows(tree, data) {
        let mut next = 0;
        for child in tree.elements(node) {
            let cell = match tree.attribute(child, "r") {
                Some(text) => Cell::parse(&text).unwrap_or(Cell::new(row, next)),
                None => Cell::new(row, next),
            };
            next = cell.column + 1;
            let Some(formula) = tree.child(child, ns::SHEET, "f") else {
                continue;
            };
            if tree.attribute(formula, "t").as_deref() == Some("shared")
                && !tree.text(formula).is_empty()
                && let Some(group) = number(tree, formula, "si")
            {
                output.insert(group, CellKey::new(layout.id, cell));
            }
        }
    }
    output
}

fn update_dimension(tree: &XmlTree, extent: Range, patch: &mut Patch) {
    let Some(node) = tree.child(tree.root(), ns::SHEET, "dimension") else {
        return;
    };
    let known = tree
        .attribute(node, "ref")
        .and_then(|text| Range::parse(&text));
    let Some(known) = known else { return };
    let union = Range::new(
        Cell::new(
            known.start.row.min(extent.start.row),
            known.start.column.min(extent.start.column),
        ),
        Cell::new(
            known.end.row.max(extent.end.row),
            known.end.column.max(extent.end.column),
        ),
    );
    if union != known {
        patch.set_attribute(tree, node, "ref", Some(&union.to_string()));
    }
}

/// values() обходит все записи листа, включая формулы без готового результата.
/// У пустой ячейки может быть только оформление.
pub(super) fn occupied(sheets: &[(&Workbook, &SheetLayout)]) -> Vec<Cell> {
    let mut cells = Vec::new();
    for (workbook, layout) in sheets {
        let sheet = workbook.book.sheet(layout.id);
        let count = sheet.map_or(0, |sheet| sheet.cell_count());
        cells.reserve(count + layout.styles.len());
        if let Some(sheet) = sheet {
            cells.extend(sheet.values().map(|(cell, _)| cell));
        }
        cells.extend(layout.styles.keys().copied());
    }
    cells.sort_unstable();
    cells.dedup();
    cells
}

impl SheetWriter<'_> {
    fn data(&mut self, patch: &mut Patch) {
        let tree = self.tree;
        let data = self.data;
        let prefix = tree.prefix(data);
        let cells = occupied(&[(self.workbook, self.layout)]);
        let mut pending = self.occupied_rows(&cells).into_iter().peekable();
        let mut added = String::new();
        for (row, node) in rows(tree, data) {
            // Новые строки встают перед следующей существующей.
            let mut before = String::new();
            while let Some((index, cells)) = pending.next_if(|(index, _)| *index < row) {
                before.push_str(&self.new_row(prefix, index, cells));
            }
            if !before.is_empty() {
                patch.insert(tree.span(node).start, before);
            }
            let cells = pending
                .next_if(|(index, _)| *index == row)
                .map(|(_, cells)| cells)
                .unwrap_or_default();
            self.row(node, row, cells, patch);
        }
        for (index, cells) in pending {
            added.push_str(&self.new_row(prefix, index, cells));
        }
        if added.is_empty() {
            return;
        }
        match tree.inner(data) {
            Some(inner) => patch.insert(inner.end, added),
            None => {
                let name = tree.qualified_name(data);
                patch.replace(tree.span(data), format!("<{name}>{added}</{name}>"));
            }
        }
    }

    /// Строки с содержимым, оформлением или собственной высотой.
    fn occupied_rows<'a>(&self, cells: &'a [Cell]) -> BTreeMap<u32, &'a [Cell]> {
        let mut output: BTreeMap<_, _> = cells
            .chunk_by(|a, b| a.row == b.row)
            .map(|row| (row[0].row, row))
            .collect();
        for row in self.layout.heights.keys() {
            output.entry(*row).or_default();
        }
        if self.rows_changed
            && let Some(sheet) = self.workbook.book.sheet(self.layout.id)
        {
            for row in sheet.filtered_rows.iter().chain(&sheet.hidden_rows) {
                output.entry(*row).or_default();
            }
        }
        output
    }

    fn hidden(&self, row: u32) -> bool {
        self.workbook
            .book
            .sheet(self.layout.id)
            .is_some_and(|sheet| {
                sheet.hidden_rows.contains(&row) || sheet.filtered_rows.contains(&row)
            })
    }

    fn new_row(&mut self, prefix: &str, row: u32, cells: &[Cell]) -> String {
        let cells: String = cells.iter().filter_map(|cell| self.added(*cell)).collect();
        let height = self.layout.heights.get(&row);
        let hidden = self.hidden(row);
        if cells.is_empty() && height.is_none() && !hidden {
            return String::new();
        }
        let height = height.map_or(String::new(), |height| {
            format!(" ht=\"{height}\" customHeight=\"1\"")
        });
        let hidden = if hidden { r#" hidden="1""# } else { "" };
        let number = row + 1;
        format!("<{prefix}row r=\"{number}\"{height}{hidden}>{cells}</{prefix}row>")
    }

    fn row(&mut self, node: NodeId, row: u32, cells: &[Cell], patch: &mut Patch) {
        let tree = self.tree;
        self.height(node, row, patch);
        if self.rows_changed {
            let hidden = self.hidden(row);
            if hidden != (flag(tree, node, "hidden") == Some(true)) {
                patch.set_attribute(tree, node, "hidden", hidden.then_some("1"));
            }
        }
        let mut columns = cells.iter().map(|cell| cell.column).peekable();
        let mut next = 0;
        let mut grown = false;
        for child in tree.elements(node) {
            let raw = raw_cell(tree, child, row, next, self.strings);
            next = raw.cell.column + 1;
            let mut before = String::new();
            while let Some(column) = columns.next_if(|column| *column < raw.cell.column) {
                before.push_str(&self.added(Cell::new(row, column)).unwrap_or_default());
            }
            if !before.is_empty() {
                grown = true;
                patch.insert(tree.span(child).start, before);
            }
            columns.next_if(|column| *column == raw.cell.column);
            match self.existing(&raw) {
                Some(xml) if xml.is_empty() => patch.delete(tree.span(child)),
                Some(xml) => patch.replace(tree.span(child), xml),
                None => {}
            }
        }
        let rest: String = columns
            .filter_map(|column| self.added(Cell::new(row, column)))
            .collect();
        if !rest.is_empty() {
            grown = true;
            match tree.inner(node) {
                Some(inner) => patch.insert(inner.end, rest),
                None => {
                    let end = tree.span(node).end;
                    let name = tree.qualified_name(node);
                    patch.replace(end - 2..end, format!(">{rest}</{name}>"));
                    return;
                }
            }
        }
        if grown {
            // Подсказка о занятых столбцах больше не верна, она необязательна.
            patch.set_attribute(tree, node, "spans", None);
        }
    }

    fn height(&self, node: NodeId, row: u32, patch: &mut Patch) {
        let known = number::<f64>(self.tree, node, "ht");
        let wanted = self.layout.heights.get(&row).copied();
        if known != wanted {
            let text = wanted.map(|height| height.to_string());
            patch.set_attribute(self.tree, node, "ht", text.as_deref());
            patch.set_attribute(self.tree, node, "customHeight", wanted.map(|_| "1"));
        }
    }

    /// Ячейка, которой нет в файле.
    fn added(&mut self, cell: Cell) -> Option<String> {
        if cell.column >= MAX_COLUMNS {
            return None;
        }
        let key = CellKey::new(self.layout.id, cell);
        let view = self.workbook.book.view(key);
        let styled = self.layout.styles.contains_key(&cell);
        if view.formula.is_none() && view.value.is_blank() && !styled {
            return None;
        }
        let extent = self.extent.unwrap_or(Range::cell(cell));
        self.extent = Some(Range::new(
            Cell::new(
                extent.start.row.min(cell.row),
                extent.start.column.min(cell.column),
            ),
            Cell::new(
                extent.end.row.max(cell.row),
                extent.end.column.max(cell.column),
            ),
        ));
        Some(self.build(key, &view, None))
    }

    /// `None` означает, что ячейка не изменилась.
    fn existing(&mut self, raw: &RawCell) -> Option<String> {
        let key = CellKey::new(self.layout.id, raw.cell);
        let view = self.workbook.book.view(key);
        let known = raw.value.clone().unwrap_or(Value::Blank);
        let same_formula = match &view.formula {
            Some(formula) => raw.formula.is_some() && is_loaded(self.file, key, formula),
            None => raw.formula.is_none(),
        };
        let rich = self.workbook.book.rich(key);
        let same_rich = raw.value.is_none() || rich.and_then(|rich| rich.origin()) == raw.rich;
        // Текст сущности в файле лежит отдельно, в ячейке — запасное значение.
        let same_entity = raw.rich.is_some() && rich.is_some_and(|rich| rich.is_entity());
        let same_value = same_rich
            && self.workbook.book.reading(key) == raw.reading.as_ref()
            && (same_entity || view.value == known || file_value(&view.value) == known);
        let same_style = self.layout.style(raw.cell) == raw.style;
        let same_source = !self.lost_master(raw) && !self.resized(raw, key);
        if same_formula && same_value && same_style && same_source {
            return None;
        }
        if view.formula.is_none() && view.value.is_blank() && self.layout.style(raw.cell).0 == 0 {
            self.note(key, raw.formula.is_some(), &view, true);
            return Some(String::new());
        }
        self.note(
            key,
            raw.formula.is_some() != view.formula.is_some(),
            &view,
            !same_value,
        );
        Some(self.build(key, &view, Some((raw, same_formula))))
    }

    fn note(&mut self, key: CellKey, formulas: bool, view: &CellView, value: bool) {
        self.changes.formulas |= formulas;
        self.changes.computed |= view.formula.is_some();
        if value {
            self.changes.cells.insert(key);
        }
    }

    /// Группа, к которой относится ячейка, потеряла первую формулу.
    fn lost_master(&self, raw: &RawCell) -> bool {
        let Some(node) = raw.formula else {
            return false;
        };
        if self.tree.attribute(node, "t").as_deref() != Some("shared")
            || !self.tree.text(node).is_empty()
        {
            return false;
        }
        let master = number::<u32>(self.tree, node, "si").and_then(|group| {
            self.masters
                .get_or_init(|| masters(self.tree, self.data, self.layout))
                .get(&group)
        });
        master.is_some_and(|master| {
            let formula = self.workbook.book.formula(*master);
            !formula.is_some_and(|formula| is_loaded(self.file, *master, formula))
        })
    }

    /// Область результата массива стала другой.
    fn resized(&self, raw: &RawCell, key: CellKey) -> bool {
        let Some(node) = raw.formula else {
            return false;
        };
        self.tree.attribute(node, "t").as_deref() == Some("array")
            && self.tree.attribute(node, "ref").as_deref() != Some(&self.array_range(key))
    }

    fn array_range(&self, key: CellKey) -> String {
        let range = self.workbook.book.spill_range(key);
        range.unwrap_or(Range::cell(key.cell)).to_string()
    }

    fn build(&mut self, key: CellKey, view: &CellView, raw: Option<(&RawCell, bool)>) -> String {
        if raw.is_none() {
            self.note(key, view.formula.is_some(), view, true);
        }
        let prefix = self.tree.prefix(self.tree.root());
        let mut metadata = None;
        let formula = match (&view.formula, raw) {
            (None, _) => String::new(),
            (Some(_), Some((raw, true))) if !self.lost_master(raw) => {
                metadata = raw.metadata;
                self.kept_formula(raw, key)
            }
            (Some(formula), _) => {
                if self.workbook.book.needs_array(key) {
                    metadata = self.dynamic;
                }
                self.formula(prefix, key, formula, metadata.is_some())
            }
        };
        let rich = self.workbook.book.rich(key);
        let origin = rich.and_then(|rich| rich.origin());
        let raw_value = raw.and_then(|(raw, _)| raw.value.as_ref().filter(|_| raw.rich == origin));
        let value = match rich {
            // Excel кладёт в ячейку ошибку для версий, не знающих о полях.
            Some(rich) if rich.is_entity() && origin.is_some() => {
                let known = raw_value.cloned();
                known.unwrap_or(Value::Error(ro_calc::ErrorKind::Value))
            }
            _ => file_value(&view.value),
        };
        let shared = match &value {
            Value::Text(text) => {
                let reading = self.workbook.book.reading(key);
                // Прежняя строка сохраняет оформление внутри текста.
                let same = raw.filter(|(raw, _)| {
                    raw.value.as_ref() == Some(&value) && raw.reading.as_ref() == reading
                });
                let same = same.and_then(|(raw, _)| raw.shared);
                same.or_else(|| self.strings.find(text, reading.map(AsRef::as_ref)))
            }
            _ => None,
        };
        let (extra, tail) = raw.map(|(raw, _)| self.extra(raw)).unwrap_or_default();
        CellXml {
            prefix,
            cell: key.cell,
            style: self.layout.style(key.cell).0,
            extra,
            formula,
            metadata,
            rich: origin,
            shared,
            tail: &tail,
        }
        .build(&value)
    }

    fn extra(&self, raw: &RawCell) -> (String, String) {
        let tree = self.tree;
        // `cm` и `vm` записываются отдельно: они относятся к содержимому.
        let attributes = tree
            .attributes(raw.node)
            .into_iter()
            .filter(|attribute| !matches!(attribute.local, "r" | "s" | "t" | "cm" | "vm"))
            .map(|attribute| tree.source()[attribute.full_range].to_owned())
            .collect();
        let tail = tree
            .elements(raw.node)
            .filter(|node| tree.local_name(*node) == "extLst")
            .map(|node| tree.raw(node))
            .collect();
        (attributes, tail)
    }

    fn kept_formula(&self, raw: &RawCell, key: CellKey) -> String {
        let Some(node) = raw.formula else {
            return String::new();
        };
        let tree = self.tree;
        let text = tree.raw(node).to_owned();
        if !self.resized(raw, key) {
            return text;
        }
        let range = tree
            .attributes(node)
            .into_iter()
            .find(|attribute| attribute.local == "ref")
            .map(|attribute| attribute.value_range);
        let start = tree.span(node).start;
        match range {
            Some(range) => {
                let mut text = text;
                text.replace_range(
                    range.start - start..range.end - start,
                    &self.array_range(key),
                );
                text
            }
            None => text,
        }
    }

    fn formula(&self, prefix: &str, key: CellKey, formula: &Formula, dynamic: bool) -> String {
        let text = escape_text(&formula.for_file());
        let attributes = match formula.kind {
            FormulaKind::Array { rows, columns } => {
                let last = Cell::new(key.cell.row + rows - 1, key.cell.column + columns - 1);
                format!(" t=\"array\" ref=\"{}\"", Range::new(key.cell, last))
            }
            FormulaKind::Dynamic if dynamic => {
                format!(" t=\"array\" ref=\"{}\"", self.array_range(key))
            }
            _ => String::new(),
        };
        format!("<{prefix}f{attributes}>{text}</{prefix}f>")
    }
}

/// Место нового элемента `cols` по схеме листа.
pub(super) fn columns_place(tree: &XmlTree) -> usize {
    after(
        tree,
        &["sheetPr", "dimension", "sheetViews", "sheetFormatPr"],
    )
}
