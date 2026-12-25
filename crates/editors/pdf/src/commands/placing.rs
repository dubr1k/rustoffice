//! Место пометки на странице и замена вставленного изображения.

use ro_i18n::Phrase;

use super::MIN_SIDE;
use super::marks::{FOREIGN_KIND, FOREIGN_LOOK};
use crate::{
    Annotation, AnnotationId, AnnotationKind, Body, Document, EditError, Ink, Operation, Page,
    PdfTransaction, Picture, Point, Rect,
};

/// Стороны складываются из дробных чисел и чуть отличаются от заданных.
const SLACK: f32 = 0.01;

/// Что можно сделать с местом пометки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Fixed,
    /// Только сдвинуть.
    Move,
    /// Сдвинуть и изменить размер.
    Resize,
}

impl Annotation {
    /// Сохранённую пометку рисует её рисунок из файла. Программы растягивают
    /// его по рамке, поэтому штампу хватает новой рамки. У черт и линий
    /// другой программы координаты записаны ещё и отдельно.
    pub fn reach(&self) -> Reach {
        match (self.kind, self.origin) {
            (AnnotationKind::Other, _) => Reach::Fixed,
            (AnnotationKind::Stamp, _) => Reach::Resize,
            (AnnotationKind::TextBox, _) if self.has_free_text() => Reach::Resize,
            (AnnotationKind::Underline | AnnotationKind::Strikeout, None) => Reach::Move,
            (_, None) => Reach::Resize,
            (
                AnnotationKind::Rectangle | AnnotationKind::Note | AnnotationKind::Redaction,
                Some(_),
            ) => Reach::Move,
            _ => Reach::Fixed,
        }
    }
}

impl Page {
    /// Пометка в новой рамке. За край страницы она не выходит, рамка надписи
    /// растёт под текст.
    pub fn placed(&self, annotation: &Annotation, rect: Rect) -> Result<Annotation, EditError> {
        let before = annotation.rect;
        let mut rect = match annotation.reach() {
            Reach::Fixed if annotation.kind == AnnotationKind::Other => {
                return Err(EditError::Unsupported(FOREIGN_KIND));
            }
            Reach::Fixed => return Err(EditError::Unsupported(FOREIGN_LOOK)),
            Reach::Move => Rect::new(rect.x, rect.y, before.width, before.height),
            Reach::Resize => rect,
        };
        let is_known = |side: f32, known: f32, room: f32| {
            side >= MIN_SIDE.min(known) - SLACK && side <= room.max(known) + SLACK
        };
        if !rect.is_finite()
            || !is_known(rect.width, before.width, self.width)
            || !is_known(rect.height, before.height, self.height)
        {
            return Err(EditError::InvalidRegion);
        }
        let inside = |at: f32, side: f32, room: f32| {
            let last = room - side;
            at.max(last.min(0.0)).min(last.max(0.0))
        };
        rect.x = inside(rect.x, rect.width, self.width);
        rect.y = inside(rect.y, rect.height, self.height);
        let mut output = annotation.clone();
        output.rect = rect;
        match &mut output.body {
            Body::Plain | Body::Picture(_) => {}
            Body::Lines(lines) => {
                for area in &mut lines.areas {
                    area.x += rect.x - before.x;
                    area.y += rect.y - before.y;
                }
            }
            Body::Ink(ink) => {
                ink.stretch(&before, &rect);
                output.rect = ink.bounds().unwrap_or(rect);
            }
            Body::Text(_) => {
                // Буквы расставляются заново, прежний рисунок не подходит.
                output.origin = None;
                self.fit(&mut output)?;
            }
        }
        Ok(output)
    }
}

impl Ink {
    /// Переносит линии из одной рамки в другую. Толщина не меняется.
    fn stretch(&mut self, from: &Rect, to: &Rect) {
        let pad = self.pad();
        let axis = |(at, side): (f32, f32), (new_at, new_side): (f32, f32)| {
            let (side, new_side) = (side - 2.0 * pad, (new_side - 2.0 * pad).max(0.0));
            // У прямой линии одна из сторон нулевая, растягивать её нечем.
            let scale = if side > SLACK { new_side / side } else { 1.0 };
            let spare = if side > SLACK { 0.0 } else { new_side / 2.0 };
            move |value: f32| new_at + pad + spare + (value - at - pad) * scale
        };
        let across = axis((from.x, from.width), (to.x, to.width));
        let down = axis((from.y, from.height), (to.y, to.height));
        for point in self.strokes.iter_mut().flatten() {
            *point = Point {
                x: across(point.x),
                y: down(point.y),
            };
        }
    }
}

impl Document {
    /// Сдвигает пометку и меняет её размер.
    pub fn place_annotation(
        &self,
        page: usize,
        id: AnnotationId,
        rect: Rect,
    ) -> Result<PdfTransaction, EditError> {
        let target = self.page(page)?;
        let annotation = target.placed(&target.annotations[target.position(id)?], rect)?;
        let annotation = Box::new(annotation);
        Ok(PdfTransaction::single(
            Phrase::new("Место пометки", "Annotation position"),
            Operation::SetAnnotation { page, annotation },
        ))
    }

    /// Кладёт другое изображение на место прежнего. Описание остаётся. Без
    /// области оно вписывается в прежнюю рамку.
    pub fn replace_picture(
        &self,
        page: usize,
        id: AnnotationId,
        picture: Picture,
        area: Option<Rect>,
    ) -> Result<PdfTransaction, EditError> {
        let target = self.page(page)?;
        let mut annotation = target.annotations[target.position(id)?].clone();
        if annotation.kind != AnnotationKind::Stamp {
            return Err(EditError::Unsupported(FOREIGN_KIND));
        }
        let area = match area {
            Some(area) => self.region(page, area)?,
            None => annotation.rect,
        };
        annotation.rect = picture.fitted(&area);
        annotation.body = Body::Picture(picture);
        // Прежний объект файла заменяется целиком.
        annotation.origin = None;
        let annotation = Box::new(annotation);
        Ok(PdfTransaction::single(
            Phrase::new("Замена изображения", "Replace image"),
            Operation::SetAnnotation { page, annotation },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Page {
        Page::blank(200.0, 100.0)
    }

    fn mark(kind: AnnotationKind, body: Body, origin: Option<(u32, u16)>) -> Annotation {
        Annotation {
            id: AnnotationId(1),
            kind,
            rect: Rect::new(10.0, 10.0, 40.0, 20.0),
            contents: String::new(),
            author: String::new(),
            color: [0; 3],
            body,
            origin,
        }
    }

    #[test]
    fn saved_stamp_keeps_its_object_and_stays_on_the_page() {
        let stamp = mark(AnnotationKind::Stamp, Body::Plain, Some((8, 0)));
        let rect = Rect::new(190.0, -30.0, 60.0, 30.0);
        let placed = page().placed(&stamp, rect).unwrap();
        assert_eq!(placed.rect, Rect::new(140.0, 0.0, 60.0, 30.0));
        assert_eq!(placed.origin, stamp.origin);
        let rect = Rect::new(0.0, 0.0, 300.0, 30.0);
        assert_eq!(page().placed(&stamp, rect), Err(EditError::InvalidRegion));
    }

    #[test]
    fn foreign_drawing_is_not_moved() {
        let ink = mark(AnnotationKind::Ink, Body::Plain, Some((8, 0)));
        let rect = Rect::new(20.0, 10.0, 40.0, 20.0);
        assert!(page().placed(&ink, rect).is_err());
    }

    #[test]
    fn pen_lines_follow_the_frame() {
        let point = |x, y| Point { x, y };
        let ink = Ink {
            strokes: vec![vec![point(20.0, 20.0), point(60.0, 40.0)]],
            width: 2.0,
            opacity: 60,
        };
        let mut drawing = mark(AnnotationKind::Ink, Body::Ink(ink), None);
        drawing.rect = Rect::new(18.0, 18.0, 44.0, 24.0);
        let rect = Rect::new(28.0, 8.0, 84.0, 24.0);
        let placed = page().placed(&drawing, rect).unwrap();
        let Body::Ink(ink) = &placed.body else {
            panic!("рисунок пером");
        };
        assert_eq!(ink.strokes[0], [point(30.0, 10.0), point(110.0, 30.0)]);
        assert_eq!(placed.rect, rect);
    }
}
