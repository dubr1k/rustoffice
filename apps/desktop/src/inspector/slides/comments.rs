//! Обсуждения слайда.

use egui::Ui;
use ro_documents::{local_time, utc_stamp};
use ro_shell::actions::SlideAction;
use ro_slides::{CommentEdit, Presentation, ShapeId, Slide};
use ro_view_kit::Kit;

use crate::inspector::comments::{Editor, Event, Page, Topic};
use crate::request::Request;

#[expect(
    clippy::too_many_arguments,
    reason = "поле имени хранится в настройках"
)]
pub fn show(
    ui: &mut Ui,
    kit: &Kit,
    editor: &mut Editor,
    deck: &Presentation,
    slide: &Slide,
    shape: Option<ShapeId>,
    (author, is_editable): (&str, bool),
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    editor.visit(egui::Id::unique(("slide comments", slide.id)));
    let about = shape.and_then(|shape| slide.shape(shape).ok());
    let about = match about.filter(|_| !deck.old_comments) {
        Some(shape) => shape.name.clone(),
        None => language
            .pick("Ко всему слайду", "The whole slide")
            .to_owned(),
    };
    let hint = language.pick("Показать фигуру", "Show the shape");
    let topics = slide.comments.iter().map(|comment| Topic {
        thread: &comment.thread,
        place: comment
            .anchor(slide)
            .map(|shape| (shape.name.clone(), hint)),
        // Прежний вид примечаний такой отметки не хранит.
        can_resolve: !deck.old_comments,
    });
    let page = Page {
        about,
        topics: topics.collect(),
        is_editable,
        time: |stamp| local_time(stamp, ro_host::utc_offset_minutes()),
        now: utc_stamp,
    };
    for event in editor.show(ui, kit, author, &page) {
        let edit = match event {
            Event::Add(signature, text) => CommentEdit::Add {
                shape,
                signature,
                text,
            },
            Event::Edit(edit) => CommentEdit::Thread(edit),
            Event::Show(id) => {
                let comment = slide.comment(id);
                if let Some(shape) = comment.and_then(|comment| comment.anchor(slide)) {
                    output.push(Request::PickShape(slide.id, shape.id));
                }
                continue;
            }
        };
        output.push(Request::Commit(SlideAction::Comment(slide.id, edit).into()));
    }
}
