//! Презентация.

use ro_i18n::Phrase;
use ro_properties::{Properties, Property};
use ro_session::Transaction;
use ro_slides::{EditError, Operation, Presentation, Selection, Shape, ShapeId, Slide};

use crate::{CLEANING, Count, Inspected, Trace, count};

/// Фигуры, которых на слайде не видно ни в какой момент показа.
fn outside(deck: &Presentation, slide: &Slide) -> Vec<ShapeId> {
    let is_outside = |shape: &&Shape| {
        let frame = shape.frame;
        let (mut wide, mut high) = (frame.width / 2, frame.height / 2);
        let (x, y) = (frame.x + wide, frame.y + high);
        if frame.rotation != 0 {
            // Повёрнутая фигура не выходит за круг вокруг своей середины.
            wide += high;
            high = wide;
        }
        x + wide <= 0 || y + high <= 0 || x - wide >= deck.width || y - high >= deck.height
    };
    // Анимация может вывести фигуру на слайд.
    let moves = |shape: &&Shape| slide.effects.iter().any(|known| known.shape == shape.id);
    let shapes = slide.shapes.iter().filter(is_outside);
    shapes
        .filter(|shape| !moves(shape))
        .map(|shape| shape.id)
        .collect()
}

impl Inspected for Presentation {
    fn statistics(&self) -> Vec<Count> {
        let shapes = || self.slides.iter().flat_map(|slide| &slide.shapes);
        let words = shapes().map(|shape| ro_text::count_words(&shape.plain_text()));
        let tables = shapes().filter_map(|shape| shape.table.as_ref());
        let cells = tables.flat_map(|table| table.plain().into_iter().flatten());
        let words =
            words.sum::<usize>() + cells.map(|text| ro_text::count_words(&text)).sum::<usize>();
        let noted = self
            .slides
            .iter()
            .filter(|slide| !slide.notes.trim().is_empty());
        vec![
            count("slides", Phrase::new("Слайды", "Slides"), self.slides.len()),
            count(
                "hidden_slides",
                Phrase::new("Скрытые слайды", "Hidden slides"),
                self.traces(Trace::HiddenSlides),
            ),
            count("words", Phrase::new("Слова", "Words"), words),
            count("shapes", Phrase::new("Фигуры", "Shapes"), shapes().count()),
            count(
                "slides_with_notes",
                Phrase::new("Слайды с заметками", "Slides with notes"),
                noted.count(),
            ),
        ]
    }

    fn traces(&self, trace: Trace) -> usize {
        let slides = self.slides.iter();
        match trace {
            Trace::Comments => slides.map(|slide| slide.comments.len()).sum(),
            Trace::HiddenSlides => slides.filter(|slide| slide.hidden).count(),
            Trace::Notes => slides
                .filter(|slide| !slide.notes.trim().is_empty())
                .count(),
            Trace::Outside => slides.map(|slide| outside(self, slide).len()).sum(),
            Trace::Properties => self.properties.len(),
            _ => 0,
        }
    }

    fn removal(&self, trace: Trace) -> Result<Transaction<Self>, EditError> {
        let mut operations = Vec::new();
        let mut selection = None;
        match trace {
            Trace::Comments => {
                let busy = self
                    .slides
                    .iter()
                    .filter(|slide| !slide.comments.is_empty());
                operations.extend(busy.map(|slide| Operation::SetComments {
                    slide: slide.id,
                    comments: Vec::new(),
                }));
            }
            Trace::HiddenSlides => {
                // С конца: места остальных при этом не меняются.
                for slide in self.slides.iter().rev().filter(|slide| slide.hidden) {
                    operations.extend(self.remove_slide(slide.id)?.operations);
                }
                let left = self.slides.iter().find(|slide| !slide.hidden);
                selection = left.map(|slide| Selection::slide(slide.id));
            }
            Trace::Notes => {
                for slide in self.slides.iter().filter(|slide| !slide.notes.is_empty()) {
                    operations.extend(self.set_notes(slide.id, "")?.operations);
                }
            }
            Trace::Outside => {
                for slide in &self.slides {
                    let shapes = outside(self, slide);
                    if !shapes.is_empty() {
                        operations.extend(self.remove_shapes(slide.id, &shapes)?.operations);
                        selection = selection.or(Some(Selection::slide(slide.id)));
                    }
                }
            }
            Trace::Properties => return Ok(self.describe(Properties::default())),
            _ => {}
        }
        let mut edit = Transaction::new(CLEANING, operations);
        if !edit.operations.is_empty() {
            edit.selection = selection;
        }
        Ok(edit)
    }

    fn editable(&self) -> &'static [Property] {
        Property::OFFICE
    }

    fn properties(&self) -> Option<&Properties> {
        Some(&self.properties)
    }

    fn set_properties(&self, properties: Properties) -> Vec<Operation> {
        vec![Operation::SetProperties(Box::new(properties))]
    }
}
