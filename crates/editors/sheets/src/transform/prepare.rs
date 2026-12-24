//! Разделение и типизация выполняются до отбора. Все адреса ошибок относятся
//! к исходному листу, даже если номера столбцов в задании уже сдвинулись.

use super::data::{Datum, Source};
use super::{DataKind, INVALID, LIMIT, MAX_FIELDS, MAX_TEXT, Transform};
use crate::EditError;
use ro_i18n::{Language, tr};
use std::collections::BTreeMap;

impl Transform {
    pub(super) fn prepared_width(&self, mut width: u32) -> Result<u32, EditError> {
        if let Some(s) = &self.split {
            if !(1..=width).contains(&s.column)
                || !(2..=MAX_FIELDS as u32).contains(&s.parts)
                || s.delimiter.is_empty()
                || s.delimiter.len() > 64
            {
                return Err(EditError::Rule(INVALID));
            }
            width += s.parts - 1;
        }
        if width > ro_calc::MAX_COLUMNS
            || self.convert.len() > MAX_FIELDS
            || self.convert.iter().enumerate().any(|(i, c)| {
                c.kind == DataKind::Blank
                    || !(1..=width).contains(&c.column)
                    || self.convert[..i].iter().any(|prev| prev.column == c.column)
            })
        {
            return Err(EditError::Rule(INVALID));
        }
        Ok(width)
    }

    /// Возвращает исходный столбец и номер части, начиная с единицы.
    pub(super) fn original(&self, col: u32) -> (u32, Option<u32>) {
        match &self.split {
            Some(s) if col >= s.column + s.parts => (col - (s.parts - 1), None),
            Some(s) if col >= s.column => (s.column, Some(col - s.column + 1)),
            _ => (col, None),
        }
    }
}

#[derive(Default)]
pub(super) struct Errors {
    count: usize,
    examples: Vec<String>,
}

impl Errors {
    fn record(&mut self, src: &Source<'_>, row: u32, col: u32, reason: &str) {
        self.count += 1;
        if self.examples.len() < 10 {
            let at = src.model.address(src.key(row, src.plan.original(col).0));
            self.examples.push(format!("{at} → {col} ({reason})"));
        }
    }

    pub(super) fn check(self, lang: Language) -> Result<(), EditError> {
        if self.count == 0 {
            return Ok(());
        }
        let count = self.count;
        let examples = self.examples.join(", ");
        Err(EditError::Refused(tr!(
            lang,
            "Ошибок подготовки данных: {count}. Исходная ячейка → столбец после разделения: {examples}",
            "Data preparation errors: {count}. Source cell → column after split: {examples}"
        )))
    }
}

pub(super) struct Row<'a> {
    pub source: &'a Source<'a>,
    pub index: u32,
    changed: BTreeMap<u32, Datum>,
}

impl Row<'_> {
    pub(super) fn read(&self, column: u32) -> Result<Datum, EditError> {
        if let Some(value) = self.changed.get(&column) {
            return Ok(value.clone());
        }
        self.source
            .read(self.index, self.source.plan.original(column).0)
    }

    pub(super) fn bad_cell(&self, column: u32) -> EditError {
        self.source
            .bad_cell(self.index, self.source.plan.original(column).0)
    }
}

impl<'a> Source<'a> {
    pub(super) fn prepare_row(
        &'a self,
        index: u32,
        errors: &mut Errors,
    ) -> Result<Option<Row<'a>>, EditError> {
        let mut row = Row {
            source: self,
            index,
            changed: BTreeMap::new(),
        };
        let lang = self.model.book.environment.language;
        if let Some(split) = &self.plan.split {
            let count = split.parts as usize;
            let fields = match self.read(index, split.column)? {
                Datum::Blank => vec![Datum::Blank; count],
                Datum::Text(text) => {
                    if text.len() > MAX_TEXT {
                        return Err(EditError::Rule(LIMIT));
                    }
                    text.split(split.delimiter.as_str())
                        .take(count + 1)
                        .map(|part| {
                            if part.is_empty() {
                                Datum::Blank
                            } else {
                                Datum::Text(part.into())
                            }
                        })
                        .collect()
                }
                _ => Vec::new(),
            };
            if fields.len() != count {
                let reason = lang.pick(
                    "нужен текст с заданным числом частей",
                    "expected text with the specified part count",
                );
                errors.record(self, index, split.column, reason);
                return Ok(None);
            }
            for (i, field) in fields.into_iter().enumerate() {
                row.changed.insert(split.column + i as u32, field);
            }
        }
        for rule in &self.plan.convert {
            let value = row.read(rule.column)?;
            if let Some(value) = value.convert(rule.kind, self.model.book.settings.date_1904) {
                row.changed.insert(rule.column, value);
            } else {
                let reason = match rule.kind {
                    DataKind::Boolean => "true / false",
                    DataKind::Number => lang.pick("число", "number"),
                    DataKind::Date => lang.pick("дата ГГГГ-ММ-ДД", "date YYYY-MM-DD"),
                    _ => lang.pick("текст", "text"),
                };
                errors.record(self, index, rule.column, reason);
            }
        }
        Ok((errors.count == 0).then_some(row))
    }
}
