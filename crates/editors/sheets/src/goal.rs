//! Подбор параметра: какое число в одной ячейке даёт нужный результат формулы
//! в другой. Счёт идёт на копии книги.

use ro_calc::{Book, CalculationMode, CellKey, Value};
use ro_i18n::Phrase;

use crate::{Content, EditError, Operation, SheetsTransaction, Workbook};

const NO_FORMULA: Phrase = Phrase::new(
    "подбирают результат формулы, а в этой ячейке её нет",
    "the target cell must hold a formula",
);
const NOT_A_NUMBER: Phrase = Phrase::new(
    "формула должна давать число",
    "the formula must give a number",
);
const FIXED: Phrase = Phrase::new(
    "изменять можно ячейку с числом или пустую, а не формулу или текст",
    "the changing cell must hold a number or be empty, not a formula or text",
);
const UNRELATED: Phrase = Phrase::new(
    "результат не зависит от этой ячейки",
    "the result does not depend on this cell",
);
const STOPPED: Phrase = Phrase::new("подбор остановлен", "the search was stopped");

/// Сколько раз формулу считают за один подбор.
const MAX_STEPS: usize = 200;
/// Относительная точность, с которой результат считается найденным.
const PRECISION: f64 = 1e-9;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Goal {
    /// Ячейка с формулой.
    pub target: CellKey,
    pub wanted: f64,
    /// Ячейка с числом, которое подбирают.
    pub input: CellKey,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    pub input: f64,
    /// Результат формулы при этом числе.
    pub reached: f64,
    /// Получилось ли нужное значение. Иначе это лучшее из найденных.
    pub is_exact: bool,
}

/// Точка поиска: число и отличие результата от нужного.
type Point = (f64, f64);

struct Search<'a> {
    book: Book,
    goal: Goal,
    is_stopped: &'a dyn Fn() -> bool,
    steps: usize,
    best: Point,
    /// Результат первого счёта и менялся ли он потом.
    first: Option<f64>,
    varies: bool,
}

impl Search<'_> {
    fn error(&self) -> f64 {
        PRECISION * self.goal.wanted.abs().max(1.0)
    }

    /// `None`, если при этом числе формула даёт ошибку или счёт исчерпан.
    fn at(&mut self, input: f64) -> Option<Point> {
        self.steps += 1;
        if self.steps > MAX_STEPS || !input.is_finite() || (self.is_stopped)() {
            return None;
        }
        let set = self.book.set_value(self.goal.input, Value::Number(input));
        set.ok()?;
        self.book.recalculate();
        let Value::Number(result) = self.book.value(self.goal.target) else {
            return None;
        };
        self.varies |= *self.first.get_or_insert(result) != result;
        let point = (input, result - self.goal.wanted);
        if point.1.is_finite() && point.1.abs() < self.best.1.abs() {
            self.best = point;
        }
        point.1.is_finite().then_some(point)
    }

    fn is_done(&self) -> bool {
        self.best.1.abs() <= self.error() || self.steps > MAX_STEPS || (self.is_stopped)()
    }

    /// Секущие от текущего числа. Возвращает отрезок, где знак меняется.
    fn slide(&mut self, start: Point) -> Option<(Point, Point)> {
        let mut last = start;
        let mut step = (start.0.abs() * 0.01).max(0.01);
        let mut next = start.0 + step;
        for _ in 0..40 {
            let Some(point) = self.at(next) else {
                if self.is_done() {
                    return None;
                }
                // Там ошибка, например деление на ноль: шагаем ближе.
                next = last.0 + (next - last.0) / 4.0;
                continue;
            };
            if self.is_done() {
                return None;
            }
            if point.1 * last.1 < 0.0 {
                return Some((last, point));
            }
            let slope = (point.1 - last.1) / (point.0 - last.0);
            next = if slope.is_finite() && slope != 0.0 {
                point.0 - point.1 / slope
            } else {
                step *= 4.0;
                point.0 + step
            };
            if next == point.0 {
                return None;
            }
            last = point;
        }
        None
    }

    /// Перебор в обе стороны растущими шагами, если секущие не помогли.
    fn sweep(&mut self, start: Point) -> Option<(Point, Point)> {
        let mut sides = [Some(start), Some(start)];
        let mut step = (start.0.abs() * 0.1).max(1e-3);
        while sides.iter().any(Option::is_some) {
            for (side, sign) in sides.iter_mut().zip([1.0, -1.0]) {
                let Some(last) = *side else { continue };
                *side = self.at(start.0 + sign * step);
                if self.is_done() {
                    return None;
                }
                if let Some(point) = side.filter(|point| point.1 * last.1 < 0.0) {
                    return Some((last, point));
                }
            }
            step *= 2.0;
        }
        None
    }

    /// Сужает отрезок: хорда с поправкой Иллинойса, а при застое деление пополам.
    fn close(&mut self, (mut low, mut high): (Point, Point)) {
        let mut is_low_kept = None;
        while !self.is_done() {
            let width = high.0 - low.0;
            let middle = low.0 + width / 2.0;
            if middle == low.0 || middle == high.0 {
                return;
            }
            let chord = high.0 - high.1 * width / (high.1 - low.1);
            let is_inside = chord.is_finite() && (chord - low.0) * (chord - high.0) < 0.0;
            let next = match is_inside && !self.steps.is_multiple_of(4) {
                true => chord,
                false => middle,
            };
            let Some(point) = self.at(next) else { return };
            if point.1 * low.1 < 0.0 {
                high = point;
                if is_low_kept == Some(true) {
                    low.1 /= 2.0;
                }
                is_low_kept = Some(true);
            } else {
                low = point;
                if is_low_kept == Some(false) {
                    high.1 /= 2.0;
                }
                is_low_kept = Some(false);
            }
        }
    }

    /// Самое короткое число с той же точностью: 25 вместо 24,9999999997.
    fn shorten(&mut self) {
        let (input, _) = self.best;
        let limit = self.error().max(self.best.1.abs());
        self.steps = self.steps.min(MAX_STEPS - 8);
        for digits in [3, 5, 7, 9, 11] {
            let short: f64 = format!("{input:.digits$e}").parse().unwrap_or(input);
            if let Some(point) = self.at(short)
                && point.1.abs() <= limit
            {
                self.best = point;
                return;
            }
        }
    }
}

impl Workbook {
    /// Подбирает число. `is_stopped` проверяется перед каждым пересчётом.
    pub fn seek_goal(&self, goal: Goal, is_stopped: &dyn Fn() -> bool) -> Result<Found, EditError> {
        if self.book.formula(goal.target).is_none() {
            return Err(EditError::Rule(NO_FORMULA));
        }
        let start = match self.book.value(goal.input) {
            Value::Number(number) => number,
            Value::Blank => 0.0,
            _ => return Err(EditError::Rule(FIXED)),
        };
        if self.book.formula(goal.input).is_some() || goal.input == goal.target {
            return Err(EditError::Rule(FIXED));
        }
        if !goal.wanted.is_finite() {
            return Err(EditError::Rule(NOT_A_NUMBER));
        }
        self.check_cell(goal.input)?;
        let mut book = self.book.clone();
        book.settings.mode = CalculationMode::Automatic;
        let mut search = Search {
            book,
            goal,
            is_stopped,
            steps: 0,
            best: (start, f64::INFINITY),
            first: None,
            varies: false,
        };
        let first = search.at(start);
        if is_stopped() {
            return Err(EditError::Rule(STOPPED));
        }
        // Около нуля формула часто делит на ноль, поэтому пробуем и единицу.
        let first = first.or_else(|| search.at(1.0));
        let first = first.ok_or(EditError::Rule(NOT_A_NUMBER))?;
        if !search.is_done() {
            let range = search.slide(first);
            let range = match range {
                None if !search.is_done() => search.sweep(first),
                known => known,
            };
            if let Some(range) = range {
                search.close(range);
            }
        }
        if is_stopped() {
            return Err(EditError::Rule(STOPPED));
        }
        let is_moved = search.best.0 != first.0;
        let is_exact = search.best.1.abs() <= search.error();
        if !search.varies && !is_exact {
            return Err(EditError::Rule(UNRELATED));
        }
        if is_exact && is_moved {
            search.shorten();
        }
        Ok(Found {
            input: search.best.0,
            reached: search.best.1 + goal.wanted,
            is_exact,
        })
    }

    /// Записывает найденное число.
    pub fn reach_goal(&self, goal: Goal, found: Found) -> SheetsTransaction {
        let label = Phrase::new("Подбор параметра", "Goal seek");
        let operation = Operation::SetCell {
            key: goal.input,
            content: Content::Value(Value::Number(found.input)),
        };
        SheetsTransaction::single(label, operation)
    }
}

#[cfg(test)]
mod tests {
    use ro_calc::Cell;
    use ro_i18n::Language;

    use super::*;

    fn seek(formula: &str, start: f64, wanted: f64) -> Result<Found, EditError> {
        let mut book = Workbook::with_sheet("Лист1").unwrap();
        let sheet = book.first_sheet().unwrap();
        let key = |text: &str| CellKey::new(sheet, Cell::parse(text).unwrap());
        let (input, target) = (key("A1"), key("B1"));
        book.book.environment.language = Language::English;
        book.book.set_value(input, Value::Number(start)).unwrap();
        book.book.enter_formula(target, formula).unwrap();
        book.book.recalculate();
        let goal = Goal {
            target,
            wanted,
            input,
        };
        book.seek_goal(goal, &|| false)
    }

    #[test]
    fn a_number_that_gives_the_result_is_found() {
        let found = seek("=A1*1.2-5", 1.0, 25.0).unwrap();
        assert_eq!((found.input, found.is_exact), (25.0, true));
        let found = seek("=A1^3-A1", 2.0, 60.0).unwrap();
        assert!((found.input - 4.0).abs() < 1e-6 && found.is_exact);
        // Начальный ноль даёт ошибку.
        let found = seek("=100/A1", 0.0, 8.0).unwrap();
        assert!((found.input - 12.5).abs() < 1e-6 && found.is_exact);
    }

    #[test]
    fn an_unreachable_result_is_not_called_exact() {
        assert!(!seek("=A1^2", 3.0, -4.0).unwrap().is_exact);
        assert!(seek("=5+0*A1", 3.0, 7.0).is_err());
    }
}
