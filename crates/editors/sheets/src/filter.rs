//! Один автофильтр на лист. Отбор прячет целые строки, не меняя ячеек.

mod calendar;
mod criterion;
mod formulas;
mod matching;
mod quarters;

pub use calendar::DateGroup;
pub use criterion::{ColumnFilter, FilterKind, Join, Test, Top};
pub use quarters::{folded, quarter_months};

use std::collections::{BTreeMap, BTreeSet};

use ro_calc::{BookError, Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId, Value};
use ro_i18n::Phrase;

use matching::Matcher;

use crate::{
    EditError, LockScope, NumberFormat, Operation, Selection, SheetsTransaction, Workbook,
    operand_text,
};

const FILTER: Phrase = Phrase::new("Фильтр строк", "Filter rows");
const CLEAR: Phrase = Phrase::new("Снять фильтр", "Clear filter");
const CONFLICT: Phrase = Phrase::new(
    "другой фильтр или таблица Excel на листе",
    "another filter or Excel table on the sheet",
);
const RANGE: Phrase = Phrase::new(
    "неподходящий диапазон. Нужны заголовок, строки данных и столбец внутри диапазона",
    "an invalid range. Include a header, data rows and the filter column",
);
const COLUMN: Phrase = Phrase::new(
    "значение в столбце. Допустимы текст, числа, даты, время и пустые ячейки",
    "a column value. Use text, numbers, dates, times or blanks",
);
pub(crate) const ACTIVE: Phrase = Phrase::new(
    "активный фильтр. Сначала снимите его",
    "an active filter. Clear it first",
);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RowFilter {
    pub range: Range,
    /// Номер столбца от начала листа, с нуля. Строка должна пройти все условия.
    pub columns: BTreeMap<u32, ColumnFilter>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FilterChange {
    pub(crate) sheet: SheetId,
    target: Option<RowFilter>,
    rows: BTreeSet<u32>,
    inputs: BTreeSet<Cell>,
}

impl FilterChange {
    /// Зависят ли скрытые строки от этой ячейки.
    pub(crate) fn reads(&self, key: CellKey) -> bool {
        let is_key = |own: &RowFilter| {
            own.columns.contains_key(&key.cell.column) && own.range.contains(key.cell)
        };
        key.sheet == self.sheet
            && (self.inputs.contains(&key.cell) || self.target.as_ref().is_some_and(is_key))
    }
}

impl RowFilter {
    pub const MAX_COLUMNS: usize = 64;
    pub const MAX_VALUES: usize = 1024;

    pub fn column_label(&self, column: u32, language: ro_i18n::Language) -> String {
        let name = ro_calc::column_name(column);
        match self.columns.get(&column).and_then(ColumnFilter::group) {
            Some(DateGroup::Month) => ro_i18n::tr!(language, "{name} (месяц)", "{name} (month)"),
            Some(DateGroup::Year) => ro_i18n::tr!(language, "{name} (год)", "{name} (year)"),
            Some(DateGroup::Mixed) => {
                ro_i18n::tr!(language, "{name} (периоды)", "{name} (periods)")
            }
            None => name,
        }
    }
}

impl Workbook {
    /// Отбор листа словами.
    pub fn filter_text(&self, sheet: SheetId, language: ro_i18n::Language) -> Option<String> {
        let filter = self.layout(sheet)?.filter.as_ref()?;
        let columns = filter.columns.keys();
        let parts: Vec<String> = columns
            .map(|column| {
                let name = filter.column_label(*column, language);
                let text = self.column_filter_text(sheet, *column, language);
                format!("{name} {}", text.unwrap_or_default())
            })
            .collect();
        Some(parts.join(" · "))
    }

    /// Условие одного столбца словами.
    pub fn column_filter_text(
        &self,
        sheet: SheetId,
        column: u32,
        language: ro_i18n::Language,
    ) -> Option<String> {
        let filter = self.layout(sheet)?.filter.as_ref()?;
        let show = |operand: &str| self.filter_operand_text(sheet, column, operand, language);
        Some(filter.columns.get(&column)?.describe(language, &show))
    }

    /// Граница условия в поле ввода: дата датой, если в столбце даты.
    pub fn filter_operand_text(
        &self,
        sheet: SheetId,
        column: u32,
        operand: &str,
        language: ro_i18n::Language,
    ) -> String {
        let Ok(number) = operand.parse::<f64>() else {
            return operand.to_owned();
        };
        let filter = self.layout(sheet).and_then(|layout| layout.filter.as_ref());
        let first = filter.and_then(|filter| {
            let rows = filter.range.start.row + 1..=filter.range.end.row;
            let mut keys = rows.map(|row| CellKey::new(sheet, Cell::new(row, column)));
            keys.find(|key| matches!(self.book.value(*key), Value::Number(_)))
        });
        if number < 1.0 || !first.is_some_and(|key| self.format(key).number.is_date()) {
            return operand_text(operand, language);
        }
        let code = match number.fract() == 0.0 {
            true => NumberFormat::DATE,
            false => NumberFormat::DATE_TIME,
        };
        let is_1904 = self.book.settings.date_1904;
        let format = NumberFormat::new(code);
        format
            .render(&Value::Number(number), language, is_1904)
            .text
    }

    /// Как в Excel, первая строка диапазона остаётся заголовком.
    pub fn filter(
        &self,
        sheet: SheetId,
        range: Range,
        column: u32,
        value: &str,
    ) -> Result<SheetsTransaction, EditError> {
        let own = ColumnFilter::values(BTreeSet::from([value.to_owned()]));
        let columns = BTreeMap::from([(column, own)]);
        self.set_filter(sheet, RowFilter { range, columns })
    }

    /// Заменяет весь набор условий одним шагом истории.
    pub fn set_filter(
        &self,
        sheet: SheetId,
        filter: RowFilter,
    ) -> Result<SheetsTransaction, EditError> {
        self.check_filter(sheet, filter.range)?;
        let (rows, inputs) = self.filter_rows(sheet, &filter)?;
        let data = self.book.sheet(sheet).ok_or(BookError::UnknownSheet)?;
        let old = self.layout(sheet).and_then(|layout| layout.filter.as_ref());
        if old == Some(&filter) && data.filtered_rows == rows {
            return Ok(SheetsTransaction::new(FILTER, vec![]));
        }
        let change = FilterChange {
            sheet,
            target: Some(filter),
            rows,
            inputs,
        };
        Ok(SheetsTransaction::single(FILTER, Operation::Filter(change)))
    }

    pub fn clear_filter(
        &self,
        sheet: SheetId,
        range: Range,
    ) -> Result<SheetsTransaction, EditError> {
        self.check_filter(sheet, range)?;
        if self
            .layout(sheet)
            .is_none_or(|layout| layout.filter.is_none())
        {
            return Ok(SheetsTransaction::new(CLEAR, vec![]));
        }
        let change = FilterChange {
            sheet,
            target: None,
            rows: BTreeSet::new(),
            inputs: BTreeSet::new(),
        };
        Ok(SheetsTransaction::single(CLEAR, Operation::Filter(change)))
    }

    /// Окно берёт образец из активной ячейки. Для одной ячейки границы
    /// определяются по пустым строкам и столбцам вокруг неё.
    pub fn filter_selection(&self, selection: &Selection) -> Result<SheetsTransaction, EditError> {
        let sheet = selection.sheet;
        let key = selection.key();
        let data = self.book.sheet(sheet).ok_or(BookError::UnknownSheet)?;
        let range = match self.layout(sheet).and_then(|layout| layout.filter.as_ref()) {
            Some(filter) if filter.range.contains(key.cell) => filter.range,
            _ if selection.range().is_single() => data.region(key.cell),
            _ => selection.range(),
        };
        if key.cell.row == range.start.row {
            return Err(EditError::Locked(Phrase::new(
                "заголовок. Выберите значение ниже него",
                "a header. Select a value below it",
            )));
        }
        self.filter(sheet, range, key.cell.column, &self.filter_value(key)?)
    }

    /// В выделении строки дают варианты значения, столбцы — одновременные
    /// условия. При уточнении сохраняем критерии вне выделения.
    pub fn filter_samples(&self, selection: &Selection) -> Result<SheetsTransaction, EditError> {
        self.filter_grouped_samples(selection, None)
    }

    /// Оставляет кварталы дат выделения.
    pub fn filter_quarters(&self, selection: &Selection) -> Result<SheetsTransaction, EditError> {
        self.samples(selection, Some(DateGroup::Month), |month| {
            quarters::around(&month)
        })
    }

    pub fn filter_grouped_samples(
        &self,
        selection: &Selection,
        group: Option<DateGroup>,
    ) -> Result<SheetsTransaction, EditError> {
        self.samples(selection, group, |value| vec![value])
    }

    /// `spread` дополняет образец соседними значениями.
    fn samples(
        &self,
        selection: &Selection,
        group: Option<DateGroup>,
        spread: impl Fn(String) -> Vec<String>,
    ) -> Result<SheetsTransaction, EditError> {
        let mut filter = self.sample_filter(selection)?;
        let sheet = selection.sheet;
        let samples = selection.range();
        let data = self.book.sheet(sheet).ok_or(BookError::UnknownSheet)?;
        let mut count = 0;
        for column in samples.start.column..=samples.end.column {
            let mut values = BTreeMap::new();
            for row in samples.start.row..=samples.end.row {
                if data.filtered_rows.contains(&row) || data.hidden_rows.contains(&row) {
                    continue;
                }
                let value =
                    self.grouped_value(CellKey::new(sheet, Cell::new(row, column)), group)?;
                if !value.is_empty() {
                    if value.len() > 1024 {
                        return Err(EditError::Locked(COLUMN));
                    }
                    for value in spread(value) {
                        values.entry(value.to_lowercase()).or_insert(value);
                    }
                    if count + values.len() > RowFilter::MAX_VALUES {
                        return Err(EditError::TooManyCells(samples));
                    }
                }
            }
            count += values.len();
            let list = values.into_values().collect();
            let own = ColumnFilter::Values { list, group };
            filter.columns.insert(column, own);
        }
        self.set_filter(sheet, filter)
    }

    fn sample_filter(&self, selection: &Selection) -> Result<RowFilter, EditError> {
        let sheet = selection.sheet;
        let samples = selection.range();
        let data = self.book.sheet(sheet).ok_or(BookError::UnknownSheet)?;
        let layout = self.layout(sheet).ok_or(BookError::UnknownSheet)?;
        if layout
            .hidden_columns
            .range(samples.start.column..=samples.end.column)
            .next()
            .is_some()
        {
            return Err(EditError::Locked(Phrase::new(
                "скрытые столбцы в выделении",
                "hidden columns in the selection",
            )));
        }
        let filter = layout.filter.clone().unwrap_or_else(|| RowFilter {
            range: data.region(samples.start),
            columns: BTreeMap::new(),
        });
        let range = filter.range;
        if !range.contains(samples.start)
            || !range.contains(samples.end)
            || samples.start.row == range.start.row
            || samples.columns() as usize > RowFilter::MAX_COLUMNS
        {
            return Err(EditError::Locked(Phrase::new(
                "выделение. Выберите образцы под заголовком одной таблицы",
                "the selection. Select samples below one table header",
            )));
        }
        if u64::from(samples.rows()) * u64::from(samples.columns()) > crate::commands::MAX_CELLS {
            return Err(EditError::TooManyCells(samples));
        }
        Ok(filter)
    }

    pub fn filter_calendar(
        &self,
        selection: &Selection,
        periods: &str,
    ) -> Result<SheetsTransaction, EditError> {
        let mut filter = self.sample_filter(selection)?;
        let mut list = BTreeSet::new();
        for token in periods.split([',', ';']) {
            let period = token.trim();
            let parts = quarter_months(period).unwrap_or_else(|| vec![period.to_owned()]);
            for period in parts {
                if DateGroup::Mixed.parse(&period).is_none()
                    || !list.insert(period)
                    || list.len() > RowFilter::MAX_VALUES
                {
                    return Err(EditError::Locked(calendar::CALENDAR));
                }
            }
        }
        let groups = [DateGroup::Month, DateGroup::Year, DateGroup::Mixed];
        let group = groups.into_iter().find(|group| group.accepts(&list));
        let own = ColumnFilter::Values {
            list,
            group: Some(group.ok_or(EditError::Locked(calendar::CALENDAR))?),
        };
        filter.columns.insert(selection.active.column, own);
        self.set_filter(selection.sheet, filter)
    }

    /// Меняет условие столбца этой ячейки, остальные сохраняет. `None` убирает
    /// его, а вместе с последним условием снимает и фильтр.
    pub fn filter_column(
        &self,
        key: CellKey,
        own: Option<ColumnFilter>,
    ) -> Result<SheetsTransaction, EditError> {
        let (sheet, column) = (key.sheet, key.cell.column);
        let data = self.book.sheet(sheet).ok_or(BookError::UnknownSheet)?;
        let known = self.layout(sheet).and_then(|layout| layout.filter.clone());
        let mut filter = known.unwrap_or_else(|| RowFilter {
            range: data.region(key.cell),
            columns: BTreeMap::new(),
        });
        match own {
            Some(own) => filter.columns.insert(column, own),
            None => filter.columns.remove(&column),
        };
        match filter.columns.is_empty() {
            true => self.clear_filter(sheet, filter.range),
            false => self.set_filter(sheet, filter),
        }
    }

    fn check_filter(&self, sheet: SheetId, range: Range) -> Result<(), EditError> {
        let layout = self.layout(sheet).ok_or(BookError::UnknownSheet)?;
        if let Some(reason) = self.structure_lock(sheet, LockScope::Cells) {
            return Err(EditError::Locked(reason));
        }
        if let Some(barrier) = self
            .barriers
            .iter()
            .find(|b| b.sheet == sheet && b.range.is_none())
        {
            return Err(EditError::Locked(barrier.reason));
        }
        if layout.filter_locked
            || layout.filter.as_ref().is_some_and(|f| f.range != range)
            || self.book.tables().iter().any(|t| t.sheet == sheet)
        {
            return Err(EditError::Locked(CONFLICT));
        }
        Ok(())
    }

    /// Полный календарный день для группировки XLSX. Форматы без года
    /// или с часами остаются строковыми критериями по отображаемому тексту.
    pub fn filter_day(&self, key: CellKey) -> Option<ro_calc::datetime::Date> {
        self.calendar_day(key, false)
    }

    fn calendar_day(&self, key: CellKey, with_time: bool) -> Option<ro_calc::datetime::Date> {
        let Value::Number(serial) = self.book.value(key) else {
            return None;
        };
        let format = &self.format(key).number;
        if !format.is_date() || serial < 0. {
            return None;
        }
        // Excel при сохранении экранирует точки в маске dd.mm.yyyy.
        // Сравниваем разделители, не меняя исходный формат ячейки.
        let mut code = format.code().to_ascii_lowercase();
        if code.contains('\\') {
            code = code
                .replace(r"\.", ".")
                .replace(r"\-", "-")
                .replace(r"\/", "/");
        }
        let mask = if with_time {
            match code.split_once(' ') {
                Some((date, "h:mm" | "hh:mm" | "h:mm:ss" | "hh:mm:ss")) => date,
                _ => code.as_str(),
            }
        } else {
            code.as_str()
        };
        if !matches!(
            mask,
            "m/d/yyyy"
                | "mm/dd/yyyy"
                | "d/m/yyyy"
                | "dd/mm/yyyy"
                | "dd.mm.yyyy"
                | "d.m.yyyy"
                | "yyyy-mm-dd"
                | "d-mmm-yy"
        ) {
            return None;
        }
        let offset = if self.book.settings.date_1904 {
            ro_calc::datetime::OFFSET_1904
        } else {
            0.
        };
        ro_calc::datetime::from_serial(serial.floor() + offset).filter(|date| date.day != 0)
    }

    /// Каноническая строка для XLSX не зависит от языка окна. Для формулы
    /// это только образец, весь столбец проверяем перед применением.
    pub fn filter_value(&self, key: CellKey) -> Result<String, EditError> {
        let view = self.book.view(key);
        if view.state != ro_calc::CalculationState::Current || view.spilled_from.is_some() {
            return Err(EditError::Locked(COLUMN));
        }
        match view.value {
            Value::Blank => Ok(String::new()),
            Value::Text(text) => Ok(text.to_string()),
            Value::Number(number) if self.format(key).number.is_general() => Ok(number.to_string()),
            Value::Number(_) => {
                if let Some(date) = self.filter_day(key) {
                    return Ok(format!(
                        "{:04}-{:02}-{:02}",
                        date.year, date.month, date.day
                    ));
                }
                let text = self.shown(key, ro_i18n::Language::English).text;
                if text.is_empty()
                    || text.chars().all(|c| c == '#')
                    || text.len() > 1024
                    || text.chars().any(char::is_control)
                {
                    return Err(EditError::Locked(COLUMN));
                }
                Ok(text)
            }
            _ => Err(EditError::Locked(COLUMN)),
        }
    }

    /// Та же проверка при чтении XLSX. Чужой набор скрытых строк нельзя
    /// приписывать простому фильтру, если условие даёт другой результат.
    pub fn filter_rows(
        &self,
        sheet: SheetId,
        filter: &RowFilter,
    ) -> Result<(BTreeSet<u32>, BTreeSet<Cell>), EditError> {
        let RowFilter { range, columns } = filter;
        if range.end.row >= MAX_ROWS
            || range.end.column >= MAX_COLUMNS
            || range.start.row >= range.end.row
            || columns.is_empty()
            || columns.len() > RowFilter::MAX_COLUMNS
            || columns
                .keys()
                .any(|c| !(range.start.column..=range.end.column).contains(c))
        {
            return Err(EditError::Locked(RANGE));
        }
        if u64::from(range.rows()) * columns.len() as u64 > crate::commands::MAX_CELLS
            || columns.values().map(ColumnFilter::size).sum::<usize>() > RowFilter::MAX_VALUES
        {
            return Err(EditError::TooManyCells(*range));
        }
        for own in columns.values() {
            own.check()?;
        }
        let data = self.book.sheet(sheet).ok_or(BookError::UnknownSheet)?;
        let layout = self.layout(sheet).ok_or(BookError::UnknownSheet)?;
        if data
            .hidden_rows
            .range(range.start.row..=range.end.row)
            .next()
            .is_some()
            || layout
                .merged
                .iter()
                .any(|m| m.intersection(range).is_some())
        {
            return Err(EditError::Locked(Phrase::new(
                "скрытые вручную строки или объединённые ячейки",
                "manually hidden rows or merged cells",
            )));
        }
        let matchers: Vec<(u32, Matcher)> = columns
            .iter()
            .map(|(column, own)| {
                let numbers = || self.filter_numbers(sheet, *range, *column);
                (*column, Matcher::new(own, numbers))
            })
            .collect();
        let mut formulas = formulas::Verification::default();
        let mut rows = BTreeSet::new();
        for row in range.start.row + 1..=range.end.row {
            // Проверяем и остальные ключи после несовпадения, чтобы не
            // пропустить формулу или неподдерживаемый тип в скрытой строке.
            for (column, matcher) in &matchers {
                let key = CellKey::new(sheet, Cell::new(row, *column));
                formulas.include(self, key, *range)?;
                if !matcher.accepts(self, key)? {
                    rows.insert(row);
                }
            }
        }
        let inputs = formulas.verify(self)?;
        Ok((rows, inputs))
    }

    pub(crate) fn apply_filter(&mut self, change: &FilterChange) -> Result<Operation, EditError> {
        let sheet = change.sheet;
        let layout = self.sheet_layout(sheet)?;
        let inputs = std::mem::replace(&mut layout.filter_inputs, change.inputs.clone());
        let target = std::mem::replace(&mut layout.filter, change.target.clone());
        let rows = self.book.replace_filtered_rows(sheet, change.rows.clone());
        Ok(Operation::Filter(FilterChange {
            sheet,
            target,
            rows,
            inputs,
        }))
    }

    /// Изменение ключа могло бы сделать критерий и скрытые строки
    /// противоречивыми. Сначала пользователь снимает отбор.
    pub(crate) fn check_filter_key(&self, key: CellKey) -> Result<(), EditError> {
        if let Some(layout) = self.layout(key.sheet)
            && let Some(filter) = &layout.filter
            && (layout.filter_inputs.contains(&key.cell)
                || (filter.columns.contains_key(&key.cell.column)
                    && filter.range.contains(key.cell)
                    && filter.range.start.row != key.cell.row))
        {
            return Err(EditError::Locked(ACTIVE));
        }
        Ok(())
    }
}
