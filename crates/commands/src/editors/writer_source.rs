//! Источники литературы DOCX для CLI и MCP. Адрес списка — `sources`, одного
//! источника — `source:Ива20`.

use ro_i18n::Phrase;
use ro_writer::{
    Authors, Document, Selection, Source, SourceEdit, SourceField, SourceKind, SourceStyle,
};

use super::message;
use super::writer::{part, single};
use super::writer_field::spread;
use crate::scratch::Scratch;
use crate::{Change, CitationStyle, CommandError, Item, SourceFields, SourceType};

const ALL: &str = "sources";
const ONE: &str = "source:";

const KINDS: [(SourceKind, SourceType, &str); 9] = [
    (SourceKind::Book, SourceType::Book, "book"),
    (SourceKind::Section, SourceType::Section, "section"),
    (SourceKind::Article, SourceType::Article, "article"),
    (SourceKind::Magazine, SourceType::Newspaper, "newspaper"),
    (SourceKind::Conference, SourceType::Conference, "conference"),
    (SourceKind::Report, SourceType::Report, "report"),
    (SourceKind::Site, SourceType::Site, "site"),
    (SourceKind::Page, SourceType::Page, "page"),
    (SourceKind::Other, SourceType::Other, "other"),
];

fn field_name(field: SourceField) -> &'static str {
    match field {
        SourceField::Title => "title",
        SourceField::Container => "published_in",
        SourceField::Year => "year",
        SourceField::City => "city",
        SourceField::Publisher => "publisher",
        SourceField::Volume => "volume",
        SourceField::Edition => "edition",
        SourceField::Doi => "doi",
        SourceField::Isbn => "isbn",
        SourceField::Issue => "issue",
        SourceField::Pages => "pages",
        SourceField::Url => "url",
        SourceField::Accessed => "accessed",
    }
}

/// Имя источника в адресе. `None` — это адрес не источника.
pub(super) fn tag(at: &str) -> Option<&str> {
    at.strip_prefix(ONE)
}

/// Источники по адресу. `None` — это адрес не источника.
pub(super) fn select<'a>(
    document: &'a Document,
    at: &str,
) -> Option<Result<Vec<&'a Source>, CommandError>> {
    if at == ALL {
        return Some(Ok(document.sources.items.iter().collect()));
    }
    let found = document.sources.find(tag(at)?);
    let found = found.ok_or_else(|| CommandError::unknown_address(at));
    Some(found.map(|source| vec![source]))
}

pub(super) fn describe(source: &Source) -> Item {
    let kind = KINDS.iter().find(|(kind, ..)| *kind == source.kind);
    let authors = source.authors.to_string();
    let mut item = Item::new(format!("{ONE}{}", source.tag), "source", source.caption())
        .maybe("source_kind", kind.map(|(_, _, name)| *name))
        .maybe("authors", (!authors.is_empty()).then_some(authors));
    for field in SourceField::ALL {
        let value = source.get(field);
        item = item.maybe(field_name(field), (!value.is_empty()).then_some(value));
    }
    item
}

fn apply(
    scratch: &mut Scratch<Document>,
    tag: &str,
    edit: &SourceEdit,
) -> Result<Vec<Change>, CommandError> {
    let caption = |document: &Document| {
        let known = document.sources.find(tag);
        known.map(Source::caption).unwrap_or_default()
    };
    let before = caption(scratch.model());
    let edit = scratch.model().edit_sources(edit);
    let mut changes = spread(scratch, edit.map_err(|error| message(&error))?)?;
    let own = Change {
        at: format!("{ONE}{tag}"),
        before,
        after: caption(scratch.model()),
        ..Change::default()
    };
    changes.insert(0, own);
    Ok(changes)
}

pub(super) fn set(
    scratch: &mut Scratch<Document>,
    fields: &SourceFields,
) -> Result<Vec<Change>, CommandError> {
    let known = scratch.model().sources.find(&fields.tag).cloned();
    let mut source = known.unwrap_or_else(|| Source {
        tag: fields.tag.trim().to_owned(),
        ..Source::default()
    });
    if let Some(wanted) = fields.kind {
        let kind = KINDS.iter().find(|(_, own, _)| *own == wanted);
        source.kind = kind.map_or(source.kind, |(kind, ..)| *kind);
    }
    if let Some(authors) = &fields.authors {
        source.authors = Authors::parse(authors);
    }
    let values = [
        (SourceField::Title, &fields.title),
        (SourceField::Container, &fields.published_in),
        (SourceField::Year, &fields.year),
        (SourceField::City, &fields.city),
        (SourceField::Publisher, &fields.publisher),
        (SourceField::Volume, &fields.volume),
        (SourceField::Edition, &fields.edition),
        (SourceField::Doi, &fields.doi),
        (SourceField::Isbn, &fields.isbn),
        (SourceField::Issue, &fields.issue),
        (SourceField::Pages, &fields.pages),
        (SourceField::Url, &fields.url),
        (SourceField::Accessed, &fields.accessed),
    ];
    for (field, value) in values {
        if let Some(value) = value {
            source.set(field, value);
        }
    }
    let tag = source.tag.clone();
    apply(scratch, &tag, &SourceEdit::Put(Box::new(source)))
}

pub(super) fn remove(
    scratch: &mut Scratch<Document>,
    tag: &str,
) -> Result<Vec<Change>, CommandError> {
    apply(scratch, tag, &SourceEdit::Remove(tag.to_owned()))
}

pub(super) fn cite(
    scratch: &mut Scratch<Document>,
    at: &str,
    find: Option<&str>,
    source: &str,
    pages: Option<&str>,
    note: Option<crate::CitationNote>,
) -> Result<Vec<Change>, CommandError> {
    let model = scratch.model();
    let id = single(model, at)?;
    let end = part(model, id, find)?.end;
    let name = tag(source).unwrap_or(source);
    let place = Selection::within(id, end..end);
    let pages = pages.unwrap_or_default();
    let edit = match note {
        None => model.insert_citation(&place, name, pages),
        Some(note) => {
            let kind = match note {
                crate::CitationNote::Footnote => ro_writer::NoteKind::Footnote,
                crate::CitationNote::Endnote => ro_writer::NoteKind::Endnote,
            };
            model.insert_citation_note(&place, kind, name, pages)
        }
    };
    spread(scratch, edit.map_err(|error| message(&error))?)
}

/// Ставит список литературы, меняет стиль ссылок или делает и то и другое.
pub(super) fn list(
    scratch: &mut Scratch<Document>,
    at: Option<&str>,
    style: Option<CitationStyle>,
    cited_only: Option<bool>,
) -> Result<Vec<Change>, CommandError> {
    if at.is_none() && style.is_none() && cited_only.is_none() {
        return Err(CommandError::invalid(&Phrase::new(
            "укажите at или style",
            "set at or style",
        )));
    }
    let mut changes = Vec::new();
    if let Some(style) = style {
        let style = match style {
            CitationStyle::Gost => SourceStyle::Gost,
            CitationStyle::Apa => SourceStyle::Apa,
        };
        let edit = scratch.model().edit_sources(&SourceEdit::Style(style));
        changes = spread(scratch, edit.map_err(|error| message(&error))?)?;
    }
    if let Some(on) = cited_only {
        let edit = scratch.model().edit_sources(&SourceEdit::CitedOnly(on));
        changes.extend(spread(scratch, edit.map_err(|error| message(&error))?)?);
    }
    if let Some(at) = at {
        let model = scratch.model();
        let place = Selection::within(single(model, at)?, 0..0);
        let edit = model.insert_bibliography(&place);
        changes.extend(spread(scratch, edit.map_err(|error| message(&error))?)?);
    }
    Ok(changes)
}
