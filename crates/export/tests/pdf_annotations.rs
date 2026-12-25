//! Отчёт не включает текст под пометками и скрытые данные PDF.

use std::{fmt::Write, path::Path, sync::Arc};

use ro_documents::{OpenDocument, OpenOptions};
use ro_export::{ExportError, Format, Order, Source, export};
use ro_i18n::Language;
use ro_pdf::{AnnotationKind, Rect};
use ro_tasks::Cancel;

fn report(document: OpenDocument, range: &str) -> Result<(String, usize), ExportError> {
    let source = Source::new(document, None, Arc::new(|_, _| None));
    let order = Order {
        pages: Some(range.parse().unwrap()),
        ..Order::new(Format::Annotations, Language::Russian)
    };
    let done = export(source, &order, &Cancel::new(), &|i, n| assert!(i < n))?;
    assert_eq!(done.files.len(), 1);
    let output = &done.files[0];
    assert!(output.page.is_none());
    Ok((
        String::from_utf8(output.bytes.clone()).unwrap(),
        done.notes.len(),
    ))
}

#[test]
fn report_groups_only_selected_pages_and_includes_pending_edits() {
    assert_eq!(Format::of_path(Path::new("x.txt")), Some(Format::Txt));
    assert_eq!(Format::from_id("annotations"), Some(Format::Annotations));
    assert!(Format::Annotations.fits(Path::new("x.txt")));
    let bytes = include_bytes!("../../../fixtures/synthetic/F01.pdf");
    let mut pdf = OpenDocument::open(bytes.to_vec(), &OpenOptions::default()).unwrap();
    let OpenDocument::Pdf(opened) = &mut pdf else {
        panic!("не PDF")
    };
    for (number, top, comment) in [
        (0, 130.0, "Второй"),
        (0, 80.0, "Первый"),
        (1, 50.0, "Не выбран"),
        (3, 80.0, "Последний"),
    ] {
        let area = Rect::new(72.0, top, 122.0, 22.0);
        let edit = opened
            .session
            .model()
            .annotate(number, AnnotationKind::Highlight, area, comment, "Анна")
            .unwrap();
        opened.session.commit(edit).unwrap();
    }
    let (text, warnings) = report(pdf.clone(), "1,4").unwrap();
    assert_eq!(warnings, 0);
    assert_eq!(text.matches("Страница 1").count(), 1);
    assert!(text.contains("Страница 4"));
    assert_eq!(text.matches("Анна").count(), 3);
    assert!(text.contains("72.0") && text.contains("122.0"));
    assert!(text.find("Первый").unwrap() < text.find("Второй").unwrap());
    assert!(text.find("Второй").unwrap() < text.find("Последний").unwrap());
    assert!(!text.contains("Не выбран"));
    assert!(!text.contains("Delivery report"));
    let saved = pdf.write().unwrap();
    let again = OpenDocument::open(saved, &OpenOptions::default()).unwrap();
    assert_eq!(report(again, "1,4").unwrap().0, text);
}

// Дополнительная пометка из исходного файла с флагами, которых нет в модели.
fn annotated(extra: &str) -> OpenDocument {
    let parts = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 1/Kids[3 0 R]>>".to_owned(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Annots[4 0 R 5 0 R]>>".to_owned(),
        "<</Type/Annot/Subtype/Text/Rect[20 40 55 74]/Contents(Visible)/T(Author)>>".to_owned(),
        format!("<</Type/Annot{extra}/Contents(Secret)/T(Private)>>"),
    ];
    let mut pdf = String::from("%PDF-1.5\n");
    let mut table = String::from("xref\n0 6\n0000000000 65535 f \n");
    for (index, body) in parts.iter().enumerate() {
        writeln!(table, "{:010} 00000 n ", pdf.len()).unwrap();
        writeln!(pdf, "{} 0 obj\n{body}\nendobj", index + 1).unwrap();
    }
    let offset = pdf.len();
    write!(
        pdf,
        "{table}trailer\n<</Size 6/Root 1 0 R>>\nstartxref\n{offset}\n%%EOF"
    )
    .unwrap();
    OpenDocument::open(pdf.into_bytes(), &OpenOptions::default()).unwrap()
}

#[test]
fn hidden_conditional_and_clipped_notes_do_not_expose_author_or_text() {
    for flags in ["/F 1", "/F 2", "/F 32", "/F 256", "/CA 0", "/OC<<>>"] {
        let extra = format!("/Subtype/Text/Rect[22 78 52 98]{flags}");
        let (text, warnings) = report(annotated(&extra), "1").unwrap();
        assert_eq!(warnings, 1);
        assert!(text.contains("Author") && text.contains("Visible"));
        assert!(!text.contains("Private") && !text.contains("Secret"));
    }
    let (text, _) = report(annotated("/Subtype/Text/Rect[270 50 320 80]"), "1").unwrap();
    assert!(!text.contains("Private") && !text.contains("Secret"));
}

#[test]
fn unsafe_notes_block_the_whole_report() {
    for kind in [
        "/Redact",
        "/Unknown",
        "/Text/F(bad)",
        "/Text/RC(private)",
        "/Text/IRT 4 0 R",
    ] {
        let extra = format!("/Subtype{kind}/Rect[22 78 52 98]");
        assert!(
            matches!(report(annotated(&extra), "1"), Err(ExportError::PdfText(_))),
            "{kind}"
        );
    }
}

#[test]
fn no_file_for_empty_or_cancelled_report() {
    let bytes = include_bytes!("../../../fixtures/synthetic/F01.pdf");
    let pdf = OpenDocument::open(bytes.to_vec(), &OpenOptions::default()).unwrap();
    assert!(matches!(report(pdf, "1"), Err(ExportError::PdfText(_))));
    let pdf = annotated("/Subtype/Text/Rect[22 78 52 98]");
    let order = Order::new(Format::Annotations, Language::English);
    let cancel = Cancel::new();
    let source = Source::new(pdf, None, Arc::new(|_, _| None));
    let stopped = export(source, &order, &cancel, &|_, _| cancel.cancel());
    assert!(matches!(stopped, Err(ExportError::Cancelled)));
}
