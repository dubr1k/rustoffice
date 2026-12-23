//! Замечания к исходнику.

use std::ops::Range;

use ro_i18n::{Language, Localize, tr};

/// Что не так. Имена берутся из исходника.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProblemKind {
    /// Скобка `{` без пары.
    OpenGroup,
    /// Лишняя скобка `}`.
    CloseGroup,
    /// Формула не закончена до пустой строки или конца группы.
    OpenMath,
    /// Окружение без `\end`.
    OpenEnvironment(String),
    /// `\end` без `\begin`.
    CloseEnvironment(String),
    /// `\begin{wanted}` закрыт командой `\end{found}`.
    Mismatch {
        wanted: String,
        found: String,
    },
    /// Есть класс документа, но нет `\begin{document}`.
    NoDocument,
    /// Метка уже есть в этом или другом файле.
    RepeatedLabel(String),
    UnknownLabel(String),
    UnknownCitation(String),
    RepeatedEntry(String),
    MissingFile(String),
    /// Файл лежит вне папки проекта или закрыт для чтения.
    RefusedFile(String),
    /// Файл подключает сам себя.
    Cycle(String),
    /// Файлов больше, чем программа читает за один раз.
    TooManyFiles,
    /// Запись списка литературы не закончена.
    BrokenEntry(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub kind: ProblemKind,
    /// Место в исходнике, в байтах.
    pub range: Range<usize>,
}

impl ProblemKind {
    /// Помешает ли это собрать документ. Остальное сборка пропустит, но в
    /// тексте останется пробел или знак вопроса.
    pub fn is_error(&self) -> bool {
        !matches!(
            self,
            Self::RepeatedLabel(_)
                | Self::UnknownLabel(_)
                | Self::UnknownCitation(_)
                | Self::RepeatedEntry(_)
        )
    }

    /// Имя для машинных интерфейсов.
    pub fn id(&self) -> &'static str {
        match self {
            Self::OpenGroup => "open_group",
            Self::CloseGroup => "close_group",
            Self::OpenMath => "open_math",
            Self::OpenEnvironment(_) => "open_environment",
            Self::CloseEnvironment(_) => "close_environment",
            Self::Mismatch { .. } => "mismatched_environment",
            Self::NoDocument => "no_document",
            Self::RepeatedLabel(_) => "repeated_label",
            Self::UnknownLabel(_) => "unknown_label",
            Self::UnknownCitation(_) => "unknown_citation",
            Self::RepeatedEntry(_) => "repeated_entry",
            Self::MissingFile(_) => "missing_file",
            Self::RefusedFile(_) => "refused_file",
            Self::Cycle(_) => "cycle",
            Self::TooManyFiles => "too_many_files",
            Self::BrokenEntry(_) => "broken_entry",
        }
    }
}

impl Localize for ProblemKind {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::OpenGroup => tr!(
                language,
                "скобка {{ не закрыта",
                "the {{ bracket is not closed"
            ),
            Self::CloseGroup => tr!(language, "лишняя скобка }}", "extra }} bracket"),
            Self::OpenMath => tr!(
                language,
                "формула не закончена",
                "the formula is not finished"
            ),
            Self::OpenEnvironment(name) => tr!(
                language,
                "окружение {name} не закрыто командой \\end",
                "the {name} environment has no \\end"
            ),
            Self::CloseEnvironment(name) => tr!(
                language,
                "\\end{{{name}}} без \\begin",
                "\\end{{{name}}} without \\begin"
            ),
            Self::Mismatch { wanted, found } => tr!(
                language,
                "окружение {wanted} закрыто командой \\end{{{found}}}",
                "the {wanted} environment is closed by \\end{{{found}}}"
            ),
            Self::NoDocument => tr!(
                language,
                "в главном файле нет \\begin{{document}}",
                "the main file has no \\begin{{document}}"
            ),
            Self::RepeatedLabel(name) => tr!(
                language,
                "метка «{name}» уже есть",
                "the label “{name}” already exists"
            ),
            Self::UnknownLabel(name) => {
                tr!(language, "нет метки «{name}»", "no label “{name}”")
            }
            Self::UnknownCitation(name) => tr!(
                language,
                "нет источника «{name}» в списке литературы",
                "no source “{name}” in the bibliography"
            ),
            Self::RepeatedEntry(name) => tr!(
                language,
                "источник «{name}» уже есть",
                "the source “{name}” already exists"
            ),
            Self::MissingFile(name) => {
                tr!(language, "нет файла «{name}»", "no file “{name}”")
            }
            Self::RefusedFile(name) => tr!(
                language,
                "файл «{name}» вне папки проекта или закрыт для чтения",
                "the file “{name}” is outside the project folder or cannot be read"
            ),
            Self::Cycle(name) => tr!(
                language,
                "файл «{name}» подключает сам себя",
                "the file “{name}” includes itself"
            ),
            Self::TooManyFiles => tr!(
                language,
                "файлов слишком много, остальные не прочитаны",
                "too many files, the rest are not read"
            ),
            Self::BrokenEntry(name) => tr!(
                language,
                "запись «{name}» не закончена",
                "the entry “{name}” is not finished"
            ),
        }
    }
}
