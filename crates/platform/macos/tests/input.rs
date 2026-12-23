//! Проверка границ macOS на том же редакторе, который используется в окне.

use egui::{Event, ImeEvent};
use ro_i18n::Language;
use ro_macos::utf8_range;
use ro_stage::{Stage, click};
use ro_view_kit::Kit;
use ro_writer::{Document, ParagraphId, Selection, WriterSession};
use ro_writer_view::WriterView;

#[test]
fn emoji_offsets() {
    let source = "Я🙂Б";
    assert_eq!(utf8_range(source, 1..3), Some(2..6));
    assert_eq!(utf8_range(source, 1..2), None);
    assert_eq!(utf8_range(source, 2..3), None);
    assert_eq!(utf8_range(source, 4..4), Some(8..8));
    assert_eq!(utf8_range(source, 4..5), None);
    assert_eq!(utf8_range(source, 0..usize::MAX), None);
    assert_eq!(utf8_range("", 0..0), Some(0..0));
    let end = 1;
    assert_eq!(utf8_range(source, 3..end), None);
}

#[test]
fn composition_is_one_edit() {
    let mut stage = Stage::new(1000.0, 700.0);
    let mut view = WriterView::default();
    let mut kit = Kit::new(Language::Russian);
    let mut session = WriterSession::new(Document::from_lines(["Я🙂Б"]));
    let mut send = |session: &mut WriterSession, events| {
        stage.frame(events, |ui| {
            let shown = view.show(ui, &mut kit, session, 1.0, true, &|_| None);
            assert_eq!(shown.error, None);
        });
    };
    send(&mut session, Vec::new());
    send(&mut session, click(500.0, 120.0));
    let selection = Selection::within(ParagraphId(0), utf8_range("Я🙂Б", 1..3).unwrap());
    session.select(selection);
    for text in ["е", "ё", "", "ё"] {
        send(
            &mut session,
            vec![Event::Ime(ImeEvent::Preedit {
                text: text.into(),
                active_range_chars: None,
            })],
        );
        assert_eq!(session.model().paragraphs()[0].text(), "Я🙂Б");
        assert_eq!(session.selection(), &selection);
        assert_eq!(session.undo_depth(), 0);
    }
    send(&mut session, vec![Event::Ime(ImeEvent::Commit("ё".into()))]);
    assert_eq!(session.model().paragraphs()[0].text(), "ЯёБ");
    assert!(session.undo());
    assert_eq!(session.model().paragraphs()[0].text(), "Я🙂Б");
    assert_eq!(session.selection(), &selection);
    assert!(!session.undo());
}
