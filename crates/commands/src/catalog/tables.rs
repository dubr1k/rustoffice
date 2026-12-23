//! Строки, столбцы и ячейки таблиц.

use ro_documents::DocumentKind::{Sheets, Slides, Writer};
use ro_i18n::Phrase;

use super::{AT, CELL, FieldType, OperationInfo, field, same};

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "insert_rows",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Вставляет пустые строки на место названных: для «Итоги!3:4» — две строки перед третьей. Ссылки, таблицы, правила и диаграммы следуют за данными, оформление берётся у строки выше.",
            "Inserts empty rows in place of the named ones: \"Totals!3:4\" adds two rows before the third. References, tables, rules and charts follow the data, the look comes from the row above.",
        ),
        fields: &[field(
            "at",
            FieldType::Text,
            true,
            "строки, например Итоги!3:4, в DOCX t1/r2 или t1/r2:r3, на слайде s256/o4/r2",
            "rows, for example Totals!3:4, in DOCX t1/r2 or t1/r2:r3, on a slide s256/o4/r2",
        )],
        example: Phrase::new(
            r#"{"op":"insert_rows","at":"Итоги!3:4"}"#,
            r#"{"op":"insert_rows","at":"Totals!3:4"}"#,
        ),
    },
    OperationInfo {
        name: "delete_rows",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Удаляет строки вместе с содержимым. Ссылки на удалённые ячейки становятся #REF!.",
            "Deletes rows with their content. References to deleted cells become #REF!.",
        ),
        fields: &[field(
            "at",
            FieldType::Text,
            true,
            "строки, например Итоги!3:4, в DOCX t1/r2 или t1/r2:r3, на слайде s256/o4/r2",
            "rows, for example Totals!3:4, in DOCX t1/r2 or t1/r2:r3, on a slide s256/o4/r2",
        )],
        example: Phrase::new(
            r#"{"op":"delete_rows","at":"Итоги!3:4"}"#,
            r#"{"op":"delete_rows","at":"Totals!3:4"}"#,
        ),
    },
    OperationInfo {
        name: "insert_columns",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Вставляет пустые столбцы на место названных. Ширина и оформление берутся у столбца слева.",
            "Inserts empty columns in place of the named ones. The width and the look come from the column on the left.",
        ),
        fields: &[field(
            "at",
            FieldType::Text,
            true,
            "столбцы, например Итоги!B:C, в DOCX t1/c2 или t1/c2:c3, на слайде s256/o4/c2",
            "columns, for example Totals!B:C, in DOCX t1/c2 or t1/c2:c3, on a slide s256/o4/c2",
        )],
        example: Phrase::new(
            r#"{"op":"insert_columns","at":"Итоги!B:C"}"#,
            r#"{"op":"insert_columns","at":"Totals!B:C"}"#,
        ),
    },
    OperationInfo {
        name: "delete_columns",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Удаляет столбцы вместе с содержимым. Ссылки на удалённые ячейки становятся #REF!.",
            "Deletes columns with their content. References to deleted cells become #REF!.",
        ),
        fields: &[field(
            "at",
            FieldType::Text,
            true,
            "столбцы, например Итоги!B:C, в DOCX t1/c2 или t1/c2:c3, на слайде s256/o4/c2",
            "columns, for example Totals!B:C, in DOCX t1/c2 or t1/c2:c3, on a slide s256/o4/c2",
        )],
        example: Phrase::new(
            r#"{"op":"delete_columns","at":"Итоги!B:C"}"#,
            r#"{"op":"delete_columns","at":"Totals!B:C"}"#,
        ),
    },
    OperationInfo {
        name: "add_table",
        kinds: &[Writer, Slides],
        about: Phrase::new(
            "Кладёт на слайд таблицу со значениями, первая строка — заголовки. В DOCX ставит таблицу после абзаца, а если он пуст — перед ним.",
            "Puts a table with values on a slide, the first row holds the headings. In DOCX adds a table after the paragraph, or before it when it is empty.",
        ),
        fields: &[
            AT,
            field(
                "values",
                FieldType::Cells,
                true,
                "строки значений",
                "rows of values",
            ),
            field(
                "rect",
                FieldType::Rect,
                false,
                "место в пунктах, по умолчанию середина слайда, только PPTX",
                "place in points, the middle of the slide by default, PPTX only",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"add_table","at":"s257","values":[["Товар","Сумма"],["Бумага",50]]}"#,
            r#"{"op":"add_table","at":"s257","values":[["Item","Total"],["Paper",50]]}"#,
        ),
    },
    OperationInfo {
        name: "merge_cells",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Объединяет прямоугольник ячеек от at до to. В DOCX и PPTX текст собирается в первой, в XLSX остаются только её данные.",
            "Merges a rectangle of cells from at to to. In DOCX and PPTX the text is gathered in the first one, in XLSX only its data is kept.",
        ),
        fields: &[
            CELL,
            field(
                "to",
                FieldType::Text,
                true,
                "адрес последней ячейки",
                "address of the last cell",
            ),
            field(
                "discard",
                FieldType::Flag,
                false,
                "разрешить удаление данных остальных ячеек, только XLSX",
                "allow deleting the data of the other cells, XLSX only",
            ),
        ],
        example: same(r#"{"op":"merge_cells","at":"s257/o4/r1c1","to":"s257/o4/r1c2"}"#),
    },
    OperationInfo {
        name: "split_cell",
        kinds: &[Writer, Sheets, Slides],
        about: Phrase::new(
            "Разделяет объединённую ячейку таблицы.",
            "Splits a merged table cell.",
        ),
        fields: &[CELL],
        example: same(r#"{"op":"split_cell","at":"s257/o4/r1c1"}"#),
    },
];
