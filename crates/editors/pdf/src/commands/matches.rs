//! Поисковая разметка охватывает найденный фрагмент целиком.
//! Не угадываем положение отдельной буквы в шрифте PDF.

use crate::{
    Annotation, AnnotationId, AnnotationKind, Body, Document, EditError, Operation, PdfTransaction,
    Rect, Selection,
};
use ro_i18n::Phrase;
use std::collections::HashSet;

const LIMIT: usize = 500;

impl Document {
    /// Номера одной транзакции до её применения, в пределах участка участника.
    pub(super) fn annotation_ids(&self) -> impl Iterator<Item = u32> + use<> {
        let used: HashSet<_> = self
            .pages
            .iter()
            .flat_map(|page| &page.annotations)
            .map(|mark| mark.id.0)
            .filter(|id| self.lane.owns(*id))
            .collect();
        let range = self.lane.range();
        let first = used
            .iter()
            .max()
            .map_or(range.start, |last| last.saturating_add(1));
        (first..range.end)
            .chain(range.start..first)
            .filter(move |id| *id != 0 && !used.contains(id))
    }

    /// Регистрозависимый поиск внутри отдельной строки или одного слова OCR.
    /// Выдаёт только области на видимой части страницы.
    pub fn lines_to_mark(&self, query: &str) -> Result<Vec<(usize, Rect)>, EditError> {
        if query.trim().is_empty() || query.len() > 1024 || query.chars().any(char::is_control) {
            return Err(EditError::Unsupported(Phrase::new(
                "задайте текст в одну строку",
                "enter a single line of text",
            )));
        }
        let mut found = Vec::new();
        for (page, sheet) in self.pages.iter().enumerate() {
            let lines = sheet
                .text
                .iter()
                .filter(|l| !l.is_blank())
                .map(|l| (&l.text, l.rect));
            let words = sheet
                .ocr
                .iter()
                .flat_map(|layer| &layer.words)
                .map(|w| (&w.text, w.rect));
            for (text, rect) in lines.chain(words) {
                if !text.contains(query) || !rect.intersects(&sheet.bounds()) {
                    continue;
                }
                let area = self.region(
                    page,
                    Rect::new(rect.x - 1., rect.y - 1., rect.width + 2., rect.height + 2.),
                )?;
                if found.len() >= LIMIT {
                    return Err(EditError::Unsupported(Phrase::new(
                        "более 500 областей, уточните запрос",
                        "more than 500 regions, narrow the search",
                    )));
                }
                found.push((page, area));
            }
        }
        Ok(found)
    }

    /// Готовит только пометки, сам запрос в данные пометок не записывается.
    pub fn mark_matching_lines(&self, query: &str) -> Result<PdfTransaction, EditError> {
        if let Some(reason) = self.read_only {
            return Err(EditError::ReadOnly(reason));
        }
        let mut ids = self.annotation_ids();
        let mut operations = Vec::new();
        let mut selection = None;
        let mut previous = None;
        let mut index = 0;
        for (page, rect) in self.lines_to_mark(query)? {
            let sheet = &self.pages[page];
            if previous != Some(page) {
                index = sheet.annotations.len();
                previous = Some(page);
            }
            if sheet
                .annotations
                .iter()
                .any(|a| a.kind == AnnotationKind::Redaction && a.rect == rect)
            {
                continue;
            }
            let id = AnnotationId(ids.next().ok_or(EditError::Unsupported(Phrase::new(
                "закончились номера пометок",
                "no annotation IDs left",
            )))?);
            let mut annotation = Annotation {
                id,
                kind: AnnotationKind::Redaction,
                rect,
                contents: String::new(),
                author: String::new(),
                color: [192, 0, 0],
                body: Body::Plain,
                origin: None,
            };
            sheet.fit(&mut annotation)?;
            selection.get_or_insert(Selection {
                page,
                annotation: Some(id),
                ..Selection::default()
            });
            operations.push(Operation::AddAnnotation {
                page,
                index,
                annotation,
            });
            index += 1;
        }
        let selection = selection.ok_or(EditError::Unsupported(Phrase::new(
            "нет новых совпадений для разметки",
            "no new matches to mark",
        )))?;
        Ok(PdfTransaction::new(
            Phrase::new("Отметки по совпадениям", "Mark matching lines"),
            operations,
        )
        .select(selection))
    }
}
