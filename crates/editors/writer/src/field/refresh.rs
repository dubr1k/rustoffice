//! Пересчёт всех полей документа одним действием.

use std::collections::HashMap;
use std::fmt;

use ro_i18n::{Language, Phrase};
use ro_session::Model;

use super::{block, value};
use crate::{Document, EditError, Operation, ParagraphId, WriterTransaction};

/// Новое значение меняет длину строк, а с ней и номера страниц. Обычно хватает
/// двух проходов.
const ROUNDS: usize = 4;

/// Номера страниц из вёрстки: их показывает сам документ, с учётом разделов.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageNumbers {
    /// Страница, на которой абзац начинается.
    pub pages: HashMap<ParagraphId, u32>,
    pub total: u32,
}

/// Вёрстка, которую приложение даёт модели. Сама модель о страницах не знает.
#[derive(Clone, Copy)]
pub struct PageCounter(pub fn(&Document) -> Option<PageNumbers>);

impl fmt::Debug for PageCounter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PageCounter")
    }
}

/// То, чего документ о себе не знает. В файл эти сведения не попадают.
#[derive(Debug, Clone, Default)]
pub struct Surroundings {
    pub language: Language,
    /// Имя файла. Пустое — файла ещё нет.
    pub file: String,
    /// Местное время: `2026-12-22T13:00:00+03:00`.
    pub now: String,
    /// `None` — вёрстка недоступна, номера страниц остаются прежними.
    pub pages: Option<PageCounter>,
}

/// Окружение не относится к содержимому и документы не различает.
impl PartialEq for Surroundings {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Применяет правки к копии документа.
pub(super) fn apply(model: &mut Document, steps: &[Operation]) -> Result<(), EditError> {
    for step in steps {
        model.apply(step)?;
    }
    if !steps.is_empty() {
        model.settle();
    }
    Ok(())
}

/// Пересчитывает поля копии и возвращает сделанные правки. Сначала номера
/// подписей и строки оглавления, потом страницы: от них зависит длина текста.
pub(super) fn recalculate(model: &mut Document) -> Result<Vec<Operation>, EditError> {
    let mut output = Vec::new();
    for note in &model.notes {
        if let Some(raw) = &note.citation
            && let Some(text) = super::bibliography::citation(model, &super::Code::parse(raw))
            && text != note.text
        {
            output.push(Operation::NoteText(note.kind, note.id.clone(), text));
        }
    }
    apply(model, &output)?;
    for round in 0..=ROUNDS {
        let needs_pages = round > 0 && value::needs_pages(model);
        let pages = needs_pages.then(|| model.count_pages()).flatten();
        let steps = value::updates(model, pages.as_ref());
        apply(model, &steps)?;
        let rebuilt = block::rebuild(model, pages.as_ref())?;
        if round > 0 && steps.is_empty() && rebuilt.is_empty() {
            break;
        }
        output.extend(steps);
        output.extend(rebuilt);
    }
    Ok(output)
}

impl Document {
    pub(super) fn count_pages(&self) -> Option<PageNumbers> {
        let counter = self.surroundings.pages?;
        (counter.0)(self)
    }

    /// Пересчитывает поля. Если всё уже верно, операций в правке нет.
    pub fn refresh_fields(&self) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let mut model = self.clone();
        let operations = recalculate(&mut model)?;
        Ok(WriterTransaction::new(
            Phrase::new("Обновление полей", "Update fields"),
            operations,
        ))
    }

    /// Есть ли в тексте документа поля.
    pub fn has_fields(&self) -> bool {
        if self.notes.iter().any(|note| note.citation.is_some()) {
            return true;
        }
        let mut all = self.paragraphs().iter();
        all.any(|paragraph| {
            let mut objects = paragraph.content.objects().iter();
            objects.any(|object| object.code().is_some() || object.edge().is_some())
        })
    }
}
