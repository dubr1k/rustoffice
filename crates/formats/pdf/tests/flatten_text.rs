//! Сведение FreeText с поиском по кириллице, поворотом и повторным открытием.

use ro_codecs::Limits;
use ro_pdf::{AnnotationKind, PdfSession, Rect};
use ro_pdf_format::{PdfError, PdfFile};

fn source() -> Vec<u8> {
    let content = "BT /F 12 Tf 25 350 Td (Original) Tj ET";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Count 2/Kids[3 0 R 4 0 R]/MediaBox[10 20 310 420]/Resources<</Font<</F 5 0 R>>>>>>".into(),
        "<</Type/Page/Parent 2 0 R/Contents 6 0 R>>".into(),
        "<</Type/Page/Parent 2 0 R/Rotate 90>>".into(),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
        format!("<</Length {}>>\nstream\n{content}\nendstream",content.len()),
    ];
    let mut output = b"%PDF-1.5\n".to_vec();
    let mut table = "xref\n0 7\n0000000000 65535 f \n".to_string();
    for (index, body) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", output.len()));
        output.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let tail = format!(
        "{table}trailer\n<</Size 7/Root 1 0 R>>\nstartxref\n{}\n%%EOF",
        output.len()
    );
    output.extend_from_slice(tail.as_bytes());
    output
}

fn marked() -> Vec<u8> {
    let (file, document) = PdfFile::open(source(), Limits::default()).unwrap();
    let mut session = PdfSession::new(document);
    let note = session
        .model()
        .annotate(
            0,
            AnnotationKind::TextBox,
            Rect::new(25., 110., 190., 64.),
            "Дата\tдела\nПроверено",
            "",
        )
        .unwrap();
    session.commit(note).unwrap();
    let label = ro_pdf::PageLabel {
        prefix: "Лист ".into(),
        ..Default::default()
    };
    let labels = session.model().add_page_labels(0..2, &label).unwrap();
    session.commit(labels).unwrap();
    file.write(session.model()).unwrap()
}

#[test]
fn original_and_new_text_are_present_exactly_once() {
    let (file, _) = PdfFile::open(marked(), Limits::default()).unwrap();
    let bytes = file.flattened().unwrap();
    let (again, doc) = PdfFile::open(bytes.clone(), Limits::default()).unwrap();
    let lines = |page: usize| {
        doc.pages[page]
            .text
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines(0),
        ["Original", "Дата    дела", "Проверено", "Лист 1"]
    );
    assert_eq!(lines(1), ["Лист 2"]);
    assert!(doc.pages.iter().all(|page| page.annotations.is_empty()));
    assert_eq!(again.flattened().unwrap(), bytes);
}

#[test]
fn the_version_key_does_not_authorize_mismatched_contents() {
    let mut bytes = marked();
    // В Contents меняем порядок двух букв, не меняя их состав или AP.
    let at = bytes.windows(8).position(|s| s == b"04140430").unwrap();
    bytes[at..at + 8].copy_from_slice(b"04300414");
    let (file, _) = PdfFile::open(bytes, Limits::default()).unwrap();
    assert!(matches!(
        file.flattened(),
        Err(PdfError::Verification { page: 0 })
    ));
}

#[test]
fn visible_labels_precede_the_hidden_ocr_layer_and_preserve_its_index() {
    let (file, document) = PdfFile::open(source(), Limits::default()).unwrap();
    let mut session = PdfSession::new(document);
    let layer = ro_pdf::OcrLayer {
        region: Rect::new(30., 180., 180., 32.),
        language: "rus".into(),
        words: vec![ro_pdf::OcrWord {
            rect: Rect::new(40., 190., 36., 12.),
            text: "Тест".into(),
            confidence: 92.,
            line: 0,
            corrected: false,
        }],
        turns: 0,
    };
    session
        .commit(session.model().accept_ocr(0, layer.clone()).unwrap())
        .unwrap();
    session
        .commit(
            session
                .model()
                .add_page_labels(0..1, &Default::default())
                .unwrap(),
        )
        .unwrap();
    let saved = file.write(session.model()).unwrap();
    let (saved, _) = PdfFile::open(saved, Limits::default()).unwrap();
    let (_, doc) = PdfFile::open(saved.flattened().unwrap(), Limits::default()).unwrap();
    assert_eq!(doc.pages[0].ocr, [layer]);
    assert_eq!(doc.pages[0].text.len(), 2);
    assert_eq!(doc.pages[0].text[1].text, "1");
}
