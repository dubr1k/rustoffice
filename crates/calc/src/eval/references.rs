use std::borrow::Cow;
use std::sync::Arc;

use super::{Evaluator, MAX_ARRAY};
use crate::address::{Area, Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use crate::book::Record;
use crate::book::places::Mark;
use crate::rich::Annotation;
use crate::syntax::{RangeRef, SheetSpec, StructuredRef};
use crate::value::{Array, ErrorKind, Value};

/// Целые столбцы короче этого не обрезаются: выигрыша нет.
const SHORT: u32 = 16_384;

/// Прямоугольник по углам ссылки. Отсутствующие координаты раскрываются до края листа.
pub(crate) fn range_of(reference: &RangeRef) -> Range {
    let end = reference.end.unwrap_or(reference.start);
    let axis = |axis: Option<crate::syntax::Axis>, missing: u32| axis.map_or(missing, |a| a.index);
    Range::new(
        Cell::new(
            axis(reference.start.row, 0),
            axis(reference.start.column, 0),
        ),
        Cell::new(
            axis(end.row, MAX_ROWS - 1),
            axis(end.column, MAX_COLUMNS - 1),
        ),
    )
}

impl Evaluator<'_> {
    pub(super) fn reference(&mut self, reference: &RangeRef) -> Value {
        let range = range_of(reference);
        if let Some(spec) = reference.sheets.as_ref().filter(|own| own.book.is_some()) {
            return self.linked(spec, range);
        }
        match self
            .book
            .resolve_sheets(reference.sheets.as_ref(), self.home.sheet)
        {
            Ok(sheets) => Value::Reference(
                sheets
                    .into_iter()
                    .map(|sheet| Area::new(sheet, range))
                    .collect(),
            ),
            Err(kind) => Value::Error(kind),
        }
    }

    /// Другая книга сама не открывается. Есть сохранённые значения — считаем
    /// по ним, нет — ячейка оставляет прежнее значение.
    fn linked(&mut self, spec: &SheetSpec, range: Range) -> Value {
        if let Some(areas) = self.book.linked_areas(spec, range) {
            return Value::Reference(areas.into());
        }
        let book = spec.book.as_deref().unwrap_or_default();
        let link = self.book.link_index(book);
        let name = link.map(|at| self.book.links()[at].name());
        self.unsupported(&format!("[{}]", name.as_deref().unwrap_or(book)));
        Value::Error(ErrorKind::Ref)
    }

    pub(super) fn name(&mut self, sheets: Option<&SheetSpec>, name: &str) -> Value {
        if sheets.is_none()
            && let Some(value) = self.local(name)
        {
            return value;
        }
        if let Some(spec) = sheets.filter(|spec| spec.book.is_some()) {
            return match self.book.linked_name(spec, name) {
                Some((spec, range)) => self.linked(&spec, range),
                None => self.linked(spec, Range::cell(Cell::default())),
            };
        }
        let sheet = match sheets {
            Some(_) => match self.book.resolve_sheets(sheets, self.home.sheet) {
                Ok(found) => found[0],
                Err(kind) => return Value::Error(kind),
            },
            None => self.home.sheet,
        };
        if let Some(defined) = self.book.find_name(name, sheet) {
            let expr = defined.expr_at(self.home.cell);
            // Имя вычисляется без доступа к переменным вызывающей формулы.
            let scope = self.scope.take();
            let is_ordinary = std::mem::replace(&mut self.is_ordinary, false);
            let value = self.in_array_mode(|inner| inner.eval(&expr));
            self.is_ordinary = is_ordinary;
            self.scope = scope;
            return value;
        }
        if sheets.is_none() {
            if let Some(area) = self.book.table_area(name) {
                return Value::area(area);
            }
            if let Some(function) = self.builtin(name) {
                return function;
            }
        }
        Value::Error(ErrorKind::Name)
    }

    pub(super) fn structured(&mut self, reference: &StructuredRef) -> Value {
        match self.book.resolve_structured(reference, self.home) {
            Ok(area) => Value::area(area),
            Err(kind) => Value::Error(kind),
        }
    }

    pub(super) fn range_between(&mut self, a: &Value, b: &Value) -> Value {
        let (Value::Reference(a), Value::Reference(b)) = (a, b) else {
            return first_error(&[a, b]).unwrap_or(Value::Error(ErrorKind::Ref));
        };
        let mut areas = a.iter().chain(b.iter());
        let Some(first) = areas.next() else {
            return Value::Error(ErrorKind::Ref);
        };
        let mut range = first.range;
        for area in areas {
            if area.sheet != first.sheet {
                return Value::Error(ErrorKind::Value);
            }
            range = Range {
                start: Cell::new(
                    range.start.row.min(area.range.start.row),
                    range.start.column.min(area.range.start.column),
                ),
                end: Cell::new(
                    range.end.row.max(area.range.end.row),
                    range.end.column.max(area.range.end.column),
                ),
            };
        }
        Value::area(Area::new(first.sheet, range))
    }

    pub(super) fn intersection(&mut self, a: &Value, b: &Value) -> Value {
        let (Value::Reference(left), Value::Reference(right)) = (a, b) else {
            return first_error(&[a, b]).unwrap_or(Value::Error(ErrorKind::Value));
        };
        let areas: Vec<Area> = left
            .iter()
            .flat_map(|a| {
                right.iter().filter(|b| a.sheet == b.sheet).filter_map(|b| {
                    a.range
                        .intersection(&b.range)
                        .map(|range| Area::new(a.sheet, range))
                })
            })
            .collect();
        if areas.is_empty() {
            Value::Error(ErrorKind::Null)
        } else {
            Value::Reference(Arc::from(areas))
        }
    }

    pub(super) fn union(&mut self, a: &Value, b: &Value) -> Value {
        let (Value::Reference(a), Value::Reference(b)) = (a, b) else {
            return first_error(&[a, b]).unwrap_or(Value::Error(ErrorKind::Value));
        };
        Value::Reference(a.iter().chain(b.iter()).copied().collect())
    }

    /// Диапазон разлива формулы в указанной ячейке.
    pub(super) fn spill(&mut self, value: &Value) -> Value {
        let Value::Reference(areas) = value else {
            return first_error(&[value]).unwrap_or(Value::Error(ErrorKind::Ref));
        };
        let [area] = areas.as_ref() else {
            return Value::Error(ErrorKind::Ref);
        };
        let key = CellKey::new(area.sheet, area.range.start);
        // Чтение анкера заставляет сначала вычислить его, если он устарел.
        let anchor = self.read(key);
        if self.pending.is_some() {
            return Value::Blank;
        }
        match self.book.spill_range(key) {
            Some(range) => Value::area(Area::new(area.sheet, range)),
            None if matches!(anchor, Value::Error(ErrorKind::Spill)) => {
                Value::Error(ErrorKind::Ref)
            }
            None => Value::Error(ErrorKind::Ref),
        }
    }

    /// Читает ячейку и замечает, что её значение ещё не готово или ненадёжно.
    pub(crate) fn read(&mut self, key: CellKey) -> Value {
        match self.book.record(key) {
            None => Value::Blank,
            Some(record) => {
                if record.dirty && self.pending.is_none() {
                    self.pending = Some(self.book.owner_of(key));
                }
                self.uncertain |= record.is_uncertain();
                self.seen(record).into_owned()
            }
        }
    }

    /// Значение ячейки вместе с полями, если они нужны читающей функции.
    /// Сущность видят все: она не заменяет текст, которым показана.
    fn seen<'r>(&mut self, record: &'r Record) -> Cow<'r, Value> {
        let rich = match record.annotation.as_deref() {
            Some(Annotation::Rich(rich)) if self.keeps_rich || rich.is_entity() => rich,
            _ => return Cow::Borrowed(&record.value),
        };
        if record.value.is_error() {
            return Cow::Borrowed(&record.value);
        }
        self.seen_rich = true;
        Cow::Owned(Value::Rich(Arc::clone(rich)))
    }

    /// Строки столбца, где могут стоять значения с этими отметками. `None` —
    /// столбец нужно просмотреть целиком.
    pub(crate) fn rows_with(&mut self, area: Area, marks: &[Mark]) -> Option<Vec<u32>> {
        let places = self.book.places(area)?;
        if self.keeps_rich && places.has_rich {
            return None;
        }
        self.uncertain |= places.uncertain;
        Some(places.find(marks))
    }

    /// Обходит непустые ячейки области по столбцам. Возвращает `false` при остановке.
    pub(crate) fn for_each(
        &mut self,
        area: Area,
        mut action: impl FnMut(Cell, &Value) -> bool,
    ) -> bool {
        let Some(sheet) = self.book.sheet(area.sheet) else {
            return true;
        };
        for (cell, record) in sheet.records_in(area.range) {
            if record.dirty {
                self.pending
                    .get_or_insert(self.book.owner_of(CellKey::new(area.sheet, cell)));
                return false;
            }
            self.uncertain |= record.is_uncertain();
            let value = self.seen(record);
            if !action(cell, &value) {
                return false;
            }
        }
        true
    }

    /// Обходит непустые ячейки построчно, как читает диапазон Excel. Нужен там,
    /// где порядок меняет ответ: хранение по столбцам быстрее.
    pub(crate) fn for_each_by_rows(
        &mut self,
        area: Area,
        mut action: impl FnMut(Cell, &Value) -> bool,
    ) -> bool {
        if area.range.columns() == 1 || area.range.rows() == 1 {
            return self.for_each(area, action);
        }
        let mut cells = Vec::new();
        let is_whole = self.for_each(area, |cell, value| {
            cells.push((cell, value.clone()));
            true
        });
        cells.sort_by_key(|(cell, _)| (cell.row, cell.column));
        is_whole && cells.iter().all(|(cell, value)| action(*cell, value))
    }

    /// Ограничивает целые строки и столбцы заполненной частью книги, чтобы
    /// `A:A*B:B` не создавал миллион пустых ячеек.
    pub(crate) fn clip(&self, area: Area) -> Area {
        let range = area.range;
        let whole_columns = range.start.row == 0 && range.end.row == MAX_ROWS - 1;
        let whole_rows = range.start.column == 0 && range.end.column == MAX_COLUMNS - 1;
        if !whole_columns && !whole_rows {
            return area;
        }
        let used = self.extent(area.sheet);
        let mut end = range.end;
        if whole_columns {
            end.row = used.row;
        }
        if whole_rows {
            end.column = used.column;
        }
        Area::new(
            area.sheet,
            Range {
                start: range.start,
                end,
            },
        )
    }

    /// Последние занятые строка и столбец. Целые столбцы одной формулы должны
    /// получиться одной длины, поэтому общий предел берётся по всем областям,
    /// которые в ней названы, а если они неизвестны — по всей книге.
    fn extent(&self, sheet: SheetId) -> Cell {
        let used = self.book.used_extent();
        if !self.is_own || used.row < SHORT {
            return used;
        }
        let Some(areas) = self.book.fixed_precedents(self.home) else {
            return used;
        };
        if !areas.iter().any(|area| area.sheet == sheet) {
            return used;
        }
        let mut row = SHORT;
        for area in areas {
            let end = area.range.end.row;
            row = row.max(match end == MAX_ROWS - 1 {
                true => self
                    .book
                    .sheet(area.sheet)
                    .map_or(0, |own| own.extent().row),
                false => end,
            });
        }
        Cell::new(row.min(used.row), used.column)
    }

    pub(crate) fn array_of(&mut self, area: Area) -> Result<Array, ErrorKind> {
        let area = self.clip(area);
        let (rows, columns) = (area.range.rows() as usize, area.range.columns() as usize);
        if rows * columns > MAX_ARRAY {
            return Err(ErrorKind::Num);
        }
        let mut cells = vec![Value::Blank; rows * columns];
        let start = area.range.start;
        self.for_each(area, |cell, value| {
            let index =
                (cell.row - start.row) as usize * columns + (cell.column - start.column) as usize;
            cells[index] = value.clone();
            true
        });
        Ok(Array::new(rows, columns, cells))
    }

    /// Превращает ссылку в значение или массив по правилам текущего режима.
    pub(crate) fn dereference(&mut self, value: Value) -> Value {
        let Value::Reference(areas) = &value else {
            return value;
        };
        let [area] = areas.as_ref() else {
            return Value::Error(ErrorKind::Value);
        };
        if area.range.is_single() {
            return self.read(CellKey::new(area.sheet, area.range.start));
        }
        if !self.array_mode {
            return self.intersect(value);
        }
        match self.array_of(*area) {
            Ok(array) => Value::array(array),
            Err(kind) => Value::Error(kind),
        }
    }

    /// Неявное пересечение: значение из строки или столбца самой формулы.
    pub(crate) fn intersect(&mut self, value: Value) -> Value {
        match &value {
            Value::Reference(areas) => {
                let [area] = areas.as_ref() else {
                    return Value::Error(ErrorKind::Value);
                };
                let range = area.range;
                let home = self.home.cell;
                let cell = if range.is_single() {
                    range.start
                } else if range.rows() > 1 && range.columns() > 1 && range.contains(home) {
                    // Прямоугольник другого листа пересекается в ячейке с тем
                    // же адресом.
                    home
                } else if range.columns() == 1
                    && (range.start.row..=range.end.row).contains(&home.row)
                {
                    Cell::new(home.row, range.start.column)
                } else if range.rows() == 1
                    && (range.start.column..=range.end.column).contains(&home.column)
                {
                    Cell::new(range.start.row, home.column)
                } else {
                    return Value::Error(ErrorKind::Value);
                };
                self.read(CellKey::new(area.sheet, cell))
            }
            Value::Array(array) => array
                .cells()
                .first()
                .cloned()
                .unwrap_or(Value::Error(ErrorKind::Calc)),
            _ => value,
        }
    }
}

fn first_error(values: &[&Value]) -> Option<Value> {
    values.iter().find_map(|value| match value {
        Value::Error(kind) => Some(Value::Error(*kind)),
        _ => None,
    })
}
