//! Что при сборке осталось без внимания.

use ro_i18n::{Language, Localize, tr};

use crate::Place;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeKind {
    /// Команда неизвестна. Её аргументы остались текстом.
    Command(String),
    Environment(String),
    Package(String),
    Class(String),
    /// Файл не найден или закрыт для чтения.
    File(String),
    /// Формула напечатана исходной записью. Внутри — причина.
    Formula(Box<ro_equations::EquationError>),
    /// Команда передана приблизительно.
    Approximate(String),
    /// Команда обращается к системе или другим программам.
    System(String),
    /// Источника нет в списке литературы.
    Source(String),
    /// Формат рисунка не поддерживается.
    Picture(String),
    /// Чертёж, который рисуют команды.
    Drawing(String),
    /// Ссылка на метку, которой нет.
    Label(String),
    /// Документ слишком большой или команда раскрывается без конца.
    Endless,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub place: Place,
}

impl Localize for NoticeKind {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Command(name) => tr!(
                language,
                "Команда \\{name} не поддерживается, её текст оставлен без оформления",
                "The command \\{name} is not supported, its text was kept without formatting"
            ),
            Self::Environment(name) => tr!(
                language,
                "Окружение {name} не поддерживается, его текст оставлен обычным",
                "The environment {name} is not supported, its text was kept as is"
            ),
            Self::Package(name) => tr!(
                language,
                "Пакет {name} не поддерживается: его команды останутся без действия",
                "The package {name} is not supported: its commands have no effect"
            ),
            Self::Class(name) => tr!(
                language,
                "Класс {name} не поддерживается, документ собран как article",
                "The class {name} is not supported, the document was built as article"
            ),
            Self::File(name) => tr!(
                language,
                "Файл {name} не прочитан",
                "The file {name} was not read"
            ),
            Self::Formula(error) => {
                let reason = error.localize(language);
                tr!(
                    language,
                    "Формула напечатана исходной записью: {reason}",
                    "The formula was printed as source: {reason}"
                )
            }
            Self::Approximate(name) => tr!(
                language,
                "Команда \\{name} передана приблизительно",
                "The command \\{name} was reproduced approximately"
            ),
            Self::System(name) => tr!(
                language,
                "Команда \\{name} обращается к системе и не выполняется",
                "The command \\{name} accesses the system and is never executed"
            ),
            Self::Label(name) => tr!(
                language,
                "Метка {name} не найдена, вместо номера стоит ??",
                "The label {name} was not found, ?? is shown instead of the number"
            ),
            Self::Source(name) => tr!(
                language,
                "Источника {name} нет в списке литературы",
                "The source {name} is not in the bibliography"
            ),
            Self::Picture(name) => tr!(
                language,
                "Рисунок {name} не вставлен: его формат не поддерживается",
                "The picture {name} was not inserted: its format is not supported"
            ),
            Self::Drawing(name) => tr!(
                language,
                "Чертёж {name} не нарисован, на его месте стоит название",
                "The drawing {name} was not made, its name is shown instead"
            ),
            Self::Endless => tr!(
                language,
                "Сборка остановлена: документ слишком большой или команда раскрывается без конца",
                "The build was stopped: the document is too large or a command expands endlessly"
            ),
        }
    }
}
