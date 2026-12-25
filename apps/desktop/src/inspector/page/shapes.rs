//! Фигуры в выбранной области страницы.

use egui::{ComboBox, Slider, Ui};
use ro_i18n::{Language, tr};
use ro_pdf::PdfSession;
use ro_pdf_view::Pen;
use ro_pdf_view::shapes::{Area, Direction, Figure, Unavailable};
use ro_shell::Action;
use ro_shell::actions::PenLine;
use ro_view_kit::{Icon, Kit, illustrated, rgb};

use super::heading;
use crate::request::Request;
use crate::swatches;

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &PdfSession,
    pen: &mut Pen,
    direction: &mut Direction,
    output: &mut Vec<Request>,
) {
    let l = kit.language;
    let area =
        match Area::selected(session) {
            Ok(area) => area,
            Err(Unavailable::NoSelection) => return,
            Err(Unavailable::Protected) => {
                ui.colored_label(kit.colors.warning,l.pick(
                "Здесь может быть область удаления данных. Для фигуры выберите другой участок.",
                "This area may contain a redaction. Select another area for the shape.",
            ));
                return;
            }
        };
    heading(ui, l.pick("Фигуры", "Shapes"));
    ui.horizontal_wrapped(|ui| {
        let title = ui.label(l.pick("Направление", "Direction"));
        ComboBox::from_id_salt("shape direction")
            .selected_text(name(*direction, l))
            .show_ui(ui, |ui| {
                for value in [
                    Direction::Right,
                    Direction::DownRight,
                    Direction::Down,
                    Direction::DownLeft,
                    Direction::Left,
                    Direction::UpLeft,
                    Direction::Up,
                    Direction::UpRight,
                ] {
                    if ui
                        .add(
                            illustrated(arrow(value), name(value, l)).selected(*direction == value),
                        )
                        .clicked()
                    {
                        *direction = value;
                        ui.close();
                    }
                }
            })
            .response
            .labelled_by(title.id);
    });
    let [r, g, b] = pen.color;
    let width = pen.width;
    ui.horizontal_wrapped(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(34., 16.), egui::Sense::hover());
        ui.painter().line_segment(
            [rect.left_center(), rect.right_center()],
            egui::Stroke::new(
                width,
                rgb(pen.color).gamma_multiply(f32::from(pen.opacity) / 100.),
            ),
        );
        ui.label(tr!(
            l,
            "#{r:02X}{g:02X}{b:02X} · {width} пт",
            "#{r:02X}{g:02X}{b:02X} · {width} pt"
        ));
    });
    ui.collapsing(
        l.pick(
            "Цвет, толщина и непрозрачность",
            "Pen color, width and opacity",
        ),
        |ui| {
            if let Some(color) = swatches::plain(ui, l, 8) {
                pen.color = color;
            }
            ui.add(
                Slider::new(&mut pen.width, 0.5..=12.0)
                    .step_by(0.5)
                    .text(l.pick("Толщина, пт", "Width, pt")),
            );
            super::pen::opacity(ui, l, pen);
        },
    );
    let mut small = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding.x = 5.;
        ui.spacing_mut().item_spacing.x = 4.;
        for (kind, icon, label) in [
            (Figure::Oval, Icon::Oval, l.pick("Овал", "Oval")),
            (Figure::Arrow, arrow(*direction), l.pick("Стрелка", "Arrow")),
            (Figure::Line, Icon::Line, l.pick("Линия", "Line")),
        ] {
            let drawn = area.draw(pen, kind, *direction);
            small |= drawn.is_none();
            if ui
                .add_enabled(drawn.is_some(), illustrated(icon, label))
                .clicked()
                && let Some(drawn) = drawn
            {
                let line = PenLine {
                    page: drawn.page,
                    ink: drawn.ink,
                    color: drawn.color,
                    is_more: drawn.is_more,
                };
                output.push(Action::Draw(line).into());
            }
        }
    });
    if small {
        ui.weak(l.pick(
            "Для недоступных фигур увеличьте область или уменьшите толщину пера.",
            "To enable more shapes, select a larger area or decrease the pen width.",
        ));
    }
    ui.weak(l.pick(
        "Фигуры не удаляют данные. Для защиты текста используйте «Отметить к удалению» и сохраните очищенную копию.",
        "Shapes do not remove data. To protect text, use Mark for redaction and save a redacted copy.",
    ));
}

fn arrow(direction: Direction) -> Icon {
    match direction {
        Direction::Right => Icon::Arrow,
        Direction::DownRight => Icon::ArrowDownRight,
        Direction::Down => Icon::ArrowDown,
        Direction::DownLeft => Icon::ArrowDownLeft,
        Direction::Left => Icon::ArrowLeft,
        Direction::UpLeft => Icon::ArrowUpLeft,
        Direction::Up => Icon::ArrowUp,
        Direction::UpRight => Icon::ArrowUpRight,
    }
}

fn name(direction: Direction, l: Language) -> &'static str {
    match direction {
        Direction::Right => l.pick("Вправо", "Right"),
        Direction::DownRight => l.pick("Вправо вниз", "Down and right"),
        Direction::Down => l.pick("Вниз", "Down"),
        Direction::DownLeft => l.pick("Влево вниз", "Down and left"),
        Direction::Left => l.pick("Влево", "Left"),
        Direction::UpLeft => l.pick("Влево вверх", "Up and left"),
        Direction::Up => l.pick("Вверх", "Up"),
        Direction::UpRight => l.pick("Вправо вверх", "Up and right"),
    }
}

#[test]
fn shape_buttons_send_separate_drawings_in_both_languages() {
    use ro_pdf::{Document, Page, Rect, Selection};
    use ro_shell::Command;
    use ro_stage::{Stage, click};
    let mut session = PdfSession::new(Document {
        pages: vec![Page::blank(300., 400.)],
        ..Document::default()
    });
    session.select(Selection {
        region: Some(Rect::new(45., 50., 125., 50.)),
        ..Selection::default()
    });
    for language in [Language::Russian, Language::English] {
        let mut stage = Stage::new(300., 410.);
        let kit = Kit::new(language);
        let mut pen = Pen::default();
        let mut direction = Direction::UpLeft;
        let mut frame = |stage: &mut Stage, events| {
            let mut output = Vec::new();
            stage.frame(events, |ui| {
                show(ui, &kit, &session, &mut pen, &mut direction, &mut output)
            });
            output
        };
        for (label, count) in [
            (language.pick("Овал", "Oval"), 1),
            (language.pick("Стрелка", "Arrow"), 3),
            (language.pick("Линия", "Line"), 1),
        ] {
            frame(&mut stage, Vec::new());
            let center = stage.find(label).unwrap().center();
            let requests = frame(&mut stage, click(center.x, center.y));
            let [Request::Command(Command::Edit(Action::Draw(drawn)))] = requests.as_slice() else {
                panic!("Не создана фигура {label}");
            };
            assert!(!drawn.is_more);
            assert_eq!(drawn.ink.strokes.len(), count);
        }
    }
}
