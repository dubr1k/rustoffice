//! Готовый пакет правок месячного отчёта для CLI и MCP.

use ro_i18n::Language;
use ro_storage::Fingerprint;
use serde_json::{Value, json};

/// Исправляет количество, пересчитывает книгу и переносит итог в остальные
/// файлы. Пути заданы от папки комплекта, копии ложатся в `out`.
pub fn batch(language: Language, files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let pick = |russian, english| language.pick(russian, english);
    let (data, totals) = (pick("Данные", "Data"), pick("Итоги", "Totals"));
    let old = pick("37,5", "37.5");
    let item = |id: &str, file: &str, edits: Value, expect: Value| {
        let bytes = files.iter().find(|(name, _)| *name == file);
        let bytes = bytes.map(|(_, bytes)| bytes.as_slice()).unwrap_or_default();
        json!({
            "id": id,
            "path": file,
            "revision": Fingerprint::of(bytes).to_string(),
            "edits": edits,
            "expect": expect,
            "output": format!("out/{file}"),
            // Журнал ключей общий, а комплекты могут запустить один за другим.
            "key": format!("march-{}-{id}", pick("ru", "en")),
        })
    };
    let mut book = item(
        "book",
        "book.xlsx",
        json!([{"op": "set_cells", "at": format!("{data}!A2"), "values": [[4]]}]),
        json!([format!("{totals}!B1=50")]),
    );
    book["before"] = json!([format!("{totals}!B1={old}")]);
    let with_total = |mut item: Value| {
        item["values"] = json!({"{total}": {"item": "book", "at": format!("{totals}!B1")}});
        item
    };
    let replace = json!({"op": "replace_text", "find": old, "with": "{total}"});
    // У целой суммы в этом отчёте другая форма слова «рубль».
    let amount = match language {
        Language::Russian => json!({
            "op": "replace_text", "at": "p2", "find": "37,5 рубля", "with": "{total} рублей"
        }),
        Language::English => replace.clone(),
    };
    let mut document = with_total(item(
        "report",
        "report.docx",
        json!([amount, {"op": "set_text", "at": "p6", "text": "4"}]),
        json!([pick(
            "p2=Итог месяца составил 50 рублей.",
            "p2=The monthly total is 50 roubles."
        )]),
    ));
    if language == Language::Russian {
        // Первая версия запроса заменяла только число и могла уже попасть в журнал.
        document["key"] = json!("march-ru-report-v2");
    }
    let deck = with_total(item(
        "deck",
        "deck.pptx",
        json!([replace]),
        json!([pick(
            "#1/title=Итог месяца: 50",
            "#1/title=Monthly total: 50"
        )]),
    ));
    let plan = with_total(item(
        "plan",
        "plan.md",
        json!([replace, {"op": "set_task", "at": "t2", "done": true}]),
        json!([pick("4=- [x] Сверить отчёт", "4=- [x] Check the report")]),
    ));
    let note = pick("Количество сверено", "The quantity is checked");
    let mut invoice = item(
        "invoice",
        "invoice.pdf",
        json!([{
            "op": "annotate", "page": 1, "shape": "highlight", "rect": [72, 180, 120, 22],
            "text": note, "author": "RustOffice",
        }]),
        json!([format!("a1={note}")]),
    );
    // В первой версии автор был пустым. Уточнённая пометка совпадает с
    // созданной в окне и не переиспользует сохранённый результат старого запроса.
    invoice["key"] = json!(format!("march-{}-invoice-v2", language.tag()));
    let request = json!({"schema": "1.0", "items": [book, document, deck, plan, invoice]});
    let text = serde_json::to_string_pretty(&request).expect("запрос");
    format!("{text}\n").into_bytes()
}
