//! Итоги значений: функции и доли.

use ro_calc::numeric::Sum;
use ro_calc::{ErrorKind, Value};
use ro_i18n::Phrase;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum PivotTotal {
    #[default]
    Sum,
    /// Непустые ячейки.
    Count,
    Average,
    Max,
    Min,
    Product,
    /// Ячейки с числами.
    Numbers,
    Deviation,
    DeviationAll,
    Variance,
    VarianceAll,
}

impl PivotTotal {
    pub const ALL: [Self; 11] = [
        Self::Sum,
        Self::Count,
        Self::Average,
        Self::Max,
        Self::Min,
        Self::Product,
        Self::Numbers,
        Self::Deviation,
        Self::DeviationAll,
        Self::Variance,
        Self::VarianceAll,
    ];

    /// Имя функции в описании сводной и в запросе агента.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Count => "count",
            Self::Average => "average",
            Self::Max => "max",
            Self::Min => "min",
            Self::Product => "product",
            Self::Numbers => "countNums",
            Self::Deviation => "stdDev",
            Self::DeviationAll => "stdDevp",
            Self::Variance => "var",
            Self::VarianceAll => "varp",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|total| total.name() == name)
    }

    /// Слово в подписи итога группы: «Север Сумма».
    pub(super) fn word(self) -> Phrase {
        match self {
            Self::Numbers => Self::Count.title(),
            own => own.title(),
        }
    }

    pub fn title(self) -> Phrase {
        match self {
            Self::Sum => Phrase::new("Сумма", "Sum"),
            Self::Count => Phrase::new("Количество", "Count"),
            Self::Average => Phrase::new("Среднее", "Average"),
            Self::Max => Phrase::new("Максимум", "Max"),
            Self::Min => Phrase::new("Минимум", "Min"),
            Self::Product => Phrase::new("Произведение", "Product"),
            Self::Numbers => Phrase::new("Количество чисел", "Count numbers"),
            Self::Deviation => Phrase::new("Отклонение по выборке", "StdDev"),
            Self::DeviationAll => Phrase::new("Стандартное отклонение", "StdDevp"),
            Self::Variance => Phrase::new("Дисперсия по выборке", "Var"),
            Self::VarianceAll => Phrase::new("Дисперсия", "Varp"),
        }
    }
}

/// Что показывать вместо самого итога.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PivotShow {
    #[default]
    Value,
    PercentOfTotal,
    PercentOfColumn,
    PercentOfRow,
    Index,
    /// Процент от другой группы базового поля.
    Percent,
    Difference,
    PercentDifference,
    RunningTotal,
    PercentOfRunningTotal,
    PercentOfParentRow,
    PercentOfParentColumn,
    /// Доля итога группы базового поля.
    PercentOfParent,
    /// Место среди групп базового поля. Равные делят место, следующее за ним
    /// не пропускается.
    RankAscending,
    RankDescending,
}

impl PivotShow {
    pub fn is_percentage(self) -> bool {
        matches!(
            self,
            Self::PercentOfTotal
                | Self::PercentOfColumn
                | Self::PercentOfRow
                | Self::Percent
                | Self::PercentDifference
                | Self::PercentOfRunningTotal
                | Self::PercentOfParentRow
                | Self::PercentOfParentColumn
                | Self::PercentOfParent
        )
    }

    /// Нужно ли вычислению базовое поле.
    pub fn needs_base(self) -> bool {
        self.needs_item()
            || self.is_rank()
            || matches!(
                self,
                Self::RunningTotal | Self::PercentOfRunningTotal | Self::PercentOfParent
            )
    }

    pub fn is_rank(self) -> bool {
        matches!(self, Self::RankAscending | Self::RankDescending)
    }

    /// Нужна ли ещё и группа базового поля.
    pub fn needs_item(self) -> bool {
        matches!(
            self,
            Self::Percent | Self::Difference | Self::PercentDifference
        )
    }

    /// Вычисления, которые появились в Excel 2010 и описаны в расширении.
    pub fn is_extended(self) -> bool {
        self.is_rank()
            || matches!(
                self,
                Self::PercentOfRunningTotal
                    | Self::PercentOfParentRow
                    | Self::PercentOfParentColumn
                    | Self::PercentOfParent
            )
    }

    pub const ALL: [Self; 15] = [
        Self::Value,
        Self::PercentOfTotal,
        Self::PercentOfColumn,
        Self::PercentOfRow,
        Self::PercentOfParentRow,
        Self::PercentOfParentColumn,
        Self::PercentOfParent,
        Self::Percent,
        Self::Difference,
        Self::PercentDifference,
        Self::RunningTotal,
        Self::PercentOfRunningTotal,
        Self::RankAscending,
        Self::RankDescending,
        Self::Index,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Value => "normal",
            Self::PercentOfTotal => "percentOfTotal",
            Self::PercentOfColumn => "percentOfCol",
            Self::PercentOfRow => "percentOfRow",
            Self::Index => "index",
            Self::Percent => "percent",
            Self::Difference => "difference",
            Self::PercentDifference => "percentDiff",
            Self::RunningTotal => "runTotal",
            Self::PercentOfRunningTotal => "percentOfRunningTotal",
            Self::PercentOfParentRow => "percentOfParentRow",
            Self::PercentOfParentColumn => "percentOfParentCol",
            Self::PercentOfParent => "percentOfParent",
            Self::RankAscending => "rankAscending",
            Self::RankDescending => "rankDescending",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|show| show.name() == name)
    }

    pub fn title(self) -> Phrase {
        match self {
            Self::Value => Phrase::new("Значение", "Value"),
            Self::PercentOfTotal => Phrase::new("Доля общего итога", "% of grand total"),
            Self::PercentOfColumn => Phrase::new("Доля итога столбца", "% of column total"),
            Self::Index => Phrase::new("Индекс", "Index"),
            Self::Percent => Phrase::new("Процент от группы", "% of"),
            Self::Difference => Phrase::new("Разница с группой", "Difference from"),
            Self::PercentDifference => Phrase::new("Разница с группой, %", "% difference from"),
            Self::RunningTotal => Phrase::new("Нарастающий итог", "Running total in"),
            Self::PercentOfRunningTotal => Phrase::new("Нарастающий итог, %", "% running total in"),
            Self::PercentOfParentRow => {
                Phrase::new("Доля родительской строки", "% of parent row total")
            }
            Self::PercentOfParentColumn => {
                Phrase::new("Доля родительского столбца", "% of parent column total")
            }
            Self::PercentOfParent => Phrase::new("Доля группы поля", "% of parent total"),
            Self::RankAscending => Phrase::new("Место от меньшего", "Rank smallest to largest"),
            Self::RankDescending => Phrase::new("Место от большего", "Rank largest to smallest"),
            Self::PercentOfRow => Phrase::new("Доля итога строки", "% of row total"),
        }
    }
}

/// Накопленное по записям одной ячейки.
#[derive(Debug, Clone)]
pub(super) struct Running {
    filled: u64,
    numbers: u64,
    sum: Sum,
    mean: f64,
    spread: f64,
    max: f64,
    min: f64,
    product: f64,
    error: Option<ErrorKind>,
}

impl Default for Running {
    fn default() -> Self {
        Self {
            filled: 0,
            numbers: 0,
            sum: Sum::default(),
            mean: 0.0,
            spread: 0.0,
            max: f64::NEG_INFINITY,
            min: f64::INFINITY,
            product: 1.0,
            error: None,
        }
    }
}

impl Running {
    pub fn add(&mut self, value: &Value) {
        if value.is_blank() {
            return;
        }
        self.filled += 1;
        let number = match value {
            Value::Number(number) => *number,
            Value::Error(kind) => {
                self.error.get_or_insert(*kind);
                return;
            }
            _ => return,
        };
        self.numbers += 1;
        self.sum.add(number);
        self.max = self.max.max(number);
        self.min = self.min.min(number);
        self.product *= number;
        let step = number - self.mean;
        self.mean += step / self.numbers as f64;
        self.spread += step * (number - self.mean);
    }

    pub fn total(&self, kind: PivotTotal) -> Value {
        if self.filled == 0 {
            // Из одних пустых ячеек Excel не считает даже их число.
            return Value::Blank;
        }
        match kind {
            PivotTotal::Count => return Value::Number(self.filled as f64),
            PivotTotal::Numbers => return Value::Number(self.numbers as f64),
            _ => {}
        }
        if let Some(kind) = self.error {
            return Value::Error(kind);
        }
        let count = self.numbers as f64;
        let share = |divider: f64| match divider > 0.0 {
            true => Ok(self.spread / divider),
            false => Err(ErrorKind::Div0),
        };
        let number = match kind {
            PivotTotal::Sum => Ok(self.sum.value()),
            PivotTotal::Average if self.numbers > 0 => Ok(self.sum.value() / count),
            PivotTotal::Average => Err(ErrorKind::Div0),
            PivotTotal::Max if self.numbers > 0 => Ok(self.max),
            PivotTotal::Min if self.numbers > 0 => Ok(self.min),
            PivotTotal::Product if self.numbers > 0 => Ok(self.product),
            PivotTotal::Deviation => share(count - 1.0).map(f64::sqrt),
            PivotTotal::DeviationAll => share(count).map(f64::sqrt),
            PivotTotal::Variance => share(count - 1.0),
            PivotTotal::VarianceAll => share(count),
            _ => Ok(0.0),
        };
        match number {
            Ok(number) if number.is_finite() => Value::Number(number),
            Ok(_) => Value::Error(ErrorKind::Num),
            Err(kind) => Value::Error(kind),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_match_the_worksheet_functions() {
        let mut running = Running::default();
        for value in [2.0, 4.0, 9.0] {
            running.add(&Value::Number(value));
        }
        running.add(&Value::text("нет"));
        running.add(&Value::Blank);
        let total = |kind| running.total(kind);
        assert_eq!(total(PivotTotal::Sum), Value::Number(15.0));
        assert_eq!(total(PivotTotal::Count), Value::Number(4.0));
        assert_eq!(total(PivotTotal::Numbers), Value::Number(3.0));
        assert_eq!(total(PivotTotal::Average), Value::Number(5.0));
        assert_eq!(total(PivotTotal::Product), Value::Number(72.0));
        assert_eq!(total(PivotTotal::Variance), Value::Number(13.0));
        let mut texts = Running::default();
        texts.add(&Value::text("нет"));
        let average = texts.total(PivotTotal::Average);
        assert_eq!(average, Value::Error(ErrorKind::Div0));
        assert_eq!(texts.total(PivotTotal::Sum), Value::Number(0.0));
        let mut empty = Running::default();
        empty.add(&Value::Blank);
        for kind in PivotTotal::ALL {
            assert_eq!(empty.total(kind), Value::Blank);
        }
    }
}
