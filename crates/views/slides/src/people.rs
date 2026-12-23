//! Места других участников на слайде.

use egui::{Painter, Rect, Shape as Mark, Stroke, Ui};
use ro_slides::{Presentation, Selection, Slide, TextSpan};
use ro_view_kit::{Kit, Person, caret};

use crate::view::{Field, Place, SlidesView, field};

/// Заливка выделенного текста.
pub(crate) fn shade(
    painter: &Painter,
    deck: &Presentation,
    selection: &Selection,
    (span, field): (TextSpan, &Field),
    color: egui::Color32,
) {
    let text = selection.place().map(|own| deck.paragraphs(own));
    let text = text.and_then(Result::ok).unwrap_or_default();
    for (index, line) in field.body.lines.iter().enumerate() {
        let Some(source) = text.get(index) else {
            continue;
        };
        let Some(range) = span.part(index, source.len()) else {
            continue;
        };
        let source = source.text();
        let symbols = ro_text::char_at(&source, range.start)..ro_text::char_at(&source, range.end);
        let goes_on = index < span.end().paragraph;
        let shift = field.rect.min.to_vec2() + line.corner;
        for mark in caret::selection(&line.galley, symbols, goes_on) {
            painter.add(field.turn.filled(mark.translate(shift), color));
        }
    }
}

/// Каретка в тексте фигуры без поворота.
pub(crate) fn caret_spot(
    deck: &Presentation,
    selection: &Selection,
    span: TextSpan,
    field: &Field,
) -> Option<Rect> {
    let text = deck.paragraphs(selection.place()?).ok()?;
    let head = span.head;
    let symbol = text
        .get(head.paragraph)
        .map_or(0, |text| ro_text::char_at(&text.text(), head.offset));
    let spot = field.body.caret(head.paragraph, symbol)?;
    Some(spot.translate(field.rect.min.to_vec2()))
}

impl SlidesView {
    /// Кто работает на этом слайде.
    pub(crate) fn people_on(&self, slide: ro_slides::SlideId) -> impl Iterator<Item = &Person> {
        let others = self.others.iter();
        others.filter_map(move |(own, person)| (own.slide == slide).then_some(person))
    }

    pub(crate) fn people(
        &self,
        ui: &Ui,
        kit: &mut Kit,
        deck: &Presentation,
        slide: &Slide,
        place: Place,
    ) {
        let painter = ui.painter();
        for (selection, person) in &self.others {
            if selection.slide != slide.id {
                continue;
            }
            for id in &selection.others {
                if let Ok(shape) = slide.shape(*id) {
                    let target = place.target(shape);
                    let corners = target.turn.corners(target.rect);
                    painter.add(Mark::closed_line(corners, Stroke::new(2.0, person.color)));
                }
            }
            let shape = selection.shape.and_then(|id| slide.shape(id).ok());
            let Some(target) = shape.map(|shape| place.target(shape)) else {
                continue;
            };
            let corners = target.turn.corners(target.rect);
            let bounds = Rect::from_points(&corners);
            painter.add(Mark::closed_line(corners, Stroke::new(2.0, person.color)));
            let Some(span) = selection.text else {
                person.label(ui, painter, bounds);
                continue;
            };
            let Some(field) = field(ui.ctx(), &mut kit.fonts, deck, selection, place) else {
                continue;
            };
            shade(painter, deck, selection, (span, &field), person.shade());
            if let Some(spot) = caret_spot(deck, selection, span, &field) {
                let ends = [spot.left_top(), spot.left_bottom()].map(|at| field.turn.apply(at));
                painter.line_segment(ends, Stroke::new(2.0, person.color));
                person.label(ui, painter, Rect::from_points(&ends).expand(3.0));
            }
        }
    }
}
