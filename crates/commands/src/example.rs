use ro_documents::DocumentKind;
use ro_i18n::{Language, Phrase};
use serde_json::Value;

use crate::OperationInfo;

/// Готовый запрос операции для документа этого вида.
pub fn operation_example(info: &OperationInfo, kind: DocumentKind, language: Language) -> Value {
    let text = info.example.get(language);
    let mut example: Value = serde_json::from_str(text).unwrap_or_default();
    if matches!(kind, DocumentKind::Markdown | DocumentKind::Latex) && info.name == "remove_hidden"
    {
        // Сведений о файле у исходника нет.
        example["what"] = serde_json::json!(["remarks"]);
    }
    if info.kinds.len() > 1 && example.get("at").is_some() {
        // Строки, столбцы и ячейки таблицы называет её собственный адрес.
        example["at"] = match (kind, info.name) {
            (DocumentKind::Slides, "insert_rows" | "delete_rows") => "s256/o4/r2",
            (DocumentKind::Slides, "insert_columns" | "delete_columns") => "s256/o4/c2",
            (DocumentKind::Writer, "insert_rows" | "delete_rows") => "t1/r2",
            (DocumentKind::Writer, "insert_columns" | "delete_columns") => "t1/c2",
            (DocumentKind::Slides, "merge_cells" | "split_cell") => "s257/o4/r1c1",
            (DocumentKind::Writer, "merge_cells" | "split_cell") => "t1/r1c1",
            (DocumentKind::Sheets, "merge_cells" | "split_cell") => {
                Phrase::new("Итоги!A1", "Totals!A1").get(language)
            }
            (DocumentKind::Sheets, "set_hidden") => {
                Phrase::new("Итоги!B:C", "Totals!B:C").get(language)
            }
            (DocumentKind::Slides, "replace_picture") => "s256/o3",
            (DocumentKind::Writer, "replace_picture" | "insert_picture") => "p1",
            (DocumentKind::Sheets, "add_comment" | "insert_picture") => {
                Phrase::new("Итоги!B2", "Totals!B2").get(language)
            }
            (DocumentKind::Sheets, "set_text" | "reply_comment" | "resolve_comment") => {
                Phrase::new("Итоги!B2/c1", "Totals!B2/c1").get(language)
            }
            (DocumentKind::Writer, "set_link") => "p2",
            (DocumentKind::Slides, "delete") => "s256/o4",
            (DocumentKind::Slides, "reply_comment" | "resolve_comment") => "s256/c1",
            (DocumentKind::Writer, "reply_comment" | "resolve_comment") => "c1",
            _ => address(kind).get(language),
        }
        .into();
        if kind == DocumentKind::Slides
            && info.name == "replace_picture"
            && let Some(fields) = example.as_object_mut()
        {
            fields.remove("occurrence");
        }
        if kind == DocumentKind::Sheets
            && info.name == "set_link"
            && let Some(fields) = example.as_object_mut()
        {
            fields.remove("find");
        }
        if kind == DocumentKind::Writer && info.name == "merge_cells" {
            example["to"] = "t1/r1c2".into();
        }
        if kind == DocumentKind::Sheets && info.name == "merge_cells" {
            example["to"] = "B1".into();
        }
    }
    example
}

/// Обычный адрес: у каждого формата он записывается по-своему.
fn address(kind: DocumentKind) -> Phrase {
    match kind {
        DocumentKind::Writer => Phrase::new("p3", "p3"),
        DocumentKind::Sheets => Phrase::new("Итоги!A1:B2", "Totals!A1:B2"),
        DocumentKind::Slides => Phrase::new("s256/title", "s256/title"),
        DocumentKind::Markdown | DocumentKind::Latex => Phrase::new("10:12", "10:12"),
        DocumentKind::Pdf => Phrase::new("a1", "a1"),
    }
}
