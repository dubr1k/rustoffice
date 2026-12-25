//! Экспорт PDF в новые документы, проверка после повторного чтения файла.
use std::sync::Arc;

use ro_calc::{Cell, CellKey, Value};
use ro_documents::{OpenDocument, OpenOptions};
use ro_export::{ExportError, Format, Order, Source, export};
use ro_i18n::Language;
use ro_pdf::{AnnotationKind, OcrLayer, OcrWord, Rect};
use ro_tasks::Cancel;

fn pdf() -> OpenDocument {
    let bytes = include_bytes!("../../../fixtures/synthetic/F01.pdf");
    OpenDocument::open(bytes.to_vec(), &OpenOptions::default()).unwrap()
}

fn run(document: OpenDocument, format: Format, range: &str) -> Result<OpenDocument, ExportError> {
    let source = Source::new(document, None, Arc::new(|_, _| None));
    let order = Order {
        pages: Some(range.parse().unwrap()),
        dpi: 48,
        ..Order::new(format, Language::English)
    };
    let done = export(source, &order, &Cancel::new(), &|index, count| {
        assert!(index < count)
    })?;
    assert!(!done.notes.is_empty());
    assert_eq!(done.files.len(), 1);
    let mut files = done.files;
    let file = files.pop().unwrap();
    assert_eq!(file.page, None);
    assert!(file.bytes.starts_with(b"PK"));
    Ok(OpenDocument::open(file.bytes, &OpenOptions::default())?)
}

#[test]
fn word_has_editable_text_a_page_break_and_an_image() {
    let mut word = run(pdf(), Format::Docx, "1,3").unwrap();
    let OpenDocument::Writer(opened) = &mut word else {
        panic!("не DOCX")
    };
    let model = opened.session.model();
    let paragraphs = model.paragraphs();
    let first = paragraphs
        .iter()
        .find(|p| p.text().contains("Delivery report"))
        .unwrap();
    assert!(!paragraphs.iter().any(|p| p.text().contains("Attachment")));
    let last = paragraphs.last().unwrap();
    assert_eq!(last.format.page_break_before, Some(true));
    assert_eq!(last.content.objects().len(), 1);
    let caret = ro_writer::Selection::caret(ro_writer::Position::new(first.id, 0));
    opened
        .session
        .commit(model.insert_text(&caret, "Обновлено ").unwrap())
        .unwrap();
    let saved = word.write().unwrap();
    let OpenDocument::Writer(again) = OpenDocument::open(saved, &OpenOptions::default()).unwrap()
    else {
        panic!("не DOCX")
    };
    assert!(
        again
            .session
            .model()
            .paragraphs()
            .iter()
            .any(|p| p.text().contains("Обновлено Delivery report"))
    );
}

#[test]
fn sheet_positions_ocr_words_preserves_empty_columns_and_never_runs_formulas() {
    let mut input = pdf();
    let OpenDocument::Pdf(opened) = &mut input else {
        panic!("не PDF")
    };
    let word = |x, y, text: &str| OcrWord {
        text: text.to_owned(),
        rect: Rect::new(x, y, 35., 10.),
        confidence: 99.,
        corrected: false,
        line: y as u32,
    };
    let layer = OcrLayer {
        region: Rect::new(0., 0., 460., 240.),
        language: "rus".to_owned(),
        words: vec![
            word(300., 40., "Код"),
            word(40., 40., "Сумма"),
            word(150., 41., "Номер"),
            word(40., 80., "=1+1"),
            word(300., 80., "0012"),
            word(40., 120., "За"),
            word(78., 120., "год"),
        ],
        ..Default::default()
    };
    let edit = opened.session.model().accept_ocr(1, layer).unwrap();
    opened.session.commit(edit).unwrap();
    let output = run(input, Format::Xlsx, "2,4").unwrap();
    let OpenDocument::Sheets(opened) = &output else {
        panic!("не XLSX")
    };
    let book = &opened.session.model().book;
    assert_eq!(book.sheets().len(), 2);
    let sheet = book.sheet_by_name("Page 2").unwrap();
    let cell = |row, col| book.view(CellKey::new(sheet.id, Cell::new(row, col)));
    assert_eq!(cell(0, 0).value, Value::text("Сумма"));
    assert_eq!(cell(0, 1).value, Value::text("Номер"));
    assert_eq!(cell(1, 0).value, Value::text("=1+1"));
    assert!(cell(1, 0).formula.is_none());
    assert!(cell(1, 1).value.is_blank());
    assert_eq!(cell(1, 2).value, Value::text("0012"));
    assert_eq!(cell(2, 0).value, Value::text("За год"));
    assert!(book.sheet_by_name("Page 4").is_some());
    output.write().unwrap();
    assert!(matches!(
        run(pdf(), Format::Xlsx, "2"),
        Err(ExportError::PdfText(_))
    ));
}

#[test]
fn slide_per_page_preserves_the_visible_orientation() {
    let output = run(pdf(), Format::Pptx, "1,4").unwrap();
    let OpenDocument::Slides(opened) = &output else {
        panic!("не PPTX")
    };
    let deck = opened.session.model();
    assert_eq!(deck.slides.len(), 2);
    for slide in &deck.slides {
        assert_eq!(slide.shapes.len(), 1);
        let shape = &slide.shapes[0];
        assert_eq!(shape.kind, ro_slides::ShapeKind::Picture);
        assert!(shape.frame.width <= deck.width);
        assert!(shape.frame.height <= deck.height);
    }
    let first = deck.slides[0].shapes[0].frame;
    let last = deck.slides[1].shapes[0].frame;
    assert!(first.height > first.width);
    assert!(last.height < last.width);
    output.write().unwrap();
}

#[test]
fn conversion_checks_redaction_and_cancellation_before_exposing_content() {
    let mut input = pdf();
    let OpenDocument::Pdf(opened) = &mut input else {
        panic!("не PDF")
    };
    let rect = Rect::new(50., 50., 200., 150.);
    let edit = opened
        .session
        .model()
        .annotate(0, AnnotationKind::Redaction, rect, "", "")
        .unwrap();
    opened.session.commit(edit).unwrap();
    for format in [Format::Docx, Format::Xlsx, Format::Pptx, Format::PptxText] {
        assert!(matches!(
            run(input.clone(), format, "1"),
            Err(ExportError::PdfText(_))
        ));
        let cancel = Cancel::new();
        let source = Source::new(pdf(), None, Arc::new(|_, _| None));
        let order = Order::new(format, Language::Russian);
        let result = export(source, &order, &cancel, &|_, _| cancel.cancel());
        assert!(matches!(result, Err(ExportError::Cancelled)));
    }
}

#[test]
fn markdown_docx_still_rejects_page_ranges() {
    let note = OpenDocument::open(b"text".to_vec(), &OpenOptions::default()).unwrap();
    assert!(matches!(
        run(note, Format::Docx, "1"),
        Err(ExportError::NoPages(_))
    ));
}

#[test]
fn same_selection_produces_the_same_copy() {
    for format in [Format::Docx, Format::Xlsx, Format::Pptx, Format::PptxText] {
        let make = || {
            let source = Source::new(pdf(), None, Arc::new(|_, _| None));
            let order = Order {
                pages: Some("1".parse().unwrap()),
                dpi: 48,
                ..Order::new(format, Language::Russian)
            };
            export(source, &order, &Cancel::new(), &|_, _| {})
                .unwrap()
                .files
        };
        let first = make();
        let second = make();
        assert!(first == second, "{format:?}");
    }
}

#[test]
fn illustrative_regions_and_confirmed_ocr_are_exported_with_editable_text() {
    let mut source = pdf();
    let OpenDocument::Pdf(opened) = &mut source else {
        panic!("не PDF")
    };
    let region = Rect::new(72., 40., 240., 24.);
    let layer = OcrLayer {
        region,
        words: vec![OcrWord {
            text: "Согласовано".to_owned(),
            rect: region,
            confidence: 99.,
            corrected: false,
            line: 1,
        }],
        language: "rus".to_owned(),
        ..Default::default()
    };
    let edit = opened.session.model().accept_ocr(1, layer).unwrap();
    opened.session.commit(edit).unwrap();
    let output = run(source, Format::Docx, "2,4").unwrap();
    let OpenDocument::Writer(opened) = output else {
        panic!("не DOCX")
    };
    let paragraphs = opened.session.model().paragraphs();
    assert!(paragraphs.iter().any(|p| p.text().contains("Согласовано")));
    assert!(paragraphs.iter().any(|p| p.text().contains("Attachment")));
    assert_eq!(
        paragraphs.iter().flat_map(|p| p.content.objects()).count(),
        2
    );
}

#[test]
fn presentation_embeds_the_unsaved_picture_in_the_rendered_page() {
    use image::{ExtendedColorType, ImageEncoder};
    let mut red = Vec::new();
    image::codecs::png::PngEncoder::new(&mut red)
        .write_image(&[255, 0, 0, 255].repeat(64), 8, 8, ExtendedColorType::Rgba8)
        .unwrap();
    let picture = ro_pdf::Picture {
        data: red.into(),
        width: 8,
        height: 8,
        orientation: 1,
    };
    let mut source = pdf();
    let OpenDocument::Pdf(opened) = &mut source else {
        panic!("не PDF")
    };
    let area = Rect::new(200., 260., 120., 120.);
    let edit = opened
        .session
        .model()
        .insert_picture(0, Some(area), picture, "Печать", "")
        .unwrap();
    opened.session.commit(edit).unwrap();
    let output = run(source, Format::Pptx, "1").unwrap();
    let OpenDocument::Slides(opened) = output else {
        panic!("не PPTX")
    };
    let picture = &opened.session.model().slides[0].shapes[0];
    let image = opened
        .file
        .resource(picture.resource.as_deref().unwrap())
        .unwrap();
    let raster = image::load_from_memory(image).unwrap().to_rgb8();
    let pixel = raster.get_pixel(170, 210);
    assert!(
        pixel[0] > 230 && pixel[1] < 20 && pixel[2] < 20,
        "{pixel:?}"
    );
}

fn page_with(stream: &str) -> OpenDocument {
    use std::fmt::Write;
    let parts = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 1/Kids[3 0 R]>>".to_owned(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 350 400]/Contents 4 0 R\
         /Resources<</Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>>>>>"
            .to_owned(),
        format!("<</Length {}>>\nstream\n{stream}\nendstream", stream.len()),
    ];
    let mut pdf = String::from("%PDF-1.5\n");
    let mut xref = String::from("xref\n0 5\n0000000000 65535 f \n");
    for (index, body) in parts.iter().enumerate() {
        writeln!(xref, "{:010} 00000 n ", pdf.len()).unwrap();
        writeln!(pdf, "{} 0 obj\n{body}\nendobj", index + 1).unwrap();
    }
    let at = pdf.len();
    write!(
        pdf,
        "{xref}trailer\n<</Size 5/Root 1 0 R>>\nstartxref\n{at}\n%%EOF"
    )
    .unwrap();
    OpenDocument::open(pdf.into_bytes(), &OpenOptions::default()).unwrap()
}

#[test]
fn native_pdf_table_recovers_cells_even_when_drawn_by_column() {
    let stream = "BT /F 12 Tf 40 310 Td (Item) Tj 0 -25 Td (A) Tj \
                  210 25 Td (Cost) Tj 0 -25 Td (=5*2) Tj ET";
    let input = page_with(stream);
    let OpenDocument::Sheets(output) = run(input, Format::Xlsx, "1").unwrap() else {
        panic!("не XLSX")
    };
    let book = &output.session.model().book;
    let sheet = book.sheets()[0].id;
    let cell = |row, col| book.view(CellKey::new(sheet, Cell::new(row, col)));
    assert_eq!(cell(0, 0).value, Value::text("Item"));
    assert_eq!(cell(0, 1).value, Value::text("Cost"));
    assert_eq!(cell(1, 0).value, Value::text("A"));
    assert_eq!(cell(1, 1).value, Value::text("=5*2"));
    assert!(cell(1, 1).formula.is_none());
}

#[test]
fn pptx_text_separates_graphics_and_edits_real_text_without_a_ghost() {
    // Красный квадрат внизу остаётся частью фона, буквы с него убираются.
    let input = page_with("BT /F 24 Tf 40 310 Td (Ready) Tj ET q 1 0 0 rg 20 20 50 50 re f Q");
    let mut output = run(input, Format::PptxText, "1").unwrap();
    let OpenDocument::Slides(opened) = &mut output else {
        panic!("не PPTX")
    };
    let deck = opened.session.model();
    let slide = &deck.slides[0];
    assert_eq!(slide.shapes.len(), 2);
    let background = &slide.shapes[0];
    let bytes = opened
        .file
        .resource(background.resource.as_deref().unwrap())
        .unwrap();
    let raster = image::load_from_memory(bytes).unwrap().to_rgb8();
    assert!(
        raster
            .rows()
            .take(110)
            .flatten()
            .all(|pixel| pixel.0 == [255; 3])
    );
    let [red, green, blue] = raster.get_pixel(30, 240).0;
    assert!(red > 230 && green < 20 && blue < 20);
    let label = &slide.shapes[1];
    assert!(label.is_text_box);
    assert_eq!(label.plain_text(), "Ready");
    let left = background.frame.x + background.frame.width * 40 / 350;
    assert!((label.frame.x - left).abs() < ro_slides::EMU_PER_POINT);
    assert!(label.frame.y > background.frame.y);
    assert!(label.frame.y < background.frame.y + background.frame.height / 3);
    let change = deck.set_text((slide.id, label.id), "Готово").unwrap();
    opened.session.commit(change).unwrap();
    let saved = output.write().unwrap();
    let OpenDocument::Slides(again) = OpenDocument::open(saved, &OpenOptions::default()).unwrap()
    else {
        panic!("не PPTX")
    };
    assert_eq!(
        again.session.model().slides[0].shapes[1].plain_text(),
        "Готово"
    );
}

#[test]
fn pptx_text_preserves_scans_and_rotated_pages_and_warns() {
    let source = Source::new(pdf(), None, Arc::new(|_, _| None));
    let order = Order {
        pages: Some("1,2,4".parse().unwrap()),
        dpi: 48,
        ..Order::new(Format::PptxText, Language::English)
    };
    let mut result = export(source, &order, &Cancel::new(), &|_, _| {}).unwrap();
    assert!(
        result
            .notes
            .iter()
            .any(|note| note.get(Language::English).contains("full-page images"))
    );
    let bytes = result.files.pop().unwrap().bytes;
    let OpenDocument::Slides(opened) = OpenDocument::open(bytes, &OpenOptions::default()).unwrap()
    else {
        panic!("не PPTX")
    };
    let slides = &opened.session.model().slides;
    assert_eq!(slides.len(), 3);
    assert_eq!(slides[0].shapes.len(), 5);
    assert_eq!(slides[0].shapes[1].plain_text(), "Delivery report");
    for slide in &slides[1..] {
        assert_eq!(slide.shapes.len(), 1);
        assert_eq!(slide.shapes[0].kind, ro_slides::ShapeKind::Picture);
    }
}

#[test]
fn pptx_text_keeps_covered_content_out_of_editable_shapes() {
    for cover in ["0 g", "1 g"] {
        let input = page_with(&format!(
            "BT /F 18 Tf 40 310 Td (Private) Tj ET {cover} 0 280 250 100 re f"
        ));
        let OpenDocument::Slides(opened) = run(input, Format::PptxText, "1").unwrap() else {
            panic!("не PPTX")
        };
        let shapes = &opened.session.model().slides[0].shapes;
        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].kind, ro_slides::ShapeKind::Picture);
        assert!(shapes[0].plain_text().is_empty());
    }
}

fn check_flow(stream: &str, expected: &str) {
    let input = page_with(stream);
    let source = Source::new(input.clone(), None, Arc::new(|_, _| None));
    let order = Order::new(Format::Txt, Language::English);
    let done = export(source, &order, &Cancel::new(), &|_, _| {}).unwrap();
    assert_eq!(done.files[0].bytes, expected.as_bytes());

    let OpenDocument::Writer(output) = run(input, Format::Docx, "1").unwrap() else {
        panic!("не DOCX")
    };
    let lines: Vec<_> = output
        .session
        .model()
        .paragraphs()
        .iter()
        .map(|p| p.text())
        .collect();
    assert_eq!(lines.join("\n"), expected);
}

#[test]
fn flow_reads_interleaved_columns_top_to_bottom_in_both_exports() {
    check_flow(
        "BT /F 13 Tf 1 0 0 1 25 370 Tm (FIELD NOTES) Tj
        /F 8 Tf
        1 0 0 1 25 330 Tm (The river follows the old road.) Tj
        1 0 0 1 185 330 Tm (Across the hills we saw a lake.) Tj
        1 0 0 1 25 318 Tm (From the bridge we could see) Tj
        1 0 0 1 185 318 Tm (A path led us through the trees) Tj
        1 0 0 1 25 306 Tm (the first light on the far bank.) Tj
        1 0 0 1 185 306 Tm (and down to the western shore.) Tj
        1 0 0 1 25 294 Tm (Our boat was still at the pier.) Tj
        1 0 0 1 185 294 Tm (We left a small marker there.) Tj ET",
        "FIELD NOTES\nThe river follows the old road.\nFrom the bridge we could see\nthe first light on the far bank.\nOur boat was still at the pier.\nAcross the hills we saw a lake.\nA path led us through the trees\nand down to the western shore.\nWe left a small marker there.",
    );
}

#[test]
fn flow_preserves_grid_rows_and_numeric_pairs_in_both_exports() {
    check_flow(
        "BT /F 8 Tf
        1 0 0 1 25 330 Tm (Item) Tj 1 0 0 1 100 330 Tm (Qty) Tj 1 0 0 1 185 330 Tm (Price) Tj 1 0 0 1 265 330 Tm (Code) Tj
        1 0 0 1 25 318 Tm (Milk) Tj 1 0 0 1 100 318 Tm (4) Tj 1 0 0 1 185 318 Tm (12.50) Tj 1 0 0 1 265 318 Tm (0012) Tj
        1 0 0 1 25 306 Tm (Tea) Tj 1 0 0 1 100 306 Tm (3) Tj 1 0 0 1 185 306 Tm (2.75) Tj 1 0 0 1 265 306 Tm (0001) Tj
        1 0 0 1 25 294 Tm (Sugar) Tj 1 0 0 1 185 294 Tm (18.45) Tj
        1 0 0 1 25 282 Tm (Honey) Tj 1 0 0 1 185 282 Tm (32.70) Tj
        1 0 0 1 25 270 Tm (Coffee) Tj 1 0 0 1 185 270 Tm (14.80) Tj ET",
        "Item Qty Price Code\nMilk 4 12.50 0012\nTea 3 2.75 0001\nSugar 18.45\nHoney 32.70\nCoffee 14.80",
    );
}
