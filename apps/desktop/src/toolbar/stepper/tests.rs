use super::*;
use crate::toolbar::typeface;
use egui::{Align, Event, Layout, Rect, Shape, pos2};
use ro_view_kit::Colors;

#[test]
fn compound_frame_follows_controls_instead_of_the_toolbar_row() {
    for colors in [Colors::dark(), Colors::light(), Colors::contrast()] {
        for height in [38., 34., 30., 28.] {
            for arrows in [true, false] {
                check_frame(&colors, height, arrows);
            }
        }
    }
}

fn check_frame(colors: &Colors, height: f32, arrows: bool) {
    let ctx = egui::Context::default();
    ro_view_kit::apply(&ctx, colors);
    let width = 130. + LIST_WIDTH + if arrows { ARROW_WIDTH } else { 0. };
    for (x, focus, color) in [
        (300., false, colors.border),
        (30., false, colors.weak),
        (140., false, colors.weak),
        (300., true, colors.focus),
    ] {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 150.))),
            focused: true,
            events: vec![Event::PointerMoved(pos2(x, height * 0.5))],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            ui.allocate_ui_with_layout(
                vec2(400., height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_height(height);
                    ui.push_id("font", |ui| {
                        compound(ui, arrows, |ui| {
                            if focus {
                                let id = ui.make_persistent_id("family-entry");
                                ui.memory_mut(|m| m.request_focus(id));
                            }
                            typeface::family(ui, Language::Russian, &[], "Calibri");
                            if arrows {
                                buttons(ui, ["Вверх", "Вниз"]);
                            }
                        });
                    });
                },
            );
        });
        output.textures_delta.clear();
        let frames: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r) if !r.stroke.is_empty() => Some((r.rect, r.stroke.color)),
                _ => None,
            })
            .collect();
        let expected = Rect::from_center_size(pos2(width * 0.5, height * 0.5), vec2(width, 28.));
        assert_eq!(
            frames,
            [(expected, color)],
            "x={x} focus={focus} height={height}"
        );
    }
}

#[test]
fn keyboard_steps_keep_the_list_and_arrows_in_place() {
    let mut stage = ro_stage::Stage::new(340., 120.);
    ro_view_kit::apply(&stage.ctx, &Colors::light());
    let mut value = 11.;
    let mut initial = None;
    for (key, expected) in [
        (None, 11.),
        (Some(egui::Key::ArrowUp), 12.),
        (Some(egui::Key::ArrowUp), 13.),
        (Some(egui::Key::ArrowDown), 12.),
    ] {
        let events = key
            .map(|k| ro_stage::key(k, egui::Modifiers::NONE))
            .unwrap_or_default();
        stage.frame(events, |ui| {
            joined(ui, |ui| {
                let id = ui.make_persistent_id("size-entry");
                if key.is_none() {
                    ui.memory_mut(|m| m.request_focus(id));
                }
                if let Some(size) =
                    typeface::size(ui, Language::Russian, Some(value), 409., FIELD_WIDTH)
                {
                    value = size;
                }
                let (rect, _) = arrows(ui, ["Больше", "Меньше"], "");
                assert_eq!(rect.left(), FIELD_WIDTH + LIST_WIDTH);
            });
        });
        let list = stage.find("▾").expect("список кеглей");
        assert_eq!(list, *initial.get_or_insert(list));
        assert_eq!(value, expected);
    }
}
