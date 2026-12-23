//! Данные из других книг. Файл каждый раз выбирает пользователь: сама программа
//! по путям из документа не ходит.

use std::path::Path;

use rfd::AsyncFileDialog;
use ro_calc::{Range, SheetId};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Localize, Phrase};
use ro_sheets::{SheetsTransaction, SourceBook, Workbook};
use ro_shell::load;

use crate::app::App;
use crate::jobs::{Report, wait};

/// Что сделать с выбранной книгой.
#[derive(Debug, Clone, PartialEq)]
pub enum BookRequest {
    /// Вставить диапазон. Пустой адрес — всё заполненное на первом листе.
    Import {
        from: String,
        is_linked: bool,
    },
    /// Обновить значения связи. `true` — дальше брать их из выбранного файла.
    Update {
        link: usize,
        relink: bool,
    },
    Break(usize),
}

const FOREIGN: Phrase = Phrase::new("выберите книгу Excel", "choose an Excel workbook");
const PLACE: Phrase = Phrase::new(
    "в выбранной книге нет такого диапазона",
    "the chosen workbook has no such range",
);

fn wanted(source: &Workbook, from: &str) -> Option<(SheetId, Range)> {
    let first = source.first_sheet()?;
    match from.trim() {
        "" => {
            let extent = source.book.sheet(first)?.extent();
            Some((first, Range::new(Default::default(), extent)))
        }
        from => source.parse_range(from, first),
    }
}

/// Готовит правку по выбранному файлу.
fn prepare(
    model: &Workbook,
    place: ro_calc::CellKey,
    request: &BookRequest,
    path: &Path,
    (options, language): (&ro_documents::OpenOptions, Language),
) -> Result<SheetsTransaction, String> {
    let loaded = load(path, options, language)?;
    let OpenDocument::Sheets(opened) = &loaded.document else {
        return Err(FOREIGN.get(language).to_owned());
    };
    // Связь Excel ведёт только в книгу, а значения можно взять из любой таблицы.
    let is_link = !matches!(
        request,
        BookRequest::Import {
            is_linked: false,
            ..
        }
    );
    if is_link && loaded.document.origin().is_some() {
        return Err(FOREIGN.get(language).to_owned());
    }
    let path = loaded.source.path.to_string_lossy();
    let source = SourceBook::new(&path, opened.session.model().clone());
    let edit = match request {
        BookRequest::Import { from, is_linked } => {
            let from = wanted(source.model(), from);
            let from = from.ok_or_else(|| PLACE.get(language).to_owned())?;
            model.import_cells(place, &source, from, *is_linked)
        }
        BookRequest::Update { link, relink } => model.update_link(*link, &source, *relink),
        BookRequest::Break(link) => model.break_link(*link),
    };
    edit.map_err(|error| error.localize(language))
}

impl App {
    pub(crate) fn use_book(&mut self, request: BookRequest) {
        let language = self.window.language;
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Sheets(opened) = &tab.document else {
            return;
        };
        let target = tab.target();
        let model = opened.session.model().clone();
        let place = opened.session.selection().range().start;
        let place = ro_calc::CellKey::new(opened.session.selection().sheet, place);
        if let BookRequest::Break(link) = request {
            let title = Phrase::new("Разрыв связи", "Breaking the link");
            self.jobs.start(title, None, move || {
                let edit = model.break_link(link);
                let edit = edit.map_err(|error| error.localize(language));
                Report::SheetEdit(target, edit.map(Box::new))
            });
            return;
        }
        let mut dialog = AsyncFileDialog::new()
            .set_title(language.pick("Книга с данными", "Workbook with the data"))
            .add_filter(
                DocumentKind::Sheets.name().get(language),
                &DocumentKind::Sheets.readable(),
            );
        let own = tab.source.as_ref().and_then(|source| source.path.parent());
        let mut folder = own.map(Path::to_owned);
        if let BookRequest::Update { link, .. } = &request
            && let Some(link) = model.book.links().get(*link)
        {
            // Путь из документа только подсказывает папку и имя.
            let known = Path::new(&link.location()).parent().map(Path::to_owned);
            folder = known.filter(|known| known.is_absolute()).or(folder);
            dialog = dialog.set_file_name(link.name());
        }
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        let picked = dialog.pick_file();
        let options = self.options();
        let title = Phrase::new("Чтение другой книги", "Reading another workbook");
        self.jobs.start(title, None, move || {
            let Some(file) = wait(picked) else {
                return Report::Picked(Vec::new());
            };
            let edit = prepare(&model, place, &request, file.path(), (&options, language));
            Report::SheetEdit(target, edit.map(Box::new))
        });
    }
}
