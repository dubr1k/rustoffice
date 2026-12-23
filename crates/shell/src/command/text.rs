//! Оформление текста, списки, строки и столбцы.

use super::{Command, Entry, Keys, entry, p};
use crate::actions::{Action, Align, Line, ListKind};

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::Edit(Action::Bold),
        p("Полужирный", "Bold"),
        p("жирный шрифт", "font weight"),
        Some(Keys::primary("B")),
    ),
    entry(
        Command::Edit(Action::Italic),
        p("Курсив", "Italic"),
        p("наклонный шрифт", "slanted font"),
        Some(Keys::primary("I")),
    ),
    entry(
        Command::Edit(Action::Underline),
        p("Подчёркнутый", "Underline"),
        p("шрифт линия", "font line"),
        Some(Keys::primary("U")),
    ),
    entry(
        Command::Edit(Action::Strike),
        p("Зачёркнутый", "Strikethrough"),
        p("перечеркнуть", "strike"),
        None,
    ),
    entry(
        Command::Edit(Action::Heading(0)),
        p("Обычный текст", "Normal text"),
        p("абзац стиль", "paragraph style"),
        Some(Keys::primary("0").alt()),
    ),
    entry(
        Command::Edit(Action::Heading(1)),
        p("Заголовок 1", "Heading 1"),
        p("стиль раздел", "style section"),
        Some(Keys::primary("1").alt()),
    ),
    entry(
        Command::Edit(Action::Heading(2)),
        p("Заголовок 2", "Heading 2"),
        p("стиль подраздел", "style section"),
        Some(Keys::primary("2").alt()),
    ),
    entry(
        Command::Edit(Action::Heading(3)),
        p("Заголовок 3", "Heading 3"),
        p("стиль пункт", "style section"),
        Some(Keys::primary("3").alt()),
    ),
    entry(
        Command::Edit(Action::Align(Align::Start)),
        p("По левому краю", "Align left"),
        p("выравнивание", "alignment"),
        Some(Keys::primary("L")),
    ),
    entry(
        Command::Edit(Action::Align(Align::Center)),
        p("По центру", "Center"),
        p("выравнивание середина", "alignment middle"),
        Some(Keys::primary("E")),
    ),
    entry(
        Command::Edit(Action::Align(Align::End)),
        p("По правому краю", "Align right"),
        p("выравнивание", "alignment"),
        Some(Keys::primary("R")),
    ),
    entry(
        Command::Edit(Action::Align(Align::Justify)),
        p("По ширине", "Justify"),
        p("выравнивание", "alignment"),
        Some(Keys::primary("J")),
    ),
    entry(
        Command::Edit(Action::List(ListKind::Bullets)),
        p("Маркированный список", "Bulleted list"),
        p("пункты точки", "items bullets"),
        None,
    ),
    entry(
        Command::Edit(Action::List(ListKind::Numbers)),
        p("Нумерованный список", "Numbered list"),
        p("пункты номера", "items numbers"),
        None,
    ),
    entry(
        Command::Edit(Action::List(ListKind::None)),
        p("Убрать список", "Remove list"),
        p("", ""),
        None,
    ),
    entry(
        Command::Edit(Action::Insert(Line::Rows)),
        p("Вставить строки выше", "Insert rows above"),
        p("добавить таблица", "add table"),
        None,
    ),
    entry(
        Command::Edit(Action::Insert(Line::Columns)),
        p("Вставить столбцы слева", "Insert columns to the left"),
        p("добавить колонки таблица", "add table"),
        None,
    ),
    entry(
        Command::Edit(Action::Remove(Line::Rows)),
        p("Удалить строки", "Delete rows"),
        p("убрать таблица", "remove table"),
        None,
    ),
    entry(
        Command::Edit(Action::Remove(Line::Columns)),
        p("Удалить столбцы", "Delete columns"),
        p("убрать колонки таблица", "remove table"),
        None,
    ),
];
