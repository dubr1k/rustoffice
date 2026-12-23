//! Сведения о файле PDF. Они записаны дважды: в словаре `Info` и в пакете XMP,
//! на который ссылается каталог.

mod date;
mod write;
mod xmp;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{Dict, ObjectIdentifier, Stream, String as Text};
use ro_codecs::Limits;
use ro_codecs::xml::XmlTree;
use ro_pdf::properties::{Properties, Property};

use crate::read::field_text;
use crate::syntax::{Trailer, reference};

pub(crate) use date::iso;
pub(crate) use write::write;
use xmp::{DUBLIN, Form, MEDIA, PDF, Place, XMP};

/// Место свойства в словаре и в пакете.
const TEXTS: [(Property, &str, Place); 4] = [
    (
        Property::Title,
        "Title",
        Place(DUBLIN, "title", Form::Languages),
    ),
    (
        Property::Subject,
        "Subject",
        Place(DUBLIN, "description", Form::Languages),
    ),
    (
        Property::Author,
        "Author",
        Place(DUBLIN, "creator", Form::List),
    ),
    (
        Property::Keywords,
        "Keywords",
        Place(PDF, "Keywords", Form::Text),
    ),
];
const TECHNICAL: [(&str, Place); 2] = [
    ("Creator", Place(XMP, "CreatorTool", Form::Text)),
    ("Producer", Place(PDF, "Producer", Form::Text)),
];
const CREATED: (&str, Place) = ("CreationDate", Place(XMP, "CreateDate", Form::Text));
const MODIFIED: (&str, Place) = ("ModDate", Place(XMP, "ModifyDate", Form::Text));
/// Номера документа и история правки в пакете XMP.
const HISTORY: &str = "xmpMM";

/// Отметка о стандарте PDF/A: номер части и уровень.
const ARCHIVAL: &str = "http://www.aiim.org/pdfa/ns/id/";

/// Каким PDF/A файл себя объявляет, например `2B`.
pub(crate) fn archival(root: &Dict<'_>) -> Option<String> {
    let tree = packet(root)?;
    let part = xmp::get(&tree, Place(ARCHIVAL, "part", Form::Text))?;
    let level = xmp::get(&tree, Place(ARCHIVAL, "conformance", Form::Text));
    let name = part + &level.unwrap_or_default();
    let is_plain = name.len() <= 4 && name.chars().all(|one| one.is_ascii_alphanumeric());
    is_plain.then_some(name)
}

/// Повреждённые сведения не мешают открыть файл: они просто не показываются.
pub(crate) fn read(pdf: &Pdf, root: &Dict<'_>, trailer: Option<&Trailer>) -> Properties {
    let info = trailer.and_then(|trailer| info(pdf, trailer));
    let packet = packet(root);
    let own = |key: &str| {
        let value = info.as_ref()?.get::<Text<'_>>(key)?;
        let value = field_text(value.as_bytes()).trim().to_owned();
        (!value.is_empty()).then_some(value)
    };
    let shared = |place: Place| packet.as_ref().and_then(|tree| xmp::get(tree, place));
    let mut output = Properties::default();
    for (property, key, place) in TEXTS {
        let value = own(key).or_else(|| shared(place));
        output.set(property, &value.unwrap_or_default());
    }
    let date = |(key, place)| {
        let known = own(key).map(|text| date::iso(&text));
        known.or_else(|| shared(place)).unwrap_or_default()
    };
    output.created = date(CREATED);
    output.modified = date(MODIFIED);
    for (key, place) in TECHNICAL {
        if let Some(value) = own(key).or_else(|| shared(place)) {
            output.technical.push((key.to_owned(), value));
        }
    }
    if let Some(tree) = &packet
        && xmp::has(tree, MEDIA)
    {
        let id = xmp::get(tree, Place(MEDIA, "DocumentID", Form::Text));
        let value = id.unwrap_or_else(|| "…".to_owned());
        output.technical.push((HISTORY.to_owned(), value));
    }
    for key in info.iter().flat_map(Dict::keys) {
        let key = key.as_str();
        if !is_known(key)
            && let Some(value) = own(key)
        {
            output.custom.push((key.to_owned(), value));
        }
    }
    output.custom.sort();
    output
}

fn is_known(key: &str) -> bool {
    TEXTS.iter().any(|(_, known, _)| *known == key)
        || TECHNICAL.iter().any(|(known, _)| *known == key)
        || [CREATED.0, MODIFIED.0].contains(&key)
}

fn info<'a>(pdf: &'a Pdf, trailer: &Trailer) -> Option<Dict<'a>> {
    let (number, generation) = reference(trailer.entries.get("Info")?)?;
    let id = ObjectIdentifier::new(number, generation);
    pdf.xref().get::<Dict<'_>>(id)
}

fn packet(root: &Dict<'_>) -> Option<XmlTree> {
    let stream = root.get::<Stream<'_>>("Metadata")?;
    let data = stream.decoded().ok()?;
    XmlTree::parse("XMP", &data, &Limits::default()).ok()
}
