//! Операции Markdown.

use ro_documents::DocumentKind::Markdown;
use ro_i18n::Phrase;

use super::{AT, FieldType, OperationInfo, field, same};

pub(super) const OPERATIONS: &[OperationInfo] = &[OperationInfo {
    name: "set_task",
    kinds: &[Markdown],
    about: Phrase::new(
        "Отмечает задачу списка выполненной или снимает отметку.",
        "Checks or unchecks a task list item.",
    ),
    fields: &[
        AT,
        field("done", FieldType::Flag, true, "выполнена", "done"),
    ],
    example: same(r#"{"op":"set_task","at":"t1","done":true}"#),
}];
