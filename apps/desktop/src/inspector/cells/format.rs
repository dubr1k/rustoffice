//! Положение текста и границы ячеек.

use egui::{Align, Layout, Ui, vec2};
use ro_i18n::Language;
use ro_sheets::{SheetsSession, VerticalAlign};
use ro_shell::Action;
use ro_shell::actions::CellAction;
use ro_view_kit::Kit;

use super::heading;
use crate::borders;
use crate::request::Request;

pub(super) fn show(ui: &mut Ui, kit: &Kit, session: &SheetsSession, output: &mut Vec<Request>) {
    let language = kit.language;
    let format = session.model().format(session.selection().key());
    let mut run = |action: CellAction| output.push(Action::from(action).into());
    heading(ui, language.pick("Положение текста", "Text position"));
    ui.horizontal(|ui| {
        for (align, name) in [
            (VerticalAlign::Top, language.pick("Сверху", "Top")),
            (
                VerticalAlign::Center,
                language.pick("По середине", "Middle"),
            ),
            (VerticalAlign::Bottom, language.pick("Снизу", "Bottom")),
        ] {
            let is_on = format.vertical == align;
            if ui.selectable_label(is_on, name).clicked() && !is_on {
                run(CellAction::Vertical(align));
            }
        }
    });
    let mut wrap = format.wrap;
    let label = language.pick("Переносить текст", "Wrap text");
    if ui.checkbox(&mut wrap, label).changed() {
        run(CellAction::Wrap);
    }
    heading(ui, language.pick("Границы", "Borders"));
    borders::picker(ui, kit);
    border_buttons(ui, language, run);
}

fn border_buttons(ui: &mut Ui, language: Language, mut run: impl FnMut(CellAction)) {
    let line = borders::current(ui.ctx());
    let spacing = 6.;
    let width = ((ui.available_width() - spacing) / 2.).floor();
    let row = Layout::left_to_right(Align::Center).with_main_align(Align::Min);
    let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
    for pair in borders::choices(language, line).chunks(2) {
        ui.allocate_ui_with_layout(size, row, |ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            if width < 116. {
                ui.spacing_mut().button_padding.x = 5.;
            }
            for &choice @ (_, sides, line) in pair {
                if borders::button(ui, choice, width).clicked() {
                    run(CellAction::Borders { sides, line });
                }
            }
        });
    }
}

#[test]
fn border_buttons_fit_diagrams_and_labels() {
    use ro_view_kit::Colors;
    for width in [220., 274.] {
        let mut stage = ro_stage::Stage::new(width, 180.);
        stage.ctx.enable_accesskit();
        for colors in [Colors::light(), Colors::dark(), Colors::contrast()] {
            ro_view_kit::apply(&stage.ctx, &colors);
            for language in [Language::Russian, Language::English] {
                stage.frame(vec![], |ui| border_buttons(ui, language, |_| {}));
                let tree = stage.accessibility().unwrap();
                for (name, ..) in borders::choices(language, borders::current(&stage.ctx)) {
                    let (_, node) = tree
                        .nodes
                        .iter()
                        .find(|(_, n)| n.label() == Some(name))
                        .unwrap();
                    let rect = node.bounds().unwrap();
                    let text = stage.text_shape(name).unwrap();
                    let ink = text.visual_bounding_rect();
                    assert!(
                        (25. ..=35.).contains(&(f64::from(ink.left()) - rect.x0))
                            && rect.x1 - f64::from(ink.right()) >= 3.,
                        "{name} {ink:?} in {rect:?}"
                    );
                    assert!(!text.galley.elided && text.galley.rows.len() == 1, "{name}");
                    assert!(
                        rect.x0 >= 0. && rect.x1 <= f64::from(width) && rect.y1 <= 180.,
                        "{name} {rect:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn clicking_the_diagram_applies_the_named_border() {
    let mut stage = ro_stage::Stage::new(274., 180.);
    stage.ctx.enable_accesskit();
    ro_view_kit::apply(&stage.ctx, &ro_view_kit::Colors::light());
    let language = Language::Russian;
    stage.frame(vec![], |ui| border_buttons(ui, language, |_| {}));
    for (name, sides, line) in borders::choices(language, borders::current(&stage.ctx)) {
        let rect = stage
            .accessibility()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(name))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let click = ro_stage::click(rect.x0 as f32 + 15., ((rect.y0 + rect.y1) / 2.) as f32);
        let mut actions = Vec::new();
        stage.frame(click, |ui| {
            border_buttons(ui, language, |action| actions.push(action))
        });
        assert_eq!(actions, [CellAction::Borders { sides, line }], "{name}");
    }
}
