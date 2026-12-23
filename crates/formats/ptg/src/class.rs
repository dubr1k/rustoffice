//! Вид операнда. От него зависит, возьмёт ли Excel весь диапазон, массив или
//! одно значение на пересечении.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Reference = 0x20,
    Value = 0x40,
    Array = 0x60,
}

/// Что требуется на этом месте формулы.
#[derive(Debug, Clone, Copy)]
pub struct Want {
    /// Подойдёт ли ссылка целиком.
    pub reference: bool,
    /// Вид значения: одно или массив.
    pub value: Class,
}

impl Want {
    /// Требование к параметру внутри выражения с этим требованием.
    pub fn parameter(self, class: u8) -> Self {
        Self {
            reference: matches!(class, b'R' | b'X'),
            value: if class == b'A' {
                Class::Array
            } else {
                self.value
            },
        }
    }

    /// Требование к операнду арифметики.
    pub fn operand(self) -> Self {
        Self {
            reference: false,
            ..self
        }
    }

    /// Требование к частям ссылки, собранной операторами.
    pub fn part(self) -> Self {
        Self {
            reference: true,
            ..self
        }
    }

    /// Вид токена для ссылки или имени.
    pub fn of_reference(self) -> Class {
        if self.reference {
            Class::Reference
        } else {
            self.value
        }
    }
}
