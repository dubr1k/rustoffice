//! Видимость рамки, палитра и толщина одной линии таблицы.
use super::layout::send;
use crate::borders::BorderGrid;
use crate::request::Request;
use egui::{ComboBox, DragValue, Ui};
use ro_i18n::Language;
use ro_writer::{BorderSide, BorderStyle, LayoutEdit as E, Table, TableBorders};

fn grid(side: BorderSide) -> BorderGrid {
    match side {
        BorderSide::Top => BorderGrid::Top,
        BorderSide::Left => BorderGrid::Left,
        BorderSide::Bottom => BorderGrid::Bottom,
        BorderSide::Right => BorderGrid::Right,
        BorderSide::Horizontal => BorderGrid::Horizontal,
        BorderSide::Vertical => BorderGrid::Vertical,
    }
}

pub(super) fn show(ui: &mut Ui, l: Language, table: &Table, out: &mut Vec<Request>) {
    if table.borders == TableBorders::Inherited {
        ui.weak(l.pick(
            "Для настройки сторон сначала задайте все границы",
            "Set all borders first to adjust sides",
        ));
        return;
    }
    let labels = [
        l.pick("Верхняя", "Top"),
        l.pick("Левая", "Left"),
        l.pick("Нижняя", "Bottom"),
        l.pick("Правая", "Right"),
        l.pick("Между строками", "Between rows"),
        l.pick("Между столбцами", "Between columns"),
    ];
    ui.horizontal_wrapped(|ui| {
        for (side, label) in BorderSide::ALL.into_iter().zip(labels) {
            if let Some(mut visible) = table.borders.side(side)
                && grid(side).checkbox(ui, &mut visible, label).changed()
            {
                send(out, E::TableBorder(side, visible));
            }
        }
    });
    let id = ui.scope_id().with("border-side");
    let mut side = ui
        .data(|d| d.get_temp::<BorderSide>(id))
        .unwrap_or(BorderSide::Top);
    ui.horizontal_wrapped(|ui| {
        ui.label(l.pick("Линия", "Line"));
        ComboBox::from_id_salt(id)
            .selected_text(labels[side as usize])
            .show_ui(ui, |ui| {
                for (key, label) in BorderSide::ALL.into_iter().zip(labels) {
                    if grid(key).selectable(ui, label, side == key).clicked() {
                        side = key;
                    }
                }
            })
            .response
            .accessible_name(l.pick("Сторона границы", "Border side"));
    });
    ui.data_mut(|d| d.insert_temp(id, side));
    let style = table.border_styles[side as usize];
    if style.protected {
        ui.weak(l.pick(
            "Особое оформление защищено",
            "Custom formatting is protected",
        ));
    } else if table.borders.side(side) == Some(true) {
        fields(ui, l, side, style, out);
    } else {
        ui.weak(l.pick(
            "Включите линию для настройки",
            "Show the line to edit its style",
        ));
    }
}

fn fields(ui: &mut Ui, l: Language, side: BorderSide, style: BorderStyle, out: &mut Vec<Request>) {
    ui.horizontal_wrapped(|ui| {
        let name = l.pick("Цвет линии", "Line color");
        let text = style
            .color
            .map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))
            .unwrap_or_else(|| l.pick("Авто", "Auto").to_owned());
        let button = ui.button(format!("{name} {text}"));
        egui::Popup::menu(&button).show(|ui| {
            if let Some(color) = crate::swatches::plain(ui, l, 4) {
                send(out, E::BorderStyle(side, Some(color), None));
                ui.close();
            }
        });
        let label = ui.label(l.pick("Толщина", "Width"));
        let mut width = f64::from(style.eighths) / 8.0;
        let response = ui
            .add(
                DragValue::new(&mut width)
                    .range(0.25..=12.0)
                    .speed(0.125)
                    .max_decimals(3)
                    .custom_formatter(move |v, _| {
                        let text = format!("{v:.3}");
                        let text = text.trim_end_matches('0').trim_end_matches('.');
                        format!(
                            "{}{}",
                            l.pick(text.replace('.', ","), text.to_owned()),
                            l.pick(" пт", " pt")
                        )
                    })
                    .update_while_editing(false)
                    .custom_parser(|s| s.split_whitespace().next()?.replace(',', ".").parse().ok()),
            )
            .labelled_by(label.id);
        let value = (width * 8.0).round() as u8;
        if value != style.eighths
            && (response.drag_stopped()
                || response.lost_focus()
                || (response.changed() && !response.dragged()))
        {
            send(out, E::BorderStyle(side, None, Some(value)));
        }
    });
}
