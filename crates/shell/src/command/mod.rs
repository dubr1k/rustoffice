//! Каталог команд окна. Из него строятся меню, сочетания клавиш и поиск.

mod chart;
mod figure;
mod general;
mod latex;
mod markdown;
mod pdf;
mod sheets;
mod slides;
mod text;
mod view;
mod writer;

use std::sync::LazyLock;

use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Phrase};
use ro_writer::NoteEdit;

use crate::actions::{self, Action, CellAction, LineAction, PageAction, SlideAction};
use crate::{Panel, Theme};

/// Во что экспортируется документ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Pdf,
    /// PDF/A для долгого хранения.
    Archive,
    /// По изображению на страницу.
    Images,
    /// Страницы PDF в JPEG.
    Jpeg,
    FlatPdf,
    /// Текстовый слой и подтверждённое распознавание PDF.
    Txt,
    /// Отчёт о пометках PDF в отдельном файле TXT.
    Annotations,
    /// Веб-страница.
    Web,
    /// Документ Word из заметки или PDF.
    Word,
    /// Книга по тексту страниц PDF.
    Excel,
    ExcelTable,
    /// Слайды с изображениями страниц PDF.
    PowerPoint,
    /// Восстановление редактируемых строк PDF на слайдах.
    PowerPointText,
    Rtf,
    /// Формат LibreOffice для этого вида документа.
    OpenDocument,
    /// Двоичная книга Excel.
    Binary,
    /// Файл Office 97–2003 для этого вида документа.
    Legacy,
    /// Копия исходного файла iWork с правками.
    Original,
    /// Значения листов книги.
    Csv,
    Tsv,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    New(DocumentKind),
    Open,
    Save,
    SaveAs,
    /// Положить копию документа к своим шаблонам.
    SaveAsTemplate,
    /// Записать документ в другом формате.
    Export(ExportFormat),
    /// Открыть окно печати.
    Print,
    /// Открыть окно свойств, статистики и скрытых данных.
    Properties,
    /// Открыть окно версий и сравнения.
    Versions,
    ReviewTools,
    ReviewSettings,
    Discussion,
    EditJournal,
    /// Открыть документ другим людям по сети или управлять участниками.
    Coedit,
    /// Войти в чужой документ по приглашению.
    JoinCoediting,
    /// Пароль на открытие документа.
    Password,
    /// Сравнить или объединить документ Writer с файлом.
    JoinFile(ro_documents::Joining),
    Close,
    /// Открыть ещё одно окно программы.
    NewWindow,
    /// Перенести активную вкладку в новое окно.
    MoveTab,
    CloseWindow,
    /// Закрыть программу со всеми окнами.
    Quit,
    NextTab,
    PreviousTab,
    Copy,
    Cut,
    Paste,
    /// Вставка одного текста, оформление берётся у места.
    PastePlain,
    Find,
    /// Пройти по ошибкам правописания.
    Spelling,
    /// Статистика текста или выделенного фрагмента Writer.
    WordCount,
    /// Перейти от имени у каретки LaTeX к метке, источнику или файлу.
    FollowName,
    /// Показать или убрать собранные страницы LaTeX.
    ShowPages,
    /// Подчёркивать ошибки при наборе или нет.
    MarkMistakes,
    /// Открыть вкладку внешним агентам или закрыть её.
    ShareWithAgents,
    /// Начать или закончить запись действий в макрос.
    RecordMacro,
    /// Список всех команд.
    Palette,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Toggle(Panel),
    Focus,
    Interface(crate::Interface),
    FormattingMarks,
    Theme(Theme),
    EditorTint,
    Updates,
    Language(Language),
    /// Показ с первого слайда.
    StartShow,
    /// Показ с выбранного слайда.
    StartShowHere,
    /// Показ в отдельном окне, а в этом — заметки и следующий слайд.
    StartPresenter,
    /// Показ с замером времени слайдов.
    Rehearse,
    /// Репетиция с записью голоса.
    RecordShow,
    /// Настройка показа и произвольные показы.
    SetUpShow,
    /// Показать все слайды сеткой или вернуться к слайду.
    SortSlides,
    /// Перейти к образцу и макетам или вернуться к слайдам.
    EditMaster,
    /// Открыть название секции выбранного слайда для правки.
    RenameSection,
    /// Взять или отложить перо для рисования на странице PDF.
    Pen,
    /// Править строки и изображения самой страницы PDF или закончить правку.
    EditPage,
    /// Записать копию без содержимого, отмеченного к удалению.
    Redact,
    /// Распознать выделенную область страницы.
    Recognize,
    /// Распознать все сканы документа.
    RecognizeAll,
    /// Выбрать файлы PDF и вставить их страницы после выделенных.
    InsertPages,
    /// Записать выделенные страницы в отдельный файл.
    ExtractPages,
    /// Записать каждую страницу в свой файл.
    SplitPages,
    /// Выбрать файл и положить изображение на страницу.
    InsertImage,
    /// Выбрать файл и заменить им выбранное изображение.
    ReplaceImage,
    /// Выбрать файл и положить звук или видео на слайд.
    InsertRecording,
    /// Открыть имя текущего листа для правки.
    RenameSheet,
    /// Открыть поле с адресом ссылки.
    EditLink,
    /// Открыть поле с именем новой закладки.
    EditBookmark,
    /// Открыть список мест для перекрёстной ссылки.
    EditReference,
    /// Открыть отметки предметного указателя.
    EditIndex,
    /// Открыть источники литературы.
    EditSources,
    /// Открыть рассылку: таблицу получателей и поля.
    EditMailing,
    /// Открыть ограничение правки.
    EditProtection,
    /// Открыть поле с текстом сноски: новой указанного вида или той, что у
    /// курсора.
    EditNote(Option<ro_writer::NoteKind>),
    /// Открыть поле новой формулы.
    InsertEquation,
    /// Открыть поле с именем нового стиля.
    NewStyle,
    /// Показать исправления, итоговый или исходный вид.
    Review(ro_writer::ReviewView),
    /// Открыть поле нового примечания.
    AddComment,
    /// Ввести список периодов для отбора в активном столбце.
    FilterCalendar,
    /// Открывает на панели свойств условие отбора для столбца.
    FilterRule,
    /// Открывает раздел защиты листа.
    ProtectSheet,
    /// Открывает подбор параметра и сценарии.
    WhatIf,
    /// Открывает раздел внешних данных.
    ExternalData,
    /// Открывает запросы Power Query.
    PowerQuery,
    /// Открывает модель данных: связи, меры, отчёты.
    DataModel,
    Edit(Action),
}

impl From<PageAction> for Command {
    fn from(action: PageAction) -> Self {
        Self::Edit(Action::Page(action))
    }
}

impl From<CellAction> for Command {
    fn from(action: CellAction) -> Self {
        Self::Edit(Action::Cells(action))
    }
}

impl From<LineAction> for Command {
    fn from(action: LineAction) -> Self {
        Self::Edit(action.into())
    }
}

impl From<SlideAction> for Command {
    fn from(action: SlideAction) -> Self {
        Self::Edit(Action::Slide(action))
    }
}

/// Сочетание клавиш. Главная клавиша — Cmd на macOS и Ctrl в других ОС.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
    /// Латинская буква, цифра или название: `Tab`, `F5`, `Delete`.
    pub key: &'static str,
}

impl Keys {
    const fn primary(key: &'static str) -> Self {
        Self {
            primary: true,
            shift: false,
            alt: false,
            key,
        }
    }

    const fn plain(key: &'static str) -> Self {
        Self {
            primary: false,
            ..Self::primary(key)
        }
    }

    const fn shift(self) -> Self {
        Self {
            shift: true,
            ..self
        }
    }

    const fn alt(self) -> Self {
        Self { alt: true, ..self }
    }

    /// Подпись в том виде, в каком её показывает система.
    pub fn label(&self, is_mac: bool) -> String {
        if is_mac && self.primary && self.key == "Tab" {
            return if self.shift { "⌃⇧Tab" } else { "⌃Tab" }.to_owned();
        }
        let names = match is_mac {
            true => ["⌥", "⇧", "⌘"],
            false => ["Alt+", "Shift+", "Ctrl+"],
        };
        let part = |is_on: bool, name: &'static str| if is_on { name } else { "" };
        let (alt, shift) = (part(self.alt, names[0]), part(self.shift, names[1]));
        let primary = part(self.primary, names[2]);
        match is_mac {
            true => format!("{alt}{shift}{primary}{}", self.key),
            false => format!("{primary}{shift}{alt}{}", self.key),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub command: Command,
    pub title: Phrase,
    /// Ключевые слова поиска. После | можно перечислить точные названия через |.
    pub words: Phrase,
    pub keys: Option<Keys>,
}

const fn entry(command: Command, title: Phrase, words: Phrase, keys: Option<Keys>) -> Entry {
    Entry {
        command,
        title,
        words,
        keys,
    }
}

const fn p(russian: &'static str, english: &'static str) -> Phrase {
    Phrase::new(russian, english)
}

/// Все команды. Порядок задаёт выдачу поиска при равном совпадении.
pub fn catalog() -> &'static [Entry] {
    &CATALOG
}

static CATALOG: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    [
        general::ENTRIES,
        text::ENTRIES,
        sheets::ENTRIES,
        chart::ENTRIES,
        figure::ENTRIES,
        slides::ENTRIES,
        writer::ENTRIES,
        markdown::ENTRIES,
        latex::ENTRIES,
        pdf::ENTRIES,
        view::ENTRIES,
    ]
    .concat()
});

impl Command {
    /// Имеет ли команда смысл сейчас. Вне документа доступны общие команды.
    pub fn is_available(&self, document: Option<&OpenDocument>) -> bool {
        match (self, document) {
            (Self::Toggle(Panel::Macros) | Self::RecordMacro, document) => {
                let kind = document.map(OpenDocument::kind);
                kind.is_some_and(|kind| {
                    let plain = [
                        DocumentKind::Markdown,
                        DocumentKind::Latex,
                        DocumentKind::Pdf,
                    ];
                    !plain.contains(&kind)
                })
            }
            (Self::Edit(action), Some(document)) => actions::is_available(document, action),
            (
                Self::New(_)
                | Self::Open
                | Self::JoinCoediting
                | Self::NewWindow
                | Self::CloseWindow
                | Self::Quit
                | Self::Palette
                | Self::Toggle(_)
                | Self::Focus
                | Self::MarkMistakes
                | Self::Interface(_)
                | Self::Theme(_)
                | Self::ReviewSettings
                | Self::Updates
                | Self::EditorTint
                | Self::Language(_),
                _,
            ) => true,
            (Self::FormattingMarks | Self::WordCount, doc) => {
                matches!(doc, Some(OpenDocument::Writer(_)))
            }
            (_, None) => false,
            (Self::Discussion, Some(document)) => {
                !matches!(document, OpenDocument::Markdown(_) | OpenDocument::Latex(_))
            }
            (Self::FollowName | Self::ShowPages, Some(document)) => {
                document.kind() == DocumentKind::Latex
            }
            (Self::Password, Some(document)) => document.can_lock(),
            (
                Self::StartShow
                | Self::StartShowHere
                | Self::StartPresenter
                | Self::Rehearse
                | Self::RecordShow
                | Self::SetUpShow
                | Self::SortSlides,
                Some(document),
            ) => document.kind() == DocumentKind::Slides,
            (Self::EditMaster, Some(OpenDocument::Slides(opened))) => {
                !opened.session.model().pages().is_empty()
            }
            (Self::EditMaster, Some(_)) => false,
            (Self::Export(ExportFormat::FlatPdf), Some(OpenDocument::Pdf(opened))) => {
                !opened.session.model().is_signed && opened.session.model().read_only.is_none()
            }
            (Self::Export(ExportFormat::FlatPdf), _) => false,
            (
                Self::Export(
                    ExportFormat::Jpeg
                    | ExportFormat::Txt
                    | ExportFormat::Annotations
                    | ExportFormat::Excel
                    | ExportFormat::ExcelTable
                    | ExportFormat::PowerPoint
                    | ExportFormat::PowerPointText,
                ),
                Some(document),
            ) => document.kind() == DocumentKind::Pdf,
            (Self::Export(ExportFormat::Web), Some(document)) => matches!(
                document.kind(),
                DocumentKind::Markdown | DocumentKind::Writer
            ),
            (Self::Export(ExportFormat::Word), Some(document)) => {
                matches!(document.kind(), DocumentKind::Markdown | DocumentKind::Pdf)
            }
            (Self::Export(ExportFormat::Rtf), Some(document)) => {
                document.kind() == DocumentKind::Writer
            }
            (Self::Export(ExportFormat::OpenDocument), Some(document)) => {
                matches!(
                    document.kind(),
                    DocumentKind::Writer | DocumentKind::Sheets | DocumentKind::Slides
                )
            }
            (
                Self::Export(ExportFormat::Binary | ExportFormat::Csv | ExportFormat::Tsv),
                Some(document),
            ) => document.kind() == DocumentKind::Sheets,
            (Self::Export(ExportFormat::Legacy), Some(document)) => {
                matches!(
                    document.kind(),
                    DocumentKind::Writer | DocumentKind::Sheets | DocumentKind::Slides
                )
            }
            (Self::Export(ExportFormat::Original), Some(document)) => {
                document.returns_to().is_some()
            }
            // Готовый PDF к стандарту не приводится.
            (Self::Export(ExportFormat::Archive), Some(document)) => {
                document.kind() != DocumentKind::Pdf
            }
            // Название есть у той секции, которую можно и убрать.
            (Self::RenameSection, Some(document)) => {
                let remove = SlideAction::RemoveSection(None);
                actions::is_available(document, &Action::Slide(remove))
            }
            (Self::Recognize, Some(OpenDocument::Pdf(opened))) => {
                let has_region = opened.session.selection().region.is_some();
                has_region && opened.session.model().read_only.is_none()
            }
            (Self::Recognize, _) => false,
            (Self::RecognizeAll, Some(OpenDocument::Pdf(opened))) => {
                let document = opened.session.model();
                let mut pages = document.pages.iter();
                document.read_only.is_none() && pages.any(|page| !page.scans().is_empty())
            }
            (Self::RecognizeAll, _) => false,
            (Self::Redact, Some(OpenDocument::Pdf(opened))) => {
                let document = opened.session.model();
                document.read_only.is_none() && document.count_marks() > 0
            }
            (Self::Redact, _) => false,
            (
                Self::Pen | Self::EditPage | Self::InsertPages | Self::ExtractPages,
                Some(document),
            ) => document.kind() == DocumentKind::Pdf && document.read_only().is_none(),
            (Self::SplitPages, Some(OpenDocument::Pdf(opened))) => {
                let document = opened.session.model();
                document.read_only.is_none() && document.pages.len() > 1
            }
            (Self::SplitPages, _) => false,
            (Self::InsertImage, Some(document)) => {
                matches!(
                    document.kind(),
                    DocumentKind::Writer
                        | DocumentKind::Sheets
                        | DocumentKind::Pdf
                        | DocumentKind::Slides
                ) && document.read_only().is_none()
            }
            (Self::ReplaceImage, Some(document)) => actions::replaced_picture(document).is_some(),
            (Self::InsertRecording, Some(OpenDocument::Slides(opened))) => {
                let deck = opened.session.model();
                deck.index_of(opened.session.selection().slide).is_ok()
            }
            (Self::InsertRecording, _) => false,
            (Self::AddComment, Some(OpenDocument::Slides(opened))) => {
                let deck = opened.session.model();
                let is_slide = deck.index_of(opened.session.selection().slide).is_ok();
                is_slide && document.is_some_and(|document| document.read_only().is_none())
            }
            (
                Self::AddComment
                | Self::EditBookmark
                | Self::EditReference
                | Self::EditIndex
                | Self::EditSources,
                Some(document @ OpenDocument::Writer(opened)),
            ) => document.read_only().is_none() && opened.session.model().open_band().is_none(),
            (Self::AddComment, Some(document @ OpenDocument::Sheets(_))) => {
                document.read_only().is_none()
            }
            (
                Self::AddComment
                | Self::EditBookmark
                | Self::EditReference
                | Self::EditIndex
                | Self::EditSources,
                _,
            ) => false,
            (Self::EditProtection, document) => {
                document.is_some_and(|document| document.kind() == DocumentKind::Writer)
            }
            (Self::EditMailing, document) => document.is_some_and(|document| {
                document.kind() == DocumentKind::Writer && document.read_only().is_none()
            }),
            (
                Self::RenameSheet
                | Self::FilterCalendar
                | Self::FilterRule
                | Self::ProtectSheet
                | Self::WhatIf
                | Self::ExternalData
                | Self::PowerQuery
                | Self::DataModel,
                Some(document),
            ) => document.kind() == DocumentKind::Sheets && document.read_only().is_none(),
            (Self::EditNote(None), Some(document)) => {
                document.read_only().is_none()
                    && actions::is_available(document, &Action::Note(NoteEdit::Remove))
            }
            (Self::Review(_), Some(OpenDocument::Writer(opened))) => {
                opened.session.model().has_revisions()
            }
            (Self::JoinFile(_), document) => {
                document.is_some_and(|document| document.kind() == DocumentKind::Writer)
            }
            (Self::Review(_), Some(_)) => false,
            (Self::EditLink, Some(document)) => {
                matches!(document.kind(), DocumentKind::Writer | DocumentKind::Sheets)
                    && document.read_only().is_none()
            }
            (Self::EditNote(_) | Self::InsertEquation | Self::NewStyle, Some(document)) => {
                document.kind() == DocumentKind::Writer && document.read_only().is_none()
            }
            (Self::Cut, Some(document @ OpenDocument::Pdf(_))) => {
                actions::replaced_picture(document).is_some()
                    && actions::is_available(document, &Action::Delete)
            }
            (Self::Cut | Self::Paste | Self::PastePlain, Some(document)) => {
                document.read_only().is_none()
            }
            _ => true,
        }
    }
}

pub fn shortcut(command: &Command) -> Option<Keys> {
    let found = catalog().iter().find(|entry| entry.command == *command);
    found.and_then(|entry| entry.keys)
}

/// Команды, в названии или синонимах которых есть все слова запроса.
/// Совпадение в начале названия важнее.
pub fn search(
    query: &str,
    language: Language,
    document: Option<&OpenDocument>,
) -> Vec<&'static Entry> {
    let plain = |text: &str| text.to_lowercase().replace('ё', "е");
    let query = plain(query.trim());
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(usize, &Entry)> = catalog()
        .iter()
        .filter(|entry| entry.command.is_available(document))
        .filter_map(|entry| {
            let title = plain(entry.title.get(language));
            let aliases = plain(entry.words.get(language));
            let all = format!("{title} {aliases}");
            if !words.iter().all(|word| all.contains(word)) {
                return None;
            }
            let rank = match words.first() {
                Some(_) if title.starts_with(&query) => 0,
                Some(_) if aliases.split('|').skip(1).any(|s| s.trim() == query) => 0,
                Some(word) if title.split(' ').any(|part| part.starts_with(word)) => 1,
                Some(_) => 2,
                None => 0,
            };
            Some((rank, entry))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, entry)| entry).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use ro_documents::OpenOptions;

    use super::*;

    #[test]
    fn catalog_has_no_doubles() {
        // Одно сочетание годится двум командам, только если они из разных
        // редакторов: F9 пересчитывает книгу и обновляет поля текста.
        // PDF с нуля не создаётся.
        let kinds = DocumentKind::ALL.into_iter();
        for kind in kinds.filter(|kind| *kind != DocumentKind::Pdf) {
            let document = OpenDocument::blank(kind, &OpenOptions::default()).unwrap();
            let mut labels = HashSet::new();
            for entry in catalog() {
                if let Some(keys) = entry.keys
                    && entry.command.is_available(Some(&document))
                {
                    let label = keys.label(false);
                    assert!(labels.insert(label.clone()), "{kind:?}: {label}");
                }
            }
        }
        for (index, entry) in catalog().iter().enumerate() {
            let mut rest = catalog()[index + 1..].iter();
            assert!(
                rest.all(|other| other.command != entry.command),
                "{entry:?}"
            );
            for language in Language::ALL {
                assert!(!entry.title.get(language).is_empty());
            }
        }
    }

    #[test]
    fn commands_are_found_by_synonyms() {
        let first = |query: &str, language: Language| {
            search(query, language, None)
                .first()
                .map(|entry| entry.command.clone())
        };
        assert_eq!(first("откр", Language::Russian), Some(Command::Open));
        assert_eq!(
            first("excel создать", Language::Russian),
            Some(Command::New(DocumentKind::Sheets))
        );
        assert_eq!(
            first("темн", Language::Russian),
            Some(Command::Theme(Theme::Dark))
        );
        assert_eq!(
            first("night", Language::English),
            Some(Command::Theme(Theme::Dark))
        );
        assert_eq!(
            first("цвет окна", Language::Russian),
            Some(Command::EditorTint)
        );
        assert_eq!(first("tint", Language::English), Some(Command::EditorTint));
        // Без документа правка недоступна.
        assert_eq!(first("полужирный", Language::Russian), None);
    }

    #[test]
    fn word_count_is_specific_to_writer_and_distinct_from_inserting_a_field() {
        assert!(!Command::WordCount.is_available(None));
        for kind in DocumentKind::ALL {
            if kind != DocumentKind::Pdf {
                let document = OpenDocument::blank(kind, &OpenOptions::default()).unwrap();
                assert_eq!(
                    Command::WordCount.is_available(Some(&document)),
                    kind == DocumentKind::Writer
                );
            }
        }
        let writer = OpenDocument::blank(DocumentKind::Writer, &OpenOptions::default()).unwrap();
        for (query, language) in [
            ("Статистика", Language::Russian),
            ("число слов", Language::Russian),
            ("количество символов", Language::Russian),
            ("знаки", Language::Russian),
            ("word count", Language::English),
            ("characters", Language::English),
        ] {
            assert_eq!(
                search(query, language, Some(&writer))
                    .first()
                    .map(|e| &e.command),
                Some(&Command::WordCount),
                "{query}"
            );
        }
        let fields = search("поле число слов", Language::Russian, Some(&writer));
        assert!(matches!(
            fields.first().map(|e| &e.command),
            Some(Command::Edit(Action::Fields(_)))
        ));
    }

    #[test]
    fn shortcuts_look_native() {
        assert_eq!(shortcut(&Command::NextTab).unwrap().label(true), "⌃Tab");
        assert_eq!(
            shortcut(&Command::PreviousTab).unwrap().label(true),
            "⌃⇧Tab"
        );
        assert_eq!(
            shortcut(&Command::PreviousTab).unwrap().label(false),
            "Ctrl+Shift+Tab"
        );
        let keys = shortcut(&Command::SaveAs).unwrap();
        assert_eq!(
            (keys.label(true), keys.label(false)),
            ("⇧⌘S".into(), "Ctrl+Shift+S".into())
        );
    }
}
