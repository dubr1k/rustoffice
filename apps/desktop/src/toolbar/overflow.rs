//! Для длинных панелей сохраняем ручную прокрутку и добавляем шаги мышью.
//! Кнопки стоят справа, поэтому появление стрелок не смещает начало ряда.
use egui::{Button, Id, ScrollArea, Ui, vec2};
use ro_i18n::Language;

#[derive(Clone, Copy, Default)]
struct Position {
    width: f32,
    next: Option<f32>,
}

pub(super) fn row(
    ui: &mut Ui,
    key: Id,
    language: Language,
    width: f32,
    height: f32,
    body: impl FnOnce(&mut Ui),
) {
    let saved = ui.data(|d| d.get_temp::<Position>(key)).unwrap_or_default();
    let arrows = saved.width > width + 1.;
    // У обычной horizontal начальная высота равна высоте кнопки (28).
    // Задаём высоту полосы сразу, чтобы прокрутка и закреплённые команды
    // получили одну ось и стрелки не сдвигались при появлении.
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(vec2(width, height), layout, |ui| {
        let gap = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 2.;
        let room = if arrows { width - 60. } else { width };
        let mut area = ScrollArea::horizontal()
            .id_salt(key)
            .auto_shrink([false, true])
            .max_width(room)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(offset) = saved.next {
            area = area.horizontal_scroll_offset(offset);
        }
        let shown = area.show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.set_height(height);
            body(ui);
        });
        let content = shown.content_size.x;
        let mut next = None;
        if arrows {
            let at = shown.state.clamped_offset().x;
            let max = (content - shown.inner_rect.width()).max(0.);
            let step = (room * 0.72).max(64.);
            for (sign, label, enabled) in [
                (
                    -1.,
                    language.pick("Предыдущие команды", "Previous commands"),
                    at > 0.5,
                ),
                (
                    1.,
                    language.pick("Следующие команды", "Next commands"),
                    at + 0.5 < max,
                ),
            ] {
                let button = Button::new("").min_size(vec2(28., height.min(44.)));
                let r = ui.add_enabled(enabled, button).on_hover_text(label);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
                let center = r.rect.center();
                let color = ui.style().interact(&r).fg_stroke.color;
                for y in [-5., 5.] {
                    ui.painter().line_segment(
                        [center + vec2(-sign * 2.5, y), center + vec2(sign * 2.5, 0.)],
                        (1.7, color),
                    );
                }
                if r.clicked() {
                    next = Some((at + step * sign).clamp(0., max));
                }
            }
        }
        if next.is_some() || arrows != (content > width + 1.) {
            ui.ctx().request_repaint();
        }
        ui.data_mut(|d| {
            d.insert_temp(
                key,
                Position {
                    width: content,
                    next,
                },
            )
        });
    });
}
