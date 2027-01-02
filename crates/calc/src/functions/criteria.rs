//! Условия отбора и функции с ними: SUMIF, COUNTIFS, MAXIFS и другие.

use ro_i18n::Language;

use super::Row;
use super::wildcard::Pattern;
use crate::address::{Area, Cell, CellKey, Range};
use crate::book::places::Mark;
use crate::coerce;
use crate::eval::Call;
use crate::numeric::Sum;
use crate::value::{ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("COUNTIF", "rs", |c| {
        let selection = select(c, 0)?;
        Ok(Value::Number(selection.total()))
    }),
    ("COUNTIFS", "(rs)+", |c| {
        let selection = select(c, 0)?;
        Ok(Value::Number(selection.total()))
    }),
    ("SUMIF", "rsr?", |c| {
        let values = single(c)?;
        Ok(Value::number(crate::numeric::sum(values)))
    }),
    ("AVERAGEIF", "rsr?", |c| average(single(c)?)),
    ("SUMIFS", "r(rs)+", |c| {
        let values = many(c)?;
        Ok(Value::number(crate::numeric::sum(values)))
    }),
    ("AVERAGEIFS", "r(rs)+", |c| average(many(c)?)),
    ("MAXIFS", "r(rs)+", |c| {
        Ok(Value::number(
            many(c)?.into_iter().reduce(f64::max).unwrap_or(0.0),
        ))
    }),
    ("MINIFS", "r(rs)+", |c| {
        Ok(Value::number(
            many(c)?.into_iter().reduce(f64::min).unwrap_or(0.0),
        ))
    }),
];

/// Как значение сравнивается с условием.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Relation {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Debug, Clone)]
enum Operand {
    /// `=` и `<>` без значения: пустая ячейка.
    Empty,
    /// Пустая строка без оператора: пустая ячейка или пустой текст.
    EmptyText,
    Number(f64),
    Bool(bool),
    Error(ErrorKind),
    Text(String, Pattern),
}

/// Разобранное условие вида `>5`, `<>да` или `А*`.
#[derive(Debug, Clone)]
pub struct Criterion {
    operator: Relation,
    operand: Operand,
    language: Language,
}

impl Criterion {
    pub fn parse(value: &Value, language: Language) -> Self {
        let exact = |operand| Self {
            operator: Relation::Equal,
            operand,
            language,
        };
        let text = match value {
            Value::Number(number) => return exact(Operand::Number(*number)),
            // Ссылка на пустую ячейку сравнивается с нулём.
            Value::Blank | Value::Missing => return exact(Operand::Number(0.0)),
            Value::Bool(flag) => return exact(Operand::Bool(*flag)),
            Value::Error(kind) => return exact(Operand::Error(*kind)),
            Value::Text(text) => text,
            _ => return exact(Operand::EmptyText),
        };
        let operators = [
            ("<>", Relation::NotEqual),
            ("<=", Relation::LessEqual),
            (">=", Relation::GreaterEqual),
            ("=", Relation::Equal),
            ("<", Relation::Less),
            (">", Relation::Greater),
        ];
        let found = operators
            .iter()
            .find_map(|(sign, operator)| text.strip_prefix(sign).map(|rest| (*operator, rest)));
        let (operator, rest, explicit) = match found {
            Some((operator, rest)) => (operator, rest, true),
            None => (Relation::Equal, text.as_ref(), false),
        };
        if rest.is_empty() && !explicit {
            return exact(Operand::EmptyText);
        }
        Self::new(operator, rest, language)
    }

    /// Сравнение с набранным значением. Пустое означает пустую ячейку, в тексте
    /// действуют подстановочные знаки.
    pub fn new(operator: Relation, rest: &str, language: Language) -> Self {
        let operand = if rest.is_empty() {
            Operand::Empty
        } else if let Some(number) = coerce::parse_number(rest, language) {
            Operand::Number(number)
        } else if let Some(flag) = coerce::parse_bool(rest, language) {
            Operand::Bool(flag)
        } else if let Some(kind) = parse_error(rest, language) {
            Operand::Error(kind)
        } else {
            Operand::Text(rest.to_owned(), Pattern::criterion(rest))
        };
        Self {
            operator,
            operand,
            language,
        }
    }

    /// Отметки значений, которые могут подойти. `None` — условие не сводится
    /// к равенству.
    fn marks(&self) -> Option<Vec<Mark>> {
        if self.operator != Relation::Equal {
            return None;
        }
        match &self.operand {
            Operand::Number(own) => Mark::of(&Value::Number(*own)),
            Operand::Bool(own) => Mark::of(&Value::Bool(*own)),
            Operand::Error(kind) => Mark::of(&Value::Error(*kind)),
            Operand::Text(text, _) if !text.contains(['*', '?']) => {
                Mark::of(&Value::text(text.as_str()))
            }
            _ => None,
        }
    }

    pub fn matches(&self, value: &Value) -> bool {
        use Relation::{Equal, Greater, GreaterEqual, Less, LessEqual, NotEqual};
        let order = |order: std::cmp::Ordering| match self.operator {
            Equal => order.is_eq(),
            NotEqual => order.is_ne(),
            Less => order.is_lt(),
            LessEqual => order.is_le(),
            Greater => order.is_gt(),
            GreaterEqual => order.is_ge(),
        };
        let equality = |same: bool| match self.operator {
            Equal => same,
            NotEqual => !same,
            _ => false,
        };
        match &self.operand {
            Operand::Empty => equality(value.is_blank()),
            Operand::EmptyText => {
                value.is_blank() || matches!(value, Value::Text(text) if text.is_empty())
            }
            Operand::Number(wanted) => match value {
                Value::Number(number) => order(coerce::compare(
                    &Value::Number(*number),
                    &Value::Number(*wanted),
                )),
                // Текст, похожий на число, равен этому числу, но не больше и не меньше.
                Value::Text(text) => equality(
                    coerce::parse_number(text, self.language)
                        .is_some_and(|number| coerce::same_number(number, *wanted)),
                ),
                _ => equality(false),
            },
            Operand::Bool(wanted) => match value {
                Value::Bool(flag) => order(flag.cmp(wanted)),
                _ => equality(false),
            },
            Operand::Error(wanted) => {
                equality(matches!(value, Value::Error(kind) if kind == wanted))
            }
            Operand::Text(wanted, pattern) => match (value, self.operator) {
                (Value::Text(text), Equal | NotEqual) => equality(pattern.matches(text)),
                (Value::Text(text), _) => order(coerce::compare_text(text, wanted)),
                _ => equality(false),
            },
        }
    }
}

fn parse_error(text: &str, language: Language) -> Option<ErrorKind> {
    use crate::syntax::FormulaLocale;
    ErrorKind::ALL.into_iter().find(|kind| {
        kind.code().eq_ignore_ascii_case(text) || language.error(*kind) == text.to_uppercase()
    })
}

/// Подошедшие ячейки как смещения от начала первого диапазона.
struct Selection {
    offsets: Vec<(u32, u32)>,
    /// Пустые ячейки за пределами заполненной части листа.
    beyond: f64,
}

impl Selection {
    fn total(&self) -> f64 {
        self.offsets.len() as f64 + self.beyond
    }
}

/// Отбирает ячейки по парам «диапазон — условие», начиная с аргумента `from`.
fn select(call: &mut Call<'_, '_>, from: usize) -> Result<Selection, ErrorKind> {
    let language = call.language();
    let mut pairs: Vec<(Area, Criterion)> = Vec::new();
    for index in (from..call.len().max(from + 2)).step_by(2) {
        if index + 1 >= call.len() {
            break;
        }
        let area = call.area(index)?;
        let criterion = Criterion::parse(&call.value(index + 1), language);
        pairs.push((area, criterion));
    }
    let Some(((first, _), _)) = pairs.split_first() else {
        return Err(ErrorKind::Value);
    };
    let first = *first;
    let size = (first.range.rows(), first.range.columns());
    if pairs
        .iter()
        .any(|(area, _)| (area.range.rows(), area.range.columns()) != size)
    {
        return Err(ErrorKind::Value);
    }
    // Обход начинаем с условия, которому пустые ячейки не подходят: так не
    // приходится перебирать незаполненные строки.
    let driver = pairs
        .iter()
        .position(|(_, criterion)| !criterion.matches(&Value::Blank));
    let mut offsets = Vec::new();
    let mut beyond = 0.0;
    // Из столбцов с указателем выбирается тот, где подходит меньше строк.
    let mut narrow: Option<(Area, Vec<u32>)> = None;
    for (area, criterion) in &pairs {
        let Some(marks) = criterion.marks() else {
            continue;
        };
        if let Some(rows) = call.evaluator.rows_with(*area, &marks)
            && narrow
                .as_ref()
                .is_none_or(|(_, own)| rows.len() < own.len())
        {
            narrow = Some((*area, rows));
        }
    }
    if let Some((area, rows)) = narrow {
        let start = area.range.start.row;
        offsets = rows.into_iter().map(|row| (row - start, 0)).collect();
        for (area, criterion) in &pairs {
            let read = |offset| call.evaluator.read(shifted(*area, offset));
            retain(&mut offsets, criterion, read);
        }
        return Ok(Selection { offsets, beyond });
    }
    match driver {
        Some(driver) => {
            let (area, criterion) = pairs.swap_remove(driver);
            let start = area.range.start;
            call.evaluator.for_each(area, |cell, value| {
                if criterion.matches(value) {
                    offsets.push((cell.row - start.row, cell.column - start.column));
                }
                true
            });
        }
        None => {
            let clipped = call.evaluator.clip(first).range;
            let (rows, columns) = (clipped.rows(), clipped.columns());
            let all = f64::from(size.0) * f64::from(size.1);
            beyond = all - f64::from(rows) * f64::from(columns);
            offsets = (0..rows)
                .flat_map(|row| (0..columns).map(move |column| (row, column)))
                .collect();
        }
    }
    for (area, criterion) in &pairs {
        let read = |offset| call.evaluator.read(shifted(*area, offset));
        retain(&mut offsets, criterion, read);
    }
    Ok(Selection { offsets, beyond })
}

fn retain(
    offsets: &mut Vec<(u32, u32)>,
    criterion: &Criterion,
    mut read: impl FnMut((u32, u32)) -> Value,
) {
    offsets.retain(|offset| criterion.matches(&read(*offset)));
}

fn shifted(area: Area, (row, column): (u32, u32)) -> CellKey {
    let start = area.range.start;
    CellKey::new(
        area.sheet,
        Cell::new(start.row + row, start.column + column),
    )
}

fn collect(
    call: &mut Call<'_, '_>,
    area: Area,
    selection: &Selection,
) -> Result<Vec<f64>, ErrorKind> {
    let mut output = Vec::new();
    for offset in &selection.offsets {
        match call.evaluator.read(shifted(area, *offset)) {
            Value::Number(number) => output.push(number),
            Value::Error(kind) => return Err(kind),
            _ => {}
        }
    }
    Ok(output)
}

/// SUMIF и AVERAGEIF: третий аргумент задаёт только левый верхний угол.
fn single(call: &mut Call<'_, '_>) -> Result<Vec<f64>, ErrorKind> {
    let tested = call.area(0)?;
    let summed = if call.is_missing(2) {
        tested
    } else {
        call.area(2)?
    };
    let selection = {
        let language = call.language();
        let criterion = Criterion::parse(&call.value(1), language);
        let mut offsets = Vec::new();
        let start = tested.range.start;
        if criterion.matches(&Value::Blank) {
            // Условию подходят пустые ячейки, поэтому идём по складываемым значениям.
            let range = Range {
                start: summed.range.start,
                end: Cell::new(
                    (summed.range.start.row + tested.range.rows() - 1).min(crate::MAX_ROWS - 1),
                    (summed.range.start.column + tested.range.columns() - 1)
                        .min(crate::MAX_COLUMNS - 1),
                ),
            };
            call.evaluator
                .for_each(Area::new(summed.sheet, range), |cell, _| {
                    offsets.push((cell.row - range.start.row, cell.column - range.start.column));
                    true
                });
            offsets
                .retain(|offset| criterion.matches(&call.evaluator.read(shifted(tested, *offset))));
        } else {
            call.evaluator.for_each(tested, |cell, value| {
                if criterion.matches(value) {
                    offsets.push((cell.row - start.row, cell.column - start.column));
                }
                true
            });
        }
        Selection {
            offsets,
            beyond: 0.0,
        }
    };
    collect(call, summed, &selection)
}

fn many(call: &mut Call<'_, '_>) -> Result<Vec<f64>, ErrorKind> {
    let summed = call.area(0)?;
    let tested = call.area(1)?;
    let size = |area: &Area| (area.range.rows(), area.range.columns());
    if size(&summed) != size(&tested) {
        return Err(ErrorKind::Value);
    }
    let selection = select(call, 1)?;
    collect(call, summed, &selection)
}

fn average(values: Vec<f64>) -> Output {
    if values.is_empty() {
        return Err(ErrorKind::Div0);
    }
    let mut total = Sum::default();
    values.iter().for_each(|x| total.add(*x));
    Ok(Value::number(total.value() / values.len() as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn criteria_follow_excel() {
        let check = |criterion: &str, value: Value| {
            Criterion::parse(&Value::from(criterion), Language::English).matches(&value)
        };
        assert!(check(">5", Value::from(6.0)));
        assert!(!check(">5", Value::from("6")));
        assert!(check("=5", Value::from("5")));
        assert!(check("<>", Value::from(1.0)));
        assert!(!check("<>", Value::Blank));
        assert!(check("=", Value::Blank));
        assert!(!check("=", Value::from("")));
        assert!(check("", Value::from("")));
        assert!(check("ap*", Value::from("Apple")));
        assert!(check("a?c", Value::from("abc")));
        assert!(check("what~?", Value::from("what?")));
        assert!(!check("what~?", Value::from("whats")));
        assert!(check("<>x", Value::Blank));
        assert!(check("#N/A", Value::Error(ErrorKind::Na)));
        assert!(check("TRUE", Value::Bool(true)));
        assert!(check(">apple", Value::from("banana")));
    }
}
