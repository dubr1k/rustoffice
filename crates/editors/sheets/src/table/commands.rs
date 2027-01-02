//! Команды таблиц: создать, изменить размер, итоги, стиль, вернуть в диапазон.

use std::sync::Arc;

use ro_calc::syntax::StructureEdit;
use ro_calc::{BookError, Cell, CellKey, Range, SheetId, Table, Value};
use ro_i18n::Phrase;

use super::{SheetTable, TableLook, TotalKind};
use crate::commands::limit;
use crate::{Content, EditError, Operation, Selection, SheetsTransaction, Workbook};

pub(super) const LINKED: Phrase = Phrase::new(
    "таблица связана с запросом или срезом, её строение менять нельзя",
    "the table is linked to a query or a slicer, its structure cannot be changed",
);
const MERGED: Phrase = Phrase::new(
    "в таблице Excel не бывает объединённых ячеек, сначала разделите их",
    "a table cannot contain merged cells, split them first",
);
const FILTERED: Phrase = Phrase::new(
    "на этих ячейках стоит фильтр листа, сначала снимите его",
    "the sheet filter covers these cells, clear it first",
);
const SPILLED: Phrase = Phrase::new(
    "формулы, результат которых занимает несколько ячеек, в таблицу не входят",
    "formulas whose result takes several cells cannot be inside a table",
);
const EMPTY: Phrase = Phrase::new(
    "выделите заполненные ячейки или ячейку внутри них",
    "select filled cells or a cell inside them",
);
const CORNER: Phrase = Phrase::new(
    "левый верхний угол таблицы должен остаться на месте",
    "the top left corner of the table must stay in place",
);
const NO_ROOM: Phrase = Phrase::new(
    "строка итогов попала бы на заполненные ячейки, сначала уберите её",
    "the totals row would land on filled cells, hide it first",
);
const NO_TOTALS: Phrase = Phrase::new(
    "сначала включите строку итогов таблицы",
    "turn on the totals row of the table first",
);

/// Правка существующей таблицы.
#[derive(Debug, Clone, PartialEq)]
pub enum TableEdit {
    Rename(String),
    /// Новая область вместе с заголовком и строкой итогов.
    Resize(Range),
    Style(Option<String>),
    FirstColumn(bool),
    LastColumn(bool),
    BandedRows(bool),
    BandedColumns(bool),
    /// Показывает или убирает строку итогов.
    Totals(bool),
    /// Итог столбца листа. `None` очищает ячейку.
    Total {
        column: u32,
        kind: Option<TotalKind>,
    },
    /// Превращает таблицу в обычные ячейки.
    ToRange,
}

fn set(name: Option<&str>, table: Option<SheetTable>) -> Operation {
    Operation::SetTable {
        name: name.map(str::to_owned),
        table: table.map(Box::new),
        undo: None,
    }
}

fn row_of(range: Range, row: u32) -> Range {
    Range::new(
        Cell::new(row, range.start.column),
        Cell::new(row, range.end.column),
    )
}

fn whole(sheet: SheetId, range: Range) -> Selection {
    Selection {
        sheet,
        active: range.start,
        anchor: range.end,
    }
}

impl Workbook {
    /// Создаёт таблицу. Одна ячейка означает связную область вокруг неё.
    /// Без `has_header` заголовок определяется по содержимому, а если его нет,
    /// над данными вставляется строка с названиями столбцов.
    pub fn add_table(
        &self,
        selection: &Selection,
        name: Option<&str>,
        has_header: Option<bool>,
        style: Option<&str>,
    ) -> Result<SheetsTransaction, EditError> {
        let sheet = selection.sheet;
        let data = self.book.sheet(sheet).ok_or(BookError::UnknownSheet)?;
        let chosen = selection.range();
        let mut range = match chosen.is_single() {
            true => data.region(selection.active),
            false => self.used(sheet, chosen).ok_or(EditError::Rule(EMPTY))?,
        };
        limit(range)?;
        if self.occupied(sheet, range).is_empty() {
            return Err(EditError::Rule(EMPTY));
        }
        let has_header =
            has_header.unwrap_or_else(|| range.rows() == 1 || self.has_header(sheet, range));
        if has_header && range.rows() == 1 {
            // Таблице нужна хотя бы одна строка данных, пусть и пустая.
            range.end.row += 1;
        }
        self.check_place(sheet, range)?;
        let mut operations = Vec::new();
        let columns = if has_header {
            let row = row_of(range, range.start.row);
            self.read_titles(sheet, row, &[], &mut operations)
        } else {
            let edit = StructureEdit::InsertRows {
                at: range.start.row,
                count: 1,
            };
            operations = self.edit_structure(sheet, edit)?.operations;
            let base = self.book.environment.language.pick("Столбец", "Column");
            let row = row_of(range, range.start.row);
            range.end.row += 1;
            let titles = (1..=range.columns()).map(|number| format!("{base}{number}"));
            let titles = titles.map(|name| ro_calc::TableColumn { name });
            let columns: Vec<_> = titles.collect();
            for (cell, column) in row.cells().zip(&columns) {
                operations.push(Operation::SetCell {
                    key: CellKey::new(sheet, cell),
                    content: Content::Value(Value::Text(column.name.as_str().into())),
                });
            }
            columns
        };
        let name = match name {
            Some(name) => name.trim().to_owned(),
            None => self.free_table_name(),
        };
        let mut look = TableLook::new(&name);
        if let Some(style) = style {
            look.style = Some(style.to_owned());
        }
        let table = Table {
            name,
            sheet,
            range,
            columns,
            has_header: true,
            has_totals: false,
            is_filtered: false,
        };
        operations.push(set(None, Some(SheetTable { table, look })));
        let label = Phrase::new("Новая таблица", "New table");
        Ok(SheetsTransaction::new(label, operations).select(whole(sheet, range)))
    }

    fn free_table_name(&self) -> String {
        let base = self.book.environment.language.pick("Таблица", "Table");
        let mut names = (1..).map(|number: u32| format!("{base}{number}"));
        let free = names.find(|name| self.book.is_free_name(name));
        free.unwrap_or_default()
    }

    /// Может ли здесь стоять таблица.
    fn check_place(&self, sheet: SheetId, range: Range) -> Result<(), EditError> {
        self.check_rules_lock(sheet)?;
        let layout = self.layout(sheet).ok_or(BookError::UnknownSheet)?;
        let is_over = |known: &Range| known.intersection(&range).is_some();
        if layout.merged.iter().any(is_over) {
            return Err(EditError::Rule(MERGED));
        }
        if self.has_pivot(sheet, range) {
            return Err(EditError::Locked(crate::pivot::PIVOT_CELLS));
        }
        if layout
            .filter
            .as_ref()
            .is_some_and(|own| is_over(&own.range))
        {
            return Err(EditError::Rule(FILTERED));
        }
        let mut keys = self.occupied(sheet, range).into_iter();
        if keys.any(|key| self.book.view(key).spilled_from.is_some()) {
            return Err(EditError::Rule(SPILLED));
        }
        Ok(())
    }

    /// Меняет таблицу с именем `name`.
    pub fn edit_table(&self, name: &str, edit: &TableEdit) -> Result<SheetsTransaction, EditError> {
        let known = self.table(name);
        let known = known.ok_or_else(|| BookError::InvalidName(name.to_owned()))?;
        let name = known.table.name.clone();
        let (sheet, range) = (known.table.sheet, known.table.range);
        let is_structure = matches!(
            edit,
            TableEdit::Resize(_) | TableEdit::Totals(_) | TableEdit::ToRange
        );
        if is_structure && known.look.is_linked {
            return Err(EditError::Rule(LINKED));
        }
        let mut new = known.clone();
        let mut selected = whole(sheet, range);
        let label = match edit {
            TableEdit::Rename(title) => {
                new.table.name = title.trim().to_owned();
                Phrase::new("Имя таблицы", "Table name")
            }
            TableEdit::Style(style) => {
                new.look.style.clone_from(style);
                Phrase::new("Стиль таблицы", "Table style")
            }
            TableEdit::FirstColumn(is_on)
            | TableEdit::LastColumn(is_on)
            | TableEdit::BandedRows(is_on)
            | TableEdit::BandedColumns(is_on) => {
                let flag = match edit {
                    TableEdit::FirstColumn(_) => &mut new.look.first_column,
                    TableEdit::LastColumn(_) => &mut new.look.last_column,
                    TableEdit::BandedRows(_) => &mut new.look.banded_rows,
                    _ => &mut new.look.banded_columns,
                };
                *flag = *is_on;
                Phrase::new("Стиль таблицы", "Table style")
            }
            TableEdit::ToRange => {
                let label = Phrase::new("Таблица в диапазон", "Convert to range");
                // Вид таблицы остаётся у ячеек, как в Excel.
                limit(range)?;
                let styles = range.cells().filter_map(|cell| {
                    let style = self.table_format(CellKey::new(sheet, cell))?;
                    Some((cell, style))
                });
                let styles: Vec<_> = styles.collect();
                let cells = styles.iter().map(|(cell, style)| (*cell, style));
                let mut operations = self.restyle_cells(sheet, cells, |style, format| {
                    self.put_style(style, format);
                });
                operations.push(set(Some(&name), None));
                return Ok(SheetsTransaction::new(label, operations).select(selected));
            }
            TableEdit::Total { column, kind } => {
                let operation = self.total(&known.table, *column, *kind)?;
                let label = Phrase::new("Итог столбца", "Column total");
                return Ok(SheetsTransaction::single(label, operation));
            }
            TableEdit::Resize(range) => {
                let operations = self.resized(&mut new, *range)?;
                selected = whole(sheet, *range);
                let label = Phrase::new("Размер таблицы", "Resize table");
                let mut all = vec![set(Some(&name), Some(new))];
                // Заголовки новых столбцов ставятся вместе с размером.
                all.extend(operations);
                return Ok(SheetsTransaction::new(label, all).select(selected));
            }
            TableEdit::Totals(is_on) => {
                let label = Phrase::new("Строка итогов", "Totals row");
                let operations = self.toggled_totals(new, *is_on)?;
                return Ok(SheetsTransaction::new(label, operations));
            }
        };
        let is_same = new == known;
        let operations = match is_same {
            true => Vec::new(),
            false => vec![set(Some(&name), Some(new))],
        };
        Ok(SheetsTransaction::new(label, operations).select(selected))
    }

    fn total(
        &self,
        table: &Table,
        column: u32,
        kind: Option<TotalKind>,
    ) -> Result<Operation, EditError> {
        if !table.has_totals {
            return Err(EditError::Rule(NO_TOTALS));
        }
        let index = column.checked_sub(table.range.start.column);
        let title = index.and_then(|index| table.columns.get(index as usize));
        let title = title.ok_or(EditError::SortColumn(column))?;
        let content = match kind {
            Some(kind) => Content::Formula(Arc::new(kind.formula(&table.name, &title.name))),
            None => Content::Value(Value::Blank),
        };
        Ok(Operation::SetCell {
            key: CellKey::new(table.sheet, Cell::new(table.range.end.row, column)),
            content,
        })
    }

    /// Правки ячеек для нового размера: заголовки и перенос строки итогов.
    fn resized(&self, new: &mut SheetTable, range: Range) -> Result<Vec<Operation>, EditError> {
        limit(range)?;
        let table = &mut new.table;
        let (sheet, old) = (table.sheet, table.range);
        if range.start != old.start {
            return Err(EditError::Rule(CORNER));
        }
        self.check_place(sheet, range)?;
        let mut operations = Vec::new();
        if table.has_totals && range.end != old.end {
            let target = row_of(range, range.end.row);
            if range.end.row != old.end.row && !self.occupied(sheet, target).is_empty() {
                return Err(EditError::Rule(NO_ROOM));
            }
            for from in row_of(old, old.end.row).cells() {
                let from = CellKey::new(sheet, from);
                let to = CellKey::new(sheet, Cell::new(range.end.row, from.cell.column));
                if from == to && range.contains(to.cell) {
                    continue;
                }
                let content = match self.book.formula_for(from, to.cell) {
                    Some(formula) => Content::Formula(formula),
                    None => Content::Value(self.book.value(from)),
                };
                if range.contains(to.cell) {
                    operations.push(Operation::SetCell { key: to, content });
                }
                operations.push(Operation::SetCell {
                    key: from,
                    content: Content::Value(Value::Blank),
                });
            }
        }
        let count = range.columns() as usize;
        table.columns.truncate(count);
        if table.columns.len() < count {
            let row = row_of(range, range.start.row);
            let mut titles = Vec::new();
            table.columns = self.read_titles(sheet, row, &table.columns, &mut titles);
            if table.has_header {
                operations.extend(titles);
            }
        }
        table.range = range;
        Ok(operations)
    }

    fn toggled_totals(
        &self,
        mut new: SheetTable,
        is_on: bool,
    ) -> Result<Vec<Operation>, EditError> {
        let SheetTable { table, .. } = &mut new;
        if table.has_totals == is_on {
            return Ok(Vec::new());
        }
        let (sheet, old) = (table.sheet, table.range);
        let name = table.name.clone();
        table.has_totals = is_on;
        if !is_on {
            let cells = row_of(old, old.end.row).cells();
            table.range.end.row -= 1;
            let mut operations = vec![set(Some(&name), Some(new))];
            operations.extend(cells.map(|cell| Operation::SetCell {
                key: CellKey::new(sheet, cell),
                content: Content::Value(Value::Blank),
            }));
            return Ok(operations);
        }
        let row = old.end.row + 1;
        let place = row_of(old, row);
        let mut tables = self.book.tables().iter();
        let is_taken = row >= ro_calc::MAX_ROWS
            || !self.occupied(sheet, place).is_empty()
            || tables.any(|own| own.sheet == sheet && own.range.intersection(&place).is_some());
        let mut operations = Vec::new();
        if is_taken {
            // Данные под таблицей сдвигаются вниз, а не затираются.
            let edit = StructureEdit::InsertRows { at: row, count: 1 };
            operations = self.edit_structure(sheet, edit)?.operations;
        } else {
            self.check_place(sheet, place)?;
        }
        table.range.end.row = row;
        let last = old.end.column;
        let is_number = (table.data().start.row..=old.end.row).any(|row| {
            let key = CellKey::new(sheet, Cell::new(row, last));
            matches!(self.book.value(key), Value::Number(_))
        });
        let kind = match is_number {
            true => TotalKind::Sum,
            false => TotalKind::Count,
        };
        let label = self.book.environment.language.pick("Итог", "Total");
        let mut cells = Vec::new();
        if old.start.column != last {
            cells.push(Operation::SetCell {
                key: CellKey::new(sheet, Cell::new(row, old.start.column)),
                content: Content::Value(Value::Text(label.into())),
            });
        }
        cells.push(self.total(table, last, Some(kind))?);
        // Итог показывают в том же формате, что и столбец.
        let style = self.layout(sheet).and_then(|layout| {
            let above = Cell::new(old.end.row, last);
            layout.styles.get(&above).copied()
        });
        if style.is_some() && kind == TotalKind::Sum {
            cells.push(Operation::SetStyle {
                key: CellKey::new(sheet, Cell::new(row, last)),
                style,
            });
        }
        operations.push(set(Some(&name), Some(new)));
        operations.extend(cells);
        Ok(operations)
    }
}
