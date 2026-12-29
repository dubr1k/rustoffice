//! Вид линии для границ ячеек. Выбор общий для панели команд и панели свойств
//! и к документу не относится.

use egui::{Atom, Button, ComboBox, Context, Id, IdSalt, Response, Sense, Shape, Stroke, Ui, vec2};
use ro_i18n::Language;
use ro_sheets::{BorderLine, BorderSides, CellBorder};
use ro_sheets_view::border_line;
use ro_view_kit::{Kit, rgb};

use crate::swatches;

const LINES: [BorderLine; 7] = [
    BorderLine::Thin,
    BorderLine::Medium,
    BorderLine::Thick,
    BorderLine::Dashed,
    BorderLine::Dotted,
    BorderLine::Hair,
    BorderLine::Double,
];

fn id() -> Id {
    Id::unique("cell border line")
}

pub fn current(ctx: &Context) -> CellBorder {
    let known = ctx.data(|data| data.get_temp(id()));
    known.unwrap_or(CellBorder::THIN)
}

type Choice = (&'static str, BorderSides, Option<CellBorder>);

pub fn choices(language: Language, line: CellBorder) -> [Choice; 8] {
    use BorderSides::{All, Bottom, Inside, Left, Outline, Right, Top};
    let line = Some(line);
    [
        (language.pick("Все", "All"), All, line),
        (language.pick("Убрать", "None"), All, None),
        (language.pick("Внешние", "Outside"), Outline, line),
        (language.pick("Внутренние", "Inside"), Inside, line),
        (language.pick("Сверху", "Top"), Top, line),
        (language.pick("Снизу", "Bottom"), Bottom, line),
        (language.pick("Слева", "Left"), Left, line),
        (language.pick("Справа", "Right"), Right, line),
    ]
}

/// Одна схема для кнопок Sheets и флажков таблицы Writer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BorderGrid {
    All,
    Clear,
    Outline,
    Inside,
    Top,
    Bottom,
    Left,
    Right,
    Horizontal,
    Vertical,
}

pub fn button(ui: &mut Ui, (name, sides, line): Choice, width: f32) -> Response {
    let grid = match sides {
        BorderSides::All if line.is_none() => BorderGrid::Clear,
        BorderSides::All => BorderGrid::All,
        BorderSides::Outline => BorderGrid::Outline,
        BorderSides::Inside => BorderGrid::Inside,
        BorderSides::Top => BorderGrid::Top,
        BorderSides::Bottom => BorderGrid::Bottom,
        BorderSides::Left => BorderGrid::Left,
        BorderSides::Right => BorderGrid::Right,
    };
    grid.button(ui, name, width, None)
}

impl BorderGrid {
    pub fn selectable(self, ui: &mut Ui, name: &str, active: bool) -> Response {
        self.button(ui, name, 0., Some(active))
    }

    fn button(self, ui: &mut Ui, name: &str, width: f32, active: Option<bool>) -> Response {
        let grid = IdSalt::new("border grid");
        let icon = Atom::custom(grid, vec2(18., 18.));
        let button = Button::new((icon, name)).gap(6.).min_size(vec2(width, 30.));
        let button = match active {
            Some(active) => button.selected(active),
            None => button,
        };
        let button = crate::buttons::center_captions(ui, |ui| button.atom_ui(ui));
        if let Some(rect) = button.rect(grid) {
            self.paint(ui, &button.response, rect);
        }
        button.response
    }

    pub fn checkbox(self, ui: &mut Ui, value: &mut bool, name: &str) -> Response {
        let size = vec2(18., 18.);
        let icon = Atom::custom(IdSalt::new("border grid"), size);
        let response = ui.checkbox(value, (name, icon));
        let center = response.rect.right_center() - vec2(size.x / 2., 0.);
        self.paint(ui, &response, egui::Rect::from_center_size(center, size));
        response
    }

    fn paint(self, ui: &Ui, response: &Response, rect: egui::Rect) {
        use BorderGrid::{Bottom, Horizontal, Left, Right, Top, Vertical};
        let rect = rect.shrink(1.);
        let edges = [
            (Top, [rect.left_top(), rect.right_top()]),
            (Bottom, [rect.left_bottom(), rect.right_bottom()]),
            (Left, [rect.left_top(), rect.left_bottom()]),
            (Right, [rect.right_top(), rect.right_bottom()]),
            (Vertical, [rect.center_top(), rect.center_bottom()]),
            (Horizontal, [rect.left_center(), rect.right_center()]),
        ];
        let color = ui.style().interact(response).fg_stroke.color;
        let guide = Stroke::new(1., color.gamma_multiply(0.42));
        for (edge, ends) in edges {
            let inside = matches!(edge, Horizontal | Vertical);
            let active = match self {
                Self::All => true,
                Self::Outline => !inside,
                Self::Inside => inside,
                _ => self == edge,
            };
            if active {
                ui.painter().line_segment(ends, (2., color));
            } else {
                ui.painter()
                    .extend(Shape::dashed_line(&ends, guide, 2., 1.5));
            }
        }
        if self == Self::Clear {
            ui.painter().line_segment(
                [rect.left_bottom(), rect.right_top()],
                (2., ui.visuals().error_fg_color),
            );
        }
    }
}

fn name(line: BorderLine, language: Language) -> &'static str {
    match line {
        BorderLine::Medium => language.pick("Средняя", "Medium"),
        BorderLine::Thick => language.pick("Толстая", "Thick"),
        BorderLine::Dashed => language.pick("Штрихи", "Dashed"),
        BorderLine::Dotted => language.pick("Точки", "Dotted"),
        BorderLine::Hair => language.pick("Волосная", "Hairline"),
        BorderLine::Double => language.pick("Двойная", "Double"),
        _ => language.pick("Тонкая", "Thin"),
    }
}

/// Выбор вида и цвета линии.
pub fn picker(ui: &mut Ui, kit: &Kit) {
    let language = kit.language;
    let mut border = current(ui.ctx());
    let before = border;
    ui.horizontal(|ui| {
        ComboBox::from_id_salt("border line")
            .width(100.0)
            .selected_text(name(border.line, language))
            .show_ui(ui, |ui| {
                for line in LINES {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(36.0, 16.0), Sense::hover());
                        let ends = [rect.left_center(), rect.right_center()];
                        border_line(ui.painter(), ends, CellBorder { line, ..border }, kit);
                        ui.selectable_value(&mut border.line, line, name(line, language));
                    });
                }
            })
            .response
            .accessible_name(language.pick("Стиль линии границы", "Border line style"));
        let title = language.pick("Цвет линии", "Line color");
        let color = border.color.map_or(kit.colors.text, rgb);
        ui.menu_button(egui::RichText::new("■").color(color), |ui| {
            if let Some(color) = swatches::plain(ui, language, 4) {
                border.color = Some(color);
                ui.close();
            }
            if ui.button(language.pick("Авто", "Automatic")).clicked() {
                border.color = None;
                ui.close();
            }
        })
        .response
        .on_hover_text(title);
    });
    if border != before {
        ui.data_mut(|data| data.insert_temp(id(), border));
    }
}
