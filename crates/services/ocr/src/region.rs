use ro_pdf::{OcrLayer, OcrWord, Rect};
use ro_render_pdf::{Renderer, Sheet};
use ro_tasks::Cancel;

use crate::{Engine, OcrError, Scan};

/// Языки интерфейса. Другие задаёт пользователь.
pub const DEFAULT_LANGUAGES: &str = "rus+eng";

/// Плотность, на которую рассчитаны модели Tesseract.
const DOTS_PER_INCH: u32 = 300;

/// Рисует область страницы и распознаёт её. Результат — предложение: в
/// документ его добавляет редактор после просмотра.
pub fn recognize_region(
    engine: &Engine,
    renderer: &Renderer,
    page: impl Into<Sheet>,
    region: Rect,
    languages: &str,
    cancel: &Cancel,
) -> Result<OcrLayer, OcrError> {
    cancel.check()?;
    let sheet = page.into();
    // Большая область рисуется реже, чтобы изображение осталось разумным.
    let longest = region.width.max(region.height).max(1.0);
    let scale = (DOTS_PER_INCH as f32 / 72.0).min(10_000.0 / longest);
    let image = renderer.region(sheet, region, scale)?;
    cancel.check()?;
    let scan = Scan {
        width: image.width,
        height: image.height,
        gray: &image.to_gray(),
        dots_per_inch: (scale * 72.0).round() as u32,
    };
    let (resolved, words) = engine.recognize_as(scan, languages, cancel)?;
    let point = |pixels: u32| pixels as f32 / scale;
    Ok(OcrLayer {
        region,
        language: resolved.to_owned(),
        words: words
            .into_iter()
            .map(|word| OcrWord {
                rect: Rect::new(
                    region.x + point(word.left),
                    region.y + point(word.top),
                    point(word.width),
                    point(word.height),
                ),
                text: word.text,
                confidence: word.confidence,
                corrected: false,
                line: word.line,
            })
            .collect(),
        turns: sheet.turns,
    })
}
