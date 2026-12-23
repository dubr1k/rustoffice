//! Запись исправлений: набор, удаление, решение и файл.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_i18n::Language;
use ro_opc::Package;
use ro_writer::{
    Document, Position, ReviewScope, RevisionKind, Selection, Signature, WriterSession,
};

fn blank(text: &str) -> (DocxFile, WriterSession) {
    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let mut session = WriterSession::new(document);
    let start = Selection::caret(Position::new(session.model().paragraphs()[0].id, 0));
    let typed = session.model().insert_text(&start, text).unwrap();
    session.commit(typed).unwrap();
    let on = session.model().track_changes(true);
    session.commit(on).unwrap();
    session.brief(|document| {
        document.reviewer = Signature::new("Ира Белова", "2026-12-22T13:00:00+03:00".into());
    });
    (file, session)
}

fn reopen(file: &DocxFile, document: &Document) -> (WriterSession, String) {
    let bytes = file.write(document).unwrap();
    let package = Package::open(bytes.clone(), Limits::default()).unwrap();
    let body = String::from_utf8(package.part("word/document.xml").unwrap().to_vec()).unwrap();
    let (_, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    (WriterSession::new(document), body)
}

fn texts(document: &Document) -> Vec<String> {
    let all = document.paragraphs().iter();
    all.map(|paragraph| paragraph.text().to_owned()).collect()
}

fn select(session: &WriterSession, text: &str) -> Selection {
    let found = session.model().find(text).remove(0);
    Selection::within(found.paragraph, found.range)
}

#[test]
fn typing_and_deleting_are_recorded_and_survive_saving() {
    let (file, mut session) = blank("Итог: 37 рублей");
    let place = select(&session, "37");
    let edit = session.model().insert_text(&place, "50").unwrap();
    session.commit(edit).unwrap();
    // Удалённое остаётся в тексте, но поиск его не видит.
    assert!(session.model().find("37").is_empty());
    let (session, body) = reopen(&file, session.model());
    assert!(session.model().tracks_changes);
    assert!(body.contains("<w:delText"));
    assert!(body.contains("w:author=\"Ира Белова\""));
    let marks: Vec<_> = session.model().revisions();
    let kinds: Vec<_> = marks.iter().map(|found| found.mark.kind).collect();
    assert!(kinds.contains(&RevisionKind::Inserted) && kinds.contains(&RevisionKind::Deleted));
    let shown = |accept| texts(&session.model().without_revisions(accept).unwrap());
    assert_eq!(shown(true), ["Итог: 50 рублей"]);
    assert_eq!(shown(false), ["Итог: 37 рублей"]);
}

#[test]
fn joined_paragraphs_stay_apart_until_the_change_is_accepted() {
    let (file, mut session) = blank("Первый\nВторой");
    let ids: Vec<_> = session.model().paragraphs().iter().map(|p| p.id).collect();
    let across = Selection {
        anchor: Position::new(ids[0], "Первый".len()),
        head: Position::new(ids[1], 0),
    };
    let edit = session.model().delete_selection(&across).unwrap();
    session.commit(edit).unwrap();
    let (mut session, _) = reopen(&file, session.model());
    assert_eq!(texts(session.model()), ["Первый", "Второй"]);
    let all = ReviewScope::default();
    let edit = session.model().resolve_revisions(&all, true, None).unwrap();
    session.commit(edit).unwrap();
    assert_eq!(texts(session.model()), ["ПервыйВторой"]);
    assert!(session.undo());
    let edit = session.model().resolve_revisions(&all, false, None);
    session.commit(edit.unwrap()).unwrap();
    assert_eq!(texts(session.model()), ["Первый", "Второй"]);
    assert!(!session.model().has_revisions());
}
