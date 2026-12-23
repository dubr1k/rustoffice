//! Анимация и переходы: добавление, порядок, настройка.

use ro_i18n::Phrase;

use crate::{
    EditError, Effect, Operation, Part, Presentation, Preset, Route, Selection, ShapeId, Slide,
    SlideId, SlidesTransaction, Start, Timing, Transition,
};

/// Какие эффекты слайда затрагивает правка.
fn known(slide: &Slide, at: usize) -> Result<(), EditError> {
    match at < slide.effects.len() {
        true => Ok(()),
        false => Err(EditError::UnknownPlace(at)),
    }
}

impl Presentation {
    fn change_effects(
        &self,
        slide: SlideId,
        label: Phrase,
        change: impl FnOnce(&mut Vec<Effect>) -> Result<(), EditError>,
    ) -> Result<SlidesTransaction, EditError> {
        self.index_of(slide)?;
        let mut effects = self.slide(slide)?.effects.clone();
        change(&mut effects)?;
        self.change_slide(slide, label, |slide| slide.effects = effects)
    }

    /// Добавляет эффект каждой фигуре. Первый ждёт щелчка, остальные идут
    /// вместе с ним. `by_paragraph` показывает абзацы текста по одному.
    pub fn add_effect(
        &self,
        slide: SlideId,
        shapes: &[ShapeId],
        preset: &Preset,
        variant: Option<u32>,
        by_paragraph: bool,
    ) -> Result<SlidesTransaction, EditError> {
        let build = |shape| preset.build(shape, variant);
        self.append_effects(slide, shapes, &build, by_paragraph)
    }

    /// Ведёт фигуры по своему пути.
    pub fn add_route(
        &self,
        slide: SlideId,
        shapes: &[ShapeId],
        route: &Route,
    ) -> Result<SlidesTransaction, EditError> {
        let build = |shape| {
            let mut effect = Preset::custom().build(shape, None);
            effect.set_route(route);
            effect
        };
        self.append_effects(slide, shapes, &build, false)
    }

    fn append_effects(
        &self,
        slide: SlideId,
        shapes: &[ShapeId],
        build: &dyn Fn(ShapeId) -> Effect,
        by_paragraph: bool,
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.slide(slide)?;
        let mut added = Vec::new();
        for (index, id) in shapes.iter().enumerate() {
            let shape = known.shape(*id)?;
            let effect = build(*id);
            let lines = shape.text.iter().flatten();
            let filled = lines.zip(0_u32..).filter(|(line, _)| !line.is_empty());
            let filled: Vec<u32> = filled.map(|(_, at)| at).collect();
            if by_paragraph && !filled.is_empty() {
                // Каждый пункт списка выходит по своему щелчку.
                added.extend(filled.into_iter().map(|at| Effect {
                    part: Part::Paragraphs(at, at),
                    ..effect.clone()
                }));
                continue;
            }
            added.push(Effect {
                start: if index == 0 {
                    Start::Click
                } else {
                    Start::With
                },
                ..effect
            });
        }
        let label = Phrase::new("Новая анимация", "Add animation");
        let edit = self.change_effects(slide, label, |effects| {
            effects.append(&mut added);
            Ok(())
        })?;
        Ok(edit.select(Selection::many(slide, shapes.to_vec())))
    }

    /// Меняет эффект с этим номером.
    pub fn change_effect(
        &self,
        slide: SlideId,
        at: usize,
        change: impl FnOnce(&mut Effect),
    ) -> Result<SlidesTransaction, EditError> {
        known(self.slide(slide)?, at)?;
        let label = Phrase::new("Настройка анимации", "Animation settings");
        self.change_effects(slide, label, |effects| {
            change(&mut effects[at]);
            Ok(())
        })
    }

    /// Запускает эффект щелчком по фигуре. `None` возвращает его в общий
    /// порядок.
    pub fn set_trigger(
        &self,
        slide: SlideId,
        at: usize,
        trigger: Option<ShapeId>,
    ) -> Result<SlidesTransaction, EditError> {
        let own = self.slide(slide)?;
        known(own, at)?;
        if let Some(trigger) = trigger {
            own.shape(trigger)?;
        }
        let label = Phrase::new("Запуск анимации", "Animation trigger");
        self.change_effects(slide, label, |effects| {
            effects[at].trigger = trigger;
            // Первый эффект фигуры начинается с самого щелчка по ней.
            let first = effects.iter().position(|own| own.trigger == trigger);
            if trigger.is_some() && first == Some(at) {
                effects[at].start = Start::Click;
            }
            Ok(())
        })
    }

    pub fn remove_effect(&self, slide: SlideId, at: usize) -> Result<SlidesTransaction, EditError> {
        known(self.slide(slide)?, at)?;
        let label = Phrase::new("Удаление анимации", "Delete animation");
        self.change_effects(slide, label, |effects| {
            effects.remove(at);
            Ok(())
        })
    }

    pub fn move_effect(
        &self,
        slide: SlideId,
        from: usize,
        to: usize,
    ) -> Result<SlidesTransaction, EditError> {
        known(self.slide(slide)?, from)?;
        let label = Phrase::new("Порядок анимации", "Reorder animation");
        self.change_effects(slide, label, |effects| {
            let effect = effects.remove(from);
            effects.insert(to.min(effects.len()), effect);
            Ok(())
        })
    }

    /// Задаёт переход одному слайду или всем. `None` убирает его.
    pub fn set_transition(
        &self,
        slide: SlideId,
        transition: Option<Transition>,
        everywhere: bool,
    ) -> Result<SlidesTransaction, EditError> {
        self.index_of(slide)?;
        let targets = self.slides.iter();
        let targets = targets.filter(|own| everywhere || own.id == slide);
        let operations = targets.filter_map(|own| {
            let mut next = transition.clone();
            if let Some(next) = &mut next {
                // Время шагов записано для своего слайда и его прежнего времени.
                let old = own.transition.as_ref();
                let kept = old.filter(|old| old.after == next.after);
                next.steps = kept.map_or(Vec::new(), |old| old.steps.clone());
            }
            (own.transition != next).then(|| {
                Operation::ReplaceSlide(Box::new(Slide {
                    transition: next,
                    ..own.clone()
                }))
            })
        });
        let label = Phrase::new("Переход слайда", "Slide transition");
        let edit = SlidesTransaction::new(label, operations.collect());
        Ok(edit.select(Selection::slide(slide)))
    }

    /// Убирает время всех слайдов: дальше их меняет докладчик.
    pub fn clear_timings(&self) -> SlidesTransaction {
        let operations = self.slides.iter().filter_map(|own| {
            let known = own.transition.as_ref()?;
            known.after?;
            let next = Transition {
                after: None,
                steps: Vec::new(),
                ..known.clone()
            };
            Some(Operation::ReplaceSlide(Box::new(Slide {
                transition: Some(next),
                ..own.clone()
            })))
        });
        let label = Phrase::new("Удаление времени слайдов", "Clear slide timings");
        SlidesTransaction::new(label, operations.collect())
    }
}

/// Слайд с записанным временем.
pub(super) fn timed(slide: &Slide, timing: &Timing) -> Slide {
    let mut next = slide.clone();
    let own = next.transition.get_or_insert(Transition {
        kind: None,
        ..Transition::default()
    });
    own.after = Some(timing.time);
    own.steps.clone_from(&timing.steps);
    next
}
