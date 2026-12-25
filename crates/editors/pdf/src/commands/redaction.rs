//! Отметки к безвозвратному удалению.

use ro_i18n::Phrase;

use super::Caption;
use crate::{
    Annotation, AnnotationKind, Document, EditError, Operation, Page, PdfTransaction, Rect,
    TextFragment,
};

/// Где ещё встречается отмеченный текст. Отметки туда не дотягиваются.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Echo {
    /// Другое место на странице с этим номером, с нуля.
    Page(usize, String),
    Annotation(usize, String),
    Bookmark(String),
    Property(String),
    Field(String),
}

/// Короче этого совпадения случайны.
const MIN_LENGTH: usize = 4;

const LABEL: Phrase = Phrase::new("Безвозвратное удаление", "Permanent removal");

/// Часть строки внутри области. Места букв оцениваются по встроенному шрифту.
fn covered(line: &TextFragment, area: &Rect) -> String {
    let is_upright = line.is_upright();
    let rect = &line.rect;
    let (start, length) = match is_upright {
        true => (rect.y, rect.height),
        false => (rect.x, rect.width),
    };
    let (from, to) = match is_upright {
        true => (area.y, area.bottom()),
        false => (area.x, area.right()),
    };
    let whole = ro_lettering::width(&line.text, 1.0).max(0.01);
    let mut buffer = [0; 4];
    let mut at = start;
    let mut output = String::new();
    for symbol in line.text.chars() {
        let own = ro_lettering::width(symbol.encode_utf8(&mut buffer), 1.0);
        let middle = at + own / whole * length / 2.0;
        at += own / whole * length;
        if middle >= from && middle <= to {
            output.push(symbol);
        }
    }
    output.trim().to_owned()
}

impl Page {
    fn marks(&self) -> impl Iterator<Item = &Annotation> {
        let marks = self.annotations.iter();
        marks.filter(|mark| mark.kind == AnnotationKind::Redaction)
    }

    /// Текст, который удалится вместе с отметками.
    pub fn marked_text(&self) -> Vec<String> {
        let marks = self.marks();
        marks.flat_map(|mark| self.text_under(&mark.rect)).collect()
    }

    /// Части строк и распознанные слова внутри области.
    pub fn text_under(&self, area: &Rect) -> Vec<String> {
        let words = self.ocr.iter().flat_map(|layer| &layer.words);
        let words = words.map(|word| TextFragment {
            text: word.text.clone(),
            rect: word.rect,
        });
        let lines = self.text.iter().cloned().chain(words);
        let mut output = Vec::new();
        for line in lines.filter(|line| !line.is_blank()) {
            let Some(shared) = line.rect.intersection(area) else {
                continue;
            };
            // Край соседней строки под отметку не попадает.
            let is_under = match line.is_upright() {
                true => shared.width > line.rect.width * 0.25,
                false => shared.height > line.rect.height * 0.25,
            };
            let text = covered(&line, area);
            if is_under && !text.is_empty() {
                output.push(text);
            }
        }
        output
    }
}

impl Document {
    pub fn count_marks(&self) -> usize {
        self.pages.iter().map(|page| page.marks().count()).sum()
    }

    /// Отмечает область и включает удаление отмеченного при записи.
    pub fn redact(
        &self,
        page: usize,
        area: Rect,
        caption: Caption<'_>,
    ) -> Result<PdfTransaction, EditError> {
        self.redact_with_fill(page, area, caption, self.whiteout)
    }

    pub fn redact_with_fill(
        &self,
        page: usize,
        area: Rect,
        caption: Caption<'_>,
        white: bool,
    ) -> Result<PdfTransaction, EditError> {
        let kind = AnnotationKind::Redaction;
        let mut edit = self.annotate(page, kind, area, caption.contents, caption.author)?;
        edit.label = LABEL;
        edit.operations.push(Operation::SetRedacting {
            active: true,
            white,
        });
        Ok(edit)
    }

    pub fn redact_matching_lines(
        &self,
        query: &str,
        white: bool,
    ) -> Result<PdfTransaction, EditError> {
        let mut edit = self.mark_matching_lines(query)?;
        edit.label = LABEL;
        edit.operations.push(Operation::SetRedacting {
            active: true,
            white,
        });
        Ok(edit)
    }

    /// Включает удаление по отметкам, которые уже стоят.
    pub fn apply_redactions(&self) -> Result<PdfTransaction, EditError> {
        self.apply_redactions_with_fill(self.whiteout)
    }

    pub fn apply_redactions_with_fill(&self, white: bool) -> Result<PdfTransaction, EditError> {
        if self.count_marks() == 0 {
            return Err(EditError::NothingMarked);
        }
        Ok(PdfTransaction::single(
            LABEL,
            Operation::SetRedacting {
                active: true,
                white,
            },
        ))
    }

    /// Те же слова в других местах файла: их отметки не затрагивают.
    pub fn echoes(&self) -> Vec<Echo> {
        let marked = self.pages.iter().flat_map(Page::marked_text);
        let mut needles: Vec<String> = marked
            .map(|text| text.to_lowercase())
            .filter(|text| text.chars().count() >= MIN_LENGTH)
            .collect();
        needles.sort();
        needles.dedup();
        if needles.is_empty() {
            return Vec::new();
        }
        let found = |text: &str| {
            let text = text.to_lowercase();
            needles.iter().any(|needle| text.contains(needle.as_str()))
        };
        let mut output = Vec::new();
        for (index, page) in self.pages.iter().enumerate() {
            let is_marked = |rect: &Rect| page.marks().any(|mark| mark.rect.intersects(rect));
            let lines = page.text.iter().filter(|line| !is_marked(&line.rect));
            let lines = lines.filter(|line| found(&line.text));
            output.extend(lines.map(|line| Echo::Page(index, line.text.clone())));
            let words = page.ocr.iter().flat_map(|layer| &layer.words);
            let words = words.filter(|word| !is_marked(&word.rect) && found(&word.text));
            output.extend(words.map(|word| Echo::Page(index, word.text.clone())));
            let notes = page.annotations.iter();
            let notes = notes.filter(|note| {
                let is_own = note.kind == AnnotationKind::Redaction;
                !is_own && !is_marked(&note.rect) && found(&note.contents)
            });
            output.extend(notes.map(|note| Echo::Annotation(index, note.contents.clone())));
        }
        let titles = self.bookmarks.iter().map(|bookmark| &bookmark.title);
        let titles = titles.filter(|title| found(title));
        output.extend(titles.map(|title| Echo::Bookmark(title.clone())));
        let known = &self.properties;
        let named = ro_properties::Property::PDF.iter();
        let named = named.map(|property| known.get(*property).to_owned());
        let custom = known.custom.iter().map(|(_, value)| value.clone());
        let values = named.chain(custom).filter(|value| found(value));
        output.extend(values.map(Echo::Property));
        let fields = self.fields.iter().filter(|field| found(&field.text()));
        output.extend(fields.map(|field| Echo::Field(field.name.clone())));
        output.sort();
        output.dedup();
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PdfSession;

    #[test]
    fn echoes_show_what_the_marks_do_not_reach() {
        let line = |text: &str, y: f32| TextFragment {
            text: text.to_owned(),
            rect: Rect::new(10.0, y, 100.0, 10.0),
        };
        let mut page = Page::blank(200.0, 200.0);
        page.text = vec![line("Orlova", 20.0), line("Signed by Orlova", 80.0)];
        let mut session = PdfSession::new(Document {
            pages: vec![page],
            ..Document::default()
        });
        assert!(session.model().apply_redactions().is_err());
        let area = Rect::new(5.0, 18.0, 120.0, 14.0);
        let edit = session.model().redact(0, area, Caption::default());
        session.commit(edit.unwrap()).unwrap();
        let model = session.model();
        assert!(model.redacts);
        assert_eq!(model.pages[0].marked_text(), ["Orlova"]);
        assert_eq!(
            model.echoes(),
            [Echo::Page(0, "Signed by Orlova".to_owned())]
        );
        assert!(session.undo());
        assert!(!session.model().redacts);
    }
}
