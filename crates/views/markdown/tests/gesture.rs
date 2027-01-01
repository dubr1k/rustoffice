//! Дробные шаги не должны оставлять в атласе отдельный растр
//! одних и тех же знаков для каждой сотой доли пункта.
use egui::{Context, Event, Pos2, RawInput, Rect, pos2, vec2};
use ro_i18n::Language;
use ro_markdown::{MarkdownSession, Source};
use ro_markdown_view::{MarkdownView, Mode};
use ro_view_kit::Kit;

#[test]
fn continuous_zoom_bounds_glyph_variants_and_finishes_at_exact_size() {
    let source = "Скорость ABC abc 1234567890 алфавит БВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ\n".repeat(90);
    let mut session = MarkdownSession::new(Source::new(&source));
    let mut view = MarkdownView::new(Mode::Source);
    let mut kit = Kit::new(Language::Russian);
    let ctx = Context::default();
    let mut frame = |time: f64, zoom: f32, delta: f32| {
        let events = if delta == 1. {
            vec![]
        } else {
            vec![Event::PointerMoved(pos2(340., 300.)), Event::Zoom(delta)]
        };
        let input = RawInput {
            time: Some(time),
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 620.))),
            max_texture_side: Some(4096),
            ..RawInput::default()
        };
        let mut frame = ctx.run_ui(input, |ui| {
            let shown = view.show(ui, &mut kit, &mut session, zoom, true, None);
            assert!(shown.error.is_none());
        });
        frame.textures_delta.clear();
        frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains("ABC") => {
                    Some(t.galley.job.sections[0].format.font_id.size)
                }
                _ => None,
            })
            .next()
            .unwrap()
    };
    let initial = frame(0., 1., 1.);
    let mut sizes = std::collections::BTreeSet::new();
    let mut previous = 1.;
    for i in 1..=60 {
        let zoom = 1. + i as f32 * 0.0061;
        let size = frame(i as f64 / 120., zoom, zoom / previous);
        sizes.insert(size.to_bits());
        previous = zoom;
    }
    let final_size = frame(0.7, previous, 1.);
    let dimensions = ctx.fonts(|f| f.font_image_resolution());
    assert!((final_size - initial * previous).abs() < 0.001);
    assert_eq!(session.model().text(), source);
    assert!(
        sizes.len() <= 16,
        "{} variants, atlas {dimensions:?}",
        sizes.len()
    );
}

#[test]
fn continuous_zoom_keeps_the_anchor_and_does_not_consume_the_next_edit() {
    use ro_stage::click;
    let text = (0..100)
        .map(|i| format!("Текст{i:03}\n\n"))
        .collect::<String>();
    for mode in [Mode::Source, Mode::Split, Mode::Preview, Mode::Visual] {
        let mut session = MarkdownSession::new(Source::new(&text));
        let mut view = MarkdownView::new(mode);
        let mut kit = Kit::new(Language::Russian);
        let ctx = Context::default();
        let mut frame = |time: f64, zoom, events| {
            let input = RawInput {
                time: Some(time),
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 700.))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                view.show(ui, &mut kit, &mut session, zoom, true, None);
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().contains("Текст008") => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap()
        };
        frame(0., 1., vec![]);
        frame(0.1, 1., click(140., 70.));
        let at = frame(0.2, 1., vec![]);
        for (t, zoom, delta) in [
            (0.21, 1.12, 1.12),
            (0.22, 1.247, 1.113),
            (0.23, 1.363, 1.093),
        ] {
            let got = frame(t, zoom, vec![Event::PointerMoved(at), Event::Zoom(delta)]);
            assert!((got.y - at.y).abs() < 7., "{mode:?} {got:?} {at:?}");
        }
        let got = frame(0.34, 1.363, vec![]);
        assert!((got.y - at.y).abs() < 7., "{mode:?} {got:?} {at:?}");
        if mode != Mode::Preview {
            frame(
                0.35,
                1.37,
                vec![Event::PointerMoved(at), Event::Zoom(1.005)],
            );
            frame(
                0.36,
                1.38,
                vec![Event::PointerMoved(at), Event::Zoom(1.007)],
            );
            frame(0.37, 1.38, vec![Event::Text("Э".into())]);
            assert!(session.model().text().contains('Э'), "{mode:?}");
            assert!(session.undo());
        }
        assert_eq!(session.model().text(), text);
    }
}
