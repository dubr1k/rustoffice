//! Текст фигур и ячеек.

use std::ops::Range;

use ro_i18n::Phrase;

use crate::{
    Caret, EditError, Link, Operation, Presentation, Selection, SlideId, SlidesTransaction,
    TextParagraph, TextPlace, TextSpan, TextStyle,
};

const DELETE: Phrase = Phrase::new("Удаление", "Delete");

/// Приводит переводы строк к одному виду и убирает символы, которых не бывает
/// в XML.
pub(super) fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let is_allowed = |c: &char| match *c {
        '\n' | '\t' | crate::LINE_BREAK => true,
        '\u{FFFE}' | '\u{FFFF}' => false,
        c => !c.is_control(),
    };
    text.chars().filter(is_allowed).collect()
}

/// Имя или описание объекта: переносы внутри строки им не нужны.
pub(super) fn plain(text: &str) -> String {
    clean(text).replace(crate::LINE_BREAK, " ")
}

impl Presentation {
    /// Абзацы фигуры или ячейки.
    pub fn paragraphs(&self, place: impl Into<TextPlace>) -> Result<&[TextParagraph], EditError> {
        let place = place.into();
        let shape = self.shape(place.slide, place.shape)?;
        let text = match place.cell {
            Some(cell) => {
                let cell = shape.table.as_ref().and_then(|table| table.cell(cell));
                cell.filter(|cell| !cell.is_covered)
                    .map(|cell| cell.text.as_slice())
            }
            None => shape.text.as_deref(),
        };
        text.ok_or_else(|| EditError::NoText(shape.name.clone()))
    }

    /// Диапазон, который охватывает весь текст.
    pub fn whole(&self, place: impl Into<TextPlace>) -> Result<TextSpan, EditError> {
        let text = self.paragraphs(place)?;
        let last = text.len().saturating_sub(1);
        Ok(TextSpan {
            anchor: Caret::default(),
            head: Caret::new(last, text.last().map_or(0, TextParagraph::len)),
        })
    }

    /// Выделенный текст с переводами строк между абзацами.
    pub fn selected_text(&self, place: impl Into<TextPlace>, span: &TextSpan) -> String {
        let text = self.paragraphs(place).unwrap_or_default();
        let parts = text.iter().enumerate().filter_map(|(index, paragraph)| {
            let range = span.part(index, paragraph.len())?;
            Some(paragraph.text().get(range)?.to_owned())
        });
        parts
            .collect::<Vec<_>>()
            .join("\n")
            .replace(crate::LINE_BREAK, "\n")
    }

    /// Заменяет диапазон внутри абзаца. Переводы строк разбивают абзац.
    pub fn replace_text(
        &self,
        place: impl Into<TextPlace>,
        paragraph: usize,
        range: Range<usize>,
        text: &str,
    ) -> Result<SlidesTransaction, EditError> {
        self.replace_span(place, &TextSpan::within(paragraph, range), text)
    }

    /// Заменяет выделение, в том числе через несколько абзацев.
    pub fn replace_span(
        &self,
        place: impl Into<TextPlace>,
        span: &TextSpan,
        text: &str,
    ) -> Result<SlidesTransaction, EditError> {
        let place = place.into();
        let (start, end) = (span.start(), span.end());
        let clean = clean(text);
        let mut lines = clean.split('\n');
        let first = lines.next().unwrap_or_default();
        let mut current = self.joined(place, start, end, first)?;
        let mut offset = start.offset + first.len();
        let mut output = Vec::new();
        for line in lines {
            let (head, tail) = current.split(offset)?;
            output.push(head);
            current = tail.replace(0..0, line)?;
            offset = line.len();
        }
        output.push(current);
        let caret = Caret::new(start.paragraph + output.len() - 1, offset);
        let label = Phrase::new("Ввод текста", "Typing");
        let count = end.paragraph - start.paragraph + 1;
        let edit = self.replace_lines(label, place, start.paragraph, count, output);
        Ok(edit.select(place.selection(Some(TextSpan::caret(caret)))))
    }

    /// Заменяет абзацы вместе с анимацией, которая к ним относится.
    fn replace_lines(
        &self,
        label: Phrase,
        place: TextPlace,
        first: usize,
        count: usize,
        with: Vec<TextParagraph>,
    ) -> SlidesTransaction {
        let effects = self.follow_text(place, first, count, &with);
        let mut operations = vec![Operation::ReplaceParagraphs {
            place,
            first,
            count,
            with,
        }];
        operations.extend(effects.map(|effects| Operation::SetEffects {
            slide: place.slide,
            effects,
        }));
        SlidesTransaction::new(label, operations)
    }

    /// Абзац после замены диапазона одной строкой.
    fn joined(
        &self,
        place: TextPlace,
        start: Caret,
        end: Caret,
        with: &str,
    ) -> Result<TextParagraph, EditError> {
        let source = self.paragraphs(place)?;
        let get = |at: usize| source.get(at).ok_or(EditError::UnknownParagraph(at));
        if start.paragraph == end.paragraph {
            return get(start.paragraph)?.replace(start.offset..end.offset, with);
        }
        let (first, last) = (get(start.paragraph)?, get(end.paragraph)?);
        let mut output = first.replace(start.offset..first.len(), with)?;
        let tail = last.replace(0..end.offset, "")?;
        let is_empty = |run: &crate::TextRun| run.text.is_empty();
        if !tail.runs.iter().all(is_empty) {
            output.runs.retain(|run| !is_empty(run));
            output.runs.extend(tail.runs);
        }
        Ok(output)
    }

    /// Заменяет весь текст. Стиль берётся из прежних абзацев.
    pub fn set_text(
        &self,
        place: impl Into<TextPlace>,
        text: &str,
    ) -> Result<SlidesTransaction, EditError> {
        let place = place.into();
        let source = self.paragraphs(place)?;
        let output = TextParagraph::rewrite(source, &clean(text))?;
        let label = Phrase::new("Текст фигуры", "Shape text");
        let edit = self.replace_lines(label, place, 0, source.len(), output);
        Ok(edit.select(place.selection(None)))
    }

    pub fn set_title(&self, slide: SlideId, text: &str) -> Result<SlidesTransaction, EditError> {
        let title = self
            .slide(slide)?
            .title_shape()
            .ok_or_else(|| EditError::NoText("Title".into()))?
            .id;
        self.set_text((slide, title), text)
    }

    /// Меняет оформление диапазона. Поля получают его целиком.
    pub fn restyle(
        &self,
        place: impl Into<TextPlace>,
        span: &TextSpan,
        change: impl Fn(&mut TextStyle),
    ) -> Result<SlidesTransaction, EditError> {
        let place = place.into();
        if self.is_pattern(place) {
            return self.restyle_levels(place, span, change);
        }
        let label = Phrase::new("Оформление", "Formatting");
        self.each_paragraph(place, span, label, |paragraph, range| {
            paragraph.restyle(range, &change)
        })
    }

    /// Делает диапазон ссылкой.
    pub fn set_text_link(
        &self,
        place: impl Into<TextPlace>,
        span: &TextSpan,
        link: &Link,
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Гиперссылка", "Hyperlink");
        self.each_paragraph(place, span, label, |paragraph, range| {
            paragraph.relink(range, link)
        })
    }

    /// Меняет абзацы, которых касается диапазон: выравнивание, маркер, уровень.
    pub fn reshape(
        &self,
        place: impl Into<TextPlace>,
        span: &TextSpan,
        change: impl Fn(&mut TextParagraph),
    ) -> Result<SlidesTransaction, EditError> {
        let place = place.into();
        if self.is_pattern(place) {
            return self.reshape_levels(place, span, change);
        }
        let label = Phrase::new("Оформление абзаца", "Paragraph formatting");
        self.each_paragraph(place, span, label, |paragraph, _| {
            let mut output = paragraph.clone();
            change(&mut output);
            Ok(output)
        })
    }

    fn each_paragraph(
        &self,
        place: impl Into<TextPlace>,
        span: &TextSpan,
        label: Phrase,
        change: impl Fn(&TextParagraph, Range<usize>) -> Result<TextParagraph, EditError>,
    ) -> Result<SlidesTransaction, EditError> {
        let place = place.into();
        let source = self.paragraphs(place)?;
        let (first, last) = (span.start().paragraph, span.end().paragraph);
        let known = source
            .get(first..=last)
            .ok_or(EditError::UnknownParagraph(last))?;
        let mut output = Vec::with_capacity(known.len());
        for (index, paragraph) in known.iter().enumerate() {
            let range = span.part(first + index, paragraph.len()).unwrap_or(0..0);
            output.push(change(paragraph, range)?);
        }
        Ok(SlidesTransaction::single(
            label,
            Operation::ReplaceParagraphs {
                place,
                first,
                count: known.len(),
                with: output,
            },
        )
        .select(place.selection(Some(*span))))
    }

    /// Скрывает слайд из показа или возвращает его.
    pub fn set_hidden(&self, slide: SlideId, hidden: bool) -> SlidesTransaction {
        SlidesTransaction::single(
            Phrase::new("Показ слайда", "Slide visibility"),
            Operation::SetHidden { slide, hidden },
        )
        .select(Selection::slide(slide))
    }

    /// Удаляет выделенный в фигуре текст или символ перед курсором.
    pub fn delete_backward(&self, selection: &Selection) -> Result<SlidesTransaction, EditError> {
        let nothing = || Ok(SlidesTransaction::new(DELETE, Vec::new()));
        let (Some(place), Some(mut span)) = (selection.place(), selection.text) else {
            return nothing();
        };
        if span.is_caret() {
            let paragraphs = self.paragraphs(place)?;
            let at = span.head;
            let current = paragraphs
                .get(at.paragraph)
                .ok_or(EditError::UnknownParagraph(at.paragraph))?;
            span.anchor = match (at.offset, at.paragraph.checked_sub(1)) {
                (0, None) => return nothing(),
                (0, Some(previous)) => Caret::new(previous, paragraphs[previous].len()),
                (offset, _) => {
                    let offset = ro_text::previous_symbol(&current.text(), offset);
                    Caret::new(at.paragraph, offset)
                }
            };
        }
        let mut edit = self.replace_span(place, &span, "")?;
        edit.label = DELETE;
        Ok(edit)
    }
}
