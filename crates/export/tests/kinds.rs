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

#[test]
fn excel_table_is_opt_in_for_pdf_only() {
    let path = std::path::Path::new("items.xlsx");
    assert_eq!(Format::of_path(path), Some(Format::Xlsx));
    let format = Format::from_id("xlsx_table").unwrap();
    assert_eq!(format, Format::XlsxTable);
    assert!(format.fits(path) && format.is_paged());
    assert!(Format::of(DocumentKind::Pdf).contains(&format));
    assert!(!Format::of(DocumentKind::Sheets).contains(&format));
}

#[test]
fn editable_powerpoint_uses_the_same_extension_only_by_explicit_request() {
    let path = std::path::Path::new("presentation.pptx");
    assert_eq!(Format::of_path(path), Some(Format::Pptx));
    let editable = Format::from_id("pptx_text").unwrap();
    assert_eq!(editable, Format::PptxText);
    assert!(editable.fits(path));
    assert!(editable.is_paged());
    assert!(!editable.fits(std::path::Path::new("bad.pptx_text")));
    assert!(Format::of(DocumentKind::Pdf).contains(&editable));
    assert!(!Format::of(DocumentKind::Slides).contains(&editable));
    assert!(!Format::of(DocumentKind::Markdown).contains(&editable));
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

#[test]
fn pdf_flat_copy_keeps_original_text_and_renders_the_unsaved_mark() {
    let mut document = mixed_pdf();
    let OpenDocument::Pdf(opened) = &mut document else {
        unreachable!()
    };
    let region = ro_pdf::Rect::new(72., 40., 100., 54.);
    let edit = opened
        .session
        .model()
        .annotate(0, ro_pdf::AnnotationKind::Rectangle, region, "", "test")
        .unwrap();
    opened.session.commit(edit).unwrap();
    let render = |document| {
        let order = Order {
            pages: Some("1".parse().unwrap()),
            dpi: 72,
            ..Order::new(Format::Png, Language::English)
        };
        export(source(document), &order, &Cancel::new(), &|_, _| {})
            .unwrap()
            .files
    };
    assert_ne!(render(mixed_pdf()), render(document.clone()));
    let order = Order {
        pages: Some("1".parse().unwrap()),
        ..Order::new(Format::FlatPdf, Language::English)
    };
    let done = export(source(document.clone()), &order, &Cancel::new(), &|_, _| {}).unwrap();
    let flat = OpenDocument::open(done.files[0].bytes.clone(), &OpenOptions::default()).unwrap();
    let OpenDocument::Pdf(opened) = &flat else {
        unreachable!()
    };
    let pages = &opened.session.model().pages;
    assert_eq!(pages.len(), 1);
    assert!(pages[0].plain_text().contains("Delivery report"));
    assert!(pages[0].annotations.is_empty());
    assert_eq!(render(document), render(flat));
    assert_eq!(
        Format::of_path(std::path::Path::new("x.pdf")),
        Some(Format::Pdf)
    );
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

#[test]
fn pdf_jpeg_keeps_page_numbers_and_white_background() {
    let order = Order {
        pages: Some("1,3".parse().unwrap()),
        dpi: 36,
        ..Order::new(Format::Jpeg, Language::Russian)
    };
    let done = export(
        source(mixed_pdf()),
        &order,
        &Cancel::new(),
        &|index, count| {
            assert_eq!(count, 2);
            assert!(index < count);
        },
    )
    .unwrap();
    let target = std::path::Path::new("Счёт.jpeg");
    let paths = ro_export::paths(target, &done.files);
    assert_eq!(
        paths,
        [
            target.with_file_name("Счёт-1.jpeg"),
            target.with_file_name("Счёт-3.jpeg")
        ]
    );
    for file in &done.files {
        let image = image::load_from_memory_with_format(&file.bytes, image::ImageFormat::Jpeg)
            .unwrap()
            .into_rgb8();
        assert_eq!(image.dimensions(), (298, 421));
        assert!(image.get_pixel(0, 0).0.iter().all(|&value| value >= 250));
        assert!(image.as_raw().iter().any(|&value| value < 180));
    }
}

#[test]
fn pdf_jpeg_accepts_both_extensions_and_checks_the_order() {
    assert_eq!(Format::Jpeg.id(), "jpeg");
    for extension in ["jpeg", "JPG"] {
        let target = std::path::Path::new("страница").with_extension(extension);
        assert_eq!(Format::from_id(extension), Some(Format::Jpeg));
        assert_eq!(Format::of_path(&target), Some(Format::Jpeg));
    }
    for kind in DocumentKind::ALL {
        assert_eq!(
            Format::of(kind).contains(&Format::Jpeg),
            kind == DocumentKind::Pdf
        );
    }
    let mut order = Order::new(Format::Jpeg, Language::Russian);
    let cancel = Cancel::new();
    let run = |order: &Order| export(source(mixed_pdf()), order, &cancel, &|_, _| {});
    order.dpi = ro_export::MAX_DPI + 1;
    assert!(matches!(run(&order), Err(ExportError::Density)));
    order.dpi = 36;
    cancel.cancel();
    assert!(matches!(run(&order), Err(ExportError::Cancelled)));
}
