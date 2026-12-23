//! Правка кода VBA. Запуска в каталоге нет намеренно.

use ro_documents::DocumentKind::{Sheets, Slides, Writer};
use ro_i18n::Phrase;

use super::{Field, FieldType, OperationInfo, field, same};

const MODULE: Field = field(
    "module",
    FieldType::Text,
    true,
    "имя модуля из macros в inspect",
    "the module name from macros in inspect",
);

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "set_macro",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Записывает код VBA. Модуля с новым именем ещё нет — он создаётся, проект тоже. С lines заменяются только эти строки. Код не запускается. Документ с макросами сохраняется как docm, xlsm или pptm.",
            "Writes VBA code. A module with a new name is created, and so is the project. With lines only those lines are replaced. The code is not run. A document with macros is saved as docm, xlsm or pptm.",
        ),
        fields: &[
            MODULE,
            field("code", FieldType::Text, true, "текст кода", "the code text"),
            field(
                "lines",
                FieldType::Text,
                false,
                "заменяемые строки, например 10:20",
                "the lines to replace, for example 10:20",
            ),
            field(
                "kind",
                FieldType::Choice(&["module", "class"]),
                false,
                "вид нового модуля, по умолчанию module",
                "the kind of a new module, module by default",
            ),
        ],
        example: same(
            r#"{"op":"set_macro","module":"Module1","code":"Sub Hello()\n    MsgBox \"Hello\"\nEnd Sub"}"#,
        ),
    },
    OperationInfo {
        name: "rename_macro",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Переименовывает модуль VBA. Обращения к нему в коде не меняются.",
            "Renames a VBA module. References to it in the code stay as they are.",
        ),
        fields: &[
            MODULE,
            field("name", FieldType::Text, true, "новое имя", "the new name"),
        ],
        example: same(r#"{"op":"rename_macro","module":"Module1","name":"Report"}"#),
    },
    OperationInfo {
        name: "delete_macro",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Удаляет модуль VBA. Звёздочка в module убирает весь проект, и документ снова сохраняется без макросов.",
            "Deletes a VBA module. An asterisk in module removes the whole project, and the document is saved without macros again.",
        ),
        fields: &[MODULE],
        example: same(r#"{"op":"delete_macro","module":"Module1"}"#),
    },
];
