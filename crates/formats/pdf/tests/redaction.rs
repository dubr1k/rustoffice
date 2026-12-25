//! Удаление отмеченного: в копии не остаётся ни букв, ни точек, ни описаний.

use ro_codecs::Limits;
use ro_pdf::{Caption, Document, PdfSession, Rect};
use ro_pdf_format::PdfFile;

fn stream(head: &str, content: &str) -> String {
    let length = content.len();
    format!("<<{head}/Length {length}>>\nstream\n{content}\nendstream")
}

/// Строка с секретом, фон под ней, изображение, ссылка и структура, которая
/// повторяет текст.
fn sample(content: &str) -> Vec<u8> {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R/StructTreeRoot 8 0 R>>".to_owned(),
        "<</Type/Pages/Count 1/Kids[3 0 R]/MediaBox[0 0 300 400]>>".to_owned(),
        "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Annots[7 0 R]/Resources<</Font<</F 5 0 R>>/XObject<</P 6 0 R>>>>>>".to_owned(),
        stream("", content),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_owned(),
        stream(
            "/Type/XObject/Subtype/Image/Width 4/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8",
            "zzzz",
        ),
        "<</Type/Annot/Subtype/Link/Rect[30 295 120 320]/A<</S/URI/URI(https://example.com/secret)>>>>".to_owned(),
        "<</Type/StructTreeRoot/K<</S/P/ActualText(Orlova)>>>>".to_owned(),
    ];
    let mut output = b"%PDF-1.5\n".to_vec();
    let size = objects.len() + 1;
    let mut table = format!("xref\n0 {size}\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", output.len()));
        output.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let start = output.len();
    let tail = format!("{table}trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF");
    output.extend_from_slice(tail.as_bytes());
    output
}

fn redacted(content: &str, area: Rect) -> Result<(Document, Vec<u8>), String> {
    let (file, document) = PdfFile::open(sample(content), Limits::default()).unwrap();
    let mut session = PdfSession::new(document);
    let edit = session.model().redact(0, area, Caption::default());
    session.commit(edit.unwrap()).unwrap();
    let saved = file.write(session.model());
    let saved = saved.map_err(|error| format!("{error:?}"))?;
    let (_, reopened) = PdfFile::open(saved.clone(), Limits::default()).unwrap();
    Ok((reopened, saved))
}

fn has(bytes: &[u8], text: &str) -> bool {
    bytes
        .windows(text.len())
        .any(|part| part == text.as_bytes())
}

#[test]
fn matching_lines_are_reviewed_together_and_erased_in_white() {
    let content =
        "BT /F 20 Tf 30 300 Td (Orlova A) Tj 0 -60 Td (Keep line) Tj 0 -60 Td (Orlova B) Tj ET";
    let (file, doc) = PdfFile::open(sample(content), Limits::default()).unwrap();
    let mut session = PdfSession::new(doc);
    let found = session.model().lines_to_mark("Orlova").unwrap();
    assert_eq!(found.len(), 2);
    assert!(session.model().mark_matching_lines("orlova").is_err());
    session
        .commit(session.model().mark_matching_lines("Orlova").unwrap())
        .unwrap();
    assert_eq!(session.model().count_marks(), 2);
    assert!(!session.model().redacts);
    assert!(session.undo());
    assert_eq!(session.model().count_marks(), 0);
    assert!(session.redo());
    session
        .commit(session.model().apply_redactions_with_fill(true).unwrap())
        .unwrap();
    let saved = file.write(session.model()).unwrap();
    let (_, doc) = PdfFile::open(saved.clone(), Limits::default()).unwrap();
    assert_eq!(doc.pages[0].plain_text().trim(), "Keep line");
    assert!(!has(&saved, "Orlova"));
    let fill = |bytes: Vec<u8>| {
        let render = ro_render_pdf::Renderer::open(bytes.into()).unwrap();
        let image = render.page(0, 1.0).unwrap();
        let pos = (image.width * 94 + 51) * 4;
        image.pixels[pos..pos + 3].to_vec()
    };
    assert_eq!(fill(saved), [255; 3]);
    assert!(session.undo());
    assert!(!session.model().whiteout && !session.model().redacts);
    session
        .commit(session.model().apply_redactions().unwrap())
        .unwrap();
    assert_eq!(fill(file.write(session.model()).unwrap()), [0; 3]);
}

#[test]
fn marked_text_links_and_structure_are_gone() {
    let content = "BT /F 20 Tf 30 300 Td (Orlova) Tj 0 -60 Td (Open line) Tj ET";
    let (document, bytes) = redacted(content, Rect::new(25.0, 78.0, 110.0, 28.0)).unwrap();
    let page = &document.pages[0];
    assert_eq!(page.plain_text().trim(), "Open line");
    assert!(page.annotations.is_empty() && page.links.is_empty());
    for secret in ["Orlova", "secret", "StructTreeRoot", "Redact"] {
        assert!(!has(&bytes, secret), "{secret}");
    }
}

#[test]
fn a_part_of_an_image_is_erased() {
    let content = "q 200 0 0 50 50 100 cm /P Do Q";
    let (document, bytes) = redacted(content, Rect::new(50.0, 240.0, 40.0, 70.0)).unwrap();
    assert_eq!(document.pages[0].shown_images().count(), 1);
    assert!(!has(&bytes, "zzzz"));
}

#[test]
fn the_file_without_an_order_keeps_the_marked_text() {
    let content = "BT /F 20 Tf 30 300 Td (Orlova) Tj ET";
    let (file, document) = PdfFile::open(sample(content), Limits::default()).unwrap();
    let mut session = PdfSession::new(document);
    let kind = ro_pdf::AnnotationKind::Redaction;
    let area = Rect::new(25.0, 78.0, 110.0, 28.0);
    let edit = session.model().annotate(0, kind, area, "", "");
    session.commit(edit.unwrap()).unwrap();
    let saved = file.write(session.model()).unwrap();
    let (_, reopened) = PdfFile::open(saved, Limits::default()).unwrap();
    assert_eq!(reopened.pages[0].plain_text().trim(), "Orlova");
    assert_eq!(reopened.count_marks(), 1);
}
