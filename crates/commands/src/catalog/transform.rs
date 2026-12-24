//! Условия и итоги локального преобразования диапазона.

use super::{FieldType, OperationInfo, field};
use ro_documents::DocumentKind::Sheets;
use ro_i18n::Phrase;
use serde_json::{Value, json};

pub(super) const OPERATIONS: &[OperationInfo] = &[OperationInfo {
    name: "transform_range",
    kinds: &[Sheets],
    about: Phrase::new(
        "Отбирает и группирует строки всего диапазона, записывает значения на новый лист. Скрытые и объединённые ячейки не допускаются.",
        "Filters and groups the entire range into a new values-only sheet. Hidden and merged cells are not allowed.",
    ),
    fields: &[
        field(
            "at",
            FieldType::Text,
            true,
            "диапазон с заголовками",
            "range including headers",
        ),
        field(
            "name",
            FieldType::Text,
            true,
            "имя нового листа",
            "new sheet name",
        ),
        field(
            "plan",
            FieldType::Transform,
            true,
            "Сначала split, затем convert. Номера от 1 после разделения. columns и distinct для обычных строк либо group_by и totals с подсчётом строк. order_by относится к результату.",
            "Split, then convert. Use one-based column numbers after splitting. Use columns and distinct for rows, or group_by and totals with row count. order_by refers to the output.",
        ),
    ],
    example: Phrase::new(
        r#"{"op":"transform_range","at":"Продажи!A1:D100001","name":"Отчёт","plan":{"filters":[{"column":3,"kind":"number","test":"equal","value":"2024"}],"group_by":[1],"totals":[{"column":4,"function":"sum"}],"order_by":3,"descending":true}}"#,
        r#"{"op":"transform_range","at":"Sales!A1:D100001","name":"Report","plan":{"filters":[{"column":3,"kind":"number","test":"equal","value":"2024"}],"group_by":[1],"totals":[{"column":4,"function":"sum"}],"order_by":3,"descending":true}}"#,
    ),
}];

pub(super) fn schema() -> Value {
    let index = json!({"type":"integer","minimum":1,"maximum":16384});
    let columns = json!({"type":"array","maxItems":64,"uniqueItems":true,"items":index});
    let split = json!({
        "type":["object","null"],"additionalProperties":false,
        "required":["column","delimiter","parts"],
        "properties":{"column":index,"delimiter":{"type":"string","minLength":1,"maxLength":64},
        "parts":{"type":"integer","minimum":2,"maximum":64}}
    });
    let convert = json!({
        "type":"object","additionalProperties":false,"required":["column","kind"],
        "properties":{"column":index,"kind":{"enum":["text","number","date","boolean"]}}
    });
    let filter = json!({
        "type":"object","additionalProperties":false,
        "required":["column","kind","test","value"],
        "properties":{
            "column":index,
            "kind":{"enum":["text","number","date","boolean","blank"]},
            "test":{"enum":["equal","not_equal","less","greater","at_most","at_least","contains"]},
            "value":{"type":"string","maxLength":1024}
        }
    });
    let total = json!({
        "type":"object","additionalProperties":false,"required":["column","function"],
        "properties":{"column":index,"function":{"enum":["sum","average","min","max"]}}
    });
    json!({
        "type":"object","additionalProperties":false,
        "properties":{
            "split":split, "convert":{"type":"array","maxItems":64,"items":convert},
            "columns":columns,"distinct":{"type":"boolean"},
            "filters":{"type":"array","maxItems":16,"items":filter},
            "group_by":columns,"totals":{"type":"array","maxItems":63,"items":total},
            "order_by":{"type":["integer","null"],"minimum":1,"maximum":64},
            "descending":{"type":"boolean"}
        }
    })
}
