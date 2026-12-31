//! Место щелчка и протягивания.

use egui::{Pos2, Response, Ui};

/// Точка указателя для щелчка и протягивания. В кадре нажатия это место, где
/// нажали кнопку: в долгий кадр вместе с нажатием приходит и движение, и
/// последняя точка уже в стороне.
pub fn pointer_pos(ui: &Ui, response: &Response) -> Option<Pos2> {
    let last = response.interact_pointer_pos()?;
    let origin = ui.input(|input| {
        let pointer = &input.pointer;
        pointer.press_origin().filter(|_| pointer.primary_pressed())
    });
    Some(origin.unwrap_or(last))
}

/// Ход указателя от нажатия до текущей точки, включая жесты за один кадр.
/// Проверяем слой в начале жеста, чтобы меню над линейкой не двигало маркеры.
pub fn ruler_drag(ui: &Ui) -> Option<(Pos2, Pos2, bool)> {
    let (pressed, released, down, start, end) = ui.input(|i| {
        let start = i.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                ..
            } => Some(*pos),
            _ => None,
        });
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.primary_down(),
            start,
            i.pointer.latest_pos(),
        )
    });
    let id = ui.scope_id().with("ruler-press");
    if pressed {
        let from = start.filter(|&p| {
            ui.clip_rect().contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
        });
        ui.data_mut(|d| d.insert_temp(id, from));
    }
    if !released && !down {
        return None;
    }
    let from = ui.data(|d| d.get_temp::<Option<Pos2>>(id))??;
    Some((from, end?, released))
}

/// Координаты нажатия и отпускания основной кнопки. При низкой частоте
/// кадров оба события и следующее движение могут прийти в одном кадре.
pub fn primary_edges(ui: &Ui) -> (Option<Pos2>, Option<Pos2>) {
    ui.input(|input| {
        let (mut start, mut end) = (None, None);
        for event in &input.events {
            if let egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                ..
            } = event
            {
                if *pressed {
                    start = Some(*pos);
                    end = None;
                } else {
                    end = Some(*pos);
                }
            }
        }
        (start, end)
    })
}

/// Точка жеста относительно области документа. В разделённом виде положение
/// второй половины сохраняем относительно её центра.
pub fn zoom_focus(ui: &Ui, area: egui::Rect) -> Option<egui::Vec2> {
    ui.input(|input| {
        if input.zoom_delta() == 1.0 {
            return None;
        }
        let at = input.pointer.hover_pos()?;
        Some(if area.contains(at) {
            at - area.min
        } else {
            area.size() * 0.5
        })
    })
}

/// После увеличения новая прокрутка может превышать предел предыдущего
/// кадра. На время жеста отключаем возврат к старой границе и инерцию.
/// Обычную прокрутку за пределами жеста оставляем без изменений.
pub fn zoom_viewport<R>(
    area: egui::ScrollArea,
    ui: &mut Ui,
    zooming: bool,
    draw: impl FnOnce(&mut Ui, egui::Rect) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    if !zooming {
        return area.show_viewport(ui, draw);
    }
    let previous = ui.spacing().scroll.kinetic;
    let kinetic = &mut ui.spacing_mut().scroll.kinetic;
    kinetic.rubber_band = false;
    kinetic.decay_time = 0.;
    let shown = area.animated(false).show_viewport(ui, draw);
    ui.spacing_mut().scroll.kinetic = previous;
    shown
}
