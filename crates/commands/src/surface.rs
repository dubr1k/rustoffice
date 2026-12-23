//! Единый взгляд на документы разных редакторов.

use std::ops::Range;

use ro_documents::OpenDocument;
use ro_i18n::Language;

use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, Item, Overview, macros};

/// Что редактор сообщает общему слою команд.
pub(crate) trait Surface: ro_inspection::Inspected {
    /// Адресуемые части в порядке чтения. Обход прерывается, если приёмник
    /// вернул `false`.
    fn visit(&self, language: Language, sink: &mut dyn FnMut(Item) -> bool);

    /// Разбирает адрес и отдаёт названные им части.
    fn select(
        &self,
        at: &str,
        language: Language,
        sink: &mut dyn FnMut(Item) -> bool,
    ) -> Result<(), CommandError>;

    fn overview(&self, language: Language) -> Overview;

    /// Применяет правку к черновой копии и описывает изменения.
    fn edit(
        scratch: &mut Scratch<Self>,
        edit: &Edit,
        language: Language,
    ) -> Result<Vec<Change>, CommandError>;

    /// Адреса выделенного. Пустое выделение — место курсора.
    fn selected(&self, selection: &Self::Selection) -> Vec<String>;

    /// Выделение объекта с этим адресом.
    fn place(&self, at: &str) -> Option<Self::Selection>;

    /// Остаётся ли правка внутри адреса.
    fn covers(&self, scope: &str, edit: &Edit) -> bool;

    /// Что в изменении стоит проверить человеку. Модель уже содержит все правки.
    fn doubts(&self, _: &Self, _: &Edit, _: &Change, _: Language) -> Vec<String> {
        Vec::new()
    }

    /// Программа Office, для которой создаётся проект VBA. `None` — макросов в
    /// таких документах не бывает.
    fn program(&self) -> Option<ro_macros::Program> {
        None
    }

    fn project(&self) -> Option<&std::sync::Arc<ro_macros::Project>> {
        None
    }

    fn set_project(
        &self,
        _: Option<std::sync::Arc<ro_macros::Project>>,
    ) -> Option<Self::Operation> {
        None
    }

    /// Следствия правок, которых не было в запросе, например новые итоги.
    fn consequences(&self, _: &Self, _: Language) -> Vec<Change> {
        Vec::new()
    }
}

/// Вызывает метод модели для документа любого вида. Вторая форма отдаёт ещё и
/// открытый документ вместе с сеансом.
macro_rules! with_model {
    ($document:expr, $model:ident => $body:expr) => {
        with_model!($document, opened, $model => $body)
    };
    ($document:expr, $opened:ident, $model:ident => $body:expr) => {
        match $document {
            ro_documents::OpenDocument::Writer($opened) => {
                // Открытый колонтитул не прячет текст документа.
                let whole = $opened.session.model().whole();
                let $model = &*whole;
                $body
            }
            ro_documents::OpenDocument::Sheets($opened) => {
                let $model = $opened.session.model();
                $body
            }
            ro_documents::OpenDocument::Slides($opened) => {
                let $model = $opened.session.model();
                $body
            }
            ro_documents::OpenDocument::Markdown($opened)
            | ro_documents::OpenDocument::Latex($opened) => {
                let $model = $opened.session.model();
                $body
            }
            ro_documents::OpenDocument::Pdf($opened) => {
                let $model = $opened.session.model();
                $body
            }
        }
    };
}
pub(crate) use with_model;

pub fn overview(document: &OpenDocument, language: Language) -> Overview {
    let mut overview = with_model!(document, model => model.overview(language));
    for count in ro_inspection::statistics(document) {
        let slot = overview.counts.entry(count.id);
        slot.or_insert_with(|| count.value.into());
    }
    overview
}

/// Обходит документ или его часть. Чтение прерывает приёмник.
pub fn read(
    document: &OpenDocument,
    at: Option<&str>,
    language: Language,
    sink: &mut dyn FnMut(Item) -> bool,
) -> Result<(), CommandError> {
    if let Some(place) = at.and_then(macros::address) {
        return macros::select(document, place, sink);
    }
    with_model!(document, model => match at {
        Some(at) => model.select(at, language, sink),
        None => {
            model.visit(language, sink);
            Ok(())
        }
    })
}

/// Все части документа или адреса.
pub fn items(
    document: &OpenDocument,
    at: Option<&str>,
    language: Language,
) -> Result<Vec<Item>, CommandError> {
    let mut output = Vec::new();
    read(document, at, language, &mut |item| {
        output.push(item);
        true
    })?;
    Ok(output)
}

/// Текст вокруг совпадения и его место в байтах.
pub fn search_text(text: &str, needle: &str) -> Option<(usize, String)> {
    let range = ro_text::find(text, needle, 0)?;
    Some((range.start, context(text, &range)))
}

/// Место в тексте вместе с соседними словами.
pub(crate) fn context(text: &str, range: &Range<usize>) -> String {
    const CONTEXT: usize = 40;
    let Range { start: at, end } = *range;
    let skip = text[..at].chars().count().saturating_sub(CONTEXT);
    let start = text.char_indices().nth(skip).map_or(0, |(at, _)| at);
    let stop = text[end..]
        .char_indices()
        .nth(CONTEXT)
        .map_or(text.len(), |(at, _)| end + at);
    let mut context = String::new();
    if start > 0 {
        context.push('…');
    }
    context.push_str(&text[start..stop]);
    if stop < text.len() {
        context.push('…');
    }
    context
}
