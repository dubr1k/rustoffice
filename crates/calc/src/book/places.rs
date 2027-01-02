//! Указатель значений столбца: в каких строках стоит число или текст. Нужен,
//! когда тысячи формул ищут в одном столбце. Живёт только во время пересчёта,
//! запись в столбец его сбрасывает.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use ro_i18n::Language;

use crate::coerce;
use crate::value::{ErrorKind, Value};

/// Короткий столбец быстрее просмотреть целиком.
pub(crate) const MIN_ROWS: u32 = 256;
/// С какого обращения к столбцу указатель окупается.
const WORTH: u32 = 3;

/// По чему ищут. Равные для Excel значения всегда имеют общую отметку, обратное
/// не обещано: найденное нужно сравнить ещё раз.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Mark {
    Number(u64),
    Text(String),
    Bool(bool),
    Error(ErrorKind),
}

/// Буквы, у которых строчная форма зависит от соседей или длиннее одной.
fn folded(text: &str) -> Option<String> {
    let fold = |symbol: char| {
        let mut lower = symbol.to_lowercase();
        let first = lower.next()?;
        let is_plain = lower.next().is_none() && !matches!(first, 'σ' | 'ς');
        is_plain.then_some(first)
    };
    text.chars().map(fold).collect()
}

fn number(value: f64) -> Mark {
    // Ноль бывает со знаком минус.
    Mark::Number((coerce::round15(value) + 0.0).to_bits())
}

impl Mark {
    /// Отметки, среди которых найдутся все равные значения.
    pub fn of(value: &Value) -> Option<Vec<Self>> {
        Some(match value {
            // Равными считаются и соседи на границе округления.
            Value::Number(own) if own.is_finite() => {
                let near = [*own, own * (1.0 - 6e-16), own * (1.0 + 6e-16)];
                let mut marks = near.map(number).to_vec();
                marks.sort_by_key(|mark| match mark {
                    Self::Number(bits) => *bits,
                    _ => 0,
                });
                marks.dedup();
                marks
            }
            Value::Text(text) => vec![Self::Text(folded(text)?)],
            Value::Bool(own) => vec![Self::Bool(*own)],
            Value::Error(kind) => vec![Self::Error(*kind)],
            _ => return None,
        })
    }
}

#[derive(Debug, Default)]
pub(crate) struct Places {
    rows: HashMap<Mark, Vec<u32>>,
    /// Строки, которые подходят под любой поиск: их значение особое.
    odd: Vec<u32>,
    /// Среди значений есть такие, которые нельзя считать свежими.
    pub uncertain: bool,
    /// Есть значения с форматом или полями.
    pub has_rich: bool,
}

impl Places {
    pub fn add(&mut self, row: u32, value: &Value, language: Language) {
        let mut put = |mark: Mark| self.rows.entry(mark).or_default().push(row);
        match value {
            Value::Blank | Value::Missing => {}
            Value::Number(own) if own.is_finite() => put(number(*own)),
            Value::Bool(own) => put(Mark::Bool(*own)),
            Value::Error(kind) => put(Mark::Error(*kind)),
            Value::Text(text) => match folded(text) {
                Some(own) => {
                    put(Mark::Text(own));
                    // Условие «5» находит и число, и такой же текст.
                    if let Some(own) = coerce::parse_number(text, language) {
                        put(number(own));
                    }
                }
                None => self.odd.push(row),
            },
            _ => self.odd.push(row),
        }
    }

    /// Строки по возрастанию, где может стоять искомое.
    pub fn find(&self, marks: &[Mark]) -> Vec<u32> {
        let known = marks.iter().filter_map(|mark| self.rows.get(mark));
        let mut output: Vec<u32> = known.flatten().chain(&self.odd).copied().collect();
        output.sort_unstable();
        output.dedup();
        output
    }
}

#[derive(Debug)]
enum Entry {
    Asked(u32),
    Ready(Arc<Places>),
}

/// Указатели одного листа по столбцу и строкам.
#[derive(Debug, Default)]
pub(crate) struct Lookups(Mutex<HashMap<(u32, u32, u32), Entry>>);

/// Копия листа собирает свои указатели заново.
impl Clone for Lookups {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// На содержимое листа указатели не влияют.
impl PartialEq for Lookups {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Lookups {
    /// Готовый указатель или построенный сейчас, если столбец уже спрашивали.
    pub fn get(
        &self,
        key: (u32, u32, u32),
        build: impl FnOnce() -> Option<Places>,
    ) -> Option<Arc<Places>> {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = known.entry(key).or_insert(Entry::Asked(0));
        match entry {
            Entry::Ready(places) => Some(Arc::clone(places)),
            Entry::Asked(count) => {
                *count += 1;
                if *count < WORTH {
                    return None;
                }
                let places = Arc::new(build()?);
                *entry = Entry::Ready(Arc::clone(&places));
                Some(places)
            }
        }
    }

    pub fn forget(&mut self, column: u32) {
        let known = self.0.get_mut().unwrap_or_else(PoisonError::into_inner);
        if !known.is_empty() {
            known.retain(|(own, ..), _| *own != column);
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(values: &[Value], wanted: Value) -> Option<Vec<u32>> {
        let mut places = Places::default();
        for (row, value) in (0..).zip(values) {
            places.add(row, value, Language::English);
        }
        Some(places.find(&Mark::of(&wanted)?))
    }

    #[test]
    fn equal_values_share_a_mark() {
        let values = [
            Value::Number(0.1 + 0.2),
            Value::text("0.3"),
            Value::text("ЁЖ"),
            Value::Number(-0.0),
            Value::text("ΑΣ"),
            Value::Bool(true),
            Value::Blank,
        ];
        assert_eq!(rows(&values, Value::Number(0.3)), Some(vec![0, 1, 4]));
        assert_eq!(rows(&values, Value::text("ёж")), Some(vec![2, 4]));
        assert_eq!(rows(&values, Value::Number(0.0)), Some(vec![3, 4]));
        assert_eq!(rows(&values, Value::Bool(true)), Some(vec![4, 5]));
        assert_eq!(rows(&values, Value::text("ας")), None);
    }

    /// Числа, равные по правилу 15 цифр, находятся на любой границе округления.
    #[test]
    fn neighbours_are_found() {
        let mut number = 1.0f64;
        for step in 0..20_000u64 {
            number = f64::from_bits(number.to_bits() + 1 + step * 7_919_777_003);
            for near in [number.next_up(), number.next_down(), number] {
                if coerce::same_number(number, near) {
                    let found = rows(&[Value::Number(near)], Value::Number(number));
                    assert_eq!(found, Some(vec![0]), "{number:e} {near:e}");
                }
            }
        }
    }
}
