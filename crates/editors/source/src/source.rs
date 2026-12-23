use std::ops::Range;

use crate::statistics::Statistics;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};
use ro_session::Model;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
}

impl LineEnding {
    /// Преобладающий перевод строки. При равенстве выбирается LF.
    pub fn detect(text: &str) -> Self {
        let pairs = text.matches("\r\n").count();
        let all = text.matches('\n').count();
        if pairs * 2 > all {
            Self::CrLf
        } else {
            Self::Lf
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }
}

/// Язык разметки исходника.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Syntax {
    #[default]
    Markdown,
    /// Документ, стиль или список литературы LaTeX.
    Latex,
    Code(crate::CodeLanguage),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Source {
    text: String,
    statistics: Statistics,
    line_ending: LineEnding,
    syntax: Syntax,
}

impl Source {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            statistics: Statistics::new(&text),
            line_ending: LineEnding::detect(&text),
            text,
            syntax: Syntax::default(),
        }
    }

    /// Тот же текст на другом языке разметки.
    pub fn with_syntax(self, syntax: Syntax) -> Self {
        Self { syntax, ..self }
    }

    pub fn syntax(&self) -> Syntax {
        self.syntax
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Строки, слова и символы Unicode, включая переводы строк.
    pub fn text_counts(&self) -> (usize, usize, usize) {
        let counts = self.statistics;
        (counts.breaks + 1, counts.words, counts.characters)
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// Номер строки с единицы.
    pub fn line_of(&self, offset: usize) -> usize {
        self.text.as_bytes()[..offset.min(self.text.len())]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count()
            + 1
    }

    /// Диапазон строки без перевода строки.
    pub fn line_range(&self, line: usize) -> Option<Range<usize>> {
        let mut start = 0;
        for (number, content) in self.text.split('\n').enumerate() {
            if number + 1 == line {
                return Some(start..start + content.trim_end_matches('\r').len());
            }
            start += content.len() + 1;
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(offset: usize) -> Self {
        Self {
            anchor: offset,
            head: offset,
        }
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Operation {
    pub range: Range<usize>,
    pub with: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    InvalidRange { start: usize, end: usize },
    NotFound(Phrase),
    InvalidText(Phrase),
}

impl Localize for EditError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::InvalidRange { start, end } => tr!(
                language,
                "диапазон {start}..{end} не совпадает с границами символов",
                "range {start}..{end} does not fall on character boundaries"
            ),
            Self::NotFound(what) => {
                let what = what.get(language);
                tr!(
                    language,
                    "по указанному адресу нет элемента: {what}",
                    "nothing at this address: {what}"
                )
            }
            Self::InvalidText(detail) => detail.localize(language),
        }
    }
}

localized_error!(EditError);

impl Model for Source {
    type Operation = Operation;
    type Selection = Selection;
    type Error = EditError;

    fn apply(&mut self, operation: &Operation) -> Result<Operation, EditError> {
        let range = operation.range.clone();
        let Some(previous) = self.text.get(range.clone()).map(str::to_owned) else {
            return Err(EditError::InvalidRange {
                start: range.start,
                end: range.end,
            });
        };
        self.statistics
            .replace(&mut self.text, range.clone(), &operation.with);
        Ok(Operation {
            range: range.start..range.start + operation.with.len(),
            with: previous,
        })
    }
}
