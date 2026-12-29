use ro_session::Model;
use ro_writer::{
    Document, EditError, FormatChange, Fragment, InlineObject, Link, List, ListLevel, NumberStyle,
    ObjectKind, Operation, Paragraph, ParagraphId, Place, Position, RevisionKind, RevisionMark,
    Selection, TextFormat, WriterSession,
};

fn session(lines: &[&str]) -> WriterSession {
    WriterSession::new(Document::from_lines(lines.iter().copied()))
}

fn texts(session: &WriterSession) -> Vec<&str> {
    session
        .model()
        .paragraphs()
        .iter()
        .map(|p| p.text())
        .collect()
}

fn select(session: &mut WriterSession, from: (u32, usize), to: (u32, usize)) {
    session.select(Selection {
        anchor: Position::new(ParagraphId(from.0), from.1),
        head: Position::new(ParagraphId(to.0), to.1),
    });
}

fn insert(session: &mut WriterSession, text: &str) {
    let edit = session
        .model()
        .insert_text(session.selection(), text)
        .unwrap();
    session.commit(edit).unwrap();
}

#[test]
fn replacement_history() {
    let mut s = session(&["Я тут"]);
    select(&mut s, (0, 0), (0, 2));
    insert(&mut s, "Мы");
    assert_eq!(texts(&s), ["Мы тут"]);
    assert!(s.undo());
    assert_eq!(texts(&s), ["Я тут"]);
    assert!(s.redo());
    assert_eq!(texts(&s), ["Мы тут"]);
    s.undo();
    insert(&mut s, "А");
    assert!(!s.redo(), "новая правка закрывает прежнюю ветвь");
}

#[test]
fn invalid_boundary() {
    let mut s = session(&["Я"]);
    for range in [1..2, 0..9] {
        let error = s
            .model()
            .replace_range(ParagraphId(0), range.clone(), "x")
            .unwrap_err();
        assert!(matches!(error, EditError::InvalidRange { .. }));
        let raw = Operation::Replace {
            paragraph: ParagraphId(0),
            range,
            with: Fragment::plain("x", TextFormat::default()),
        };
        assert!(
            s.commit(ro_writer::WriterTransaction::single(
                ro_i18n::Phrase::new("x", "x"),
                raw
            ))
            .is_err()
        );
    }
    assert_eq!(texts(&s), ["Я"]);
    assert!(!s.can_undo());
}

#[test]
fn insert_and_undo() {
    let mut s = session(&["Тест"]);
    select(&mut s, (0, 0), (0, 4));
    insert(&mut s, "По");
    assert_eq!(texts(&s), ["Пост"]);
    assert_eq!(
        *s.selection(),
        Selection::caret(Position::new(ParagraphId(0), 4))
    );
    s.undo();
    assert_eq!(texts(&s), ["Тест"]);
    assert_eq!(*s.selection(), Selection::within(ParagraphId(0), 0..4));
    s.redo();
    assert_eq!(texts(&s), ["Пост"]);
    assert_eq!(
        *s.selection(),
        Selection::caret(Position::new(ParagraphId(0), 4))
    );
}

#[test]
fn multiline_paste_splits_and_undoes_in_one_step() {
    let mut s = session(&["один три", "конец"]);
    let at = "один ".len();
    select(&mut s, (0, at), (0, at));
    insert(&mut s, "два\r\nдва с половиной\n");
    assert_eq!(texts(&s), ["один два", "два с половиной", "три", "конец"]);
    s.undo();
    assert_eq!(texts(&s), ["один три", "конец"]);
    assert_eq!(s.undo_depth(), 0);
}

#[test]
fn deletes_across_paragraphs() {
    let mut s = session(&["первый", "второй", "третий"]);
    select(&mut s, (2, 6), (0, 4));
    let edit = s.model().delete_selection(s.selection()).unwrap();
    s.commit(edit).unwrap();
    assert_eq!(texts(&s), ["петий"]);
    s.undo();
    assert_eq!(texts(&s), ["первый", "второй", "третий"]);
}

#[test]
fn backspace_keeps_clusters_whole() {
    for (text, left) in [("е\u{301}", ""), ("Я👩‍💻", "Я"), ("🇷🇺🇰🇿", "🇷🇺"), ("a👍🏽", "a")]
    {
        let mut s = session(&[text]);
        select(&mut s, (0, text.len()), (0, text.len()));
        let edit = s.model().delete_backward(s.selection()).unwrap();
        s.commit(edit).unwrap();
        assert_eq!(texts(&s), [left], "ввод {text:?}");
    }
    let mut s = session(&["а", "б"]);
    select(&mut s, (1, 0), (1, 0));
    let edit = s.model().delete_backward(s.selection()).unwrap();
    s.commit(edit).unwrap();
    assert_eq!(
        texts(&s),
        ["аб"],
        "в начале абзаца соединяет его с предыдущим"
    );
}

#[test]
fn formatting_splits_and_merges_runs() {
    let mut s = session(&["жирное слово"]);
    select(&mut s, (0, 0), (0, "жирное".len()));
    let edit = s
        .model()
        .set_format(s.selection(), FormatChange::Bold(true))
        .unwrap();
    s.commit(edit).unwrap();
    let runs = s.model().paragraphs()[0].content.runs().to_vec();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].format.bold, Some(true));
    s.undo();
    assert_eq!(s.model().paragraphs()[0].content.runs().len(), 1);
}

#[test]
fn heading_continues_with_body_text() {
    let mut s = session(&["Заголовок"]);
    let edit = s
        .model()
        .set_style(s.selection(), Some("Heading1"))
        .unwrap();
    s.commit(edit).unwrap();
    let end = "Заголовок".len();
    select(&mut s, (0, end), (0, end));
    insert(&mut s, "\nтекст");
    assert_eq!(s.model().outline().len(), 1);
    assert!(matches!(
        s.model()
            .set_style(s.selection(), Some("Нет"))
            .and_then(|t| s.commit(t)),
        Err(EditError::UnknownStyle(_))
    ));
}

fn with_objects() -> Document {
    let mut note = Paragraph::new(ParagraphId(0), "до");
    note.content.push_object(
        InlineObject::new(ObjectKind::Footnote, "сноска 1"),
        TextFormat::default(),
    );
    note.content.push_text("после", TextFormat::default());
    let mut cell = Paragraph::new(ParagraphId(1), "ячейка");
    cell.place = Place::Cell {
        table: 0,
        row: 0,
        column: 0,
    };
    Document::from_paragraphs(vec![note, cell])
}

#[test]
fn protects_objects_and_table_structure() {
    let mut s = WriterSession::new(with_objects());
    select(&mut s, (0, 0), (0, "до\u{FFFC}".len()));
    let edit = s.model().delete_selection(s.selection()).unwrap();
    assert!(matches!(
        s.commit(edit),
        Err(EditError::ProtectedObject { .. })
    ));
    select(&mut s, (0, 0), (1, 2));
    assert!(matches!(
        s.model().delete_selection(s.selection()),
        Err(EditError::Structure(_))
    ));
    let mut model = s.model().clone();
    assert!(
        model
            .apply(&Operation::Remove {
                paragraph: ParagraphId(1)
            })
            .is_err()
    );
    // Правка рядом с объектом разрешена, его место сохраняется.
    select(&mut s, (0, 0), (0, "до".len()));
    insert(&mut s, "перед");
    assert_eq!(texts(&s)[0], "перед\u{FFFC}после");
    assert_eq!(s.model().paragraphs()[0].visible_text(), "передпосле");
}

#[test]
fn user_text_cannot_forge_objects() {
    let mut s = session(&[""]);
    insert(&mut s, "a\u{FFFC}b\u{0}c\td");
    assert_eq!(texts(&s), ["abc\td"]);
}

fn marked(text: &str, id: &str, kind: RevisionKind) -> Fragment {
    let format = TextFormat {
        revision: Some(RevisionMark {
            id: id.into(),
            kind,
            author: "Автор".into(),
            created: String::new(),
            beneath: None,
        }),
        ..TextFormat::default()
    };
    Fragment::plain(text, format)
}

#[test]
fn resolves_one_revision_and_keeps_others() {
    let mut paragraph = Paragraph::new(ParagraphId(0), "Итог ");
    paragraph
        .content
        .extend(marked("37,5", "1", RevisionKind::Deleted));
    paragraph
        .content
        .extend(marked("50", "2", RevisionKind::Inserted));
    let mut s = WriterSession::new(Document::from_paragraphs(vec![paragraph]));
    let edit = s.model().resolve_revision("2", true).unwrap();
    s.commit(edit).unwrap();
    let runs = s.model().paragraphs()[0].content.runs();
    assert_eq!(runs.len(), 3);
    assert!(runs[1].format.revision.is_some(), "вторая правка остаётся");
    assert!(runs[2].format.revision.is_none());
    // Обычное удаление не стирает текст, уже удалённый рецензентом.
    select(&mut s, (0, 0), (0, "Итог 37,550".len()));
    let edit = s.model().delete_selection(s.selection()).unwrap();
    s.commit(edit).unwrap();
    assert_eq!(texts(&s), ["37,5"]);
    let edit = s.model().resolve_revision("1", true).unwrap();
    s.commit(edit).unwrap();
    assert_eq!(texts(&s), [""]);
}

#[test]
fn typing_after_link_leaves_the_link() {
    let link = TextFormat {
        link: Some(Link {
            target: "https://example.org".into(),
            origin: Some(0),
        }),
        ..TextFormat::default()
    };
    let mut paragraph = Paragraph::new(ParagraphId(0), "");
    paragraph.content = Fragment::plain("ссылка", link);
    let mut s = WriterSession::new(Document::from_paragraphs(vec![paragraph]));
    select(&mut s, (0, 12), (0, 12));
    insert(&mut s, "!");
    select(&mut s, (0, 2), (0, 2));
    insert(&mut s, "с");
    let runs = s.model().paragraphs()[0].content.runs();
    assert!(runs[0].format.link.is_some() && runs[0].len == 14);
    assert!(runs[1].format.link.is_none());
}

#[test]
fn list_numbers_follow_edits() {
    let level = |style, pattern: &str| ListLevel {
        start: 1,
        style,
        pattern: pattern.into(),
        indent_start: None,
        indent_first: None,
    };
    let mut document = Document::from_lines(["раз", "два", "три"]);
    document.numbering.lists.insert(
        "1".into(),
        List {
            definition: "0".into(),
            levels: vec![
                level(NumberStyle::Decimal, "%1."),
                level(NumberStyle::RussianLower, "%1.%2)"),
            ],
            ..List::default()
        },
    );
    let mut s = WriterSession::new(document);
    select(&mut s, (0, 0), (2, 0));
    let edit = s.model().set_list(s.selection(), Some(("1", 0))).unwrap();
    s.commit(edit).unwrap();
    let labels = |s: &WriterSession| -> Vec<String> {
        let marks = s.model().paragraphs().iter();
        marks
            .map(|p| {
                p.list
                    .as_ref()
                    .map_or_else(String::new, |mark| mark.label.clone())
            })
            .collect()
    };
    assert_eq!(labels(&s), ["1.", "2.", "3."]);
    select(&mut s, (1, 0), (1, 0));
    let edit = s.model().set_list(s.selection(), Some(("1", 1))).unwrap();
    s.commit(edit).unwrap();
    assert_eq!(labels(&s), ["1.", "1.а)", "2."]);
    select(&mut s, (0, 6), (0, 6));
    insert(&mut s, "\nещё");
    assert_eq!(labels(&s), ["1.", "2.", "2.а)", "3."]);
    s.undo();
    assert_eq!(labels(&s), ["1.", "1.а)", "2."]);
    let edit = s.model().set_list(s.selection(), Some(("9", 0))).unwrap();
    assert!(s.commit(edit).is_err());
}

#[test]
fn equation_is_edited_in_place() {
    use ro_writer::{Equation, EquationPlace};

    let mut content = Fragment::plain("Доля ", TextFormat::default());
    let equation = Equation::parse(r"\frac{a}{b}").unwrap();
    content.push_object(InlineObject::math(equation), TextFormat::default());
    content.push_object(
        InlineObject::new(ro_writer::ObjectKind::Math, "чужая"),
        TextFormat::default(),
    );
    let mut paragraph = ro_writer::Paragraph::new(ParagraphId(0), "");
    paragraph.content = content;
    let mut s = WriterSession::new(Document::from_paragraphs(vec![paragraph]));
    let place = |object| EquationPlace {
        paragraph: ParagraphId(0),
        object,
    };
    let at = "Доля ".len();
    for selection in [(at, at), (at, at + 3)] {
        let selection = Selection::within(ParagraphId(0), selection.0..selection.1);
        let found = s.model().equation_at(&selection).unwrap();
        assert_eq!((found.0, &*found.1.label), (place(0), r"\frac{a}{b}"));
    }
    // Между двумя формулами выбирается следующая, после последней — она сама.
    for (offset, object) in [(at + 3, 1), (at + 6, 1)] {
        let caret = Selection::caret(Position::new(ParagraphId(0), offset));
        assert_eq!(s.model().equation_at(&caret).unwrap().0, place(object));
    }
    let start = Selection::caret(Position::new(ParagraphId(0), 0));
    assert!(s.model().equation_at(&start).is_none());

    let edit = s.model().set_equation(place(0), r"\frac{a}{b+c}").unwrap();
    s.commit(edit).unwrap();
    let label = |s: &WriterSession| s.model().paragraphs()[0].content.objects()[0].label.clone();
    assert_eq!(label(&s), r"\frac{a}{b+c}");
    let same = s
        .model()
        .set_equation(place(0), "\\frac {a} {b + c}")
        .unwrap();
    assert!(same.operations.is_empty());
    assert!(s.undo());
    assert_eq!(label(&s), r"\frac{a}{b}");
    assert!(s.redo());
    assert_eq!(label(&s), r"\frac{a}{b+c}");

    let refuse = |object, text| s.model().set_equation(place(object), text).unwrap_err();
    assert_eq!(refuse(1, "x"), EditError::ProtectedEquation);
    assert_eq!(refuse(2, "x"), EditError::NoEquation);
    assert!(matches!(refuse(0, r"\frac"), EditError::Equation(_)));
}

#[test]
fn revision_navigation_wraps_and_prefers_the_next_mark_at_a_boundary() {
    let mut p = Paragraph::new(ParagraphId(7), "");
    for (id, kind) in [
        ("a", RevisionKind::Inserted),
        ("b", RevisionKind::Inserted),
        ("c", RevisionKind::Deleted),
    ] {
        p.content.extend(marked("я", id, kind));
    }
    let doc = Document::from_paragraphs(vec![p]);
    let changes = doc.revisions();
    assert_eq!(doc.count_revisions(), (1, 1));
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].end.offset, 4);
    let at = Selection::within(ParagraphId(7), 4..4);
    assert_eq!(doc.revision_at(&at).unwrap(), changes[1]);
    for (n, item) in changes.iter().enumerate() {
        for back in [true, false] {
            assert_eq!(
                doc.next_revision(&item.selection(), back).unwrap(),
                changes[1 - n]
            );
        }
    }
}
