//! Сверяем встроенный масштаб PDF с явными подписями листа и принятым OCR.
//! Калибровка применяется только по выбору пользователя.

use super::{MM_PER_POINT, Measurement};
use ro_pdf::{DrawingScale, Page, PdfSession};
use ro_session::{DocumentId, Revision};

pub(super) struct Suggestion {
    document: DocumentId,
    revision: Revision,
    page: usize,
    scale: DrawingScale,
}

impl Measurement {
    pub fn scale_hint(&mut self, session: &PdfSession) -> DrawingScale {
        let page = session.selection().page;
        let revision = session.revision();
        let document = session.id();
        if let Some(previous) = &self.suggestion
            && previous.document == document
            && previous.revision == revision
            && previous.page == page
        {
            return previous.scale;
        }
        let Some(sheet) = session.model().pages.get(page) else {
            return DrawingScale::Unknown;
        };
        if self
            .suggestion
            .as_ref()
            .is_some_and(|last| last.document != document)
        {
            self.reset();
        }
        self.attach(page, sheet);
        let scale = detect(sheet);
        // Изменённая подпись или новая противоречивая строка OCR отменяют
        // только принятую подсказку. Ручная калибровка остаётся в силе.
        if self.from_hint
            && !matches!(scale, DrawingScale::Ratio(n) if (self.ratio() - n).abs() <= n*1e-9)
        {
            self.calibrated = None;
            self.from_hint = false;
        }
        self.suggestion = Some(Suggestion {
            document,
            revision,
            page,
            scale,
        });
        scale
    }

    /// Совместимость с подсказкой целочисленного масштаба 1:N.
    pub fn suggested_scale(&mut self, session: &PdfSession) -> Option<u32> {
        let DrawingScale::Ratio(scale) = self.scale_hint(session) else {
            return None;
        };
        ((scale - scale.round()).abs() < 1e-9).then_some(scale.round() as u32)
    }

    pub fn use_sheet_scale(&mut self, session: &PdfSession) {
        let DrawingScale::Ratio(scale) = self.scale_hint(session) else {
            return;
        };
        self.calibrated = Some(MM_PER_POINT * scale);
        self.from_hint = true;
    }

    pub fn is_calibrated(&self) -> bool {
        self.calibrated.is_some()
    }
}

fn detect(page: &Page) -> DrawingScale {
    use DrawingScale::*;
    match page.drawing_scale {
        Resized | Manual => return page.drawing_scale,
        Ratio(n) if !(0.0001..=10_000_000.).contains(&n) => return Manual,
        _ => {}
    }
    if page.may_hide_data(&page.bounds()) || page.text.len() > 8192 || page.ocr.len() > 128 {
        return Manual;
    }
    // Не тратим время в кадре на перебор больших текстовых слоёв.
    let mut budget = 128usize << 10;
    for part in &page.text {
        let Some(rest) = budget.checked_sub(part.text.len() + 8) else {
            return Manual;
        };
        budget = rest;
    }
    for word in page.ocr.iter().flat_map(|layer| &layer.words) {
        let Some(rest) = budget.checked_sub(word.text.len() + 8) else {
            return Manual;
        };
        budget = rest;
        if word.is_doubtful() && word.text.contains(|c: char| c == ':' || c.is_ascii_digit()) {
            return Manual;
        }
    }
    let Ok(label) = labeled(&page.plain_text()) else {
        return Manual;
    };
    match (page.drawing_scale, label.map(f64::from)) {
        (Ratio(n), Some(m)) if (n - m).abs() > n * 1e-9 => Manual,
        (Unknown, Some(n)) => Ratio(n),
        (value, _) => value,
    }
}

/// Отсутствие подписи не мешает использовать масштаб из PDF. Несколько
/// разных подписей или неполная запись требуют ручной проверки.
fn labeled(text: &str) -> Result<Option<u32>, ()> {
    let mut found = None;
    for line in text.lines().filter(|l| l.contains(':')) {
        let line = line.trim().to_lowercase();
        let Some(rest) = ["масштаб", "scale", "м", "m"]
            .iter()
            .find_map(|s| line.strip_prefix(s))
        else {
            continue;
        };
        let rest = rest.trim_start();
        let rest = rest.strip_prefix(':').unwrap_or(rest).trim_start();
        if !rest.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let (one, digits) = rest.split_once(':').ok_or(())?;
        let digits = digits.trim();
        if one.trim() != "1" || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(());
        }
        let n = digits.parse::<u32>().map_err(|_| ())?;
        if !(1..=10_000_000).contains(&n) || found.is_some_and(|v| v != n) {
            return Err(());
        }
        found = Some(n);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_pdf::{OcrLayer, OcrWord};

    #[test]
    fn only_a_single_explicit_scale_is_offered() {
        for s in ["М 1:50", "Масштаб 1 : 50", "SCALE 1 :50\nМ1:50"] {
            assert_eq!(labeled(s), Ok(Some(50)));
        }
        for s in [
            "1:500",
            "М 1:20\nМ 1:50",
            "М 1:0",
            "М 1:-50",
            "scale 1:5.5",
            "M 1:2 cm",
            "M 1:999999999999",
        ] {
            assert_eq!(labeled(s).ok().flatten(), None);
        }
    }

    #[test]
    fn accepted_viewport_uses_physical_lengths_and_only_survives_rotation() {
        let mut sheet = Page::blank(300., 400.);
        sheet.drawing_scale = DrawingScale::Ratio(50.);
        let mut session = PdfSession::new(ro_pdf::Document {
            pages: vec![sheet],
            ..Default::default()
        });
        let mut ruler = Measurement::default();
        ruler.select(Some(crate::MeasureTool::Distance));
        ruler.use_sheet_scale(&session);
        ruler.add(&session.model().pages[0], ro_pdf::Point { x: 10., y: 10. });
        ruler.add(&session.model().pages[0], ro_pdf::Point { x: 82., y: 10. });
        assert!((ruler.distance().unwrap() - 1270.).abs() < 1e-6);
        session
            .commit(session.model().turn_pages(0..1, 1).unwrap())
            .unwrap();
        assert_eq!(ruler.suggested_scale(&session), Some(50));
        assert!((ruler.distance().unwrap() - 1270.).abs() < 1e-6);
        ruler.attach(0, &Page::blank(150., 200.));
        assert!(!ruler.is_calibrated());
        assert_eq!(ruler.count(), 0);
    }

    #[test]
    fn accepted_ocr_label_is_used_only_on_request() {
        let mut page = Page::default();
        page.ocr.push(OcrLayer {
            words: vec![OcrWord {
                confidence: 96.,
                corrected: false,
                rect: ro_pdf::Rect::new(1., 1., 60., 10.),
                text: "Масштаб 1:100".to_owned(),
                line: 1,
            }],
            ..Default::default()
        });
        let doc = ro_pdf::Document {
            pages: vec![page, Page::default()],
            ..Default::default()
        };
        let session = PdfSession::new(doc);
        let mut rule = Measurement::default();
        assert_eq!(rule.suggested_scale(&session), Some(100));
        assert_eq!(rule.ratio(), 1.);
        rule.use_sheet_scale(&session);
        assert!((rule.ratio() - 100.).abs() < 1e-6);
        rule.attach(1, &session.model().pages[1]);
        assert_eq!(rule.ratio(), 1.);
    }
}
