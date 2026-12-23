//! Сравнение записанного файла с документом в памяти.

use std::collections::{BTreeMap, HashSet};

use ro_pdf::{
    Annotation, AnnotationKind, Body, Bookmark, Document, FieldId, LinkTarget, Page, Rect,
};

use crate::PdfError;

pub(crate) fn verify(expected: &Document, actual: &Document) -> Result<(), PdfError> {
    let pages = expected.pages.iter().zip(&actual.pages);
    let different = pages
        .enumerate()
        .find(|(_, (a, b))| !same(a, b))
        .map(|(index, _)| index)
        .or((expected.pages.len() != actual.pages.len()).then_some(expected.pages.len()));
    match different {
        Some(page) => Err(PdfError::Verification { page }),
        None if !same_bookmarks(expected, actual) => Err(PdfError::Bookmarks),
        None if !same_fields(expected, actual) => Err(PdfError::Fields),
        None if expected.properties != actual.properties => Err(PdfError::Properties),
        None => Ok(()),
    }
}

/// После удаления отмеченного страницы без отметок, закладки, поля и сведения
/// остаются прежними. Сами отмеченные страницы проверены при удалении.
pub(crate) fn verify_rest(before: &Document, after: &Document) -> Result<(), PdfError> {
    let is_marked = |page: &Page| {
        let mut marks = page.annotations.iter();
        marks.any(|mark| mark.kind == AnnotationKind::Redaction)
    };
    let mut pages = before.pages.iter().zip(&after.pages);
    let different = pages.position(|(a, b)| match is_marked(a) {
        true => is_marked(b),
        false => !same(a, b),
    });
    match different.or((before.pages.len() != after.pages.len()).then_some(before.pages.len())) {
        Some(page) => Err(PdfError::Verification { page }),
        None if !same_bookmarks(before, after) => Err(PdfError::Bookmarks),
        None if !same_fields(before, after) => Err(PdfError::Fields),
        None if before.properties != after.properties => Err(PdfError::Properties),
        None => Ok(()),
    }
}

/// Значения полей, которые остались на страницах. Номера после удаления
/// страниц другие, поэтому поля сверяются по порядку и имени.
fn same_fields(expected: &Document, actual: &Document) -> bool {
    let placed = |document: &Document| -> HashSet<FieldId> {
        let widgets = document.pages.iter().flat_map(|page| &page.widgets);
        widgets.map(|widget| widget.field).collect()
    };
    let (known, found) = (placed(expected), placed(actual));
    let left = expected.fields.iter().filter(|one| known.contains(&one.id));
    let right = actual.fields.iter().filter(|one| found.contains(&one.id));
    left.map(|field| (&field.name, &field.value))
        .eq(right.map(|field| (&field.name, &field.value)))
}

/// Закладки стоят в том же порядке и ведут на те же страницы.
fn same_bookmarks(expected: &Document, actual: &Document) -> bool {
    let aim = |document: &Document, bookmark: &Bookmark| match &bookmark.target {
        Some(LinkTarget::Place(place)) => document.locate(place).map(|(page, _)| page),
        _ => None,
    };
    let web = |bookmark: &Bookmark| match &bookmark.target {
        Some(LinkTarget::Web(address)) => Some(address.clone()),
        _ => None,
    };
    let mut pairs = expected.bookmarks.iter().zip(actual.bookmarks.iter());
    expected.bookmarks.len() == actual.bookmarks.len()
        && pairs.all(|(a, b)| {
            a.title == b.title
                && a.level == b.level
                && web(a) == web(b)
                && aim(expected, a) == aim(actual, b)
        })
}

fn same(a: &Page, b: &Page) -> bool {
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    a.rotation == b.rotation
        && close(a.width, b.width)
        && close(a.height, b.height)
        && a.annotations.len() == b.annotations.len()
        && a.annotations
            .iter()
            .all(|known| b.annotations.iter().any(|other| same_mark(known, other)))
        && has_text(a, b)
        && has_words(a, b)
}

/// Прежний текст на месте. После поворота строки собираются в других
/// координатах и могут идти в другом порядке, поэтому тогда сверяется набор
/// символов.
fn has_text(expected: &Page, actual: &Page) -> bool {
    if expected.has_content_edits() {
        return has_changed_text(expected, actual);
    }
    let mut pairs = expected.text.iter().zip(&actual.text);
    if actual.text.len() >= expected.text.len() && pairs.all(|(a, b)| a.text == b.text) {
        return true;
    }
    let known = symbols(actual);
    expected.turns != 0
        && symbols(expected)
            .iter()
            .all(|(symbol, count)| known.get(symbol).is_some_and(|known| known >= count))
}

fn symbols(page: &Page) -> BTreeMap<char, usize> {
    let mut output = BTreeMap::new();
    let parts = page.text.iter().flat_map(|part| part.text.chars());
    for symbol in parts.filter(|symbol| !symbol.is_whitespace()) {
        *output.entry(symbol).or_insert(0) += 1;
    }
    output
}

/// Правленая страница. Соседние строки могли слиться или разойтись, поэтому
/// сверяется набор символов: все новые на месте, удалённых нет.
fn has_changed_text(expected: &Page, actual: &Page) -> bool {
    let mut known = symbols(actual);
    for word in expected.ocr.iter().flat_map(|layer| &layer.words) {
        let symbols = word.text.chars();
        let symbols = symbols.filter(|one| !one.is_whitespace() && !one.is_control());
        for symbol in symbols {
            let count = known.entry(symbol).or_insert(0);
            *count = count.saturating_sub(1);
        }
    }
    known.retain(|_, count| *count > 0);
    let images = expected.shown_images().count();
    known == symbols(expected) && images == actual.images.len()
}

fn same_mark(a: &Annotation, b: &Annotation) -> bool {
    let is_same = match (&a.body, &b.body) {
        (Body::Text(a), Body::Text(b)) => (a.size - b.size).abs() < 0.05 && a.turns == b.turns,
        (Body::Text(_), _) => false,
        _ => true,
    };
    is_same
        && a.kind == b.kind
        && a.contents == b.contents
        && a.author == b.author
        && near(&a.rect, &b.rect)
}

fn near(a: &Rect, b: &Rect) -> bool {
    let pairs = [
        (a.x, b.x),
        (a.y, b.y),
        (a.width, b.width),
        (a.height, b.height),
    ];
    pairs.iter().all(|(a, b)| (a - b).abs() < 0.5)
}

/// Распознанные слова читаются на своих местах.
fn has_words(expected: &Page, actual: &Page) -> bool {
    let added = &actual.text[expected.text.len().min(actual.text.len())..];
    let words = expected.ocr.iter().flat_map(|layer| &layer.words);
    words
        .filter(|word| !word.text.trim().is_empty())
        .all(|word| {
            let mut lines = added.iter().filter(|line| line.rect.intersects(&word.rect));
            let clean: String = word
                .text
                .chars()
                .filter(|symbol| !symbol.is_control())
                .collect();
            lines.any(|line| line.text.contains(clean.trim()))
        })
}
