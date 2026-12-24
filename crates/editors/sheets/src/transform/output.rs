//! Заголовки, предпросмотр и запись рассчитанных значений на новый лист.

use super::data::{Datum, Source};
use super::{Aggregate, LIMIT, Transform, TransformResult, check_stop};
use crate::{CellFormat, Content, EditError, NumberFormat, Operation, SheetsTransaction, Workbook};
use ro_calc::{Cell, CellKey, Value};
use ro_i18n::Phrase;

impl Source<'_> {
    fn title(&self, column: u32) -> Result<String, EditError> {
        let row = self.area.range.start.row;
        let (column, part) = self.plan.original(column);
        let value = self.read(row, column)?;
        let lang = self.model.book.environment.language;
        let name = match value {
            Datum::Text(s) if s.len() > 4096 => return Err(EditError::Rule(LIMIT)),
            Datum::Text(s) => s.to_string(),
            _ => self.model.shown(self.key(row, column), lang).text,
        };
        let name = if name.trim().is_empty() {
            format!("{} {column}", lang.pick("Столбец", "Column"))
        } else {
            name
        };
        Ok(match part {
            Some(i) => format!("{name}.{i}"),
            None => name,
        })
    }

    pub fn headers(&self, fields: &[u32], plan: &Transform) -> Result<Vec<String>, EditError> {
        let mut titles = fields
            .iter()
            .map(|&c| self.title(c))
            .collect::<Result<Vec<_>, _>>()?;
        let lang = self.model.book.environment.language;
        if plan.grouped() {
            titles.push(lang.pick("Строк", "Rows").into());
        }
        for total in &plan.totals {
            let label = match total.function {
                Aggregate::Sum => lang.pick("Сумма", "Sum"),
                Aggregate::Average => lang.pick("Среднее", "Average"),
                Aggregate::Min => lang.pick("Минимум", "Minimum"),
                Aggregate::Max => lang.pick("Максимум", "Maximum"),
            };
            titles.push(format!("{} ({})", label, self.title(total.column)?));
        }
        Ok(titles)
    }
}

pub(super) fn prepare(
    book: &Workbook,
    mut edit: SheetsTransaction,
    headers: Vec<String>,
    matched: usize,
    data: Vec<Vec<Datum>>,
    stop: &dyn Fn() -> bool,
) -> Result<TransformResult, EditError> {
    let home = edit
        .selection
        .ok_or(ro_calc::BookError::UnknownSheet)?
        .sheet;
    edit.label = Phrase::new("Преобразование диапазона", "Transform range");
    let ops = &mut edit.operations;
    let key = |r: usize, c: usize| CellKey::new(home, Cell::new(r as u32, c as u32));
    let bold = book.intern(
        CellFormat {
            bold: true,
            ..book.formats[0].clone()
        },
        key(0, 0),
        ops,
    );
    for (column, title) in headers.iter().enumerate() {
        let key = key(0, column);
        ops.push(Operation::SetCell {
            key,
            content: Content::Value(Value::text(title)),
        });
        ops.push(Operation::SetStyle {
            key,
            style: Some(bold),
        });
    }
    let lang = book.book.environment.language;
    let general = NumberFormat::default();
    let date = NumberFormat::new("yyyy-mm-dd hh:mm:ss");
    let mut date_style = None;
    let mut preview = vec![headers];
    let rows = data.len();
    for (r, row) in data.into_iter().enumerate() {
        check_stop(stop)?;
        let mut line = Vec::new();
        for (c, item) in row.into_iter().enumerate() {
            let key = key(r + 1, c);
            let value = item.value();
            let is_date = matches!(item, Datum::Date(_));
            if r < 100 {
                let format = if is_date { &date } else { &general };
                let text = format
                    .render(&value, lang, book.book.settings.date_1904)
                    .text;
                line.push(text);
            }
            if value != Value::Blank {
                ops.push(Operation::SetCell {
                    key,
                    content: Content::Value(value),
                });
            }
            if is_date {
                let style = *date_style.get_or_insert_with(|| {
                    book.intern(
                        CellFormat {
                            number: date.clone(),
                            ..book.formats[0].clone()
                        },
                        key,
                        ops,
                    )
                });
                ops.push(Operation::SetStyle {
                    key,
                    style: Some(style),
                });
            }
        }
        if r < 100 {
            preview.push(line);
        }
    }
    check_stop(stop)?;
    Ok(TransformResult {
        matched,
        rows,
        preview,
        edit,
    })
}
