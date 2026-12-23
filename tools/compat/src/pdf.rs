use std::path::Path;
use std::sync::Arc;

use ro_documents::OpenDocument;
use ro_ocr::{DEFAULT_LANGUAGES, Engine, OcrError, recognize_region};
use ro_render_pdf::Renderer;
use ro_tasks::Cancel;
use serde_json::json;

use crate::{Outcome, Run, Sample};

/// Распознаёт страницу скана и возвращает правку с найденными словами.
fn recognize(renderer: &Renderer, region: ro_pdf::Rect) -> Result<serde_json::Value, OcrError> {
    let engine = Engine::find()?;
    let layer = recognize_region(
        &engine,
        renderer,
        1,
        region,
        DEFAULT_LANGUAGES,
        &Cancel::new(),
    )?;
    let rect = |rect: ro_pdf::Rect| json!([rect.x, rect.y, rect.width, rect.height]);
    let words: Vec<serde_json::Value> = layer
        .words
        .iter()
        .map(|word| {
            json!({"text": word.text, "rect": rect(word.rect),
                "confidence": word.confidence, "line": word.line})
        })
        .collect();
    Ok(
        json!({"op": "add_text_layer", "page": 2, "rect": rect(region),
        "language": DEFAULT_LANGUAGES, "words": words}),
    )
}

pub fn f01(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let source = Sample::open(folder, "F01.pdf")?;
    let mut sample = Sample::open(folder, "F01.pdf")?;
    let note = json!({"op": "annotate", "page": 4, "shape": "note",
        "rect": [100, 120, 24, 24], "text": "Проверить приложение", "author": "Анна"});
    let image = json!({"op": "add_image", "page": 4, "image": "печать.png",
        "rect": [300, 400, 120, 120], "text": "Печать"});
    let open = |sample: &Sample| {
        Renderer::open(Arc::clone(&sample.bytes)).map_err(|error| error.to_string())
    };
    let before = open(&source)?;
    let OpenDocument::Pdf(opened) = &source.document else {
        return Err("эталон не PDF".to_owned());
    };
    let page = opened
        .session
        .model()
        .pages
        .get(1)
        .ok_or("нет страницы скана")?;
    let region = ro_pdf::Rect::new(0.0, 0.0, page.width, page.height);
    let layer = match recognize(&before, region) {
        Ok(layer) => Some(layer),
        Err(OcrError::NotInstalled) => {
            check.skipped.push("распознавание: Tesseract не найден");
            None
        }
        Err(OcrError::MissingLanguage { .. }) => {
            check.skipped.push("распознавание: нужны данные rus и eng");
            None
        }
        Err(error) => return Err(error.to_string()),
    };
    let recognized = layer.is_some();
    let edits = layer.into_iter().chain([note, image]).collect();
    sample.apply(serde_json::Value::Array(edits))?;
    let copy = sample.saved()?;
    let after = open(&copy)?;
    check.equal("четыре страницы", after.page_count(), 4);
    check.holds("исходные байты целы", copy.bytes.starts_with(&source.bytes));
    for (index, name) in ["текст", "скан", "фотография"].iter().enumerate() {
        let draw = |renderer: &Renderer| {
            let image = renderer
                .page(index, 1.0)
                .map_err(|error| error.to_string())?;
            Ok::<_, String>(image.to_gray())
        };
        let is_same = draw(&before)? == draw(&after)?;
        check.holds(&format!("страница «{name}» выглядит так же"), is_same);
    }
    let on_page = |sample: &Sample, page: &str| -> Result<Vec<(String, String)>, String> {
        let items = sample.items(Some(page))?.into_iter();
        Ok(items
            .map(|item| (item.kind.into_owned(), item.text))
            .collect())
    };
    check.equal(
        "текст первой страницы",
        on_page(&copy, "1")?,
        on_page(&source, "1")?,
    );
    if recognized {
        let scan = on_page(&copy, "2")?;
        let found = scan.iter().filter(|(_, text)| text == "Количество: 4");
        check.equal("строка скана найдена один раз", found.count(), 1);
    }
    let notes = on_page(&copy, "4")?;
    let is_kept = notes.iter().any(|(_, text)| text == "Проверить приложение");
    check.holds("пометка читается после открытия", is_kept);
    let is_shown = notes.contains(&("annotation".to_owned(), "Печать".to_owned()));
    check.holds("изображение читается после открытия", is_shown);
    // Картинка 240 на 120 точек вписана в середину области.
    let spot = ro_pdf::Rect::new(300.0, 430.0, 120.0, 60.0);
    let draw = |renderer: &Renderer| {
        let image = renderer.region(3, spot, 1.0);
        image.map_err(|error| error.to_string())
    };
    let is_drawn = draw(&before)? != draw(&after)?;
    check.holds("изображение нарисовано на своём месте", is_drawn);
    Ok(Run {
        outcome: check,
        copies: Vec::new(),
    })
}
