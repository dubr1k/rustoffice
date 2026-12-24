//! Измерение на экране. Координаты относятся к окну вкладки, а не к файлу.
use egui::{Align2, Id, Rect, Sense, Ui, pos2, vec2};
use ro_i18n::Language;
use ro_shell::Tab;

fn key(tab: &Tab) -> Id {
    Id::unique(("screen-ruler", tab.id()))
}

pub(super) fn toggle(ui: &mut Ui, tab: &Tab, l: Language) {
    if matches!(tab.document, ro_documents::OpenDocument::Writer(_)) {
        return;
    }
    let id = key(tab);
    let active = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
    if ui
        .selectable_label(active, l.pick("Линейка", "Ruler"))
        .on_hover_text(l.pick(
            "Расстояние на экране в логических пикселях",
            "Screen distance in logical pixels",
        ))
        .clicked()
    {
        ui.data_mut(|d| d.insert_temp(id, !active));
    }
}

pub(crate) fn show(ui: &mut Ui, tab: &Tab, l: Language) -> Option<([f32; 2], Rect)> {
    let id = key(tab);
    if !ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default() || ui.available_width() < 160. {
        return None;
    }
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(bar, 0., ui.visuals().extreme_bg_color);
    let ink = ui.visuals().text_color();
    let accent = ui.visuals().selection.stroke.color;
    let width = bar.width() - 88.;
    let start = bar.left() + 10.;
    for i in 0..=(width / 10.) as usize {
        let x = start + i as f32 * 10.;
        if i % 5 == 0 {
            painter.text(
                pos2(x, bar.center().y),
                Align2::CENTER_CENTER,
                i * 10,
                ro_view_kit::control_font(ui, 11.),
                ink,
            );
        } else {
            painter.vline(x, bar.center().y - 2. ..=bar.center().y + 2., (1., ink));
        }
    }
    let mut points = ui
        .data(|d| d.get_temp::<[f32; 2]>(id))
        .unwrap_or([width * 0.25, width * 0.75]);
    let drag = ro_view_kit::ruler_drag(ui);
    let initial = id.with("initial");
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.data_mut(|d| d.insert_temp(initial, points));
    }
    let original = ui
        .data(|d| d.get_temp::<[f32; 2]>(initial))
        .unwrap_or(points);
    for (i, p) in points.iter_mut().enumerate() {
        *p = p.clamp(0., width);
        let y = bar.top() + if i == 0 { 8. } else { 32. };
        let hit = Rect::from_center_size(pos2(start + *p, y), vec2(20., 16.));
        let _r = ui
            .interact(hit, id.with(i), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text(l.pick("Перетащите направляющую", "Drag guide"));
        if let Some((from, to, _)) = drag
            && hit.translate(vec2(original[i] - *p, 0.)).contains(from)
        {
            *p = (original[i] + (to.x - from.x)).clamp(0., width);
        }
        let x = start + *p;
        painter.rect_filled(
            Rect::from_center_size(pos2(x, y), vec2(16., 10.)),
            3.,
            accent,
        );
        painter.vline(x, bar.y_range(), (1., accent));
    }
    let distance = (points[1] - points[0]).abs();
    painter.text(
        bar.right_center() - vec2(6., 0.),
        Align2::RIGHT_CENTER,
        format!("{distance:.0} px"),
        ro_view_kit::control_font(ui, 12.),
        ink,
    );
    ui.data_mut(|d| d.insert_temp(id, points));
    Some((points.map(|p| start + p), ui.available_rect_before_wrap()))
}
