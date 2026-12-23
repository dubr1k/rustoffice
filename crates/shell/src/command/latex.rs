//! Команды LaTeX.

use super::{Command, Entry, Keys, entry, p};

pub(super) const ENTRIES: &[Entry] = &[
    entry(
        Command::ShowPages,
        p("Собранные страницы рядом", "Typeset pages alongside"),
        p(
            "собрать предпросмотр страницы pdf",
            "build compile preview pages pdf",
        ),
        None,
    ),
    entry(
        Command::FollowName,
        p("Перейти к определению", "Go to definition"),
        p(
            "метка ссылка источник файл проекта",
            "label reference source project file",
        ),
        Some(Keys::plain("F12")),
    ),
];
