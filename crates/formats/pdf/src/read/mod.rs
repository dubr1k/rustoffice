//! Страницы, текст и пометки.

pub(crate) mod annotations;
mod fields;
pub(crate) mod geometry;
mod links;
mod outline;
mod scale;
mod signatures;
mod string;
mod target;
pub(crate) mod text;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::Dict;
use hayro_interpret::hayro_syntax::page::Rotation;
use ro_codecs::CodecError;
use ro_i18n::Phrase;
use ro_pdf::{Document, Page, PageSource};

pub(crate) use annotations::{rgb as to_rgb, text_style};
pub(crate) use fields::{flag, name_text};
pub(crate) use string::decode as field_text;

use crate::PdfError;
use crate::syntax::Trailer;

const MAX_PAGES: usize = 20_000;

pub(crate) struct Opened {
    pub document: Document,
    pub signatures: Vec<ro_pdf::Signature>,
    pub notices: Vec<Phrase>,
}

pub(crate) fn read(pdf: &Pdf, data: &[u8], trailer: Option<&Trailer>) -> Result<Opened, PdfError> {
    let pages = pdf.pages();
    if pages.len() > MAX_PAGES {
        return Err(PdfError::Codec(CodecError::Limit {
            what: Phrase::new("число страниц", "number of pages"),
            limit: MAX_PAGES as u64,
        }));
    }
    let root = pdf
        .xref()
        .get::<Dict<'_>>(pdf.xref().root_id())
        .unwrap_or_default();
    let targets = target::Targets::new(pdf, root.clone());
    let form = root.get::<Dict<'_>>("AcroForm").unwrap_or_default();
    let fields = fields::read(pdf.xref(), &form);
    let mut next = 1;
    let mut output = Vec::with_capacity(pages.len());
    let reader = text::TextReader::default();
    let mut unknown_layer = false;
    for (index, page) in pages.iter().enumerate() {
        let (width, height) = page.render_dimensions();
        let content = reader.read(page);
        unknown_layer |= content.unknown_layer;
        let widgets = fields.widgets(page);
        output.push(Page {
            source: PageSource::File(index),
            drawing_scale: scale::read(page),
            turns: 0,
            width,
            height,
            rotation: match page.rotation() {
                Rotation::None => 0,
                Rotation::Horizontal => 90,
                Rotation::Flipped => 180,
                Rotation::FlippedHorizontal => 270,
            },
            text: content.text,
            images: content.images,
            angled_images: content.angled_images,
            annotations: annotations::read(page, &mut next),
            has_form_data: form.contains_key("XFA")
                || !widgets.is_empty()
                || fields::has_widget(page),
            links: links::read(page, &targets),
            widgets,
            ocr: content.ocr,
            ..Page::default()
        });
    }
    let outline = outline::read(pdf, &root, &targets);
    let properties = crate::properties::read(pdf, &root, trailer);
    let signatures = signatures::read(pdf.xref(), &form, data);
    let has_flag = form
        .get::<i32>("SigFlags")
        .is_some_and(|flags| flags & 1 != 0);
    let mut notices = fields.notices;
    if unknown_layer {
        notices.push(Phrase::new(
            "Невидимый текст без однозначной привязки слов RustOffice доступен только для чтения",
            "Invisible text without an unambiguous RustOffice word index is read-only",
        ));
    }
    let names = root.get::<Dict<'_>>("Names").unwrap_or_default();
    if names.contains_key("JavaScript") || root.contains_key("OpenAction") {
        notices.push(Phrase::new(
            "Сценарии и действия файла не выполняются",
            "Scripts and actions in the file are not run",
        ));
    }
    if crate::properties::archival(&root).is_some() {
        notices.push(Phrase::new(
            "Файл записан по стандарту PDF/A. После правки соответствие ему не проверяется",
            "The file follows the PDF/A standard. It is not checked again after editing",
        ));
    }
    if names.contains_key("EmbeddedFiles") {
        notices.push(Phrase::new(
            "Вложенные файлы сохраняются, но не открываются",
            "Embedded files are preserved but not opened",
        ));
    }
    if outline.is_broken {
        notices.push(Phrase::new(
            "Закладки файла повреждены: показаны не все, изменить их нельзя",
            "The bookmarks of the file are damaged: not all are shown and they cannot be changed",
        ));
    }
    Ok(Opened {
        document: Document {
            pages: output,
            bookmarks: outline.bookmarks.into(),
            has_broken_bookmarks: outline.is_broken,
            fields: fields.fields,
            properties,
            redacts: false,
            whiteout: false,
            is_signed: has_flag || !signatures.is_empty(),
            read_only: read_only(trailer),
            ..Document::default()
        },
        signatures,
        notices,
    })
}

/// Почему зашифрованный файл не меняется.
pub(crate) const ENCRYPTED: Phrase = Phrase::new("файл зашифрован", "the file is encrypted");

fn read_only(trailer: Option<&Trailer>) -> Option<Phrase> {
    match trailer {
        None => Some(Phrase::new(
            "таблица объектов повреждена, дописать правку нельзя",
            "the object table is damaged, edits cannot be appended",
        )),
        Some(trailer) if trailer.entries.get("Encrypt").is_some() => Some(ENCRYPTED),
        Some(_) => None,
    }
}
