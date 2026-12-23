use ro_i18n::Language;

use crate::ErrorKind;
use crate::catalog;
use crate::syntax::StructuredItem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RefStyle {
    #[default]
    A1,
    R1C1,
}

/// Запись формул на языке пользователя. В файле всегда используется английский вид.
pub trait FormulaLocale: Copy {
    /// Десятичный знак.
    fn decimal(self) -> char;
    /// Разделитель аргументов.
    fn list(self) -> char;
    fn array_column(self) -> char;
    fn array_row(self) -> char;
    fn boolean(self, value: bool) -> &'static str;
    fn error(self, kind: ErrorKind) -> &'static str;
    /// Часть таблицы: `#Headers` или `#Заголовки`.
    fn table_item(self, item: StructuredItem) -> &'static str;
    /// Переводит введённое имя функции в каноническое английское.
    fn canonical_function(self, name: &str) -> String;
    /// Имя функции для показа.
    fn function(self, canonical: &str) -> String;
}

impl FormulaLocale for Language {
    fn decimal(self) -> char {
        match self {
            Self::English => '.',
            Self::Russian => ',',
        }
    }

    fn list(self) -> char {
        match self {
            Self::English => ',',
            Self::Russian => ';',
        }
    }

    // Русский Excel пишет массив как {1;2:3;4}: столбцы через точку с запятой,
    // строки через двоеточие.
    fn array_column(self) -> char {
        self.list()
    }

    fn array_row(self) -> char {
        match self {
            Self::English => ';',
            Self::Russian => ':',
        }
    }

    fn boolean(self, value: bool) -> &'static str {
        match (self, value) {
            (Self::English, true) => "TRUE",
            (Self::English, false) => "FALSE",
            (Self::Russian, true) => "ИСТИНА",
            (Self::Russian, false) => "ЛОЖЬ",
        }
    }

    fn error(self, kind: ErrorKind) -> &'static str {
        if self == Self::English {
            return kind.code();
        }
        match kind {
            ErrorKind::Null => "#ПУСТО!",
            ErrorKind::Div0 => "#ДЕЛ/0!",
            ErrorKind::Value => "#ЗНАЧ!",
            ErrorKind::Ref => "#ССЫЛКА!",
            ErrorKind::Name => "#ИМЯ?",
            ErrorKind::Num => "#ЧИСЛО!",
            ErrorKind::Na => "#Н/Д",
            ErrorKind::Spill => "#ПЕРЕНОС!",
            ErrorKind::Calc => "#ВЫЧИСЛ!",
            other => other.code(),
        }
    }

    fn table_item(self, item: StructuredItem) -> &'static str {
        let (russian, english) = match item {
            StructuredItem::All => ("#Все", "#All"),
            StructuredItem::Data => ("#Данные", "#Data"),
            StructuredItem::Headers => ("#Заголовки", "#Headers"),
            StructuredItem::Totals => ("#Итоги", "#Totals"),
            StructuredItem::ThisRow => ("#Эта строка", "#This Row"),
        };
        self.pick(russian, english)
    }

    fn canonical_function(self, name: &str) -> String {
        let upper = name.to_uppercase();
        let plain = strip_file_prefix(&upper);
        if self == Self::Russian
            && let Some(entry) = catalog::by_russian_name(plain)
        {
            return entry.name.to_owned();
        }
        plain.to_owned()
    }

    fn function(self, canonical: &str) -> String {
        if self == Self::Russian
            && let Some(name) = catalog::find(canonical).map(|entry| entry.russian)
        {
            return name.to_owned();
        }
        canonical.to_owned()
    }
}

/// Убирает служебные префиксы имён, под которыми новые функции лежат в файле.
pub(crate) fn strip_file_prefix(name: &str) -> &str {
    let mut rest = name;
    for prefix in ["_XLFN.", "_XLWS.", "_XLUDF.", "_XLPM."] {
        rest = rest.strip_prefix(prefix).unwrap_or(rest);
    }
    rest
}
