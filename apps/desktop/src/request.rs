//! Просьбы панелей. Панель только рисует и сообщает о нажатии, а выполняет
//! просьбу само приложение после кадра.

use std::path::PathBuf;

use ro_pdf::{LinkTarget, OcrLayer};
use ro_shell::find::Match;
use ro_shell::{Action, Command, Jump, TabId};
use ro_slides::{ShapeId, SlideId};
use ro_storage::Draft;

use crate::assistant::Step;
use crate::library::LibraryEdit;
use crate::templates::Origin;

#[derive(Debug, Clone)]
pub enum Request {
    Command(Command),
    ReplacePicture(ro_writer::shapes::PictureFit),
    PdfImage(crate::clipboard::pdf::Task),
    /// Вкладка с ревизией, страница, номер рисунка в памяти.
    InsertStamp(ro_shell::Target, usize, u64),
    ProcessPdf(ro_export::PdfProcess, ro_export::PageChoice),
    RecognizePages,
    ReadPdf {
        spread: bool,
    },
    /// Правка из поля панели. Применяется раньше щелчков того же кадра.
    Commit(Action),
    Scrub(Action, ro_session::MergeKey),
    Activate(TabId),
    CloseTab(TabId),
    /// Перенести вкладку в другое окно, а без него — в новое.
    MoveTab(TabId, Option<egui::ViewportId>),
    Move(TabId, usize),
    Zoom(f32),
    FitPdf(ro_pdf_view::FitMode),
    PreviousPdfView,
    Magnifier,
    ComparePages,
    MarkdownMode(ro_markdown_view::Mode),
    LatexMode(ro_latex_view::Mode),
    WriterFit {
        width: bool,
    },
    FitCells,
    FormulaBar,
    ReadSlides,
    ReadPdfWindow,
    ToggleSlideNotes,
    ToggleSlideComments,
    /// Открыть или закрыть область анимации на правой панели.
    OpenMotion,
    Jump(Jump),
    WriterPage(ro_writer::Position),
    /// Показать место в файле проекта LaTeX.
    ShowPaper(usize, usize),
    /// Перейти от имени в этом месте LaTeX к тому, что оно называет.
    FollowName(usize),
    /// Показать место в файле, из которого собраны страницы.
    FollowPage(usize, usize),
    /// Выбрать фигуру, эффект которой нажали в списке.
    PickShape(SlideId, ShapeId),
    /// Открыть запись фигуры в проигрывателе.
    PlayTrack(SlideId, ShapeId),
    /// Начать произвольный показ с этим номером.
    StartShow(u32),
    /// Проиграть анимацию слайда в редакторе.
    PlaySlide(SlideId),
    /// Нарисовать путь движения для фигур.
    TraceRoute(SlideId, Vec<ShapeId>),
    /// Выделить страницы PDF подряд.
    ShowPages(std::ops::Range<usize>),
    /// Выбрать пометку из списка документа и показать её на странице.
    PickAnnotation(ro_session::DocumentId, usize, ro_pdf::AnnotationId),
    /// Перейти по ссылке или закладке PDF.
    GoTo(LinkTarget),
    /// Вернуться туда, откуда перешли.
    GoBack,
    /// Показать слайд, миниатюру которого нажали.
    ShowSlide(SlideId),
    /// Набрать новое название секции с этим номером.
    RenameSection(usize),
    CopySection(usize),
    Select(Match),
    Replace {
        places: Vec<Match>,
        needle: String,
        with: String,
    },
    /// Исправить слово с ошибкой в этих местах.
    Correct {
        places: Vec<Match>,
        word: String,
        with: String,
    },
    /// Не считать слово ошибкой до закрытия программы.
    SkipWord(String),
    /// Добавить слово в личный словарь.
    LearnWord(String),
    /// Удалить слово из личного словаря.
    ForgetWord(String),
    /// Открыть файл из списка недавних.
    OpenFile(PathBuf),
    Library(LibraryEdit),
    /// Новый документ по шаблону.
    Create(Origin),
    /// Изменить код VBA. Применяется раньше щелчков того же кадра.
    Code(crate::macros::CodeEdit),
    /// Запустить макрос документа.
    RunMacro(crate::macros::Launch),
    /// Разрешить макросам вкладки запускаться самим.
    AllowMacros(TabId),
    /// По ячейке щёлкнули дважды, и этого ждёт код книги.
    CellDoubled(TabId, ro_calc::CellKey),
    /// Спросить, удалить ли свой шаблон.
    DeleteTemplate(PathBuf),
    /// Спросить таблицу получателей рассылки.
    PickRecipients,
    /// Взять получателей с другого листа.
    ReadRecipients(ro_session::DocumentId, PathBuf, String),
    /// Собрать документы рассылки. `true` — в PDF.
    SendOut(std::sync::Arc<crate::mailing::Recipients>, bool),
    /// Подобрать число, при котором формула даёт нужный результат.
    SeekGoal(ro_sheets::Goal),
    /// Собрать лист с результатами всех сценариев.
    ReportScenarios(ro_calc::SheetId, Vec<ro_calc::CellKey>),
    /// Вычислить запрос или модель, изменить их описание.
    Analyze(Box<crate::inspector::cells::analysis::Task>),
    PreviewRange(Box<crate::inspector::cells::transform::Query>),
    ApplyRange(ro_shell::Target, Box<ro_sheets::SheetsTransaction>),
    /// Взять данные из другой книги или убрать связь с ней.
    UseBook(crate::linked_books::BookRequest),
    /// Прочитать таблицу в тексте с другой кодировкой или разделителем.
    Reread(ro_documents::TableOptions),
    Restore(Vec<String>),
    Discard(Draft),
    AcceptOcr(usize, OcrLayer),
    /// Остановить фоновую работу с этим номером в списке.
    Stop(usize),
    OpenLink(String),
    Assistant(Step),
    /// Решение о правках внешнего агента.
    Agent(crate::agents::Verdict),
    LaunchAgent(TabId, Box<ro_host::harness::Harness>),
    /// Вернуть фокус документу.
    FocusDocument,
}

impl From<Command> for Request {
    fn from(command: Command) -> Self {
        Self::Command(command)
    }
}

impl From<Action> for Request {
    fn from(action: Action) -> Self {
        Self::Command(Command::Edit(action))
    }
}
