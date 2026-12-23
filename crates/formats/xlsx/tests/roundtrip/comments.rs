use ro_calc::Cell;
use ro_sheets::{CommentEdit, CommentId, Selection, SheetComment, Signature, ThreadEdit, Workbook};

use crate::support::{Opened, Parts, open, part};

fn signature(author: &str) -> Signature {
    Signature {
        author: author.into(),
        created: "2026-12-22T10:00:00.00Z".into(),
    }
}

fn comments(book: &Workbook) -> &[SheetComment] {
    book.comments(book.first_sheet().unwrap())
}

fn commit(opened: &mut Opened, cell: &str, edit: &CommentEdit) {
    let book = opened.session.model();
    let cell = Cell::parse(cell).unwrap();
    let place = Selection {
        sheet: book.first_sheet().unwrap(),
        active: cell,
        anchor: cell,
    };
    let edit = book.edit_comments(&place, edit).unwrap();
    opened.session.commit(edit).unwrap();
}

fn thread(opened: &mut Opened, edit: ThreadEdit) {
    commit(opened, "A1", &CommentEdit::Thread(edit));
}

#[test]
fn a_discussion_is_written_answered_and_removed() {
    let mut opened = open(Parts::default());
    let add = CommentEdit::Add {
        signature: signature("Анна"),
        text: "Проверить\nцену".into(),
    };
    commit(&mut opened, "B2", &add);
    let (package, mut again) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("legacyDrawing"), "{sheet}");
    let notes = part(&package, "xl/comments1.xml");
    assert!(notes.contains("<author>tc={"), "{notes}");
    let frames = part(&package, "xl/drawings/vmlDrawing1.vml");
    assert!(frames.contains("<x:Row>1</x:Row><x:Column>1</x:Column>"));

    let known = comments(again.session.model())[0].clone();
    let id = known.thread.id();
    assert_eq!(
        (known.cell.to_string().as_str(), known.is_note),
        ("B2", false)
    );
    assert_eq!(known.thread.remark.text, "Проверить\nцену");
    assert_eq!(known.thread.remark.signature, signature("Анна"));

    let reply = ThreadEdit::Reply {
        to: id,
        signature: signature("Пётр"),
        text: "Верно".into(),
    };
    thread(&mut again, reply);
    thread(&mut again, ThreadEdit::Resolve(id, true));
    let (_, mut third) = again.save();
    let known = &comments(third.session.model())[0].thread;
    assert!(known.is_resolved);
    assert_eq!(known.replies[0].text, "Верно");

    thread(&mut third, ThreadEdit::Remove(CommentId(1)));
    let (package, last) = third.save();
    assert!(comments(last.session.model()).is_empty());
    assert!(!part(&package, "xl/worksheets/sheet1.xml").contains("legacyDrawing"));
}

/// Подпись, которую ставит сама программа: UTC без пояса.
#[test]
fn a_stamp_without_a_zone_is_saved_twice() {
    let stamp = |created: &str| Signature {
        author: "Анна".into(),
        created: created.into(),
    };
    let mut opened = open(Parts::default());
    let add = CommentEdit::Add {
        signature: stamp("2026-12-22T10:00:00.000"),
        text: "Уточнить".into(),
    };
    commit(&mut opened, "B2", &add);
    let (_, mut again) = opened.save();
    let known = comments(again.session.model())[0].thread.clone();
    assert_eq!(known.remark.signature.created, "2026-12-22T10:00:00.000Z");
    let reply = ThreadEdit::Reply {
        to: known.id(),
        signature: stamp("2026-12-22T10:05:00.000"),
        text: "Готово".into(),
    };
    thread(&mut again, reply);
    let (package, last) = again.save();
    assert_eq!(comments(last.session.model())[0].thread.replies.len(), 1);
    // Повторное сохранение той же книги не пересоздаёт обсуждение.
    let name = "xl/threadedComments/threadedComment1.xml";
    let first = part(&package, name);
    assert_eq!(part(&last.save().0, name), first);
    assert_eq!(part(&again.save().0, name), first);
}
