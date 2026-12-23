//! Документ PDF.

use ro_i18n::Phrase;
use ro_pdf::{Annotation, AnnotationKind, Document, EditError, Operation};
use ro_properties::{Properties, Property};
use ro_session::Transaction;

use crate::{CLEANING, Count, Inspected, Trace, count};

/// Пометки незнакомого вида программа не меняет.
fn is_own(annotation: &Annotation) -> bool {
    annotation.kind != AnnotationKind::Other
}

impl Inspected for Document {
    fn statistics(&self) -> Vec<Count> {
        let words = self.pages.iter();
        let words = words.map(|page| ro_text::count_words(&page.plain_text()));
        let marks = self.pages.iter().map(|page| page.annotations.len()).sum();
        vec![
            count("pages", Phrase::new("Страницы", "Pages"), self.pages.len()),
            count("words", Phrase::new("Слова", "Words"), words.sum()),
            count("annotations", Phrase::new("Пометки", "Annotations"), marks),
            count(
                "bookmarks",
                Phrase::new("Закладки", "Bookmarks"),
                self.bookmarks.len(),
            ),
            count(
                "fields",
                Phrase::new("Поля формы", "Form fields"),
                self.fields.len(),
            ),
        ]
    }

    fn traces(&self, trace: Trace) -> usize {
        let marks = self.pages.iter().flat_map(|page| &page.annotations);
        match trace {
            Trace::Annotations => marks.filter(|one| is_own(one)).count(),
            Trace::Properties => self.properties.len(),
            _ => 0,
        }
    }

    fn removal(&self, trace: Trace) -> Result<Transaction<Self>, EditError> {
        let mut operations = Vec::new();
        match trace {
            Trace::Annotations => {
                for (index, page) in self.pages.iter().enumerate() {
                    for mark in page.annotations.iter().filter(|one| is_own(one)) {
                        operations.extend(self.remove_annotation(index, mark.id)?.operations);
                    }
                }
            }
            Trace::Properties => return Ok(self.describe(Properties::default())),
            _ => {}
        }
        Ok(Transaction::new(CLEANING, operations))
    }

    fn editable(&self) -> &'static [Property] {
        Property::PDF
    }

    fn properties(&self) -> Option<&Properties> {
        Some(&self.properties)
    }

    fn set_properties(&self, properties: Properties) -> Vec<Operation> {
        vec![Operation::SetProperties(Box::new(properties))]
    }
}
