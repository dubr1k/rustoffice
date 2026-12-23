use ro_calc::{Cell, CellKey, Range};
use ro_sheets::{LinkTarget, Selection};

use crate::support::{Opened, Parts, open, part};

fn select(opened: &Opened, area: &str) -> Selection {
    let sheet = opened.session.model().first_sheet().unwrap();
    let range = Range::parse(area).unwrap();
    Selection {
        sheet,
        active: range.start,
        anchor: range.end,
    }
}

fn link(opened: &mut Opened, area: &str, target: &str, tip: &str) {
    let place = select(opened, area);
    let edit = opened.session.model().set_link(&place, target, tip);
    opened.session.commit(edit.unwrap()).unwrap();
}

#[test]
fn links_are_written_moved_and_removed() {
    let mut opened = open(Parts::default());
    link(&mut opened, "A1", "https://example.org/a#part", "Источник");
    link(&mut opened, "A2:B2", "#Итоги!B1", "");
    let (package, mut again) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("location=\"part\""), "{sheet}");
    let relations = part(&package, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(relations.contains("Target=\"https://example.org/a\""));
    let first = again.session.model().first_sheet().unwrap();
    let at = |opened: &Opened, row| {
        let key = CellKey::new(first, Cell::new(row, 0));
        opened.session.model().link_at(key).cloned()
    };
    let known = at(&again, 0).unwrap();
    let address = LinkTarget::Address("https://example.org/a#part".into());
    assert_eq!((known.target, known.tip.as_str()), (address, "Источник"));
    assert!(
        matches!(at(&again, 1).unwrap().target, LinkTarget::Place(place) if place == "Итоги!B1")
    );

    let place = select(&again, "A1");
    let edit = again.session.model().remove_link(&place).unwrap();
    again.session.commit(edit).unwrap();
    let (package, again) = again.save();
    assert!(at(&again, 0).is_none() && at(&again, 1).is_some());
    // Адрес удалённой ссылки в файле не остаётся.
    let relations = part(&package, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(!relations.contains("example.org"));
}

#[test]
fn an_unknown_place_or_scheme_is_refused() {
    let opened = open(Parts::default());
    let place = select(&opened, "A1");
    let model = opened.session.model();
    for target in ["#Нет!A1", "javascript:alert(1)", "file:///etc/passwd", "#"] {
        assert!(model.set_link(&place, target, "").is_err(), "{target}");
    }
    assert!(model.set_link(&place, "#цена", "").is_ok());
}
