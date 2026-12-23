//! Вставка и удаление строк и столбцов вместе с оформлением.

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, CellKey, Range, Value};
use ro_charts::{Chart, DataRange, Series};
use ro_i18n::Language;
use ro_sheets::{
    ChartAnchor, ChartId, ChartObject, Corner, Placement, Selection, SheetsSession, StyleId,
    Workbook,
};

fn corner(row: u32, column: u32) -> Corner {
    Corner {
        cell: Cell::new(row, column),
        x: 4.0,
        y: 6.0,
    }
}

fn chart(id: u32, placement: Placement) -> ChartObject {
    ChartObject {
        id: ChartId(id),
        name: "Итог".into(),
        anchor: ChartAnchor::Cells {
            from: corner(2, 1),
            to: corner(6, 4),
        },
        placement,
        chart: Chart {
            series: vec![Series {
                values: DataRange {
                    formula: Some("Данные!$A$1:$A$5".into()),
                    points: Vec::new(),
                },
                ..Series::default()
            }],
            ..Chart::default()
        },
        origin: None,
        pivot: None,
        place: None,
    }
}

fn session() -> SheetsSession {
    let mut workbook = Workbook::with_sheet("Данные").unwrap();
    let sheet = workbook.first_sheet().unwrap();
    for row in 0..5 {
        let key = CellKey::new(sheet, Cell::new(row, 0));
        workbook
            .book
            .set_value(key, Value::Number(f64::from(row) + 1.0))
            .unwrap();
    }
    workbook.formats.push(workbook.formats[0].clone());
    let layout = &mut workbook.layouts[0];
    layout.styles.insert(Cell::new(1, 0), StyleId(1));
    layout.styles.insert(Cell::new(3, 2), StyleId(1));
    layout.heights.insert(3, 40.0);
    layout.widths.insert(0, 90.0);
    layout.hidden_columns.insert(2);
    layout.merged = vec![Range::parse("A7:B8").unwrap()];
    layout.frozen = Cell::new(2, 1);
    layout.charts = vec![
        chart(0, Placement::MoveAndSize),
        chart(1, Placement::Move),
        chart(2, Placement::Fixed),
    ];
    workbook.refresh_charts();
    SheetsSession::new(workbook)
}

fn apply(session: &mut SheetsSession, edit: StructureEdit) {
    let model = session.model();
    let edit = model
        .edit_structure(model.first_sheet().unwrap(), edit)
        .unwrap();
    session.commit(edit).unwrap();
}

fn rows(chart: &ChartObject) -> (u32, u32) {
    match chart.anchor {
        ChartAnchor::Cells { from, to } => (from.cell.row, to.cell.row),
        ChartAnchor::Sized { from, .. } => (from.cell.row, 0),
    }
}

#[test]
fn inserted_rows_take_the_look_of_the_row_above() {
    let mut session = session();
    let before = session.model().layouts.clone();
    apply(&mut session, StructureEdit::InsertRows { at: 4, count: 2 });
    let layout = &session.model().layouts[0];
    assert_eq!(layout.styles.get(&Cell::new(5, 2)), Some(&StyleId(1)));
    assert_eq!(layout.heights.keys().copied().collect::<Vec<_>>(), [3]);
    assert_eq!(layout.merged, [Range::parse("A9:B10").unwrap()]);
    assert_eq!(layout.frozen, Cell::new(2, 1));
    let moved: Vec<_> = layout.charts.iter().map(rows).collect();
    assert_eq!(moved, [(2, 8), (2, 6), (2, 6)]);
    let source = layout.charts[0].chart.series[0].values.formula.as_deref();
    assert_eq!(source, Some("Данные!$A$1:$A$7"));
    // Выделены новые строки.
    let sheet = layout.id;
    let expected = Selection {
        sheet,
        active: Cell::new(4, 0),
        anchor: Cell::new(5, 0),
    };
    assert_eq!(*session.selection(), expected);
    assert!(session.undo());
    assert_eq!(session.model().layouts, before);
}

#[test]
fn deleted_rows_and_columns_come_back_with_their_look() {
    let edits = [
        StructureEdit::DeleteRows { at: 0, count: 4 },
        StructureEdit::DeleteRows { at: 6, count: 2 },
        StructureEdit::DeleteColumns { at: 0, count: 3 },
        StructureEdit::InsertColumns { at: 1, count: 2 },
    ];
    for edit in edits {
        let mut session = session();
        let before = session.model().layouts.clone();
        apply(&mut session, edit);
        assert_ne!(session.model().layouts, before, "{edit:?}");
        let after = session.model().layouts.clone();
        assert!(session.undo());
        assert_eq!(session.model().layouts, before, "{edit:?}");
        assert!(session.redo());
        assert_eq!(session.model().layouts, after, "{edit:?}");
    }
}

#[test]
fn deleting_frozen_rows_shrinks_the_frozen_part() {
    let mut session = session();
    apply(&mut session, StructureEdit::DeleteRows { at: 0, count: 1 });
    assert_eq!(session.model().layouts[0].frozen, Cell::new(1, 1));
    apply(&mut session, StructureEdit::DeleteRows { at: 0, count: 1 });
    assert_eq!(session.model().layouts[0].frozen, Cell::new(0, 1));
    assert_eq!(rows(&session.model().layouts[0].charts[0]), (0, 4));
}

#[test]
fn inserted_columns_take_the_width_of_the_left_one() {
    let mut session = session();
    apply(
        &mut session,
        StructureEdit::InsertColumns { at: 1, count: 2 },
    );
    let layout = &session.model().layouts[0];
    let widths: Vec<_> = layout
        .widths
        .iter()
        .map(|(at, width)| (*at, *width))
        .collect();
    assert_eq!(widths, [(0, 90.0), (1, 90.0), (2, 90.0)]);
    assert!(layout.hidden_columns.contains(&4));
}

#[test]
fn renaming_updates_formulas_and_charts() {
    let mut session = session();
    let sheet = session.model().first_sheet().unwrap();
    let key = CellKey::new(sheet, Cell::new(9, 0));
    let edit = session
        .model()
        .enter(key, "=СУММ(Данные!A1:A5)", Language::Russian)
        .unwrap();
    session.commit(edit).unwrap();
    let rename = session.model().rename_sheet(sheet, " Отчёт 1 ");
    session.commit(rename).unwrap();
    let model = session.model();
    assert_eq!(
        model.edit_text(key, Language::Russian),
        "=СУММ('Отчёт 1'!A1:A5)"
    );
    let source = |session: &SheetsSession| {
        let series = &session.model().layouts[0].charts[0].chart.series[0];
        series.values.formula.clone().unwrap()
    };
    assert_eq!(source(&session), "'Отчёт 1'!$A$1:$A$5");
    for name in ["", "a/b", "[x]", &"я".repeat(40)] {
        let edit = session.model().rename_sheet(sheet, name);
        assert!(session.commit(edit).is_err(), "{name}");
    }
    assert!(session.undo());
    assert_eq!(source(&session), "Данные!$A$1:$A$5");
}

#[test]
fn file_names_are_read_as_excel_writes_them() {
    let same = |text: &str| assert_eq!(ro_sheets::rewrite_name(text, None, &[]).unwrap(), text);
    same("Лист1!$A:$B,Лист1!$2:$3");
    same("#REF!,#REF!");
    same("Sheet・1!$A$1:$A$9");
}
