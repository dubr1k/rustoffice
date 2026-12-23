//! Данные из других книг.

use ro_documents::DocumentKind::Sheets;
use ro_i18n::Phrase;

use super::{Field, FieldType, OperationInfo, field};

const WORKBOOK: Field = field(
    "workbook",
    FieldType::Text,
    true,
    "путь к книге-источнику в разрешённой папке",
    "path to the source workbook in an allowed folder",
);
const REVISION: Field = field(
    "source_revision",
    FieldType::Text,
    true,
    "ревизия источника из inspect",
    "the revision of the source from inspect",
);
const LINK: Field = field(
    "at",
    FieldType::Text,
    true,
    "адрес связи из inspect, например book:1",
    "the address of the link from inspect, such as book:1",
);

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "import_cells",
        kinds: &[Sheets],
        about: Phrase::new(
            "Вставляет диапазон другой книги начиная с ячейки at: значениями или, если linked, формулами со связью. Источник читается один раз и не меняется.",
            "Inserts a range of another workbook from the cell at: as values or, with linked, as linked formulas. The source is read once and does not change.",
        ),
        fields: &[
            field(
                "at",
                FieldType::Text,
                true,
                "левая верхняя ячейка места вставки",
                "the top left cell of the place",
            ),
            WORKBOOK,
            REVISION,
            field(
                "from",
                FieldType::Text,
                true,
                "диапазон источника с именем листа",
                "the source range with its sheet name",
            ),
            field(
                "linked",
                FieldType::Flag,
                false,
                "оставить связь с источником",
                "keep a link to the source",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"import_cells","at":"Данные!A5","workbook":"/data/rates.xlsx","source_revision":"REVISION","from":"Курсы!A1:B9","linked":true}"#,
            r#"{"op":"import_cells","at":"Data!A5","workbook":"/data/rates.xlsx","source_revision":"REVISION","from":"Rates!A1:B9","linked":true}"#,
        ),
    },
    OperationInfo {
        name: "update_link",
        kinds: &[Sheets],
        about: Phrase::new(
            "Обновляет сохранённые значения связи из указанной книги и пересчитывает зависимые формулы. С relink связь дальше ведёт к этому файлу.",
            "Refreshes the saved values of a link from the given workbook and recalculates dependent formulas. With relink the link points to this file from now on.",
        ),
        fields: &[
            LINK,
            WORKBOOK,
            REVISION,
            field(
                "relink",
                FieldType::Flag,
                false,
                "записать в связь путь этого файла",
                "store the path of this file in the link",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"update_link","at":"book:1","workbook":"/data/rates.xlsx","source_revision":"REVISION"}"#,
            r#"{"op":"update_link","at":"book:1","workbook":"/data/rates.xlsx","source_revision":"REVISION"}"#,
        ),
    },
    OperationInfo {
        name: "break_link",
        kinds: &[Sheets],
        about: Phrase::new(
            "Заменяет формулы со связью их текущими значениями и убирает связь.",
            "Replaces formulas that use the link with their current values and removes the link.",
        ),
        fields: &[LINK],
        example: Phrase::new(
            r#"{"op":"break_link","at":"book:1"}"#,
            r#"{"op":"break_link","at":"book:1"}"#,
        ),
    },
];
