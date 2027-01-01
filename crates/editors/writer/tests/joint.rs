//! Одновременная правка текста двумя участниками.

use ro_session::Lane;
use ro_writer::{Document, Position, Selection, WriterSession};

fn typed(session: &mut WriterSession, paragraph: usize, offset: usize, text: &str) {
    let id = session.model().paragraphs()[paragraph].id;
    let caret = Selection::caret(Position::new(id, offset));
    let edit = session.model().insert_text(&caret, text).unwrap();
    session.commit(edit).unwrap();
}

fn lines(session: &WriterSession) -> Vec<String> {
    let paragraphs = session.model().paragraphs().iter();
    paragraphs.map(|own| own.text().to_owned()).collect()
}

#[test]
fn two_people_write_in_one_paragraph() {
    let mut host = WriterSession::new(Document::from_lines(["один три", "конец"]));
    host.host();
    let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
    typed(&mut host, 0, 0, "ноль\n");
    typed(&mut guest, 0, "один ".len(), "два ");
    typed(&mut guest, 1, 0, "самый\n");
    while let Some(batch) = guest.next_batch() {
        host.accept(guest.lane(), batch).unwrap();
        for own in host.records_after(guest.seen()).unwrap() {
            guest.receive(own).unwrap();
        }
    }
    let wanted = ["ноль", "один два три", "самый", "конец"];
    assert_eq!(lines(&host), wanted);
    assert_eq!(lines(&guest), wanted);
}

/// Обмен до тех пор, пока у обеих сторон не останется своих правок.
fn meet(host: &mut WriterSession, guest: &mut WriterSession) {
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

fn replaced(session: &mut WriterSession, range: std::ops::Range<usize>, text: &str) {
    let id = session.model().paragraphs()[0].id;
    let selection = Selection::within(id, range);
    let edit = session.model().insert_text(&selection, text).unwrap();
    session.commit(edit).unwrap();
}

/// Один разделил абзац, другой в это время правил его в разных местах.
#[test]
fn edits_follow_the_text_of_a_split_paragraph() {
    for (range, text, wanted) in [
        (0..0, "0", ["0один", "два"]),
        (4.."один".len(), "", ["од", "два"]),
        ("один".len().."один".len(), "+", ["один", "+два"]),
        ("один".len().."одинд".len(), "", ["один", "ва"]),
        ("одинд".len().."одиндва".len(), "ве", ["один", "две"]),
        (4.."одинд".len(), "", ["од", "ва"]),
        (0.."одиндва".len(), "", ["", ""]),
    ] {
        for is_host_first in [true, false] {
            let mut host = WriterSession::new(Document::from_lines(["одиндва"]));
            host.host();
            let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
            let (cut, edit) = match is_host_first {
                true => (&mut host, &mut guest),
                false => (&mut guest, &mut host),
            };
            typed(cut, 0, "один".len(), "\n");
            replaced(edit, range.clone(), text);
            meet(&mut host, &mut guest);
            assert_eq!(lines(&host), lines(&guest), "{range:?} {text}");
            // Вставку в само место разреза ставит общий порядок.
            if range != ("один".len().."один".len()) {
                assert_eq!(lines(&host), wanted, "{range:?} {text}");
            }
        }
    }
}

/// Оба разделили один абзац: текст не удваивается и не теряется.
#[test]
fn two_people_split_one_paragraph() {
    for (first, second) in [(2, 4), (4, 2), (2, 2), (0, 6)] {
        let mut host = WriterSession::new(Document::from_lines(["абв"]));
        host.host();
        let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
        typed(&mut host, 0, first, "\n");
        typed(&mut guest, 0, second, "\n");
        meet(&mut host, &mut guest);
        assert_eq!(lines(&host), lines(&guest), "{first} {second}");
        let mut letters: Vec<char> = lines(&host).concat().chars().collect();
        letters.sort_unstable();
        assert_eq!(letters, ['а', 'б', 'в'], "{first} {second}");
        assert_eq!(lines(&host).len(), 3);
    }
}

#[test]
fn undo_does_not_replace_a_guests_newer_alignment() {
    use ro_writer::Alignment;
    let mut host = WriterSession::new(Document::from_lines(["Проверка"]));
    host.host();
    let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
    let at = Selection::caret(Position::new(host.model().paragraphs()[0].id, 0));
    let first = host.model().set_alignment(&at, Alignment::Center).unwrap();
    let second = guest.model().set_alignment(&at, Alignment::End).unwrap();
    host.commit(first).unwrap();
    guest.commit(second).unwrap();
    meet(&mut host, &mut guest);
    host.undo();
    assert_eq!(
        host.model().paragraphs()[0].format.alignment,
        Some(Alignment::End)
    );
    assert_eq!(
        guest.model().paragraphs()[0].format.alignment,
        Some(Alignment::End)
    );
}

#[test]
fn deleting_a_table_reports_a_simultaneous_cell_edit_and_undo_preserves_it() {
    use ro_session::Loss;
    let mut host = WriterSession::new(Document::from_lines([""]));
    let caret = Selection::caret(Position::new(host.model().paragraphs()[0].id, 0));
    host.commit(host.model().insert_table(&caret, 1, 1, &[]).unwrap())
        .unwrap();
    host.host();
    let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
    typed(&mut host, 0, 0, "в ячейке");
    guest
        .commit(guest.model().remove_table(0).unwrap())
        .unwrap();
    let arrival = host
        .accept(guest.lane(), guest.next_batch().unwrap())
        .unwrap();
    assert_eq!(arrival.clashes.len(), 1);
    assert_eq!(arrival.clashes[0].loss, Loss::Replaced);
    meet(&mut host, &mut guest);
    assert_eq!(lines(&host), [""]);
    assert!(guest.undo());
    meet(&mut host, &mut guest);
    assert_eq!(lines(&guest), ["в ячейке", ""]);
    assert_eq!(lines(&host), lines(&guest));
}

#[test]
fn undoing_the_insertion_does_not_remove_a_table_after_a_guests_edit() {
    let mut host = WriterSession::new(Document::from_lines([""]));
    host.host();
    let caret = Selection::caret(Position::new(host.model().paragraphs()[0].id, 0));
    host.commit(host.model().insert_table(&caret, 1, 1, &[]).unwrap())
        .unwrap();
    let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
    typed(&mut guest, 0, 0, "новое значение");
    meet(&mut host, &mut guest);
    assert!(!host.undo());
    assert_eq!(lines(&host), ["новое значение", ""]);
    assert_eq!(lines(&host), lines(&guest));
}
