//! Первая содержательная правка: «Июнь» → «Июль» и стиль заголовка.

use ro_writer::{Document, Position, Selection, WriterSession};

#[test]
fn replaces_month_and_makes_heading() {
    let document = Document::from_lines(["Отчёт за Июнь", "Итог 37,5"]);
    let before = document.clone();
    let id = document.paragraphs()[0].id;
    let mut session = WriterSession::new(document);
    let caret = Selection::caret(Position::new(id, 4));
    session.select(caret);

    let found = session.model().find("Июнь");
    assert_eq!(found.len(), 1);
    let edit = session
        .model()
        .replace_range(found[0].paragraph, found[0].range.clone(), "Июль")
        .unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().paragraphs()[0].text(), "Отчёт за Июль");
    assert_eq!(
        session.model().paragraphs()[0].style,
        None,
        "стиль не менялся"
    );

    let edit = session
        .model()
        .set_style(session.selection(), Some("Heading1"))
        .unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().outline().len(), 1);
    assert_eq!(session.model().paragraphs()[0].text(), "Отчёт за Июль");

    assert!(session.undo());
    assert!(session.model().outline().is_empty());
    assert_eq!(session.model().paragraphs()[0].text(), "Отчёт за Июль");
    assert!(session.undo());
    assert_eq!(session.model(), &before);
    assert_eq!(session.selection(), &caret);
}
