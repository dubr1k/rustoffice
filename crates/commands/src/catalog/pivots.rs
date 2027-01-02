//! Сводные таблицы книг.

use ro_documents::DocumentKind::Sheets;
use ro_i18n::Phrase;

use super::{AT, Field, FieldType, OperationInfo, field};
use crate::pivot::{LAYOUTS, SORTS};

const ROWS: Field = field(
    "rows",
    FieldType::Names,
    false,
    "заголовки столбцов источника для строк, внешнее поле первое",
    "source headings for the rows, the outer field first",
);
const COLUMNS: Field = field(
    "columns",
    FieldType::Names,
    false,
    "заголовки столбцов источника для столбцов",
    "source headings for the columns",
);
const FILTERS: Field = field(
    "filters",
    FieldType::Names,
    false,
    "поля фильтра над сводной",
    "filter fields above the pivot table",
);
const VALUES: Field = field(
    "values",
    FieldType::PivotValues,
    false,
    "итоги: field и, если нужно, total, show, name, number_format. Без total числа складываются, остальное считается. Для percent_of, difference_from, percent_difference_from, running_total и percent_running_total base_field — поле на оси, base_item — его значение, previous или next",
    "totals: field and, when needed, total, show, name, number_format. Without total numbers are summed and the rest is counted. For percent_of, difference_from, percent_difference_from, running_total and percent_running_total base_field is a field on an axis, base_item is its item, previous or next",
);
const ON_ROWS: Field = field(
    "values_on_rows",
    FieldType::Flag,
    false,
    "несколько значений друг под другом",
    "several values one below another",
);
const LAYOUT: Field = field(
    "layout",
    FieldType::Choice(LAYOUTS),
    false,
    "подписи строк: в одном столбце, по столбцам с итогом над группой или под ней",
    "row labels: in one column, in separate columns with the total above the group or below it",
);

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "create_pivot",
        kinds: &[Sheets],
        about: Phrase::new(
            "Строит сводную таблицу по таблице Excel, диапазону с заголовками или модели данных. Занятые ячейки она не закрывает. Поля модели пишутся как Таблица[Столбец] и [Мера].",
            "Builds a pivot table from an Excel table, a range with headings or the data model. It never covers filled cells. Model fields are written as Table[Column] and [Measure].",
        ),
        fields: &[
            field(
                "at",
                FieldType::Text,
                true,
                "источник: имя таблицы или диапазона, диапазон, ячейка заполненной области, ThisWorkbookDataModel или имя сводной Excel по модели: по ней строится такая же",
                "the source: a table name, a range, a cell of a filled area or ThisWorkbookDataModel",
            ),
            field(
                "to",
                FieldType::Text,
                false,
                "левая верхняя ячейка, без неё создаётся новый лист",
                "the top left cell, a new sheet is added without it",
            ),
            field(
                "name",
                FieldType::Text,
                false,
                "имя сводной, по умолчанию свободное",
                "the name of the pivot table, a free one by default",
            ),
            ROWS,
            COLUMNS,
            FILTERS,
            VALUES,
            ON_ROWS,
            LAYOUT,
        ],
        example: Phrase::new(
            r#"{"op":"create_pivot","at":"Продажи","name":"По городам","rows":["Город"],"columns":["Год"],"values":[{"field":"Сумма","total":"sum"}]}"#,
            r#"{"op":"create_pivot","at":"Sales","name":"By city","rows":["City"],"columns":["Year"],"values":[{"field":"Amount","total":"sum"}]}"#,
        ),
    },
    OperationInfo {
        name: "set_pivot",
        kinds: &[Sheets],
        about: Phrase::new(
            "Меняет сводную таблицу и перечитывает её источник. at — имя сводной или ячейка в ней. Списки rows, columns, filters и values задаются целиком, не указанное остаётся прежним.",
            "Changes a pivot table and reads its source again. at is its name or a cell inside it. The lists rows, columns, filters and values are given in full, omitted properties stay as they are.",
        ),
        fields: &[
            AT,
            field("name", FieldType::Text, false, "новое имя", "new name"),
            field(
                "source",
                FieldType::Text,
                false,
                "новый источник: таблица или диапазон",
                "the new source: a table or a range",
            ),
            ROWS,
            COLUMNS,
            FILTERS,
            VALUES,
            ON_ROWS,
            LAYOUT,
            field(
                "row_totals",
                FieldType::Flag,
                false,
                "общий итог справа",
                "the grand total on the right",
            ),
            field(
                "subtotals_below",
                FieldType::Flag,
                false,
                "итоги групп под ними, а не в заголовках",
                "subtotals below the groups instead of in their headers",
            ),
            field(
                "empty_as",
                FieldType::Text,
                false,
                "что стоит в пустых итогах, например 0",
                "what empty totals show, such as 0",
            ),
            field(
                "merge_labels",
                FieldType::Flag,
                false,
                "объединяет ячейки подписей групп, на строках — в форме tabular",
                "merges the cells of group labels, on rows in the tabular form",
            ),
            field(
                "repeat_labels",
                FieldType::Flag,
                false,
                "подписи внешних групп в каждой строке, кроме формы compact",
                "outer labels on every row, except in the compact form",
            ),
            field(
                "column_totals",
                FieldType::Flag,
                false,
                "общий итог снизу",
                "the grand total at the bottom",
            ),
            field(
                "style",
                FieldType::Text,
                false,
                "Light1–Light28, Medium1–Medium28, Dark1–Dark28 или none",
                "Light1 to Light28, Medium1 to Medium28, Dark1 to Dark28 or none",
            ),
            field(
                "field",
                FieldType::Text,
                false,
                "поле для hidden, collapsed, sort, filter, subtotal и subtotals",
                "the field for hidden, collapsed, sort, filter, subtotal and subtotals",
            ),
            field(
                "hidden",
                FieldType::Names,
                false,
                "все скрытые значения поля, пустой список показывает все",
                "all hidden items of the field, an empty list shows everything",
            ),
            field(
                "collapsed",
                FieldType::Names,
                false,
                "все свёрнутые группы поля",
                "all collapsed groups of the field",
            ),
            field(
                "sort",
                FieldType::Choice(SORTS),
                false,
                "порядок значений поля",
                "the order of the items of the field",
            ),
            field(
                "sort_by",
                FieldType::Text,
                false,
                "имя значения сводной, по итогам которого стоят группы",
                "the name of the pivot value whose totals set the order",
            ),
            field(
                "subtotal",
                FieldType::Flag,
                false,
                "итоги групп поля",
                "subtotals of the field",
            ),
            field(
                "filter",
                FieldType::PivotFilter,
                false,
                "отбор групп поля: по подписи, отрезку времени (this_month), по итогу measure или первые value групп. none снимает его",
                "condition on the groups of the field: by label, by period (this_month), by the total of measure, or the top value groups. none removes it",
            ),
            field(
                "subtotals",
                FieldType::Names,
                false,
                "свои функции итогов групп, как total в values, пустой список убирает их",
                "own functions of the group totals, same names as total in values, empty resets",
            ),
            field(
                "group",
                FieldType::Names,
                false,
                "группы дат поля: years, quarters, months, days, hours, minutes, seconds, пустой список снимает их. Новые поля называются «Годы (Дата)»",
                "date groups of the field: years, quarters, months, days, hours, minutes, seconds, an empty list removes them. New fields are named like Years (Date)",
            ),
            field(
                "join",
                FieldType::PivotJoin,
                false,
                "собирает значения поля в группу, новое поле называется Город2",
                "puts items of the field into one group, the new field is named like City2",
            ),
            field(
                "release",
                FieldType::Names,
                false,
                "разбирает ручные группы с этими подписями, пустой список — все",
                "ungroups the manual groups with these labels, an empty list means all",
            ),
            field(
                "ranges",
                FieldType::PivotRanges,
                false,
                "складывает числа в диапазоны шириной step, даты — по step дней, 0 снимает их",
                "puts numbers into ranges of width step, dates into groups of step days, 0 removes them",
            ),
            field(
                "formula",
                FieldType::Text,
                false,
                "создаёт вычисляемое поле с именем field: формула по-английски над суммами полей, например 'Цена за шт'*0.2, пустая убирает поле",
                "makes a calculated field named field: a formula over the sums of fields, such as 'Unit price'*0.2, empty removes the field",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"set_pivot","at":"По городам","filters":["Год"],"field":"Город","hidden":["Тверь"],"sort":"descending"}"#,
            r#"{"op":"set_pivot","at":"By city","filters":["Year"],"field":"City","hidden":["Tver"],"sort":"descending"}"#,
        ),
    },
    OperationInfo {
        name: "refresh_pivots",
        kinds: &[Sheets],
        about: Phrase::new(
            "Перечитывает источник сводной и всех сводных с теми же данными. Без at обновляет все сводные книги, закрытые от правки остаются прежними.",
            "Reads the source of a pivot table and of all pivot tables on the same data again. Without at refreshes the whole workbook, locked ones stay as they are.",
        ),
        fields: &[field(
            "at",
            FieldType::Text,
            false,
            "имя сводной или ячейка в ней",
            "the name of the pivot table or a cell inside it",
        )],
        example: Phrase::new(
            r#"{"op":"refresh_pivots","at":"По городам"}"#,
            r#"{"op":"refresh_pivots","at":"By city"}"#,
        ),
    },
    OperationInfo {
        name: "remove_pivot",
        kinds: &[Sheets],
        about: Phrase::new(
            "Удаляет сводную таблицу вместе с её ячейками. Источник остаётся.",
            "Removes a pivot table together with its cells. The source stays.",
        ),
        fields: &[AT],
        example: Phrase::new(
            r#"{"op":"remove_pivot","at":"По городам"}"#,
            r#"{"op":"remove_pivot","at":"By city"}"#,
        ),
    },
];
