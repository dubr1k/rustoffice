//! Правки проходят путь между ведущим и участником байтами.

use ro_calc::{CellKey, Value};
use ro_documents::{BatchParcel, DocumentKind, OpenDocument, OpenOptions, RecordParcel};
use ro_session::Lane;

fn pair(kind: DocumentKind) -> (OpenDocument, OpenDocument) {
    let options = OpenOptions::default();
    let blank = OpenDocument::blank(kind, &options).unwrap();
    let (start, mut host) = blank.share(&options).unwrap();
    host.lead();
    let mut guest = OpenDocument::read_shared(&start).unwrap();
    guest.join(Lane::new(1).unwrap(), 0);
    (host, guest)
}

fn exchange(host: &mut OpenDocument, guest: &mut OpenDocument) {
    let kind = host.kind();
    if let Some(batch) = guest.next_batch() {
        let batch = BatchParcel::read(kind, &batch).unwrap();
        host.accept(Lane::new(1).unwrap(), batch).unwrap();
    }
    for record in host.records_after(guest.seen(), 100).unwrap() {
        let record = RecordParcel::read(kind, &record).unwrap();
        guest.receive(&record).unwrap();
    }
}

fn put(document: &mut OpenDocument, cell: (u32, u32), text: &str) {
    let OpenDocument::Sheets(opened) = document else {
        panic!("это не книга");
    };
    let model = opened.session.model();
    let key = CellKey::new(
        model.first_sheet().unwrap(),
        ro_calc::Cell::new(cell.0, cell.1),
    );
    let edit = model.enter(key, text, ro_i18n::Language::English).unwrap();
    opened.session.commit(edit).unwrap();
}

fn shown(document: &OpenDocument, cell: (u32, u32)) -> Value {
    let OpenDocument::Sheets(opened) = document else {
        panic!("это не книга");
    };
    let model = opened.session.model();
    let key = CellKey::new(
        model.first_sheet().unwrap(),
        ro_calc::Cell::new(cell.0, cell.1),
    );
    model.book.value(key).clone()
}

#[test]
fn host_can_resolve_a_single_replacement_without_rewinding_others() {
    let (mut host, mut guest) = pair(DocumentKind::Sheets);
    put(&mut host, (0, 0), "20");
    put(&mut guest, (0, 0), "30");
    let bytes = guest.next_batch().unwrap();
    let batch = BatchParcel::read(guest.kind(), &bytes).unwrap();
    let arrival = host.accept(Lane::new(1).unwrap(), batch).unwrap();
    let place = arrival.replaced_at.unwrap();
    exchange(&mut host, &mut guest);
    assert!(!guest.restore_replaced(place));
    put(&mut guest, (1, 0), "55");
    exchange(&mut host, &mut guest);
    assert!(host.restore_replaced(place));
    assert!(!host.restore_replaced(place));
    exchange(&mut host, &mut guest);
    for doc in [&host, &guest] {
        assert_eq!(shown(doc, (0, 0)), Value::Number(20.));
        assert_eq!(shown(doc, (1, 0)), Value::Number(55.));
    }
    assert!(host.undo());
    exchange(&mut host, &mut guest);
    assert_eq!(shown(&guest, (0, 0)), Value::Number(30.));
    put(&mut host, (0, 0), "80");
    assert!(!host.restore_replaced(place));
    assert_eq!(shown(&host, (0, 0)), Value::Number(80.));
}

#[test]
fn never_offer_bulk_undo_for_one_collision_in_a_batch() {
    let (mut host, mut guest) = pair(DocumentKind::Sheets);
    put(&mut host, (0, 0), "20");
    put(&mut guest, (0, 0), "30");
    put(&mut guest, (0, 1), "50");
    let batch = BatchParcel::read(guest.kind(), &guest.next_batch().unwrap()).unwrap();
    let arrival = host.accept(Lane::new(1).unwrap(), batch).unwrap();
    assert_eq!(arrival.clashes.len(), 1);
    assert!(arrival.replaced_at.is_none());
    assert!(!host.restore_replaced(2));
    assert_eq!(shown(&host, (0, 1)), Value::Number(50.));
}

#[test]
fn workbook_edits_meet_on_both_sides() {
    let (mut host, mut guest) = pair(DocumentKind::Sheets);
    put(&mut host, (0, 0), "2");
    put(&mut guest, (1, 0), "=A1*3");
    exchange(&mut host, &mut guest);
    assert_eq!(shown(&host, (1, 0)), Value::Number(6.0));
    assert_eq!(shown(&guest, (1, 0)), Value::Number(6.0));
    assert!(!guest.has_pending());
}

#[test]
fn source_edits_meet_on_both_sides() {
    let (mut host, mut guest) = pair(DocumentKind::Markdown);
    let write = |document: &mut OpenDocument, text: &str| {
        let OpenDocument::Markdown(opened) = document else {
            panic!("это не Markdown");
        };
        let edit = opened.session.model().replace(0..0, text);
        opened.session.commit(edit).unwrap();
    };
    write(&mut host, "один\n");
    write(&mut guest, "два\n");
    exchange(&mut host, &mut guest);
    let bytes = |document: &OpenDocument| document.write().unwrap();
    assert_eq!(bytes(&host), bytes(&guest));
    assert_eq!(bytes(&host).len(), "один\nдва\n".len());
}

#[test]
fn damaged_parcel_is_refused() {
    assert!(BatchParcel::read(DocumentKind::Writer, &[0x91; 5000]).is_none());
    assert!(RecordParcel::read(DocumentKind::Sheets, b"").is_none());
}

#[test]
fn a_cursor_travels_and_a_damaged_one_disappears() {
    let (mut host, mut guest) = pair(DocumentKind::Sheets);
    let lane = Lane::new(1).unwrap();
    let own = guest.cursor().unwrap();
    host.place_guest(lane, own.base, own.place.as_deref());
    assert_eq!(host.guest_place(lane), own.place);
    assert!(host.visit(lane));
    host.place_guest(lane, own.base, Some(&[0xC1, 7]));
    assert_eq!(host.guest_place(lane), None);
    // Неотправленная правка сдвинула бы место, поэтому о нём молчат.
    put(&mut guest, (0, 0), "5");
    assert_eq!(guest.cursor(), None);
    exchange(&mut host, &mut guest);
    assert!(guest.cursor().is_some());
}

#[test]
fn a_place_is_told_again_when_own_edit_moves_it_for_others() {
    let (mut host, mut guest) = pair(DocumentKind::Sheets);
    let lane = Lane::HOST;
    let own = host.cursor().unwrap();
    guest.place_guest(lane, own.base, own.place.as_deref());
    host.tell_place();
    assert!(host.is_place_known());
    // У ведущего выбрана та же ячейка, у остальных рамка ушла вниз.
    let OpenDocument::Sheets(opened) = &mut host else {
        panic!("это не книга");
    };
    let sheet = opened.session.model().first_sheet().unwrap();
    let insert = ro_calc::syntax::StructureEdit::InsertRows { at: 0, count: 1 };
    let edit = opened.session.model().edit_structure(sheet, insert);
    opened.session.commit(edit.unwrap()).unwrap();
    exchange(&mut host, &mut guest);
    assert_eq!(host.cursor().unwrap().place, own.place);
    assert_ne!(guest.guest_place(lane), own.place);
    assert!(!host.is_place_known());
    let own = host.cursor().unwrap();
    guest.place_guest(lane, own.base, own.place.as_deref());
    host.tell_place();
    assert!(host.is_place_known());
    assert_eq!(guest.guest_place(lane), own.place);
}
