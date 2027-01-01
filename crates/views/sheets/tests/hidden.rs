//! Отфильтрованные строки и скрытые столбцы не должны порождать
//! отдельные линии сетки на одной и той же координате.
use egui::{Context, Pos2, RawInput, Rect, Shape, vec2};
use ro_calc::{Cell, CellKey, Value};
use ro_i18n::Language;
use ro_sheets::{Selection, SheetsSession, Workbook};
use ro_sheets_view::SheetsView;
use ro_view_kit::Kit;

#[test]
fn filtered_ranges_do_not_generate_a_line_for_every_hidden_index() {
    let mut book = Workbook::with_sheet("A").unwrap();
    let sheet = book.first_sheet().unwrap();
    book.book.set_hidden_rows(sheet, 2..202, 202..2002);
    book.layouts[0].hidden_columns.extend(2..102);
    for (row, column, text) in [
        (1, 1, "above"),
        (2, 1, "hidden"),
        (2001, 1, "filtered"),
        (2002, 2, "masked"),
        (2002, 102, "after"),
    ] {
        book.book
            .set_value(
                CellKey::new(sheet, Cell::new(row, column)),
                Value::from(text),
            )
            .unwrap();
    }
    let mut session = SheetsSession::new(book);
    session.select(Selection::cell(CellKey::new(sheet, Cell::default())));
    let mut view = SheetsView::default();
    let mut kit = Kit::new(Language::English);
    let ctx = Context::default();
    for zoom in [1.0, 1.5, 0.75] {
        let mut frame = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
                ..Default::default()
            },
            |ui| {
                let shown = view.show(ui, &mut kit, &mut session, zoom, true, &|_| None);
                assert!(shown.error.is_none());
            },
        );
        frame.textures_delta.clear();
        let lines = frame
            .shapes
            .iter()
            .filter(|item| matches!(item.shape, Shape::LineSegment { .. }))
            .count();
        assert!(lines < 300, "{lines} lines at {zoom}");
        let rendered = |text: &str| {
            frame
                .shapes
                .iter()
                .any(|item| matches!(&item.shape, Shape::Text(t) if t.galley.text() == text))
        };
        assert!(rendered("above") && rendered("after"));
        assert!(!rendered("hidden") && !rendered("filtered") && !rendered("masked"));
    }
}

#[test]
fn merged_fill_survives_when_its_anchor_is_filtered_out() {
    let mut book = Workbook::with_sheet("A").unwrap();
    let sheet = book.first_sheet().unwrap();
    book.book.set_hidden_rows(sheet, [], 2..12);
    let start = Cell::new(2, 1);
    book.layouts[0]
        .merged
        .push(ro_calc::Range::new(start, Cell::new(13, 2)));
    book.layouts[0].styles.insert(start, ro_sheets::StyleId(1));
    book.formats.push(ro_sheets::CellFormat {
        fill: Some([10, 42, 99]),
        ..Default::default()
    });
    let mut session = SheetsSession::new(book);
    session.select(Selection::cell(CellKey::new(sheet, Cell::default())));
    let mut view = SheetsView::default();
    let mut kit = Kit::new(Language::English);
    let mut frame = Context::default().run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            ..Default::default()
        },
        |ui| {
            view.show(ui, &mut kit, &mut session, 1.0, true, &|_| None);
        },
    );
    frame.textures_delta.clear();
    let color = egui::Color32::from_rgb(10, 42, 99);
    let count = frame.shapes.iter().filter(|item| {
        matches!(&item.shape, Shape::Rect(shape) if shape.fill == color && shape.rect.is_positive())
    }).count();
    assert_eq!(count, 1);
}
