//! Поле, в котором текст фигуры набирают прямо на её месте.

use egui::{FontId, Frame, Id, Key, Rect, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, vec2};

use crate::Kit;

pub struct FigureField {
    pub text: String,
    /// Поле ещё не получило клавиатуру.
    is_new: bool,
}

/// Где и как показать поле.
pub struct FieldPlace<'a> {
    pub id: Id,
    /// Имя для программ чтения с экрана.
    pub name: &'a str,
    pub rect: Rect,
    pub clip: Rect,
    /// Кегль в точках экрана.
    pub size: f32,
}

/// Чем закончился набор.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldEnd {
    /// Щёлкнули мимо или перешли дальше.
    Left,
    Escape,
}

impl FigureField {
    pub fn new(text: String) -> Self {
        Self { text, is_new: true }
    }

    /// Поле поверх фигуры. `None` — набор продолжается.
    pub fn show(&mut self, ui: &mut Ui, kit: &Kit, own: &FieldPlace<'_>) -> Option<FieldEnd> {
        let place = own.rect.expand2(vec2(2.0, 2.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(place));
        child.set_clip_rect(own.clip.intersect(ui.clip_rect()));
        let colors = kit.colors;
        child.painter().rect_filled(place, 0.0, colors.surface);
        let line = Stroke::new(2.0, colors.focus);
        child
            .painter()
            .rect_stroke(place, 0.0, line, StrokeKind::Outside);
        let text = TextEdit::multiline(&mut self.text)
            .id(own.id)
            .font(FontId::proportional(own.size.clamp(8.0, 48.0)))
            .text_color(colors.text)
            .frame(Frame::NONE)
            .desired_rows(1)
            .desired_width(place.width())
            .min_size(place.size())
            .lock_focus(true);
        let response = child.add(text);
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label(own.name.to_owned());
        });
        if std::mem::take(&mut self.is_new) {
            response.request_focus();
            return None;
        }
        if ui.input(|input| input.key_pressed(Key::Escape)) {
            return Some(FieldEnd::Escape);
        }
        response.lost_focus().then_some(FieldEnd::Left)
    }
}
