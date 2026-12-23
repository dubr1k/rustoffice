//! Таблица слайда: кнопки инспектора и выделенная ячейка.

use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_shell::actions::{self, SlideAction};
use ro_shell::{Action, Line, blank};
use ro_slides::{Selection, SlidesSession};

const RUSSIAN: Language = Language::Russian;

fn session(document: &mut OpenDocument) -> &mut SlidesSession {
    match document {
        OpenDocument::Slides(opened) => &mut opened.session,
        _ => panic!("не Slides"),
    }
}

/// Выполняет действие и возвращает размер таблицы и выбранную ячейку.
fn run(document: &mut OpenDocument, action: Action) -> ((usize, usize), Option<(usize, usize)>) {
    assert!(actions::is_available(document, &action), "{action:?}");
    actions::run(document, &action, RUSSIAN).unwrap();
    let session = session(document);
    let chosen = session.selection().clone();
    let shape = session.model().shape(chosen.slide, chosen.shape.unwrap());
    let table = shape.unwrap().table.as_ref().unwrap();
    ((table.rows.len(), table.widths.len()), chosen.cell)
}

fn choose(document: &mut OpenDocument, cell: (usize, usize)) {
    let session = session(document);
    let chosen = Selection {
        cell: Some(cell),
        ..session.selection().clone()
    };
    session.select(chosen);
}

#[test]
fn lines_are_added_on_both_sides_of_the_chosen_cell() {
    let mut document = blank(DocumentKind::Slides, &OpenOptions::default())
        .unwrap()
        .1;
    let own = session(&mut document);
    let slide = own.model().slides[0].id;
    own.select(Selection::slide(slide));
    run(&mut document, SlideAction::Table(3, 3).into());
    let insert = |line, is_after| Action::from(SlideAction::InsertLine(line, is_after));
    // Последний столбец и последняя строка: выделение не уходит к краю.
    choose(&mut document, (2, 2));
    let after = run(&mut document, insert(Line::Columns, true));
    assert_eq!(after, ((3, 4), Some((2, 3))));
    let after = run(&mut document, insert(Line::Rows, true));
    assert_eq!(after, ((4, 4), Some((3, 3))));
    let after = run(&mut document, insert(Line::Rows, false));
    assert_eq!(after, ((5, 4), Some((3, 3))));
    let after = run(&mut document, Action::Remove(Line::Columns));
    assert_eq!(after, ((5, 3), Some((3, 2))));
    let after = run(&mut document, Action::Remove(Line::Rows));
    assert_eq!(after, ((4, 3), Some((3, 2))));
    // За блоком — значит за всеми его строками.
    choose(&mut document, (0, 0));
    run(&mut document, SlideAction::MergeCell(true).into());
    run(&mut document, SlideAction::MergeCell(false).into());
    let after = run(&mut document, insert(Line::Rows, true));
    assert_eq!(after, ((5, 3), Some((2, 0))));
    let after = run(&mut document, insert(Line::Columns, false));
    assert_eq!(after, ((5, 4), Some((2, 0))));
}
