//! Действия над документом. Одна команда окна получает смысл в редакторе
//! активной вкладки: «Полужирный» меняет символы, ячейки или разметку.

mod cells;
mod chart;
mod clip;
mod figure;
mod latex;
mod lines;
mod markdown;
mod pdf;
mod sheet_protection;
mod sheets;
mod slides;
mod writer;

use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_pdf::AnnotationKind;
use ro_slides::{Frame, SlideId};
use ro_writer::EquationPlace;

pub use cells::{CellAction, RuleAction, ScenarioAction, ValidationAction};
pub use chart::ChartAction;
pub use clip::{Clip, copy_selection, paste_clip, paste_excerpt};
pub use figure::FigureAction;
pub use lines::LineAction;
pub use pdf::{
    BookmarkAction, ContentAction, PageAction, PenLine, insert_pages, insert_selected_pages,
    paste_pdf_text,
};
pub use sheet_protection::ProtectionAction;
pub use sheets::SheetAction;
pub use slides::{EffectChange, ShowAction, SlideAction};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ListKind {
    #[default]
    None,
    Bullets,
    Numbers,
}

/// Ряды ячеек листа.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Line {
    Rows,
    Columns,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Undo,
    Redo,
    SelectAll,
    Delete,
    Bold,
    Italic,
    Underline,
    Strike,
    /// Кегль в пунктах.
    Size(f64),
    Color([u8; 3]),
    /// Шрифт текста Writer.
    Font(String),
    Align(Align),
    Layout(ro_writer::LayoutEdit),
    PageRule(ro_writer::PageRule, bool),
    List(ListKind),
    /// Вид, уровень и нумерация списка Writer.
    Listing(ro_writer::ListEdit),
    /// Уровень заголовка, 0 — обычный текст.
    Heading(u8),
    /// Стиль абзаца по внутреннему имени.
    Style(Option<String>),
    /// Символьный стиль по внутреннему имени.
    TextStyle(Option<String>),
    /// Создание, правка и удаление стилей Writer.
    Styling(ro_writer::StyleEdit),
    NumberFormat(String),
    Background(Option<[u8; 3]>),
    /// Копирует активную ячейку на весь диапазон.
    Fill,
    /// Продолжает ряд из заполненных ячеек в начале выделения.
    Series(ro_sheets::SeriesKind),
    /// Вставляет столько строк или столбцов, сколько выделено, перед ними.
    Insert(Line),
    /// Удаляет выделенные строки или столбцы целиком.
    Remove(Line),
    /// Сортирует строки по столбцу активной ячейки.
    Sort {
        descending: bool,
    },
    FilterByCell,
    FilterBySelection,
    FilterByMonth,
    FilterByQuarter,
    FilterByYear,
    ClearFilter,
    Recalculate,
    /// Вставка и правка диаграммы.
    Chart(ChartAction),
    /// Вставка фигуры на лист и в документ, правка фигуры документа.
    Figure(FigureAction),
    SetFrame(Frame),
    ToggleHidden,
    ToggleTask,
    Annotate(AnnotationKind),
    /// Показывает область перехода, не открывая адрес.
    PickPdfLink(usize),
    PdfLink(ro_pdf::LinkEdit),
    NoteText(String),
    /// Цвет и кегль выбранной пометки PDF.
    MarkStyle(ro_pdf::MarkStyle),
    /// Значение поля формы PDF.
    FillField(ro_pdf::FieldId, Vec<String>),
    /// Проверенное слово распознанного текста: страница, слой и место в нём.
    OcrWord([usize; 3], String),
    /// Правка строк и изображений самой страницы PDF.
    Content(ContentAction),
    /// Новая рамка выбранной пометки, строки или изображения PDF. Шаги подряд
    /// отменяются вместе.
    PlaceMark {
        rect: ro_pdf::Rect,
        is_step: bool,
    },
    /// Линия, проведённая пером по странице PDF.
    Draw(PenLine),
    EraseInk(usize, ro_pdf::AnnotationId),
    /// Размер по линейке PDF. Число и единицы уже выбраны на панели.
    MarkDimension(usize, Box<ro_pdf::Dimension>),
    /// Принимает или отклоняет исправления выделения или то, что у курсора.
    ResolveRevision(bool),
    /// Принимает или отклоняет все исправления документа.
    ResolveAll(bool),
    /// Включает или выключает запись исправлений.
    ToggleTracking,
    /// Ограничивает правку документа Writer этим паролем или снимает
    /// ограничение.
    Protection(Option<ro_writer::ProtectionMode>, String),
    /// Выделяет следующее исправление, с `back` — предыдущее.
    NextRevision {
        back: bool,
    },
    /// Адрес ссылки для выделения. `None` убирает ссылку.
    Link(Option<String>),
    /// Открывает колонтитул раздела с курсором. `None` закрывает открытый.
    OpenBand(Option<usize>),
    /// Ставит в колонтитул номер страницы или их число.
    InsertNumber(ro_writer::PageNumber),
    /// Вставка, текст или удаление сноски.
    Note(ro_writer::NoteEdit),
    /// Закладка в тексте Writer.
    Mark(ro_writer::BookmarkEdit),
    /// Элементы управления Writer.
    Control(ro_writer::ControlEdit),
    /// Новый элемент управления с обычными настройками.
    NewControl(ro_writer::ControlSort),
    /// Поля документа Writer.
    Fields(ro_writer::FieldEdit),
    /// Обсуждения текста Writer.
    Comment(ro_writer::CommentEdit),
    /// Новая запись формулы. Место задано явно: к моменту правки выделение
    /// может уже уйти к другой.
    Equation(EquationPlace, String),
    /// Новая формула вместо выделения или у курсора.
    InsertEquation(String),
    /// Действие с листом книги.
    Sheet(SheetAction),
    /// Оформление и объединение ячеек книги.
    Cells(CellAction),
    Lines(LineAction),
    /// Действие, которое есть только у презентации.
    Slide(SlideAction),
    /// Действие со страницами PDF.
    Page(PageAction),
    /// Действие с закладками PDF.
    Bookmark(BookmarkAction),
    /// Новые сведения о файле.
    Describe(Box<ro_properties::Properties>),
    /// Удаляет скрытые данные выбранных видов.
    Clean(Vec<ro_inspection::Trace>),
}

impl From<BookmarkAction> for Action {
    fn from(action: BookmarkAction) -> Self {
        Self::Bookmark(action)
    }
}

impl From<PageAction> for Action {
    fn from(action: PageAction) -> Self {
        Self::Page(action)
    }
}

impl From<SlideAction> for Action {
    fn from(action: SlideAction) -> Self {
        Self::Slide(action)
    }
}

/// Свойства выделения для кнопок и инспектора.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextState {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub size: Option<f64>,
    pub color: Option<[u8; 3]>,
    /// Имя шрифта, если редактор его сообщает.
    pub font: Option<String>,
    pub align: Option<Align>,
    pub list: ListKind,
    pub heading: u8,
    /// Внутреннее имя стиля абзаца.
    pub style: Option<String>,
}

pub fn run(document: &mut OpenDocument, action: &Action, language: Language) -> Result<(), String> {
    run_grouped(document, action, language, None)
}

/// Шаги одного жеста форматирования отменяются вместе.
pub fn run_grouped(
    document: &mut OpenDocument,
    action: &Action,
    language: Language,
    gesture: Option<ro_session::MergeKey>,
) -> Result<(), String> {
    run_as(document, action, language, gesture, "")
}

/// Подпись задаётся окном явно. Не используем имя учётной записи ОС.
pub fn run_as(
    document: &mut OpenDocument,
    action: &Action,
    language: Language,
    gesture: Option<ro_session::MergeKey>,
    author: &str,
) -> Result<(), String> {
    let is_history = matches!(action, Action::Undo | Action::Redo);
    if let Some(reason) = document.read_only().filter(|_| is_history) {
        return Err(reason.get(language).to_owned());
    }
    match action {
        Action::Undo => {
            document.undo();
            return Ok(());
        }
        Action::Redo => {
            document.redo();
            return Ok(());
        }
        Action::Describe(_) | Action::Clean(_) => {
            if let Some(reason) = document.read_only() {
                return Err(reason.get(language).to_owned());
            }
            let done = match action {
                Action::Clean(traces) => ro_inspection::clean(document, traces, language),
                Action::Describe(properties) => {
                    ro_inspection::describe(document, (**properties).clone(), language)
                }
                _ => Ok(false),
            };
            return done.map(drop);
        }
        _ => {}
    }
    match document {
        OpenDocument::Writer(opened) => writer::run(&mut opened.session, action, language, gesture),
        OpenDocument::Sheets(opened) => sheets::run(&mut opened.session, action, language, gesture),
        OpenDocument::Slides(opened) => slides::run(&mut opened.session, action, language, gesture),
        OpenDocument::Markdown(opened) => markdown::run(&mut opened.session, action, language),
        OpenDocument::Latex(opened) => latex::run(&mut opened.session, action, language),
        OpenDocument::Pdf(opened) => pdf::run(opened, action, language, author),
    }
}

fn commit_step<M: ro_session::Model>(
    session: &mut ro_session::Session<M>,
    edit: ro_session::Transaction<M>,
    gesture: Option<ro_session::MergeKey>,
) -> Result<(), M::Error> {
    match gesture {
        Some(key) => session.commit_merging(edit, key),
        None => session.commit(edit),
    }
}

/// Имеет ли действие смысл для документа и текущего выделения.
pub fn is_available(document: &OpenDocument, action: &Action) -> bool {
    if document.read_only().is_some() {
        return false;
    }
    match action {
        Action::Undo => return document.undo_label().is_some(),
        Action::Redo => return document.redo_label().is_some(),
        _ => {}
    }
    match document {
        OpenDocument::Writer(opened) => writer::is_available(&opened.session, action),
        OpenDocument::Sheets(opened) => sheets::is_available(&opened.session, action),
        OpenDocument::Slides(opened) => slides::is_available(&opened.session, action),
        OpenDocument::Markdown(own)
            if matches!(own.session.model().syntax(), ro_markdown::Syntax::Code(_)) =>
        {
            matches!(action, Action::SelectAll | Action::Delete)
        }
        OpenDocument::Markdown(_) => markdown::is_available(action),
        OpenDocument::Latex(_) => latex::is_available(action),
        OpenDocument::Pdf(opened) => pdf::is_available(&opened.session, action),
    }
}

/// Что отсортирует команда, для сообщения в окне. Одна ячейка означает всю
/// область вокруг неё, поэтому пользователь видит адрес.
pub fn sort_summary(
    document: &OpenDocument,
    descending: bool,
    language: Language,
) -> Option<String> {
    match document {
        OpenDocument::Sheets(opened) => sheets::sort_summary(&opened.session, descending, language),
        _ => None,
    }
}

pub fn state(document: &OpenDocument) -> TextState {
    match document {
        OpenDocument::Writer(opened) => writer::state(&opened.session),
        OpenDocument::Sheets(opened) => sheets::state(&opened.session),
        OpenDocument::Slides(opened) => slides::state(&opened.session),
        OpenDocument::Markdown(own)
            if matches!(own.session.model().syntax(), ro_markdown::Syntax::Code(_)) =>
        {
            TextState::default()
        }
        OpenDocument::Markdown(opened) => markdown::state(&opened.session),
        OpenDocument::Latex(opened) => latex::state(&opened.session),
        OpenDocument::Pdf(_) => TextState::default(),
    }
}

/// Выделенный текст для буфера обмена. `None` — копировать нечего.
pub fn copy(document: &OpenDocument, language: Language) -> Option<String> {
    let text = match document {
        OpenDocument::Writer(opened) => {
            let session = &opened.session;
            session.model().selected_text(session.selection())
        }
        OpenDocument::Sheets(opened) => sheets::copy(&opened.session, language),
        OpenDocument::Slides(opened) => slides::copy(&opened.session),
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            let session = &opened.session;
            session.model().text()[session.selection().range()].to_owned()
        }
        OpenDocument::Pdf(opened) => pdf::copy(&opened.session),
    };
    (!text.is_empty()).then_some(text)
}

/// Место для изображения, выбранное до открытия файла.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PicturePlace {
    /// Страница PDF. Без области изображение встаёт в середину.
    Page(usize, Option<ro_pdf::Rect>),
    /// Вместо изображения PDF.
    Mark(usize, ro_pdf::AnnotationId),
    /// Вместо изображения самой страницы PDF.
    Content(usize, usize),
    Slide(SlideId),
    SlidePicture(SlideId, ro_slides::ShapeId, ro_slides::shapes::PictureFit),
    TextPicture(ro_writer::Selection, ro_writer::shapes::PictureFit),
    Paragraph(ro_writer::Position),
    Cell(ro_calc::CellKey),
}

/// Куда сейчас встало бы изображение.
pub fn picture_place(document: &OpenDocument) -> Option<PicturePlace> {
    match document {
        OpenDocument::Writer(opened) => {
            Some(PicturePlace::Paragraph(opened.session.selection().head))
        }
        OpenDocument::Pdf(opened) => {
            let selection = opened.session.selection();
            Some(PicturePlace::Page(selection.page, selection.region))
        }
        OpenDocument::Slides(opened) => {
            let slide = opened.session.selection().slide;
            let slide = opened.session.model().slide(slide).ok()?;
            Some(PicturePlace::Slide(slide.id))
        }
        OpenDocument::Sheets(opened) => Some(PicturePlace::Cell(opened.session.selection().key())),
        _ => None,
    }
}

/// Сохраняет точный объект до показа диалога выбора файла.
pub fn replaced_picture(document: &OpenDocument) -> Option<PicturePlace> {
    replacement_place(document, Default::default())
}

/// Выбранный рисунок доступен для копирования и при просмотре документа.
pub fn pdf_picture(session: &ro_pdf::PdfSession) -> Option<(PicturePlace, ro_pdf::Rect)> {
    let selection = session.selection();
    let page = session.model().pages.get(selection.page)?;
    if let Some(part @ ro_pdf::Part::Image(image)) = selection.part {
        let place = PicturePlace::Content(selection.page, image);
        return Some((place, page.part_rect(part)?));
    }
    let id = selection.annotation?;
    let mark = page.annotations.iter().find(|mark| mark.id == id)?;
    (mark.kind == AnnotationKind::Stamp)
        .then_some((PicturePlace::Mark(selection.page, id), mark.rect))
}

pub fn replacement_place(
    document: &OpenDocument,
    fit: ro_writer::shapes::PictureFit,
) -> Option<PicturePlace> {
    if document.read_only().is_some() {
        return None;
    }
    if let OpenDocument::Writer(opened) = document {
        let selection = opened.session.selection();
        return opened
            .session
            .model()
            .can_replace_picture(selection)
            .then_some(PicturePlace::TextPicture(*selection, fit));
    }
    if let OpenDocument::Slides(opened) = document {
        let selection = opened.session.selection();
        let id = selection.shape?;
        return (selection.others.is_empty()
            && opened
                .session
                .model()
                .can_replace_picture(selection.slide, id))
        .then_some(PicturePlace::SlidePicture(selection.slide, id, fit));
    }
    let OpenDocument::Pdf(opened) = document else {
        return None;
    };
    pdf_picture(&opened.session).map(|(place, _)| place)
}

/// Поворот и обрезка меняют пиксели и рамку одним шагом с проверкой записи.
pub fn change_pdf_picture(
    document: &mut OpenDocument,
    place: PicturePlace,
    picture: ro_pdf::Picture,
    area: Option<ro_pdf::Rect>,
    language: Language,
) -> Result<(), String> {
    if let Some(reason) = document.read_only() {
        return Err(reason.get(language).to_owned());
    }
    let OpenDocument::Pdf(opened) = document else {
        return Err(unsuitable(language));
    };
    match place {
        PicturePlace::Mark(page, id) => {
            pdf::replace_picture(&mut opened.session, page, id, picture, area, language)
        }
        PicturePlace::Content(page, image) => {
            pdf::swap_image(opened, (page, image), picture, area, language)
        }
        _ => Err(unsuitable(language)),
    }
}

/// Кладёт звук или видео на слайд.
pub fn insert_recording(
    document: &mut OpenDocument,
    slide: SlideId,
    recording: &ro_slides::Recording,
    name: &str,
    language: Language,
) -> Result<(), String> {
    match document {
        OpenDocument::Slides(opened) => {
            slides::insert_recording(&mut opened.session, slide, recording, name, language)
        }
        _ => Err(unsuitable(language)),
    }
}

/// Кладёт изображение в абзац, на лист, на страницу PDF или на слайд. `name` — имя файла.
pub fn insert_picture(
    document: &mut OpenDocument,
    place: PicturePlace,
    picture: ro_pdf::Picture,
    name: &str,
    author: &str,
    language: Language,
) -> Result<(), String> {
    if let Some(reason) = document.read_only() {
        use ro_i18n::Localize;
        return Err(reason.localize(language));
    }
    let pixels = ro_documents::stored_pixels(&picture);
    match (document, place) {
        (OpenDocument::Writer(opened), PicturePlace::TextPicture(selection, fit)) => {
            use ro_i18n::Localize;
            let edit =
                opened
                    .session
                    .model()
                    .replace_picture(&selection, picture.data, pixels, fit);
            edit.and_then(|edit| opened.session.commit(edit))
                .map_err(|e| e.localize(language))
        }
        (OpenDocument::Slides(opened), PicturePlace::SlidePicture(slide, id, fit)) => {
            use ro_i18n::Localize;
            let edit = opened
                .session
                .model()
                .replace_picture(slide, id, picture.data, pixels, fit);
            edit.and_then(|edit| opened.session.commit(edit))
                .map_err(|e| e.localize(language))
        }
        (OpenDocument::Writer(opened), PicturePlace::Paragraph(at)) => {
            use ro_i18n::Localize;
            let edit = opened
                .session
                .model()
                .insert_picture(
                    at,
                    picture.data,
                    (picture.width, picture.height),
                    picture.orientation,
                    name,
                )
                .map_err(|e| e.localize(language))?;
            opened
                .session
                .commit(edit)
                .map_err(|e| e.localize(language))
        }
        (OpenDocument::Sheets(opened), PicturePlace::Cell(key)) => {
            use ro_i18n::Localize;
            let size = (picture.width, picture.height);
            let book = opened.session.model();
            let edit = book.insert_picture(key, picture.data, size, picture.orientation, name);
            let done = edit.and_then(|edit| opened.session.commit(edit));
            done.map_err(|error| error.localize(language))
        }
        (OpenDocument::Pdf(opened), PicturePlace::Page(page, area)) => {
            pdf::insert_picture(&mut opened.session, page, area, picture, language, author)
        }
        (document @ OpenDocument::Pdf(_), PicturePlace::Mark(..) | PicturePlace::Content(..)) => {
            change_pdf_picture(document, place, picture, None, language)
        }
        (OpenDocument::Slides(opened), PicturePlace::Slide(slide)) => {
            slides::insert_picture(&mut opened.session, slide, picture, name, language)
        }
        _ => Err(unsuitable(language)),
    }
}

/// Вставляет текст вместо выделения. Для листа табуляция разделяет столбцы.
pub fn paste(document: &mut OpenDocument, text: &str, language: Language) -> Result<(), String> {
    if let Some(reason) = document.read_only() {
        return Err(reason.get(language).to_owned());
    }
    if text.is_empty() {
        return Ok(());
    }
    if let OpenDocument::Sheets(_) = document {
        return sheets::paste(document, text, language);
    }
    match document {
        OpenDocument::Pdf(_) => paste_pdf_text(document, None, text, language, ""),
        OpenDocument::Writer(opened) => writer::paste(&mut opened.session, text, language),
        OpenDocument::Slides(opened) => slides::paste(&mut opened.session, text, language),
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            markdown::paste(&mut opened.session, text, language)
        }
        _ => Err(unsuitable(language)),
    }
}

fn unsuitable(language: Language) -> String {
    let text = language.pick(
        "действие недоступно для этого выделения",
        "this action is not available for the selection",
    );
    text.to_owned()
}
