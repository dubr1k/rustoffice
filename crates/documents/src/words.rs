//! Слова для читателя в исходнике. Разметку каждого языка знает его пакет.

use std::ops::Range;

use ro_source::{Source, Syntax};

/// Участки исходника, которые читатель увидит как обычный текст.
pub fn prose(source: &Source) -> Vec<Range<usize>> {
    match source.syntax() {
        Syntax::Markdown => ro_markdown::prose(source),
        Syntax::Latex => ro_latex::prose(source),
        Syntax::Code(_) => ro_source::code::prose(source),
    }
}

/// Разделено ли слово знаками разметки. Проверять его части по отдельности
/// нельзя.
pub fn is_split(source: &Source, word: &Range<usize>) -> bool {
    match source.syntax() {
        Syntax::Markdown => ro_markdown::is_split(source, word),
        Syntax::Latex => ro_latex::is_split(source, word),
        Syntax::Code(_) => false,
    }
}
