//! Каждый вид документа превращается в страницы.

use std::sync::Arc;

use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_export::{ExportError, Format, Order, Source, export};
use ro_i18n::Language;
use ro_macros::{ModuleKind, Program, Project};
use ro_tasks::Cancel;

fn source(document: OpenDocument) -> Source {
    Source::new(document, None, Arc::new(|_, _| None))
}

fn note(text: &str) -> OpenDocument {
    OpenDocument::open(text.as_bytes().to_vec(), &OpenOptions::default()).unwrap()
}

fn text(pdf: Vec<u8>) -> (usize, String) {
    let opened = OpenDocument::open(pdf, &OpenOptions::default()).unwrap();
    let OpenDocument::Pdf(opened) = opened else {
        panic!("не PDF");
    };
    let pages = &opened.session.model().pages;
    let lines = pages.iter().flat_map(|page| &page.text);
    let text = lines.map(|line| line.text.clone() + "\n").collect();
    (pages.len(), text)
}

#[test]
fn note_becomes_pages_with_text() {
    let body = "Обычный абзац заметки.\n\n".repeat(120);
    let order = Order::new(Format::Pdf, Language::Russian);
    let document = note(&format!("# Отчёт\n\n{body}"));
    let done = export(source(document), &order, &Cancel::new(), &|_, _| {}).unwrap();
    let (count, text) = text(done.files[0].bytes.clone());
    assert!(count > 2);
    assert!(text.contains("Отчёт") && text.contains("Обычный абзац заметки."));
}

#[test]
fn an_archive_file_names_its_standard() {
    let order = Order::new(Format::PdfA, Language::Russian);
    let document = note("# Отчёт\n\nОбычный абзац.");
    let done = export(source(document), &order, &Cancel::new(), &|_, _| {}).unwrap();
    let bytes = &done.files[0].bytes;
    let has = |text: &[u8]| bytes.windows(text.len()).any(|part| part == text);
    assert!(has(b"pdfaid:part") && has(b"/OutputIntent"));
    let opened = OpenDocument::open(bytes.clone(), &OpenOptions::default()).unwrap();
    let mut notices = opened.notices().into_iter();
    assert!(notices.any(|notice| notice.get(Language::English).contains("PDF/A")));
    assert!(!Format::of(DocumentKind::Pdf).contains(&Format::PdfA));
}

#[test]
fn chosen_pages_become_images() {
    let body = "Абзац.\n\n".repeat(200);
    let order = Order {
        pages: Some("2-3".parse().unwrap()),
        dpi: 72,
        ..Order::new(Format::Png, Language::Russian)
    };
    let done = export(source(note(&body)), &order, &Cancel::new(), &|_, _| {}).unwrap();
    let numbers: Vec<_> = done.files.iter().map(|file| file.page).collect();
    assert_eq!(numbers, [Some(2), Some(3)]);
    assert!(done.files[0].bytes.starts_with(b"\x89PNG"));
}

#[test]
fn blank_documents_and_refusals() {
    let order = Order::new(Format::Pdf, Language::English);
    let blank = |kind| OpenDocument::blank(kind, &OpenOptions::default()).unwrap();
    let run = |document| export(source(document), &order, &Cancel::new(), &|_, _| {});
    assert_eq!(run(blank(DocumentKind::Writer)).unwrap().files.len(), 1);
    let sheets = run(blank(DocumentKind::Sheets));
    assert!(matches!(sheets, Err(ExportError::Empty)));
    let cancel = Cancel::new();
    cancel.cancel();
    let stopped = export(source(note("текст")), &order, &cancel, &|_, _| {});
    assert!(matches!(stopped, Err(ExportError::Cancelled)));
}

const NOTE: &str = "\
# План

Текст с **важным** словом, [ссылкой](https://example.org/) и сноской[^а].

3. третий
4. четвёртый
   - [x] сделано

| Имя | Сумма |
|---|--:|
| Ряд | 10 |

$$\\frac{a}{b}$$

<script>alert(1)</script>

![схема](https://example.org/a.png)

[^а]: Пояснение.
";

#[test]
fn note_becomes_one_page_without_scripts() {
    let order = Order::new(Format::Html, Language::Russian);
    let done = export(source(note(NOTE)), &order, &Cancel::new(), &|_, _| {}).unwrap();
    let page = String::from_utf8(done.files[0].bytes.clone()).unwrap();
    for part in [
        "<h1 id=\"план\">План</h1>",
        "<strong>важным</strong>",
        "<a href=\"https://example.org/\">ссылкой</a>",
        "<ol start=\"3\">",
        "<mfrac>",
        "<li id=\"fn-1\">",
        "&lt;script&gt;",
    ] {
        assert!(page.contains(part), "{part}");
    }
    assert!(!page.contains("<script") && !page.contains("<img"));
    assert!(done.has_losses);
}

#[test]
fn note_becomes_editable_document() {
    let order = Order::new(Format::Docx, Language::Russian);
    let done = export(source(note(NOTE)), &order, &Cancel::new(), &|_, _| {}).unwrap();
    let bytes = done.files[0].bytes.clone();
    let opened = OpenDocument::open(bytes, &OpenOptions::default()).unwrap();
    let OpenDocument::Writer(opened) = opened else {
        panic!("не DOCX");
    };
    let document = opened.session.model();
    let first = &document.paragraphs()[0];
    assert_eq!(first.content.text(), "План");
    assert_eq!(document.heading_level(first), Some(1));
    assert_eq!(document.tables.len(), 1);
    assert!(document.tables[0].row_lines[0].is_heading);
    assert_eq!(document.notes[0].text, "Пояснение.");
    let marks = document.paragraphs().iter();
    let marks: Vec<_> = marks.filter_map(|p| p.list.as_ref()).collect();
    assert_eq!(marks[0].label, "3.");
    assert_eq!((marks[2].label.as_str(), marks[2].level), ("◦", 1));
    let objects = document
        .paragraphs()
        .iter()
        .flat_map(|p| p.content.objects());
    assert!(objects.into_iter().any(|object| object.equation.is_some()));
}

#[test]
fn only_texts_become_web_pages() {
    let order = Order::new(Format::Html, Language::English);
    let blank = OpenDocument::blank(DocumentKind::Slides, &OpenOptions::default()).unwrap();
    let refused = export(source(blank), &order, &Cancel::new(), &|_, _| {});
    assert!(matches!(refused, Err(ExportError::Unsupported(..))));
    let order = Order {
        pages: Some("1".parse().unwrap()),
        ..order
    };
    let refused = export(source(note(NOTE)), &order, &Cancel::new(), &|_, _| {});
    assert!(matches!(refused, Err(ExportError::NoPages(Format::Html))));
}

#[test]
fn old_formats_keep_the_vba_project() {
    for (kind, format) in [
        (DocumentKind::Writer, Format::Doc),
        (DocumentKind::Sheets, Format::Xls),
        (DocumentKind::Slides, Format::Ppt),
    ] {
        let mut document = OpenDocument::blank(kind, &OpenOptions::default()).unwrap();
        let program = match kind {
            DocumentKind::Writer => Program::Word,
            DocumentKind::Sheets => Program::Excel,
            _ => Program::PowerPoint,
        };
        let project = Project::blank(program);
        let code = "Sub A()\nEnd Sub";
        let project = project.with_module("Module1", ModuleKind::Procedural, code);
        let project = Some(Arc::new(project.unwrap()));
        match &mut document {
            OpenDocument::Writer(own) => own.session.brief(|own| own.macros = project.clone()),
            OpenDocument::Sheets(own) => own.session.brief(|own| own.macros = project.clone()),
            OpenDocument::Slides(own) => own.session.brief(|own| own.macros = project.clone()),
            _ => {}
        }
        let order = Order::new(format, Language::English);
        let done = export(source(document), &order, &Cancel::new(), &|_, _| {}).unwrap();
        let bytes = done.files[0].bytes.clone();
        let again = OpenDocument::open(bytes, &OpenOptions::default()).unwrap();
        assert!(ro_macros::says_same(again.macros(), project.as_ref()));
        // Из прежнего формата код попадает и в новый.
        let bytes = again.write_as(again.plain_extension()).unwrap();
        let last = OpenDocument::open(bytes, &OpenOptions::default()).unwrap();
        assert!(ro_macros::says_same(last.macros(), project.as_ref()));
    }
}

fn mixed_pdf() -> OpenDocument {
    let bytes = include_bytes!("../../../fixtures/synthetic/F01.pdf");
    OpenDocument::open(bytes.to_vec(), &OpenOptions::default()).unwrap()
}

fn txt(pages: &str) -> Order {
    Order {
        pages: Some(pages.parse().unwrap()),
        ..Order::new(Format::Txt, Language::Russian)
    }
}

#[test]
fn pdf_text_includes_confirmed_ocr_and_only_chosen_pages() {
    let mut document = mixed_pdf();
    let OpenDocument::Pdf(opened) = &mut document else {
        panic!("не PDF")
    };
    let rect = ro_pdf::Rect::new(72.0, 80.0, 144.0, 50.0);
    let layer = ro_pdf::OcrLayer {
        region: rect,
        words: vec![ro_pdf::OcrWord {
            text: "Проверено".to_owned(),
            rect,
            confidence: 95.0,
            corrected: false,
            line: 0,
        }],
        language: "rus".to_owned(),
        ..Default::default()
    };
    let edit = opened.session.model().accept_ocr(1, layer).unwrap();
    opened.session.commit(edit).unwrap();
    let done = export(
        source(document),
        &txt("1-2"),
        &Cancel::new(),
        &|page, count| {
            assert_eq!(count, 2);
            assert!(page < count);
        },
    )
    .unwrap();
    assert!(done.notes.is_empty());
    assert_eq!(done.files.len(), 1);
    assert_eq!(done.files[0].page, None);
    let text = std::str::from_utf8(&done.files[0].bytes).unwrap();
    assert!(text.contains("Delivery report"));
    assert!(text.ends_with("\n\nПроверено"));
    assert!(!text.contains("Attachment"));
}

#[test]
fn pdf_text_reports_scans_and_respects_cancellation() {
    let run =
        |document, pages: &str| export(source(document), &txt(pages), &Cancel::new(), &|_, _| {});
    assert!(matches!(
        run(mixed_pdf(), "2"),
        Err(ExportError::PdfText(_))
    ));
    assert_eq!(run(mixed_pdf(), "1-2").unwrap().notes.len(), 1);
    assert!(matches!(
        run(note("нет"), "1"),
        Err(ExportError::Unsupported(..))
    ));
    let cancel = Cancel::new();
    let result = export(source(mixed_pdf()), &txt("1,4"), &cancel, &|_, _| {
        cancel.cancel()
    });
    assert!(matches!(result, Err(ExportError::Cancelled)));
}

#[test]
fn pdf_text_never_exposes_pending_redactions() {
    let mut document = mixed_pdf();
    let OpenDocument::Pdf(opened) = &mut document else {
        panic!("не PDF")
    };
    let rect = ro_pdf::Rect::new(65.0, 60.0, 400.0, 100.0);
    let edit = opened
        .session
        .model()
        .annotate(0, ro_pdf::AnnotationKind::Redaction, rect, "", "")
        .unwrap();
    opened.session.commit(edit).unwrap();
    let run = |doc, pages: &str| export(source(doc), &txt(pages), &Cancel::new(), &|_, _| {});
    assert!(matches!(
        run(document.clone(), "1"),
        Err(ExportError::PdfText(_))
    ));
    assert!(run(document, "4").is_ok());
}
