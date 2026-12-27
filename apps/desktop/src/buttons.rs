//! Короткие команды в строках инспектора и формах.

use egui::{Button, Color32, Rect, Ui, pos2, vec2};
use ro_i18n::Language;
use ro_view_kit::{Icon, control_font, illustrated, paint_icon};

/// Выравнивает однострочные подписи по видимым контурам после хинтинга.
/// Кнопки сохраняют размеры, фокус и доступные имена. Смещение на целые
/// пиксели сохраняет резкость и не затрагивает значки и текст документов.
pub(crate) fn center_captions<R>(ui: &mut Ui, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let layer = ui.layer_id();
    let first = ui
        .ctx()
        .graphics_mut(|layers| layers.entry(layer).next_idx());
    let result = draw(ui);
    let scale = ui.pixels_per_point();
    ui.ctx().graphics_mut(|layers| {
        let list = layers.entry(layer);
        for index in first.0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(index), |shape| {
                if let egui::Shape::Text(text) = &mut shape.shape
                    && text.galley.rows.len() == 1
                    && text.galley.mesh_bounds.is_finite()
                {
                    let line = text.galley.rect.center().y;
                    let ink = text.galley.mesh_bounds.center().y;
                    text.pos.y += ((line - ink) * scale).trunc() / scale;
                }
            });
        }
    });
    result
}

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

#[test]
fn captions_follow_the_ink_without_moving_other_text_or_repeating_a_click() {
    use egui::{Align2, FontId, Rect, pos2};
    let mut stage = ro_stage::Stage::new(380., 200.);
    ro_view_kit::apply(&stage.ctx, &ro_view_kit::Colors::light());
    let family = egui::TextStyle::Body
        .resolve(&stage.ctx.global_style())
        .family;
    let base = stage.ctx.fonts(|fonts| fonts.definitions().clone());
    let mut original = None;
    for offset in [0., -3., 3.] {
        // Имитируем отклонение обоих знаков при смене системного шрифта.
        let mut defs = base.clone();
        let name = &defs.families[&family][0];
        let face = std::sync::Arc::make_mut(defs.font_data.get_mut(name).unwrap());
        face.tweak.y_offset += offset;
        stage.ctx.set_fonts(defs);
        let mut button = Rect::NOTHING;
        let mut clicks = 0;
        for pass in 0..3 {
            let events = if pass == 1 {
                let at = button.center();
                ro_stage::click(at.x, at.y)
            } else {
                Vec::new()
            };
            stage.frame(events, |ui| {
                ui.painter().text(
                    pos2(20., 100.),
                    Align2::LEFT_TOP,
                    "Документ",
                    FontId::proportional(16.),
                    Color32::BLACK,
                );
                let response = center_captions(ui, |ui| ui.button("Внешние"));
                button = response.rect;
                clicks += usize::from(response.clicked());
            });
            let ink = stage.find("Внешние").unwrap();
            assert!((ink.center().y - button.center().y).abs() <= 1.);
            let document = stage.find("Документ").unwrap();
            assert_eq!(document, *original.get_or_insert(document));
        }
        assert_eq!(clicks, 1);
    }
}
