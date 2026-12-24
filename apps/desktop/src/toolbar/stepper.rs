//! Две стрелки с общей зоной горизонтального перетаскивания.
use egui::{CursorIcon, Role, Sense, Ui, WidgetInfo, vec2};
use ro_i18n::Language;
use ro_session::MergeKey;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy)]
struct Drag {
    start: f64,
    key: MergeKey,
}

pub(crate) struct Step {
    pub value: f64,
    pub gesture: Option<MergeKey>,
}

/// Внутри отдельной горизонтальной строки поле, список и стрелки
/// занимают одну рамку. Все три зоны сохраняют собственный фокус и действия.
pub(crate) fn joined<T>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> T) -> T {
    compound(ui, true, content)
}

pub(crate) fn with_list<T>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> T) -> T {
    compound(ui, false, content)
}

pub(crate) const LIST_WIDTH: f32 = 25.;
const ARROW_WIDTH: f32 = 24.;
pub(crate) const FIELD_WIDTH: f32 = 72.;
pub(crate) const CONTROL_WIDTH: f32 = FIELD_WIDTH + LIST_WIDTH + ARROW_WIDTH;

fn compound<T>(ui: &mut Ui, arrows: bool, content: impl FnOnce(&mut Ui) -> T) -> T {
    // Высота строки панели может быть 28–38 пт. Рамку измеряем по
    // содержимому отдельного ряда, в том числе внутри вертикального меню.
    let background = ui.painter().add(egui::Shape::Noop);
    let row = ui.allocate_ui_with_layout(
        vec2(0., 28.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            let visuals = ui.visuals_mut();
            visuals.text_edit_bg_color = Some(egui::Color32::TRANSPARENT);
            // У TextEdit в фокусе отдельная обводка. Цвет нужен выделенному тексту.
            visuals.selection.stroke.width = 0.;
            let widgets = &mut visuals.widgets;
            widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
                &mut widgets.open,
            ] {
                state.bg_stroke = egui::Stroke::NONE;
                state.expansion = 0.;
            }
            content(ui)
        },
    );
    let rect = row.response.rect;
    let widgets = &ui.visuals().widgets;
    let inactive = widgets.inactive;
    let border = if inactive.bg_stroke.is_empty() {
        widgets.noninteractive.bg_stroke
    } else {
        inactive.bg_stroke
    };
    let focused = ui
        .memory(|m| m.focused())
        .and_then(|id| ui.ctx().read_response(id))
        .is_some_and(|r| {
            r.layer_id == ui.layer_id() && rect.contains(r.rect.center()) && r.has_focus()
        });
    let outline = if focused {
        ui.visuals().selection.stroke
    } else if ui.is_enabled() && ui.rect_contains_pointer(rect) {
        widgets.hovered.bg_stroke
    } else {
        border
    };
    let painter = ui.painter();
    painter.set(
        background,
        egui::Shape::rect_filled(rect, 6., inactive.weak_bg_fill),
    );
    let divider = rect.right() - if arrows { ARROW_WIDTH } else { 0. };
    let height = rect.top() + 1.0..=rect.bottom() - 1.0;
    painter.vline(divider - LIST_WIDTH, height.clone(), border);
    if arrows {
        painter.vline(divider, height, border);
        painter.hline(divider..=rect.right() - 1., rect.center().y, border);
    }
    // Внешний контур закрывает концы разделителей и края подсветки.
    painter.rect_stroke(rect, 6., outline, egui::StrokeKind::Inside);
    row.inner
}

fn arrows(ui: &mut Ui, labels: [&str; 2], hint: &str) -> (egui::Rect, Option<i32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ARROW_WIDTH, 28.), Sense::hover());
    let mut clicked = None;
    for (i, title) in labels.into_iter().enumerate() {
        let sign = if i == 0 { 1 } else { -1 };
        let center = rect.center() - vec2(0., sign as f32 * 7.);
        let half = egui::Rect::from_center_size(center, vec2(ARROW_WIDTH, 14.));
        let sense = if hint.is_empty() {
            Sense::click()
        } else {
            Sense::click_and_drag()
        };
        let r = ui.interact(half, ui.next_auto_id().with(i), sense);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, r.enabled(), title));
        let style = ui.style().interact(&r);
        let corners = egui::CornerRadius {
            ne: if i == 0 { 6 } else { 0 },
            se: if i == 1 { 6 } else { 0 },
            ..Default::default()
        };
        ui.painter()
            .rect_filled(half.shrink(0.5), corners, style.weak_bg_fill);
        let y = sign as f32 * 1.8;
        for x in [-3.6, 3.6] {
            ui.painter().line_segment(
                [center + vec2(x, y), center - vec2(0., y)],
                (1.5, style.fg_stroke.color),
            );
        }
        if r.clicked() {
            clicked = Some(sign);
        }
        if hint.is_empty() {
            r.on_hover_text(title);
        } else {
            r.on_hover_cursor(CursorIcon::ResizeHorizontal)
                .on_hover_text(format!("{title}\n{hint}"));
        }
    }
    (rect, clicked)
}

pub(crate) fn buttons(ui: &mut Ui, labels: [&str; 2]) -> Option<i32> {
    arrows(ui, labels, "").1
}

pub(super) fn adjust(
    ui: &mut Ui,
    l: Language,
    labels: [&str; 2],
    current: f64,
    // Для списка ↑ означает предыдущий элемент, для кегля — увеличение.
    pixels: f32,
) -> Option<Step> {
    let id = ui.make_persistent_id("scrub");
    let (rect, click) = arrows(
        ui,
        labels,
        l.pick(
            "Тяните влево или вправо для подбора",
            "Drag left or right to adjust",
        ),
    );
    if !ui.is_enabled() {
        return None;
    }
    if let Some((from, to, released)) = ro_view_kit::ruler_drag(ui)
        && rect.contains(from)
    {
        static NEXT: AtomicU64 = AtomicU64::new(1 << 61);
        let drag = ui.data_mut(|d| {
            let drag = d.get_temp::<Drag>(id).unwrap_or_else(|| Drag {
                start: current,
                key: MergeKey(NEXT.fetch_add(1, Ordering::Relaxed)),
            });
            if released {
                d.remove::<Drag>(id);
            } else {
                d.insert_temp(id, drag);
            }
            drag
        });
        let delta = ((to.x - from.x) / pixels.abs()).trunc();
        if delta != 0. || drag.start != current {
            return Some(Step {
                value: drag.start + f64::from(delta),
                gesture: Some(drag.key),
            });
        }
    } else {
        ui.data_mut(|d| d.remove::<Drag>(id));
    }
    click.map(|sign| Step {
        value: current + f64::from(sign) * pixels.signum() as f64,
        gesture: None,
    })
}

#[cfg(test)]
mod tests;
