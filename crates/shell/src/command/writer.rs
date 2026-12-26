//! Команды документа.

use ro_documents::Joining;
use ro_writer::{
    CaptionKind, ControlSort, FieldEdit, FieldKind, LayoutEdit, ListEdit, ListPreset, NoteEdit,
    NoteKind, ReviewView, StyleEdit,
};

use super::{Command, Entry, Keys, entry, p};
use crate::actions::Action;

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::WordCount,
        p("Статистика…", "Word Count…"),
        p(
            "счётчик подсчёт количество символов абзацев строк страниц с пробелами без пробелов выделения | число слов | число знаков | слова | знаки | символы",
            "paragraphs lines pages spaces selection | words | characters | character count | statistics",
        ),
        None,
    ),
    entry(
        Command::EditNote(Some(NoteKind::Footnote)),
        p("Вставить сноску…", "Insert footnote…"),
        p("примечание внизу страницы", "note page bottom"),
        Some(Keys::primary("F").alt()),
    ),
    entry(
        Command::EditNote(Some(NoteKind::Endnote)),
        p("Вставить концевую сноску…", "Insert endnote…"),
        p("примечание в конце документа", "note document end"),
        Some(Keys::primary("D").alt()),
    ),
    entry(
        Command::EditNote(None),
        p("Изменить сноску…", "Edit note…"),
        p("текст сноски", "footnote endnote text"),
        None,
    ),
    entry(
        Command::Edit(Action::Note(NoteEdit::Remove)),
        p("Удалить сноску", "Delete note"),
        p("убрать знак сноски", "remove footnote endnote"),
        None,
    ),
    entry(
        Command::InsertEquation,
        p("Вставить формулу…", "Insert equation…"),
        p("уравнение дробь latex", "math fraction latex"),
        None,
    ),
    entry(
        Command::EditLink,
        p("Гиперссылка…", "Hyperlink…"),
        p("вставить адрес сайт url", "insert address web url"),
        Some(Keys::primary("K")),
    ),
    entry(
        Command::Edit(Action::Link(None)),
        p("Убрать гиперссылку", "Remove hyperlink"),
        p("удалить адрес", "delete address"),
        None,
    ),
    entry(
        Command::EditBookmark,
        p("Закладка…", "Bookmark…"),
        p("отметить место текст имя", "mark place text name"),
        None,
    ),
    entry(
        Command::EditReference,
        p("Перекрёстная ссылка…", "Cross-reference…"),
        p("на заголовок рисунок таблицу", "to heading figure table"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Contents(3))),
        p("Вставить оглавление", "Insert table of contents"),
        p("содержание заголовки страницы", "toc headings pages"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Caption(CaptionKind::Figure))),
        p("Подпись рисунка", "Figure caption"),
        p("вставить название номер", "insert title number"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::CaptionList(CaptionKind::Figure))),
        p("Список рисунков", "List of figures"),
        p("оглавление подписи иллюстраций", "contents captions"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Caption(CaptionKind::Table))),
        p("Подпись таблицы", "Table caption"),
        p("вставить название номер", "insert title number"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::CaptionList(CaptionKind::Table))),
        p("Список таблиц", "List of tables"),
        p("оглавление подписи иллюстраций", "contents captions"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Caption(CaptionKind::Equation))),
        p("Подпись формулы", "Equation caption"),
        p("вставить название номер", "insert title number"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::CaptionList(
            CaptionKind::Equation,
        ))),
        p("Список формул", "List of equations"),
        p("оглавление подписи иллюстраций", "contents captions"),
        None,
    ),
    entry(
        Command::EditIndex,
        p("Отметить элемент указателя…", "Mark index entry…"),
        p("предметный указатель термин", "term subject"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Index(2))),
        p("Вставить предметный указатель", "Insert index"),
        p("термины алфавит страницы", "terms alphabetical pages"),
        None,
    ),
    entry(
        Command::Edit(Action::NewControl(ControlSort::Text)),
        p("Поле с текстом", "Text control"),
        p(
            "форма элемент управления вставить",
            "form content control insert",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::NewControl(ControlSort::Rich)),
        p("Поле с форматированным текстом", "Rich text control"),
        p(
            "форма элемент управления вставить",
            "form content control insert",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::NewControl(ControlSort::Check)),
        p("Флажок", "Check box"),
        p(
            "форма элемент управления вставить",
            "form content control insert",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::NewControl(ControlSort::List)),
        p("Раскрывающийся список", "Drop-down list"),
        p(
            "форма элемент управления вставить",
            "form content control insert",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::NewControl(ControlSort::Combo)),
        p("Поле со списком", "Combo box"),
        p(
            "форма элемент управления вставить",
            "form content control insert",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::NewControl(ControlSort::Date)),
        p("Поле с датой", "Date control"),
        p(
            "форма элемент управления вставить",
            "form content control insert",
        ),
        None,
    ),
    entry(
        Command::EditMailing,
        p("Рассылка по таблице…", "Mail merge…"),
        p(
            "слияние письма конверты поле получатели",
            "letters recipients merge field",
        ),
        None,
    ),
    entry(
        Command::EditSources,
        p("Источники и ссылки на них…", "Sources and citations…"),
        p(
            "литература библиография цитата цитирование вставить ссылку на источник сноска гост apa",
            "bibliography references cite insert citation footnote",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Bibliography)),
        p("Вставить список литературы", "Insert bibliography"),
        p(
            "источники библиография собрать список литературы",
            "sources references",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Refresh)),
        p("Обновить поля", "Update fields"),
        p(
            "оглавление номера страниц пересчитать список литературы обновить ссылки",
            "contents page numbers recalculate",
        ),
        Some(Keys::plain("F9")),
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Page))),
        p("Поле: номер страницы", "Field: page number"),
        p("вставить", "insert"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Pages))),
        p("Поле: число страниц", "Field: number of pages"),
        p("вставить", "insert"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Date))),
        p("Поле: текущая дата", "Field: current date"),
        p("вставить сегодня", "insert today"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Time))),
        p("Поле: текущее время", "Field: current time"),
        p("вставить сейчас", "insert now"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Created))),
        p("Поле: дата создания", "Field: date created"),
        p("вставить", "insert"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Saved))),
        p("Поле: дата сохранения", "Field: date saved"),
        p("вставить", "insert"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Title))),
        p("Поле: название документа", "Field: document title"),
        p("вставить заголовок", "insert"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Subject))),
        p("Поле: тема документа", "Field: document subject"),
        p("вставить", "insert"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Author))),
        p("Поле: автор", "Field: author"),
        p("вставить имя", "insert name"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::File))),
        p("Поле: имя файла", "Field: file name"),
        p("вставить", "insert"),
        None,
    ),
    entry(
        Command::Edit(Action::Fields(FieldEdit::Insert(FieldKind::Words))),
        p("Поле: число слов", "Field: word count"),
        p("вставить статистика", "insert statistics"),
        None,
    ),
    entry(
        Command::Edit(Action::Layout(LayoutEdit::InsertTable(3, 3))),
        p("Вставить таблицу", "Insert table"),
        p("строки столбцы документ", "rows columns document"),
        None,
    ),
    entry(
        Command::Edit(Action::Layout(LayoutEdit::MergeCells)),
        p("Объединить ячейки", "Merge cells"),
        p("таблица соединить", "table join"),
        None,
    ),
    entry(
        Command::Edit(Action::Layout(LayoutEdit::SplitCell)),
        p("Разделить ячейку", "Split cell"),
        p("таблица разъединить", "table unmerge"),
        None,
    ),
    entry(
        Command::Edit(Action::Layout(LayoutEdit::TableBorders(true))),
        p("Все границы", "All borders"),
        p("таблица показать сетку рамку", "table show grid outline"),
        None,
    ),
    entry(
        Command::Edit(Action::Layout(LayoutEdit::TableBorders(false))),
        p("Нет границ", "No borders"),
        p("таблица скрыть сетку рамку", "table hide grid outline"),
        None,
    ),
    entry(
        Command::Edit(Action::Layout(LayoutEdit::HeadingRows(true))),
        p("Повторять строки заголовка", "Repeat header rows"),
        p("таблица шапка каждая страница", "table every page title"),
        None,
    ),
    entry(
        Command::Edit(Action::Layout(LayoutEdit::HeadingRows(false))),
        p("Не повторять строки заголовка", "Do not repeat header rows"),
        p("таблица шапка страница", "table page title"),
        None,
    ),
    entry(
        Command::Edit(Action::Layout(LayoutEdit::RemoveTable)),
        p("Удалить таблицу", "Delete table"),
        p("убрать", "remove"),
        None,
    ),
    entry(
        Command::Edit(Action::ResolveRevision(true)),
        p("Принять исправление", "Accept change"),
        p("рецензирование правка", "review revision"),
        None,
    ),
    entry(
        Command::Edit(Action::ResolveRevision(false)),
        p("Отклонить исправление", "Reject change"),
        p("рецензирование правка", "review revision"),
        None,
    ),
    entry(
        Command::Edit(Action::ToggleTracking),
        p("Запись исправлений", "Track changes"),
        p(
            "рецензирование включить выключить правки",
            "review turn on off revisions",
        ),
        Some(Keys::primary("E").shift()),
    ),
    entry(
        Command::Edit(Action::ResolveAll(true)),
        p("Принять все исправления", "Accept all changes"),
        p("рецензирование правки", "review revisions"),
        None,
    ),
    entry(
        Command::Edit(Action::ResolveAll(false)),
        p("Отклонить все исправления", "Reject all changes"),
        p("рецензирование правки", "review revisions"),
        None,
    ),
    entry(
        Command::Edit(Action::NextRevision { back: false }),
        p("Следующее исправление", "Next change"),
        p("рецензирование перейти правка", "review go to revision"),
        None,
    ),
    entry(
        Command::Edit(Action::NextRevision { back: true }),
        p("Предыдущее исправление", "Previous change"),
        p("рецензирование перейти правка", "review go to revision"),
        None,
    ),
    entry(
        Command::EditProtection,
        p("Ограничить правку…", "Restrict editing…"),
        p(
            "защита пароль только чтение формы снять",
            "protect password read only forms",
        ),
        None,
    ),
    entry(
        Command::JoinFile(Joining::Compare),
        p("Сравнить с файлом…", "Compare with a file…"),
        p(
            "сравнение версии отличия рецензирование",
            "differences versions review",
        ),
        None,
    ),
    entry(
        Command::JoinFile(Joining::Combine),
        p("Объединить с файлом…", "Combine with a file…"),
        p(
            "объединение исправления рецензенты",
            "merge changes reviewers",
        ),
        None,
    ),
    entry(
        Command::Review(ReviewView::Markup),
        p("Показать исправления", "Show changes"),
        p("вид рецензирование пометки", "view review markup"),
        None,
    ),
    entry(
        Command::Review(ReviewView::Final),
        p("Итоговый вид", "Final view"),
        p(
            "без исправлений все приняты рецензирование",
            "no markup all accepted review",
        ),
        None,
    ),
    entry(
        Command::Review(ReviewView::Original),
        p("Исходный вид", "Original view"),
        p(
            "до исправлений все отклонены рецензирование",
            "before changes all rejected review",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Style(None)),
        p("Сбросить стиль абзаца", "Reset paragraph style"),
        p("", ""),
        None,
    ),
    entry(
        Command::NewStyle,
        p("Новый стиль…", "New style…"),
        p(
            "создать по образцу абзац текст",
            "create from selection paragraph text",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Styling(StyleEdit::Adopt)),
        p(
            "Обновить стиль по абзацу",
            "Update style to match paragraph",
        ),
        p("изменить оформление образец", "modify formatting selection"),
        None,
    ),
    entry(
        Command::Edit(Action::Styling(StyleEdit::NumberHeadings(true))),
        p("Нумеровать заголовки", "Number headings"),
        p("1.1 1.1.1 главы разделы", "1.1 1.1.1 chapters sections"),
        None,
    ),
    entry(
        Command::Edit(Action::Styling(StyleEdit::NumberHeadings(false))),
        p("Убрать номера заголовков", "Remove heading numbers"),
        p("нумерация главы разделы", "numbering chapters sections"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Set(ListPreset::Dashes))),
        p("Список с тире", "Dashed list"),
        p("маркеры пункты", "bullets items"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Set(ListPreset::Checks))),
        p("Список с галочками", "Check mark list"),
        p("маркеры пункты", "bullets items"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Set(ListPreset::Parentheses))),
        p("Список 1) 2) 3)", "List 1) 2) 3)"),
        p("нумерация скобка", "numbering parenthesis"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Set(ListPreset::Russian))),
        p("Список а) б) в)", "List а) б) в)"),
        p("нумерация русские буквы", "numbering russian letters"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Set(ListPreset::Latin))),
        p("Список a) b) c)", "List a) b) c)"),
        p("нумерация латинские буквы", "numbering latin letters"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Set(ListPreset::Roman))),
        p("Список I. II. III.", "List I. II. III."),
        p("нумерация римские цифры", "numbering roman"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Set(ListPreset::Outline))),
        p("Многоуровневый список", "Multilevel list"),
        p("нумерация 1.1 1.1.1 договор", "numbering 1.1 1.1.1 outline"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Shift(1))),
        p("Понизить уровень списка", "Increase list level"),
        p("глубже вложенный пункт", "deeper nested item demote"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Shift(-1))),
        p("Повысить уровень списка", "Decrease list level"),
        p("выше пункт", "upper item promote"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Restart(1))),
        p("Начать нумерацию заново", "Restart numbering"),
        p("список сначала с единицы", "list from one"),
        None,
    ),
    entry(
        Command::Edit(Action::Listing(ListEdit::Continue)),
        p("Продолжить нумерацию", "Continue numbering"),
        p("список предыдущий", "list previous"),
        None,
    ),
];
