//! Текстовый документ.

use ro_i18n::Phrase;
use ro_properties::{Properties, Property};
use ro_session::Transaction;
use ro_writer::{Document, EditError, Operation, ReviewScope};

use crate::{CLEANING, Count, Inspected, Trace, count};

impl Inspected for Document {
    fn statistics(&self) -> Vec<Count> {
        let doc = self.whole();
        let stats = doc.text_statistics(None, true);
        vec![
            count("words", Phrase::new("Слова", "Words"), stats.words),
            count(
                "characters",
                Phrase::new("Знаки с пробелами", "Characters with spaces"),
                stats.characters,
            ),
            count(
                "characters_no_spaces",
                Phrase::new("Знаки без пробелов", "Characters without spaces"),
                stats.characters_no_spaces,
            ),
            count(
                "filled_paragraphs",
                Phrase::new("Абзацы с текстом", "Paragraphs with text"),
                stats.paragraphs,
            ),
            count("tables", Phrase::new("Таблицы", "Tables"), doc.tables.len()),
            count("notes", Phrase::new("Сноски", "Notes"), doc.notes.len()),
        ]
    }

    fn traces(&self, trace: Trace) -> usize {
        match trace {
            // Исправления колонтитулов в общем списке не числятся.
            Trace::Revisions => match self.revisions().len() {
                0 => usize::from(self.has_revisions()),
                known => known,
            },
            Trace::Comments => self.comments.len(),
            Trace::Properties => self.properties.len(),
            _ => 0,
        }
    }

    fn removal(&self, trace: Trace) -> Result<Transaction<Self>, EditError> {
        match trace {
            Trace::Revisions => self.resolve_revisions(&ReviewScope::default(), true, None),
            Trace::Comments => self.remove_comments(),
            Trace::Properties => Ok(self.describe(Properties::default())),
            _ => Ok(Transaction::new(CLEANING, Vec::new())),
        }
    }

    fn editable(&self) -> &'static [Property] {
        Property::OFFICE
    }

    fn properties(&self) -> Option<&Properties> {
        Some(&self.properties)
    }

    fn set_properties(&self, properties: Properties) -> Vec<Operation> {
        vec![Operation::SetProperties(Box::new(properties))]
    }
}
