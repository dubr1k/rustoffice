//! Строки и изображения самой страницы.

use ro_i18n::Phrase;

use super::MIN_SIDE;
use crate::content::MAX_TEXT;
use crate::{
    Document, EditError, ImageEdit, LineEdit, Operation, Page, Part, PdfTransaction, Picture,
    Point, Rect,
};

/// Что меняется в строке. Остальное остаётся прежним.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LineChange {
    pub text: Option<String>,
    /// Новый левый верхний угол на странице.
    pub corner: Option<Point>,
    pub size: Option<f32>,
    pub color: Option<[u8; 3]>,
}

/// Пределы кегля в пунктах.
const SIZES: std::ops::RangeInclusive<f32> = 1.0..=1000.0;

impl Page {
    /// Правка строки после изменения. Новое место держит строку на странице.
    fn changed(&self, line: usize, change: &LineChange) -> Result<LineEdit, EditError> {
        let shown = self.text.get(line).filter(|line| !line.is_blank());
        let shown = shown.ok_or(EditError::UnknownPart(Part::Line(line)))?;
        let mut edit = self
            .line_edit(line)
            .ok_or(EditError::UnknownPart(Part::Line(line)))?;
        if let Some(text) = &change.text {
            if text.chars().any(char::is_control) {
                return Err(EditError::OneLine);
            }
            if text.chars().count() > MAX_TEXT {
                return Err(EditError::TextTooLong);
            }
            edit.text = text.trim().to_owned();
        }
        // После отдельной правки геометрии строка не привязана к прежней правой границе.
        if change.text.is_some() || change.size.is_some() || change.corner.is_some() {
            edit.paragraph_width = None;
        }
        if let Some(size) = change.size {
            if !SIZES.contains(&size) {
                return Err(EditError::InvalidLineSize);
            }
            edit.scale = size / edit.origin.size().max(0.1);
        }
        if change.color.is_some() {
            edit.color = change.color;
        }
        if let Some(corner) = change.corner {
            let rect = Rect {
                x: corner.x,
                y: corner.y,
                ..shown.rect
            };
            let rect = self.part_place(Part::Line(line), rect)?;
            let (from, to) = (self.straight(&shown.rect), self.straight(&rect));
            edit.shift.x += to.x - from.x;
            edit.shift.y += to.y - from.y;
        }
        Ok(edit)
    }

    /// Место строки или изображения: за край страницы они не выходят, а
    /// строка сохраняет размер.
    pub fn part_place(&self, part: Part, rect: Rect) -> Result<Rect, EditError> {
        let before = self.part_rect(part).ok_or(EditError::UnknownPart(part))?;
        let rect = match part {
            Part::Line(_) => Rect {
                x: rect.x,
                y: rect.y,
                ..before
            },
            Part::Image(_) => rect,
        };
        let is_known = |side: f32, known: f32, room: f32| {
            side >= MIN_SIDE.min(known) - 0.01 && side <= room.max(known) + 0.01
        };
        if !rect.is_finite()
            || !is_known(rect.width, before.width, self.width)
            || !is_known(rect.height, before.height, self.height)
        {
            return Err(EditError::InvalidRegion);
        }
        let inside = |at: f32, side: f32, room: f32| at.max(0.0).min((room - side).max(0.0));
        Ok(Rect {
            x: inside(rect.x, rect.width, self.width),
            y: inside(rect.y, rect.height, self.height),
            ..rect
        })
    }
}

fn one(label: Phrase, operation: Operation) -> PdfTransaction {
    PdfTransaction::single(label, operation)
}

impl Document {
    /// Меняет текст, место и вид строки страницы.
    pub fn change_line(
        &self,
        page: usize,
        line: usize,
        change: &LineChange,
    ) -> Result<PdfTransaction, EditError> {
        let edit = self.page(page)?.changed(line, change)?;
        let label = match edit.text.is_empty() {
            true => Phrase::new("Удаление строки", "Delete line"),
            false => Phrase::new("Правка строки", "Edit line"),
        };
        let edit = (!edit.is_idle()).then(|| Box::new(edit));
        Ok(one(label, Operation::SetLine { page, line, edit }))
    }

    fn image(&self, page: usize, image: usize) -> Result<ImageEdit, EditError> {
        let sheet = self.page(page)?;
        let part = Part::Image(image);
        let known = sheet.part_rect(part).and(sheet.image_edit(image));
        known.ok_or(EditError::UnknownPart(part))
    }

    fn set_image(
        &self,
        page: usize,
        image: usize,
        edit: ImageEdit,
        label: Phrase,
    ) -> PdfTransaction {
        let edit = (!edit.is_idle()).then(|| Box::new(edit));
        one(label, Operation::SetImage { page, image, edit })
    }

    /// Сдвигает и растягивает изображение страницы.
    pub fn place_image(
        &self,
        page: usize,
        image: usize,
        rect: Rect,
    ) -> Result<PdfTransaction, EditError> {
        let mut edit = self.image(page, image)?;
        let sheet = self.page(page)?;
        let rect = sheet.part_place(Part::Image(image), rect)?;
        edit.rect = Some(sheet.straight(&rect));
        let label = Phrase::new("Место изображения", "Image position");
        Ok(self.set_image(page, image, edit, label))
    }

    /// Кладёт другое изображение на место прежнего, без искажения.
    pub fn swap_image(
        &self,
        page: usize,
        image: usize,
        mut picture: Picture,
        area: Option<Rect>,
    ) -> Result<PdfTransaction, EditError> {
        let mut edit = self.image(page, image)?;
        let sheet = self.page(page)?;
        let place = match area {
            Some(area) => self.region(page, area)?,
            None => sheet
                .part_rect(Part::Image(image))
                .ok_or(EditError::UnknownPart(Part::Image(image)))?,
        };
        let place = picture.fitted(&place);
        edit.rect = Some(sheet.straight(&place));
        // Правка хранится в осях исходной страницы, а видно повёрнутую.
        for _ in 0..(4 - sheet.turns % 4) % 4 {
            picture.turn();
        }
        edit.picture = Some(picture);
        let label = Phrase::new("Замена изображения", "Replace image");
        Ok(self.set_image(page, image, edit, label))
    }

    /// Удаляет строку или изображение страницы.
    pub fn remove_part(&self, page: usize, part: Part) -> Result<PdfTransaction, EditError> {
        match part {
            Part::Line(line) => {
                let change = LineChange {
                    text: Some(String::new()),
                    ..LineChange::default()
                };
                self.change_line(page, line, &change)
            }
            Part::Image(image) => {
                let mut edit = self.image(page, image)?;
                (edit.rect, edit.picture) = (None, None);
                let label = Phrase::new("Удаление изображения", "Delete image");
                Ok(self.set_image(page, image, edit, label))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PdfSession, TextFragment};

    fn session() -> PdfSession {
        let mut page = Page::blank(200.0, 100.0);
        page.text.push(TextFragment {
            text: "Total: 50".to_owned(),
            rect: Rect::new(20.0, 30.0, 45.0, 10.0),
        });
        page.images.push(Rect::new(100.0, 10.0, 40.0, 20.0));
        PdfSession::new(Document {
            pages: vec![page],
            ..Document::default()
        })
    }

    #[test]
    fn line_keeps_its_origin_through_turns_and_undo() {
        let mut session = session();
        let before = session.model().clone();
        let change = LineChange {
            text: Some("Total: 75".to_owned()),
            corner: Some(Point { x: 30.0, y: 30.0 }),
            ..LineChange::default()
        };
        let edit = session.model().change_line(0, 0, &change).unwrap();
        session.commit(edit).unwrap();
        let turn = session.model().turn_pages(0..1, 1).unwrap();
        session.commit(turn).unwrap();
        let page = &session.model().pages[0];
        assert_eq!(page.text[0].text, "Total: 75");
        assert_eq!(page.line_edits[&0].origin, before.pages[0].text[0]);
        assert_eq!(page.line_edits[&0].shift, Point { x: 10.0, y: 0.0 });
        assert!(session.undo() && session.undo());
        assert_eq!(session.model().pages[0].text[0].text, "Total: 50");
        assert!(session.model().pages[0].line_edits.is_empty());
    }

    #[test]
    fn removed_parts_keep_other_numbers() {
        let mut session = session();
        for part in [Part::Line(0), Part::Image(0)] {
            let edit = session.model().remove_part(0, part).unwrap();
            session.commit(edit).unwrap();
            assert!(session.model().remove_part(0, part).is_err());
        }
        let page = &session.model().pages[0];
        assert_eq!((page.text.len(), page.images.len()), (1, 1));
        assert_eq!(page.shown_images().count(), 0);
        assert!(page.part_at(Point { x: 25.0, y: 35.0 }).is_none());
    }

    #[test]
    fn line_stays_on_the_page() {
        let session = session();
        let change = LineChange {
            corner: Some(Point { x: 190.0, y: -5.0 }),
            ..LineChange::default()
        };
        let edit = session.model().pages[0].changed(0, &change).unwrap();
        assert_eq!(edit.fragment().rect, Rect::new(155.0, 0.0, 45.0, 10.0));
        let change = LineChange {
            text: Some("a\nb".to_owned()),
            ..LineChange::default()
        };
        let refused = session.model().change_line(0, 0, &change);
        assert_eq!(refused.err(), Some(EditError::OneLine));
    }
}
