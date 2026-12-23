//! Обсуждения листа.

use egui::Ui;
use ro_calc::CellKey;
use ro_documents::{local_time, utc_stamp};
use ro_i18n::tr;
use ro_sheets::{CommentEdit, SheetsSession};
use ro_shell::Jump;
use ro_shell::actions::CellAction;
use ro_view_kit::Kit;

use crate::inspector::comments::{Editor, Event, Page, Topic, title};
use crate::inspector::heading;
use crate::request::Request;

pub fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &SheetsSession,
    editor: &mut Editor,
    (author, is_editable): (&mut String, bool),
    output: &mut Vec<Request>,
) {
    let (language, book) = (kit.language, session.model());
    let selection = session.selection();
    let comments = book.comments(selection.sheet);
    if !is_editable && comments.is_empty() {
        return;
    }
    let owner = (session.id(), selection.sheet);
    editor.visit(egui::Id::unique(("sheet comments", owner)));
    editor.take_call();
    heading(ui, &title(language, comments.len()));
    let hint = language.pick("Показать ячейку", "Show the cell");
    let topics = comments.iter().map(|comment| Topic {
        thread: &comment.thread,
        place: Some((comment.cell.to_string(), hint)),
        // Заметка прежнего вида такой отметки не хранит.
        can_resolve: !comment.is_note,
    });
    let cell = selection.active;
    let page = Page {
        about: tr!(language, "К ячейке {cell}", "Cell {cell}"),
        topics: topics.collect(),
        is_editable,
        time: |stamp| local_time(stamp, ro_host::utc_offset_minutes()),
        now: utc_stamp,
    };
    for event in editor.show(ui, kit, author, &page) {
        let edit = match event {
            Event::Add(signature, text) => CommentEdit::Add { signature, text },
            Event::Edit(edit) => CommentEdit::Thread(edit),
            Event::Show(id) => {
                let place = book.comment(id);
                let place = place.map(|(sheet, comment)| CellKey::new(sheet, comment.cell));
                output.extend(place.map(|key| Request::Jump(Jump::Cell(key))));
                continue;
            }
        };
        output.push(Request::Commit(CellAction::Comment(edit).into()));
    }
}
