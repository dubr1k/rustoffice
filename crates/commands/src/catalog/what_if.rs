//! Подбор параметра и сценарии книг.

use ro_documents::DocumentKind::Sheets;
use ro_i18n::Phrase;

use super::{Field, FieldType, OperationInfo, field};

const SHEET: Field = field("at", FieldType::Text, true, "имя листа", "the sheet name");
const NAME: Field = field(
    "name",
    FieldType::Text,
    true,
    "имя сценария",
    "the scenario name",
);

pub(super) const OPERATIONS: &[OperationInfo] = &[
    OperationInfo {
        name: "goal_seek",
        kinds: &[Sheets],
        about: Phrase::new(
            "Подбирает число в ячейке input, при котором формула в at даёт value, и записывает его. Без точного решения ничего не меняет и называет ближайшее.",
            "Finds the number in the input cell that makes the formula in at give value, and writes it. Without an exact solution nothing changes and the closest one is named.",
        ),
        fields: &[
            field(
                "at",
                FieldType::Text,
                true,
                "ячейка с формулой",
                "the cell with the formula",
            ),
            field(
                "value",
                FieldType::Number,
                true,
                "нужный результат",
                "the wanted result",
            ),
            field(
                "input",
                FieldType::Text,
                true,
                "ячейка с числом, которое подбирают",
                "the cell with the number to change",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"goal_seek","at":"Итоги!B1","value":50,"input":"Данные!A2"}"#,
            r#"{"op":"goal_seek","at":"Totals!B1","value":50,"input":"Data!A2"}"#,
        ),
    },
    OperationInfo {
        name: "set_scenario",
        kinds: &[Sheets],
        about: Phrase::new(
            "Сохраняет значения ячеек под именем. Повтор с тем же именем добавляет или заменяет ячейки сценария. Сами ячейки листа не меняются.",
            "Saves the values of cells under a name. Repeating the name adds or replaces cells of the scenario. The cells of the sheet do not change.",
        ),
        fields: &[
            field(
                "at",
                FieldType::Text,
                true,
                "ячейки без формул, до 32 в сценарии",
                "cells without formulas, up to 32 in a scenario",
            ),
            NAME,
            field(
                "values",
                FieldType::Cells,
                false,
                "строки значений, без поля берутся текущие",
                "rows of values, the current ones when omitted",
            ),
            field(
                "text",
                FieldType::Text,
                false,
                "примечание к сценарию",
                "a comment for the scenario",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"set_scenario","at":"Данные!A2:A3","name":"Рост","values":[[5],[8]]}"#,
            r#"{"op":"set_scenario","at":"Data!A2:A3","name":"Growth","values":[[5],[8]]}"#,
        ),
    },
    OperationInfo {
        name: "show_scenario",
        kinds: &[Sheets],
        about: Phrase::new(
            "Записывает значения сценария в его ячейки.",
            "Writes the values of a scenario to its cells.",
        ),
        fields: &[SHEET, NAME],
        example: Phrase::new(
            r#"{"op":"show_scenario","at":"Данные","name":"Рост"}"#,
            r#"{"op":"show_scenario","at":"Data","name":"Growth"}"#,
        ),
    },
    OperationInfo {
        name: "remove_scenario",
        kinds: &[Sheets],
        about: Phrase::new(
            "Удаляет сценарий. Ячейки листа остаются.",
            "Deletes a scenario. The cells of the sheet stay.",
        ),
        fields: &[SHEET, NAME],
        example: Phrase::new(
            r#"{"op":"remove_scenario","at":"Данные","name":"Рост"}"#,
            r#"{"op":"remove_scenario","at":"Data","name":"Growth"}"#,
        ),
    },
    OperationInfo {
        name: "scenario_report",
        kinds: &[Sheets],
        about: Phrase::new(
            "Добавляет лист, где для каждого сценария стоят значения его ячеек и результаты. Это готовые значения, за правками они не следуют.",
            "Adds a sheet with the cell values and results of every scenario. These are plain values, they do not follow later edits.",
        ),
        fields: &[
            SHEET,
            field(
                "results",
                FieldType::Texts,
                true,
                "ячейки с формулами результата",
                "cells with result formulas",
            ),
        ],
        example: Phrase::new(
            r#"{"op":"scenario_report","at":"Данные","results":["Итоги!B1"]}"#,
            r#"{"op":"scenario_report","at":"Data","results":["Totals!B1"]}"#,
        ),
    },
];
