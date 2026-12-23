//! Вид линии для границ ячеек. Выбор общий для панели команд и панели свойств
//! и к документу не относится.

use egui::{ComboBox, Context, Id, Sense, Ui, vec2};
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
        (language.pick("Внешние", "Outside"), Outline, line),
        (language.pick("Внутренние", "Inside"), Inside, line),
        (language.pick("Сверху", "Top"), Top, line),
        (language.pick("Снизу", "Bottom"), Bottom, line),
        (language.pick("Слева", "Left"), Left, line),
        (language.pick("Справа", "Right"), Right, line),
        (language.pick("Убрать", "None"), All, None),
    ]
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
            });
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
