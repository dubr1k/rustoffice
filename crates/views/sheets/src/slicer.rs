//! Срез на листе: заголовок, кнопки значений и выбор указателем.

use egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, TextFormat, Vec2,
    epaint::text::{LayoutJob, TextWrapping},
    pos2, vec2,
};
use ro_calc::Value;
use ro_sheets::{EditError, SheetsSession, Slicer, SlicerEdit, SlicerId, SlicerItem, Workbook};
use ro_view_kit::Kit;

use crate::picture::ObjectId;
use crate::view::{SheetsView, commit};

/// Поле вокруг кнопок и промежуток между ними в пунктах.
const MARGIN: f32 = 6.0;
const GAP: f32 = 2.0;
const HEADER: f32 = 22.0;
/// Размер надписей в пунктах.
const TEXT: f32 = 11.0;

/// Что нажато внутри среза.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Button {
    /// Показать все значения.
    Clear,
    Item(usize),
}

/// Разметка среза на экране.
struct Face {
    rect: Rect,
    header: Option<Rect>,
    clear: Rect,
    body: Rect,
    /// Размер кнопки вместе с промежутком.
    step: Vec2,
    columns: usize,
    scale: f32,
}

impl Face {
    fn new(own: &Slicer, rect: Rect, scale: f32) -> Self {
        let inner = rect.shrink(MARGIN * scale);
        let height = HEADER * scale;
        let header = own
            .has_header
            .then(|| Rect::from_min_size(rect.min, vec2(rect.width(), height)));
        let side = Vec2::splat(height);
        let clear = Rect::from_min_size(rect.right_top() - vec2(side.x, 0.0), side);
        let top = header.map_or(inner.top(), |header| header.bottom() + GAP * scale);
        let body = Rect::from_min_max(pos2(inner.left(), top), inner.max.max(inner.min));
        let columns = own.columns.clamp(1, 100) as usize;
        let gap = GAP * scale;
        let step = vec2(
            (body.width() + gap) / columns as f32,
            own.row_height as f32 * scale + gap,
        );
        Self {
            rect,
            header,
            clear,
            body,
            step,
            columns,
            scale,
        }
    }

    /// Насколько кнопки не помещаются по высоте.
    fn overflow(&self, count: usize) -> f32 {
        let rows = count.div_ceil(self.columns) as f32;
        (rows * self.step.y - self.body.height()).max(0.0)
    }

    fn item(&self, index: usize, scroll: f32) -> Rect {
        let (row, column) = (index / self.columns, index % self.columns);
        let place = vec2(
            column as f32 * self.step.x,
            row as f32 * self.step.y - scroll,
        );
        let gap = Vec2::splat(GAP * self.scale);
        Rect::from_min_size(self.body.min + place, (self.step - gap).max(Vec2::ZERO))
    }

    fn button(&self, point: Pos2, count: usize, scroll: f32) -> Option<Button> {
        if self.header.is_some() && self.clear.contains(point) {
            return Some(Button::Clear);
        }
        if !self.body.contains(point) || self.step.min_elem() <= 0.0 {
            return None;
        }
        let from = point - self.body.min + vec2(0.0, scroll);
        let (row, column) = ((from.y / self.step.y) as usize, from.x / self.step.x);
        let index = row * self.columns + (column as usize).min(self.columns - 1);
        let is_on = index < count && self.item(index, scroll).contains(point);
        is_on.then_some(Button::Item(index))
    }
}

/// Цвета кнопок по имени встроенного стиля и теме книги.
struct Look {
    chosen: Color32,
    on_chosen: Color32,
    edge: Color32,
}

impl Look {
    fn new(book: &Workbook, style: Option<&str>) -> Self {
        let style = style.unwrap_or(Slicer::STYLE);
        let digit = style.chars().last().and_then(|last| last.to_digit(10));
        let index = digit.unwrap_or(1).clamp(1, 6) as usize - 1;
        let [red, green, blue] = book.theme.accents[index];
        let accent = Color32::from_rgb(red, green, blue);
        let pale = accent.lerp_to_gamma(Color32::WHITE, 0.6);
        let is_dark = style.starts_with("SlicerStyleDark");
        Self {
            chosen: if is_dark { accent } else { pale },
            on_chosen: match is_dark {
                true => Color32::WHITE,
                false => Color32::from_rgb(0x20, 0x20, 0x20),
            },
            edge: accent,
        }
    }
}

fn write(painter: &Painter, rect: Rect, text: &str, (size, color): (f32, Color32)) {
    let mut job = LayoutJob::single_section(
        text.replace('\n', " "),
        TextFormat::simple(FontId::proportional(size), color),
    );
    job.wrap = TextWrapping::truncate_at_width(rect.width().max(1.0));
    let galley = painter.layout_job(job);
    let top = rect.center().y - galley.size().y / 2.0;
    let clip = rect.intersect(painter.clip_rect());
    let painter = painter.with_clip_rect(clip);
    painter.galley(pos2(rect.left(), top), galley, color);
}

/// Значения, которые останутся после нажатия. Пустой список — все.
fn picked(items: &[SlicerItem], index: usize, is_added: bool) -> Vec<Value> {
    let Some(own) = items.get(index) else {
        return Vec::new();
    };
    let is_filtered = items.iter().any(|item| !item.is_on);
    if !is_added {
        // Повторный щелчок по единственному значению снова показывает все.
        let mut shown = items.iter().filter(|item| item.is_on);
        let is_only = is_filtered && own.is_on && shown.nth(1).is_none();
        return match is_only {
            true => Vec::new(),
            false => vec![own.value.clone()],
        };
    }
    let is_kept = |(at, item): &(usize, &SlicerItem)| match *at == index {
        true => !item.is_on,
        false => item.is_on,
    };
    let kept = items.iter().enumerate().filter(is_kept);
    kept.map(|(_, item)| item.value.clone()).collect()
}

impl SheetsView {
    fn slicer_face(&self, own: &Slicer, scale: f32) -> Face {
        let id = ObjectId::Slicer(own.id);
        Face::new(own, self.object_rect(id, &own.anchor, scale), scale)
    }

    fn slicer_scroll(&self, id: SlicerId, face: &Face, count: usize) -> f32 {
        let scroll = self.slicer_scrolls.get(&id).copied().unwrap_or(0.0);
        scroll.clamp(0.0, face.overflow(count))
    }

    /// Кнопка среза под указателем. `point` считается от угла сетки.
    pub(crate) fn slicer_button(
        &self,
        book: &Workbook,
        id: SlicerId,
        point: Pos2,
    ) -> Option<Button> {
        let (_, own) = book.slicer(id)?;
        let face = self.slicer_face(own, self.scale()?);
        let count = book.slicer_items(own).len();
        face.button(point, count, self.slicer_scroll(id, &face, count))
    }

    /// Прокручивает срез под указателем. Лист при этом стоит.
    pub(crate) fn scroll_slicer(&mut self, session: &SheetsSession, point: Pos2, by: f32) -> bool {
        let Some((ObjectId::Slicer(id), _)) = self.object_at(session, point) else {
            return false;
        };
        let book = session.model();
        let (Some((_, own)), Some(scale)) = (book.slicer(id), self.scale()) else {
            return false;
        };
        let face = self.slicer_face(own, scale);
        let count = book.slicer_items(own).len();
        if face.overflow(count) == 0.0 {
            return false;
        }
        let scroll = self.slicer_scroll(id, &face, count) - by;
        let scroll = scroll.clamp(0.0, face.overflow(count));
        self.slicer_scrolls.insert(id, scroll);
        true
    }

    /// Меняет отбор. `is_added` добавляет значение к выбранным или убирает.
    pub(crate) fn press_slicer(
        &self,
        session: &mut SheetsSession,
        (id, button): (SlicerId, Button),
        is_added: bool,
    ) -> Result<(), EditError> {
        let book = session.model();
        let Some((_, own)) = book.slicer(id) else {
            return Ok(());
        };
        let values = match button {
            Button::Clear if !book.is_slicing(own) => return Ok(()),
            Button::Clear => Vec::new(),
            Button::Item(index) => picked(&book.slicer_items(own), index, is_added),
        };
        let edit = book.edit_slicer(id, &SlicerEdit::Pick(values));
        commit(session, edit)
    }

    pub(crate) fn paint_slicer(
        &self,
        painter: &Painter,
        book: &Workbook,
        own: &Slicer,
        (origin, scale): (Vec2, f32),
        kit: &Kit,
    ) {
        let id = ObjectId::Slicer(own.id);
        let rect = self.object_rect(id, &own.anchor, scale).translate(origin);
        if !rect.intersects(painter.clip_rect()) {
            return;
        }
        let face = Face::new(own, rect, scale);
        let look = Look::new(book, own.style.as_deref());
        let (ink, weak) = (
            Color32::from_rgb(0x20, 0x20, 0x20),
            Color32::from_gray(0x90),
        );
        painter.rect_filled(face.rect, 3.0, Color32::WHITE);
        let border = Stroke::new(1.0, look.edge);
        painter.rect_stroke(face.rect, 3.0, border, StrokeKind::Inside);
        let size = TEXT * scale;
        if let Some(header) = face.header {
            let mut place = header.shrink2(vec2(MARGIN * scale, 0.0));
            place.max.x = face.clear.left();
            write(painter, place, &own.caption, (size, ink));
            let line = Stroke::new(1.0, look.edge);
            painter.hline(header.x_range(), header.bottom(), line);
            let color = if book.is_slicing(own) { ink } else { weak };
            let font = FontId::proportional(size);
            painter.text(face.clear.center(), Align2::CENTER_CENTER, "✕", font, color);
        }
        let inside = painter.with_clip_rect(face.body.intersect(painter.clip_rect()));
        let items = book.slicer_items(own);
        let scroll = self.slicer_scroll(own.id, &face, items.len());
        for (index, item) in items.iter().enumerate() {
            let place = face.item(index, scroll);
            if place.top() > face.body.bottom() {
                break;
            }
            if !place.intersects(face.body) {
                continue;
            }
            let fill = if item.is_on {
                look.chosen
            } else {
                Color32::WHITE
            };
            let color = match (item.is_empty, item.is_on) {
                (true, _) => weak,
                (false, true) => look.on_chosen,
                (false, false) => ink,
            };
            let line = Stroke::new(1.0, Color32::from_gray(0xC8));
            inside.rect(place, 2.0, fill, line, StrokeKind::Inside);
            let place = place.shrink2(vec2(MARGIN * scale, 0.0));
            write(&inside, place, &item.label, (size, color));
        }
        if items.is_empty() {
            let hint = kit.language.pick(
                "Сводная этого среза не прочитана",
                "The pivot table of this slicer was not read",
            );
            write(&inside, face.body, hint, (size, weak));
        }
        self.paint_grips(painter, (id, rect), kit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(on: [bool; 3]) -> Vec<SlicerItem> {
        let item = |(index, is_on): (usize, bool)| SlicerItem {
            label: index.to_string(),
            value: Value::Number(index as f64),
            is_on,
            is_empty: false,
        };
        on.into_iter().enumerate().map(item).collect()
    }

    #[test]
    fn a_click_keeps_one_value_and_the_second_click_shows_all() {
        let one = vec![Value::Number(1.0)];
        assert_eq!(picked(&items([true; 3]), 1, false), one);
        assert!(picked(&items([false, true, false]), 1, false).is_empty());
        let two = vec![Value::Number(0.0), Value::Number(1.0)];
        assert_eq!(picked(&items([false, true, false]), 0, true), two);
    }
}
