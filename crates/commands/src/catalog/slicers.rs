//! Срезы книг.

use ro_documents::DocumentKind::Sheets;
use ro_i18n::Phrase;

use super::{AT, Field, FieldType, OperationInfo, field};

const NAME: Field = field(
    "name",
    FieldType::Text,
    false,
    "заголовок среза",
    "the caption of the slicer",
);
const COLUMNS: Field = field(
    "columns",
    FieldType::Integer,
    false,
    "во сколько столбцов стоят кнопки",
    "how many columns the buttons take",
);
const TO: Field = field(
    "to",
    FieldType::Text,
    false,
    "ячейка левого верхнего угла",
    "the cell of the top left corner",
);

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "create_slicer",
        kinds: &[Sheets],
        about: Phrase::new(
            "Ставит срез: кнопки со значениями поля сводной. Поле может не стоять ни на одной оси. Без to срез встаёт справа от сводной.",
            "Adds a slicer: buttons with the items of a pivot field. The field may be on no axis. Without to the slicer goes to the right of the pivot table.",
        ),
        fields: &[
            field(
                "at",
                FieldType::Text,
                true,
                "имя сводной или ячейка в ней",
                "the name of the pivot table or a cell inside it",
            ),
            field(
                "field",
                FieldType::Text,
                true,
                "заголовок столбца источника",
                "a heading of the source",
            ),
            TO,
            NAME,
            COLUMNS,
        ],
        example: Phrase::new(
            r#"{"op":"create_slicer","at":"По городам","field":"Год"}"#,
            r#"{"op":"create_slicer","at":"By city","field":"Year"}"#,
        ),
    },
    OperationInfo {
        name: "set_slicer",
        kinds: &[Sheets],
        about: Phrase::new(
            "Выбирает значения среза, меняет его сводные, вид и место. Адрес перечисляет inspect, удаляет срез delete.",
            "Picks the values of a slicer, changes its pivot tables, look and place. inspect lists the address, delete removes the slicer.",
        ),
        fields: &[
            AT,
            field(
                "selected",
                FieldType::Names,
                false,
                "все показанные значения, пустой список показывает все",
                "all shown values, an empty list shows everything",
            ),
            field(
                "pivots",
                FieldType::Names,
                false,
                "имена всех сводных среза, у них общие данные",
                "the names of all pivot tables of the slicer, they share their data",
            ),
            NAME,
            COLUMNS,
            field(
                "header",
                FieldType::Flag,
                false,
                "показывать заголовок",
                "show the caption",
            ),
            field(
                "style",
                FieldType::Text,
                false,
                "Light1–Light6 или Dark1–Dark6",
                "Light1 to Light6 or Dark1 to Dark6",
            ),
            TO,
            field(
                "width",
                FieldType::Number,
                false,
                "ширина в пунктах, вместе с height",
                "width in points, together with height",
            ),
            field(
                "height",
                FieldType::Number,
                false,
                "высота в пунктах, вместе с width",
                "height in points, together with width",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"set_slicer","at":"Отчёт/slicer1","selected":["2026"]}"#,
            r#"{"op":"set_slicer","at":"Report/slicer1","selected":["2026"]}"#,
        ),
    },
];
