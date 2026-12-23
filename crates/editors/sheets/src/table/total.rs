//! Итог столбца: функция ПРОМЕЖУТОЧНЫЕ.ИТОГИ, подпись или своя формула.

use ro_calc::syntax::{Expr, StructuredRef};
use ro_calc::{Cell, CellKey, Formula, FormulaKind, Table, Value};
use ro_i18n::Phrase;

use crate::Workbook;

/// Готовые итоги из списка Excel. Скрытые строки они не считают.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotalKind {
    Average,
    /// Непустые ячейки.
    Count,
    /// Ячейки с числами.
    Numbers,
    Max,
    Min,
    Sum,
    Deviation,
    Variance,
}

impl TotalKind {
    pub const ALL: [Self; 8] = [
        Self::Sum,
        Self::Average,
        Self::Count,
        Self::Numbers,
        Self::Max,
        Self::Min,
        Self::Deviation,
        Self::Variance,
    ];

    fn code(self) -> u32 {
        match self {
            Self::Average => 101,
            Self::Numbers => 102,
            Self::Count => 103,
            Self::Max => 104,
            Self::Min => 105,
            Self::Deviation => 107,
            Self::Sum => 109,
            Self::Variance => 110,
        }
    }

    /// Имя функции в описании таблицы и в запросе агента.
    pub fn name(self) -> &'static str {
        match self {
            Self::Average => "average",
            Self::Numbers => "countNums",
            Self::Count => "count",
            Self::Max => "max",
            Self::Min => "min",
            Self::Deviation => "stdDev",
            Self::Sum => "sum",
            Self::Variance => "var",
        }
    }

    pub fn title(self) -> Phrase {
        match self {
            Self::Average => Phrase::new("Среднее", "Average"),
            Self::Numbers => Phrase::new("Количество чисел", "Count numbers"),
            Self::Count => Phrase::new("Количество", "Count"),
            Self::Max => Phrase::new("Максимум", "Max"),
            Self::Min => Phrase::new("Минимум", "Min"),
            Self::Deviation => Phrase::new("Смещённое отклонение", "Standard deviation"),
            Self::Sum => Phrase::new("Сумма", "Sum"),
            Self::Variance => Phrase::new("Смещённая дисперсия", "Variance"),
        }
    }

    pub(super) fn formula(self, table: &str, column: &str) -> Formula {
        let column = Expr::Structured(StructuredRef {
            table: Some(table.to_owned()),
            items: Vec::new(),
            columns: Some((column.to_owned(), None)),
        });
        let code = Expr::Number(f64::from(self.code()));
        let call = Expr::Call("SUBTOTAL".to_owned(), vec![code, column]);
        Formula::from_expr(call, FormulaKind::Dynamic)
    }
}

/// Что стоит в строке итогов под столбцом.
#[derive(Debug, Clone, PartialEq)]
pub enum ColumnTotal {
    Empty,
    Label(String),
    Kind(TotalKind),
    /// Своя формула в английской записи.
    Custom(String),
}

impl Workbook {
    /// Итог столбца таблицы, номер считается от её левого края.
    pub fn column_total(&self, table: &Table, index: usize) -> ColumnTotal {
        let column = table.range.start.column + index as u32;
        let key = CellKey::new(table.sheet, Cell::new(table.range.end.row, column));
        if !table.has_totals {
            return ColumnTotal::Empty;
        }
        if let Some(formula) = self.book.formula(key) {
            let title = table.columns.get(index).map(|column| &column.name);
            let own = |kind: &TotalKind| {
                title.is_some_and(|title| *formula.expr == *kind.formula(&table.name, title).expr)
            };
            let known = TotalKind::ALL.into_iter().find(own);
            return match known {
                Some(kind) => ColumnTotal::Kind(kind),
                None => ColumnTotal::Custom(formula.source.clone()),
            };
        }
        match self.book.value(key) {
            Value::Blank => ColumnTotal::Empty,
            Value::Text(text) => ColumnTotal::Label(text.to_string()),
            value => ColumnTotal::Label(
                self.format(key)
                    .number
                    .render(
                        &value,
                        self.book.environment.language,
                        self.book.settings.date_1904,
                    )
                    .text,
            ),
        }
    }
}
