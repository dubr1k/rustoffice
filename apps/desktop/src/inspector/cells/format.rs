//! Положение текста и границы ячеек.

use egui::{Align, Layout, Ui, vec2};
use ro_i18n::Language;
use ro_sheets::{CellFormat, SheetsSession, VerticalAlign};
use ro_shell::Action;
use ro_shell::actions::CellAction;
use ro_view_kit::{Icon, Kit, illustrated_check};

use super::heading;
use crate::borders;
use crate::request::Request;

pub(super) fn show(ui: &mut Ui, kit: &Kit, session: &SheetsSession, output: &mut Vec<Request>) {
    let language = kit.language;
    let format = session.model().format(session.selection().key());
    let mut run = |action: CellAction| output.push(Action::from(action).into());
    heading(ui, language.pick("Положение текста", "Text position"));
    let mut align = format.vertical;
    let positions = crate::buttons::vertical(
        language,
        [
            VerticalAlign::Top,
            VerticalAlign::Center,
            VerticalAlign::Bottom,
        ],
    );
    if crate::buttons::strip(ui, &mut align, positions) {
        run(CellAction::Vertical(align));
    }
    // Отступ стоит рядом с переносом, чтобы панель не росла в высоту.
    ui.horizontal(|ui| {
        let mut wrap = format.wrap;
        let label = language.pick("Переносить текст", "Wrap text");
        if illustrated_check(ui, &mut wrap, Icon::Wrap, label).changed() {
            run(CellAction::Wrap);
        }
        let indent = format.shown_indent();
        let less = language.pick("Уменьшить отступ", "Decrease indent");
        let more = language.pick("Увеличить отступ", "Increase indent");
        for (sign, hint, is_enabled, is_more) in [
            ("←", less, indent > 0, false),
            ("→", more, indent < CellFormat::MAX_INDENT, true),
        ] {
            let button = ui.add_enabled(is_enabled, crate::buttons::pill(sign));
            button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, is_enabled, hint));
            let hint = format!("{hint}: {indent}");
            if button.on_hover_text(hint).clicked() {
                run(CellAction::Indent { more: is_more });
            }
        }
    });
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

#[test]
fn text_position_fits_a_narrow_inspector_and_accepts_icon_and_caption_clicks() {
    use egui::accesskit::{Role, Toggled};
    use ro_calc::{Cell, CellKey};
    use ro_sheets::{Selection, Workbook};
    use ro_shell::Command;

    for language in [Language::Russian, Language::English] {
        let kit = Kit::without_fonts(language);
        let mut stage = ro_stage::Stage::new(220., 420.);
        stage.ctx.enable_accesskit();
        ro_view_kit::apply(&stage.ctx, &kit.colors);
        let book = Workbook::with_sheet("A").unwrap();
        let key = CellKey::new(book.first_sheet().unwrap(), Cell::default());
        let mut session = SheetsSession::new(book);
        session.select(Selection::cell(key));
        let positions = [
            (VerticalAlign::Top, language.pick("Сверху", "Top")),
            (VerticalAlign::Center, language.pick("Посередине", "Middle")),
            (VerticalAlign::Bottom, language.pick("Снизу", "Bottom")),
        ];
        let wrap = language.pick("Переносить текст", "Wrap text");
        for (next, target) in positions {
            stage.frame(vec![], |ui| show(ui, &kit, &session, &mut Vec::new()));
            let tree = stage.accessibility().unwrap();
            let current = session.model().format(key).vertical;
            let mut right = 0.;
            let mut top = None;
            let mut clicks = Vec::new();
            for (align, name) in positions {
                // «Сверху» и «Снизу» есть и у границ, но там это обычные кнопки.
                let (_, node) = tree
                    .nodes
                    .iter()
                    .find(|(_, n)| {
                        n.role() == Role::Button && n.label() == Some(name) && n.toggled().is_some()
                    })
                    .unwrap();
                let state = if align == current {
                    Toggled::True
                } else {
                    Toggled::False
                };
                assert_eq!(node.toggled(), Some(state), "{name}");
                let rect = node.bounds().unwrap();
                assert_eq!(*top.get_or_insert(rect.y0), rect.y0, "{name}");
                assert!(rect.x0 >= right && rect.x1 <= 220., "{name} {rect:?}");
                right = rect.x1;
                let caption = stage.find(name).unwrap();
                assert!(
                    f64::from(caption.left()) >= rect.x0
                        && f64::from(caption.right()) <= rect.x1
                        && f64::from(caption.top()) > rect.y0 + 24.
                        && f64::from(caption.bottom()) <= rect.y1,
                    "{name} {caption:?} in {rect:?}"
                );
                if name == target {
                    let icon = egui::pos2(((rect.x0 + rect.x1) / 2.) as f32, rect.y0 as f32 + 17.);
                    clicks.push((icon, CellAction::Vertical(next)));
                    clicks.push((caption.center(), CellAction::Vertical(next)));
                }
            }
            if next == VerticalAlign::Top {
                let (_, node) = tree
                    .nodes
                    .iter()
                    .find(|(_, n)| n.role() == Role::CheckBox && n.label() == Some(wrap))
                    .unwrap();
                let rect = node.bounds().unwrap();
                let icon = egui::pos2(rect.x1 as f32 - 9., ((rect.y0 + rect.y1) / 2.) as f32);
                clicks.push((icon, CellAction::Wrap));
                clicks.push((stage.find(wrap).unwrap().center(), CellAction::Wrap));
            }
            for (point, expected) in clicks {
                let mut out = Vec::new();
                stage.frame(ro_stage::click(point.x, point.y), |ui| {
                    show(ui, &kit, &session, &mut out)
                });
                let [Request::Command(Command::Edit(Action::Cells(actual)))] = out.as_slice()
                else {
                    panic!("Ожидалась одна команда для {expected:?} в {point:?}");
                };
                assert_eq!(actual, &expected, "{point:?}");
            }
            let tx = session
                .model()
                .restyle(session.selection(), |f| f.vertical = next)
                .unwrap();
            session.commit(tx).unwrap();
        }
    }
}
