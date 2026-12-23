//! Скрытое содержимое файла, которым программа не управляет. О нём можно
//! только сообщить.

use ro_documents::OpenDocument;
use ro_i18n::Phrase;
use ro_opc::Package;
use ro_pdf::AnnotationKind;
use ro_sheets::SheetVisibility;

/// Одна находка. Число есть не у всех.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rest {
    pub name: Phrase,
    pub count: Option<usize>,
}

/// Что останется в файле после удаления скрытых данных.
pub fn rest(document: &OpenDocument) -> Vec<Rest> {
    let mut output = Vec::new();
    let mut add = |name: Phrase, count: usize| {
        if count > 0 {
            let count = Some(count);
            output.push(Rest { name, count });
        }
    };
    let traits = document.traits();
    add(
        Phrase::new("Внешние ссылки", "External links"),
        traits.external_targets.len(),
    );
    let package = match document {
        OpenDocument::Writer(opened) => Some(opened.file.package()),
        OpenDocument::Sheets(opened) => {
            let layouts = opened.session.model().layouts.iter();
            let deep = layouts.filter(|layout| layout.visibility == SheetVisibility::VeryHidden);
            add(
                Phrase::new(
                    "Листы, которые скрыла программа",
                    "Sheets hidden by a program",
                ),
                deep.count(),
            );
            Some(opened.file.package())
        }
        OpenDocument::Slides(opened) => Some(opened.file.package()),
        OpenDocument::Markdown(_) | OpenDocument::Latex(_) => None,
        OpenDocument::Pdf(opened) => {
            let pages = opened.session.model().pages.iter();
            let marks = pages.flat_map(|page| &page.annotations);
            let foreign = marks.filter(|one| one.kind == AnnotationKind::Other);
            add(
                Phrase::new("Пометки других программ", "Annotations of other programs"),
                foreign.count(),
            );
            None
        }
    };
    if let OpenDocument::Writer(opened) = document {
        add(
            Phrase::new("Исправления оформления", "Tracked formatting"),
            tracked_looks(opened.file.package()),
        );
    }
    if let Some(package) = package {
        let inside = |place: &str| {
            let names = package.part_names().map(str::to_ascii_lowercase);
            names
                .filter(|name| name.contains(place) && !name.ends_with(".rels"))
                .count()
        };
        add(
            Phrase::new("Внедрённые документы", "Embedded documents"),
            inside("/embeddings/"),
        );
        add(
            Phrase::new("Данные других программ", "Data of other programs"),
            package
                .part_names()
                .filter(|name| name.to_ascii_lowercase().starts_with("customxml/item"))
                .filter(|name| !name.to_ascii_lowercase().contains("props"))
                .count(),
        );
        add(
            Phrase::new("Настройки принтера", "Printer settings"),
            inside("/printersettings"),
        );
    }
    let is_there = |name: Phrase| Rest { name, count: None };
    if traits.has_macros {
        output.push(is_there(Phrase::new("Макросы", "Macros")));
    }
    if let OpenDocument::Writer(opened) = document
        && has_hidden_text(opened.file.package())
    {
        output.push(is_there(Phrase::new("Скрытый текст", "Hidden text")));
    }
    output
}

/// Записанные изменения оформления: текста в них нет, но есть автор.
fn tracked_looks(package: &Package) -> usize {
    const MARK: &[u8] = b"PrChange ";
    let texts = package
        .part_names()
        .filter(|name| name.starts_with("word/") && name.ends_with(".xml"));
    let parts = texts.filter_map(|name| package.part(name).ok());
    let counts = parts.map(|bytes| bytes.windows(MARK.len()).filter(|own| *own == MARK).count());
    counts.sum()
}

/// Текст со свойством «скрытый». Ищется в исходном файле по имени элемента:
/// модель такого оформления не хранит.
fn has_hidden_text(package: &Package) -> bool {
    const MARK: &[u8] = b":vanish";
    let texts = package.part_names().filter(|name| {
        let name = name.trim_start_matches("word/");
        let known = ["document", "header", "footer", "footnotes", "endnotes"];
        name.ends_with(".xml") && known.iter().any(|start| name.starts_with(start))
    });
    let mut parts = texts.filter_map(|name| package.part(name).ok());
    parts.any(|bytes| {
        let mut places = bytes.windows(MARK.len() + 1);
        places
            .any(|place| place.starts_with(MARK) && matches!(place[MARK.len()], b'/' | b' ' | b'>'))
    })
}
