//! Выбор цвета: готовые цвета и палитра темы презентации.

use egui::{Color32, Grid, RichText, Sense, Ui, vec2};
use ro_i18n::{Language, tr};
use ro_slides::shapes::{Color, ColorChange, Slot, Theme};
use ro_view_kit::rgb;

/// Цвета для текста и заливки: название на двух языках и значение.
pub const COLORS: [(&str, &str, [u8; 3]); 16] = [
    ("Чёрный", "Black", [0, 0, 0]),
    ("Тёмно-серый", "Dark gray", [89, 89, 89]),
    ("Серый", "Gray", [166, 166, 166]),
    ("Белый", "White", [255, 255, 255]),
    ("Красный", "Red", [192, 0, 0]),
    ("Оранжевый", "Orange", [197, 90, 17]),
    ("Золотой", "Gold", [191, 144, 0]),
    ("Зелёный", "Green", [56, 118, 29]),
    ("Бирюзовый", "Teal", [17, 115, 115]),
    ("Синий", "Blue", [31, 95, 196]),
    ("Тёмно-синий", "Navy", [31, 56, 100]),
    ("Фиолетовый", "Purple", [112, 48, 160]),
    ("Светло-жёлтый", "Light yellow", [255, 242, 204]),
    ("Светло-зелёный", "Light green", [226, 239, 218]),
    ("Светло-синий", "Light blue", [221, 235, 247]),
    ("Светло-красный", "Light red", [252, 228, 214]),
];

pub fn swatch(ui: &mut Ui, title: &str, color: Color32, side: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, title));
    let visuals = ui.visuals();
    let is_lit = response.hovered() || response.has_focus();
    let stroke = match is_lit {
        true => egui::Stroke::new(2.0, visuals.hyperlink_color),
        // Без границы белый цвет не виден на светлой панели.
        false => egui::Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.6)),
    };
    let inner = rect.shrink(2.0);
    ui.painter().rect_filled(inner, 4.0, color);
    ui.painter()
        .rect_stroke(inner, 4.0, stroke, egui::StrokeKind::Outside);
    response.on_hover_text(title).clicked()
}

/// Готовые цвета по `columns` в ряд.
pub fn plain(ui: &mut Ui, language: Language, columns: usize) -> Option<[u8; 3]> {
    let mut picked = None;
    Grid::new("colors").spacing([4.0, 4.0]).show(ui, |ui| {
        for (index, (russian, english, color)) in COLORS.iter().enumerate() {
            if swatch(ui, language.pick(russian, english), rgb(*color), 26.0) {
                picked = Some(*color);
            }
            if index % columns == columns - 1 {
                ui.end_row();
            }
        }
    });
    picked
}

fn slot_name(slot: Slot, language: Language) -> String {
    let accents = [
        Slot::Accent1,
        Slot::Accent2,
        Slot::Accent3,
        Slot::Accent4,
        Slot::Accent5,
        Slot::Accent6,
    ];
    if let Some(at) = accents.iter().position(|accent| *accent == slot) {
        let number = at + 1;
        return tr!(language, "Акцент {number}", "Accent {number}");
    }
    let name = match slot {
        Slot::Background1 => language.pick("Фон 1", "Background 1"),
        Slot::Background2 => language.pick("Фон 2", "Background 2"),
        Slot::Text1 => language.pick("Текст 1", "Text 1"),
        _ => language.pick("Текст 2", "Text 2"),
    };
    name.to_owned()
}

/// Пять оттенков, как в палитре PowerPoint: доля яркости и прибавка к ней.
fn shades(tone: [u8; 3]) -> [(i32, i32); 5] {
    let light = tone.iter().map(|part| u32::from(*part)).sum::<u32>() / 3;
    match light {
        230.. => [(95, 0), (85, 0), (75, 0), (65, 0), (50, 0)],
        0..=25 => [(50, 50), (65, 35), (75, 25), (85, 15), (95, 5)],
        _ => [(20, 80), (40, 60), (60, 40), (75, 0), (50, 0)],
    }
}

/// Палитра темы: цвет из неё меняется вместе с темой.
pub fn themed(ui: &mut Ui, language: Language, theme: &Theme) -> Option<Color> {
    let mut picked = None;
    ui.label(
        RichText::new(language.pick("Цвета темы", "Theme colors"))
            .small()
            .weak(),
    );
    Grid::new("theme colors")
        .spacing([3.0, 3.0])
        .show(ui, |ui| {
            for row in 0..6 {
                for slot in Slot::PICKED {
                    let mut color = Color::theme(slot);
                    let mut title = slot_name(slot, language);
                    if let Some(at) = usize::checked_sub(row, 1) {
                        let (scale, shift) = shades(theme.color(slot))[at];
                        color = color.with(ColorChange::LightScale, scale * 1000);
                        if shift > 0 {
                            color = color.with(ColorChange::LightShift, shift * 1000);
                            title += &tr!(language, ", светлее на {shift} %", ", {shift}% lighter");
                        } else {
                            let by = 100 - scale;
                            title += &tr!(language, ", темнее на {by} %", ", {by}% darker");
                        }
                    }
                    if swatch(ui, &title, rgb(color.opaque(theme)), 20.0) {
                        picked = Some(color);
                    }
                }
                ui.end_row();
            }
        });
    ui.add_space(4.0);
    ui.label(
        RichText::new(language.pick("Другие цвета", "Other colors"))
            .small()
            .weak(),
    );
    picked.or(plain(ui, language, 8).map(Color::rgb))
}
