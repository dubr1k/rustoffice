//! Девять положений текста внутри ячеек Writer.
use crate::request::Request;
use egui::{Ui, vec2};
use ro_i18n::Language;
use ro_writer::{Alignment, CellAlign, LayoutEdit, WriterSession};

pub(crate) fn show(ui: &mut Ui, l: Language, session: &WriterSession, out: &mut Vec<Request>) {
    let doc = session.model();
    let Some((number, first, last)) = doc.selected_cells(session.selection()) else {
        return;
    };
    let table = &doc.tables[number];
    let id = ui.scope_id().with(("alignment-scope", number, first, last));
    let mut whole = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut whole, false, l.pick("Выделение", "Selection"));
        ui.selectable_value(&mut whole, true, l.pick("Вся таблица", "Whole table"));
    });
    ui.data_mut(|d| d.insert_temp(id, whole));
    let current = doc.paragraph(session.selection().head.paragraph).ok();
    let active = current.and_then(|p| p.format.alignment).unwrap_or_default();
    let rows = [
        (CellAlign::Top, l.pick("Сверху", "Top")),
        (CellAlign::Center, l.pick("Посередине", "Middle")),
        (CellAlign::Bottom, l.pick("Снизу", "Bottom")),
    ];
    let cols = [
        (Alignment::Start, l.pick("слева", "left")),
        (Alignment::Center, l.pick("по центру", "center")),
        (Alignment::End, l.pick("справа", "right")),
    ];
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(4., 4.);
        for (r, (v, y)) in rows.into_iter().enumerate() {
            ui.horizontal(|ui| {
                for (c, (h, x)) in cols.into_iter().enumerate() {
                    let name = format!("{y} {x}");
                    let selected = !whole
                        && first == last
                        && active == h
                        && table.cell_align(first.0, first.1) == v;
                    let response = ui.add(
                        egui::Button::new("")
                            .selected(selected)
                            .min_size(vec2(42., 32.)),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::accesskit::Role::Button,
                            true,
                            selected,
                            &name,
                        )
                    });
                    let color = ui.style().interact(&response).fg_stroke.color;
                    let center = response.rect.center();
                    for (i, width) in [18., 12., 16.].into_iter().enumerate() {
                        let start = center
                            + vec2(
                                -9. + (18. - width) * c as f32 / 2.,
                                -10. + 6. * r as f32 + 4. * i as f32,
                            );
                        ui.painter()
                            .line_segment([start, start + vec2(width, 0.)], (1.5, color));
                    }
                    if response.on_hover_text(name).clicked() {
                        super::layout::send(out, LayoutEdit::AlignCells(h, v, whole));
                        ui.data_mut(|d| d.remove::<bool>(id));
                    }
                }
            });
        }
    });
}
