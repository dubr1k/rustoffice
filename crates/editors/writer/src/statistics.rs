//! Статистика видимого текста. Переносы строк и страницы считает представление.
use std::collections::BTreeSet;

use crate::{Document, NoteKind, OBJECT, Selection};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct TextStatistics {
    pub words: usize,
    pub characters: usize,
    pub characters_no_spaces: usize,
    pub paragraphs: usize,
}

#[derive(Default)]
struct Counter {
    totals: TextStatistics,
    in_word: bool,
    has_text: bool,
}

impl Counter {
    fn push(&mut self, c: char) {
        if !matches!(c, '\r' | '\n') {
            self.totals.characters += 1;
        }
        if c.is_whitespace() {
            self.in_word = false;
            return;
        }
        self.has_text = true;
        self.totals.characters_no_spaces += 1;
        // Тире разделяет слова, дефис внутри слова оставляет их вместе.
        if matches!(c, '—' | '–') {
            self.in_word = false;
        } else if matches!(c as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0x20000..=0x323af) {
            self.totals.words += 1;
            self.in_word = false;
        } else if !self.in_word {
            self.totals.words += 1;
            self.in_word = true;
        }
    }

    fn end_paragraph(&mut self) {
        self.totals.paragraphs += usize::from(self.has_text);
        self.in_word = false;
        self.has_text = false;
    }

    fn extra_text(&mut self, text: &str) {
        for line in text.lines() {
            for c in line.chars() {
                self.push(c);
            }
            self.end_paragraph();
        }
    }

    fn note_mark(&mut self) {
        self.totals.characters += 1;
        self.totals.characters_no_spaces += 1;
        self.has_text = true;
    }
}

impl Document {
    /// None означает весь основной текст. Выделение задано байтами модели.
    /// Учитываем надписи и сноски только вместе с попавшими в диапазон знаками.
    pub fn text_statistics(
        &self,
        selection: Option<Selection>,
        include_notes: bool,
    ) -> TextStatistics {
        let paragraphs = self.paragraphs();
        if paragraphs.is_empty() {
            return TextStatistics::default();
        }
        let (first, start, last, end) = if let Some(selected) = selection {
            let (a, b) = self.ordered(&selected);
            (
                self.index_of(a.paragraph).unwrap_or(0),
                a.offset,
                self.index_of(b.paragraph).unwrap_or(0),
                b.offset,
            )
        } else {
            (0, 0, paragraphs.len() - 1, usize::MAX)
        };
        let mut notes = BTreeSet::new();
        let mut body = Counter::default();
        let mut extra = Counter::default();
        for (index, paragraph) in paragraphs.iter().enumerate().take(last + 1).skip(first) {
            let content = &paragraph.content;
            let from = if index == first { start } else { 0 };
            let to = if index == last { end } else { usize::MAX };
            let mut objects = content.objects().iter();
            let mut offset = 0;
            for run in content.runs() {
                if offset >= to {
                    break;
                }
                let left = offset;
                offset += run.len;
                let right = offset.min(to);
                let deleted = crate::review::is_deleted(&run.format);
                if !deleted && content.objects().is_empty() {
                    // Быстрый путь для обычного текста и коротких выделений.
                    if from < right {
                        for c in content.text()[left.max(from)..right].chars() {
                            body.push(c);
                        }
                    }
                    continue;
                }
                for (i, c) in content.text()[left..right].char_indices() {
                    let object = (c == OBJECT).then(|| objects.next()).flatten();
                    if deleted || left + i < from {
                        continue;
                    }
                    if c != OBJECT {
                        body.push(c);
                    } else if let Some(object) = object {
                        if let Some(kind) = NoteKind::of(object) {
                            body.note_mark();
                            if include_notes {
                                notes.insert((kind, object.label.as_str()));
                            }
                        } else if object.code().is_some() {
                            for symbol in object.label.chars() {
                                body.push(symbol);
                            }
                        } else if include_notes && let Some(shape) = &object.shape {
                            extra.extra_text(&shape.art.text());
                        }
                    }
                }
            }
            body.end_paragraph();
        }
        if !notes.is_empty() {
            for note in self
                .notes
                .iter()
                .filter(|n| notes.contains(&(n.kind, n.id.as_str())))
            {
                // Writer хранит текст без ведущего пробела после номера сноски.
                extra.note_mark();
                extra.push(' ');
                extra.extra_text(&note.text);
            }
        }
        let mut result = body.totals;
        result.words += extra.totals.words;
        result.characters += extra.totals.characters;
        result.characters_no_spaces += extra.totals.characters_no_spaces;
        // Для выделения Word считает абзацы самого выделенного диапазона.
        if selection.is_none() {
            result.paragraphs += extra.totals.paragraphs;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParagraphId, Position, WriterSession};

    fn counts(doc: &Document, range: Option<Selection>, include: bool) -> [usize; 4] {
        let t = doc.text_statistics(range, include);
        [t.words, t.characters_no_spaces, t.characters, t.paragraphs]
    }

    #[test]
    fn word_counts_spaces_symbols_and_nonempty_paragraphs() {
        for (text, expected) in [
            ("", [0, 0, 0, 0]),
            ("Раз два три.\n\nТест — по-русски 37,5!", [6, 29, 34, 2]),
            ("А  Б\tВ\n   \nГ\u{a0}Д 🙂\n", [6, 6, 14, 2]),
        ] {
            assert_eq!(
                counts(&Document::from_lines(text.split('\n')), None, true),
                expected
            );
        }
        for (text, words) in [
            ("слово-слово раз/два 3.14 здравствуй,мир a—b c–d", 8),
            ("... ! ? № 7 / - — – + % $ (тест) a/b hello.world 中文", 15),
        ] {
            assert_eq!(
                Document::from_lines([text])
                    .text_statistics(None, true)
                    .words,
                words
            );
        }
    }

    #[test]
    fn notes_follow_their_marks_and_selection_can_run_backwards() {
        let lines = ["Раз два три.", "", "Тест — по-русски 37,5!"];
        let mut session = WriterSession::new(Document::from_lines(lines));
        let at = Position::new(ParagraphId(2), lines[2].len());
        let edit = session
            .model()
            .insert_note(at, NoteKind::Footnote, "Два слова")
            .unwrap();
        session.commit(edit).unwrap();
        let doc = session.model();
        assert_eq!(counts(doc, None, true), [8, 39, 46, 3]);
        assert_eq!(counts(doc, None, false), [6, 30, 35, 2]);
        let back = Selection {
            anchor: Position::new(ParagraphId(1), 0),
            head: Position::default(),
        };
        assert_eq!(counts(doc, Some(back), true), [3, 10, 12, 1]);
        let mark = Selection::within(at.paragraph, at.offset..at.offset + OBJECT.len_utf8());
        assert_eq!(counts(doc, Some(mark), true), [2, 10, 12, 1]);
        let all = Selection {
            anchor: Position::default(),
            head: mark.head,
        };
        assert_eq!(counts(doc, Some(all), true), [8, 39, 46, 2]);
    }

    #[test]
    fn a_style_change_does_not_split_a_word_and_a_field_counts_its_result() {
        use crate::{InlineObject, ObjectKind, Paragraph, TextFormat};
        let mut p = Paragraph::new(ParagraphId(0), "При");
        let bold = TextFormat {
            bold: Some(true),
            ..TextFormat::default()
        };
        p.content.push_text("вет ", bold);
        p.content.push_object(
            InlineObject::new(ObjectKind::Image, "рисунок 1"),
            TextFormat::default(),
        );
        let start = p.text().len();
        p.content.push_object(
            InlineObject::field("REF place", "мой мир"),
            TextFormat::default(),
        );
        let range = Selection::within(p.id, start..p.text().len());
        let doc = Document::from_paragraphs(vec![p]);
        assert_eq!(counts(&doc, None, true), [3, 12, 14, 1]);
        assert_eq!(counts(&doc, Some(range), true), [2, 6, 7, 1]);
    }
}
