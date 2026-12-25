//! Экспорт с явной типизацией. Проверяем записанный XLSX через обычное открытие.

use std::sync::Arc;

use ro_calc::{Cell, CellKey, Range, Value};
use ro_documents::{OpenDocument, OpenOptions};
use ro_export::{ExportError, Format, Order, Source, export};
use ro_i18n::Language;
use ro_pdf::{AnnotationKind, OcrLayer, OcrWord, Rect};
use ro_tasks::Cancel;

fn input() -> OpenDocument {
    OpenDocument::open(
        include_bytes!("../../../fixtures/synthetic/F01.pdf").to_vec(),
        &OpenOptions::default(),
    )
    .unwrap()
}

fn word(x: f32, y: f32, width: f32, text: &str) -> OcrWord {
    OcrWord {
        text: text.into(),
        rect: Rect::new(x, y, width, 10.),
        confidence: 99.,
        corrected: false,
        line: y as u32,
    }
}

fn scan(words: Vec<OcrWord>) -> OpenDocument {
    let mut document = input();
    let OpenDocument::Pdf(opened) = &mut document else {
        panic!("не PDF")
    };
    let layer = OcrLayer {
        words,
        region: Rect::new(0., 0., 580., 820.),
        language: "rus+eng".to_owned(),
        ..Default::default()
    };
    let edit = opened.session.model().accept_ocr(1, layer).unwrap();
    opened.session.commit(edit).unwrap();
    document
}

fn convert(doc: OpenDocument, format: Format, range: &str) -> Result<OpenDocument, ExportError> {
    let order = Order {
        pages: Some(range.parse().unwrap()),
        ..Order::new(format, Language::English)
    };
    let source = Source::new(doc, None, Arc::new(|_, _| None));
    let mut outcome = export(source, &order, &Cancel::new(), &|_, _| {})?;
    assert!(!outcome.notes.is_empty());
    assert_eq!(outcome.files.len(), 1);
    let bytes = outcome.files.pop().unwrap().bytes;
    assert!(bytes.starts_with(b"PK"));
    Ok(OpenDocument::open(bytes, &OpenOptions::default())?)
}

#[test]
fn export_keeps_the_title_column_gaps_and_totals_after_another_save() {
    let mut title = word(110., 20., 200., "Продажи за месяц");
    title.rect.height = 18.;
    let document = scan(vec![
        title,
        word(40., 70., 60., "Код"),
        word(170., 70., 60., "Штук"),
        word(300., 70., 85., "Сумма"),
        word(40., 100., 40., "0020"),
        word(220., 100., 10., "8"),
        word(300., 100., 12., "1"),
        word(315., 100., 70., "234,50"),
        word(40., 140., 50., "127"),
        word(310., 140., 75., "2,000.25"),
        word(40., 170., 50., "135"),
        word(220., 170., 10., "4"),
        word(340., 170., 45., "-10.25"),
        word(40., 190., 120., "Проверить остаток"),
    ]);
    let mut converted = convert(document.clone(), Format::XlsxTable, "2").unwrap();
    let OpenDocument::Sheets(opened) = &mut converted else {
        panic!("не XLSX")
    };
    let model = opened.session.model();
    let sheet = model.book.sheet_by_name("Page 2").unwrap().id;
    let key = |row, col| CellKey::new(sheet, Cell::new(row, col));
    let value = |row, col| model.book.view(key(row, col)).value;
    assert!(model.has_merged(sheet, Range::parse("A1:C1").unwrap()));
    assert_eq!(value(0, 0), Value::text("Продажи за месяц"));
    let tables = model.tables(sheet);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].table.range, Range::parse("A2:C5").unwrap());
    assert!(tables[0].look.has_filter);
    assert_eq!(value(1, 2), Value::text("Сумма"));
    assert_eq!(value(2, 0), Value::text("0020"));
    assert_eq!(value(3, 0), Value::text("127"));
    assert!(value(3, 1).is_blank());
    assert_eq!(value(4, 1), Value::number(4.));
    assert_eq!(value(2, 2), Value::number(1234.5));
    assert_eq!(model.format(key(2, 2)).number.code(), "#,##0.00");
    assert_eq!(value(3, 2), Value::number(2000.25));
    assert_eq!(value(4, 2), Value::number(-10.25));
    assert_eq!(value(5, 0), Value::text("Проверить остаток"));

    let total = key(6, 2);
    let sum = model
        .enter(total, "=SUM(C3:C5)", Language::English)
        .unwrap();
    opened.session.commit(sum).unwrap();
    assert_eq!(
        opened.session.model().book.view(total).value,
        Value::number(3224.5)
    );
    let saved = converted.write().unwrap();
    let OpenDocument::Sheets(again) = OpenDocument::open(saved, &OpenOptions::default()).unwrap()
    else {
        panic!("не XLSX")
    };
    let model = again.session.model();
    let total = CellKey::new(model.first_sheet().unwrap(), total.cell);
    assert_eq!(model.book.view(total).value, Value::number(3224.5));
    assert!(model.book.view(total).formula.is_some());

    let OpenDocument::Sheets(plain) = convert(document, Format::Xlsx, "2").unwrap() else {
        panic!("не XLSX")
    };
    let model = plain.session.model();
    let first = model.first_sheet().unwrap();
    assert!(model.tables(first).is_empty());
    assert_eq!(
        model.book.view(CellKey::new(first, Cell::new(2, 2))).value,
        Value::text("1 234,50")
    );
}

#[test]
fn ambiguous_numbers_identifiers_and_formulas_remain_literal() {
    let valid = [
        ("1\u{a0}234,50", 1234.5),
        ("1\u{202f}234,50", 1234.5),
        ("1.234.567,80", 1234567.8),
        ("1,234,567", 1234567.),
        ("−0,25", -0.25),
        ("0.001", 0.001),
        ("999999999999999", 999999999999999.),
        ("0", 0.),
    ];
    let literal = [
        "1,234",
        "1.234",
        "0,00,000",
        "001",
        "001.25",
        "+12",
        "1234567890123456",
        "12345678901234.56",
        "1 23",
        "12,34.56",
        "1.2.3",
        "12-01-2026",
        "5E12",
        "1 000,00 руб.",
        "=SUM(A1:A2)",
        "+SUM(1,2)",
        "-1+2",
        "@A1",
        "-0",
        "7%",
    ];
    let mut words = vec![word(40., 20., 90., "Amount")];
    let entries = valid
        .iter()
        .map(|(text, _)| *text)
        .chain(literal.iter().copied());
    for (i, text) in entries.enumerate() {
        words.push(word(40., 45. + 24. * i as f32, 160., text));
    }
    let OpenDocument::Sheets(opened) = convert(scan(words), Format::XlsxTable, "2").unwrap() else {
        panic!("не XLSX")
    };
    let model = opened.session.model();
    let cell = |i: usize| {
        model.book.view(CellKey::new(
            model.first_sheet().unwrap(),
            Cell::new(i as u32 + 1, 0),
        ))
    };
    for (i, (text, number)) in valid.iter().enumerate() {
        assert_eq!(cell(i).value, Value::number(*number), "{text}");
    }
    for (i, text) in literal.iter().enumerate() {
        let stored = cell(valid.len() + i);
        assert!(stored.formula.is_none());
        assert_eq!(stored.value, Value::text(text), "{text}");
    }
}

#[test]
fn repeated_headers_do_not_replace_labels_or_shift_rows() {
    let doc = scan(vec![
        word(40., 30., 45., "Цена"),
        word(150., 30., 45., "Цена"),
        word(40., 60., 35., "30"),
        word(150., 60., 35., "40"),
        word(150., 90., 35., "2"),
    ]);
    let OpenDocument::Sheets(opened) = convert(doc, Format::XlsxTable, "2").unwrap() else {
        panic!("не XLSX")
    };
    let model = opened.session.model();
    let sheet = model.first_sheet().unwrap();
    let key = |row, col| CellKey::new(sheet, Cell::new(row, col));
    assert!(model.tables(sheet).is_empty());
    assert!(model.format(key(0, 1)).bold);
    assert_eq!(model.book.view(key(0, 1)).value, Value::text("Цена"));
    assert!(model.book.view(key(2, 0)).value.is_blank());
    assert_eq!(model.book.view(key(2, 1)).value, Value::number(2.));
}

#[test]
fn blocked_pages_and_cancelled_exports_cannot_produce_a_workbook() {
    let mut doc = input();
    let OpenDocument::Pdf(opened) = &mut doc else {
        panic!("не PDF")
    };
    let mark = opened
        .session
        .model()
        .annotate(
            0,
            AnnotationKind::Redaction,
            Rect::new(40., 40., 200., 200.),
            "",
            "",
        )
        .unwrap();
    opened.session.commit(mark).unwrap();
    assert!(matches!(
        convert(doc, Format::XlsxTable, "1"),
        Err(ExportError::PdfText(_))
    ));
    assert!(matches!(
        convert(input(), Format::XlsxTable, "2"),
        Err(ExportError::PdfText(_))
    ));
    let source = Source::new(input(), None, Arc::new(|_, _| None));
    let cancel = Cancel::new();
    let order = Order::new(Format::XlsxTable, Language::English);
    assert!(matches!(
        export(source, &order, &cancel, &|_, _| cancel.cancel()),
        Err(ExportError::Cancelled)
    ));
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
fn native_pdf_drawn_column_by_column_keeps_the_empty_middle_cell() {
    // Порядок операторов не совпадает с порядком ячеек в итоговой книге.
    let stream = "BT /F 12 Tf 25 310 Td (Item) Tj 0 -25 Td (A) Tj 0 -25 Td (B) Tj \
                  110 50 Td (Qty) Tj 0 -50 Td (7) Tj \
                  110 50 Td (Price) Tj 0 -25 Td (2.50) Tj 0 -25 Td (8,75) Tj ET";
    let OpenDocument::Sheets(opened) = convert(page_with(stream), Format::XlsxTable, "1").unwrap()
    else {
        panic!("не XLSX")
    };
    let model = opened.session.model();
    let sheet = model.first_sheet().unwrap();
    let value = |row, col| {
        model
            .book
            .view(CellKey::new(sheet, Cell::new(row, col)))
            .value
    };
    assert_eq!(
        model.tables(sheet)[0].table.range,
        Range::parse("A1:C3").unwrap()
    );
    assert_eq!(value(1, 0), Value::text("A"));
    assert!(value(1, 1).is_blank());
    assert_eq!(value(2, 1), Value::number(7.));
    assert_eq!(value(1, 2), Value::number(2.5));
    assert_eq!(value(2, 2), Value::number(8.75));
}
