//! Одновременная правка книги двумя участниками.

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, CellKey, SheetId, Value};
use ro_i18n::Language;
use ro_session::Lane;
use ro_sheets::{Selection, SheetsSession, Workbook};

fn pair() -> (SheetsSession, SheetsSession, SheetId) {
    let workbook = Workbook::with_sheet("Данные").unwrap();
    let sheet = workbook.first_sheet().unwrap();
    let mut host = SheetsSession::new(workbook);
    enter(&mut host, sheet, "A5", "10");
    host.host();
    let guest = host.fork(Lane::new(1).unwrap()).unwrap();
    (host, guest, sheet)
}

fn key(sheet: SheetId, address: &str) -> CellKey {
    CellKey::new(sheet, Cell::parse(address).unwrap())
}

fn enter(session: &mut SheetsSession, sheet: SheetId, address: &str, text: &str) {
    let edit = session
        .model()
        .enter(key(sheet, address), text, Language::English)
        .unwrap();
    session.commit(edit).unwrap();
}

/// Обмен до тех пор, пока у обеих сторон есть новое.
fn sync(host: &mut SheetsSession, guest: &mut SheetsSession) {
    while let Some(batch) = guest.next_batch() {
        host.accept(guest.lane(), batch).unwrap();
        for own in host.records_after(guest.seen()).unwrap() {
            guest.receive(own).unwrap();
        }
    }
    for own in host.records_after(guest.seen()).unwrap() {
        guest.receive(own).unwrap();
    }
}

#[test]
fn a_formula_follows_rows_inserted_by_the_other_person() {
    let (mut host, mut guest, sheet) = pair();
    let insert = StructureEdit::InsertRows { at: 0, count: 2 };
    let edit = host.model().edit_structure(sheet, insert).unwrap();
    host.commit(edit).unwrap();
    enter(&mut guest, sheet, "B6", "=A5*2");
    sync(&mut host, &mut guest);
    for session in [&host, &guest] {
        let value = session.model().book.value(key(sheet, "B8"));
        assert_eq!(value, Value::Number(20.0));
    }
}

#[test]
fn undo_of_competing_values_restores_the_other_participants_value() {
    let (mut host, mut guest, sheet) = pair();
    enter(&mut host, sheet, "A5", "20");
    enter(&mut guest, sheet, "A5", "30");
    enter(&mut guest, sheet, "B6", "44");
    let batch = guest.next_batch().unwrap();
    let accepted = host.accept(guest.lane(), batch.clone()).unwrap();
    assert_eq!(accepted.clashes.len(), 1);
    assert!(!host.accept(guest.lane(), batch).unwrap().has_changes);
    sync(&mut host, &mut guest);
    for (undo, a, b) in [
        (true, 30., Value::Blank),
        (true, 20., Value::Blank),
        (false, 30., Value::Blank),
        (false, 30., Value::Number(44.)),
    ] {
        assert!(if undo { guest.undo() } else { guest.redo() });
        sync(&mut host, &mut guest);
        for copy in [&host, &guest] {
            let book = &copy.model().book;
            assert_eq!(book.value(key(sheet, "A5")), Value::Number(a));
            assert_eq!(book.value(key(sheet, "B6")), b);
        }
    }
}

#[test]
fn offline_undo_of_another_cell_keeps_the_rebased_inverse() {
    let (mut host, mut guest, sheet) = pair();
    enter(&mut host, sheet, "A5", "20");
    enter(&mut guest, sheet, "A5", "30");
    enter(&mut guest, sheet, "B6", "44");
    assert!(guest.undo());
    sync(&mut host, &mut guest);
    assert!(guest.undo());
    sync(&mut host, &mut guest);
    for copy in [&host, &guest] {
        assert_eq!(
            copy.model().book.value(key(sheet, "A5")),
            Value::Number(20.)
        );
        assert_eq!(copy.model().book.value(key(sheet, "B6")), Value::Blank);
    }
}

#[test]
fn undo_before_delivery_preserves_the_other_participants_value() {
    for sent in [false, true] {
        let (mut host, mut guest, sheet) = pair();
        enter(&mut host, sheet, "A5", "20");
        enter(&mut guest, sheet, "A5", "30");
        let inflight = sent.then(|| guest.next_batch().unwrap());
        assert!(guest.undo());
        if let Some(batch) = inflight {
            host.accept(guest.lane(), batch.clone()).unwrap();
            assert!(!host.accept(guest.lane(), batch).unwrap().has_changes);
        }
        sync(&mut host, &mut guest);
        sync(&mut host, &mut guest);
        for copy in [&host, &guest] {
            assert_eq!(
                copy.model().book.value(key(sheet, "A5")),
                Value::Number(20.),
                "sent={sent}"
            );
        }
        assert!(!guest.has_pending());
        assert!(guest.redo());
        sync(&mut host, &mut guest);
        assert_eq!(
            host.model().book.value(key(sheet, "A5")),
            Value::Number(30.)
        );
        assert!(guest.undo());
        sync(&mut host, &mut guest);
        assert_eq!(
            host.model().book.value(key(sheet, "A5")),
            Value::Number(20.)
        );
    }
}

#[test]
fn cancelled_tail_of_a_sent_batch_moves_with_the_rows() {
    let (mut host, mut guest, sheet) = pair();
    enter(&mut host, sheet, "A5", "20");
    enter(&mut host, sheet, "B6", "21");
    enter(&mut host, sheet, "C7", "22");
    let insert = StructureEdit::InsertRows { at: 0, count: 1 };
    host.commit(host.model().edit_structure(sheet, insert).unwrap())
        .unwrap();
    enter(&mut guest, sheet, "A5", "30");
    enter(&mut guest, sheet, "B6", "31");
    enter(&mut guest, sheet, "C7", "32");
    let batch = guest.next_batch().unwrap();
    assert!(guest.undo());
    assert!(guest.undo());
    enter(&mut guest, sheet, "D8", "33");
    host.accept(guest.lane(), batch).unwrap();
    for record in host.records_after(guest.seen()).unwrap() {
        guest.receive(record).unwrap();
    }
    sync(&mut host, &mut guest);
    for copy in [&host, &guest] {
        let value = |address| copy.model().book.value(key(sheet, address));
        assert_eq!(value("A6"), Value::Number(30.));
        assert_eq!(value("B7"), Value::Number(21.));
        assert_eq!(value("C8"), Value::Number(22.));
        assert_eq!(value("D9"), Value::Number(33.));
    }
    assert!(guest.undo());
    assert!(guest.undo());
    sync(&mut host, &mut guest);
    assert_eq!(
        host.model().book.value(key(sheet, "A6")),
        Value::Number(20.)
    );
    assert_eq!(host.model().book.value(key(sheet, "D9")), Value::Blank);
}

#[test]
fn late_acknowledgement_does_not_send_an_obsolete_undo() {
    let (mut host, mut guest, sheet) = pair();
    enter(&mut guest, sheet, "A5", "30");
    let batch = guest.next_batch().unwrap();
    assert!(guest.undo());
    host.accept(guest.lane(), batch).unwrap();
    enter(&mut host, sheet, "A5", "40");
    for record in host.records_after(guest.seen()).unwrap() {
        guest.receive(record).unwrap();
    }
    sync(&mut host, &mut guest);
    for copy in [&host, &guest] {
        assert_eq!(
            copy.model().book.value(key(sheet, "A5")),
            Value::Number(40.)
        );
    }
}

#[test]
fn earlier_undo_must_not_overwrite_the_later_value() {
    let (mut host, mut guest, sheet) = pair();
    enter(&mut host, sheet, "C8", "17");
    enter(&mut host, sheet, "A5", "20");
    enter(&mut guest, sheet, "A5", "30");
    sync(&mut host, &mut guest);
    assert!(host.undo());
    sync(&mut host, &mut guest);
    for session in [&host, &guest] {
        assert_eq!(
            session.model().book.value(key(sheet, "A5")),
            Value::Number(30.)
        );
        assert_eq!(session.model().book.value(key(sheet, "C8")), Value::Blank);
    }
}

#[test]
fn identical_concurrent_values_leave_no_private_undo() {
    let (mut host, mut guest, sheet) = pair();
    enter(&mut host, sheet, "A5", "30");
    enter(&mut guest, sheet, "A5", "30");
    sync(&mut host, &mut guest);
    assert!(!guest.undo());
    assert!(!guest.has_pending());
    assert_eq!(
        guest.model().book.value(key(sheet, "A5")),
        Value::Number(30.)
    );
}

#[test]
fn undo_after_a_foreign_edit_keeps_it() {
    let (mut host, mut guest, sheet) = pair();
    let insert = StructureEdit::InsertRows { at: 0, count: 1 };
    let edit = guest.model().edit_structure(sheet, insert).unwrap();
    guest.commit(edit).unwrap();
    sync(&mut host, &mut guest);
    enter(&mut host, sheet, "C6", "7");
    sync(&mut host, &mut guest);
    assert!(guest.undo());
    sync(&mut host, &mut guest);
    for session in [&host, &guest] {
        let book = &session.model().book;
        assert_eq!(book.value(key(sheet, "A5")), Value::Number(10.0));
        assert_eq!(book.value(key(sheet, "C5")), Value::Number(7.0));
    }
}

#[test]
fn both_people_add_a_sheet() {
    let (mut host, mut guest, _) = pair();
    for session in [&mut host, &mut guest] {
        let edit = session.model().add_sheet(None, None).unwrap();
        session.commit(edit).unwrap();
    }
    sync(&mut host, &mut guest);
    let names = |session: &SheetsSession| {
        let sheets = session.model().book.sheets().iter();
        sheets.map(|own| own.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(names(&host).len(), 3);
    assert_eq!(names(&host), names(&guest));
}

#[test]
fn a_started_cell_and_foreign_cursors_follow_rows() {
    let (mut host, mut guest, sheet) = pair();
    let at = |address| Selection::cell(key(sheet, address));
    guest.select(at("A5"));
    let (base, place) = guest.cursor().unwrap();
    let place = *place;
    let insert = StructureEdit::InsertRows { at: 0, count: 2 };
    let edit = host.model().edit_structure(sheet, insert).unwrap();
    host.commit(edit).unwrap();
    // Участник назвал место раньше, чем увидел новые строки.
    host.place_guest(guest.lane(), base, Some(place));
    assert_eq!(host.guests(), [(guest.lane(), at("A7"))]);
    guest.hold(Some(at("A5")));
    sync(&mut host, &mut guest);
    assert_eq!(guest.held().unwrap().selection, at("A7"));
    let remove = StructureEdit::DeleteRows { at: 6, count: 1 };
    let edit = host.model().edit_structure(sheet, remove).unwrap();
    host.commit(edit).unwrap();
    sync(&mut host, &mut guest);
    assert!(guest.held().unwrap().is_gone);
}

#[test]
fn one_refused_action_keeps_the_rest_of_offline_work() {
    let (mut host, mut guest, sheet) = pair();
    enter(&mut guest, sheet, "B1", "1");
    let insert = StructureEdit::InsertRows { at: 0, count: 1 };
    let edit = guest.model().edit_structure(sheet, insert).unwrap();
    guest.commit(edit).unwrap();
    enter(&mut guest, sheet, "C9", "3");
    let mut batch = guest.next_batch().unwrap();
    assert_eq!(batch.actions.len(), 3);
    // Чужая программа прислала действие, которое не применяется.
    batch.actions[1].steps = vec![ro_session::Step {
        forward: ro_sheets::Operation::DetachSheet {
            sheet: SheetId(9999),
            is_undo: false,
        },
        back: ro_sheets::Operation::DetachSheet {
            sheet: SheetId(9999),
            is_undo: false,
        },
    }];
    let own = host.accept(guest.lane(), batch).unwrap();
    assert_eq!(own.clashes.len(), 1);
    let value = |address| host.model().book.value(key(sheet, address));
    assert_eq!(value("B1"), Value::Number(1.0));
    assert_eq!(value("C9"), Value::Number(3.0));
}

#[test]
fn deleting_a_sheet_reports_a_simultaneous_cell_edit_in_both_orders() {
    use ro_session::Loss;
    for delete_last in [true, false] {
        let (mut host, _, sheet) = pair();
        host.commit(host.model().add_sheet(Some("Другое"), None).unwrap())
            .unwrap();
        let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
        let (writer, deleter) = if delete_last {
            (&mut host, &mut guest)
        } else {
            (&mut guest, &mut host)
        };
        enter(writer, sheet, "A5", "123");
        deleter
            .commit(deleter.model().remove_sheet(sheet).unwrap())
            .unwrap();
        let arrival = host
            .accept(guest.lane(), guest.next_batch().unwrap())
            .unwrap();
        assert_eq!(arrival.clashes.len(), 1);
        assert_eq!(
            arrival.clashes[0].loss,
            if delete_last {
                Loss::Replaced
            } else {
                Loss::Removed
            }
        );
        sync(&mut host, &mut guest);
        assert!(host.model().layout(sheet).is_none());
        assert!(guest.model().layout(sheet).is_none());
        if delete_last {
            assert!(guest.undo());
            sync(&mut host, &mut guest);
            assert_eq!(
                host.model().book.value(key(sheet, "A5")),
                Value::Number(123.0)
            );
        }
    }
}

#[test]
fn a_dropped_step_does_not_shift_a_decision_or_overwrite_a_third_edit() {
    let (mut host, mut guest, sheet) = pair();
    let mut third = host.fork(Lane::new(2).unwrap()).unwrap();
    let delete = StructureEdit::DeleteRows { at: 4, count: 1 };
    host.commit(host.model().edit_structure(sheet, delete).unwrap())
        .unwrap();
    enter(&mut host, sheet, "A5", "20");
    enter(&mut host, sheet, "B5", "30");
    enter(&mut guest, sheet, "A5", "999");
    enter(&mut guest, sheet, "A6", "21");
    enter(&mut guest, sheet, "B6", "31");
    enter(&mut third, sheet, "B6", "32");
    let arrival = host
        .accept(guest.lane(), guest.next_batch().unwrap())
        .unwrap();
    assert_eq!(arrival.clashes.len(), 3);
    assert_eq!(arrival.clashes[0].loss, ro_session::Loss::Removed);
    assert!(arrival.clashes[0].replacement.is_none());
    let a = arrival.clashes[1].replacement.unwrap();
    let b = arrival.clashes[2].replacement.unwrap();
    assert_eq!((a.step(), b.step()), (0, 1));
    sync(&mut host, &mut third);
    assert!(!host.restore_replacement(b));
    assert!(host.restore_replacement(a));
    sync(&mut host, &mut guest);
    sync(&mut host, &mut third);
    for copy in [&host, &guest, &third] {
        assert_eq!(
            copy.model().book.value(key(sheet, "A5")),
            Value::Number(20.)
        );
        assert_eq!(
            copy.model().book.value(key(sheet, "B5")),
            Value::Number(32.)
        );
        assert_eq!(copy.model().book.value(key(sheet, "A6")), Value::Blank);
    }
}
