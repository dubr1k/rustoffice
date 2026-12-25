//! Имена редактируемых полей в доступном представлении панели PDF.

use super::{Page, review};
use egui::accesskit::Role;
use ro_i18n::Language;
use ro_pdf::{Annotation, AnnotationId, AnnotationKind, OcrLayer, OcrWord, Rect};
use ro_pdf_view::{PdfView, Review};
use ro_stage::Stage;
use ro_view_kit::Kit;

fn fields(stage: &Stage) -> Vec<&str> {
    let mut names: Vec<_> = stage
        .accessibility()
        .unwrap()
        .nodes
        .iter()
        .filter(|(_, n)| matches!(n.role(), Role::TextInput | Role::MultilineTextInput))
        .map(|(_, n)| n.label().unwrap_or_default())
        .collect();
    names.sort();
    names
}

#[test]
fn populated_annotation_and_stamp_have_distinct_names() {
    let mut stage = Stage::new(380.0, 480.0);
    stage.ctx.enable_accesskit();
    let mut page = Page::default();
    let place = (ro_session::DocumentId::next(), 0);
    for (kind, title) in [
        (AnnotationKind::Note, "Текст пометки"),
        (AnnotationKind::Stamp, "Описание изображения"),
    ] {
        let mark = Annotation {
            id: AnnotationId(1),
            kind,
            rect: Rect::new(5.0, 10.0, 30.0, 50.0),
            contents: "Сверено".to_owned(),
            author: String::new(),
            color: [0; 3],
            body: ro_pdf::Body::Plain,
            origin: None,
        };
        stage.frame(Vec::new(), |ui| {
            page.annotation(
                ui,
                Language::Russian,
                place,
                Some(&mark),
                &mut super::image::Preview {
                    page: &ro_pdf::Page::blank(300., 400.),
                    view: None,
                    editable: true,
                },
                &mut Vec::new(),
            )
        });
        assert_eq!(fields(&stage), [title]);
    }
}

#[test]
fn ocr_review_identifies_each_word_even_when_the_values_match() {
    let mut stage = Stage::new(380.0, 480.0);
    stage.ctx.enable_accesskit();
    let mut view = PdfView::default();
    let word = |x| OcrWord {
        text: "50".to_owned(),
        rect: Rect::new(x, 10.0, 35.0, 12.0),
        confidence: 88.0,
        corrected: false,
        line: 0,
    };
    view.review = Some(Review {
        page: 0,
        word: None,
        layer: OcrLayer {
            region: Rect::new(0.0, 0.0, 195.0, 70.0),
            language: "eng".to_owned(),
            words: vec![word(15.0), word(70.0)],
            turns: 0,
        },
    });
    let kit = Kit::new(Language::English);
    stage.frame(Vec::new(), |ui| {
        review(ui, &kit, &mut view, &mut Vec::new())
    });
    assert_eq!(
        fields(&stage),
        ["Recognized word 1 of 2", "Recognized word 2 of 2"]
    );
}

#[test]
fn selected_words_can_be_corrected_after_confirmation() {
    let mut stage = Stage::new(380.0, 480.0);
    stage.ctx.enable_accesskit();
    let mut page = ro_pdf::Page::blank(200., 100.);
    let rect = Rect::new(15., 10., 35., 12.);
    page.ocr.push(OcrLayer {
        region: rect,
        words: vec![OcrWord {
            text: "105".into(),
            rect,
            confidence: 99.,
            corrected: true,
            line: 0,
        }],
        ..Default::default()
    });
    let mut session = ro_pdf::PdfSession::new(ro_pdf::Document {
        pages: vec![page],
        ..Default::default()
    });
    session.select(ro_pdf::Selection {
        region: Some(rect),
        ..Default::default()
    });
    let mut words = super::words::Words::default();
    let kit = Kit::new(Language::English);
    stage.frame(Vec::new(), |ui| {
        words.show(ui, &kit, &session, &mut Vec::new());
    });
    assert_eq!(fields(&stage), ["Recognized word 1 “105”"]);
}

#[test]
fn form_icons_toggle_the_named_tool_in_a_narrow_panel() {
    use egui::accesskit::Toggled;
    use ro_pdf_view::BlankTool;

    for language in Language::ALL {
        let mut stage = Stage::new(220., 360.);
        stage.ctx.enable_accesskit();
        ro_view_kit::apply(&stage.ctx, &ro_view_kit::Colors::light());
        let mut view = PdfView::default();
        for (tool, title) in [
            (BlankTool::Text, language.pick("Текст", "Text")),
            (BlankTool::Check, language.pick("Галочка", "Check mark")),
            (BlankTool::Cross, language.pick("Крестик", "Cross")),
        ] {
            for active in [false, true] {
                stage.frame(vec![], |ui| {
                    super::fill(ui, language, &mut view, &mut Vec::new());
                });
                let (_, node) = stage
                    .accessibility()
                    .unwrap()
                    .nodes
                    .iter()
                    .find(|(_, n)| n.role() == Role::Button && n.label() == Some(title))
                    .unwrap();
                assert_eq!(
                    node.toggled(),
                    Some(if active {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                );
                let bounds = node.bounds().unwrap();
                assert!(bounds.x0 >= 0. && bounds.x1 <= 220., "{title} {bounds:?}");
                let x = bounds.x0 as f32 + 14.;
                let y = ((bounds.y0 + bounds.y1) / 2.) as f32;
                assert!(x < stage.find(title).unwrap().left());
                stage.frame(ro_stage::click(x, y), |ui| {
                    super::fill(ui, language, &mut view, &mut Vec::new());
                });
                assert_eq!(view.blank_tool, (!active).then_some(tool));
            }
        }
    }
}
