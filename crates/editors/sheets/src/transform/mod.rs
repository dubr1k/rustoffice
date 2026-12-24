//! Локальное преобразование диапазона. Все номера столбцов в задании начинаются
//! с единицы относительно выделения. Сортировка относится к готовому результату.

mod collect;
mod data;
mod output;
mod prepare;

use crate::{EditError, SheetsTransaction, Workbook};
use ro_calc::{Area, MAX_COLUMNS, MAX_ROWS};
use ro_i18n::Phrase;
use serde::{Deserialize, Serialize};

const INVALID: Phrase = Phrase::new(
    "проверьте номера столбцов и параметры преобразования",
    "check column numbers and transformation options",
);
const LIMIT: Phrase = Phrase::new(
    "превышен лимит преобразования, уменьшите диапазон или число групп",
    "transformation limit exceeded, reduce the range or number of groups",
);
const CANCELLED: Phrase = Phrase::new("преобразование отменено", "transformation cancelled");
const MAX_SOURCE: u64 = 2_000_000;
const MAX_FIELDS: usize = 64;
const MAX_OUTPUT: usize = crate::commands::MAX_CELLS as usize;
const MAX_TEXT: usize = 16 << 20;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Transform {
    /// После разделения столбцы нумеруются заново, слева направо.
    pub split: Option<SplitColumn>,
    pub convert: Vec<ConvertColumn>,
    /// Пустой список без группировки означает все столбцы.
    pub columns: Vec<u32>,
    pub filters: Vec<TransformFilter>,
    pub distinct: bool,
    /// В каждой группе автоматически считаются строки, включая пустые значения.
    pub group_by: Vec<u32>,
    pub totals: Vec<TransformTotal>,
    pub order_by: Option<u32>,
    pub descending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitColumn {
    pub column: u32,
    pub delimiter: String,
    pub parts: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConvertColumn {
    pub column: u32,
    pub kind: DataKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransformFilter {
    pub column: u32,
    pub kind: DataKind,
    pub test: TransformTest,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataKind {
    Number,
    Date,
    Text,
    Boolean,
    Blank,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformTest {
    Equal,
    NotEqual,
    Greater,
    Less,
    AtLeast,
    AtMost,
    Contains,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransformTotal {
    pub column: u32,
    pub function: Aggregate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aggregate {
    Sum,
    Average,
    Min,
    Max,
}

#[derive(Debug, Clone)]
pub struct TransformResult {
    pub matched: usize,
    pub rows: usize,
    /// Заголовок и первые строки уже посчитанного результата.
    pub preview: Vec<Vec<String>>,
    pub edit: SheetsTransaction,
}

fn check_stop(stop: &dyn Fn() -> bool) -> Result<(), EditError> {
    if stop() {
        Err(EditError::Rule(CANCELLED))
    } else {
        Ok(())
    }
}

impl Transform {
    fn grouped(&self) -> bool {
        !self.group_by.is_empty() || !self.totals.is_empty()
    }

    fn fields(&self, width: u32) -> Result<Vec<u32>, EditError> {
        let selected = if self.grouped() {
            &self.group_by
        } else {
            &self.columns
        };
        let fields = if !self.grouped() && selected.is_empty() {
            if width as usize > MAX_FIELDS {
                return Err(EditError::Rule(LIMIT));
            }
            (1..=width).collect()
        } else {
            if selected.len() > MAX_FIELDS {
                return Err(EditError::Rule(LIMIT));
            }
            selected.clone()
        };
        let size = fields.len() + self.totals.len() + usize::from(self.grouped());
        let mut used = fields
            .iter()
            .copied()
            .chain(self.filters.iter().map(|test| test.column))
            .chain(self.totals.iter().map(|total| total.column));
        if size > MAX_FIELDS
            || self.filters.len() > 16
            || (self.grouped() && (!self.columns.is_empty() || self.distinct))
            || used.any(|c| !(1..=width).contains(&c))
            || fields
                .iter()
                .enumerate()
                .any(|(i, c)| fields[..i].contains(c))
            || self.order_by.is_some_and(|c| c == 0 || c as usize > size)
            || (self.descending && self.order_by.is_none())
        {
            return Err(EditError::Rule(INVALID));
        }
        Ok(fields)
    }
}

impl Workbook {
    /// Принимает снимок по значению. В том числе в ручном режиме пересчёт не
    /// затрагивает открытую книгу. Вызывающий сверяет ревизию перед применением.
    pub fn transform_range(
        mut self,
        area: Area,
        name: &str,
        plan: &Transform,
        stop: &dyn Fn() -> bool,
    ) -> Result<TransformResult, EditError> {
        check_stop(stop)?;
        let range = area.range;
        if range.end.row >= MAX_ROWS
            || range.end.column >= MAX_COLUMNS
            || range.start.row >= range.end.row
            || range.start.column > range.end.column
        {
            return Err(EditError::Rule(Phrase::new(
                "выберите заголовки и строки данных",
                "select headers and data rows",
            )));
        }
        if u64::from(range.rows()) * u64::from(range.columns()) > MAX_SOURCE {
            return Err(EditError::Rule(LIMIT));
        }
        let width = plan.prepared_width(range.columns())?;
        if u64::from(width) * u64::from(range.rows()) > MAX_SOURCE {
            return Err(EditError::Rule(LIMIT));
        }
        let fields = plan.fields(width)?;
        let layout = self
            .layout(area.sheet)
            .ok_or(ro_calc::BookError::UnknownSheet)?;
        if !self.range_is_visible(area.sheet, range)
            || layout
                .merged
                .iter()
                .any(|m| m.intersection(&range).is_some())
        {
            return Err(EditError::Rule(Phrase::new(
                "выберите диапазон без скрытых, отфильтрованных и объединённых ячеек",
                "select a range without hidden, filtered or merged cells",
            )));
        }
        let edit = self.add_sheet(Some(name), None)?;
        let tests = data::compile(plan, self.book.settings.date_1904)?;
        if self
            .book
            .sheets()
            .iter()
            .any(|sheet| sheet.formulas().next().is_some())
        {
            self.book.calculate_all();
        }
        check_stop(stop)?;
        let source = data::Source {
            model: &self,
            area,
            plan,
        };
        let headers = source.headers(&fields, plan)?;
        let (matched, rows) = source.collect(plan, &fields, &tests, stop)?;
        output::prepare(&self, edit, headers, matched, rows, stop)
    }
}
