//! Команды книги.

use ro_sheets::{BorderSides, CellBorder, DateUnit, SeriesKind, VerticalAlign};

use super::{Command, Entry, Keys, entry, p};
use crate::actions::{Action, CellAction, Line, LineAction, SheetAction};

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::Edit(Action::Fill),
        p("Заполнить выделение", "Fill selection"),
        p("протянуть формулу вниз", "formula down autofill"),
        Some(Keys::primary("D")),
    ),
    entry(
        Command::Edit(Action::Series(SeriesKind::Auto)),
        p("Продолжить ряд", "Continue series"),
        p(
            "автозаполнение прогрессия последовательность нумерация",
            "autofill sequence numbering",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Series(SeriesKind::Linear(None))),
        p("Арифметический ряд", "Linear series"),
        p("прогрессия линейный шаг нумерация", "trend step numbering"),
        None,
    ),
    entry(
        Command::Edit(Action::Series(SeriesKind::Growth(None))),
        p("Геометрический ряд", "Growth series"),
        p("прогрессия экспонента", "trend exponential"),
        None,
    ),
    entry(
        Command::Edit(Action::Series(SeriesKind::Dates(DateUnit::Day, 1))),
        p("Ряд по дням", "Series by days"),
        p("даты календарь заполнить", "dates calendar fill"),
        None,
    ),
    entry(
        Command::Edit(Action::Series(SeriesKind::Dates(DateUnit::Weekday, 1))),
        p("Ряд по рабочим дням", "Series by weekdays"),
        p("даты календарь будни", "dates calendar workdays"),
        None,
    ),
    entry(
        Command::Edit(Action::Series(SeriesKind::Dates(DateUnit::Month, 1))),
        p("Ряд по месяцам", "Series by months"),
        p("даты календарь заполнить", "dates calendar fill"),
        None,
    ),
    entry(
        Command::Edit(Action::Series(SeriesKind::Dates(DateUnit::Year, 1))),
        p("Ряд по годам", "Series by years"),
        p("даты календарь заполнить", "dates calendar fill"),
        None,
    ),
    entry(
        Command::Edit(Action::Sort { descending: false }),
        p("Сортировать по возрастанию", "Sort ascending"),
        p("сортировка порядок строки а я", "order rows a z"),
        None,
    ),
    entry(
        Command::Edit(Action::Sort { descending: true }),
        p("Сортировать по убыванию", "Sort descending"),
        p("сортировка порядок строки я а", "order rows z a"),
        None,
    ),
    entry(
        Command::Edit(Action::FilterByCell),
        p("Фильтр по значению ячейки", "Filter by cell value"),
        p("отбор автофильтр строки", "autofilter rows"),
        None,
    ),
    entry(
        Command::Edit(Action::FilterBySelection),
        p(
            "Фильтр по выделенным значениям",
            "Filter by selected values",
        ),
        p(
            "отбор несколько столбцов строки",
            "autofilter multiple columns rows",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::FilterByMonth),
        p("Фильтр по месяцу", "Filter by month"),
        p("отбор даты месяцы", "autofilter dates months"),
        None,
    ),
    entry(
        Command::Edit(Action::FilterByQuarter),
        p("Фильтр по кварталу", "Filter by quarter"),
        p("отбор даты кварталы", "autofilter dates quarters"),
        None,
    ),
    entry(
        Command::FilterRule,
        p("Фильтр по условию", "Filter by condition"),
        p(
            "отбор больше меньше содержит первые среднее пустые",
            "autofilter greater less contains top average blank",
        ),
        None,
    ),
    entry(
        Command::WhatIf,
        p("Подбор параметра и сценарии…", "Goal seek and scenarios…"),
        p(
            "что если анализ результат формула варианты отчёт",
            "what-if analysis result formula variants report",
        ),
        None,
    ),
    entry(
        Command::ExternalData,
        p("Внешние данные…", "External data…"),
        p(
            "предпросмотр диапазона группировка данные из другой книги внешние связи импорт обновить разорвать подключения запросы power query модель",
            "range preview grouping data from another workbook external links import update break connections queries power query model",
        ),
        None,
    ),
    entry(
        Command::PowerQuery,
        p("Запросы Power Query…", "Power Query…"),
        p(
            "запрос язык m csv json файл объединить таблицы свернуть столбцы обновить загрузить получить данные",
            "query m language csv json file merge tables unpivot refresh load get data transform",
        ),
        None,
    ),
    entry(
        Command::DataModel,
        p("Модель данных и меры DAX…", "Data model and DAX measures…"),
        p(
            "power pivot dax мера связь таблиц вычисляемый столбец календарь отчёт сводная",
            "power pivot dax measure relationship calculated column calendar report pivot",
        ),
        None,
    ),
    entry(
        Command::ProtectSheet,
        p("Защитить лист…", "Protect sheet…"),
        p(
            "защита пароль структура книга закрыть ячейки снять",
            "protection password workbook structure lock cells unprotect",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::FilterByYear),
        p("Фильтр по году", "Filter by year"),
        p("отбор даты годы", "autofilter dates years"),
        None,
    ),
    entry(
        Command::Edit(Action::ClearFilter),
        p("Снять фильтр", "Clear filter"),
        p("показать все строки автофильтр", "show all rows autofilter"),
        None,
    ),
    entry(
        Command::FilterCalendar,
        p("Смешанный фильтр дат", "Mixed date filter"),
        p(
            "периоды день месяц квартал год календарь",
            "periods day month quarter year calendar",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::AddTable)),
        p("Создать таблицу", "Create table"),
        p(
            "форматировать как таблицу Excel стиль итоги",
            "format as table Excel style totals",
        ),
        Some(Keys::primary("T")),
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::AddPivot)),
        p("Создать сводную таблицу", "Create pivot table"),
        p(
            "сводная таблица pivot свод отчёт группировка итоги строки столбцы",
            "summary report group totals rows columns",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::RefreshPivots)),
        p("Обновить сводные таблицы", "Refresh pivot tables"),
        p(
            "сводная таблица pivot свод пересчитать источник",
            "summary recalculate source",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Sheet(SheetAction::Add)),
        p("Добавить лист", "Add sheet"),
        p("новый вставить вкладка", "new insert tab"),
        None,
    ),
    entry(
        Command::Edit(Action::Sheet(SheetAction::Copy)),
        p("Копировать лист", "Copy sheet"),
        p("дублировать вкладка копия", "duplicate tab"),
        None,
    ),
    entry(
        Command::Edit(Action::Sheet(SheetAction::Remove)),
        p("Удалить лист", "Delete sheet"),
        p("убрать вкладка", "remove tab"),
        None,
    ),
    entry(
        Command::Edit(Action::Sheet(SheetAction::Shift { forward: false })),
        p("Сдвинуть лист влево", "Move sheet left"),
        p("порядок переставить вкладка", "order reorder tab"),
        None,
    ),
    entry(
        Command::Edit(Action::Sheet(SheetAction::Shift { forward: true })),
        p("Сдвинуть лист вправо", "Move sheet right"),
        p("порядок переставить вкладка", "order reorder tab"),
        None,
    ),
    entry(
        Command::Edit(Action::Sheet(SheetAction::Hide)),
        p("Скрыть лист", "Hide sheet"),
        p("спрятать вкладка", "tab"),
        None,
    ),
    entry(
        Command::Edit(Action::Sheet(SheetAction::ShowAll)),
        p("Показать скрытые листы", "Show hidden sheets"),
        p("вернуть вкладка", "unhide tab"),
        None,
    ),
    entry(
        Command::RenameSheet,
        p("Переименовать лист", "Rename sheet"),
        p("имя название вкладка", "name title tab"),
        None,
    ),
    entry(
        Command::Edit(Action::Lines(LineAction::Freeze)),
        p("Закрепить области по ячейке", "Freeze panes at cell"),
        p(
            "шапка строки столбцы прокрутка",
            "header rows columns scroll",
        ),
        None,
    ),
    entry(
        Command::Edit(Action::Lines(LineAction::FreezeFirst(Line::Rows))),
        p("Закрепить первую строку", "Freeze top row"),
        p("шапка заголовок прокрутка области", "header scroll panes"),
        None,
    ),
    entry(
        Command::Edit(Action::Lines(LineAction::FreezeFirst(Line::Columns))),
        p("Закрепить первый столбец", "Freeze first column"),
        p("шапка заголовок прокрутка области", "header scroll panes"),
        None,
    ),
    entry(
        Command::Edit(Action::Lines(LineAction::Unfreeze)),
        p("Снять закрепление областей", "Unfreeze panes"),
        p("открепить шапка прокрутка", "header scroll"),
        None,
    ),
    entry(
        Command::Edit(Action::Lines(LineAction::Hide(Line::Rows))),
        p("Скрыть строки", "Hide rows"),
        p("спрятать убрать", ""),
        None,
    ),
    entry(
        Command::Edit(Action::Lines(LineAction::Hide(Line::Columns))),
        p("Скрыть столбцы", "Hide columns"),
        p("спрятать убрать колонки", ""),
        None,
    ),
    entry(
        Command::Edit(Action::Lines(LineAction::Show(Line::Rows))),
        p("Показать скрытые строки", "Show hidden rows"),
        p("вернуть отобразить", "unhide"),
        None,
    ),
    entry(
        Command::Edit(Action::Lines(LineAction::Show(Line::Columns))),
        p("Показать скрытые столбцы", "Show hidden columns"),
        p("вернуть отобразить колонки", "unhide"),
        None,
    ),
    entry(
        Command::Edit(Action::Recalculate),
        p("Пересчитать книгу", "Recalculate workbook"),
        p("формулы расчёт", "formulas calculate"),
        Some(Keys::plain("F9")),
    ),
    entry(
        Command::Edit(Action::Background(Some([255, 242, 204]))),
        p("Залить ячейки", "Fill cells with color"),
        p("фон цвет", "background"),
        None,
    ),
    entry(
        Command::Edit(Action::Background(None)),
        p("Убрать заливку", "Remove fill color"),
        p("фон цвет", "background"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Indent { more: true })),
        p("Увеличить отступ в ячейке", "Increase indent"),
        p("сдвиг вправо край", "shift right edge"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Indent { more: false })),
        p("Уменьшить отступ в ячейке", "Decrease indent"),
        p("сдвиг влево край", "shift left edge"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Wrap)),
        p("Перенос текста в ячейке", "Wrap text"),
        p("строки несколько", "lines multiple"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Vertical(VerticalAlign::Top))),
        p("По верхнему краю", "Align top"),
        p("выравнивание ячейка высота", "vertical cell"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Vertical(VerticalAlign::Center))),
        p("Посередине по высоте", "Align middle"),
        p("выравнивание ячейка высота", "vertical cell center"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Vertical(VerticalAlign::Bottom))),
        p("По нижнему краю", "Align bottom"),
        p("выравнивание ячейка высота", "vertical cell"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Borders {
            sides: BorderSides::All,
            line: Some(CellBorder::THIN),
        })),
        p("Все границы ячеек", "All cell borders"),
        p("рамка линии сетка", "frame lines grid"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Borders {
            sides: BorderSides::Outline,
            line: Some(CellBorder::THIN),
        })),
        p("Внешние границы ячеек", "Outside cell borders"),
        p("рамка линии контур", "frame lines outline"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Borders {
            sides: BorderSides::All,
            line: None,
        })),
        p("Убрать границы ячеек", "Remove cell borders"),
        p("рамка линии", "frame lines"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Merge { discard: false })),
        p("Объединить ячейки", "Merge cells"),
        p("соединить заголовок", "join title"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Merge { discard: true })),
        p(
            "Объединить, оставив данные первой ячейки",
            "Merge and keep the first cell only",
        ),
        p("соединить удалить остальные", "join discard others"),
        None,
    ),
    entry(
        Command::Edit(Action::Cells(CellAction::Split)),
        p("Разделить ячейки", "Split cells"),
        p("отменить объединение", "unmerge"),
        None,
    ),
];
