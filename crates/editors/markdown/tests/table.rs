use ro_markdown::{CellAlignment, GfmEdit::*, GfmTable, MarkdownSession, Source};

const TABLE: &str =
    "\u{feff}# Имя\r\n\r\n|  Лево  | Сумма |\r\n|:-----|---:|\r\n| `а\\|б` |  3  |\r\n\r\nПосле";

#[test]
fn edit_then_undo_restores_all_bytes() {
    let mut session = MarkdownSession::new(Source::new(TABLE));
    for (action, old, new) in [
        (
            Cell {
                row: 2,
                column: 2,
                text: "в|г".into(),
            },
            "  3  ",
            "  в\\|г  ",
        ),
        (
            Cell {
                row: 2,
                column: 1,
                text: "`x\\|y`".into(),
            },
            "`а\\|б`",
            "`x\\|y`",
        ),
        (
            Align {
                column: 1,
                alignment: CellAlignment::Center,
            },
            ":-----",
            ":-----:",
        ),
        (
            InsertRow {
                row: 1,
                before: false,
            },
            "| \u{60}а",
            "|   |   |\r\n| `а",
        ),
        (DeleteRow { row: 2 }, "| `а\\|б` |  3  |\r\n", ""),
    ] {
        let table = GfmTable::find(session.model(), 3).unwrap();
        assert_eq!(table.cell(2, 1).unwrap(), "`а\\|б`");
        session.commit(table.edit(action).unwrap()).unwrap();
        assert_eq!(session.model().text(), TABLE.replace(old, new));
        assert!(session.undo());
        assert_eq!(session.model().text().as_bytes(), TABLE.as_bytes());
        assert!(session.redo());
        assert!(session.undo());
    }
}

#[test]
fn column_splices_preserve_padding_and_no_final_newline() {
    for original in [
        "A | B\n---|---\n1 | 2",
        "| A | B |\r\n|---|---|\r\n| 1 | 2 |",
    ] {
        let mut session = MarkdownSession::new(Source::new(original));
        for action in [
            InsertColumn {
                column: 2,
                before: true,
            },
            DeleteColumn { column: 2 },
        ] {
            let tx = GfmTable::find(session.model(), 1)
                .unwrap()
                .edit(action)
                .unwrap();
            session.commit(tx).unwrap();
        }
        assert_eq!(session.model().text(), original);
        assert!(session.undo());
        assert_eq!(
            GfmTable::find(session.model(), 1)
                .unwrap()
                .cell(2, 3)
                .unwrap(),
            "2"
        );
        assert!(session.undo());
        assert_eq!(session.model().text(), original);
    }
}

#[test]
fn no_table_in_code_and_no_destructive_fallback() {
    for text in [
        "```\n| a |\n|---|\n```",
        "\n| a | b |\n|---|---|\n| 1 | 2 | 3 |",
    ] {
        assert!(GfmTable::find(&Source::new(text), 2).is_err());
    }
    let source = Source::new("| a |\n|---|");
    let table = GfmTable::find(&source, 1).unwrap();
    for action in [
        DeleteRow { row: 1 },
        DeleteColumn { column: 1 },
        InsertRow {
            row: usize::MAX,
            before: false,
        },
        Cell {
            row: 1,
            column: 1,
            text: "a\nb".into(),
        },
    ] {
        assert!(table.edit(action).is_err());
    }
}
