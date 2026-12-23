//! Выделение окна в адресах общего слоя команд.

use ro_documents::OpenDocument;

use crate::Edit;
use crate::surface::{Surface, with_model};

/// Адреса выделенных объектов. Без выделения это место курсора: абзац,
/// строка, ячейка, слайд или страница.
pub fn selected(document: &OpenDocument) -> Vec<String> {
    if let OpenDocument::Writer(opened) = document {
        // Выделение относится к тому, что открыто: к тексту или колонтитулу.
        return opened.session.model().selected(opened.session.selection());
    }
    with_model!(document, opened, model => model.selected(opened.session.selection()))
}

/// Выделяет объект по адресу. `false` — такого объекта в документе уже нет.
pub fn go_to(document: &mut OpenDocument, at: &str) -> bool {
    macro_rules! select {
        ($opened:expr) => {{
            let place = $opened.session.model().place(at);
            let is_known = place.is_some();
            if let Some(place) = place {
                $opened.session.select(place);
            }
            is_known
        }};
    }
    match document {
        OpenDocument::Writer(opened) => {
            // Адреса относятся к тексту документа, а не к открытому колонтитулу.
            ro_writer::close_band(&mut opened.session);
            select!(opened)
        }
        OpenDocument::Sheets(opened) => select!(opened),
        OpenDocument::Slides(opened) => select!(opened),
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => select!(opened),
        OpenDocument::Pdf(opened) => select!(opened),
    }
}

/// Меняет ли предложение помощника только объекты внутри этих адресов.
/// Для таблиц скрытая часть выделения тоже исключена. Операция без
/// проверяемой цели считается выходящей за пределы выделения.
pub fn is_within(document: &OpenDocument, edit: &Edit, scope: &[String]) -> bool {
    with_model!(document, model => scope.iter().any(|at| model.covers(at, edit)))
}
