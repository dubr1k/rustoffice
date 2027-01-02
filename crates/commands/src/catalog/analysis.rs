//! Запросы Power Query, модель данных и отчёты по ней.

use ro_documents::DocumentKind::Sheets;
use ro_i18n::Phrase;
use serde_json::{Value, json};

use super::{Field, FieldType, OperationInfo, field};

const FILES: Field = field(
    "files",
    FieldType::Names,
    false,
    "файлы, которые запросам разрешено прочитать, в разрешённых папках",
    "files the queries may read, in allowed folders",
);
const QUERY: Field = field("at", FieldType::Text, true, "имя запроса", "query name");

const fn operation(
    name: &'static str,
    russian: &'static str,
    english: &'static str,
    fields: &'static [Field],
    example: Phrase,
) -> OperationInfo {
    OperationInfo {
        name,
        kinds: &[Sheets],
        about: Phrase::new(russian, english),
        fields,
        example,
    }
}

pub(super) const OPERATIONS: &[OperationInfo] = &[
    operation(
        "set_query",
        "Создаёт запрос Power Query или заменяет его текст на языке M. Данные не читаются до load_query.",
        "Creates a Power Query query or replaces its M text. No data is read until load_query.",
        &[
            field("name", FieldType::Text, true, "имя запроса", "query name"),
            field("text", FieldType::Text, false, "текст на языке M", "M text"),
            field(
                "over",
                FieldType::Text,
                false,
                "вместо text: таблица или имя книги, которые запрос прочитает",
                "instead of text: a workbook table or name for the query to read",
            ),
        ],
        Phrase::new(
            r#"{"op":"set_query","name":"Итоги","text":"let Источник = Excel.CurrentWorkbook(){[Name=\"Продажи\"]}[Content], Группы = Table.Group(Источник, {\"Город\"}, {{\"Сумма\", each List.Sum([Сумма]), type number}}) in Группы"}"#,
            r#"{"op":"set_query","name":"Totals","text":"let Source = Excel.CurrentWorkbook(){[Name=\"Sales\"]}[Content], Groups = Table.Group(Source, {\"City\"}, {{\"Total\", each List.Sum([Amount]), type number}}) in Groups"}"#,
        ),
    ),
    operation(
        "rename_query",
        "Меняет имя запроса, на который никто не ссылается.",
        "Renames a query that nothing refers to.",
        &[
            QUERY,
            field("name", FieldType::Text, true, "новое имя", "new name"),
        ],
        Phrase::new(
            r#"{"op":"rename_query","at":"Итоги","name":"Итоги по городам"}"#,
            r#"{"op":"rename_query","at":"Totals","name":"Totals by city"}"#,
        ),
    ),
    operation(
        "remove_query",
        "Удаляет запрос. Загруженная таблица остаётся на листе.",
        "Removes a query. The loaded table stays on the sheet.",
        &[QUERY],
        Phrase::new(
            r#"{"op":"remove_query","at":"Итоги"}"#,
            r#"{"op":"remove_query","at":"Totals"}"#,
        ),
    ),
    operation(
        "load_query",
        "Вычисляет запрос и загружает ответ таблицей. Повторный вызов обновляет таблицу на месте. Сеть недоступна.",
        "Evaluates a query and loads the result as a table. A repeated call refreshes the table in place. The network is not available.",
        &[
            QUERY,
            field(
                "sheet",
                FieldType::Text,
                false,
                "имя нового листа; без него обновляется прежняя таблица",
                "name of a new sheet; without it the existing table is refreshed",
            ),
            FILES,
        ],
        Phrase::new(
            r#"{"op":"load_query","at":"Итоги","sheet":"Итоги"}"#,
            r#"{"op":"load_query","at":"Totals","sheet":"Totals"}"#,
        ),
    ),
    operation(
        "refresh_queries",
        "Обновляет все загруженные запросы по порядку.",
        "Refreshes all loaded queries in order.",
        &[FILES],
        Phrase::new(r#"{"op":"refresh_queries"}"#, r#"{"op":"refresh_queries"}"#),
    ),
    operation(
        "set_model_table",
        "Добавляет таблицу в модель данных или меняет её источник. Нужен ровно один из sheet, query, formula.",
        "Adds a table to the data model or changes its source. Exactly one of sheet, query, formula is required.",
        &[
            field(
                "name",
                FieldType::Text,
                true,
                "имя в модели",
                "name in the model",
            ),
            field(
                "sheet",
                FieldType::Text,
                false,
                "таблица или имя книги",
                "workbook table or name",
            ),
            field(
                "query",
                FieldType::Text,
                false,
                "запрос Power Query",
                "Power Query query",
            ),
            field(
                "formula",
                FieldType::Text,
                false,
                "табличная формула DAX, например CALENDARAUTO()",
                "a DAX table formula such as CALENDARAUTO()",
            ),
            field(
                "date_column",
                FieldType::Text,
                false,
                "столбец дат календаря",
                "the date column of a calendar table",
            ),
        ],
        Phrase::new(
            r#"{"op":"set_model_table","name":"Продажи","sheet":"Продажи"}"#,
            r#"{"op":"set_model_table","name":"Sales","sheet":"Sales"}"#,
        ),
    ),
    operation(
        "use_power_pivot",
        "Переносит таблицы, связи, меры и KPI модели Power Pivot этой книги в модель RustOffice. Сама модель Excel не меняется.",
        "Brings the tables, relationships, measures and KPIs of the workbook Power Pivot model into the RustOffice model. The Excel model stays unchanged.",
        &[],
        Phrase::new(r#"{"op":"use_power_pivot"}"#, r#"{"op":"use_power_pivot"}"#),
    ),
    operation(
        "remove_model_table",
        "Убирает таблицу из модели вместе с её связями и мерами. Ячейки не меняются.",
        "Removes a table from the model with its relationships and measures. Cells do not change.",
        &[field(
            "at",
            FieldType::Text,
            true,
            "таблица модели",
            "model table",
        )],
        Phrase::new(
            r#"{"op":"remove_model_table","at":"Продажи"}"#,
            r#"{"op":"remove_model_table","at":"Sales"}"#,
        ),
    ),
    operation(
        "set_model_column",
        "Задаёт вычисляемый столбец таблицы модели. С sort_by вместо formula задаёт порядок значений любого столбца, например месяцев по номеру. Без обоих удаляет столбец.",
        "Sets a calculated column of a model table. With sort_by instead of formula it orders the values of any column, such as month names by number. Without both the column is removed.",
        &[
            field("at", FieldType::Text, true, "таблица модели", "model table"),
            field("name", FieldType::Text, true, "имя столбца", "column name"),
            field(
                "formula",
                FieldType::Text,
                false,
                "формула DAX",
                "DAX formula",
            ),
            field(
                "sort_by",
                FieldType::Text,
                false,
                "столбец той же таблицы, по которому идёт порядок, пусто — обычный порядок",
                "column of the same table to sort by, empty restores the usual order",
            ),
        ],
        Phrase::new(
            r#"{"op":"set_model_column","at":"Продажи","name":"Выручка","formula":"Продажи[Цена] * Продажи[Число]"}"#,
            r#"{"op":"set_model_column","at":"Sales","name":"Revenue","formula":"Sales[Price] * Sales[Quantity]"}"#,
        ),
    ),
    operation(
        "set_measure",
        "Создаёт или меняет меру DAX.",
        "Creates or changes a DAX measure.",
        &[
            field("at", FieldType::Text, true, "таблица модели", "model table"),
            field("name", FieldType::Text, true, "имя меры", "measure name"),
            field(
                "formula",
                FieldType::Text,
                true,
                "формула DAX",
                "DAX formula",
            ),
            field(
                "format",
                FieldType::Text,
                false,
                "числовой формат Excel",
                "Excel number format",
            ),
        ],
        Phrase::new(
            r##"{"op":"set_measure","at":"Продажи","name":"Итого","formula":"SUM(Продажи[Сумма])","format":"#,##0.00"}"##,
            r##"{"op":"set_measure","at":"Sales","name":"Total","formula":"SUM(Sales[Amount])","format":"#,##0.00"}"##,
        ),
    ),
    operation(
        "remove_measure",
        "Удаляет меру.",
        "Removes a measure.",
        &[field(
            "at",
            FieldType::Text,
            true,
            "имя меры",
            "measure name",
        )],
        Phrase::new(
            r#"{"op":"remove_measure","at":"Итого"}"#,
            r#"{"op":"remove_measure","at":"Total"}"#,
        ),
    ),
    operation(
        "set_kpi",
        "Задаёт мере цель и пороги KPI. Появляются меры [Имя Goal] и [Имя Status] со значениями -1, 0, 1.",
        "Gives a measure a KPI goal and thresholds. Adds the measures [Name Goal] and [Name Status] with -1, 0 or 1.",
        &[
            field("at", FieldType::Text, true, "имя меры", "measure name"),
            field(
                "goal",
                FieldType::Text,
                true,
                "цель: число или формула DAX",
                "goal: a number or a DAX formula",
            ),
            field(
                "low",
                FieldType::Integer,
                true,
                "первый порог, % цели",
                "first threshold, % of the goal",
            ),
            field(
                "high",
                FieldType::Integer,
                true,
                "второй порог, % цели",
                "second threshold, % of the goal",
            ),
            field(
                "lower_is_better",
                FieldType::Flag,
                false,
                "хорошо, когда значение меньше",
                "a smaller value is better",
            ),
        ],
        Phrase::new(
            r#"{"op":"set_kpi","at":"Итого","goal":"100000","low":80,"high":100}"#,
            r#"{"op":"set_kpi","at":"Total","goal":"100000","low":80,"high":100}"#,
        ),
    ),
    operation(
        "remove_kpi",
        "Убирает показатель KPI, мера остаётся.",
        "Removes the KPI, the measure stays.",
        &[field(
            "at",
            FieldType::Text,
            true,
            "имя меры",
            "measure name",
        )],
        Phrase::new(
            r#"{"op":"remove_kpi","at":"Итого"}"#,
            r#"{"op":"remove_kpi","at":"Total"}"#,
        ),
    ),
    operation(
        "set_relation",
        "Связывает столбец с повторами и столбец уникальных ключей справочника.",
        "Relates a column with repeats to a lookup column with unique keys.",
        &[
            field(
                "from",
                FieldType::Text,
                true,
                "Таблица[Столбец] с повторами",
                "Table[Column] with repeats",
            ),
            field(
                "to",
                FieldType::Text,
                true,
                "Таблица[Столбец] с ключами",
                "Table[Column] with keys",
            ),
            field(
                "inactive",
                FieldType::Flag,
                false,
                "связь включается только через USERELATIONSHIP",
                "the relationship is used only through USERELATIONSHIP",
            ),
            field(
                "both_ways",
                FieldType::Flag,
                false,
                "отбор действует в обе стороны",
                "filters apply in both directions",
            ),
        ],
        Phrase::new(
            r#"{"op":"set_relation","from":"Продажи[Товар]","to":"Товары[Код]"}"#,
            r#"{"op":"set_relation","from":"Sales[Product]","to":"Products[Id]"}"#,
        ),
    ),
    operation(
        "remove_relation",
        "Удаляет связь.",
        "Removes a relationship.",
        &[
            field(
                "from",
                FieldType::Text,
                true,
                "Таблица[Столбец] с повторами",
                "Table[Column] with repeats",
            ),
            field(
                "to",
                FieldType::Text,
                true,
                "Таблица[Столбец] с ключами",
                "Table[Column] with keys",
            ),
        ],
        Phrase::new(
            r#"{"op":"remove_relation","from":"Продажи[Товар]","to":"Товары[Код]"}"#,
            r#"{"op":"remove_relation","from":"Sales[Product]","to":"Products[Id]"}"#,
        ),
    ),
    operation(
        "model_report",
        "Строит сводный отчёт по модели на новом листе: поля в строках и столбцах, меры в значениях, итоги.",
        "Builds a pivot report over the model on a new sheet: fields in rows and columns, measures as values, totals.",
        &[
            field(
                "name",
                FieldType::Text,
                true,
                "имя нового листа",
                "new sheet name",
            ),
            field(
                "plan",
                FieldType::ModelReport,
                true,
                "Поля записываются как Таблица[Столбец]. В values имя меры или пара name и formula.",
                "Fields are written as Table[Column]. Each value is a measure name or a name with a formula.",
            ),
            FILES,
        ],
        Phrase::new(
            r#"{"op":"model_report","name":"Отчёт","plan":{"rows":["Товары[Группа]"],"columns":["Календарь[Год]"],"values":[{"name":"Итого"}]}}"#,
            r#"{"op":"model_report","name":"Report","plan":{"rows":["Products[Group]"],"columns":["Calendar[Year]"],"values":[{"name":"Total"}]}}"#,
        ),
    ),
    operation(
        "refresh_model",
        "Читает данные модели заново, пересчитывает отчёты на их местах и формулы CUBE.",
        "Reads the model data again, recalculates the reports in place and the CUBE formulas.",
        &[FILES],
        Phrase::new(r#"{"op":"refresh_model"}"#, r#"{"op":"refresh_model"}"#),
    ),
    operation(
        "load_dax",
        "Выполняет табличное выражение DAX и загружает ответ на новый лист.",
        "Evaluates a DAX table expression and loads the result to a new sheet.",
        &[
            field(
                "name",
                FieldType::Text,
                true,
                "имя нового листа",
                "new sheet name",
            ),
            field(
                "text",
                FieldType::Text,
                true,
                "выражение или EVALUATE",
                "an expression or EVALUATE",
            ),
            FILES,
        ],
        Phrase::new(
            r#"{"op":"load_dax","name":"Лучшие","text":"TOPN(5, SUMMARIZECOLUMNS(Товары[Название], \"Сумма\", [Итого]), [Сумма])"}"#,
            r#"{"op":"load_dax","name":"Best","text":"TOPN(5, SUMMARIZECOLUMNS(Products[Name], \"Amount\", [Total]), [Amount])"}"#,
        ),
    ),
];

pub(super) fn report_schema() -> Value {
    let fields = json!({"type":"array","maxItems":16,"items":{"type":"string"}});
    json!({
        "type":"object","additionalProperties":false,"required":["values"],
        "properties":{
            "rows":fields,"columns":fields,
            "values":{"type":"array","minItems":1,"maxItems":64,"items":{
                "type":"object","additionalProperties":false,"required":["name"],
                "properties":{"name":{"type":"string"},"formula":{"type":"string"}}
            }},
            "filters":{"type":"array","maxItems":16,"items":{
                "type":"object","additionalProperties":false,"required":["column","values"],
                "properties":{
                    "column":{"type":"string"},
                    "values":{"type":"array","items":{"type":"string"}}
                }
            }},
            "without_totals":{"type":"boolean"}
        }
    })
}
