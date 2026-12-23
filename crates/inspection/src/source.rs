//! Исходник Markdown или LaTeX. Сведений о файле у него нет.

use std::ops::Range;

use ro_i18n::Phrase;
use ro_session::Transaction;
use ro_source::{EditError, Source, Syntax};

use crate::{CLEANING, Count, Inspected, Trace, count};

impl Inspected for Source {
    fn statistics(&self) -> Vec<Count> {
        let text = self.text();
        let symbols = || text.chars().filter(|one| !matches!(one, '\r' | '\n'));
        vec![
            count(
                "words",
                Phrase::new("Слова", "Words"),
                ro_text::count_words(text),
            ),
            count(
                "characters",
                Phrase::new("Знаки с пробелами", "Characters with spaces"),
                symbols().count(),
            ),
            count(
                "characters_no_spaces",
                Phrase::new("Знаки без пробелов", "Characters without spaces"),
                symbols().filter(|one| !one.is_whitespace()).count(),
            ),
            count(
                "lines",
                Phrase::new("Строки", "Lines"),
                text.split('\n').count(),
            ),
            count(
                "headings",
                Phrase::new("Заголовки", "Headings"),
                match self.syntax() {
                    Syntax::Markdown => ro_markdown::headings(self).len(),
                    Syntax::Latex => ro_latex::contents(text).sections.len(),
                    Syntax::Code(_) => 0,
                },
            ),
        ]
    }

    fn traces(&self, trace: Trace) -> usize {
        match trace {
            Trace::Remarks => remarks(self).len(),
            _ => 0,
        }
    }

    fn removal(&self, trace: Trace) -> Result<Transaction<Self>, EditError> {
        let ranges = match trace {
            Trace::Remarks => remarks(self),
            _ => Vec::new(),
        };
        // С конца: места остальных при этом не меняются.
        let steps = ranges.into_iter().rev();
        let steps = steps.flat_map(|range| self.replace(range, "").operations);
        Ok(Transaction::new(CLEANING, steps.collect()))
    }
}

fn remarks(source: &Source) -> Vec<Range<usize>> {
    match source.syntax() {
        Syntax::Markdown => ro_markdown::remarks(source),
        Syntax::Latex => ro_latex::remarks(source),
        Syntax::Code(_) => Vec::new(),
    }
}
