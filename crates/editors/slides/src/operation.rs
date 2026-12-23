use ro_session::Model;
use ro_shapes::Theme;

use crate::{
    Comment, CustomShows, EditError, Effect, Frame, Layout, LayoutId, Media, Presentation,
    Sections, Shape, ShapeId, ShowOptions, Slide, SlideId, TextParagraph, TextPlace,
};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Operation {
    SetFrame {
        slide: SlideId,
        shape: ShapeId,
        frame: Frame,
        own: bool,
    },
    /// Заменяет `count` абзацев, начиная с `first`.
    ReplaceParagraphs {
        place: TextPlace,
        first: usize,
        count: usize,
        with: Vec<TextParagraph>,
    },
    SetHidden {
        slide: SlideId,
        hidden: bool,
    },
    /// Меняет анимацию слайда целиком.
    SetEffects {
        slide: SlideId,
        effects: Vec<Effect>,
    },
    /// Меняет обсуждения слайда целиком.
    SetComments {
        slide: SlideId,
        comments: Vec<Comment>,
    },
    /// Сведения о файле целиком.
    SetProperties(Box<ro_properties::Properties>),
    /// Проект VBA целиком. `None` — макросов нет.
    SetMacros(Option<std::sync::Arc<ro_macros::Project>>),
    InsertSlides {
        at: usize,
        slides: Vec<Slide>,
        /// Состав секций после правки. `None` выводит его из соседей.
        sections: Option<Sections>,
        /// Произвольные показы после правки. `None` оставляет прежние.
        shows: Option<CustomShows>,
    },
    RemoveSlides {
        at: usize,
        count: usize,
        /// Состав секций после правки. `None` выводит его из соседей.
        sections: Option<Sections>,
        /// Произвольные показы после правки. `None` убирает из них эти слайды.
        shows: Option<CustomShows>,
    },
    /// Исходные индексы слайдов в новом порядке.
    ReorderSlides {
        order: Vec<usize>,
        sections: Sections,
    },
    MoveSlide {
        from: usize,
        to: usize,
        /// Состав секций после правки. `None` выводит его из соседей.
        sections: Option<Sections>,
    },
    /// Меняет состав секций. Слайды остаются на местах.
    SetSections(Sections),
    /// Меняет произвольные показы целиком.
    SetCustomShows(CustomShows),
    SetShowOptions(ShowOptions),
    /// Переносит секцию вместе со слайдами.
    MoveSection {
        from: usize,
        to: usize,
    },
    /// Меняет слайд целиком: макет, фон, заметки. Номер остаётся прежним.
    ReplaceSlide(Box<Slide>),
    InsertShapes {
        slide: SlideId,
        at: usize,
        shapes: Vec<Shape>,
    },
    RemoveShapes {
        slide: SlideId,
        at: usize,
        count: usize,
    },
    MoveShape {
        slide: SlideId,
        from: usize,
        to: usize,
    },
    /// Меняет фигуру целиком. Номер остаётся прежним.
    ReplaceShape {
        slide: SlideId,
        shape: Box<Shape>,
    },
    SetTheme {
        master: usize,
        theme: Box<Theme>,
    },
    /// Вставляет макет на место `at`. Номера следующих сдвигаются.
    InsertLayout {
        at: usize,
        layout: Box<Layout>,
    },
    /// Убирает макет, которым не пользуются слайды.
    RemoveLayout {
        at: usize,
    },
    RenameLayout {
        layout: LayoutId,
        name: String,
    },
    AddMedia {
        name: String,
        media: Media,
    },
    RemoveMedia {
        name: String,
    },
}

impl Model for Presentation {
    type Operation = Operation;
    type Selection = crate::Selection;
    type Error = EditError;

    fn apply(&mut self, operation: &Operation) -> Result<Operation, EditError> {
        let inverse = self.perform(operation)?;
        // Правка образца или макета сразу видна на всём, что от него зависит.
        if let Some(page) = operation.page() {
            self.refresh(page);
        }
        Ok(inverse)
    }
}

impl Operation {
    /// Образец или макет, фигуры которого меняет операция.
    fn page(&self) -> Option<SlideId> {
        let slide = match self {
            Self::SetFrame { slide, .. }
            | Self::InsertShapes { slide, .. }
            | Self::RemoveShapes { slide, .. }
            | Self::MoveShape { slide, .. }
            | Self::ReplaceShape { slide, .. } => *slide,
            Self::ReplaceParagraphs { place, .. } => place.slide,
            Self::ReplaceSlide(slide) => slide.id,
            _ => return None,
        };
        slide.is_page().then_some(slide)
    }
}

impl Presentation {
    fn perform(&mut self, operation: &Operation) -> Result<Operation, EditError> {
        match operation {
            Operation::SetFrame {
                slide,
                shape,
                frame,
                own,
            } => {
                if !frame.is_valid() {
                    return Err(EditError::InvalidFrame);
                }
                let target = self.shape_mut(*slide, *shape)?;
                let before = Operation::SetFrame {
                    slide: *slide,
                    shape: *shape,
                    frame: std::mem::replace(&mut target.frame, *frame),
                    own: std::mem::replace(&mut target.own.frame, *own),
                };
                target.draw_diagram();
                Ok(before)
            }
            Operation::ReplaceParagraphs {
                place,
                first,
                count,
                with,
            } => self.replace_paragraphs(*place, *first, *count, with),
            Operation::SetHidden { slide, hidden } => {
                let index = self.index_of(*slide)?;
                let previous = std::mem::replace(&mut self.slides[index].hidden, *hidden);
                Ok(Operation::SetHidden {
                    slide: *slide,
                    hidden: previous,
                })
            }
            Operation::SetEffects { slide, effects } => {
                let index = self.index_of(*slide)?;
                let known = &mut self.slides[index].effects;
                Ok(Operation::SetEffects {
                    slide: *slide,
                    effects: std::mem::replace(known, effects.clone()),
                })
            }
            Operation::SetComments { slide, comments } => {
                let index = self.index_of(*slide)?;
                let known = &mut self.slides[index].comments;
                Ok(Operation::SetComments {
                    slide: *slide,
                    comments: std::mem::replace(known, comments.clone()),
                })
            }
            Operation::SetMacros(macros) => {
                let before = std::mem::replace(&mut self.macros, macros.clone());
                Ok(Operation::SetMacros(before))
            }
            Operation::SetProperties(properties) => {
                let before = std::mem::replace(&mut self.properties, (**properties).clone());
                Ok(Operation::SetProperties(Box::new(before)))
            }
            Operation::InsertSlides {
                at,
                slides,
                sections,
                shows,
            } => {
                if *at > self.slides.len() {
                    return Err(EditError::UnknownPlace(*at));
                }
                slides.iter().try_for_each(check_frames)?;
                for (index, slide) in slides.iter().enumerate() {
                    let mut others = slides[..index].iter().chain(&self.slides);
                    if others.any(|other| other.id == slide.id) {
                        return Err(EditError::SameNumber);
                    }
                }
                let sections = match sections {
                    Some(known) => known.clone(),
                    None => self.sections_with(*at, slides.len()),
                };
                self.check_sections(&sections, self.slides.len() + slides.len())?;
                self.slides.splice(*at..*at, slides.iter().cloned());
                self.renumber();
                let sections = Some(std::mem::replace(&mut self.sections, sections));
                let known = self.custom_shows.clone();
                if let Some(shows) = shows {
                    self.custom_shows = shows.clone();
                }
                Ok(Operation::RemoveSlides {
                    at: *at,
                    count: slides.len(),
                    sections,
                    shows: Some(known),
                })
            }
            Operation::RemoveSlides {
                at,
                count,
                sections,
                shows,
            } => {
                let end = at + count;
                if end > self.slides.len() {
                    return Err(EditError::UnknownPlace(end));
                }
                let sections = match sections {
                    Some(known) => known.clone(),
                    None => self.sections_without(*at..end),
                };
                self.check_sections(&sections, self.slides.len() - count)?;
                let slides: Vec<Slide> = self.slides.drain(*at..end).collect();
                let shows = shows.clone().unwrap_or_else(|| {
                    let gone: Vec<SlideId> = slides.iter().map(|slide| slide.id).collect();
                    self.shows_without(&gone)
                });
                self.renumber();
                Ok(Operation::InsertSlides {
                    at: *at,
                    slides,
                    sections: Some(std::mem::replace(&mut self.sections, sections)),
                    shows: Some(std::mem::replace(&mut self.custom_shows, shows)),
                })
            }
            Operation::ReorderSlides { order, sections } => self.reorder_slides(order, sections),
            Operation::MoveSlide { from, to, sections } => {
                let sections = match sections {
                    Some(known) => known.clone(),
                    None => self.sections_moved(*from, *to),
                };
                self.check_sections(&sections, self.slides.len())?;
                carry(&mut self.slides, *from, *to)?;
                self.renumber();
                Ok(Operation::MoveSlide {
                    from: *to,
                    to: *from,
                    sections: Some(std::mem::replace(&mut self.sections, sections)),
                })
            }
            Operation::SetSections(sections) => {
                self.check_sections(sections, self.slides.len())?;
                let previous = std::mem::replace(&mut self.sections, sections.clone());
                Ok(Operation::SetSections(previous))
            }
            Operation::SetCustomShows(shows) => {
                self.check_shows(shows)?;
                let previous = std::mem::replace(&mut self.custom_shows, shows.clone());
                Ok(Operation::SetCustomShows(previous))
            }
            Operation::SetShowOptions(options) => {
                let previous = std::mem::replace(&mut self.show_options, *options);
                Ok(Operation::SetShowOptions(previous))
            }
            Operation::MoveSection { from, to } => {
                let mut sections = self.sections.to_vec();
                let slides = self.section_range(*from).unwrap_or_default();
                carry(&mut sections, *from, *to)?;
                let block: Vec<Slide> = self.slides.drain(slides).collect();
                let at: usize = sections[..*to].iter().map(|known| known.count).sum();
                self.slides.splice(at..at, block);
                self.sections = sections.into();
                self.renumber();
                Ok(Operation::MoveSection {
                    from: *to,
                    to: *from,
                })
            }
            Operation::ReplaceSlide(slide) => {
                check_frames(slide)?;
                let known = self.slide_mut(slide.id)?;
                let previous = std::mem::replace(known, (**slide).clone());
                Ok(Operation::ReplaceSlide(Box::new(previous)))
            }
            Operation::InsertShapes { slide, at, shapes } => {
                let known = &mut self.slide_mut(*slide)?.shapes;
                if *at > known.len() {
                    return Err(EditError::UnknownPlace(*at));
                }
                for (index, shape) in shapes.iter().enumerate() {
                    let mut others = shapes[..index].iter().chain(known.iter());
                    if others.any(|other| other.id == shape.id) {
                        return Err(EditError::SameNumber);
                    }
                    if !shape.frame.is_valid() {
                        return Err(EditError::InvalidFrame);
                    }
                }
                known.splice(*at..*at, shapes.iter().cloned());
                Ok(Operation::RemoveShapes {
                    slide: *slide,
                    at: *at,
                    count: shapes.len(),
                })
            }
            Operation::RemoveShapes { slide, at, count } => {
                let known = &mut self.slide_mut(*slide)?.shapes;
                let end = at + count;
                if end > known.len() {
                    return Err(EditError::UnknownPlace(end));
                }
                Ok(Operation::InsertShapes {
                    slide: *slide,
                    at: *at,
                    shapes: known.drain(*at..end).collect(),
                })
            }
            Operation::MoveShape { slide, from, to } => {
                carry(&mut self.slide_mut(*slide)?.shapes, *from, *to)?;
                Ok(Operation::MoveShape {
                    slide: *slide,
                    from: *to,
                    to: *from,
                })
            }
            Operation::ReplaceShape { slide, shape } => {
                if !shape.frame.is_valid() {
                    return Err(EditError::InvalidFrame);
                }
                let target = self.shape_mut(*slide, shape.id)?;
                let previous = std::mem::replace(target, (**shape).clone());
                Ok(Operation::ReplaceShape {
                    slide: *slide,
                    shape: Box::new(previous),
                })
            }
            Operation::SetTheme { master, theme } => {
                let slot = self.masters.get_mut(*master);
                let slot = slot.ok_or(EditError::UnknownPlace(*master))?;
                let known = std::sync::Arc::make_mut(slot);
                let previous = std::mem::replace(&mut known.theme, (**theme).clone());
                Ok(Operation::SetTheme {
                    master: *master,
                    theme: Box::new(previous),
                })
            }
            Operation::InsertLayout { at, layout } => {
                self.insert_layout(*at, layout)?;
                Ok(Operation::RemoveLayout { at: *at })
            }
            Operation::RemoveLayout { at } => {
                let layout = Box::new(self.remove_layout_at(*at)?);
                Ok(Operation::InsertLayout { at: *at, layout })
            }
            Operation::RenameLayout { layout, name } => {
                let layouts = std::sync::Arc::make_mut(&mut self.layouts);
                let known = layouts.get_mut(layout.0 as usize);
                let known = known.ok_or(EditError::UnknownPlace(layout.0 as usize))?;
                Ok(Operation::RenameLayout {
                    layout: *layout,
                    name: std::mem::replace(&mut known.name, name.clone()),
                })
            }
            Operation::AddMedia { name, media } => {
                if self.media.contains_key(name) {
                    return Err(EditError::SameNumber);
                }
                self.media.insert(name.clone(), media.clone());
                Ok(Operation::RemoveMedia { name: name.clone() })
            }
            Operation::RemoveMedia { name } => {
                let media = self.media.remove(name).ok_or(EditError::UnknownPlace(0))?;
                Ok(Operation::AddMedia {
                    name: name.clone(),
                    media,
                })
            }
        }
    }
}

fn check_frames(slide: &Slide) -> Result<(), EditError> {
    match slide.shapes.iter().all(|shape| shape.frame.is_valid()) {
        true => Ok(()),
        false => Err(EditError::InvalidFrame),
    }
}

/// Переносит элемент на новое место. `to` — его номер после переноса.
fn carry<T>(items: &mut Vec<T>, from: usize, to: usize) -> Result<(), EditError> {
    if from.max(to) >= items.len() {
        return Err(EditError::UnknownPlace(from.max(to)));
    }
    let item = items.remove(from);
    items.insert(to, item);
    Ok(())
}

impl Presentation {
    fn shape_mut(&mut self, slide: SlideId, shape: ShapeId) -> Result<&mut Shape, EditError> {
        self.slide_mut(slide)?
            .shapes
            .iter_mut()
            .find(|candidate| candidate.id == shape)
            .ok_or(EditError::UnknownShape(shape))
    }

    fn replace_paragraphs(
        &mut self,
        place: TextPlace,
        first: usize,
        count: usize,
        with: &[TextParagraph],
    ) -> Result<Operation, EditError> {
        let target = self.shape_mut(place.slide, place.shape)?;
        let missing = || EditError::NoText(target.name.clone());
        let paragraphs = match place.cell {
            Some((row, column)) => {
                let missing = missing();
                let table = target.table.as_mut();
                let row = table.and_then(|table| table.rows.get_mut(row));
                let cell = row.and_then(|row| row.cells.get_mut(column));
                &mut cell.ok_or(missing)?.text
            }
            None => {
                let missing = missing();
                target.text.as_mut().ok_or(missing)?
            }
        };
        let end = first + count;
        if end > paragraphs.len() {
            return Err(EditError::UnknownParagraph(end));
        }
        if paragraphs.len() - count + with.len() == 0 {
            return Err(EditError::UnknownParagraph(0));
        }
        let previous = paragraphs
            .splice(first..end, with.iter().cloned())
            .collect();
        Ok(Operation::ReplaceParagraphs {
            place,
            first,
            count: with.len(),
            with: previous,
        })
    }
}

impl Presentation {
    /// Обновляет поля с номером слайда после изменения порядка.
    pub(crate) fn renumber(&mut self) {
        for (index, slide) in self.slides.iter_mut().enumerate() {
            let number = (index + 1).to_string();
            let lines = slide.shapes.iter_mut().flat_map(|shape| &mut shape.text);
            let runs = lines.flatten().flat_map(|line| &mut line.runs);
            for run in runs.filter(|run| run.is_number) {
                run.text.clone_from(&number);
            }
        }
    }
}
