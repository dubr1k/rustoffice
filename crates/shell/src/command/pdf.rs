//! Команды PDF.

use ro_pdf::AnnotationKind;

use super::{Command, Entry, entry, p};
use crate::actions::{Action, BookmarkAction, PageAction};

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::Edit(Action::Annotate(AnnotationKind::Highlight)),
        p("Выделить цветом", "Highlight"),
        p("пометка маркер pdf", "annotation marker pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Annotate(AnnotationKind::Rectangle)),
        p("Обвести рамкой", "Draw a frame"),
        p("пометка прямоугольник pdf", "annotation rectangle pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Annotate(AnnotationKind::Note)),
        p("Добавить заметку", "Add a note"),
        p("пометка комментарий pdf", "annotation comment pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Annotate(AnnotationKind::Underline)),
        p("Подчеркнуть текст страницы", "Underline page text"),
        p("пометка черта pdf", "annotation line pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Annotate(AnnotationKind::Strikeout)),
        p("Зачеркнуть текст страницы", "Strike out page text"),
        p("пометка вычеркнуть pdf", "annotation cross out pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Annotate(AnnotationKind::TextBox)),
        p("Добавить надпись", "Add text"),
        p(
            "пометка текст поверх страницы pdf",
            "annotation text box over page pdf",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Annotate(AnnotationKind::Redaction)),
        p("Отметить к удалению", "Mark for redaction"),
        p(
            "вымарать скрыть конфиденциальное персональные данные pdf",
            "redact black out hide confidential personal data pdf",
        ),
        None,
    ),
    entry(
        Command::Redact,
        p("Удалить отмеченное безвозвратно…", "Remove marked content…"),
        p(
            "вымарать конфиденциальное персональные данные копия pdf",
            "redact apply confidential personal data copy pdf",
        ),
        None,
    ),
    entry(
        Command::Pen,
        p("Рисовать пером", "Draw with a pen"),
        p(
            "пометка рукописный рисунок подпись pdf",
            "annotation handwriting ink sketch pdf",
        ),
        None,
    ),
    entry(
        Command::EditPage,
        p(
            "Править текст и изображения страницы",
            "Edit page text and images",
        ),
        p(
            "содержимое строка исправить опечатку заменить pdf",
            "content line fix typo replace pdf",
        ),
        None,
    ),
    entry(
        Command::ReplaceImage,
        p("Заменить изображение…", "Replace image…"),
        p(
            "картинка штамп подпись пометка pdf",
            "picture stamp signature annotation pdf",
        ),
        None,
    ),
    entry(
        Command::Recognize,
        p("Распознать область", "Recognize region"),
        p("ocr скан текст tesseract", "ocr scan text tesseract"),
        None,
    ),
    entry(
        Command::RecognizeAll,
        p("Распознать весь документ", "Recognize the whole document"),
        p(
            "ocr скан все страницы поиск текст tesseract",
            "ocr scan all pages searchable text tesseract",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Bookmark(BookmarkAction::Add(None))),
        p("Добавить закладку", "Add a bookmark"),
        p("оглавление переход pdf", "outline contents jump pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Page(PageAction::Turn(1))),
        p("Повернуть страницы вправо", "Rotate pages right"),
        p("поворот по часовой pdf", "turn clockwise pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Page(PageAction::Turn(3))),
        p("Повернуть страницы влево", "Rotate pages left"),
        p("поворот против часовой pdf", "turn counterclockwise pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Page(PageAction::Shift(-1))),
        p("Переместить страницы выше", "Move pages up"),
        p("порядок переставить pdf", "order reorder pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Page(PageAction::Shift(1))),
        p("Переместить страницы ниже", "Move pages down"),
        p("порядок переставить pdf", "order reorder pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Page(PageAction::Reverse)),
        p(
            "Обратить порядок выделенных страниц",
            "Reverse selected pages",
        ),
        p("переставить наоборот pdf", "reorder reverse pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Page(PageAction::AddBlank)),
        p("Добавить пустую страницу", "Add a blank page"),
        p("новая вставить чистая pdf", "new insert empty pdf"),
        None,
    ),
    entry(
        Command::InsertPages,
        p("Вставить страницы из файлов…", "Insert pages from files…"),
        p("объединить соединить склеить pdf", "merge combine join pdf"),
        None,
    ),
    entry(
        Command::ExtractPages,
        p("Сохранить страницы отдельно…", "Save pages separately…"),
        p("извлечь выделенные файл pdf", "extract selected file pdf"),
        None,
    ),
    entry(
        Command::SplitPages,
        p("Разделить по страницам…", "Split into pages…"),
        p("разбить файлы папка pdf", "separate files folder pdf"),
        None,
    ),
    entry(
        Command::Edit(Action::Page(PageAction::Remove)),
        p("Удалить страницы", "Delete pages"),
        p("убрать лист pdf", "remove sheet pdf"),
        None,
    ),
];
