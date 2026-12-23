//! Работа с файлами без окна: открытие, правка, запись и распознавание.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ro_commands::{Edit, plan};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_fixtures::load;
use ro_i18n::{Language, Phrase};
use ro_tasks::Cancel;
use serde_json::{Value, json};

/// Повторов каждого действия. В таблицу идёт среднее по порядку.
const TIMES: usize = 5;

fn median<T>(mut action: impl FnMut() -> T) -> (Duration, T) {
    let mut times = Vec::new();
    loop {
        let started = Instant::now();
        let result = action();
        times.push(started.elapsed());
        if times.len() == TIMES {
            times.sort();
            return (times[TIMES / 2], result);
        }
    }
}

fn change(kind: DocumentKind) -> Value {
    match kind {
        DocumentKind::Writer => json!({"op": "set_text", "at": "p600", "text": "Новый текст"}),
        DocumentKind::Sheets => {
            json!({"op": "set_cells", "at": "Данные!A5000", "values": [[50]]})
        }
        DocumentKind::Slides => json!({"op": "set_text", "at": "#1/o100", "text": "Новый текст"}),
        DocumentKind::Markdown | DocumentKind::Latex => {
            json!({"op": "set_text", "at": "5000", "text": "Новый текст"})
        }
        DocumentKind::Pdf => {
            json!({"op": "annotate", "page": 50, "shape": "highlight", "rect": [60, 80, 200, 14], "text": "Проверено"})
        }
    }
}

pub fn run() {
    println!(
        "| Документ | Размер, КиБ | Открытие, мс | Правка, мс | Запись с проверкой, мс |\n|---|---|---|---|---|"
    );
    let mut options = OpenOptions::default();
    options.environment.language = Language::Russian;
    for (kind, name, bytes) in load::documents() {
        let bytes: Arc<[u8]> = bytes.into();
        let (opening, document) =
            median(|| OpenDocument::open(Arc::clone(&bytes), &options).expect("открытие"));
        let edits: Vec<Edit> =
            serde_json::from_value(json!([change(kind)])).expect("описание правки");
        let label = Phrase::new("Правка", "Edit");
        let (editing, plan) =
            median(|| plan(&document, &edits, label, Language::Russian).expect("правка"));
        let mut document = document;
        plan.apply(&mut document).expect("применение");
        let (writing, _) = median(|| document.write().expect("запись"));
        let [opening, editing, writing] =
            [opening, editing, writing].map(|time| time.as_secs_f64() * 1000.0);
        println!(
            "| {name} | {} | {opening:.1} | {editing:.1} | {writing:.1} |",
            bytes.len() / 1024
        );
    }
    recognize();
}

/// Страница скана из месячного отчёта. Распознаёт отдельный процесс Tesseract.
fn recognize() {
    let Ok(engine) = ro_ocr::Engine::find() else {
        println!("\nOCR: Tesseract не установлен");
        return;
    };
    let files = ro_fixtures::report(Language::Russian).into_iter();
    let scan = files
        .filter(|(name, _)| *name == "invoice.pdf")
        .map(|(_, bytes)| bytes);
    let scan: Arc<[u8]> = scan.flatten().collect::<Vec<u8>>().into();
    let renderer = ro_render_pdf::Renderer::open(scan).expect("скан");
    let page = ro_pdf::Rect::new(0.0, 0.0, 595.0, 842.0);
    let (time, layer) = median(|| {
        let cancel = Cancel::new();
        ro_ocr::recognize_region(&engine, &renderer, 0, page, "rus+eng", &cancel).expect("OCR")
    });
    println!(
        "\nOCR страницы A4, {}: {} мс, слов {}",
        engine.version().unwrap_or_default(),
        time.as_millis(),
        layer.words.len()
    );
}
