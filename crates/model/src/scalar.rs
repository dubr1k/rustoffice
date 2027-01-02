use std::cmp::Ordering;
use std::sync::Arc;

use ro_i18n::Language;

use crate::fault::Fault;

/// Тип столбца.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Any,
    Number,
    Text,
    Logical,
    Date,
}

/// Значение ячейки или выражения DAX.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Scalar {
    #[default]
    Blank,
    Number(f64),
    Text(Arc<str>),
    Logical(bool),
    /// Серийный номер Excel.
    Date(f64),
}

/// Ключ для поиска. Текст сравнивается без учёта регистра, дата равна своему
/// серийному номеру.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Blank,
    Number(u64),
    Text(Arc<str>),
    Logical(bool),
}

impl Scalar {
    pub fn text(text: impl AsRef<str>) -> Self {
        Self::Text(text.as_ref().into())
    }

    pub fn is_blank(&self) -> bool {
        matches!(self, Self::Blank)
    }

    pub fn kind(&self) -> Kind {
        match self {
            Self::Blank => Kind::Any,
            Self::Number(_) => Kind::Number,
            Self::Text(_) => Kind::Text,
            Self::Logical(_) => Kind::Logical,
            Self::Date(_) => Kind::Date,
        }
    }

    pub(crate) fn key(&self) -> Key {
        match self {
            Self::Blank => Key::Blank,
            Self::Number(number) | Self::Date(number) => {
                Key::Number(if *number == 0.0 { 0.0f64 } else { *number }.to_bits())
            }
            Self::Text(text) => {
                if text.chars().any(char::is_uppercase) {
                    Key::Text(text.to_lowercase().into())
                } else {
                    Key::Text(text.clone())
                }
            }
            Self::Logical(value) => Key::Logical(*value),
        }
    }

    /// Число для арифметики. Пустое значение остаётся пустым.
    pub(crate) fn number(&self) -> Result<Option<f64>, Fault> {
        match self {
            Self::Blank => Ok(None),
            Self::Number(number) | Self::Date(number) => Ok(Some(*number)),
            Self::Logical(value) => Ok(Some(f64::from(u8::from(*value)))),
            Self::Text(text) => ro_calc::coerce::parse_number(text, Language::English)
                .map(Some)
                .ok_or_else(|| {
                    Fault::new(
                        format!("текст «{text}» нельзя превратить в число"),
                        format!("cannot convert value '{text}' of type Text to type Number"),
                    )
                }),
        }
    }

    pub(crate) fn number_or_zero(&self) -> Result<f64, Fault> {
        Ok(self.number()?.unwrap_or(0.0))
    }

    pub(crate) fn logical(&self) -> Result<bool, Fault> {
        match self {
            Self::Blank => Ok(false),
            Self::Logical(value) => Ok(*value),
            Self::Number(number) | Self::Date(number) => Ok(*number != 0.0),
            Self::Text(text) if text.eq_ignore_ascii_case("true") => Ok(true),
            Self::Text(text) if text.eq_ignore_ascii_case("false") => Ok(false),
            Self::Text(text) => Err(Fault::new(
                format!("текст «{text}» нельзя превратить в логическое значение"),
                format!("cannot convert value '{text}' of type Text to type True/False"),
            )),
        }
    }

    /// Текст для соединения и текстовых функций.
    pub(crate) fn string(&self) -> Arc<str> {
        match self {
            Self::Blank => "".into(),
            Self::Number(number) => ro_calc::general_text(*number).into(),
            Self::Text(text) => text.clone(),
            Self::Logical(value) => if *value { "TRUE" } else { "FALSE" }.into(),
            Self::Date(serial) => date_text(*serial).into(),
        }
    }

    /// Равенство операции `=`: пустое равно нулю, пустому тексту и FALSE.
    pub(crate) fn same(&self, other: &Self) -> Result<bool, Fault> {
        Ok(self.order(other)? == Ordering::Equal)
    }

    /// Равенство операции `==` различает пустое значение и ноль.
    pub(crate) fn identical(&self, other: &Self) -> bool {
        self.key() == other.key()
    }

    pub(crate) fn order(&self, other: &Self) -> Result<Ordering, Fault> {
        Ok(match (self, other) {
            (Self::Blank, Self::Blank) => Ordering::Equal,
            (Self::Blank, Self::Number(_) | Self::Date(_)) => {
                0.0f64.total_cmp(&other.number_or_zero()?)
            }
            (Self::Number(_) | Self::Date(_), Self::Blank) => {
                self.number_or_zero()?.total_cmp(&0.0)
            }
            (Self::Blank, Self::Text(text)) => "".cmp(text),
            (Self::Text(text), Self::Blank) => (**text).cmp(""),
            (Self::Blank, Self::Logical(value)) => false.cmp(value),
            (Self::Logical(value), Self::Blank) => value.cmp(&false),
            (Self::Number(a) | Self::Date(a), Self::Number(b) | Self::Date(b)) => {
                a.partial_cmp(b).unwrap_or(Ordering::Equal)
            }
            (Self::Text(a), Self::Text(b)) => ro_calc::coerce::compare_text(a, b),
            (Self::Logical(a), Self::Logical(b)) => a.cmp(b),
            _ => {
                return Err(Fault::new(
                    "в сравнении разные типы, преобразуйте значения через VALUE или FORMAT",
                    "comparison operations do not support comparing values of these types; \
                     consider using VALUE or FORMAT",
                ));
            }
        })
    }

    /// Полный порядок для сортировки столбца и отчёта.
    pub fn rank(&self, other: &Self) -> Ordering {
        let class = |value: &Self| match value {
            Self::Blank => 0,
            Self::Number(_) | Self::Date(_) => 1,
            Self::Text(_) => 2,
            Self::Logical(_) => 3,
        };
        class(self)
            .cmp(&class(other))
            .then_with(|| self.order(other).unwrap_or(Ordering::Equal))
    }
}

fn date_text(serial: f64) -> String {
    let Some(date) = ro_calc::datetime::from_serial(serial.floor()) else {
        return ro_calc::general_text(serial);
    };
    let mut output = format!("{}/{}/{}", date.month, date.day, date.year);
    if serial.fract() != 0.0 {
        let (hour, minute, second, _) = ro_calc::datetime::split_time(serial);
        let half = if hour % 12 == 0 { 12 } else { hour % 12 };
        let mark = if hour < 12 { "AM" } else { "PM" };
        output.push_str(&format!(" {half}:{minute:02}:{second:02} {mark}"));
    }
    output
}
