//! Вид фигуры: форма, заливка и контур.

use egui::{ComboBox, DragValue, Popup, RichText, Ui};
use ro_i18n::Language;
use ro_sheets::figures::EMU;
use ro_sheets::shapes::{ArrowKind, Color, Dash, Fill, Geometry, Line, Look, Theme};
use ro_view_kit::{shape_gallery, shape_name};

use super::figure::LookEdit;
use super::{grid, heading};
use crate::toolbar::fraction;

/// Чей вид показывает панель.
pub(super) struct Subject<'a> {
    pub geometry: &'a Geometry,
    pub look: &'a Look,
    pub is_line: bool,
    /// Можно ли выбрать другую форму.
    pub has_form: bool,
}

pub(super) fn show(
    ui: &mut Ui,
    language: Language,
    theme: &Theme,
    shape: &Subject<'_>,
    output: &mut Vec<LookEdit>,
) {
    heading(ui, language.pick("Вид", "Style"));
    grid(ui, "look", |ui| {
        if shape.has_form {
            geometry(ui, language, shape.geometry, output);
        }
        if !shape.is_line {
            fill(ui, language, theme, &shape.look.fill, output);
        }
        outline(ui, language, theme, shape, output);
    });
}

fn geometry(ui: &mut Ui, language: Language, geometry: &Geometry, output: &mut Vec<LookEdit>) {
    label(ui, language.pick("Форма", "Shape"));
    let current = geometry.name();
    let name = current.and_then(|name| shape_name(name, language));
    let name = name.unwrap_or(language.pick("Своя", "Custom"));
    let button = ui.add(egui::Button::new(name).right_text("▾"));
    Popup::menu(&button).show(|ui| {
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .min_scrolled_height(360.0)
            .show(ui, |ui| {
                if let Some(name) = shape_gallery(ui, language, current, false) {
                    output.push(LookEdit::Geometry(name));
                    ui.close();
                }
            });
    });
    ui.end_row();
}

fn fill(ui: &mut Ui, language: Language, theme: &Theme, fill: &Fill, output: &mut Vec<LookEdit>) {
    let title = language.pick("Заливка", "Fill");
    label(ui, title);
    ui.horizontal(|ui| {
        let none = language.pick("Без заливки", "No fill");
        let current = fill.color().map(|color| color.opaque(theme));
        if let Some(picked) = color(ui, language, theme, current, (title, none)) {
            output.push(LookEdit::Fill(picked.map_or(Fill::None, Fill::Solid)));
        }
        let kind = match fill {
            Fill::Gradient(_) => language.pick("градиент", "gradient"),
            Fill::Picture { .. } => language.pick("изображение", "picture"),
            Fill::Pattern { .. } => language.pick("узор", "pattern"),
            _ => "",
        };
        if !kind.is_empty() {
            label(ui, kind);
        }
    });
    ui.end_row();
}

fn outline(
    ui: &mut Ui,
    language: Language,
    theme: &Theme,
    shape: &Subject<'_>,
    output: &mut Vec<LookEdit>,
) {
    let line = &shape.look.line;
    let title = language.pick("Контур", "Outline");
    label(ui, title);
    ui.horizontal(|ui| {
        let none = language.pick("Без контура", "No outline");
        let current = line.fill.color().map(|color| color.opaque(theme));
        if let Some(picked) = color(ui, language, theme, current, (title, none)) {
            output.push(LookEdit::Line(picked.map_or(Fill::None, Fill::Solid)));
        }
        let mut width = line.width as f64 / EMU;
        let before = width;
        let field = DragValue::new(&mut width)
            .update_while_editing(false)
            .range(0.0..=100.0)
            .speed(0.05)
            .max_decimals(2)
            .suffix(language.pick(" пт", " pt"))
            .custom_formatter(|value, _| fraction(value, language))
            .custom_parser(|text| {
                let digits = text.trim_end_matches(|c: char| c.is_alphabetic() || c == ' ');
                digits.replace(',', ".").trim().parse().ok()
            });
        let field = ui.add(field);
        let field = field.on_hover_text(language.pick("Толщина", "Weight"));
        if (field.drag_stopped() || field.lost_focus()) && (width - before).abs() > 0.004 {
            let width = (width * EMU).round() as i64;
            output.push(LookEdit::Width(width));
        }
    });
    ui.end_row();
    label(ui, language.pick("Штрих", "Dash"));
    ComboBox::from_id_salt("dash")
        .selected_text(dash_name(line.dash, language))
        .show_ui(ui, |ui| {
            for dash in DASHES {
                let is_on = dash == line.dash;
                if ui
                    .selectable_label(is_on, dash_name(dash, language))
                    .clicked()
                {
                    output.push(LookEdit::Dash(dash));
                }
            }
        });
    ui.end_row();
    if shape.is_line {
        arrows(ui, language, line, output);
    }
}

const DASHES: [Dash; 6] = [
    Dash::Solid,
    Dash::SystemDot,
    Dash::SystemDash,
    Dash::Dash,
    Dash::DashDot,
    Dash::LongDash,
];

fn dash_name(dash: Dash, language: Language) -> &'static str {
    match dash {
        Dash::Solid => language.pick("Сплошной", "Solid"),
        Dash::SystemDot | Dash::Dot => language.pick("Точки", "Dots"),
        Dash::SystemDash => language.pick("Короткий", "Short dash"),
        Dash::Dash => language.pick("Средний", "Dash"),
        Dash::LongDash => language.pick("Длинный", "Long dash"),
        _ => language.pick("Штрих с точкой", "Dash dot"),
    }
}

fn arrows(ui: &mut Ui, language: Language, line: &Line, output: &mut Vec<LookEdit>) {
    let ends = [line.head, line.tail].map(|arrow| arrow.map(|arrow| arrow.kind));
    let kinds = [
        (None, language.pick("Нет", "None")),
        (Some(ArrowKind::Triangle), language.pick("Стрелка", "Arrow")),
        (
            Some(ArrowKind::Open),
            language.pick("Открытая", "Open arrow"),
        ),
        (Some(ArrowKind::Oval), language.pick("Круг", "Circle")),
        (Some(ArrowKind::Diamond), language.pick("Ромб", "Diamond")),
        (Some(ArrowKind::Stealth), language.pick("Острая", "Stealth")),
    ];
    let titles = [
        language.pick("Начало", "Start"),
        language.pick("Конец", "End"),
    ];
    for (at, title) in titles.into_iter().enumerate() {
        label(ui, title);
        let current = kinds.iter().find(|(kind, _)| *kind == ends[at]);
        ComboBox::from_id_salt(title)
            .selected_text(current.map_or("", |(_, name)| name))
            .show_ui(ui, |ui| {
                for (kind, name) in kinds {
                    if ui.selectable_label(kind == ends[at], name).clicked() {
                        let mut next = ends;
                        next[at] = kind;
                        output.push(LookEdit::Arrows(next[0], next[1]));
                    }
                }
            });
        ui.end_row();
    }
}

pub(super) fn label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).weak());
}

/// Цвет с палитрой темы. Возвращает `Some(None)`, если цвет убрали.
pub(super) fn color(
    ui: &mut Ui,
    language: Language,
    theme: &Theme,
    current: Option<[u8; 3]>,
    (title, none): (&str, &str),
) -> Option<Option<Color>> {
    let mut picked = None;
    let size = egui::vec2(44.0, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        let value = match current {
            Some([r, g, b]) => format!("{title}: #{r:02X}{g:02X}{b:02X}"),
            None => format!("{title}: {none}"),
        };
        egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, value)
    });
    let visuals = ui.style().interact(&response);
    let painter = ui.painter();
    match current {
        Some(color) => {
            painter.rect_filled(rect, 4.0, ro_view_kit::rgb(color));
        }
        None => {
            let ends = [rect.left_bottom(), rect.right_top()];
            painter.line_segment(ends, egui::Stroke::new(1.5, egui::Color32::RED));
        }
    }
    let line = egui::Stroke::new(1.0, visuals.fg_stroke.color);
    painter.rect_stroke(rect, 4.0, line, egui::StrokeKind::Inside);
    egui::Popup::menu(&response).show(|ui| {
        if let Some(color) = crate::swatches::themed(ui, language, theme) {
            picked = Some(Some(color));
            ui.close();
        }
        if ui.button(none).clicked() {
            picked = Some(None);
        }
    });
    picked
}
