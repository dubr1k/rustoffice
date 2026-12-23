use ro_calc::{Cell, CellKey};
use ro_sheets::figures::{Figure, FigureChange, Side};
use ro_sheets::shapes::{Color, Fill, Geometry};
use ro_sheets::{FigureEdit, SheetFigure};

use crate::support::{Opened, Parts, open, part};

fn figures(opened: &Opened) -> &[SheetFigure] {
    let book = opened.session.model();
    book.figures(book.first_sheet().unwrap())
}

fn insert(opened: &mut Opened, cell: &str, figure: Figure) {
    let book = opened.session.model();
    let at = CellKey::new(book.first_sheet().unwrap(), Cell::parse(cell).unwrap());
    let edit = book.insert_figure(at, figure, None);
    opened.session.commit(edit.unwrap()).unwrap();
}

fn change(opened: &mut Opened, index: usize, change: FigureChange) {
    let id = figures(opened)[index].id;
    let edit = FigureEdit::Change(Box::new(change));
    let edit = opened.session.model().edit_figure(id, &edit).unwrap();
    opened.session.commit(edit).unwrap();
}

#[test]
fn figures_are_written_changed_and_removed() {
    let mut opened = open(Parts::default());
    insert(&mut opened, "B2", Figure::text_box(1100));
    insert(&mut opened, "D4", Figure::arrow(1100));
    insert(
        &mut opened,
        "F6",
        Figure::new(Geometry::preset("ellipse"), 1100),
    );
    let text = FigureChange {
        text: Some("План & факт\nпо месяцам".to_owned()),
        bold: Some(true),
        side: Some(Side::Center),
        ..FigureChange::default()
    };
    change(&mut opened, 0, text);
    let (package, mut again) = opened.save();
    let drawing = part(&package, "xl/drawings/drawing2.xml");
    assert!(drawing.contains("txBox=\"1\""), "{drawing}");
    assert!(drawing.contains("План &amp; факт"), "{drawing}");
    assert_eq!(figures(&again).len(), 3);
    assert_eq!(figures(&again)[0].art.text(), "План & факт\nпо месяцам");
    assert!(figures(&again)[1].art.figure().unwrap().is_line);

    let look = FigureChange {
        fill: Some(Fill::Solid(Color::rgb([31, 111, 196]))),
        text: Some("План & факт\nпо годам".to_owned()),
        rotation: Some(5_400_000),
        ..FigureChange::default()
    };
    change(&mut again, 0, look);
    let id = figures(&again)[1].id;
    let edit = again.session.model().edit_figure(id, &FigureEdit::Remove);
    again.session.commit(edit.unwrap()).unwrap();
    let (_, third) = again.save();
    let first = figures(&third)[0].art.figure().unwrap();
    assert_eq!((figures(&third).len(), first.rotation), (2, 5_400_000));
    let body = first.body.as_ref().unwrap();
    assert_eq!(body.text(), "План & факт\nпо годам");
    // Нетронутый и новый текст сохранили оформление.
    assert!(body.paragraphs.iter().all(|own| own.style().bold));
}
