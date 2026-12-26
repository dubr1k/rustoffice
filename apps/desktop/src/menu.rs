//! Контекстные меню документа и миниатюр слайдов.

use egui::Ui;
use ro_documents::OpenDocument;
use ro_i18n::{Language, tr};
use ro_sheets::charts::ChartKind;
use ro_sheets::{DateUnit, SeriesKind};
use ro_shell::actions::{
    BookmarkAction, CellAction, ChartAction, LineAction, PageAction, SlideAction,
};
use ro_shell::{Action, Command, Line};
use ro_slides::{HolderKind, LayoutId};
use ro_view_kit::{Icon, Kit, illustrated};
use ro_writer::{LayoutEdit, ListEdit, NoteEdit, NoteKind};

use crate::bar;
use crate::request::Request;
use crate::toolbar::arrangement;

/// Собирает доступные команды в группы с чертой между ними.
struct Menu<'a> {
    language: Language,
    document: &'a OpenDocument,
    is_first: bool,
}

impl<'a> Menu<'a> {
    fn new(language: Language, document: &'a OpenDocument) -> Self {
        Self {
            language,
            document,
            is_first: true,
        }
    }

    fn separate(&mut self, ui: &mut Ui) {
        if !std::mem::take(&mut self.is_first) {
            ui.separator();
        }
    }

    fn group(&mut self, ui: &mut Ui, commands: &[Command], output: &mut Vec<Request>) {
        let document = self.document;
        let is_available = |command: &&Command| command.is_available(Some(document));
        let shown: Vec<_> = commands.iter().filter(is_available).collect();
        if shown.is_empty() {
            return;
        }
        self.separate(ui);
        for command in shown {
            bar::item(ui, self.language, command, false, output);
        }
    }

    /// Вложенное меню расположения фигур.
    fn arrangement(&mut self, ui: &mut Ui, output: &mut Vec<Request>) {
        let language = self.language;
        let document = self.document;
        let groups = arrangement().map(|group| {
            let commands = group.into_iter().map(Command::from);
            let shown = commands.filter(|command| command.is_available(Some(document)));
            shown.collect::<Vec<Command>>()
        });
        if groups.iter().all(Vec::is_empty) {
            return;
        }
        self.separate(ui);
        ui.menu_button(language.pick("Расположение", "Arrange"), |ui| {
            let mut inner = Menu::new(language, document);
            for group in &groups {
                inner.group(ui, group, output);
            }
        });
    }
}

/// Подсказки к слову с ошибкой под курсором.
pub fn spelling(ui: &mut Ui, kit: &Kit, document: &OpenDocument, output: &mut Vec<Request>) {
    let (language, proof) = (kit.language, &kit.proof);
    if !proof.is_on {
        return;
    }
    let Some(mistake) = ro_shell::spelling::mistake_here(document, &proof.accepted()) else {
        return;
    };
    let word = mistake.word;
    if document.read_only().is_none() {
        let hints = proof.suggest(&word);
        for hint in hints.iter() {
            if ui.button(egui::RichText::new(hint).strong()).clicked() {
                output.push(Request::Correct {
                    places: vec![mistake.place.clone()],
                    word: word.clone(),
                    with: hint.clone(),
                });
                ui.close();
            }
        }
        if hints.is_empty() {
            ui.weak(language.pick("Подсказок нет", "No suggestions"));
        }
    }
    let skip = tr!(language, "Пропускать «{word}»", "Ignore “{word}”");
    if ui.button(skip).clicked() {
        output.push(Request::SkipWord(word.clone()));
        ui.close();
    }
    let learn = language.pick("Добавить в словарь", "Add to dictionary");
    if ui.button(learn).clicked() {
        output.push(Request::LearnWord(word));
        ui.close();
    }
    ui.separator();
}

/// Меню области документа.
pub fn document(
    ui: &mut Ui,
    language: Language,
    document: &OpenDocument,
    output: &mut Vec<Request>,
) {
    let mut menu = Menu::new(language, document);
    let clipboard = [
        Command::Cut,
        Command::Copy,
        Command::Paste,
        Command::PastePlain,
    ];
    menu.group(ui, &clipboard, output);
    if let OpenDocument::Pdf(opened) = document {
        use crate::clipboard::pdf::Task;
        let picture = ro_shell::actions::pdf_picture(&opened.session).is_some();
        let region = opened.session.selection().region.is_some();
        if picture || region {
            let mut item = |icon, name, task| {
                if ui.add(illustrated(icon, name)).clicked() {
                    output.push(Request::PdfImage(task));
                    ui.close();
                }
            };
            if region {
                item(
                    Icon::Copy,
                    language.pick("Копировать область как изображение", "Copy area as image"),
                    Task::Copy,
                );
            }
            item(
                Icon::Save,
                language.pick("Сохранить в PNG…", "Save as PNG…"),
                Task::Export,
            );
            if picture && document.read_only().is_none() {
                item(
                    Icon::TurnLeft,
                    language.pick("Повернуть изображение влево", "Rotate image left"),
                    Task::Rotate { clockwise: false },
                );
                item(
                    Icon::Turn,
                    language.pick("Повернуть изображение вправо", "Rotate image right"),
                    Task::Rotate { clockwise: true },
                );
                menu.group(
                    ui,
                    &[Command::ReplaceImage, Command::Edit(Action::Delete)],
                    output,
                );
                return;
            }
        }
    }
    let edit = |action: Action| Command::Edit(action);
    menu.group(
        ui,
        &[
            edit(Action::ResolveRevision(true)),
            edit(Action::ResolveRevision(false)),
            edit(Action::NextRevision { back: false }),
            edit(Action::Annotate(ro_pdf::AnnotationKind::Highlight)),
            edit(Action::Annotate(ro_pdf::AnnotationKind::Underline)),
            edit(Action::Annotate(ro_pdf::AnnotationKind::Strikeout)),
            edit(Action::Annotate(ro_pdf::AnnotationKind::Rectangle)),
            edit(Action::Annotate(ro_pdf::AnnotationKind::Note)),
            edit(Action::Annotate(ro_pdf::AnnotationKind::TextBox)),
            edit(Action::Annotate(ro_pdf::AnnotationKind::Redaction)),
            edit(Action::Bookmark(BookmarkAction::Add(None))),
            SlideAction::Duplicate.into(),
            SlideAction::TextBox.into(),
            Command::EditLink,
            edit(Action::Link(None)),
            Command::EditBookmark,
            Command::EditReference,
            Command::EditIndex,
            Command::EditSources,
            Command::EditMailing,
            Command::WordCount,
            Command::AddComment,
            Command::EditNote(Some(NoteKind::Footnote)),
            Command::EditNote(Some(NoteKind::Endnote)),
            Command::InsertEquation,
            Command::EditNote(None),
            edit(Action::Note(NoteEdit::Remove)),
            edit(Action::Listing(ListEdit::Restart(1))),
            edit(Action::Listing(ListEdit::Continue)),
            Command::InsertImage,
            Command::EditPage,
            Command::Redact,
            Command::ReplaceImage,
            Command::InsertRecording,
            Command::Recognize,
            Command::RecognizeAll,
            edit(Action::Fill),
            edit(Action::ToggleHidden),
        ],
        output,
    );
    menu.arrangement(ui, output);
    menu.group(
        ui,
        &[
            edit(Action::Insert(Line::Rows)),
            edit(Action::Insert(Line::Columns)),
            edit(Action::Remove(Line::Rows)),
            edit(Action::Remove(Line::Columns)),
            CellAction::Merge { discard: false }.into(),
            CellAction::Merge { discard: true }.into(),
            CellAction::Split.into(),
            edit(Action::Layout(LayoutEdit::MergeCells)),
            edit(Action::Layout(LayoutEdit::SplitCell)),
            edit(Action::Layout(LayoutEdit::TableBorders(true))),
            edit(Action::Layout(LayoutEdit::TableBorders(false))),
            edit(Action::Layout(LayoutEdit::HeadingRows(true))),
            edit(Action::Layout(LayoutEdit::HeadingRows(false))),
            edit(Action::Layout(LayoutEdit::RemoveTable)),
        ],
        output,
    );
    menu.group(
        ui,
        &[
            CellAction::AddTable.into(),
            CellAction::AddPivot.into(),
            CellAction::RefreshPivots.into(),
            edit(Action::Chart(ChartAction::Add(ChartKind::Column))),
            LineAction::Hide(Line::Rows).into(),
            LineAction::Hide(Line::Columns).into(),
            LineAction::Show(Line::Rows).into(),
            LineAction::Show(Line::Columns).into(),
            LineAction::Freeze.into(),
            LineAction::Unfreeze.into(),
        ],
        output,
    );
    let series = [
        SeriesKind::Auto,
        SeriesKind::Linear(None),
        SeriesKind::Growth(None),
        SeriesKind::Dates(DateUnit::Day, 1),
        SeriesKind::Dates(DateUnit::Weekday, 1),
        SeriesKind::Dates(DateUnit::Month, 1),
        SeriesKind::Dates(DateUnit::Year, 1),
    ];
    menu.group(ui, &series.map(|kind| edit(Action::Series(kind))), output);
    let sorting = [false, true].map(|descending| edit(Action::Sort { descending }));
    menu.group(ui, &sorting, output);
    menu.group(
        ui,
        &[
            edit(Action::FilterByCell),
            edit(Action::FilterBySelection),
            edit(Action::FilterByMonth),
            edit(Action::FilterByQuarter),
            edit(Action::FilterByYear),
            Command::FilterCalendar,
            Command::FilterRule,
            edit(Action::ClearFilter),
        ],
        output,
    );
    let ends = [edit(Action::SelectAll), edit(Action::Delete)];
    menu.group(ui, &ends, output);
    let history = [edit(Action::Undo), edit(Action::Redo)];
    menu.group(ui, &history, output);
}

/// Меню страницы PDF в левой панели. Правая кнопка уже выделила её.
pub fn page(ui: &mut Ui, language: Language, document: &OpenDocument, output: &mut Vec<Request>) {
    let mut menu = Menu::new(language, document);
    let groups: [&[Command]; 4] = [
        &[PageAction::Turn(1).into(), PageAction::Turn(3).into()],
        &[
            PageAction::Shift(-1).into(),
            PageAction::Shift(1).into(),
            PageAction::Reverse.into(),
        ],
        &[
            PageAction::AddBlank.into(),
            Command::InsertPages,
            Command::ExtractPages,
            Command::SplitPages,
        ],
        &[PageAction::Remove.into()],
    ];
    for group in groups {
        menu.group(ui, group, output);
    }
}

/// Меню заголовка секции в сортировщике.
pub fn section(
    ui: &mut Ui,
    language: Language,
    document: &OpenDocument,
    section: usize,
    output: &mut Vec<Request>,
) {
    let nonempty = matches!(document, OpenDocument::Slides(opened)
        if opened.session.model().section_range(section).is_some_and(|range| !range.is_empty()));
    let copy = illustrated(
        Icon::Copy,
        language.pick("Копировать секцию", "Copy section"),
    );
    if ui.add_enabled(nonempty, copy).clicked() {
        output.push(Request::CopySection(section));
        ui.close();
    }
    let known = Some(section);
    let choices = [
        (Command::RenameSection, Request::RenameSection(section)),
        (
            SlideAction::ShiftSection(None, -1).into(),
            Action::from(SlideAction::ShiftSection(known, -1)).into(),
        ),
        (
            SlideAction::ShiftSection(None, 1).into(),
            Action::from(SlideAction::ShiftSection(known, 1)).into(),
        ),
        (
            SlideAction::RemoveSection(None).into(),
            Action::from(SlideAction::RemoveSection(known)).into(),
        ),
    ];
    // Название команды общее с каталогом, а секция — та, что под указателем.
    for (command, request) in choices {
        let mut all = ro_shell::catalog().iter();
        let entry = all.find(|entry| entry.command == command);
        let is_enabled = match &request {
            Request::Command(command) => command.is_available(Some(document)),
            _ => document.read_only().is_none(),
        };
        let Some(entry) = entry else { continue };
        let button = illustrated(bar::symbol::command(&command), entry.title.get(language));
        if ui.add_enabled(is_enabled, button).clicked() {
            output.push(request);
            ui.close();
        }
    }
}

/// Меню миниатюры. Правая кнопка уже выбрала её слайд.
pub fn slide(ui: &mut Ui, language: Language, document: &OpenDocument, output: &mut Vec<Request>) {
    let mut menu = Menu::new(language, document);
    if let OpenDocument::Slides(opened) = document
        && opened.session.selection().slide.is_page()
    {
        let pages = [
            SlideAction::AddLayout.into(),
            SlideAction::DuplicateLayout.into(),
            SlideAction::RemoveLayout.into(),
        ];
        menu.group(ui, &pages, output);
        let holders = HolderKind::ALL.map(|kind| SlideAction::Holder(kind).into());
        menu.group(ui, &holders, output);
        menu.group(ui, &[Command::Paste, Command::EditMaster], output);
        return;
    }
    let clipboard = [
        Command::Cut,
        Command::Copy,
        Command::Paste,
        Command::PastePlain,
    ];
    menu.group(ui, &clipboard, output);
    menu.group(
        ui,
        &[
            SlideAction::Add(None).into(),
            SlideAction::Duplicate.into(),
            SlideAction::Remove.into(),
        ],
        output,
    );
    menu.group(
        ui,
        &[
            SlideAction::Shift(-1).into(),
            SlideAction::Shift(1).into(),
            Command::Edit(Action::ToggleHidden),
            Command::EditMaster,
        ],
        output,
    );
    menu.group(
        ui,
        &[
            SlideAction::AddSection.into(),
            Command::RenameSection,
            SlideAction::RemoveSection(None).into(),
        ],
        output,
    );
    let OpenDocument::Slides(opened) = document else {
        return;
    };
    let layouts = SlideAction::Layout(LayoutId(0));
    if !ro_shell::actions::is_available(document, &layouts.into()) {
        return;
    }
    menu.separate(ui);
    let deck = opened.session.model();
    let current = deck.slide(opened.session.selection().slide).ok();
    let current = current.map(|slide| slide.layout);
    ui.menu_button(language.pick("Макет", "Layout"), |ui| {
        for (at, layout) in deck.layouts.iter().enumerate() {
            let id = LayoutId(at as u32);
            let is_on = current == Some(id);
            if ui.selectable_label(is_on, &layout.name).clicked() {
                output.push(Action::from(SlideAction::Layout(id)).into());
                ui.close();
            }
        }
    });
}
