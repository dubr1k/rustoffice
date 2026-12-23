//! Колонтитулы для агентов. Адрес `footer` — колонтитул первого раздела,
//! `p5/footer` — раздела с абзацем p5, `footer/p2` — абзац внутри.

use ro_i18n::{Language, Phrase};
use ro_writer::WriterTransaction;
use ro_writer::{Band, BandPlace, Document, Operation, PageNumber, ParagraphId, Selection};

use super::message;
use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{Change, CommandError, Edit, Item};

/// Имена по порядку колонтитулов в разделе.
const NAMES: [&str; Band::COUNT] = [
    "header",
    "footer",
    "first_header",
    "first_footer",
    "even_header",
    "even_footer",
];

/// Номер колонтитула по имени.
pub(super) fn index(name: &str) -> Option<usize> {
    NAMES.iter().position(|known| *known == name)
}

struct Address<'a> {
    /// Адрес самого колонтитула.
    band: &'a str,
    end: Option<ParagraphId>,
    index: usize,
    inner: Option<&'a str>,
}

/// Разбирает адрес колонтитула. `None` — адрес чего-то другого.
fn parse<'a>(document: &Document, at: &'a str) -> Option<Address<'a>> {
    let mut rest = at;
    let first = document.paragraphs().first()?.id;
    let mut paragraph = first;
    if let Some((start, tail)) = at.split_once('/')
        && let Some(id) = ParagraphId::parse(start)
    {
        document.paragraph(id).ok()?;
        (paragraph, rest) = (id, tail);
    }
    let (name, inner) = match rest.split_once('/') {
        Some((name, inner)) => (name, Some(inner)),
        None => (rest, None),
    };
    let tail = inner.map_or(0, |inner| inner.len() + 1);
    Some(Address {
        band: &at[..at.len() - tail],
        end: document.section_end(paragraph),
        index: index(name)?,
        inner,
    })
}

/// Колонтитул отдельным документом.
fn inside(document: &Document, address: &Address<'_>) -> Option<Document> {
    let (_, band) = document.band(address.end, address.index)?;
    let page = document.section(address.end).page;
    (!band.is_protected).then(|| document.band_document(band, page))
}

pub(super) fn select(
    document: &Document,
    at: &str,
    language: Language,
    sink: &mut dyn FnMut(Item) -> bool,
) -> Option<Result<(), CommandError>> {
    let address = parse(document, at)?;
    let Some(content) = inside(document, &address) else {
        return Some(Err(CommandError::unknown_address(at)));
    };
    let mut send = |mut item: Item| {
        item.at = format!("{}/{}", address.band, item.at);
        sink(item)
    };
    Some(match address.inner {
        Some(inner) => content.select(inner, language, &mut send),
        None => {
            content.visit(language, &mut send);
            Ok(())
        }
    })
}

/// Свои колонтитулы разделов для сводки.
pub(super) fn describe(document: &Document) -> Vec<Item> {
    let mut output = Vec::new();
    let mut paragraphs = document.paragraphs().iter();
    for (number, (end, section)) in document.sections().enumerate() {
        let Some(first) = paragraphs.next().map(|paragraph| paragraph.id) else {
            break;
        };
        if end.is_some_and(|end| end != first) {
            let _ = paragraphs.by_ref().find(|p| Some(p.id) == end);
        }
        for (band, name) in section.bands.iter().zip(NAMES) {
            let Some(band) = band else { continue };
            let at = match number {
                0 => name.to_owned(),
                _ => format!("{first}/{name}"),
            };
            let text = band.text();
            let locked = band.is_protected.then_some(true);
            let rich = (!band.is_protected && !band.is_plain()).then_some(true);
            let item = Item::new(at, "band", text).with("band", name);
            output.push(item.maybe("read_only", locked).maybe("rich", rich));
        }
    }
    output
}

pub(super) fn covers(document: &Document, scope: &str, edit: &Edit) -> Option<bool> {
    let known = parse(document, scope);
    let Edit::EditBand { at, edits } = edit else {
        // Обычная правка до колонтитула не достаёт.
        return known.map(|_| false);
    };
    let (Some(scope), Some(target)) = (known, parse(document, at)) else {
        return Some(false);
    };
    let place = |address: &Address<'_>| document.band_place(address.end, address.index);
    if place(&scope) != place(&target) || target.inner.is_some() {
        return Some(false);
    }
    let Some(inner) = scope.inner else {
        return Some(true);
    };
    let content = inside(document, &target);
    Some(content.is_some_and(|content| edits.iter().all(|edit| content.covers(inner, edit))))
}

/// Адрес выделения внутри открытого колонтитула.
pub(super) fn prefix(document: &Document) -> Option<String> {
    let BandPlace { end, index } = document.open_band()?;
    let whole = document.whole();
    // Раздел называет любой его абзац, последний известен сразу.
    let owner = end.or_else(|| whole.paragraphs().last().map(|p| p.id));
    Some(format!("{}/{}/", owner?, NAMES.get(index)?))
}

pub(super) fn edit(
    scratch: &mut Scratch<Document>,
    at: &str,
    edits: &[Edit],
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let unknown = || CommandError::unknown_address(at);
    let model = scratch.model();
    let address = parse(model, at).filter(|address| address.inner.is_none());
    let address = address.ok_or_else(unknown)?;
    let place = model.band_place(address.end, address.index);
    let title = Phrase::new("Правка колонтитула", "Header or footer edit");
    let open = |place| WriterTransaction::single(title, Operation::Open(place));
    let selection = scratch.selection.take();
    scratch.commit(open(Some(place)))?;
    let mut changes = Vec::new();
    for (index, edit) in edits.iter().enumerate() {
        if matches!(edit, Edit::EditBand { .. }) {
            return Err(CommandError::invalid(&Phrase::new(
                "edit_band нельзя вложить в edit_band",
                "edit_band cannot be nested",
            )));
        }
        let done = Document::edit(scratch, edit, language);
        for change in done.map_err(|error| error.in_edit(index))? {
            changes.push(Change {
                at: format!("{at}/{}", change.at),
                ..change
            });
        }
    }
    scratch.commit(open(None))?;
    // Выделение внутри колонтитула к тексту не относится.
    scratch.selection = selection;
    Ok(changes)
}

pub(super) fn number(
    scratch: &mut Scratch<Document>,
    id: ParagraphId,
    is_total: bool,
) -> Result<Vec<Change>, CommandError> {
    let number = match is_total {
        true => PageNumber::Pages,
        false => PageNumber::Page,
    };
    super::writer::change(scratch, id, |document| {
        let paragraph = document.paragraph(id).map_err(|e| message(&e))?;
        let end = paragraph.len();
        let edit = document.insert_number(&Selection::within(id, end..end), number);
        edit.map_err(|e| message(&e))
    })
}
