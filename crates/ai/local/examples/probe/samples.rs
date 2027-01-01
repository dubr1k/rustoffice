//! Синтетические фрагменты для пяти встроенных заданий.

use ro_ai_context::tasks;
use ro_commands::{Edit, items, plan};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Phrase;
use serde_json::{Value, json};

use super::RU;

pub(super) fn change(document: &mut OpenDocument, edits: Value) {
    let edits: Vec<Edit> = serde_json::from_value(edits).expect("правки");
    let label = Phrase::new("Подготовка", "Setup");
    let plan = plan(document, &edits, label, RU).expect("план");
    plan.apply(document).expect("правка");
}

pub(super) fn options() -> OpenOptions {
    let mut options = OpenOptions::default();
    options.environment.language = RU;
    options
}

fn blank(kind: DocumentKind) -> (OpenDocument, String) {
    let document = OpenDocument::blank(kind, &options()).expect("документ");
    let found = items(&document, None, RU).expect("содержимое").into_iter();
    let first = found
        .map(|item| item.at)
        .find(|at| kind != DocumentKind::Slides || at.contains('/'));
    (document, first.unwrap_or_default())
}

/// Документ, выделение и задание.
pub(super) fn samples() -> Vec<(&'static str, OpenDocument, Vec<String>, &'static str)> {
    let mut output = Vec::new();
    let (mut writer, at) = blank(DocumentKind::Writer);
    change(
        &mut writer,
        json!([{"op": "set_text", "at": at, "text": "В марте текущего года общее количество проданных единиц товара составило 4 штуки, а итоговая сумма, полученная от продажи, оказалась равна 50 рублям."}]),
    );
    output.push((
        "Writer",
        writer,
        vec![at],
        tasks(DocumentKind::Writer)[0].instruction.get(RU),
    ));

    let (mut sheets, _) = blank(DocumentKind::Sheets);
    let name = sheet(&sheets);
    change(
        &mut sheets,
        json!([{"op": "set_cells", "at": format!("{name}!A1"), "values": [
            ["Товар", "Количество", "Цена", "Сумма"], ["Бумага", 4, 12.5, null], ["Ручки", 10, 3, null],
        ]}]),
    );
    output.push((
        "Sheets",
        sheets,
        vec![format!("{name}!A1:D3")],
        tasks(DocumentKind::Sheets)[1].instruction.get(RU),
    ));

    let (mut slides, at) = blank(DocumentKind::Slides);
    change(
        &mut slides,
        json!([{"op": "set_text", "at": at, "text": "Подробные итоги продаж бумаги и ручек за март этого года"}]),
    );
    output.push((
        "Slides",
        slides,
        vec![at],
        tasks(DocumentKind::Slides)[0].instruction.get(RU),
    ));

    let source = "# отчет за мартт\n\nПродано 4 единицы.\n";
    let markdown = OpenDocument::open(source.as_bytes(), &options()).expect("Markdown");
    output.push((
        "Markdown",
        markdown,
        vec!["1".into()],
        tasks(DocumentKind::Markdown)[2].instruction.get(RU),
    ));

    let pdf = scanned(page());
    output.push((
        "PDF",
        pdf,
        vec!["1".into()],
        tasks(DocumentKind::Pdf)[2].instruction.get(RU),
    ));
    output
}

pub(super) fn scanned(bytes: Vec<u8>) -> OpenDocument {
    let mut pdf = OpenDocument::open(bytes, &options()).expect("PDF");
    change(
        &mut pdf,
        json!([{"op": "add_text_layer", "page": 1, "rect": [10, 10, 250, 30], "words": [
            {"text": "Оплата", "rect": [10, 10, 60, 12], "confidence": 95.0},
            {"text": "по", "rect": [75, 10, 20, 12], "confidence": 96.0},
            {"text": "сч3ту", "rect": [100, 10, 40, 12], "confidence": 41.0},
            {"text": "отправлена", "rect": [145, 10, 90, 12], "confidence": 93.0},
        ]}]),
    );
    pdf
}

fn sheet(document: &OpenDocument) -> String {
    let OpenDocument::Sheets(opened) = document else {
        return String::new();
    };
    let book = opened.session.model();
    let first = book.first_sheet().and_then(|first| book.book.sheet(first));
    first.map(|sheet| sheet.name.clone()).unwrap_or_default()
}

/// Пустая страница PDF.
fn page() -> Vec<u8> {
    assemble(&[
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Count 1/Kids[3 0 R]>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Resources<<>>>>",
    ])
}

pub(super) fn assemble(objects: &[&str]) -> Vec<u8> {
    let count = objects.len() + 1;
    let mut output = b"%PDF-1.5\n".to_vec();
    let mut table = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", output.len()));
        output.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let start = output.len();
    table.push_str(&format!(
        "trailer\n<</Size {count}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF"
    ));
    output.extend_from_slice(table.as_bytes());
    output
}
