//! Скопированное из документа. Системный буфер несёт текст и HTML, а здесь
//! остаётся то, что через них не передать: формулы ячеек, фигуры, слайды.
//! По тексту вставка узнаёт, что в буфере всё ещё они.

use std::collections::BTreeSet;

use ro_documents::{DocumentKind, OpenDocument};
use ro_excerpt::Excerpt;
use ro_i18n::{Language, Localize};
use ro_session::DocumentId;

use super::unsuitable;

#[derive(Debug, Clone)]
pub struct Clip {
    document: DocumentId,
    text: String,
    content: Content,
    /// Содержимое с оформлением для других редакторов и программ.
    excerpt: Option<Excerpt>,
}

#[derive(Debug, Clone)]
enum Content {
    /// Обычный текст или разметка заметки.
    Text(DocumentKind),
    Cells(Box<ro_sheets::CellClip>),
    Objects(Box<ro_slides::Clip>),
}

impl Clip {
    /// Текст для системного буфера обмена.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Содержимое, которое обычный текст не передаст.
    pub fn excerpt(&self) -> Option<&Excerpt> {
        self.excerpt.as_ref().filter(|excerpt| excerpt.is_rich())
    }

    /// То ли сейчас в системном буфере, что скопировала программа. Система
    /// меняет переводы строк.
    pub fn is_same(&self, text: &str) -> bool {
        let mut lines = text.lines();
        self.text.lines().all(|line| lines.next() == Some(line)) && lines.next().is_none()
    }

    pub fn is_slides(&self) -> bool {
        matches!(&self.content, Content::Objects(objects) if objects.is_slides())
    }

    /// Содержимое вырезано: формулы ячеек переедут без сдвига ссылок.
    pub fn cut(mut self) -> Self {
        if let Content::Cells(cells) = self.content {
            self.content = Content::Cells(Box::new(cells.cut()));
        }
        self
    }
}

/// Копирует выделение. Группу слайдов передаёт сортировщик, остальные
/// выделения хранит сеанс. `None` — копировать нечего.
pub fn copy_selection(
    document: &OpenDocument,
    group: Option<&BTreeSet<usize>>,
    language: Language,
) -> Option<Clip> {
    if let Some(clip) = copy_objects(document, group) {
        let is_shape = group.is_none() && !clip.is_slides();
        return Some(Clip {
            excerpt: is_shape
                .then(|| ro_exchange::copy(document, language))
                .flatten(),
            ..clip
        });
    }
    let text = super::copy(document, language)?;
    let content = match document {
        OpenDocument::Sheets(opened) => {
            let session = &opened.session;
            match session.model().clip(session.selection()) {
                Some(cells) => Content::Cells(Box::new(cells)),
                None => Content::Text(DocumentKind::Sheets),
            }
        }
        _ => Content::Text(document.kind()),
    };
    Some(Clip {
        document: document_id(document),
        text,
        content,
        excerpt: ro_exchange::copy(document, language),
    })
}

fn document_id(document: &OpenDocument) -> DocumentId {
    match document {
        OpenDocument::Writer(opened) => opened.session.id(),
        OpenDocument::Sheets(opened) => opened.session.id(),
        OpenDocument::Slides(opened) => opened.session.id(),
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => opened.session.id(),
        OpenDocument::Pdf(opened) => opened.session.id(),
    }
}

/// Фигуры или слайды. Во время правки текста копируется сам текст.
fn copy_objects(document: &OpenDocument, group: Option<&BTreeSet<usize>>) -> Option<Clip> {
    let OpenDocument::Slides(opened) = document else {
        return None;
    };
    let session = &opened.session;
    if session.selection().text.is_some() {
        return None;
    }
    let file = |name: &str| opened.file.resource(name).map(<[u8]>::to_vec);
    let (objects, mut text) = if let Some(indices) = group {
        let objects = session
            .model()
            .clip_slides(indices.iter().copied(), &file)?;
        let text = objects.title();
        (objects, text)
    } else {
        (
            session.model().clip(session.selection(), &file)?,
            super::slides::copy(session),
        )
    };
    if text.trim().is_empty() {
        // Без текста система не сообщила бы о вставке.
        text = objects.title();
    }
    if text.trim().is_empty() {
        text = "RustOffice".to_owned();
    }
    Some(Clip {
        document: session.id(),
        text,
        content: Content::Objects(Box::new(objects)),
        excerpt: None,
    })
}

/// Вставляет скопированное программой. Возвращает, сколько рисунков этот
/// редактор здесь принять не может.
pub fn paste_clip(
    document: &mut OpenDocument,
    clip: &Clip,
    language: Language,
) -> Result<usize, String> {
    let is_own = document_id(document) == clip.document;
    match (&clip.content, &mut *document) {
        (Content::Objects(objects), OpenDocument::Slides(opened))
            if opened.session.selection().text.is_none() =>
        {
            let session = &mut opened.session;
            return paste_objects(session, objects, is_own, language).map(|()| 0);
        }
        // Формула другой книги ссылалась бы не туда, ей остаётся значение.
        (Content::Cells(cells), OpenDocument::Sheets(opened)) if is_own => {
            let session = &mut opened.session;
            let edit = session.model().paste_clip(cells, session.selection());
            let result = edit.and_then(|edit| session.commit(edit));
            return result.map(|()| 0).map_err(|error| error.localize(language));
        }
        // Разметка переходит в исходник на том же языке дословно.
        (Content::Text(DocumentKind::Markdown), OpenDocument::Markdown(_))
        | (Content::Text(DocumentKind::Latex), OpenDocument::Latex(_)) => {
            return super::paste(document, &clip.text, language).map(|()| 0);
        }
        _ => {}
    }
    match clip.excerpt() {
        Some(excerpt) => paste_excerpt(document, excerpt, language),
        None => super::paste(document, &clip.text, language).map(|()| 0),
    }
}

/// Вставляет содержимое другой программы.
pub fn paste_excerpt(
    document: &mut OpenDocument,
    excerpt: &Excerpt,
    language: Language,
) -> Result<usize, String> {
    ro_exchange::paste(document, excerpt, language)
}

fn paste_objects(
    session: &mut ro_slides::SlidesSession,
    objects: &ro_slides::Clip,
    is_own: bool,
    language: Language,
) -> Result<(), String> {
    if session.model().slides.is_empty() && !objects.is_slides() {
        return Err(unsuitable(language));
    }
    let slide = session.selection().slide;
    let slide = session.model().slide(slide).ok().map(|slide| slide.id);
    let default = language.pick("Секция по умолчанию", "Default Section");
    let edit = session
        .model()
        .paste_with_default(slide, objects, is_own, default);
    let result = edit.and_then(|edit| session.commit(edit));
    result.map_err(|error| error.localize(language))
}
