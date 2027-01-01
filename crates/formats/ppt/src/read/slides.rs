//! Слайды и заметки к ним.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_odraw::{Record, shapes};
use ro_slides::{LayoutId, Own, Shape, ShapeKind, Slide, SlideId, TextParagraph, TextRun};

use super::footers::Footer;
use super::outline::{self, Entry};
use super::shapes::Canvas;
use super::{
    FIRST, MAX_SLIDES, NOTES, Reader, SLIDES, footers, holders, paint, passage, tagged, transition,
};
use crate::ids;
use crate::lost::Loss;

/// Сведения о слайде: образец и что от него берётся.
struct Head {
    master: u32,
    has_objects: bool,
    has_scheme: bool,
    has_background: bool,
}

impl<'a> Reader<'a> {
    pub(super) fn read_slides(&mut self) {
        let mut entries = outline::entries(&self.document, SLIDES);
        entries.truncate(MAX_SLIDES);
        let mut notes = self.notes();
        let mut duplicates = HashSet::new();
        for (entry, number) in entries.iter().zip(FIRST..) {
            if self.slides.insert(entry.id, SlideId(number)).is_some() {
                duplicates.insert(entry.id);
            }
        }
        self.slides.retain(|id, _| !duplicates.contains(id));
        self.read_shows();
        for (entry, number) in entries.iter().zip(FIRST..) {
            let page = self.file.object(entry.object);
            let Some(page) = page.filter(|own| own.kind == ids::SLIDE) else {
                // Слайд остаётся пустым, чтобы номера и ссылки не сбились.
                self.lost.add(Loss::Damaged);
                self.deck.slides.push(Slide {
                    id: SlideId(number),
                    shows_master: true,
                    ..Slide::default()
                });
                continue;
            };
            let mut slide = self.slide(&page, entry, number);
            slide.notes = notes.remove(&entry.id).unwrap_or_default();
            self.deck.slides.push(slide);
        }
    }

    fn slide(&mut self, page: &Record<'a>, entry: &Entry<'a>, number: u32) -> Slide {
        let head = head(page).unwrap_or(Head {
            master: 0,
            has_objects: true,
            has_scheme: true,
            has_background: true,
        });
        let scheme = paint::scheme(page).filter(|_| !head.has_scheme);
        let layout = self.sheet(head.master, scheme).unwrap_or_default();
        let sheet = self.sheets.get(layout.0 as usize).cloned();
        let footer = footers::of_slide(page).unwrap_or_else(|| self.footer.clone());
        let mut slide = Slide {
            id: SlideId(number),
            layout,
            shows_master: head.has_objects,
            ..Slide::default()
        };
        if let Some(sheet) = sheet {
            let mut canvas = Canvas::new(&sheet, &footer);
            canvas.outline = &entry.texts;
            canvas.number = number - FIRST + 1;
            let (mut shapes, background) = self.shapes(page, &mut canvas);
            if head.has_objects {
                self.footer(&mut shapes, &mut canvas, layout);
            }
            slide.shapes = shapes;
            slide.background = background.filter(|_| !head.has_background);
        }
        let change = transition::read(page);
        slide.hidden = change.is_hidden;
        slide.transition = change.transition;
        if change.has_sound {
            self.lost.add(Loss::Sound);
        }
        let timeline = tagged(page, "___PPT10");
        if timeline.is_some_and(|own| own.child(ids::TIMELINE).is_some()) {
            self.lost.add(Loss::Animation);
        }
        slide.comments = self.comments(page);
        slide
    }

    /// Колонтитулы, которые PowerPoint 97–2003 берёт прямо с образца.
    fn footer(&mut self, shapes: &mut Vec<Shape>, canvas: &mut Canvas<'a, '_>, layout: LayoutId) {
        let Some(sheet) = self.sheets.get(layout.0 as usize).map(Arc::clone) else {
            return;
        };
        let Footer {
            date,
            automatic,
            has_number,
            text,
        } = canvas.footer.clone();
        let number = has_number.then(|| canvas.number.to_string());
        for below in &sheet.layout.page.shapes {
            let Some(key) = below.holder.clone() else {
                continue;
            };
            if canvas.taken.contains(&key) {
                continue;
            }
            let text = match key.kind.as_deref() {
                Some("dt") => date.clone().or_else(|| automatic.map(|_| String::new())),
                Some("ftr") => text.clone(),
                Some("sldNum") => number.clone(),
                _ => None,
            };
            let Some(text) = text else {
                continue;
            };
            let is_number = key.kind.as_deref() == Some("sldNum");
            // Вид колонтитула записан у фигуры образца.
            let line = below.text.iter().flatten().next().cloned();
            let line = line.unwrap_or_default();
            let run = TextRun {
                text,
                style: line
                    .runs
                    .first()
                    .map(|own| own.style.clone())
                    .unwrap_or_default(),
                is_number,
                locked: is_number,
                ..TextRun::default()
            };
            let run = match (key.kind.as_deref(), automatic) {
                (Some("dt"), Some(index)) => self.date_run(index, run),
                _ => run,
            };
            shapes.push(Shape {
                id: canvas.next(),
                name: below.name.clone(),
                kind: ShapeKind::Figure,
                holder: Some(key),
                own: Own::default(),
                text: Some(vec![TextParagraph {
                    runs: vec![run],
                    ..line
                }]),
                ..Shape::default()
            });
        }
    }

    /// Тексты заметок по номеру слайда.
    fn notes(&self) -> HashMap<u32, String> {
        let mut output = HashMap::new();
        for entry in outline::entries(&self.document, NOTES) {
            let page = self.file.object(entry.object);
            let Some(page) = page.filter(|own| own.kind == ids::NOTES) else {
                continue;
            };
            let slide = page
                .child(ids::NOTES_ATOM)
                .and_then(|own| own.input().u32());
            let drawing = page.child(ids::DRAWING);
            let mut text = String::new();
            for shape in drawing.iter().flat_map(|own| shapes(own.data)) {
                if !holders::kind(&shape).is_some_and(holders::is_notes) {
                    continue;
                }
                if let Some(own) = &shape.text {
                    text = passage::inside(own, &entry.texts).plain();
                }
            }
            if let Some(slide) = slide.filter(|_| !text.trim().is_empty()) {
                output.insert(slide, text);
            }
        }
        output
    }
}

fn head(page: &Record) -> Option<Head> {
    let mut input = page.child(ids::SLIDE_ATOM)?.input();
    input.skip(12)?;
    let master = input.u32()?;
    input.skip(4)?;
    let flags = input.u16()?;
    Some(Head {
        master,
        has_objects: flags & 1 != 0,
        has_scheme: flags & 2 != 0,
        has_background: flags & 4 != 0,
    })
}
