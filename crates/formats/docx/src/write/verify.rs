//! Сравнение записанного файла с документом в памяти.

use ro_writer::charts::ChartSource;
use ro_writer::{
    Band, Document, Fragment, InlineObject, OBJECT, ObjectKind, Paragraph, RevisionMark, Section,
    Table, TextFormat,
};

use crate::DocxError;

/// Находит первый абзац, который прочитался иначе.
pub(crate) fn verify(expected: &Document, actual: &Document) -> Result<(), DocxError> {
    if !same_tables(&expected.tables, &actual.tables) {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпала сетка таблицы",
            "table grid did not round-trip",
        )));
    }
    if expected.tracks_changes != actual.tracks_changes {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпала запись исправлений",
            "change tracking did not round-trip",
        )));
    }
    if expected.protection != actual.protection {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпало ограничение правки",
            "editing restriction did not round-trip",
        )));
    }
    let is_same = expected.has_even == actual.has_even;
    if !is_same || !same_section(&expected.last_section, &actual.last_section) {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпала разметка страницы",
            "page layout did not round-trip",
        )));
    }
    if notes(expected) != notes(actual) {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпали сноски",
            "notes did not round-trip",
        )));
    }
    if expected.properties != actual.properties {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпали свойства документа",
            "document properties did not round-trip",
        )));
    }
    if !ro_macros::says_same(expected.macros.as_ref(), actual.macros.as_ref()) {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпал код макросов",
            "macro code did not round-trip",
        )));
    }
    if expected.sources != actual.sources {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпали источники литературы",
            "bibliography sources did not round-trip",
        )));
    }
    if !same_comments(expected, actual) {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпали примечания",
            "comments did not round-trip",
        )));
    }
    let marks = crate::bookmarks::numbered;
    if marks(expected) != marks(actual) {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпали закладки",
            "bookmarks did not round-trip",
        )));
    }
    if !crate::controls::is_same(expected, actual) {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпали элементы управления",
            "content controls did not round-trip",
        )));
    }
    if !same_styles(expected, actual) {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпали стили",
            "styles did not round-trip",
        )));
    }
    let mut lists = super::numbering::used(expected).into_iter();
    if lists.any(|id| expected.numbering.lists.get(id) != actual.numbering.lists.get(id)) {
        return Err(DocxError::Unsupported(ro_i18n::Phrase::new(
            "не совпали списки",
            "lists did not round-trip",
        )));
    }
    let (a, b) = (expected.paragraphs(), actual.paragraphs());
    let different = a
        .iter()
        .zip(b)
        .position(|(a, b)| {
            !same(a, b)
                || match (&a.section, &b.section) {
                    (Some(a), Some(b)) => !same_section(a, b),
                    (a, b) => a.is_some() != b.is_some(),
                }
        })
        .or((a.len() != b.len()).then(|| a.len().min(b.len())));
    match different {
        Some(paragraph) => Err(DocxError::Verification { paragraph }),
        None => Ok(()),
    }
}

fn same_tables(a: &[Table], b: &[Table]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| plain(a) == plain(b))
}

/// Части колонтитулов в записанном файле могут называться иначе.
fn same_band(a: &Option<Band>, b: &Option<Band>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return a.is_some() == b.is_some();
    };
    let (one, two) = (&a.story, &b.story);
    a.is_protected == b.is_protected
        && same_tables(&one.tables, &two.tables)
        && one.paragraphs.len() == two.paragraphs.len()
        && one
            .paragraphs
            .iter()
            .zip(&two.paragraphs)
            .all(|(a, b)| same(a, b))
}

fn same_section(a: &Section, b: &Section) -> bool {
    let same_bands = || a.bands.iter().zip(&b.bands).all(|(a, b)| same_band(a, b));
    let is_same = a.start == b.start && a.page == b.page && a.columns == b.columns;
    is_same && a.has_first == b.has_first && a.number == b.number && same_bands()
}

/// Стиль знака сноски появляется при записи, остальных лишних быть не должно.
fn same_styles(expected: &Document, actual: &Document) -> bool {
    let is_mark = |id: &str| {
        let kinds = [ro_writer::NoteKind::Footnote, ro_writer::NoteKind::Endnote];
        kinds.into_iter().any(|kind| kind.mark_style().0 == id)
    };
    let mut wanted = expected.styles.iter();
    let mut found = actual.styles.iter();
    wanted.all(|style| {
        let known = actual.style(&style.id);
        let first = expected.style(&style.id).unwrap_or(style);
        known.is_some_and(|known| super::styles::is_same(first, known))
    }) && found.all(|style| is_mark(&style.id) || expected.style(&style.id).is_some())
}

/// Номера и места записей раздаются заново. Примечание без текста стоит у
/// абзаца, его точное место не важно.
fn same_comments(a: &Document, b: &Document) -> bool {
    let plain = |document: &Document| {
        let places = crate::comments::marks::numbered(document);
        let all = document.comments.iter().map(|comment| {
            let remarks = comment.thread.remarks();
            let remarks = remarks.map(|remark| (remark.signature.clone(), remark.text.clone()));
            (
                comment.thread.is_resolved,
                places.get(&comment.thread.id()).copied(),
                remarks.collect::<Vec<_>>(),
            )
        });
        all.collect::<Vec<_>>()
    };
    plain(a) == plain(b)
}

/// Порядок записей в файле не важен: номера даёт порядок знаков.
fn notes(document: &Document) -> Vec<(ro_writer::NoteKind, &str, &str, Option<&str>)> {
    let notes = document.notes.iter();
    let mut output: Vec<_> = notes
        .map(|note| {
            (
                note.kind,
                note.id.as_str(),
                note.text.as_str(),
                note.citation.as_deref(),
            )
        })
        .collect();
    output.sort_unstable();
    output
}

/// Таблица без связи с исходным файлом: в записанном у рядов новые номера.
fn plain(table: &Table) -> Table {
    Table {
        row_lines: table
            .row_lines
            .iter()
            .map(|line| ro_writer::TableLine {
                is_heading: line.is_heading,
                ..Default::default()
            })
            .collect(),
        column_lines: Vec::new(),
        origin: None,
        // Удаление строк или столбцов может убрать последнее исключение.
        border_overrides: false,
        // Линии ячеек привязаны к номерам рядов файла, полный набор прямых
        // границ сверяется отдельно.
        edges: Default::default(),
        // Возможность удаления зависит от обёртки вокруг, а не от содержимого.
        protected_removal: false,
        // Номера абзацев в записанном файле другие.
        ranges: Vec::new(),
        ..table.clone()
    }
}

fn data(object: &InlineObject) -> Option<&ChartSource> {
    object.chart.as_ref()?.source.as_deref()
}

fn same(a: &Paragraph, b: &Paragraph) -> bool {
    let list = |p: &Paragraph| p.list.as_ref().map(|mark| (mark.list.clone(), mark.level));
    a.place == b.place
        && a.style == b.style
        && a.format == b.format
        && unnumbered(a.mark.as_ref()) == unnumbered(b.mark.as_ref())
        && list(a) == list(b)
        && a.text() == b.text()
        && shape(&a.content) == shape(&b.content)
        && a.content
            .objects()
            .iter()
            .zip(b.content.objects())
            .all(|(a, b)| {
                a.kind == b.kind
                    && match (a.size, b.size) {
                        (Some((w, h)), Some((x, y))) => {
                            (w - x).abs() < 0.001 && (h - y).abs() < 0.001
                        }
                        (None, None) => true,
                        _ => false,
                    }
                    && a.label == b.label
                    && a.image_wrap == b.image_wrap
                    && a.look == b.look
                    // У правленой диаграммы новое имя части, у фигуры его нет.
                    && (matches!(a.kind, ObjectKind::Chart | ObjectKind::Shape)
                        || a.resource == b.resource)
                    && super::shapes::is_same(a.shape.as_deref(), b.shape.as_deref())
                    && data(a) == data(b)
                    && a.equation == b.equation
                    && a.number == b.number
                    && a.field == b.field
            })
}

/// Исправление без номеров: при записи их раздают заново.
fn unnumbered(mark: Option<&RevisionMark>) -> Option<RevisionMark> {
    mark.map(|mark| RevisionMark {
        id: String::new(),
        beneath: unnumbered(mark.beneath.as_deref()).map(Box::new),
        ..mark.clone()
    })
}

/// Участки текста с оформлением. Номера ссылок и исправлений при записи
/// меняются, оформление неделимых объектов задаёт их содержимое.
fn shape(content: &Fragment) -> Vec<(usize, TextFormat)> {
    let mut output: Vec<(usize, TextFormat)> = Vec::new();
    let mut at = 0;
    for run in content.runs() {
        let objects = content.text()[at..at + run.len].matches(OBJECT).count();
        at += run.len;
        let mut format = run.format.clone();
        format.revision = unnumbered(format.revision.as_ref());
        if let Some(link) = &mut format.link {
            link.origin = None;
        }
        // Границы обсуждений и закладок сверяются отдельно.
        format.comments.clear();
        format.bookmarks.clear();
        format.control = None;
        let len = run.len - objects * OBJECT.len_utf8();
        match output.last_mut() {
            _ if len == 0 => {}
            Some((known, last)) if *last == format => *known += len,
            _ => output.push((len, format)),
        }
    }
    output
}
