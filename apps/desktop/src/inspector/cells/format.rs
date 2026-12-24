//! Положение текста и границы ячеек.

use crate::buttons::pill;
use egui::Ui;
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
    ui.horizontal_wrapped(|ui| {
        // При обычной ширине инспектора оставляем по четыре команды в ряду.
        ui.spacing_mut().button_padding.x = 9.;
        ui.spacing_mut().item_spacing.x = 5.;
        for (name, sides, line) in borders::choices(language, line) {
            if ui.add(pill(name)).clicked() {
                run(CellAction::Borders { sides, line });
            }
        }
    });
}

#[test]
fn border_buttons_wrap_without_clipping_labels() {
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
