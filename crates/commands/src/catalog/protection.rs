//! Защита листов и структуры книги.

use ro_documents::DocumentKind::Sheets;
use ro_i18n::Phrase;

use super::{Field, FieldType, OperationInfo, field, same};

const SHEET: Field = field("at", FieldType::Text, true, "имя листа", "the sheet name");
const NEW: Field = field(
    "password",
    FieldType::Text,
    false,
    "пароль для снятия, без него защиту снимет любой",
    "password to lift it; without one anybody can",
);
const KNOWN: Field = field(
    "password",
    FieldType::Text,
    false,
    "пароль, если он задан",
    "password, if one is set",
);

const ACTIONS: &[&str] = &[
    "select_locked",
    "select_unlocked",
    "format_cells",
    "format_columns",
    "format_rows",
    "insert_columns",
    "insert_rows",
    "insert_links",
    "delete_columns",
    "delete_rows",
    "sort",
    "filter",
    "pivots",
    "objects",
    "scenarios",
];

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "protect_sheet",
        kinds: &[Sheets],
        about: Phrase::new(
            "Защищает лист: закрытые ячейки не меняются. По умолчанию закрыты все, открывает их format с locked: false до защиты. Это не шифрование.",
            "Protects a sheet: locked cells cannot be changed. All cells are locked by default, open some with format and locked: false before protecting. This is not encryption.",
        ),
        fields: &[
            SHEET,
            field(
                "allow",
                FieldType::Choices(ACTIONS),
                false,
                "что останется разрешённым, без поля только выделение ячеек",
                "what stays allowed, only selecting cells when omitted",
            ),
            NEW,
        ],
        example: Phrase::new(
            r#"{"op":"protect_sheet","at":"Итоги","allow":["select_unlocked","sort"]}"#,
            r#"{"op":"protect_sheet","at":"Totals","allow":["select_unlocked","sort"]}"#,
        ),
    },
    OperationInfo {
        name: "unprotect_sheet",
        kinds: &[Sheets],
        about: Phrase::new(
            "Снимает защиту листа. Делай это, только если об этом попросил пользователь.",
            "Unprotects a sheet. Do it only when the user asks for it.",
        ),
        fields: &[SHEET, KNOWN],
        example: Phrase::new(
            r#"{"op":"unprotect_sheet","at":"Итоги"}"#,
            r#"{"op":"unprotect_sheet","at":"Totals"}"#,
        ),
    },
    OperationInfo {
        name: "protect_structure",
        kinds: &[Sheets],
        about: Phrase::new(
            "Запрещает добавлять, удалять, переименовывать, скрывать и переставлять листы книги.",
            "Forbids adding, deleting, renaming, hiding and moving the sheets of the workbook.",
        ),
        fields: &[NEW],
        example: same(r#"{"op":"protect_structure"}"#),
    },
    OperationInfo {
        name: "unprotect_structure",
        kinds: &[Sheets],
        about: Phrase::new(
            "Снимает защиту структуры книги. Делай это, только если об этом попросил пользователь.",
            "Unprotects the workbook structure. Do it only when the user asks for it.",
        ),
        fields: &[KNOWN],
        example: same(r#"{"op":"unprotect_structure"}"#),
    },
];
