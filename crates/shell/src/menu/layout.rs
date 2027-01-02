//! Один уровень раскрытия под строкой меню. Группируем по смыслу команды,
//! независимо от перевода и положения в результатах поиска.
use super::{Layout, Menu, Section, Visibility};
use crate::{Action as A, Command as C, Panel, SlideAction as S, actions::CellAction, catalog};
use ro_i18n::Phrase;
use ro_writer::FieldEdit;

fn section(title: Option<Phrase>, visibility: Visibility, include: fn(&C) -> bool) -> Section {
    Section::Commands {
        title,
        visibility,
        indices: catalog()
            .iter()
            .enumerate()
            .filter_map(|(i, e)| include(&e.command).then_some(i))
            .collect(),
    }
}

macro_rules! direct {
    ($cmd:pat) => {
        section(None, Visibility::Always, |c| matches!(c, $cmd))
    };
}
macro_rules! sub {
    ($ru:literal, $en:literal, $cmd:pat) => {
        section(Some(Phrase::new($ru, $en)), Visibility::Always, |c| {
            matches!(c, $cmd)
        })
    };
}
macro_rules! contextual {
    ($ru:literal, $en:literal, $cmd:pat) => {
        section(Some(Phrase::new($ru, $en)), Visibility::Context, |c| {
            matches!(c, $cmd)
        })
    };
}

fn file() -> Menu {
    use Section::Divider;
    Menu {
        title: Phrase::new("Файл", "File"),
        sections: vec![
            sub!("Создать", "New", C::New(_)),
            direct!(C::Open),
            Divider,
            direct!(C::Save | C::SaveAs | C::SaveAsTemplate),
            section(
                Some(Phrase::new("Экспорт", "Export")),
                Visibility::AvailableOnly,
                |c| matches!(c, C::Export(_)),
            ),
            direct!(C::Print),
            Divider,
            direct!(C::Properties | C::Versions),
            sub!(
                "Защита",
                "Protection",
                C::Password | C::EditProtection | C::ProtectSheet
            ),
            sub!(
                "Совместная работа",
                "Collaboration",
                C::Coedit | C::JoinCoediting | C::ShareWithAgents
            ),
            Divider,
            direct!(C::Close | C::CloseWindow),
        ],
    }
}

fn edit() -> Menu {
    use Section::Divider;
    Menu {
        title: Phrase::new("Правка", "Edit"),
        sections: vec![
            direct!(C::Edit(A::Undo | A::Redo)),
            Divider,
            direct!(
                C::Cut | C::Copy | C::Paste | C::PastePlain | C::Edit(A::SelectAll | A::Delete)
            ),
            Divider,
            direct!(C::Find | C::Spelling | C::MarkMistakes | C::WordCount),
            contextual!(
                "Макросы",
                "Macros",
                C::Toggle(Panel::Macros) | C::RecordMacro
            ),
        ],
    }
}

fn format_menu() -> Menu {
    Menu {
        title: Phrase::new("Формат", "Format"),
        sections: vec![
            direct!(C::Edit(A::Bold | A::Italic | A::Underline | A::Strike)),
            Section::Divider,
            sub!(
                "Стили и заголовки",
                "Styles and headings",
                C::NewStyle | C::Edit(A::Heading(_) | A::Style(_) | A::Styling(_))
            ),
            sub!("Выравнивание", "Alignment", C::Edit(A::Align(_))),
            sub!("Списки", "Lists", C::Edit(A::List(_) | A::Listing(_))),
            contextual!(
                "Ячейки",
                "Cells",
                C::Edit(
                    A::Background(_)
                        | A::Cells(
                            CellAction::Wrap
                                | CellAction::Indent { .. }
                                | CellAction::Vertical(_)
                                | CellAction::Borders { .. }
                                | CellAction::Merge { .. }
                                | CellAction::Split
                        )
                )
            ),
            contextual!(
                "Расположение фигур",
                "Arrange shapes",
                C::Edit(A::Slide(
                    S::Order(_) | S::Group | S::Ungroup | S::Align(_) | S::Distribute(_)
                ))
            ),
        ],
    }
}

fn document() -> Menu {
    Menu {
        title: Phrase::new("Документ", "Document"),
        sections: vec![
            contextual!(
                "Вставка",
                "Insert",
                C::InsertImage
                    | C::ReplaceImage
                    | C::InsertRecording
                    | C::InsertEquation
                    | C::Edit(
                        A::Figure(_) | A::Slide(S::TextBox | S::Shape(_) | S::Arrow | S::Table(..))
                    )
            ),
            contextual!("Диаграммы", "Charts", C::Edit(A::Chart(_))),
            contextual!(
                "Ссылки и сноски",
                "Links and notes",
                C::EditLink
                    | C::EditNote(_)
                    | C::EditBookmark
                    | C::EditReference
                    | C::Edit(A::Note(_) | A::Link(_))
            ),
            contextual!(
                "Оглавление и указатели",
                "Contents and indexes",
                C::EditIndex
                    | C::EditSources
                    | C::Edit(A::Fields(
                        FieldEdit::Contents(_)
                            | FieldEdit::Index(_)
                            | FieldEdit::Bibliography
                            | FieldEdit::Caption(_)
                            | FieldEdit::CaptionList(_)
                    ))
            ),
            contextual!(
                "Поля",
                "Fields",
                C::Edit(A::Fields(FieldEdit::Insert(_) | FieldEdit::Refresh))
            ),
            contextual!(
                "Формы и рассылка",
                "Forms and mail merge",
                C::EditMailing | C::Edit(A::NewControl(_))
            ),
            contextual!(
                "Таблицы",
                "Tables",
                C::Edit(
                    A::Layout(_)
                        | A::Cells(
                            CellAction::AddTable | CellAction::AddPivot | CellAction::RefreshPivots
                        )
                )
            ),
            contextual!(
                "Строки и столбцы",
                "Rows and columns",
                C::Edit(A::Lines(_) | A::Insert(_) | A::Remove(_))
            ),
            contextual!("Листы", "Sheets", C::RenameSheet | C::Edit(A::Sheet(_))),
            contextual!("Заполнение", "Fill", C::Edit(A::Fill | A::Series(_))),
            contextual!(
                "Сортировка и фильтры",
                "Sort and filter",
                C::FilterCalendar
                    | C::FilterRule
                    | C::Edit(
                        A::Sort { .. }
                            | A::FilterByCell
                            | A::FilterBySelection
                            | A::FilterByMonth
                            | A::FilterByQuarter
                            | A::FilterByYear
                            | A::ClearFilter
                    )
            ),
            contextual!(
                "Данные и расчёты",
                "Data and calculation",
                C::WhatIf
                    | C::ExternalData
                    | C::PowerQuery
                    | C::DataModel
                    | C::Edit(A::Recalculate)
            ),
            contextual!(
                "Слайды и секции",
                "Slides and sections",
                C::SortSlides
                    | C::RenameSection
                    | C::Edit(
                        A::ToggleHidden
                            | A::Slide(
                                S::Add(_)
                                    | S::Duplicate
                                    | S::Remove
                                    | S::Shift(_)
                                    | S::AddSection
                                    | S::RemoveSection(_)
                                    | S::ShiftSection(..)
                            )
                    )
            ),
            contextual!(
                "Образец и макеты",
                "Master and layouts",
                C::EditMaster
                    | C::Edit(A::Slide(
                        S::AddLayout | S::DuplicateLayout | S::RemoveLayout
                    ))
            ),
            contextual!(
                "Заполнители",
                "Placeholders",
                C::Edit(A::Slide(S::Holder(_)))
            ),
            contextual!(
                "Показ слайдов",
                "Slide show",
                C::StartShow
                    | C::StartShowHere
                    | C::StartPresenter
                    | C::Rehearse
                    | C::RecordShow
                    | C::SetUpShow
            ),
            contextual!(
                "Страницы PDF",
                "PDF pages",
                C::InsertPages | C::ExtractPages | C::SplitPages | C::Edit(A::Page(_))
            ),
            contextual!(
                "Правка PDF и OCR",
                "Edit PDF and OCR",
                C::EditPage | C::Recognize | C::RecognizeAll | C::Edit(A::Bookmark(_))
            ),
            contextual!(
                "Пометки PDF",
                "PDF annotations",
                C::Redact | C::Pen | C::Edit(A::Annotate(_))
            ),
            contextual!("LaTeX", "LaTeX", C::FollowName | C::ShowPages),
            contextual!("Задачи", "Tasks", C::Edit(A::ToggleTask)),
            contextual!(
                "Рецензирование",
                "Review",
                C::AddComment
                    | C::ReviewTools
                    | C::Discussion
                    | C::EditJournal
                    | C::Review(_)
                    | C::JoinFile(_)
                    | C::Edit(
                        A::ResolveRevision(_)
                            | A::ToggleTracking
                            | A::ResolveAll(_)
                            | A::NextRevision { .. }
                    )
            ),
        ],
    }
}

pub(super) fn build() -> Layout {
    use Section::Divider;
    let theme = sub!("Тема", "Theme", C::Theme(_) | C::EditorTint);
    let interface = sub!("Интерфейс", "Interface", C::Interface(_));
    let language = sub!("Язык", "Language", C::Language(_));
    let settings = Menu {
        title: Phrase::new("Настройки", "Settings"),
        sections: vec![
            theme.clone(),
            interface.clone(),
            language.clone(),
            Divider,
            direct!(C::MarkMistakes | C::ReviewSettings),
        ],
    };
    let view = Menu {
        title: Phrase::new("Вид", "View"),
        sections: vec![
            theme,
            interface,
            language,
            Divider,
            sub!(
                "Панели",
                "Panels",
                C::Toggle(Panel::Inspector | Panel::Outline | Panel::Assistant)
            ),
            direct!(C::Focus | C::FormattingMarks),
            sub!("Масштаб", "Zoom", C::ZoomIn | C::ZoomOut | C::ZoomReset),
            Divider,
            direct!(C::Palette),
        ],
    };
    let window = Menu {
        title: Phrase::new("Окно", "Window"),
        sections: vec![
            direct!(C::NewWindow | C::MoveTab),
            Divider,
            direct!(C::NextTab | C::PreviousTab),
        ],
    };
    Layout {
        bar: vec![file(), edit(), format_menu(), document(), view, window],
        settings,
    }
}
