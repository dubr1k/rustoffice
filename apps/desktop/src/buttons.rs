//! Короткие команды в строках инспектора и формах.

use egui::{Button, Color32, Rect, Ui, pos2, vec2};
use ro_i18n::Language;
use ro_view_kit::{Icon, control_font, illustrated, paint_icon};

/// Оставляем высоту и отступы темы даже для однострочной подписи.
/// У Button::small рамка по высоте совпадает со строкой текста.
pub(crate) fn pill(label: &str) -> Button<'_> {
    Button::new(label).corner_radius(12)
}

/// Общий порядок и подписи для ячеек и надписей во всех редакторах.
pub(crate) fn vertical<T>(
    l: Language,
    [top, middle, bottom]: [T; 3],
) -> [(T, Icon, &'static str); 3] {
    [
        (top, Icon::TextTop, l.pick("Сверху", "Top")),
        (middle, Icon::TextMiddle, l.pick("Посередине", "Middle")),
        (bottom, Icon::TextBottom, l.pick("Снизу", "Bottom")),
    ]
}

/// Схемы над подписями. В узком инспекторе длинная подпись получает
/// место за счёт соседних коротких, не меняя размер букв.
pub(crate) fn strip<T: Copy + PartialEq, const N: usize>(
    ui: &mut Ui,
    current: &mut T,
    choices: [(T, Icon, &str); N],
) -> bool {
    let font = control_font(ui, 12.);
    let captions = choices.map(|(_, _, title)| {
        ui.painter()
            .layout_no_wrap(title.to_owned(), font.clone(), Color32::PLACEHOLDER)
    });
    let gap = 6.;
    let room = ui.available_width() - gap * (N - 1) as f32;
    let equal = (room / N as f32).floor();
    let widths = captions
        .each_ref()
        .map(|text| (text.size().x + 10.).ceil().max(42.));
    let extra = ((room - widths.iter().sum::<f32>()) / N as f32).floor();
    let same = widths.iter().all(|w| *w <= equal);
    let mut picked = *current;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (((value, icon, name), caption), width) in choices.into_iter().zip(captions).zip(widths)
        {
            let active = value == *current;
            if extra < 0. {
                if ui.add(illustrated(icon, name).selected(active)).clicked() {
                    picked = value;
                }
                continue;
            }
            let width = if same { equal } else { width + extra };
            let size = vec2(width, 36. + caption.size().y);
            let button = ui.add(Button::new("").selected(active).min_size(size));
            button.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::accesskit::Role::Button,
                    ui.is_enabled(),
                    active,
                    name,
                )
            });
            let color = if active {
                ui.visuals().hyperlink_color
            } else {
                ui.visuals().text_color()
            };
            let x = button.rect.center().x;
            let y = button.rect.top();
            let rect = Rect::from_center_size(pos2(x, y + 17.), vec2(23., 23.));
            paint_icon(ui.painter(), rect, icon, color);
            ui.painter()
                .galley(pos2(x - caption.size().x / 2., y + 30.), caption, color);
            if button.clicked() {
                picked = value;
            }
        }
    });
    let changed = picked != *current;
    *current = picked;
    changed
}
