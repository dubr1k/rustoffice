//! Ищем явную подпись масштаба чертежа. Размер листа сам по себе
//! не сообщает масштаба. Применение всегда требует выбора человека.
use super::{MM_PER_POINT, Measurement};
use ro_pdf::{Page, PdfSession};
use ro_session::Revision;

pub(super) struct Suggestion {
    revision: Revision,
    page: usize,
    scale: Option<u32>,
}

impl Measurement {
    pub fn suggested_scale(&mut self, session: &PdfSession) -> Option<u32> {
        let page = session.selection().page;
        let revision = session.revision();
        if let Some(previous) = &self.suggestion
            && previous.revision == revision
            && previous.page == page
        {
            return previous.scale;
        }
        let scale = detect(session.model().pages.get(page)?);
        self.suggestion = Some(Suggestion {
            revision,
            page,
            scale,
        });
        scale
    }

    pub fn use_sheet_scale(&mut self, session: &PdfSession) {
        let Some(scale) = self.suggested_scale(session) else {
            return;
        };
        let index = session.selection().page;
        self.attach(index, &session.model().pages[index]);
        self.calibrated = Some(MM_PER_POINT * f64::from(scale));
    }
}

fn detect(page: &Page) -> Option<u32> {
    if page.may_hide_data(&page.bounds()) || page.text.len() > 8192 || page.ocr.len() > 128 {
        return None;
    }
    // Не тратим время в кадре на перебор больших текстовых слоёв.
    let mut budget = 128usize << 10;
    for part in &page.text {
        budget = budget.checked_sub(part.text.len() + 8)?;
    }
    for word in page.ocr.iter().flat_map(|layer| &layer.words) {
        budget = budget.checked_sub(word.text.len() + 8)?;
        if word.is_doubtful() && word.text.contains(|c: char| c == ':' || c.is_ascii_digit()) {
            return None;
        }
    }
    labeled(&page.plain_text())
}

fn labeled(text: &str) -> Option<u32> {
    let mut found = None;
    for line in text.lines().filter(|l| l.contains(':') && l.len() <= 96) {
        let line = line.trim().to_lowercase();
        let Some(rest) = ["масштаб", "scale", "м", "m"]
            .iter()
            .find_map(|s| line.strip_prefix(s))
        else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('1') else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix(':') else {
            continue;
        };
        let digits = rest.trim();
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n = digits.parse::<u32>().ok()?;
        if !(1..=10_000_000).contains(&n) || found.is_some_and(|v| v != n) {
            return None;
        }
        found = Some(n);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_pdf::{OcrLayer, OcrWord};

    #[test]
    fn only_a_single_explicit_scale_is_offered() {
        for s in ["М 1:50", "Масштаб 1 : 50", "SCALE 1 :50\nМ1:50"] {
            assert_eq!(labeled(s), Some(50));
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
            assert_eq!(labeled(s), None);
        }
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
