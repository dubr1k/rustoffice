//! Подходит ли значение ячейке и что предлагает её список.

use ro_calc::syntax::{Expr, UnaryOp, wrap_references};
use ro_calc::{Cell, CellKey, Formula, FormulaKind, Range, SheetId, Value, coerce};
use ro_i18n::Language;
use ro_session::Model as _;

use super::{Criterion, Quantity, Severity, Validation};
use crate::references::parse;
use crate::{Comparison, Content, EditError, Entry, Operation, SheetsTransaction, Workbook};

/// Длиннее список Excel не показывает.
const MAX_CHOICES: usize = 32_767;

/// Вариант списка.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub text: String,
    pub value: Value,
}

/// Варианты и то, важен ли в них регистр букв: в перечне важен, а в ячейках нет.
struct Choices {
    items: Vec<Choice>,
    has_case: bool,
}

impl Choices {
    fn accept(&self, value: &Value) -> bool {
        self.items
            .iter()
            .any(|choice| match (&choice.value, value) {
                (Value::Number(a), Value::Number(b)) => a == b,
                (Value::Bool(a), Value::Bool(b)) => a == b,
                (Value::Text(a), Value::Text(b)) if self.has_case => a == b,
                (Value::Text(a), Value::Text(b)) => a.to_lowercase() == b.to_lowercase(),
                _ => false,
            })
    }
}

/// Вариант из перечня. Числа в файле записаны с точкой при любом языке.
fn literal(text: &str, language: Language, today: f64) -> Value {
    if let Some(number) = coerce::parse_number(text, Language::English) {
        return Value::Number(number);
    }
    match crate::parse_entry(text, language, today) {
        Entry::Value { value, .. } => value,
        Entry::Empty | Entry::Formula(_) => Value::text(text),
    }
}

fn single(value: Value) -> Value {
    match value {
        Value::Array(array) if !array.is_empty() => array.get(0, 0).clone(),
        other => other,
    }
}

impl Workbook {
    pub fn validation_at(&self, key: CellKey) -> Option<&Validation> {
        let mut known = self.validations(key.sheet).iter();
        known.find(|validation| validation.contains(key.cell))
    }

    /// Варианты списка ячейки. Без списка их нет.
    pub fn choices(&self, key: CellKey, language: Language) -> Vec<Choice> {
        let validation = self.validation_at(key);
        let choices = validation.and_then(|validation| self.list(validation, key, language));
        choices.map_or(Vec::new(), |choices| choices.items)
    }

    /// Записывает вариант списка. Дата и процент получают свой формат, как при
    /// наборе.
    pub fn choose(
        &self,
        key: CellKey,
        choice: &Choice,
        language: Language,
    ) -> Result<SheetsTransaction, EditError> {
        let typed = self.enter(key, &choice.text, language)?;
        let is_same = typed.operations.iter().any(|operation| {
            matches!(operation, Operation::SetCell { content: Content::Value(value), .. }
                if *value == choice.value)
        });
        match is_same {
            true => Ok(typed),
            false => Ok(self.set_value(key, choice.value.clone())),
        }
    }

    /// Правило, которому не подходит ввод. `transaction` ещё не выполнена.
    pub fn refuses(
        &self,
        key: CellKey,
        transaction: &SheetsTransaction,
        language: Language,
    ) -> Option<&Validation> {
        let validation = self.validation_at(key).filter(|known| known.shows_alert)?;
        let value = transaction.operations.iter().find_map(|operation| {
            let Operation::SetCell { key: at, content } = operation else {
                return None;
            };
            match content {
                Content::Value(value) if *at == key => Some(value),
                _ => None,
            }
        });
        let is_simple = !matches!(validation.criterion, Criterion::Formula(_));
        let fits = match value {
            Some(value) if is_simple => self.fits(validation, key, value, language),
            // Условие может ссылаться на саму ячейку, а формула ещё не
            // посчитана, поэтому ввод сначала выполняется на копии.
            _ => {
                let mut trial = self.clone();
                for operation in &transaction.operations {
                    trial.apply(operation).ok()?;
                }
                trial.settle();
                let value = trial.book.value(key);
                trial.fits(validation, key, &value, language)
            }
        };
        (!fits).then_some(validation)
    }

    /// Заполненные ячейки области, значения которых не подходят правилам. Не
    /// больше `limit`, по строкам.
    pub fn invalid_cells(
        &self,
        sheet: SheetId,
        area: Option<Range>,
        limit: usize,
        language: Language,
    ) -> Vec<Cell> {
        let rules = self.validations(sheet);
        let Some(data) = self.book.sheet(sheet).filter(|_| !rules.is_empty()) else {
            return Vec::new();
        };
        let mut cells: Vec<(Cell, &Validation)> = data
            .values()
            .map(|(cell, _)| cell)
            .filter(|cell| area.is_none_or(|area| area.contains(*cell)))
            .filter_map(|cell| Some((cell, rules.iter().find(|rule| rule.contains(cell))?)))
            .collect();
        cells.sort_unstable_by_key(|(cell, _)| (cell.row, cell.column));
        // Список без относительных ссылок у всех ячеек правила один.
        let mut known: Vec<(&Validation, Option<Choices>)> = Vec::new();
        let mut output = Vec::new();
        for (cell, rule) in cells {
            if output.len() == limit {
                break;
            }
            let key = CellKey::new(sheet, cell);
            let value = self.book.value(key);
            if value.is_blank() {
                continue;
            }
            let fits = match has_fixed_list(rule) {
                true => {
                    let at = known.iter().position(|(own, _)| std::ptr::eq(*own, rule));
                    let at = at.unwrap_or_else(|| {
                        known.push((rule, self.list(rule, key, language)));
                        known.len() - 1
                    });
                    let list = known[at].1.as_ref();
                    list.is_none_or(|list| list.accept(&value))
                }
                false => self.fits(rule, key, &value, language),
            };
            if !fits {
                output.push(cell);
            }
        }
        output
    }

    fn fits(
        &self,
        validation: &Validation,
        key: CellKey,
        value: &Value,
        language: Language,
    ) -> bool {
        let is_blank = match value {
            Value::Text(text) => text.is_empty(),
            value => value.is_blank(),
        };
        if is_blank {
            return validation.skips_blank;
        }
        match &validation.criterion {
            Criterion::Any | Criterion::Foreign(_) => true,
            Criterion::List { .. } => {
                // Разрушенная ссылка не должна запрещать любой ввод.
                let list = self.list(validation, key, language);
                list.is_none_or(|list| list.accept(value))
            }
            Criterion::Formula(text) => {
                let result = self.result(validation, text, key);
                match result {
                    Some(Value::Number(number)) => number != 0.0,
                    Some(Value::Bool(flag)) => flag,
                    Some(_) => false,
                    None => true,
                }
            }
            Criterion::Limits {
                quantity,
                comparison,
                first,
                second,
            } => {
                let number = match (quantity, value) {
                    (Quantity::Length, value) => {
                        let text = coerce::to_text(value, language);
                        text.ok().map(|text| text.encode_utf16().count() as f64)
                    }
                    (Quantity::Whole, Value::Number(number)) => {
                        Some(*number).filter(|number| number.fract() == 0.0)
                    }
                    (_, Value::Number(number)) => Some(*number),
                    _ => None,
                };
                let Some(number) = number else { return false };
                let limit = |text: &String| match self.result(validation, text, key) {
                    Some(Value::Number(limit)) => Some(limit),
                    _ => None,
                };
                // Граница из пустой или ошибочной ячейки ничего не ограничивает.
                let Some(first) = limit(first) else {
                    return true;
                };
                let within = || {
                    let second = second.as_ref().and_then(limit)?;
                    Some((first..=second).contains(&number))
                };
                match comparison {
                    Comparison::Greater => number > first,
                    Comparison::Less => number < first,
                    Comparison::GreaterOrEqual => number >= first,
                    Comparison::LessOrEqual => number <= first,
                    Comparison::Equal => number == first,
                    Comparison::NotEqual => number != first,
                    Comparison::Between => within().unwrap_or(true),
                    Comparison::NotBetween => within().is_none_or(|within| !within),
                }
            }
        }
    }

    /// Значение формулы правила для этой ячейки.
    fn result(&self, validation: &Validation, text: &str, key: CellKey) -> Option<Value> {
        let expr = parse(text)?;
        match &expr {
            Expr::Number(number) => return Some(Value::Number(*number)),
            Expr::Unary(UnaryOp::Minus, inner) => {
                if let Expr::Number(number) = **inner {
                    return Some(Value::Number(-number));
                }
            }
            _ => {}
        }
        let expr = placed(expr, validation, key.cell);
        let value = self.book.calculate_each(|calculate| calculate(&expr, key));
        Some(single(value))
    }

    fn list(&self, validation: &Validation, key: CellKey, language: Language) -> Option<Choices> {
        let Criterion::List { source, .. } = &validation.criterion else {
            return None;
        };
        let expr = parse(source)?;
        if let Expr::Text(text) = &expr {
            let today = self.book.environment.now;
            let items = text
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty());
            let items = items.map(|item| Choice {
                text: item.to_owned(),
                value: literal(item, language, today),
            });
            return Some(Choices {
                items: items.collect(),
                has_case: true,
            });
        }
        let expr = placed(expr, validation, key.cell);
        let formula = Formula::from_expr(expr.clone(), FormulaKind::Dynamic);
        let mut items = Vec::new();
        match self.book.areas(&formula, key) {
            Some(areas) => {
                for area in areas.iter() {
                    let Some(data) = self.book.sheet(area.sheet) else {
                        continue;
                    };
                    // Ссылка на весь столбец заканчивается вместе с данными.
                    let Some(range) = area
                        .range
                        .intersection(&Range::new(Cell::default(), data.extent()))
                    else {
                        continue;
                    };
                    for cell in range.cells() {
                        if items.len() == MAX_CHOICES {
                            break;
                        }
                        let from = CellKey::new(area.sheet, cell);
                        let value = self.book.value(from);
                        if !value.is_blank() {
                            let text = self.shown(from, language).text;
                            items.push(Choice { text, value });
                        }
                    }
                }
            }
            None => {
                let value = self.book.calculate_each(|calculate| calculate(&expr, key));
                let values: Vec<Value> = match &value {
                    Value::Array(array) => (0..array.rows())
                        .flat_map(|row| (0..array.columns()).map(move |column| (row, column)))
                        .take(MAX_CHOICES)
                        .map(|(row, column)| array.get(row, column).clone())
                        .collect(),
                    Value::Error(_) => return None,
                    other => vec![other.clone()],
                };
                items.extend(values.into_iter().filter_map(|value| {
                    let text = coerce::to_text(&value, language).ok()?.to_string();
                    (!text.is_empty()).then_some(Choice { text, value })
                }));
            }
        }
        Some(Choices {
            items,
            has_case: false,
        })
    }
}

/// Формула первой ячейки, сдвинутая к этой.
fn placed(expr: Expr, validation: &Validation, cell: Cell) -> Expr {
    let corner = validation.corner();
    let rows = i64::from(cell.row) - i64::from(corner.row);
    let columns = i64::from(cell.column) - i64::from(corner.column);
    wrap_references(expr, rows, columns)
}

fn has_fixed_list(validation: &Validation) -> bool {
    let Criterion::List { source, .. } = &validation.criterion else {
        return false;
    };
    // Функция вроде СМЕЩ или ДВССЫЛ может зависеть от места и без ссылок.
    parse(source).is_some_and(|expr| {
        let is_plain = matches!(expr, Expr::Text(_) | Expr::Reference(_) | Expr::Name { .. });
        is_plain && wrap_references(expr.clone(), 1, 1) == expr
    })
}

impl Severity {
    /// Можно ли записать значение вопреки сообщению.
    pub fn allows(self) -> bool {
        self != Self::Stop
    }
}
