//! Первая содержательная правка: заголовок перед списком и кодом в файле с CRLF.

use ro_markdown::{
    Block, BlockKind, EditError, LineEnding, MarkdownSession, Operation, Selection, Source, preview,
};
use ro_session::Model;

const SOURCE: &str = "---\r\ntitle: Отчёт\r\n---\r\n\r\n#  Отчёт за Июнь ##\r\n\r\n- [ ] Сверить\r\n  - [x] Скан\r\n* пункт\r\n\r\n```rust\r\nfn main() {}\t\r\n```\r\n\r\n| а | б |\r\n|:-:|--:|\r\n| 1 | $x^2$ |\r\n\r\n<script>alert(1)</script>\r\n";

#[test]
fn heading_edit_keeps_other_bytes() {
    let mut session = MarkdownSession::new(Source::new(SOURCE));
    assert_eq!(session.model().line_ending(), LineEnding::CrLf);
    let edit = ro_markdown::set_heading(session.model(), 0, "Отчёт за Июль").unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().text(), SOURCE.replace("Июнь", "Июль"));
    let heading = &ro_markdown::headings(session.model())[0];
    assert_eq!(heading.text(), "Отчёт за Июль");
    assert!(session.undo());
    assert_eq!(session.model().text(), SOURCE);
}

#[test]
fn task_toggle_changes_one_marker() {
    let mut session = MarkdownSession::new(Source::new(SOURCE));
    let edit = ro_markdown::set_task(session.model(), 0, true).unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().text(), SOURCE.replace("[ ]", "[x]"));
    let edit = ro_markdown::set_task(session.model(), 1, false).unwrap();
    session.commit(edit).unwrap();
    assert!(session.model().text().contains("  - [ ] Скан"));
    assert!(matches!(
        ro_markdown::set_task(session.model(), 5, true),
        Err(EditError::NotFound(_))
    ));
}

#[test]
fn preview_describes_structure() {
    let blocks = preview(SOURCE);
    let kinds: Vec<_> = blocks.iter().map(|block| &block.kind).collect();
    assert!(matches!(kinds[0], BlockKind::Metadata));
    assert!(matches!(kinds[1], BlockKind::Heading(1)));
    assert!(matches!(kinds[2], BlockKind::List(None)));
    assert!(
        kinds
            .iter()
            .any(|k| matches!(k, BlockKind::Code(l) if l == "rust"))
    );
    let table = blocks
        .iter()
        .find(|b| matches!(b.kind, BlockKind::Table(_)))
        .unwrap();
    assert_eq!(table.children.len(), 2);
    assert!(table.children[1].children[1].inlines[0].style.math);
    let html = blocks.iter().find(|b| b.kind == BlockKind::Html).unwrap();
    assert!(html.inlines.iter().all(|inline| inline.style.html));
    fn check(block: &Block) {
        for inline in &block.inlines {
            assert!(
                SOURCE.get(inline.range.clone()).is_some(),
                "диапазон по границам UTF-8"
            );
        }
        block.children.iter().for_each(check);
    }
    blocks.iter().for_each(check);
}

#[test]
fn heading_forms_keep_their_markup() {
    for (source, expected) in [
        ("# a", "# Новый"),
        ("## **a** b", "## Новый"),
        ("a\n===\nтекст", "Новый\n===\nтекст"),
        ("> ### a ###\n", "> ### Новый ###\n"),
        ("#\n", "# Новый\n"),
        ("# C#\n", "# Новый\n"),
    ] {
        let mut session = MarkdownSession::new(Source::new(source));
        let edit = ro_markdown::set_heading(session.model(), 0, "Новый").unwrap();
        session.commit(edit).unwrap();
        assert_eq!(session.model().text(), expected, "исходник {source:?}");
    }
    assert!(ro_markdown::set_heading(&Source::new("# a"), 0, "a\nb").is_err());
}

#[test]
fn typing_uses_file_line_endings() {
    let mut session = MarkdownSession::new(Source::new("а\r\nб\r\n"));
    session.select(Selection::caret(2));
    let edit = session.model().insert_text(session.selection(), "\nв");
    session.commit(edit).unwrap();
    assert_eq!(session.model().text(), "а\r\nв\r\nб\r\n");
    session.select(Selection::caret(4));
    let edit = session.model().delete_backward(session.selection());
    session.commit(edit).unwrap();
    assert_eq!(
        session.model().text(),
        "ав\r\nб\r\n",
        "CRLF удаляется целиком"
    );
    assert_eq!(session.model().line_of(6), 2);
    assert_eq!(session.model().line_range(2), Some(6..8));
}

#[test]
fn rejects_split_symbol() {
    let mut source = Source::new("Я");
    let edit = Operation {
        range: 1..2,
        with: "x".into(),
    };
    assert!(source.apply(&edit).is_err());
    assert_eq!(source.text(), "Я");
}
