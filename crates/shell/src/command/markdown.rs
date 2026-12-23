//! Команды Markdown.

use super::{Command, Entry, Keys, entry, p};
use crate::actions::Action;

pub(super) const ENTRIES: &[Entry] = &[entry(
    Command::Edit(Action::ToggleTask),
    p("Отметить задачу", "Toggle task"),
    p("галочка список дел", "checkbox to do"),
    Some(Keys::primary("Enter")),
)];
