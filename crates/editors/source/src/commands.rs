use std::ops::Range;

use ro_i18n::Phrase;

use crate::{Operation, Selection, Source, SourceTransaction};

impl Source {
    /// Заменяет выделение. Переводы строк приводятся к принятым в файле.
    pub fn insert_text(&self, selection: &Selection, text: &str) -> SourceTransaction {
        self.replace(selection.range(), text)
    }

    pub fn replace(&self, range: Range<usize>, text: &str) -> SourceTransaction {
        let with = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', self.line_ending().as_str());
        let caret = range.start + with.len();
        SourceTransaction::single(
            Phrase::new("Ввод текста", "Typing"),
            Operation { range, with },
        )
        .select(Selection::caret(caret))
    }

    pub fn delete_backward(&self, selection: &Selection) -> SourceTransaction {
        let mut range = selection.range();
        if range.is_empty() {
            let before = &self.text()[..range.start];
            let length = if before.ends_with("\r\n") {
                2
            } else {
                before.len() - ro_text::previous_symbol(before, before.len())
            };
            range.start -= length;
        }
        if range.is_empty() {
            return SourceTransaction::new(Phrase::new("Удаление", "Delete"), Vec::new());
        }
        self.replace(range, "")
    }
}
