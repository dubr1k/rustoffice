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
    previous: char,
}

// Границы групп сверены по числу слов в «a<символ>b» в Word 16.118.1.
// Кана, хангыль, иероглифы и восточноазиатская пунктуация дают по слову.
fn counts_as_word(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x11ff | 0x2e80..=0x2fff | 0x3001..=0x319f | 0x31f0..=0x4dbf
            | 0x4e00..=0xa4cf | 0xa960..=0xa97f | 0xac00..=0xd7ff | 0xf900..=0xfaff
            | 0xfe30..=0xfe6f | 0xff00..=0xffef | 0x1b000..=0x1b3ff | 0x20000..=0x337ff
    )
}

// В арабском и индийских письменностях Word учитывает оба управляющих
// знака соединения, в эмодзи — ZWJ. В кириллице и латинице пропускает оба.
fn visible_joiner(previous: char, joiner: char) -> bool {
    match previous as u32 {
        0x0590..=0x109f | 0x1200..=0x1dff | 0xfb1d..=0xfdff | 0xfe70..=0xfefc => true,
        0x2600..=0x26ff | 0x2764 | 0x1f000..=0x1faff => joiner == '\u{200d}',
        _ => false,
    }
}

impl Counter {
    fn push(&mut self, c: char) {
        match c {
            '\u{200b}' | '\u{feff}' => return,
            '\u{200c}' | '\u{200d}' if !visible_joiner(self.previous, c) => return,
            // Селектор начертания не добавляет знака и не отделяет
            // следующее слово от предыдущего символа.
            '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}' => {
                if !self.in_word && !counts_as_word(self.previous) {
                    self.start_word();
                }
                return;
            }
            _ => {}
        }
        self.previous = c;
        // Внутри абзаца \n — ручной разрыв строки. Word учитывает его
        // только в числе знаков с пробелами. Границы абзацев сюда не попадают.
        if c != '\r' {
            self.totals.characters += 1;
        }
        // Тонкий пробел и узкий неразрывный в числе 12 345 входят в слово.
        if matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{a0}' | '\u{3000}') {
            self.in_word = false;
            return;
        }
        self.totals.characters_no_spaces += 1;
        // Тире разделяет слова, но само не делает абзац непустым.
        if matches!(c, '—' | '–') {
            self.in_word = false;
        } else if counts_as_word(c) {
            self.start_word();
            self.in_word = false;
        } else if !self.in_word {
            self.start_word();
        }
    }

    fn start_word(&mut self) {
        self.totals.words += 1;
        self.has_text = true;
        self.in_word = true;
    }

    fn list_label(&mut self, label: &str) {
        // Считаем метку после текста пункта, когда уже известно, что в
        // выделение попал видимый текст. Разделитель отделяет её от слова.
        self.push('\t');
        if label == "•" {
            // В отличие от ✓ и ▪ стандартный маркер Word не образует слова.
            self.totals.characters += 1;
            self.totals.characters_no_spaces += 1;
        } else {
            for c in label.chars() {
                self.push(c);
            }
        }
    }

    fn end_paragraph(&mut self) {
        self.totals.paragraphs += usize::from(self.has_text);
        self.in_word = false;
        self.has_text = false;
        self.previous = '\0';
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
        self.previous = OBJECT;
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
            let before = body.totals.characters;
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
            if from == 0
                && body.totals.characters > before
                && let Some(mark) = &paragraph.list
                && !mark.label.is_empty()
            {
                body.list_label(&mark.label);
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
    fn word_counts_kana_hangul_and_fullwidth_characters_individually() {
        for (text, expected) in [
            ("日本語の文章です", [8, 8, 8, 1]),
            ("한국어는 아름답다", [8, 8, 9, 1]),
            ("ＡＢＣ１２３", [6, 6, 6, 1]),
            ("ｶﾀｶﾅ", [4, 4, 4, 1]),
            ("こんにちは。World!", [7, 12, 12, 1]),
            ("北京2026年", [4, 7, 7, 1]),
            ("а、б。в", [5, 5, 5, 1]),
            ("a\u{31a0}b", [1, 3, 3, 1]),
            ("a𠀀b", [3, 3, 3, 1]),
        ] {
            assert_eq!(
                counts(&Document::from_lines([text]), None, true),
                expected,
                "{text}"
            );
        }
    }

    #[test]
    fn word_treats_thin_spaces_dashes_and_format_marks_differently() {
        for (text, expected) in [
            ("— –", [0, 2, 3, 0]),
            ("a\u{3000}b", [2, 2, 3, 1]),
            ("12\u{202f}345 руб.", [2, 10, 11, 1]),
            ("a\u{2009}b", [1, 3, 3, 1]),
            ("А\u{200b}Б\u{feff}В", [1, 3, 3, 1]),
            ("А\u{200c}Б\u{200d}В", [1, 3, 3, 1]),
            ("ا\u{200c}ب", [1, 3, 3, 1]),
            ("👩\u{200d}💻", [1, 3, 3, 1]),
            ("❤\u{fe0f}", [1, 1, 1, 1]),
            ("𠀀\u{e0100}", [1, 1, 1, 1]),
            ("e\u{301} и\u{306}", [2, 4, 5, 1]),
        ] {
            assert_eq!(
                counts(&Document::from_lines([text]), None, true),
                expected,
                "{text}"
            );
        }
    }

    #[test]
    fn word_includes_the_label_only_when_the_selection_starts_the_item() {
        use crate::{ListEdit, ListPreset};

        let mut session = WriterSession::new(Document::from_lines(["АБВ", "ГДЕ", "ЖЗИ"]));
        let all = Selection {
            anchor: Position::default(),
            head: Position::new(ParagraphId(2), "ЖЗИ".len()),
        };
        let edit = session
            .model()
            .make_list(&all, ListPreset::Numbers)
            .unwrap();
        session.commit(edit).unwrap();
        let doc = session.model();
        assert_eq!(counts(doc, None, true), [6, 15, 18, 3]);
        let at = |i, text: &str| Position::new(ParagraphId(i), text.len());
        for (anchor, head, expected) in [
            (at(0, ""), at(0, "А"), [2, 3, 4]),
            (at(0, "А"), at(0, "АБВ"), [1, 2, 2]),
            (at(0, ""), at(1, ""), [2, 5, 6]),
            (at(1, "Г"), at(0, "А"), [3, 5, 6]),
            (at(1, ""), at(1, ""), [0, 0, 0]),
        ] {
            let range = Selection { anchor, head };
            assert_eq!(counts(doc, Some(range), true)[..3], expected);
        }

        // Разрядность очередного номера берём из уже размеченного списка.
        let edit = doc.edit_list(&all, &ListEdit::Restart(9)).unwrap();
        session.commit(edit).unwrap();
        assert_eq!(counts(session.model(), None, false), [6, 17, 20, 3]);
        assert!(session.undo());
        assert_eq!(counts(session.model(), None, true), [6, 15, 18, 3]);
        let edit = session
            .model()
            .make_list(&all, ListPreset::Bullets)
            .unwrap();
        session.commit(edit).unwrap();
        assert_eq!(counts(session.model(), None, true), [3, 12, 15, 3]);
        let range = Selection::within(ParagraphId(0), 0.."А".len());
        assert_eq!(counts(session.model(), Some(range), true)[..3], [1, 2, 3]);
    }

    #[test]
    fn empty_items_and_manual_breaks_match_word_counts() {
        let mut session = WriterSession::new(Document::from_lines([""]));
        let edit = session
            .model()
            .make_list(&Selection::default(), crate::ListPreset::Numbers)
            .unwrap();
        session.commit(edit).unwrap();
        assert!(
            !session.model().paragraphs()[0]
                .list
                .as_ref()
                .unwrap()
                .label
                .is_empty()
        );
        assert_eq!(counts(session.model(), None, true), [0; 4]);
        let doc = Document::from_lines(["АБВ\nГДЕ", "ЖЗИ"]);
        assert_eq!(counts(&doc, None, true), [3, 9, 10, 2]);
        let range = Selection::within(ParagraphId(0), "АБВ".len().."АБВ\n".len());
        assert_eq!(counts(&doc, Some(range), true), [0, 0, 1, 0]);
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
