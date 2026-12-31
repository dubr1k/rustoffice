use crate::{layout::Layout, shape::Shaper};
use ro_writer::{
    Document, LineSpacing, PageSetup, Paragraph, ParagraphId, Place, Table, TableLine,
};

fn text(id: u32, lines: usize, place: Place) -> Paragraph {
    let value = vec!["A"; lines].join("\n");
    let mut paragraph = Paragraph::new(ParagraphId(id), &value);
    paragraph.format.line = Some(LineSpacing::Exact(360));
    paragraph.place = place;
    paragraph
}

fn cell(id: u32, lines: usize, row: u32, column: u32) -> Paragraph {
    text(
        id,
        lines,
        Place::Cell {
            table: 0,
            row,
            column,
        },
    )
}

fn layout(texts: Vec<Paragraph>, table: Table, height: u32) -> Layout {
    let mut document = Document::from_paragraphs(texts);
    document.tables.push(table);
    document.last_section.page = PageSetup {
        width: 9000,
        height: height * 20 + 800,
        margin_top: 400,
        margin_bottom: 400,
        margin_left: 400,
        margin_right: 400,
        ..PageSetup::default()
    };
    let mut stage = ro_stage::Stage::new(800.0, 800.0);
    let mut kit = ro_view_kit::Kit::new(ro_i18n::Language::Russian);
    let mut layout = Layout::default();
    stage.frame(vec![], |ui| {
        layout.update(&mut Shaper {
            ctx: ui.ctx(),
            fonts: &mut kit.fonts,
            document: &document,
            scale: 1.0,
        });
    });
    layout
}

#[test]
fn cell_margins_change_the_text_area_and_page_breaks() {
    let mut table = Table {
        rows: 4,
        columns: 1,
        widths: vec![3000],
        ..Table::default()
    };
    table
        .edges
        .row_margins
        .insert(0, ro_writer::CellMargins([120, 80, 160, 80]));
    table
        .edges
        .cell_margins
        .entry(2)
        .or_default()
        .insert(0, ro_writer::CellMargins([400, 200, 200, 160]));
    let texts = (0..4).map(|i| cell(i, 1, i, 0)).collect();
    let pages = layout(texts, table, 54);
    assert_eq!(pages.placed[0].x, 26.);
    assert_eq!(pages.placed[0].width, 136.);
    assert_eq!(pages.placed[0].pieces[0].y, 24.);
    assert_eq!(pages.placed[1].pieces[0].y, 46.);
    assert_eq!(pages.placed[2].x, 40.);
    assert_eq!(pages.placed[2].width, 120.);
    assert_eq!(pages.placed[2].pieces[0].page, 1);
    assert_eq!(pages.placed[2].pieces[0].y, 30.);
    assert_eq!(pages.placed[3].pieces[0].y, 56.);
    assert_eq!(pages.cells[3].rect.bottom(), 74.);
    assert_eq!(pages.pages.len(), 2);
}

#[test]
fn vertical_merge_uses_room_already_taken_by_both_neighbours() {
    for column in [0, 1] {
        let mut table = Table {
            rows: 2,
            columns: 2,
            ..Table::default()
        };
        table.spans.insert((0, column), (2, 1));
        let texts = vec![
            cell(0, 3, 0, column),
            cell(1, 2, 0, 1 - column),
            cell(2, 1, 1, 1 - column),
            text(3, 1, Place::Body),
        ];
        let page = layout(texts, table, 72);
        assert_eq!(page.cells[column as usize].rect.height(), 54.);
        assert_eq!(page.placed[3].pieces[0].y, 74.);
        assert_eq!(page.pages.len(), 1);
    }
}

#[test]
fn vertical_merge_moves_with_its_neighbours_below_repeating_header() {
    let mut table = Table {
        rows: 4,
        columns: 2,
        row_lines: (0..4).map(TableLine::original).collect(),
        ..Table::default()
    };
    table.row_lines[0].is_heading = true;
    table.spans.insert((2, 0), (2, 1));
    let texts = vec![
        cell(0, 1, 0, 0),
        cell(1, 1, 0, 1),
        cell(2, 2, 1, 0),
        cell(3, 2, 1, 1),
        cell(4, 2, 2, 0),
        cell(5, 1, 2, 1),
        cell(6, 1, 3, 1),
        text(7, 2, Place::Body),
    ];
    let pages = layout(texts, table, 72);
    assert_eq!(pages.pages.len(), 3);
    let place = |id: usize| {
        let piece = &pages.placed[id].pieces[0];
        (piece.page, piece.y)
    };
    assert_eq!(place(4), (1, 38.));
    assert_eq!(place(5), (1, 38.));
    assert_eq!(place(6), (1, 56.));
    assert_eq!(place(7), (2, 20.));
    assert_eq!(pages.placed[0].pieces.len(), 2);
    let merged = pages.cells[4];
    assert_eq!(merged.rect.bottom(), pages.cells[6].rect.bottom());
}

#[test]
fn overlapping_merges_in_different_columns_stay_together_when_they_fit() {
    let make = |height| {
        let mut table = Table {
            rows: 3,
            columns: 2,
            ..Table::default()
        };
        table.spans.insert((0, 0), (2, 1));
        table.spans.insert((1, 1), (2, 1));
        let texts = vec![
            text(0, 2, Place::Body),
            cell(1, 2, 0, 0),
            cell(2, 1, 0, 1),
            cell(3, 2, 1, 1),
            cell(4, 1, 2, 0),
        ];
        layout(texts, table, height)
    };
    // У каждого объединения 36 пт. Средние 18 пт нужны обоим.
    let pages = make(54);
    assert_eq!(pages.pages.len(), 2);
    assert!(pages.cells.iter().all(|cell| cell.page == 1));
    let pages = make(36);
    assert_eq!(pages.pages.len(), 3);
    assert_eq!(pages.cells[3].page, 2);
}

#[test]
fn header_is_not_orphaned_above_a_page_break() {
    let mut table = Table {
        rows: 4,
        columns: 1,
        row_lines: (0..4).map(TableLine::original).collect(),
        ..Table::default()
    };
    table.row_lines[0].is_heading = true;
    table.row_lines[1].is_heading = true;
    let texts = vec![
        text(0, 2, Place::Body),
        cell(1, 1, 0, 0),
        cell(2, 1, 1, 0),
        cell(3, 2, 2, 0),
        cell(4, 2, 3, 0),
    ];
    let pages = layout(texts, table, 72);
    let places = |index: usize| {
        pages.placed[index]
            .pieces
            .iter()
            .map(|p| (p.page, p.y))
            .collect::<Vec<_>>()
    };
    assert_eq!(places(1), [(1, 20.), (2, 20.)]);
    assert_eq!(places(2), [(1, 38.), (2, 38.)]);
    assert_eq!(places(3), [(1, 56.)]);
    assert_eq!(places(4), [(2, 56.)]);
}
