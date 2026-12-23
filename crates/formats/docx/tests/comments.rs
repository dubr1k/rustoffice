//! Примечания: новые, ответы, решение, удаление и чужие файлы.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_i18n::Language;
use ro_opc::Package;
use ro_writer::{
    CommentEdit, CommentId, Document, Position, Selection, Signature, ThreadEdit, WriterSession,
};

const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn sign(author: &str) -> Signature {
    Signature {
        author: author.into(),
        created: "2026-12-22T13:00:00+03:00".into(),
    }
}

fn commit(session: &mut WriterSession, selection: &Selection, edit: CommentEdit) {
    let edit = session.model().edit_comments(selection, &edit).unwrap();
    session.commit(edit).unwrap();
}

fn reopen(file: &DocxFile, document: &Document) -> (DocxFile, WriterSession, Package) {
    let bytes = file.write(document).unwrap();
    let package = Package::open(bytes.clone(), Limits::default()).unwrap();
    let (file, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    (file, WriterSession::new(document), package)
}

fn part(package: &Package, name: &str) -> String {
    String::from_utf8(package.part(name).unwrap().to_vec()).unwrap()
}

/// Текст под обсуждением.
fn about(document: &Document, id: u32) -> String {
    let (anchor, head) = document.comment_ranges()[&CommentId(id)];
    document.selected_text(&Selection { anchor, head })
}

#[test]
fn a_discussion_survives_saving() {
    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let mut session = WriterSession::new(document);
    let start = Selection::caret(Position::new(session.model().paragraphs()[0].id, 0));
    let typed = session
        .model()
        .insert_text(&start, "Итог: 37 рублей\nКонец");
    session.commit(typed.unwrap()).unwrap();
    let found = session.model().find("37").remove(0);
    let place = Selection::within(found.paragraph, found.range);
    let text = "Проверить\nсумму & <знак>".to_owned();
    let signature = sign("Ира Белова");
    commit(&mut session, &place, CommentEdit::Add { signature, text });
    let (file, mut session, package) = reopen(&file, session.model());
    let thread = &session.model().comments[0].thread;
    assert_eq!(thread.remark.text, "Проверить\nсумму & <знак>");
    assert_eq!(thread.remark.signature, sign("Ира Белова"));
    assert_eq!(about(session.model(), 1), "37");
    let comments = part(&package, "word/comments.xml");
    assert!(comments.contains("w:date=\"2026-12-22T13:00:00Z\""));
    assert!(comments.contains("w:initials=\"ИБ\""));
    let times = part(&package, "word/commentsExtensible.xml");
    assert!(times.contains("w16cex:dateUtc=\"2026-12-22T10:00:00Z\""));

    let reply = ThreadEdit::Reply {
        to: CommentId(1),
        signature: sign("Олег"),
        text: "Верно".into(),
    };
    commit(&mut session, &place, CommentEdit::Thread(reply));
    let solve = ThreadEdit::Resolve(CommentId(1), true);
    commit(&mut session, &place, CommentEdit::Thread(solve));
    let (file, mut session, package) = reopen(&file, session.model());
    let thread = &session.model().comments[0].thread;
    assert!(thread.is_resolved);
    assert_eq!(thread.replies[0].text, "Верно");
    let body = part(&package, "word/document.xml");
    assert_eq!(body.matches("<w:commentReference").count(), 2);

    // Текст перед обсуждением и внутри него двигает границы.
    let first = session.model().paragraphs()[0].id;
    let start = Selection::caret(Position::new(first, 0));
    let typed = session.model().insert_text(&start, "За май\n").unwrap();
    session.commit(typed).unwrap();
    let inside = session.model().find("7 рублей").remove(0);
    let inside = Selection::caret(Position::new(inside.paragraph, inside.range.start));
    let typed = session.model().insert_text(&inside, "0").unwrap();
    session.commit(typed).unwrap();
    let (file, mut session, _) = reopen(&file, session.model());
    assert_eq!(about(session.model(), 1), "307");

    let gone = ThreadEdit::Remove(CommentId(1));
    commit(&mut session, &place, CommentEdit::Thread(gone));
    let (_, session, package) = reopen(&file, session.model());
    assert!(session.model().comments.is_empty());
    assert!(!part(&package, "word/document.xml").contains("<w:comment"));
    assert!(!part(&package, "word/commentsExtended.xml").contains("<w15:commentEx "));
}

#[test]
fn a_deleted_text_keeps_its_discussion() {
    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let mut session = WriterSession::new(document);
    let start = Selection::caret(Position::new(session.model().paragraphs()[0].id, 0));
    let typed = session.model().insert_text(&start, "Лишнее слово").unwrap();
    session.commit(typed).unwrap();
    let edit = CommentEdit::Add {
        signature: sign("Ира"),
        text: "Убрать".into(),
    };
    commit(&mut session, &start, edit);
    assert_eq!(about(session.model(), 1), "Лишнее");
    let (file, mut session, _) = reopen(&file, session.model());
    let (anchor, head) = session.model().comment_ranges()[&CommentId(1)];
    let cut = session
        .model()
        .delete_selection(&Selection { anchor, head });
    session.commit(cut.unwrap()).unwrap();
    let (_, session, _) = reopen(&file, session.model());
    let comment = &session.model().comments[0];
    assert_eq!(comment.thread.remark.text, "Убрать");
    assert_eq!(comment.paragraph, Some(session.model().paragraphs()[0].id));
}

/// Старая программа не пишет ни номеров абзацев, ни дополнительных частей.
#[test]
fn an_old_comment_accepts_a_reply() {
    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let mut package = Package::open(file.write(&document).unwrap(), Limits::default()).unwrap();
    let body = format!(
        "<w:document xmlns:w=\"{WORD}\"><w:body><w:p><w:r><w:t xml:space=\"preserve\">До </w:t></w:r><w:commentRangeStart w:id=\"7\"/><w:r><w:t>слова</w:t></w:r><w:commentRangeEnd w:id=\"7\"/><w:r><w:commentReference w:id=\"7\"/></w:r></w:p></w:body></w:document>"
    );
    package
        .replace("word/document.xml", body.into_bytes())
        .unwrap();
    let comments = format!(
        "<w:comments xmlns:w=\"{WORD}\"><w:comment w:id=\"7\" w:author=\"Пётр\" w:date=\"2020-01-02T03:04:05Z\"><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Почему?</w:t></w:r></w:p></w:comment></w:comments>"
    );
    let kind = "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml";
    let name = "word/comments.xml";
    package.add_part(name, kind, comments.into_bytes()).unwrap();
    let relation = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
    package
        .add_relationship("word/document.xml", relation, name)
        .unwrap();
    let bytes = package.to_bytes().unwrap();
    let (file, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    assert_eq!(about(&document, 1), "слова");
    let created = &document.comments[0].thread.remark.signature.created;
    assert_eq!(created, "2020-01-02T03:04:05");
    let mut session = WriterSession::new(document);
    let reply = ThreadEdit::Reply {
        to: CommentId(1),
        signature: sign("Ира"),
        text: "Так в договоре".into(),
    };
    let anywhere = *session.selection();
    commit(&mut session, &anywhere, CommentEdit::Thread(reply));
    let (_, session, package) = reopen(&file, session.model());
    let thread = &session.model().comments[0].thread;
    assert_eq!(thread.replies[0].text, "Так в договоре");
    let comments = part(&package, name);
    assert!(comments.contains("<w:rPr><w:b/></w:rPr><w:t>Почему?</w:t>"));
    assert!(comments.contains("mc:Ignorable=\"w14\""));
}
