//! Расстановка готовой сводной по ячейкам: заголовки, подписи и значения.

use std::collections::{HashMap, HashSet};

use ro_calc::{Cell, Range, Value};
use ro_i18n::Language;

use super::group::View;
use super::lines::Cube;
use super::model::PivotData;
use super::records::update_items;
use super::subtotal::Measure;
use super::{
    LineKind, PivotCaptions, PivotField, PivotForm, PivotItem, PivotLine, PivotRecords, PivotTable,
};
use crate::{EditError, NumberFormat, Workbook};

/// Наибольшая область значений вместе с пустыми ячейками.
const MAX_AREA: usize = 2_000_000;

/// Язык подписей, счёт дат книги и текущий день.
#[derive(Debug, Clone, Copy)]
pub(super) struct Words {
    pub language: Language,
    pub date_1904: bool,
    /// Сегодня в системе 1900.
    pub now: f64,
}

impl Words {
    fn pick(self, russian: &'static str, english: &'static str) -> &'static str {
        self.language.pick(russian, english)
    }
}

/// Содержимое ячейки сводной.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Placed {
    pub cell: Cell,
    pub value: Value,
    pub number: Option<NumberFormat>,
    /// Отступ подписи строки. У остальных ячеек он не меняется.
    pub indent: Option<u8>,
}

impl PivotCaptions {
    /// Итог с подписью вместо пустого места или ошибки.
    fn shown(&self, value: Value) -> Value {
        let text = match &value {
            Value::Blank => &self.blank,
            Value::Error(_) => &self.error,
            _ => return value,
        };
        let Some(text) = text else {
            return value;
        };
        let number = text.trim().replace(',', ".").parse::<f64>().ok();
        match number.filter(|own| own.is_finite()) {
            Some(number) => Value::Number(number),
            None => Value::text(text),
        }
    }
}

impl PivotTable {
    /// Пересчитывает сводную по записям и расставляет её ячейки. Положение
    /// левого верхнего угла без фильтра остаётся прежним, если фильтру над
    /// ним хватает места.
    pub(super) fn arrange(
        &mut self,
        data: &PivotData<'_>,
        words: Words,
    ) -> Result<Vec<Placed>, EditError> {
        let model = match data {
            PivotData::Cells(records) => {
                self.fit_groups(records);
                let view = self.view(records, words.date_1904);
                self.follow(&view, words.date_1904, Some(records))?;
                None
            }
            PivotData::Model(model) => {
                let (records, members) = model.records(self)?;
                self.follow(&View::plain(&records), words.date_1904, None)?;
                model.sort(self, &members);
                model.describe(self);
                Some((model, members))
            }
        };
        // Номера полей уже новые, поэтому столбцы собираются ещё раз.
        let view = match data {
            PivotData::Cells(records) => Some(self.view(records, words.date_1904)),
            PivotData::Model(_) => None,
        };
        let rejected = self.rejected(|field, item| item_text(field, item, words), words);
        let cube = match (data, &model) {
            (PivotData::Cells(_), _) => {
                Cube::new(self, view.as_ref().ok_or(EditError::PastEdge)?, rejected)?
            }
            (_, Some((model, members))) => model.cube(self, members, &rejected)?,
            (PivotData::Model(model), None) => model.cube(self, &HashMap::new(), &rejected)?,
        };
        let (rows, columns) = (cube.row_lines(), cube.column_lines());
        let area = rows.len().saturating_mul(columns.len());
        if area > MAX_AREA {
            return Err(EditError::TooManyCells(self.range));
        }
        let cells = cube.cells(&rows, &columns);
        let sliced = (0..self.fields.len()).filter(|field| {
            let own = &self.fields[*field];
            own.is_sliced || own.group.is_some() && !own.items.is_empty()
        });
        let present: Vec<_> = sliced.map(|field| (field, cube.present(field))).collect();
        for (field, present) in present {
            for (index, item) in self.fields[field].items.iter_mut().enumerate() {
                item.is_empty = !present.contains(&index);
            }
        }
        self.header_rows = match (self.columns.len(), self.splits_columns()) {
            (0, true) => 1 + u32::from(self.shows_values_row()),
            (0, false) => 1 + u32::from(self.names_corner()),
            (count, false) => count as u32 + 1,
            (count, true) => count as u32 + 2,
        };
        self.label_columns = match self.form {
            // Одни итоги без групп подписей слева не имеют.
            _ if self.rows.is_empty()
                && self.columns.is_empty()
                && !self.values.is_empty()
                && !self.splits_rows() =>
            {
                0
            }
            PivotForm::Compact => 1,
            _ => (self.rows.len() + usize::from(self.splits_rows())).max(1) as u32,
        };
        let mut start = self.range.start;
        if !self.pages.is_empty() {
            start.row = start.row.max(self.pages.len() as u32 + 1);
        }
        let height = (self.header_rows as usize + rows.len()).max(2);
        let width = self.label_columns as usize + columns.len();
        let end = (
            start.row as usize + height - 1,
            start.column as usize + width - 1,
        );
        if end.0 >= ro_calc::MAX_ROWS as usize || end.1 >= ro_calc::MAX_COLUMNS as usize {
            return Err(EditError::PastEdge);
        }
        self.range = Range::new(start, Cell::new(end.0 as u32, end.1 as u32));
        (self.row_lines, self.column_lines) = (rows, columns);
        let mut output = Vec::new();
        self.place_pages(words, &mut output);
        self.place_header(words, &mut output);
        self.place_labels(words, &mut output);
        let corner = Cell::new(
            start.row + self.header_rows,
            start.column + self.label_columns,
        );
        for (down, line) in cells.into_iter().enumerate() {
            let is_header = self.measure(&self.rows, &self.row_lines[down]) == Measure::Nothing;
            for (over, value) in line.into_iter().enumerate() {
                let own = self.value_at(&self.row_lines[down], &self.column_lines[over]);
                let value = match is_header || self.values.is_empty() {
                    true => value,
                    false => self.captions.shown(value),
                };
                output.push(Placed {
                    cell: Cell::new(corner.row + down as u32, corner.column + over as u32),
                    value,
                    number: self.values.get(own).and_then(|value| {
                        let share = || NumberFormat::new("0.00%");
                        let is_share = value.show.is_percentage();
                        value.number.clone().or_else(|| is_share.then(share))
                    }),
                    indent: None,
                });
            }
        }
        output.retain(|placed| self.contains(placed.cell));
        Ok(output)
    }

    /// Сопоставляет поля со столбцами источника по именам. Поле исчезнувшего
    /// столбца уходит, для нового появляется.
    fn follow(
        &mut self,
        records: &View<'_>,
        date_1904: bool,
        source: Option<&PivotRecords>,
    ) -> Result<(), EditError> {
        let same =
            |field: &PivotField, name: &String| field.name.to_lowercase() == name.to_lowercase();
        let mut old = std::mem::take(&mut self.fields)
            .into_iter()
            .map(Some)
            .collect::<Vec<_>>();
        let mut places = vec![None; old.len()];
        for (index, name) in records.names.iter().enumerate() {
            let find = |is_own: &dyn Fn(&PivotField) -> bool| {
                let mut all = old.iter();
                all.position(|field| field.as_ref().is_some_and(is_own))
            };
            // Прежние версии RustOffice убирали пробелы по краям имени.
            let alike = |field: &PivotField| {
                let (own, name) = (field.name.trim(), name.trim());
                own.to_lowercase() == name.to_lowercase() && !records.names.contains(&field.name)
            };
            let known = find(&|field| same(field, name)).or_else(|| find(&alike));
            let field = known.and_then(|at| {
                places[at] = Some(index);
                old[at].take()
            });
            self.fields.push(PivotField {
                name: name.clone(),
                is_date: records.dates[index],
                ..field.unwrap_or_else(|| PivotField::new(name))
            });
        }
        let place = |field: &usize| places.get(*field).copied().flatten();
        for axis in [&mut self.rows, &mut self.columns, &mut self.pages] {
            *axis = axis.iter().filter_map(place).collect();
        }
        let (mut moved, mut next) = (Vec::new(), 0);
        self.values.retain_mut(|value| {
            let known = place(&value.field);
            value.field = known.unwrap_or_default();
            moved.push(known.map(|_| next));
            next += usize::from(known.is_some());
            known.is_some()
        });
        self.follow_values(|at| moved.get(at).copied().flatten());
        for index in 0..self.fields.len() {
            let axes = [&self.rows, &self.columns, &self.pages];
            let is_used = axes.iter().any(|axis| axis.contains(&index));
            let by_lists = !self.ignores_lists;
            let group = self.fields[index].group.clone().filter(|_| is_used);
            if let (Some(group), Some(source)) = (group, source) {
                // Excel перечисляет все месяцы, даже без записей.
                let base = group.base.to_lowercase();
                let names = &source.names;
                let base = names.iter().position(|own| own.to_lowercase() == base);
                let dates = base.map_or(&[][..], |at| &source.columns[at]);
                let domain = group.domain(dates, date_1904);
                update_items(&mut self.fields[index], &domain, by_lists)?;
            } else if is_used || self.fields[index].is_sliced {
                update_items(&mut self.fields[index], &records.columns[index], by_lists)?;
            } else {
                self.fields[index].items.clear();
            }
        }
        Ok(())
    }

    fn place_pages(&self, words: Words, output: &mut Vec<Placed>) {
        let Some(area) = self.page_range() else {
            return;
        };
        for (row, field) in (area.start.row..).zip(&self.pages) {
            let field = &self.fields[*field];
            let is_idle = |item: &PivotItem| field.group.is_some() && item.is_empty;
            let mut shown = field
                .items
                .iter()
                .filter(|item| !item.is_hidden && !is_idle(item));
            let (first, second) = (shown.next(), shown.next());
            let (value, number) = match (first, second) {
                (Some(item), None) if field.items.len() > 1 => label(field, item, words),
                _ if field.is_filtered() => {
                    let text = words.pick("(несколько элементов)", "(Multiple Items)");
                    (Value::text(text), None)
                }
                _ => (Value::text(words.pick("(Все)", "(All)")), None),
            };
            let at = |column| Cell::new(row, area.start.column + column);
            output.push(text(at(0), field.title()));
            output.push(Placed {
                cell: at(1),
                value,
                number,
                indent: None,
            });
        }
    }

    fn place_header(&self, words: Words, output: &mut Vec<Placed>) {
        let start = self.range.start;
        let at = |row: u32, column: u32| Cell::new(start.row + row, start.column + column);
        let last = self.header_rows - 1;
        let is_compact = self.form == PivotForm::Compact;
        if self.label_columns == 0 {
            // Подписывать нечего.
        } else if is_compact || self.rows.is_empty() {
            let title = self.captions.rows.as_deref();
            let title = title.unwrap_or(words.pick("Названия строк", "Row Labels"));
            let is_empty = self.columns.is_empty() && self.values.is_empty();
            let title = match self.rows.is_empty() {
                true if is_empty => &self.name,
                true if self.splits_rows() => self.values_title(words),
                true => "",
                false => title,
            };
            output.push(text(at(last, 0), title));
        } else {
            for (column, field) in (0..).zip(&self.rows) {
                output.push(text(at(last, column), self.fields[*field].title()));
            }
            if self.splits_rows() {
                let title = self.values_title(words);
                output.push(text(at(last, self.rows.len() as u32), title));
            }
        }
        if let [only] = self.values.as_slice()
            && (!self.columns.is_empty() || self.names_corner())
        {
            output.push(text(at(0, 0), &only.name));
        }
        if self.columns.is_empty() && self.splits_columns() && self.shows_values_row() {
            output.push(text(at(0, self.label_columns), self.values_title(words)));
        }
        if !self.columns.is_empty() {
            let title = self.captions.columns.as_deref();
            let title = title.unwrap_or(words.pick("Названия столбцов", "Column Labels"));
            if is_compact {
                output.push(text(at(0, self.label_columns), title));
            } else {
                for (column, field) in (self.label_columns..).zip(&self.columns) {
                    output.push(text(at(0, column), self.fields[*field].title()));
                }
                if self.splits_columns() {
                    let column = self.label_columns + self.columns.len() as u32;
                    output.push(text(at(0, column), self.values_title(words)));
                }
            }
        }
        let mut before: Option<&PivotLine> = None;
        for (column, line) in (self.label_columns..).zip(&self.column_lines) {
            self.place_column(line, before, at(0, column), words, output);
            before = Some(line);
        }
    }

    fn place_column(
        &self,
        line: &PivotLine,
        before: Option<&PivotLine>,
        top: Cell,
        words: Words,
        output: &mut Vec<Placed>,
    ) {
        let name = self.values.get(line.value).map(|value| value.name.as_str());
        let name = name.unwrap_or_default();
        let at = |row: u32| Cell::new(top.row + row, top.column);
        if self.columns.is_empty() {
            // Названия значений на строках повторять сверху незачем.
            let total = words.pick("Итог", "Total");
            let name = match self.splits_rows() {
                true if self.is_classic => total,
                true => "",
                false if self.names_corner() => total,
                false => name,
            };
            output.push(text(at(self.header_rows - 1), name));
            return;
        }
        let is_first = line.value == 0;
        match line.kind {
            LineKind::Grand => {
                let title = match self.splits_columns() {
                    true => format!("{} {name}", words.pick("Итог", "Total")),
                    false => self.grand(words).to_owned(),
                };
                output.push(text(at(1), &title));
            }
            LineKind::Subtotal => {
                let depth = line.path.len() - 1;
                let field = &self.fields[self.columns[depth]];
                let title = item_text(field, &field.items[line.path[depth]], words);
                let title = match (line.total, self.splits_columns()) {
                    (None, true) => format!("{title} {name}"),
                    (None, false) => format!("{title} {}", words.pick("Итог", "Total")),
                    (Some(own), true) => {
                        format!("{title} {} {name}", own.word().get(words.language))
                    }
                    (Some(own), false) => format!("{title} {}", own.word().get(words.language)),
                };
                output.push(text(at(depth as u32 + 1), &title));
            }
            LineKind::Item => {
                let known = before.filter(|line| line.kind == LineKind::Item);
                let known = known.map_or(&[][..], |line| &line.path);
                for (depth, item) in line.path.iter().enumerate() {
                    let is_same = known.get(..=depth) == Some(&line.path[..=depth]);
                    if is_same || !is_first {
                        continue;
                    }
                    let field = &self.fields[self.columns[depth]];
                    let (value, number) = label(field, &field.items[*item], words);
                    output.push(Placed {
                        cell: at(depth as u32 + 1),
                        value,
                        number,
                        indent: None,
                    });
                }
                if self.splits_columns() {
                    output.push(text(at(self.header_rows - 1), name));
                }
            }
        }
    }

    fn place_labels(&self, words: Words, output: &mut Vec<Placed>) {
        let start = self.range.start;
        let first = output.len();
        self.place_names(words, output);
        self.repeat_labels(words, output, first);
        for placed in &mut output[first..] {
            let row = placed.cell.row - start.row - self.header_rows;
            let depth = match self.form {
                PivotForm::Compact => self.depth(row as usize),
                _ => 0,
            };
            let step = self.indent.saturating_add(1);
            placed.indent = Some(depth.saturating_mul(step));
        }
    }

    /// Стоит ли имя единственного значения в углу над подписями строк.
    fn names_corner(&self) -> bool {
        self.is_classic
            && self.columns.is_empty()
            && self.values.len() == 1
            && !self.rows.is_empty()
    }

    fn values_title(&self, words: Words) -> &str {
        let own = self.captions.values.as_deref();
        own.unwrap_or(words.pick("Значения", "Values"))
    }

    /// Повторяет подписи внешних групп в строках, где они не стоят.
    fn repeat_labels(&self, words: Words, output: &mut Vec<Placed>, first: usize) {
        let repeats = |field: &usize| self.fields[*field].repeats_label;
        let is_idle = self.form == PivotForm::Compact || self.merges_labels;
        if is_idle || !self.rows.iter().any(repeats) {
            return;
        }
        let known: HashSet<Cell> = output[first..].iter().map(|own| own.cell).collect();
        let start = self.range.start;
        for (row, line) in (start.row + self.header_rows..).zip(&self.row_lines) {
            // В строке итога повторяются только группы снаружи неё.
            let depth = line.path.len() - usize::from(line.kind == LineKind::Subtotal);
            for (level, item) in line.path.iter().enumerate().take(depth) {
                let cell = Cell::new(row, start.column + level as u32);
                let field = self.rows[level];
                if !repeats(&field) || known.contains(&cell) {
                    continue;
                }
                let field = &self.fields[field];
                let (value, number) = label(field, &field.items[*item], words);
                output.push(Placed {
                    cell,
                    value,
                    number,
                    indent: None,
                });
            }
        }
    }

    /// Уровень подписи строки в сжатой форме.
    fn depth(&self, row: usize) -> u8 {
        let Some(line) = self.row_lines.get(row) else {
            return 0;
        };
        let is_value = self.splits_rows() && !line.is_title && line.kind == LineKind::Item;
        let depth = match is_value {
            true => line.path.len(),
            false => line.path.len().saturating_sub(1),
        };
        u8::try_from(depth).unwrap_or(u8::MAX)
    }

    fn place_names(&self, words: Words, output: &mut Vec<Placed>) {
        let start = self.range.start;
        let mut known: &[usize] = &[];
        for (row, line) in (start.row + self.header_rows..).zip(&self.row_lines) {
            let at = |column: usize| Cell::new(row, start.column + column as u32);
            if self.label_columns == 0 {
                continue;
            }
            let is_split = self.splits_rows();
            let own = self.values.get(line.value).filter(|_| is_split);
            let own = own.map_or("", |value| value.name.as_str());
            if self.rows.is_empty() {
                let name = self.values.get(line.value).map(|value| value.name.as_str());
                let name = name.filter(|_| self.values.len() == 1 || is_split);
                let name = name.unwrap_or(words.pick("Итог", "Total"));
                output.push(text(at(0), name));
                continue;
            }
            let Some(depth) = line.path.len().checked_sub(1) else {
                let title = match is_split {
                    true => format!("{} {own}", words.pick("Итог", "Total")),
                    false => self.grand(words).to_owned(),
                };
                output.push(text(at(0), &title));
                known = &[];
                continue;
            };
            if line.kind == LineKind::Subtotal {
                let field = &self.fields[self.rows[depth]];
                let title = item_text(field, &field.items[line.path[depth]], words);
                let word = match (line.total, is_split) {
                    (Some(total), true) => format!("{} {own}", total.word().get(words.language)),
                    (None, true) => own.to_owned(),
                    (Some(total), false) => total.word().get(words.language).to_owned(),
                    (None, false) => words.pick("Итог", "Total").to_owned(),
                };
                let column = match self.form {
                    PivotForm::Compact => 0,
                    _ => depth,
                };
                output.push(text(at(column), &format!("{title} {word}")));
                known = &[];
                continue;
            }
            if is_split && !line.is_title {
                let column = match self.form {
                    PivotForm::Compact => 0,
                    _ => self.rows.len(),
                };
                output.push(text(at(column), own));
                // Подписи групп стоят в заголовке или у первого значения.
                if self.form != PivotForm::Tabular || line.value > 0 {
                    known = &line.path;
                    continue;
                }
            }
            let first = match self.form {
                // В табличной форме внешние подписи стоят в первой строке группы.
                PivotForm::Tabular => {
                    let same = known.iter().zip(&line.path);
                    same.take_while(|(a, b)| a == b).count().min(depth)
                }
                _ => depth,
            };
            for level in first..=depth {
                let field = &self.fields[self.rows[level]];
                let (value, number) = label(field, &field.items[line.path[level]], words);
                output.push(Placed {
                    cell: at(if self.form == PivotForm::Compact {
                        0
                    } else {
                        level
                    }),
                    value,
                    number,
                    indent: None,
                });
            }
            known = &line.path;
        }
    }

    fn grand(&self, words: Words) -> &str {
        let own = self.captions.total.as_deref();
        own.unwrap_or(words.pick("Общий итог", "Grand Total"))
    }
}

fn text(cell: Cell, text: &str) -> Placed {
    Placed {
        cell,
        value: match text.is_empty() {
            true => Value::Blank,
            false => Value::text(text),
        },
        number: None,
        indent: None,
    }
}

/// Подпись значения поля. Число и дата остаются числами.
fn label(field: &PivotField, item: &PivotItem, words: Words) -> (Value, Option<NumberFormat>) {
    if let Some(caption) = &item.caption {
        return (Value::text(caption), None);
    }
    let group = field.group.as_ref();
    let text = group.and_then(|own| own.label(&item.value, words.language, words.date_1904));
    if let Some(text) = text {
        return (Value::text(text), None);
    }
    match &item.value {
        Value::Blank => (Value::text(words.pick("(пусто)", "(blank)")), None),
        Value::Number(number) if field.is_date => {
            let code = match number.fract() == 0.0 {
                true => NumberFormat::DATE,
                false => NumberFormat::DATE_TIME,
            };
            (item.value.clone(), Some(NumberFormat::new(code)))
        }
        // Подпись ЛОЖЬ в сводной — текст, сама ячейка логической не бывает.
        Value::Bool(flag) => {
            let text = match flag {
                true => words.pick("ИСТИНА", "TRUE"),
                false => words.pick("ЛОЖЬ", "FALSE"),
            };
            (Value::text(text), None)
        }
        value => (value.clone(), None),
    }
}

/// То же текстом, для подписей вида «Север Итог».
fn item_text(field: &PivotField, item: &PivotItem, words: Words) -> String {
    let (value, number) = label(field, item, words);
    number
        .unwrap_or_default()
        .render(&value, words.language, words.date_1904)
        .text
}

impl Workbook {
    pub(super) fn pivot_words(&self) -> Words {
        Words {
            language: self.book.environment.language,
            date_1904: self.book.settings.date_1904,
            now: self.book.environment.now,
        }
    }

    /// Значение поля так, как его видно в сводной.
    pub fn pivot_item(&self, field: &PivotField, item: &PivotItem) -> String {
        item_text(field, item, self.pivot_words())
    }
}
