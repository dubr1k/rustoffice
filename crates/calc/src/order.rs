//! Порядок сортировки. Им пользуются функции SORT и SORTBY и сортировка строк
//! листа.

use std::cmp::Ordering;

use crate::coerce;
use crate::value::Value;

/// Значение, подготовленное к сравнению. Порядок совпадает с
/// [`coerce::compare`], но текст и число приводятся один раз, а не при каждом
/// сравнении. Числа округлены до 15 знаков, поэтому порядок полный.
#[derive(Debug, Clone, PartialEq)]
pub enum Rank {
    Number(f64),
    Text {
        /// Строчные буквы, «ё» заменена на «е».
        folded: String,
        /// Точная запись, если в тексте есть «ё»: она стоит сразу после «е».
        exact: Option<String>,
    },
    Bool(bool),
    Error(u32),
    /// Функция и другие значения, которых в ячейке не бывает.
    Other,
    Blank,
}

impl Rank {
    pub fn new(value: &Value) -> Self {
        match value {
            Value::Blank | Value::Missing => Self::Blank,
            Value::Number(number) => Self::Number(coerce::round15(*number) + 0.0),
            Value::Text(text) => {
                let lower = text.to_lowercase();
                if lower.contains('ё') {
                    Self::Text {
                        folded: lower.replace('ё', "е"),
                        exact: Some(lower),
                    }
                } else {
                    Self::Text {
                        folded: lower,
                        exact: None,
                    }
                }
            }
            Value::Bool(flag) => Self::Bool(*flag),
            Value::Error(kind) => Self::Error(kind.number()),
            // Сущность стоит по тексту, которым показана.
            Value::Rich(rich) => Self::new(rich.plain()),
            _ => Self::Other,
        }
    }

    fn kind(&self) -> u8 {
        match self {
            Self::Number(_) => 0,
            Self::Text { .. } => 1,
            Self::Bool(_) => 2,
            Self::Error(_) => 3,
            Self::Other => 4,
            Self::Blank => 5,
        }
    }

    /// Числа, текст, логические, ошибки. Пустые в конце при любом направлении.
    pub fn compare(&self, other: &Self, descending: bool) -> Ordering {
        let order = match (self, other) {
            (Self::Blank, _) | (_, Self::Blank) => return self.kind().cmp(&other.kind()),
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (
                Self::Text { folded, exact },
                Self::Text {
                    folded: other,
                    exact: precise,
                },
            ) => folded.cmp(other).then_with(|| exact.cmp(precise)),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Error(a), Self::Error(b)) => a.cmp(b),
            _ => self.kind().cmp(&other.kind()),
        };
        if descending { order.reverse() } else { order }
    }
}

/// Ключ сортировки: значения всех строк и признак убывания.
pub type RankedKey = (Vec<Rank>, bool);

/// Устойчивый порядок строк: какая из прежних встаёт на каждое место. Первый
/// ключ главный.
pub fn sorted_order(count: usize, keys: &[RankedKey]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|a, b| {
        keys.iter()
            .map(|(ranks, descending)| ranks[*a].compare(&ranks[*b], *descending))
            .find(|found| found.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::ErrorKind;

    #[test]
    fn rank_agrees_with_the_comparison_of_operators() {
        let values = [
            Value::Number(-1.0),
            Value::Number(0.0),
            Value::Number(0.1 + 0.2),
            Value::Number(0.3),
            Value::Number(46_375.0),
            Value::text(""),
            Value::text("10"),
            Value::text("ель"),
            Value::text("Ёлка"),
            Value::text("ёлка"),
            Value::text("ежик"),
            Value::text("Ёжик"),
            Value::text("Жук"),
            Value::text("apple"),
            Value::text("Banana"),
            Value::Bool(false),
            Value::Bool(true),
            Value::Error(ErrorKind::Div0),
            Value::Error(ErrorKind::Na),
        ];
        for a in &values {
            for b in &values {
                let found = Rank::new(a).compare(&Rank::new(b), false);
                assert_eq!(found, coerce::compare(a, b), "{a:?} {b:?}");
                assert_eq!(Rank::new(a).compare(&Rank::new(b), true), found.reverse());
            }
            for descending in [false, true] {
                let blank = Rank::new(&Value::Blank);
                assert!(Rank::new(a).compare(&blank, descending).is_lt());
                assert!(blank.compare(&Rank::new(a), descending).is_gt());
            }
        }
    }
}
