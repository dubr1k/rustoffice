//! Ошибки исполнения с номерами, которые видит код макроса.

use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

/// Ошибка, которую код может перехватить через `On Error`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub number: i32,
    pub text: Message,
    /// Кто сообщил об ошибке.
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Known(Phrase),
    /// Известная причина и слово, к которому она относится.
    About(Phrase, String),
    Own(String),
}

macro_rules! faults {
    ($($name:ident = $number:literal, $ru:literal, $en:literal;)*) => {
        impl Fault {
            $(pub const $name: Self = Self::known($number, Phrase::new($ru, $en));)*
        }

        /// Текст ошибки с этим номером для `Error$` и `Err.Raise`.
        fn standard(number: i32) -> Option<Phrase> {
            match number {
                $($number => Some(Phrase::new($ru, $en)),)*
                _ => None,
            }
        }
    };
}

faults! {
    RETURN = 3, "Return без GoSub", "Return without GoSub";
    ARGUMENT = 5, "неверный вызов процедуры или аргумент", "invalid procedure call or argument";
    OVERFLOW = 6, "переполнение", "overflow";
    MEMORY = 7, "не хватает памяти", "out of memory";
    SUBSCRIPT = 9, "индекс вне границ", "subscript out of range";
    LOCKED = 10, "размер этого массива постоянен", "this array is fixed or temporarily locked";
    ZERO = 11, "деление на ноль", "division by zero";
    TYPE = 13, "несовместимые типы", "type mismatch";
    STRING = 14, "не хватает места для строки", "out of string space";
    RESUME = 20, "Resume без ошибки", "resume without error";
    STACK = 28, "вызовы вложены слишком глубоко", "out of stack space";
    UNKNOWN = 35, "процедура или функция не определена", "sub or function not defined";
    ELEMENT = 32811, "элемент не найден", "element not found";
    OBJECT = 91, "объектная переменная не задана", "object variable or With block variable not set";
    LOOP = 92, "цикл For не начат", "For loop not initialized";
    NULL = 94, "недопустимое использование Null", "invalid use of Null";
    PROPERTY = 380, "недопустимое значение свойства", "invalid property value";
    CREATE = 429, "этот объект создать нельзя", "this object cannot be created";
    MEMBER = 438, "объект не поддерживает это свойство или метод", "object doesn't support this property or method";
    NAMED = 448, "именованный аргумент не найден", "named argument not found";
    OPTIONAL = 449, "аргумент обязателен", "argument not optional";
    COUNT = 450, "неверное число аргументов или назначение свойства", "wrong number of arguments or invalid property assignment";
    KEY = 457, "такой ключ уже есть", "this key is already associated with an element";
    VARIABLE = 500, "переменная не определена", "variable not defined";
    PATTERN = 5017, "ошибка в регулярном выражении", "error in the regular expression";
    HOST = 1004, "операция не выполнена", "the operation failed";
}

impl Fault {
    const fn known(number: i32, text: Phrase) -> Self {
        Self {
            number,
            text: Message::Known(text),
            source: None,
        }
    }

    /// Та же ошибка с именем, к которому она относится.
    pub fn about(mut self, word: impl Into<String>) -> Self {
        if let Message::Known(text) = self.text {
            self.text = Message::About(text, word.into());
        }
        self
    }

    /// Отказ операции документа с её собственным объяснением.
    pub fn host(text: impl Into<String>) -> Self {
        Self {
            number: 1004,
            text: Message::Own(text.into()),
            source: None,
        }
    }

    /// Ошибка по номеру: `Err.Raise 5`, `Error 9`.
    pub fn of(number: i32) -> Self {
        let text = standard(number).unwrap_or(Phrase::new(
            "ошибка, определённая приложением или объектом",
            "application-defined or object-defined error",
        ));
        Self::known(number, text)
    }
}

impl Localize for Fault {
    fn localize(&self, language: Language) -> String {
        match &self.text {
            Message::Known(text) => text.get(language).to_owned(),
            Message::About(text, word) => {
                let text = text.get(language);
                tr!(language, "{text}: «{word}»", "{text}: “{word}”")
            }
            Message::Own(text) => text.clone(),
        }
    }
}

localized_error!(Fault);
