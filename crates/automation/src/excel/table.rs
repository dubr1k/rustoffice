//! Таблицы Excel: `ListObjects`.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use ro_commands::Edit;
use ro_i18n::{Language, Phrase};
use ro_sheets::{SheetTable, TableEdit, TotalKind};

use super::Excel;
use super::cells::chosen;
use super::thing::{Thing, moved};
use crate::given::{arranged, given as present, needed, nothing, place, whole};

const SOURCE: Phrase = Phrase::new(
    "таблицу можно создать только из диапазона листа",
    "a table can only be made from a range of the sheet",
);
const ASIDE: Phrase = Phrase::new(
    "рядом с таблицей есть данные, вставка или удаление строки сдвинула бы и их",
    "there is data next to the table, inserting or deleting a line would shift it too",
);

/// Номера `xlTotalsCalculation…`.
const TOTALS: [(i64, TotalKind); 8] = [
    (1, TotalKind::Sum),
    (2, TotalKind::Average),
    (3, TotalKind::Count),
    (4, TotalKind::Numbers),
    (5, TotalKind::Min),
    (6, TotalKind::Max),
    (7, TotalKind::Deviation),
    (8, TotalKind::Variance),
];

impl Excel {
    /// Таблица по имени, с которым объект получили. Имя могли сменить.
    fn table(&self, name: &str) -> Result<SheetTable, Fault> {
        let mut name = name;
        // Каждое переименование проходится не больше одного раза.
        for (old, new) in &self.renamed {
            if old == name {
                name = new;
            }
        }
        self.book().table(name).ok_or(Fault::OBJECT)
    }

    pub(super) fn table_at(&self, key: CellKey) -> Value {
        let own = self.book().table_at(key);
        own.map_or(Value::NOTHING, |own| Thing::Table(own.table.name).value())
    }

    fn edit_table(&mut self, name: &str, edit: &TableEdit) -> Result<(), Fault> {
        let name = self.table(name)?.table.name;
        let edit = self.book().edit_table(&name, edit);
        self.commit(edit)
    }

    fn part(&self, sheet: SheetId, range: Range) -> Value {
        Thing::Range(self.zone(sheet, range)).value()
    }

    pub(super) fn of_tables(
        &mut self,
        sheet: SheetId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let known = self.book().tables(sheet);
        match member {
            "count" => Ok(Value::count(known.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let own = match self.plain(needed(present(&index))?)? {
                    Value::Text(own) => {
                        let own = own.to_lowercase();
                        let mut known = known.iter();
                        known.find(|known| known.table.name.to_lowercase() == own)
                    }
                    own => known.get(place(&own, known.len())?),
                };
                let own = own.ok_or(Fault::SUBSCRIPT)?;
                Ok(Thing::Table(own.table.name.clone()).value())
            }
            "add" => {
                const NAMES: [&str; 6] = [
                    "sourcetype",
                    "source",
                    "linksource",
                    "xllistobjecthasheaders",
                    "destination",
                    "tablestylename",
                ];
                let [kind, source, _, header, _, style] = arranged(given, NAMES)?;
                if whole(&kind)?.is_some_and(|kind| kind != 1) {
                    return Err(self.unsupported(SOURCE));
                }
                let zone = match source.foreign::<Thing>() {
                    Some(Thing::Range(own)) => self.current(own)?,
                    // Без источника берётся область вокруг активной ячейки.
                    _ if present(&source).is_none() => self.selected()?,
                    _ => return Err(self.unsupported(SOURCE)),
                };
                // 0 — определить самому, 1 — есть, 2 — нет.
                let header = match whole(&header)?.unwrap_or(0) {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                };
                let style = present(&style).map(|own| self.text(own)).transpose()?;
                let place = chosen(&zone, zone.first());
                let edit = self
                    .book()
                    .add_table(&place, None, header, style.as_deref());
                self.commit(edit)?;
                let own = self.book().tables(zone.sheet);
                let own = own
                    .into_iter()
                    .find(|own| !known.iter().any(|old| old.table.name == own.table.name));
                let own = own.ok_or(Fault::OBJECT)?;
                Ok(Thing::Table(own.table.name).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_table(
        &mut self,
        name: &str,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let SheetTable { table, look } = self.table(name)?;
        let (sheet, range) = (table.sheet, table.range);
        let line = |row: u32| {
            Range::new(
                Cell::new(row, range.start.column),
                Cell::new(row, range.end.column),
            )
        };
        Ok(match member {
            "" | "name" | "displayname" => Value::text(table.name),
            "range" => self.part(sheet, range),
            "databodyrange" => match given.is_empty() {
                true => self.part(sheet, table.data()),
                false => {
                    let zone = self.zone(sheet, table.data());
                    Thing::Range(self.item(&zone, given)?).value()
                }
            },
            "headerrowrange" => match table.has_header {
                true => self.part(sheet, line(range.start.row)),
                false => Value::NOTHING,
            },
            "totalsrowrange" => match table.has_totals {
                true => self.part(sheet, line(range.end.row)),
                false => Value::NOTHING,
            },
            "listrows" => match given.is_empty() {
                true => Thing::TableRows(name.to_owned()).value(),
                false => return self.of_table_rows(name, "item", given),
            },
            "listcolumns" => match given.is_empty() {
                true => Thing::TableColumns(name.to_owned()).value(),
                false => return self.of_table_columns(name, "item", given),
            },
            "tablestyle" => Value::text(look.style.unwrap_or_default()),
            "showtotals" => Value::Boolean(table.has_totals),
            "showheaders" => Value::Boolean(table.has_header),
            "showautofilter" | "showautofilterdropdown" => Value::Boolean(look.has_filter),
            "showtablestylerowstripes" => Value::Boolean(look.banded_rows),
            "showtablestylecolumnstripes" => Value::Boolean(look.banded_columns),
            "showtablestylefirstcolumn" => Value::Boolean(look.first_column),
            "showtablestylelastcolumn" => Value::Boolean(look.last_column),
            "parent" => Thing::Sheet(sheet).value(),
            "active" => {
                let zone = self.selected()?;
                Value::Boolean(zone.sheet == sheet && range.contains(zone.first().start))
            }
            "resize" => {
                let [target] = arranged(given, ["range"])?;
                let Some(Thing::Range(target)) = target.foreign() else {
                    return Err(Fault::TYPE);
                };
                let target = self.current(target)?.first();
                self.edit_table(name, &TableEdit::Resize(target))?;
                Value::Empty
            }
            "unlist" => {
                nothing(given)?;
                self.edit_table(name, &TableEdit::ToRange)?;
                Value::Empty
            }
            "delete" => {
                nothing(given)?;
                self.edit_table(name, &TableEdit::ToRange)?;
                let zone = self.zone(sheet, range);
                self.clear_contents(&zone)?;
                self.clear_formats(&zone)?;
                Value::Empty
            }
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_table(
        &mut self,
        name: &str,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let edit = match member {
            "name" | "displayname" => {
                let old = self.table(name)?.table.name;
                let new = self.text(value)?;
                self.edit_table(name, &TableEdit::Rename(new.clone()))?;
                if old != new.trim() {
                    self.renamed.push((old, new.trim().to_owned()));
                }
                return Ok(());
            }
            "tablestyle" => {
                let style = self.text(value)?;
                TableEdit::Style((!style.is_empty()).then_some(style))
            }
            "showtotals" => TableEdit::Totals(self.truth(value)?),
            "showtablestylerowstripes" => TableEdit::BandedRows(self.truth(value)?),
            "showtablestylecolumnstripes" => TableEdit::BandedColumns(self.truth(value)?),
            "showtablestylefirstcolumn" => TableEdit::FirstColumn(self.truth(value)?),
            "showtablestylelastcolumn" => TableEdit::LastColumn(self.truth(value)?),
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.edit_table(name, &edit)
    }

    /// Вставляет или удаляет целую строку или столбец листа, если рядом с
    /// таблицей их сдвиг никто не заметит.
    fn shift_line(
        &mut self,
        name: &str,
        (is_row, at): (bool, u32),
        is_insert: bool,
    ) -> Result<(), Fault> {
        let table = self.table(name)?.table;
        let (sheet, own) = (table.sheet, table.range);
        let last = Cell::new(MAX_ROWS - 1, MAX_COLUMNS - 1);
        let (before, after) = match is_row {
            true => (
                own.start
                    .column
                    .checked_sub(1)
                    .map(|column| Range::new(Cell::new(at, 0), Cell::new(last.row, column))),
                Range::new(Cell::new(at, own.end.column + 1), last),
            ),
            false => (
                own.start
                    .row
                    .checked_sub(1)
                    .map(|row| Range::new(Cell::new(0, at), Cell::new(row, last.column))),
                Range::new(Cell::new(own.end.row + 1, at), last),
            ),
        };
        let data = self.book().book.sheet(sheet).ok_or(Fault::OBJECT)?;
        let is_busy = before.is_some_and(|own| data.has_content(own)) || data.has_content(after);
        if is_busy {
            return Err(self.unsupported(ASIDE));
        }
        let line = match is_row {
            true => Range::new(Cell::new(at, 0), Cell::new(at, last.column)),
            false => Range::new(Cell::new(0, at), Cell::new(last.row, at)),
        };
        let at = self.address(sheet, line);
        self.edit(&match (is_row, is_insert) {
            (true, true) => Edit::InsertRows { at },
            (true, false) => Edit::DeleteRows { at },
            (false, true) => Edit::InsertColumns { at },
            (false, false) => Edit::DeleteColumns { at },
        })
    }

    /// Новая строка или столбец на место `index` от начала данных.
    fn grow(&mut self, name: &str, is_row: bool, index: usize) -> Result<(), Fault> {
        let table = self.table(name)?.table;
        let (own, data) = (table.range, table.data());
        let index = u32::try_from(index).map_err(|_| Fault::ARGUMENT)?;
        let (at, is_last) = match is_row {
            true => (data.start.row + index, data.start.row + index > own.end.row),
            false => (
                own.start.column + index,
                own.start.column + index > own.end.column,
            ),
        };
        if !is_last {
            return self.shift_line(name, (is_row, at), true);
        }
        let (rows, columns) = if is_row { (1, 0) } else { (0, 1) };
        let end = moved(own.end, rows, columns).ok_or_else(|| self.beyond())?;
        let added = match is_row {
            true => Range::new(Cell::new(end.row, own.start.column), end),
            false => Range::new(Cell::new(own.start.row, end.column), end),
        };
        let sheet = self.book().book.sheet(table.sheet).ok_or(Fault::OBJECT)?;
        if sheet.has_content(added) {
            self.shift_line(name, (is_row, at), true)?;
        }
        self.edit_table(name, &TableEdit::Resize(Range::new(own.start, end)))
    }

    /// Место новой строки: без номера — в конце.
    fn position(&self, value: &Value, count: usize) -> Result<usize, Fault> {
        match present(value) {
            None => Ok(count),
            Some(own) => place(&self.plain(own)?, count + 1),
        }
    }

    pub(super) fn of_table_rows(
        &mut self,
        name: &str,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let count = self.table(name)?.table.data().rows() as usize;
        match member {
            "count" => Ok(Value::count(count)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = place(&self.plain(needed(present(&index))?)?, count)?;
                Ok(Thing::TableRow(name.to_owned(), index).value())
            }
            "add" => {
                let [index, _] = arranged(given, ["position", "alwaysinsert"])?;
                let index = self.position(&index, count)?;
                self.grow(name, true, index)?;
                Ok(Thing::TableRow(name.to_owned(), index).value())
            }
            "parent" => Ok(Thing::Table(name.to_owned()).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_table_row(
        &mut self,
        name: &str,
        index: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let table = self.table(name)?.table;
        let data = table.data();
        let row = data.start.row + index as u32;
        if row > data.end.row {
            return Err(Fault::OBJECT);
        }
        let range = Range::new(
            Cell::new(row, data.start.column),
            Cell::new(row, data.end.column),
        );
        match member {
            "" | "range" => match given.is_empty() {
                true => Ok(self.part(table.sheet, range)),
                false => {
                    let zone = self.zone(table.sheet, range);
                    Ok(Thing::Range(self.item(&zone, given)?).value())
                }
            },
            "index" => Ok(Value::count(index + 1)),
            "delete" => {
                nothing(given)?;
                self.shift_line(name, (true, row), false)?;
                Ok(Value::Empty)
            }
            "parent" => Ok(Thing::Table(name.to_owned()).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_table_columns(
        &mut self,
        name: &str,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let table = self.table(name)?.table;
        let count = table.columns.len();
        match member {
            "count" => Ok(Value::count(count)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let index = match self.plain(needed(present(&index))?)? {
                    Value::Text(own) => {
                        let own = own.to_lowercase();
                        let mut known = table.columns.iter();
                        let found = known.position(|known| known.name.to_lowercase() == own);
                        found.ok_or(Fault::SUBSCRIPT)?
                    }
                    own => place(&own, count)?,
                };
                Ok(Thing::TableColumn(name.to_owned(), index).value())
            }
            "add" => {
                let [index] = arranged(given, ["position"])?;
                let index = self.position(&index, count)?;
                self.grow(name, false, index)?;
                Ok(Thing::TableColumn(name.to_owned(), index).value())
            }
            "parent" => Ok(Thing::Table(name.to_owned()).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_table_column(
        &mut self,
        name: &str,
        index: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let table = self.table(name)?.table;
        let own = table.columns.get(index).ok_or(Fault::OBJECT)?;
        let column = table.range.start.column + index as u32;
        let lines = |own: Range| {
            Range::new(
                Cell::new(own.start.row, column),
                Cell::new(own.end.row, column),
            )
        };
        match member {
            "" | "name" => Ok(Value::from(own.name.as_str())),
            "index" => Ok(Value::count(index + 1)),
            "range" => Ok(self.part(table.sheet, lines(table.range))),
            "databodyrange" => Ok(self.part(table.sheet, lines(table.data()))),
            "total" => match table.has_totals {
                true => {
                    let cell = Cell::new(table.range.end.row, column);
                    Ok(self.part(table.sheet, Range::cell(cell)))
                }
                false => Ok(Value::NOTHING),
            },
            "delete" => {
                self.shift_line(name, (false, column), false)?;
                Ok(Value::Empty)
            }
            "parent" => Ok(Thing::Table(name.to_owned()).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_table_column(
        &mut self,
        name: &str,
        index: usize,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let table = self.table(name)?.table;
        let column = table.range.start.column + index as u32;
        match member {
            // Название столбца — это ячейка заголовка.
            "" | "name" => {
                let cell = Cell::new(table.range.start.row, column);
                let zone = self.zone(table.sheet, Range::cell(cell));
                self.write(&zone, value, Language::English)
            }
            "totalscalculation" => {
                let kind = match self.whole(value)? {
                    0 => None,
                    own => {
                        let known = TOTALS.iter().find(|(number, _)| *number == own);
                        Some(known.ok_or(Fault::ARGUMENT)?.1)
                    }
                };
                if !table.has_totals {
                    self.edit_table(name, &TableEdit::Totals(true))?;
                }
                self.edit_table(name, &TableEdit::Total { column, kind })
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }
}
