//! Операции Markdown.

use ro_documents::DocumentKind::Markdown;
use ro_i18n::Phrase;

use super::{AT, Field, FieldType, OperationInfo, field, same};

const TABLE: Field = field(
    "at",
    FieldType::Text,
    true,
    "номер строки заголовка GFM с единицы",
    "one-based GFM header line number",
);
const ROW: Field = field(
    "row",
    FieldType::Integer,
    true,
    "строка таблицы с единицы, включая заголовок",
    "one-based table row including the header",
);
const COLUMN: Field = field(
    "column",
    FieldType::Integer,
    true,
    "столбец с единицы",
    "one-based column",
);
const TEXT: Field = field(
    "text",
    FieldType::Text,
    true,
    "одна строка Markdown",
    "single line of Markdown",
);
const BEFORE: Field = field(
    "before",
    FieldType::Flag,
    false,
    "вставить перед, по умолчанию после",
    "insert before, defaults to after",
);
const ALIGNMENT: Field = field(
    "alignment",
    FieldType::Choice(&["none", "left", "center", "right"]),
    true,
    "выравнивание",
    "alignment",
);
pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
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
    },
    OperationInfo {
        name: "insert_gfm_table",
        kinds: &[Markdown],
        about: Phrase::new(
            "Вставляет таблицу GFM после строки исходника.",
            "Inserts a GFM table after a source line.",
        ),
        fields: &[
            AT,
            field(
                "rows",
                FieldType::Integer,
                true,
                "строки с заголовком",
                "rows including header",
            ),
            field("columns", FieldType::Integer, true, "столбцы", "columns"),
        ],
        example: same(r#"{"op":"insert_gfm_table","at":"1","rows":3,"columns":2}"#),
    },
    OperationInfo {
        name: "set_gfm_cell",
        kinds: &[Markdown],
        about: Phrase::new(
            "Меняет ячейку GFM и экранирует вертикальные черты.",
            "Sets a GFM cell and escapes pipes.",
        ),
        fields: &[TABLE, ROW, COLUMN, TEXT],
        example: same(r#"{"op":"set_gfm_cell","at":"3","row":2,"column":1,"text":"50"}"#),
    },
    OperationInfo {
        name: "insert_gfm_row",
        kinds: &[Markdown],
        about: Phrase::new(
            "Вставляет пустую строку данных GFM.",
            "Inserts an empty GFM data row.",
        ),
        fields: &[TABLE, ROW, BEFORE],
        example: same(r#"{"op":"insert_gfm_row","at":"3","row":2,"before":false}"#),
    },
    OperationInfo {
        name: "delete_gfm_row",
        kinds: &[Markdown],
        about: Phrase::new("Удаляет строку данных GFM.", "Deletes a GFM data row."),
        fields: &[TABLE, ROW],
        example: same(r#"{"op":"delete_gfm_row","at":"3","row":2}"#),
    },
    OperationInfo {
        name: "insert_gfm_column",
        kinds: &[Markdown],
        about: Phrase::new(
            "Вставляет пустой столбец GFM.",
            "Inserts an empty GFM column.",
        ),
        fields: &[TABLE, COLUMN, BEFORE],
        example: same(r#"{"op":"insert_gfm_column","at":"3","column":1,"before":false}"#),
    },
    OperationInfo {
        name: "delete_gfm_column",
        kinds: &[Markdown],
        about: Phrase::new(
            "Удаляет столбец GFM, кроме последнего.",
            "Deletes a GFM column except the sole remaining one.",
        ),
        fields: &[TABLE, COLUMN],
        example: same(r#"{"op":"delete_gfm_column","at":"3","column":1}"#),
    },
    OperationInfo {
        name: "align_gfm_column",
        kinds: &[Markdown],
        about: Phrase::new(
            "Меняет выравнивание столбца GFM.",
            "Changes GFM column alignment.",
        ),
        fields: &[TABLE, COLUMN, ALIGNMENT],
        example: same(r#"{"op":"align_gfm_column","at":"3","column":1,"alignment":"right"}"#),
    },
];
