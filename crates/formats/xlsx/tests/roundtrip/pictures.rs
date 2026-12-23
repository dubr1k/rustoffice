use ro_calc::{Cell, CellKey};
use ro_sheets::{ChartAnchor, PictureEdit, SheetPicture};

use crate::support::{Opened, Parts, open, part};

fn pictures(opened: &Opened) -> &[SheetPicture] {
    let book = opened.session.model();
    book.pictures(book.first_sheet().unwrap())
}

fn insert(opened: &mut Opened, cell: &str, orientation: u8) {
    let book = opened.session.model();
    let at = CellKey::new(book.first_sheet().unwrap(), Cell::parse(cell).unwrap());
    let data = b"\x89PNG\r\n\x1a\nbody".to_vec();
    let edit = book.insert_picture(at, data.into(), (80, 40), orientation, "Логотип");
    opened.session.commit(edit.unwrap()).unwrap();
}

fn edit(opened: &mut Opened, index: usize, edit: &PictureEdit) {
    let id = pictures(opened)[index].id;
    let edit = opened.session.model().edit_picture(id, edit).unwrap();
    opened.session.commit(edit).unwrap();
}

#[test]
fn a_picture_is_written_moved_and_removed() {
    let mut opened = open(Parts::default());
    insert(&mut opened, "D2", 6);
    insert(&mut opened, "F5", 1);
    let (package, mut again) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<drawing "), "{sheet}");
    // Одинаковые изображения записаны один раз.
    let media = |package: &ro_opc::Package| {
        let names = package.part_names();
        names.filter(|name| name.starts_with("xl/media/")).count()
    };
    assert_eq!(media(&package), 1);
    let first = &pictures(&again)[0];
    assert_eq!((first.cell(), first.rotation), (Cell::new(1, 3), 5_400_000));
    assert_eq!(first.description, "Логотип");
    assert!(again.file.resource(&first.resource).is_some());

    edit(&mut again, 0, &PictureEdit::Move(Cell::new(9, 1)));
    edit(&mut again, 0, &PictureEdit::Size(30.0, 15.0));
    edit(&mut again, 1, &PictureEdit::Remove);
    let (package, mut third) = again.save();
    assert_eq!((pictures(&third).len(), media(&package)), (1, 1));
    let anchor = pictures(&third)[0].anchor;
    assert!(matches!(anchor, ChartAnchor::Sized { from, width, height }
            if from.cell == Cell::new(9, 1) && (width, height) == (30.0, 15.0)));

    edit(&mut third, 0, &PictureEdit::Remove);
    let (package, last) = third.save();
    assert_eq!((pictures(&last).len(), media(&package)), (0, 0));
}
