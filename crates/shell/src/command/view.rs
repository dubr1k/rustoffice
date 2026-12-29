//! Панели, масштаб, тема и язык.

use ro_i18n::Language;

use super::{Command, Entry, Keys, entry, p};
use crate::{Panel, Theme};

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::Palette,
        p("Палитра команд", "Command palette"),
        p("поиск все команды найти", "command search all commands"),
        Some(Keys::primary("P").shift()),
    ),
    entry(
        Command::Toggle(Panel::Outline),
        p("Структура", "Outline"),
        p(
            "левая панель оглавление листы",
            "left panel contents sheets",
        ),
        Some(Keys::primary("1")),
    ),
    entry(
        Command::Toggle(Panel::Inspector),
        p("Инспектор", "Inspector"),
        p("правая панель свойства", "right panel properties"),
        Some(Keys::primary("2")),
    ),
    entry(
        Command::Toggle(Panel::Assistant),
        p("Помощник", "Assistant"),
        p("ии модель нейросеть", "ai model"),
        Some(Keys::primary("3")),
    ),
    entry(
        Command::Toggle(Panel::Macros),
        p("Код VBA", "VBA code"),
        p(
            "макросы модули формы скрипт visual basic",
            "macros modules forms script visual basic",
        ),
        Some(Keys::plain("F11").alt()),
    ),
    entry(
        Command::RecordMacro,
        p("Запись макроса", "Record macro"),
        p(
            "записать действия код vba остановить запись",
            "record actions vba code stop recording",
        ),
        None,
    ),
    entry(
        Command::ShareWithAgents,
        p("Доступ агента к вкладке", "Agent access to the tab"),
        p(
            "ии внешний агент mcp разрешить",
            "ai external agent mcp allow share",
        ),
        None,
    ),
    entry(
        Command::Focus,
        p("Режим фокусировки", "Focus mode"),
        p("скрыть панели", "hide panels"),
        Some(Keys::primary("F").shift()),
    ),
    entry(
        Command::FormattingMarks,
        p(
            "Показать или скрыть знаки форматирования",
            "Show or hide formatting marks",
        ),
        p(
            "¶ непечатаемые символы абзац пробелы",
            "¶ nonprinting characters spaces",
        ),
        Some(Keys::primary("8").shift()),
    ),
    entry(
        Command::Interface(crate::Interface::Compact),
        p("Компактный интерфейс", "Compact interface"),
        p("панель вид", "toolbar layout"),
        None,
    ),
    entry(
        Command::Interface(crate::Interface::Standard),
        p("Стандартный интерфейс", "Standard interface"),
        p("панель вид классический", "toolbar layout classic"),
        None,
    ),
    entry(
        Command::Interface(crate::Interface::Ribbon),
        p("Вкладочный интерфейс", "Tabbed interface"),
        p("лента вид панель", "ribbon toolbar layout"),
        None,
    ),
    entry(
        Command::MarkMistakes,
        p("Подчёркивать ошибки", "Underline mistakes"),
        p(
            "правописание орфография опечатки",
            "spelling typos squiggles",
        ),
        None,
    ),
    entry(
        Command::ZoomIn,
        p("Увеличить", "Zoom in"),
        p("масштаб", "scale"),
        Some(Keys::primary("=")),
    ),
    entry(
        Command::ZoomOut,
        p("Уменьшить", "Zoom out"),
        p("масштаб", "scale"),
        Some(Keys::primary("-")),
    ),
    entry(
        Command::ZoomReset,
        p("Масштаб 100 %", "Zoom 100%"),
        p("исходный", "reset"),
        Some(Keys::primary("0")),
    ),
    entry(
        Command::Theme(Theme::System),
        p("Тема как в системе", "System theme"),
        p("оформление цвета", "appearance colors"),
        None,
    ),
    entry(
        Command::Theme(Theme::Light),
        p("Светлая тема", "Light theme"),
        p("оформление цвета", "appearance colors"),
        None,
    ),
    entry(
        Command::Theme(Theme::Dark),
        p("Тёмная тема", "Dark theme"),
        p("оформление цвета ночь", "appearance colors night"),
        None,
    ),
    entry(
        Command::Theme(Theme::Contrast),
        p("Контрастная тема", "High contrast theme"),
        p("оформление доступность", "appearance accessibility"),
        None,
    ),
    entry(
        Command::ReviewTools,
        p("Рецензирование", "Review"),
        p(
            "панель исправлений обсуждения",
            "track changes discussions toolbar",
        ),
        None,
    ),
    entry(
        Command::ReviewSettings,
        p("Настройки рецензирования…", "Review settings…"),
        p(
            "автор имя подпись примечаний",
            "author name signature comments",
        ),
        None,
    ),
    entry(
        Command::Discussion,
        p("Обсуждения", "Discussions"),
        p(
            "примечания пометки рецензирование",
            "comments annotations review",
        ),
        None,
    ),
    entry(
        Command::EditJournal,
        p("Правки с открытия", "Edits since opening"),
        p("журнал изменений", "edit log"),
        None,
    ),
    entry(
        Command::Updates,
        p("Обновления RustOffice", "RustOffice Updates"),
        p(
            "скачать проверить версия установить github",
            "check version download install github",
        ),
        None,
    ),
    entry(
        Command::EditorTint,
        p("Цвет окна по редактору", "Tint window by editor"),
        p(
            "тема оформление цветные панели вкладки",
            "theme appearance color tabs",
        ),
        None,
    ),
    entry(
        Command::Language(Language::Russian),
        p("Русский язык", "Russian"),
        p("russian интерфейс", "русский interface language"),
        None,
    ),
    entry(
        Command::Language(Language::English),
        p("Английский язык", "English"),
        p("english интерфейс", "английский interface language"),
        None,
    ),
    entry(
        Command::Quit,
        p("Выйти", "Quit"),
        p("закрыть программу", "exit"),
        Some(Keys::primary("Q")),
    ),
];
