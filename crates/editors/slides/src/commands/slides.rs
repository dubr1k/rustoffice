//! Слайды: добавление, порядок, макет, фон, заметки и тема.

use ro_i18n::Phrase;
use ro_shapes::{Backdrop, Theme};

use super::text::clean;
use crate::{
    EditError, Frame, Holder, LayoutId, Operation, Placeholder, Presentation, Selection, Shape,
    ShapeId, ShapeKind, Slide, SlideId, SlidesTransaction, TextParagraph,
};

impl Presentation {
    /// Макет, который подходит следующему слайду: после титульного — обычный.
    pub fn next_layout(&self, after: Option<SlideId>) -> LayoutId {
        let current = after.and_then(|id| self.slide(id).ok());
        let kind = |id: LayoutId| self.layouts.get(id.0 as usize).map(|known| &known.kind);
        match current {
            Some(slide) if kind(slide.layout).is_some_and(|kind| kind != "title") => slide.layout,
            other => {
                let master = other
                    .and_then(|slide| self.layout(slide))
                    .map(|known| known.master);
                let same =
                    |at: &usize| master.is_none_or(|master| self.layouts[*at].master == master);
                let mut all = (0..self.layouts.len()).filter(same);
                let found = all.clone().find(|at| self.layouts[*at].kind == "obj");
                LayoutId(found.or_else(|| all.next()).unwrap_or(0) as u32)
            }
        }
    }

    /// Пустой слайд с заполнителями макета после указанного или в начале.
    pub fn add_slide(
        &self,
        after: Option<SlideId>,
        layout: LayoutId,
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.layouts.get(layout.0 as usize);
        let known = known.ok_or(EditError::UnknownPlace(layout.0 as usize))?;
        let at = match after {
            Some(after) => self.index_of(after)? + 1,
            None => 0,
        };
        let mut slide = Slide {
            id: self.free_slide(),
            layout,
            shows_master: true,
            ..Slide::default()
        };
        for holder in known.holders.iter().filter(|holder| is_filled(holder)) {
            let shape = self.holder_shape(layout, holder, slide.free_id(self.lane));
            slide.shapes.push(shape);
        }
        let selection = Selection::slide(slide.id);
        Ok(SlidesTransaction::single(
            Phrase::new("Новый слайд", "New slide"),
            Operation::InsertSlides {
                at,
                slides: vec![slide],
                sections: None,
                shows: None,
            },
        )
        .select(selection))
    }

    /// Пустая фигура слайда по заполнителю макета.
    fn holder_shape(&self, layout: LayoutId, holder: &Holder, id: ShapeId) -> Shape {
        let mut shape = Shape {
            id,
            name: holder.name.clone(),
            kind: ShapeKind::Figure,
            holder: Some(holder.key.clone()),
            text: Some(vec![TextParagraph::plain("")]),
            ..Shape::default()
        };
        shape.inherit(&self.inherited(layout, Some(&holder.key)));
        shape
    }

    pub fn duplicate_slide(&self, slide: SlideId) -> Result<SlidesTransaction, EditError> {
        let index = self.index_of(slide)?;
        let copy = Slide {
            id: self.free_slide(),
            // Обсуждение остаётся у оригинала.
            comments: Vec::new(),
            ..self.slides[index].clone()
        };
        let selection = Selection::slide(copy.id);
        Ok(SlidesTransaction::single(
            Phrase::new("Копия слайда", "Duplicate slide"),
            Operation::InsertSlides {
                at: index + 1,
                slides: vec![copy],
                sections: None,
                shows: None,
            },
        )
        .select(selection))
    }

    pub fn remove_slide(&self, slide: SlideId) -> Result<SlidesTransaction, EditError> {
        let index = self.index_of(slide)?;
        let near = self.slides.get(index + 1).or_else(|| {
            let previous = index.checked_sub(1)?;
            self.slides.get(previous)
        });
        let selection = near.map(|slide| Selection::slide(slide.id));
        Ok(SlidesTransaction::single(
            Phrase::new("Удаление слайда", "Delete slide"),
            Operation::RemoveSlides {
                at: index,
                count: 1,
                sections: None,
                shows: None,
            },
        )
        .select(selection.unwrap_or_default()))
    }

    /// Ставит слайд на место `to`, считая после переноса.
    pub fn move_slide(&self, slide: SlideId, to: usize) -> Result<SlidesTransaction, EditError> {
        let from = self.index_of(slide)?;
        let to = to.min(self.slides.len() - 1);
        let step = Operation::MoveSlide {
            from,
            to,
            sections: None,
        };
        let operations = if from == to { Vec::new() } else { vec![step] };
        let label = Phrase::new("Порядок слайдов", "Reorder slides");
        Ok(SlidesTransaction::new(label, operations).select(Selection::slide(slide)))
    }

    pub(super) fn change_slide(
        &self,
        slide: SlideId,
        label: Phrase,
        change: impl FnOnce(&mut Slide),
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.slide(slide)?;
        let mut output = known.clone();
        change(&mut output);
        let operations = match output == *known {
            true => Vec::new(),
            false => vec![Operation::ReplaceSlide(Box::new(output))],
        };
        Ok(SlidesTransaction::new(label, operations).select(Selection::slide(slide)))
    }

    /// Собственный фон слайда, макета или образца. `None` возвращает тот, что
    /// стоит за ним.
    pub fn set_background(
        &self,
        slide: SlideId,
        background: Option<Backdrop>,
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Фон слайда", "Slide background");
        self.change_slide(slide, label, |slide| slide.background = background)
    }

    pub fn set_notes(&self, slide: SlideId, notes: &str) -> Result<SlidesTransaction, EditError> {
        self.index_of(slide)?;
        let label = Phrase::new("Заметки", "Notes");
        let notes = clean(notes).replace(crate::LINE_BREAK, "\n");
        self.change_slide(slide, label, |slide| slide.notes = notes)
    }

    /// Переводит слайд на другой макет. Текст остаётся: заполнители находят пару
    /// по виду, лишние пустые исчезают, недостающие появляются.
    pub fn set_layout(
        &self,
        slide: SlideId,
        layout: LayoutId,
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.layouts.get(layout.0 as usize);
        let known = known.ok_or(EditError::UnknownPlace(layout.0 as usize))?;
        self.index_of(slide)?;
        let source = self.slide(slide)?;
        let mut free: Vec<&Holder> = known
            .holders
            .iter()
            .filter(|held| is_filled(held))
            .collect();
        let mut shapes = Vec::with_capacity(source.shapes.len());
        for shape in &source.shapes {
            let mut shape = shape.clone();
            if let Some(key) = &shape.holder {
                let same = |held: &&Holder| held.key.placeholder() == key.placeholder();
                let near = |held: &&Holder| {
                    held.key.family() == key.family()
                        && !matches!(key.placeholder(), Placeholder::Other)
                };
                let exact = free
                    .iter()
                    .position(|held| same(held) && held.key.index == key.index);
                let found = exact
                    .or_else(|| free.iter().position(same))
                    .or_else(|| free.iter().position(near));
                match found {
                    Some(at) => {
                        shape.holder = Some(free.remove(at).key.clone());
                        self.settle_in_holder(layout, &mut shape);
                    }
                    None if !is_service(key.placeholder()) && shape.is_empty_holder() => continue,
                    // Пары нет: место, которое задавал прежний макет, остаётся.
                    None => shape.own.frame = true,
                }
            }
            shape.inherit(&self.inherited(layout, shape.holder.as_ref()));
            shapes.push(shape);
        }
        let mut output = Slide {
            layout,
            shapes,
            ..source.clone()
        };
        for holder in free {
            let shape = self.holder_shape(layout, holder, output.free_id(self.lane));
            output.shapes.push(shape);
        }
        let label = Phrase::new("Макет слайда", "Slide layout");
        self.change_slide(slide, label, |slide| *slide = output)
    }

    /// Ставит фигуру на место её заполнителя. Таблица и диаграмма хранят рамку
    /// сами, остальные возвращаются под управление макета.
    fn settle_in_holder(&self, layout: LayoutId, shape: &mut Shape) {
        let is_framed = matches!(
            shape.kind,
            ShapeKind::Table | ShapeKind::Chart | ShapeKind::Diagram | ShapeKind::Unknown
        );
        shape.own.frame = is_framed;
        if !is_framed {
            return;
        }
        let mut probe = Shape {
            holder: shape.holder.clone(),
            ..Shape::default()
        };
        probe.inherit(&self.inherited(layout, shape.holder.as_ref()));
        if probe.frame.width == 0 || probe.frame.height == 0 {
            return;
        }
        shape.frame = probe.frame;
        shape.draw_diagram();
        if let Some(table) = &mut shape.table {
            // Высота таблицы следует за её строками.
            table.stretch_columns(probe.frame.width);
            shape.frame.width = table.widths.iter().sum();
            shape.frame.height = table.rows.iter().map(|row| row.height).sum();
        }
    }

    /// Меняет цвета и шрифты образца. Карта цветов остаётся его собственной.
    pub fn set_theme(&self, master: usize, theme: &Theme) -> Result<SlidesTransaction, EditError> {
        let known = self.masters.get(master);
        let known = known.ok_or(EditError::UnknownPlace(master))?;
        let theme = Theme {
            map: known.theme.map,
            ..theme.clone()
        };
        let operations = match theme == known.theme {
            true => Vec::new(),
            false => vec![Operation::SetTheme {
                master,
                theme: Box::new(theme),
            }],
        };
        Ok(SlidesTransaction::new(
            Phrase::new("Тема", "Theme"),
            operations,
        ))
    }

    /// Рамка новой фигуры посередине слайда.
    pub fn middle(&self, width: i64, height: i64) -> Frame {
        let scale = (self.width as f64 * 0.9 / width.max(1) as f64)
            .min(self.height as f64 * 0.9 / height.max(1) as f64)
            .min(1.0);
        let side = |value: i64| (value as f64 * scale).round() as i64;
        let (width, height) = (side(width), side(height));
        Frame::new(
            (self.width - width) / 2,
            (self.height - height) / 2,
            width,
            height,
        )
    }
}

/// Дата, колонтитул и номер: их добавляют отдельно.
fn is_service(kind: Placeholder) -> bool {
    matches!(
        kind,
        Placeholder::Date | Placeholder::Footer | Placeholder::SlideNumber
    )
}

/// Появляется ли заполнитель на новом слайде.
fn is_filled(holder: &Holder) -> bool {
    !is_service(holder.key.placeholder())
}
