//! Номера страниц для полей Writer без открытого окна.

use ro_documents::{OpenDocument, zoned_stamp};
use ro_i18n::Language;
use ro_paper_view::Press;
use ro_view_kit::Kit;
use ro_writer::{Document, PageCounter, PageNumbers, Surroundings};
use ro_writer_view::WriterPages;

/// Сообщает документу имя файла, время и как посчитать его страницы. Без
/// этого поля с номерами страниц сохранили бы прежние значения.
pub fn surround(document: &mut OpenDocument, file: &str, language: Language, offset_minutes: i32) {
    let OpenDocument::Writer(opened) = document else {
        return;
    };
    let surroundings = Surroundings {
        language,
        file: file.to_owned(),
        now: zoned_stamp(offset_minutes),
        pages: Some(PageCounter(count)),
    };
    opened
        .session
        .brief(|document| document.surroundings = surroundings);
}

fn count(document: &Document) -> Option<PageNumbers> {
    let mut kit = Kit::new(document.surroundings.language);
    let mut pages = WriterPages::new(document);
    let mut press = Press::new();
    let done = press.prepare(crate::booklet::ROUGH, |ui| pages.arrange(ui, &mut kit));
    done.ok()?;
    Some(pages.numbers())
}
