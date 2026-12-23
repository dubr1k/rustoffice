//! Другие участники на экране: имена, цвета и метки их мест.

use std::collections::HashMap;

use egui::{Color32, FontId, Painter, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use ro_session::Lane;

/// Сколько секунд имя видно после движения. Потом остаётся метка, а имя
/// показывает указатель рядом с ней.
const NAMED: f64 = 3.0;

/// На всех белый текст читается с контрастом не ниже 4,5.
const COLORS: [Color32; 8] = [
    Color32::from_rgb(0xB4, 0x23, 0x5A),
    Color32::from_rgb(0x1F, 0x6F, 0x43),
    Color32::from_rgb(0x7A, 0x3E, 0xB1),
    Color32::from_rgb(0xA3, 0x4A, 0x00),
    Color32::from_rgb(0x0B, 0x6E, 0x8A),
    Color32::from_rgb(0x8C, 0x2F, 0x2F),
    Color32::from_rgb(0x4A, 0x5B, 0x9C),
    Color32::from_rgb(0x5F, 0x66, 0x1A),
];

/// Цвет участника. По месту он одинаков у всех.
pub fn person_color(lane: Lane) -> Color32 {
    COLORS[lane.number() as usize % COLORS.len()]
}

#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub name: String,
    pub color: Color32,
    /// Когда участник последний раз сменил место, по часам окна.
    pub moved: f64,
}

/// Участники документа, который сейчас рисуется.
#[derive(Debug, Clone, Default)]
pub struct People {
    all: HashMap<Lane, Person>,
}

impl People {
    pub fn insert(&mut self, lane: Lane, person: Person) {
        self.all.insert(lane, person);
    }

    /// Места тех, кого окно знает по имени.
    pub fn known<S: Clone>(&self, places: &[(Lane, S)]) -> Vec<(S, Person)> {
        let places = places.iter();
        let known = places.filter_map(|(lane, place)| {
            let person = self.all.get(lane)?;
            Some((place.clone(), person.clone()))
        });
        known.collect()
    }
}

impl Person {
    /// Заливка выделенного.
    pub fn shade(&self) -> Color32 {
        self.color.gamma_multiply(0.22)
    }

    /// Курсор в тексте и имя над ним.
    pub fn caret(&self, ui: &Ui, painter: &Painter, rect: Rect) {
        let x = rect.left();
        painter.vline(x, rect.y_range(), Stroke::new(2.0, self.color));
        let knob = Rect::from_center_size(pos2(x, rect.top()), vec2(5.0, 5.0));
        painter.rect_filled(knob, 1.0, self.color);
        let near = Rect::from_center_size(rect.center(), vec2(12.0, rect.height() + 6.0));
        self.name(ui, painter, near, pos2(x, rect.top()));
    }

    /// Рамка вокруг ячейки или фигуры и имя над углом.
    pub fn frame(&self, ui: &Ui, painter: &Painter, rect: Rect) {
        painter.rect_stroke(rect, 0.0, Stroke::new(2.0, self.color), StrokeKind::Outside);
        self.name(ui, painter, rect, rect.left_top());
    }

    /// Только имя над областью. Рамку вид рисует сам.
    pub fn label(&self, ui: &Ui, painter: &Painter, area: Rect) {
        self.name(ui, painter, area, area.left_top());
    }

    fn name(&self, ui: &Ui, painter: &Painter, near: Rect, corner: egui::Pos2) {
        let now = ui.input(|input| input.time);
        let left = self.moved + NAMED - now;
        let is_near = || {
            let pointer = ui.input(|input| input.pointer.hover_pos());
            pointer.is_some_and(|at| near.contains(at))
        };
        if left > 0.0 {
            ui.ctx().request_repaint_after_secs(left as f32 + 0.01);
        } else if !is_near() {
            return;
        }
        let font = FontId::proportional(11.0);
        let galley = painter.layout_no_wrap(self.name.clone(), font, Color32::WHITE);
        let size = galley.size() + vec2(8.0, 2.0);
        // Над верхним краем области места нет: имя встаёт под угол.
        let top = match corner.y - size.y < painter.clip_rect().top() {
            true => corner.y,
            false => corner.y - size.y,
        };
        let area = Rect::from_min_size(pos2(corner.x, top), size);
        painter.rect_filled(area, 2.0, self.color);
        painter.galley(area.min + vec2(4.0, 1.0), galley, Color32::WHITE);
    }
}

/// Точки участников в углу вкладки листа или миниатюры слайда.
pub fn people_dots<'a>(
    painter: &Painter,
    corner: egui::Pos2,
    people: impl Iterator<Item = &'a Person>,
) {
    for (index, own) in people.take(5).enumerate() {
        let at = corner - vec2(5.0 + index as f32 * 8.0, -5.0);
        painter.circle(at, 3.5, own.color, Stroke::new(1.0, Color32::WHITE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unnamed_guests_are_not_drawn() {
        let (first, second) = (Lane::new(1).unwrap(), Lane::new(2).unwrap());
        let mut people = People::default();
        let person = Person {
            name: "Анна".into(),
            color: person_color(first),
            moved: 0.0,
        };
        people.insert(first, person.clone());
        assert_eq!(people.known(&[(first, 5), (second, 7)]), [(5, person)]);
    }
}
