//! Весь путь до запроса проверяется локально, без обращения к поставщику.
use super::{Reading, Task};
use crate::assistant::{Connection, Preview, Step, Talk, compose};
use crate::request::Request;
use ro_ai_context::Context;
use ro_ai_proposals::Proposal;
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language::{English, Russian};
use ro_stage::{Stage, click};
use ro_view_kit::Kit;
use std::sync::Arc;

fn selected_line() -> OpenDocument {
    let bytes = include_bytes!("../../../../../fixtures/synthetic/F01.pdf");
    let mut document = OpenDocument::open(bytes.as_slice(), &OpenOptions::default()).unwrap();
    let OpenDocument::Pdf(opened) = &mut document else {
        unreachable!()
    };
    opened.session.select(ro_pdf::Selection {
        part: Some(ro_pdf::Part::Line(0)),
        ..Default::default()
    });
    document
}

#[test]
fn commands_keep_only_the_selected_line_and_never_accept_edits() {
    let document = selected_line();
    let revision = document.revision();
    let preview = Arc::new(Context::of_selection(&document).unwrap());
    assert_eq!(preview.scope, ["1/1"]);
    for task in [Task::Translate, Task::Search, Task::Keywords, Task::Points] {
        let reading = Reading {
            task: Some(task),
            topic: "условия поставки".into(),
            target: Some(English),
        };
        let mut context = Arc::clone(&preview);
        let request = reading.request(&mut context, Russian).unwrap();
        assert!(!context.is_editable);
        assert!(request.schema["properties"].get("edits").is_none());
        assert!(request.user.contains(&preview.text()));
        assert!(!request.user.contains("Quantity"));
        assert!(!request.user.contains("Attachment"));
        assert_eq!(
            request.user.contains("условия поставки"),
            task == Task::Search
        );
        if task == Task::Translate {
            assert!(request.system.contains("English"));
            assert!(request.user.contains("английский"));
        }
        let edit = r#"{"answer":"ok","edits":[{"op":"set_text","at":"1/1","text":"changed"}]}"#;
        assert!(Proposal::read(&document, &context, edit, Russian).is_err());
        let reply = r#"{"answer":"Delivery report [1/1]"}"#;
        let answer = Proposal::read(&document, &context, reply, Russian).unwrap();
        assert!(answer.cited.has_places());
        assert!(answer.suggestions.is_empty());
    }
    assert!(preview.is_editable);
    assert_eq!(document.revision(), revision);
}

#[test]
fn search_uses_the_topic_without_the_previous_draft_or_template() {
    let mut reading = Reading {
        task: Some(Task::Search),
        topic: "   ".into(),
        ..Default::default()
    };
    assert!(reading.instruction(English).is_none());
    reading.topic = "  refund terms  ".into();
    assert_eq!(reading.query("private draft"), "refund terms");
    let text = reading.instruction(English).unwrap();
    assert!(text.contains("refund terms") && text.contains("source address"));
    assert!(!text.contains("private draft"));
    reading.close();
    assert_eq!(reading.query("private draft"), "private draft");
}

#[test]
fn button_prepares_a_question_and_only_explicit_send_requests_the_model() {
    let document = selected_line();
    let context = Context::of_selection(&document).unwrap();
    let preview = Preview {
        key: (document.id(), document.revision(), context.scope.clone()),
        text: context.text(),
        context: Ok(Arc::new(context)),
    };
    let connection = Connection {
        is_external: true,
        protocol: String::new(),
        address: "https://example.invalid/v1".into(),
        model: "test".into(),
    };
    let mut talk = Talk {
        instruction: "черновик".into(),
        ..Default::default()
    };
    let mut stage = Stage::new(480., 840.);
    let kit = Kit::new(Russian);
    let mut frame = |stage: &mut Stage, events| {
        let mut output = Vec::new();
        stage.frame(events, |ui| {
            compose::show(
                ui,
                &kit,
                DocumentKind::Pdf,
                &mut talk,
                Some(&preview),
                &connection,
                &mut output,
            )
        });
        output
    };
    assert!(frame(&mut stage, Vec::new()).is_empty());
    let button = stage.find("Тезисы").unwrap().center();
    assert!(frame(&mut stage, click(button.x, button.y)).is_empty());
    assert!(frame(&mut stage, Vec::new()).is_empty());
    assert!(stage.text().contains("Delivery report"));
    assert!(!stage.text().contains("черновик"));
    let send = stage.find("Отправить на example.invalid").unwrap().center();
    let actions = frame(&mut stage, click(send.x, send.y));
    assert!(matches!(
        actions.as_slice(),
        [Request::Assistant(Step::Ask)]
    ));
    assert!(!talk.wants_all);
    assert_eq!(talk.instruction, "черновик");
}
