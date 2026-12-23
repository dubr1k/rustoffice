//! Сортировка по столбцу активной ячейки.

use ro_calc::{Cell, CellKey, Range};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_sheets::{Selection, SheetsSession};
use ro_shell::{Action, Command, actions, blank};

const RUSSIAN: Language = Language::Russian;

fn session(document: &mut OpenDocument) -> &mut SheetsSession {
    match document {
        OpenDocument::Sheets(opened) => &mut opened.session,
        _ => panic!("не Sheets"),
    }
}

fn select(document: &mut OpenDocument, range: &str) {
    let session = session(document);
    let range = Range::parse(range).unwrap();
    session.select(Selection {
        active: range.start,
        anchor: range.end,
        ..*session.selection()
    });
}

fn column(document: &mut OpenDocument, column: u32) -> Vec<String> {
    let session = session(document);
    let sheet = session.selection().sheet;
    let cells = (0..5).map(|row| CellKey::new(sheet, Cell::new(row, column)));
    cells
        .map(|key| session.model().shown(key, RUSSIAN).text)
        .collect()
}

#[test]
fn one_cell_sorts_its_table_and_names_the_range() {
    let mut document = blank(DocumentKind::Sheets, &OpenOptions::default())
        .unwrap()
        .1;
    let first = session(&mut document).model().first_sheet().unwrap();
    session(&mut document).select(Selection::cell(CellKey::new(first, Cell::default())));
    let text = "Товар\tЦена\nчай\t10\nсок\t30\nкофе\t20\n\t";
    actions::paste(&mut document, text, RUSSIAN).unwrap();
    select(&mut document, "B3");
    let down = Action::Sort { descending: true };
    assert!(Command::Edit(down.clone()).is_available(Some(&document)));
    let summary = actions::sort_summary(&document, true, RUSSIAN).unwrap();
    assert!(
        summary.ends_with("!A2:B4 по столбцу B по убыванию, заголовок на месте."),
        "{summary}"
    );
    let depth = session(&mut document).undo_depth();
    actions::run(&mut document, &down, RUSSIAN).unwrap();
    assert_eq!(
        column(&mut document, 0),
        ["Товар", "сок", "кофе", "чай", ""]
    );
    // Выделение осталось на столбце, поэтому порядок можно сразу сменить.
    assert_eq!(session(&mut document).selection().active, Cell::new(2, 1));
    assert_eq!(session(&mut document).undo_depth(), depth + 1);
    actions::run(&mut document, &Action::Sort { descending: false }, RUSSIAN).unwrap();
    assert_eq!(column(&mut document, 1), ["Цена", "10", "20", "30", ""]);
    actions::run(&mut document, &Action::Undo, RUSSIAN).unwrap();
    actions::run(&mut document, &Action::Undo, RUSSIAN).unwrap();
    assert_eq!(
        column(&mut document, 0),
        ["Товар", "чай", "сок", "кофе", ""]
    );

    for (range, text) in [
        ("B2:B4", "рядом с выделением"),
        ("F9", "сортировать нечего"),
    ] {
        select(&mut document, range);
        let error = actions::run(&mut document, &down, RUSSIAN).unwrap_err();
        assert!(error.contains(text), "{error}");
    }
    assert_eq!(
        column(&mut document, 0),
        ["Товар", "чай", "сок", "кофе", ""]
    );
}
