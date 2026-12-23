use ro_i18n::{Language, Localize, localized_error, tr};

/// Почему строка не стала уравнением. `at` — номер символа, начиная с единицы.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EquationError {
    Empty,
    TooLong,
    TooDeep,
    UnknownCommand {
        at: usize,
        name: String,
    },
    UnknownEnvironment {
        at: usize,
        name: String,
    },
    Unexpected {
        at: usize,
        found: String,
    },
    /// Строка закончилась раньше, чем встретился нужный знак.
    Unclosed {
        wanted: &'static str,
    },
    /// Два верхних или два нижних индекса у одного основания.
    RepeatedScript {
        at: usize,
    },
    /// В одних скобках стоят разные разделители `\middle`.
    MixedSeparators {
        at: usize,
    },
}

impl Localize for EquationError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Empty => tr!(language, "формула пуста", "the equation is empty"),
            Self::TooLong => tr!(
                language,
                "формула слишком длинная",
                "the equation is too long"
            ),
            Self::TooDeep => tr!(
                language,
                "в формуле слишком много вложенных частей",
                "the equation is nested too deeply"
            ),
            Self::UnknownCommand { at, name } => tr!(
                language,
                "символ {at}: команда \\{name} не поддерживается",
                "character {at}: the command \\{name} is not supported"
            ),
            Self::UnknownEnvironment { at, name } => tr!(
                language,
                "символ {at}: окружение {name} не поддерживается",
                "character {at}: the environment {name} is not supported"
            ),
            Self::Unexpected { at, found } => tr!(
                language,
                "символ {at}: здесь не может стоять {found}",
                "character {at}: {found} cannot be used here"
            ),
            Self::Unclosed { wanted } => tr!(
                language,
                "формула не закончена, не хватает {wanted}",
                "the equation is not finished, {wanted} is missing"
            ),
            Self::RepeatedScript { at } => tr!(
                language,
                "символ {at}: второй такой же индекс подряд, возьмите основание в фигурные скобки",
                "character {at}: a second index of the same kind, put the base in braces"
            ),
            Self::MixedSeparators { at } => tr!(
                language,
                "символ {at}: разделители внутри скобок должны быть одинаковыми",
                "character {at}: separators inside the brackets must be the same"
            ),
        }
    }
}

localized_error!(EquationError);
