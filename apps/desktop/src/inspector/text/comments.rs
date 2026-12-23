//! Обсуждения документа Writer.

use egui::Ui;
use ro_documents::{zoned_stamp, zoned_time};
use ro_shell::{Action, Jump};
use ro_view_kit::Kit;
use ro_writer::{CommentEdit, CommentRange, Document, WriterSession};

use crate::inspector::comments::{Editor, Event, Page, Topic, title};
use crate::inspector::heading;
use crate::request::Request;

/// Сколько знаков обсуждаемого текста видно в панели.
const QUOTE: usize = 60;

pub fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &WriterSession,
    editor: &mut Editor,
    (author, is_editable): (&mut String, bool),
    output: &mut Vec<Request>,
) {
    let (language, document) = (kit.language, session.model());
    // В колонтитулах примечаний не бывает.
    if document.open_band().is_some() || (!is_editable && document.comments.is_empty()) {
        return;
    }
    editor.visit(egui::Id::unique(("text comments", session.id())));
    editor.take_call();
    heading(ui, &title(language, document.comments.len()));
    let ranges = document.comment_ranges();
    let hint = language.pick("Показать в тексте", "Show in text");
    let topics = document.comments.iter().map(|comment| {
        let place = document.comment_place(comment, &ranges);
        let text = ranges
            .get(&comment.thread.id())
            .map(|range| quote(document, *range))
            .filter(|text| !text.is_empty());
        let title = text.unwrap_or_else(|| language.pick("Без текста", "No text").to_owned());
        Topic {
            thread: &comment.thread,
            place: place.map(|_| (title, hint)),
            can_resolve: true,
        }
    });
    let about = match session.selection().is_caret() {
        true => language.pick("К слову у курсора", "The word at the cursor"),
        false => language.pick("К выделенному тексту", "The selected text"),
    };
    let page = Page {
        about: about.to_owned(),
        topics: topics.collect(),
        is_editable,
        time: |stamp| zoned_time(stamp, ro_host::utc_offset_minutes()),
        now: || zoned_stamp(ro_host::utc_offset_minutes()),
    };
    for event in editor.show(ui, kit, author, &page) {
        match event {
            Event::Add(signature, text) => {
                let edit = CommentEdit::Add { signature, text };
                output.push(Request::Commit(Action::Comment(edit)));
            }
            Event::Edit(edit) => {
                let edit = Action::Comment(CommentEdit::Thread(edit));
                output.push(Request::Commit(edit));
            }
            Event::Show(id) => {
                let comment = document.comment(id);
                let place = comment.and_then(|comment| document.comment_place(comment, &ranges));
                output.extend(place.map(|place| Request::Jump(Jump::Paragraph(place))));
            }
        }
    }
}

/// Начало обсуждаемого текста одной строкой.
fn quote(document: &Document, (from, to): CommentRange) -> String {
    let Ok(paragraph) = document.paragraph(from.paragraph) else {
        return String::new();
    };
    let end = match from.paragraph == to.paragraph {
        true => to.offset,
        false => paragraph.len(),
    };
    let text = paragraph.text().get(from.offset..end).unwrap_or_default();
    let mut symbols = text.chars().filter(|symbol| *symbol != ro_writer::OBJECT);
    let mut output: String = symbols.by_ref().take(QUOTE).collect();
    if symbols.next().is_some() || from.paragraph != to.paragraph {
        output.push('…');
    }
    output.replace(['\n', '\t'], " ").trim().to_owned()
}
