//! Значения и формулы ячеек.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use ro_basic::Fault;
use ro_basic::value::{Array, Kind, Object, Value};
use ro_calc::syntax::offset_references;
use ro_calc::{Cell, CellKey, ErrorKind, Formula, FormulaKind, Range, general_text};
use ro_i18n::{Language, Phrase};
use ro_sheets::{
    Content, Entry, NumberFormat, Operation, Selection, SheetsTransaction, parse_entry,
};

use super::Excel;
use super::thing::{Thing, Zone};

/// Больше ячеек диапазон в массив не отдаёт.
const MAX_READ: u64 = 4_000_000;
/// Больше ячеек одна запись не меняет: столько хранит шаг отмены.
const MAX_WRITE: u64 = 200_000;

const ENTRY: Phrase = Phrase::new("Ввод в ячейки", "Cell entry");
const TOO_MANY: Phrase = Phrase::new(
    "за один раз можно изменить не больше 200 000 ячеек",
    "no more than 200,000 cells can be changed at once",
);

/// Номера ошибок `CVErr`.
const ERRORS: [(ErrorKind, i32); 14] = [
    (ErrorKind::Null, 2000),
    (ErrorKind::Div0, 2007),
    (ErrorKind::Value, 2015),
    (ErrorKind::Ref, 2023),
    (ErrorKind::Name, 2029),
    (ErrorKind::Num, 2036),
    (ErrorKind::Na, 2042),
    (ErrorKind::GettingData, 2043),
    (ErrorKind::Spill, 2045),
    (ErrorKind::Connect, 2046),
    (ErrorKind::Blocked, 2047),
    (ErrorKind::Unknown, 2048),
    (ErrorKind::Field, 2049),
    (ErrorKind::Calc, 2050),
];

pub(super) fn error(kind: ErrorKind) -> Value {
    Value::Error(error_number(kind))
}

/// Номер ошибки для `CVErr`.
pub(crate) fn error_number(kind: ErrorKind) -> i32 {
    let known = ERRORS.iter().find(|(own, _)| *own == kind);
    known.map_or(2015, |(_, number)| *number)
}

/// Значение ячейки или формулы для кода макроса.
pub(super) fn from_cell(value: &ro_calc::Value) -> Value {
    match value {
        ro_calc::Value::Blank => Value::Empty,
        ro_calc::Value::Missing => Value::Missing,
        ro_calc::Value::Number(own) => Value::Double(*own),
        ro_calc::Value::Text(own) => Value::from(&**own),
        ro_calc::Value::Bool(own) => Value::Boolean(*own),
        ro_calc::Value::Error(kind) => error(*kind),
        ro_calc::Value::Rich(_) => from_cell(&value.clone().plain()),
        ro_calc::Value::Array(own) => {
            let (rows, columns) = (own.rows(), own.columns());
            let cell = |row, column| from_cell(own.get(row, column));
            Value::Array(Rc::new(match rows {
                // Одна строка — простой массив, как отдаёт Excel.
                1 => {
                    let items = (0..columns).map(|column| cell(0, column));
                    Array::list(Kind::Variant, 1, items.collect())
                }
                _ => Array::table(rows, columns, cell),
            }))
        }
        ro_calc::Value::Reference(_) | ro_calc::Value::Lambda(_) => error(ErrorKind::Value),
    }
}

/// Значение макроса для движка формул. Объекты и записи туда не попадают.
pub(super) fn to_cell(value: &Value) -> Result<ro_calc::Value, Fault> {
    Ok(match value {
        Value::Empty | Value::Null | Value::Missing => ro_calc::Value::Blank,
        Value::Boolean(own) => ro_calc::Value::Bool(*own),
        Value::Text(own) => ro_calc::Value::text(&**own),
        Value::Error(number) => {
            let known = ERRORS.iter().find(|(_, own)| own == number);
            ro_calc::Value::Error(known.map_or(ErrorKind::Value, |(kind, _)| *kind))
        }
        Value::Object(_) | Value::Array(_) | Value::Record(_) => return Err(Fault::TYPE),
        number => ro_calc::Value::number(number.number()?),
    })
}

/// Что записать в ячейку: готовое значение, распознанный ввод или формула.
struct Written {
    content: Content,
    /// Формат, который подсказало значение.
    format: Option<&'static str>,
}

impl Excel {
    /// Значение по умолчанию у диапазона вместо объекта.
    pub(super) fn plain(&self, value: &Value) -> Result<Value, Fault> {
        match value.foreign::<Thing>() {
            Some(Thing::Range(zone)) => {
                let zone = self.current(zone)?;
                self.values(&zone, true)
            }
            Some(Thing::Name(name)) => Ok(Value::from(name.as_str())),
            Some(_) => Err(Fault::MEMBER),
            None => Ok(value.clone()),
        }
    }

    pub(super) fn value_at(&self, key: CellKey, with_dates: bool) -> Value {
        let value = self.book().book.value(key);
        match value {
            ro_calc::Value::Number(own)
                if with_dates && self.book().format(key).number.is_date() =>
            {
                Value::Date(own)
            }
            other => from_cell(&other),
        }
    }

    /// Собирает значения первой области: одно или таблицей.
    pub(super) fn gathered(
        &self,
        zone: &Zone,
        read: impl Fn(CellKey) -> Value,
    ) -> Result<Value, Fault> {
        let own = zone.first();
        if own.is_single() {
            return Ok(read(zone.key()));
        }
        if u64::from(own.rows()) * u64::from(own.columns()) > MAX_READ {
            return Err(Fault::MEMORY);
        }
        let start = own.start;
        let (rows, columns) = (own.rows() as usize, own.columns() as usize);
        let table = Array::table(rows, columns, |row, column| {
            let cell = Cell::new(start.row + row as u32, start.column + column as u32);
            read(CellKey::new(zone.sheet, cell))
        });
        Ok(Value::Array(Rc::new(table)))
    }

    pub(super) fn values(&self, zone: &Zone, with_dates: bool) -> Result<Value, Fault> {
        self.gathered(zone, |key| self.value_at(key, with_dates))
    }

    pub(super) fn formula_at(&self, key: CellKey, language: Language) -> Value {
        let view = self.book().book.view(key);
        match &view.formula {
            Some(own) if view.spilled_from.is_none() => Value::text(own.display(language)),
            _ => match &view.value {
                ro_calc::Value::Number(own) => Value::text(general_text(*own)),
                ro_calc::Value::Error(kind) => Value::from(kind.code()),
                ro_calc::Value::Bool(own) => Value::from(if *own { "TRUE" } else { "FALSE" }),
                ro_calc::Value::Blank => Value::from(""),
                other => from_cell(other),
            },
        }
    }

    pub(super) fn numbered_at(&self, key: CellKey) -> Value {
        let view = self.book().book.view(key);
        match &view.formula {
            Some(own) if view.spilled_from.is_none() => {
                Value::text(self.to_numbered(own, key.cell))
            }
            _ => self.formula_at(key, Language::English),
        }
    }

    fn written(&self, key: CellKey, value: &Value, language: Language) -> Result<Written, Fault> {
        let text = match value {
            Value::Text(own) => own,
            Value::Date(own) => {
                let has_time = own.fract() != 0.0;
                let format = match (own.abs() >= 1.0, has_time) {
                    (true, true) => NumberFormat::DATE_TIME,
                    (true, false) => NumberFormat::DATE,
                    (false, _) => NumberFormat::TIME,
                };
                return Ok(Written {
                    content: Content::Value(ro_calc::Value::number(*own)),
                    format: Some(format),
                });
            }
            other => {
                return Ok(Written {
                    content: Content::Value(to_cell(other)?),
                    format: None,
                });
            }
        };
        // В ячейке с текстовым форматом ввод не распознаётся.
        if self.book().format(key).number.code() == "@" {
            return Ok(Written {
                content: Content::Value(ro_calc::Value::text(&**text)),
                format: None,
            });
        }
        let now = self.book().book.environment.now;
        let mut entry = parse_entry(text, language, now);
        // Текст, который не понят по-английски, читается на языке программы.
        if let Entry::Value {
            value: ro_calc::Value::Text(_),
            ..
        } = &entry
            && language != self.language
            && !text.starts_with('\'')
        {
            entry = parse_entry(text, self.language, now);
        }
        Ok(match entry {
            Entry::Empty => Written {
                content: Content::Value(ro_calc::Value::Blank),
                format: None,
            },
            Entry::Value { value, format } => Written {
                content: Content::Value(value),
                format,
            },
            Entry::Formula(text) => Written {
                content: Content::Formula(self.formula(key, &text, language)?),
                format: None,
            },
        })
    }

    fn formula(&self, key: CellKey, text: &str, language: Language) -> Result<Arc<Formula>, Fault> {
        let formula = self.book().parse_formula(key, text, language);
        formula.map_err(|error| {
            let error = ro_commands::CommandError::invalid(&error);
            crate::suite::refused(&error, self.language)
        })
    }

    /// Записывает значение, текст формулы или массив во все области.
    pub(super) fn write(
        &mut self,
        zone: &Zone,
        value: &Value,
        language: Language,
    ) -> Result<(), Fault> {
        let value = self.plain(value)?;
        let mut operations = Vec::new();
        let mut dates: BTreeMap<&'static str, Vec<Cell>> = BTreeMap::new();
        let is_whole = |range: &Range| {
            range.rows() == ro_calc::MAX_ROWS || range.columns() == ro_calc::MAX_COLUMNS
        };
        // Пустое значение на целых столбцах — обычная очистка.
        let is_blank =
            matches!(value, Value::Empty) || matches!(&value, Value::Text(own) if own.is_empty());
        if is_blank && zone.ranges.iter().any(is_whole) {
            return self.clear_contents(zone);
        }
        let zone = self.inside(zone);
        if zone.count() > MAX_WRITE {
            return Err(self.unsupported(TOO_MANY));
        }
        for range in &zone.ranges {
            let mut first: Option<(Cell, Arc<Formula>)> = None;
            for cell in range.cells() {
                let key = CellKey::new(zone.sheet, cell);
                let at = (cell.row - range.start.row, cell.column - range.start.column);
                let item = match &value {
                    Value::Array(own) => element(own, at)?,
                    own => own.clone(),
                };
                // Одна формула на весь диапазон сдвигается за каждой ячейкой.
                let shifted = first.as_ref().map(|(home, own)| {
                    let rows = i64::from(cell.row) - i64::from(home.row);
                    let columns = i64::from(cell.column) - i64::from(home.column);
                    let expr = offset_references((*own.expr).clone(), rows, columns);
                    Formula::from_expr(expr, FormulaKind::Dynamic)
                });
                let content = match shifted {
                    Some(own) => Content::Formula(Arc::new(own)),
                    None => {
                        let own = self.written(key, &item, language)?;
                        if let Some(code) = own.format
                            && self.book().format(key).number.is_general()
                        {
                            dates.entry(code).or_default().push(cell);
                        }
                        if let Content::Formula(own) = &own.content
                            && !matches!(value, Value::Array(_))
                        {
                            first = Some((cell, Arc::clone(own)));
                        }
                        own.content
                    }
                };
                operations.push(Operation::SetCell { key, content });
            }
        }
        self.commit(Ok(SheetsTransaction::new(ENTRY, operations)))?;
        for (code, cells) in dates {
            for cell in cells {
                let place = Selection::cell(CellKey::new(zone.sheet, cell));
                let number = NumberFormat::new(code);
                let edit = self
                    .book()
                    .restyle(&place, |format| format.number = number.clone());
                self.commit(edit)?;
            }
        }
        Ok(())
    }

    /// Записывает формулы R1C1. Относительные адреса у каждой ячейки свои.
    pub(super) fn write_numbered(&mut self, zone: &Zone, value: &Value) -> Result<(), Fault> {
        let value = self.plain(value)?;
        let zone = self.inside(zone);
        if zone.count() > MAX_WRITE {
            return Err(self.unsupported(TOO_MANY));
        }
        let mut operations = Vec::new();
        for range in &zone.ranges {
            for cell in range.cells() {
                let key = CellKey::new(zone.sheet, cell);
                let at = (cell.row - range.start.row, cell.column - range.start.column);
                let item = match &value {
                    Value::Array(own) => element(own, at)?,
                    own => own.clone(),
                };
                let item = match &item {
                    Value::Text(own) if own.len() > 1 && own.starts_with('=') => {
                        Value::text(self.numbered_formula(own, cell)?)
                    }
                    _ => item,
                };
                let content = self.written(key, &item, Language::English)?.content;
                operations.push(Operation::SetCell { key, content });
            }
        }
        self.commit(Ok(SheetsTransaction::new(ENTRY, operations)))
    }

    /// Обрезает целые строки и столбцы до занятой части листа.
    pub(super) fn inside(&self, zone: &Zone) -> Zone {
        let extent = self.book().book.sheet(zone.sheet);
        let extent = extent.map_or(Cell::default(), ro_calc::SheetData::extent);
        let ranges = zone.ranges.iter().map(|own| {
            let mut own = *own;
            if own.rows() == ro_calc::MAX_ROWS {
                own.end.row = extent.row;
            }
            if own.columns() == ro_calc::MAX_COLUMNS {
                own.end.column = extent.column;
            }
            own
        });
        zone.with(ranges.collect(), super::thing::Unit::Cells)
    }

    pub(super) fn clear_contents(&mut self, zone: &Zone) -> Result<(), Fault> {
        for range in &zone.ranges {
            let edit = self.book().clear(&chosen(zone, *range));
            self.commit(edit)?;
        }
        Ok(())
    }
}

/// Область как выделение: так её принимают команды редактора.
pub(super) fn chosen(zone: &Zone, range: Range) -> Selection {
    Selection {
        sheet: zone.sheet,
        active: range.start,
        anchor: range.end,
    }
}

/// Элемент массива для ячейки. За границами массива Excel ставит #Н/Д.
fn element(own: &Array, (row, column): (u32, u32)) -> Result<Value, Fault> {
    let index = |first: i32, last: i32, at: u32| {
        let at = i64::from(first) + i64::from(at);
        // Одна строка или один столбец повторяются по всему диапазону.
        let at = if first == last { i64::from(first) } else { at };
        i32::try_from(at).ok().filter(|at| *at <= last)
    };
    let at = match *own.bounds() {
        [(first, last)] => index(first, last, column).map(|at| vec![at]),
        [(top, bottom), (left, right)] => {
            let place = index(top, bottom, row).zip(index(left, right, column));
            place.map(|(row, column)| vec![row, column])
        }
        _ => return Err(Fault::TYPE),
    };
    let Some(at) = at else {
        return Ok(error(ErrorKind::Na));
    };
    let value = own.get(&at)?;
    match value {
        Value::Object(Object::Foreign(_)) => Err(Fault::TYPE),
        other => Ok(other.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrays_fill_ranges_like_in_excel() {
        let list = Array::list(Kind::Variant, 0, vec![Value::Long(1), Value::Long(2)]);
        let shown = |row, column| element(&list, (row, column)).unwrap().number().ok();
        assert_eq!(shown(0, 1), Some(2.0));
        // Простой массив повторяется в каждой строке.
        assert_eq!(shown(3, 0), Some(1.0));
        assert!(matches!(element(&list, (0, 2)), Ok(Value::Error(2042))));
        let table = Array::table(2, 1, |row, _| Value::count(row));
        assert_eq!(element(&table, (1, 5)).unwrap().number().ok(), Some(1.0));
    }
}
