//! Вставка звука и видео, закадровый голос слайдов.

use std::collections::BTreeMap;

use ro_i18n::Phrase;

use super::animation::timed;
use super::shapes::media_name;
use crate::{
    Action, Change, EMU_PER_POINT, EditError, Effect, EffectClass, Frame, Media, Operation,
    Playback, Presentation, Recording, Selection, Shape, ShowOptions, Slide, SlideId,
    SlidesTransaction, Start, Timing, Track,
};

/// Сторона значка звука в пунктах.
const ICON: i64 = 48;

impl Presentation {
    /// Рамка записи: кадр видео целиком на слайде или значок звука.
    pub fn recording_frame(&self, recording: &Recording) -> Frame {
        if !recording.is_video {
            return self.middle(ICON * EMU_PER_POINT, ICON * EMU_PER_POINT);
        }
        let (width, height) = recording.size.unwrap_or((960, 540));
        let (width, height) = (i64::from(width.max(1)), i64::from(height.max(1)));
        // Видео занимает две трети ширины, пропорции кадра сохраняются.
        let wide = self.width * 2 / 3;
        self.middle(wide, wide * height / width)
    }

    /// Кладёт запись на слайд. Она запускается следующим щелчком показа.
    pub fn add_recording(
        &self,
        slide: SlideId,
        name: &str,
        frame: Frame,
        recording: &Recording,
        description: &str,
    ) -> Result<SlidesTransaction, EditError> {
        self.index_of(slide)?;
        let known = self.slide(slide)?;
        let poster = Track::poster(recording.is_video);
        let mut all: BTreeMap<String, Media> = self.media.clone();
        let mut operations = Vec::new();
        let mut place = |media: &Media| {
            let (name, is_new) = media_name(&all, media, self.lane);
            if is_new {
                all.insert(name.clone(), media.clone());
                operations.push(Operation::AddMedia {
                    name: name.clone(),
                    media: media.clone(),
                });
            }
            name
        };
        let (picture, resource) = (place(&poster), place(&recording.media));
        let mut shape = Shape::picture(name, frame, picture, description);
        shape.id = known.free_id(self.lane);
        shape.track = Some(Track {
            is_video: recording.is_video,
            resource,
            is_external: false,
            is_narration: false,
            playback: Playback::default(),
        });
        shape.inherit(&self.inherited(known.layout, None));
        let play = Change::Command {
            name: "playFrom(0.0)".to_owned(),
        };
        let effect = Effect {
            shape: shape.id,
            class: EffectClass::Media,
            preset: 1,
            start: Start::Click,
            actions: vec![Action::new(play, 0, recording.duration.unwrap_or(1).max(1))],
            ..Effect::default()
        };
        let selection = Selection::shape(slide, shape.id);
        let mut next = Slide {
            effects: known.effects.clone(),
            ..known.clone()
        };
        next.shapes.push(shape);
        next.effects.push(effect);
        operations.push(Operation::ReplaceSlide(Box::new(next)));
        let label = match recording.is_video {
            true => Phrase::new("Новое видео", "New video"),
            false => Phrase::new("Новый звук", "New audio"),
        };
        Ok(SlidesTransaction::new(label, operations).select(selection))
    }

    /// Записывает время слайдов и голос докладчика одной правкой. Новый голос
    /// заменяет прежний голос своего слайда. `name` — имя значка.
    pub fn record_show(
        &self,
        timings: &[Timing],
        voices: &[(SlideId, Recording)],
        name: &str,
    ) -> Result<SlidesTransaction, EditError> {
        let mut all: BTreeMap<String, Media> = self.media.clone();
        let mut operations = Vec::new();
        for timing in timings {
            let known = self.slide(timing.slide)?;
            let mut next = timed(known, timing);
            let own = voices.iter().find(|(slide, _)| *slide == timing.slide);
            if let Some((_, recording)) = own {
                let poster = Track::poster(false);
                let names = [&poster, &recording.media].map(|media| {
                    let (name, is_new) = media_name(&all, media, self.lane);
                    if is_new {
                        all.insert(name.clone(), media.clone());
                        operations.push(Operation::AddMedia {
                            name: name.clone(),
                            media: media.clone(),
                        });
                    }
                    name
                });
                self.speak(&mut next, name, names);
            }
            if next != *known {
                operations.push(Operation::ReplaceSlide(Box::new(next)));
            }
        }
        let options = ShowOptions {
            uses_timings: true,
            plays_voice: self.show_options.plays_voice || !voices.is_empty(),
            ..self.show_options
        };
        if options != self.show_options {
            operations.push(Operation::SetShowOptions(options));
        }
        let label = match voices.is_empty() {
            true => Phrase::new("Время слайдов", "Slide timings"),
            false => Phrase::new("Запись показа", "Slide show recording"),
        };
        Ok(SlidesTransaction::new(label, operations))
    }

    /// Ставит значок голоса в угол слайда. Голос начинается сам вместе с
    /// первым шагом анимации и ни одного шага не задерживает.
    fn speak(&self, slide: &mut Slide, name: &str, [picture, resource]: [String; 2]) {
        silence(slide);
        let side = ICON * EMU_PER_POINT;
        let edge = side / 4;
        let (x, y) = (self.width - side - edge, self.height - side - edge);
        let mut shape = Shape::picture(name, Frame::new(x, y, side, side), picture, "");
        shape.id = slide.free_id(self.lane);
        shape.track = Some(Track {
            is_video: false,
            resource,
            is_external: false,
            is_narration: true,
            playback: Playback {
                hides: true,
                ..Playback::default()
            },
        });
        shape.inherit(&self.inherited(slide.layout, None));
        let play = Change::Command {
            name: "playFrom(0.0)".to_owned(),
        };
        let effect = Effect {
            shape: shape.id,
            class: EffectClass::Media,
            preset: 1,
            start: Start::With,
            actions: vec![Action::new(play, 0, 1)],
            ..Effect::default()
        };
        slide.shapes.push(shape);
        slide.effects.insert(0, effect);
    }

    /// Убирает закадровый голос всех слайдов.
    pub fn clear_voices(&self) -> SlidesTransaction {
        let voiced = self.slides.iter().filter(|slide| slide.has_voice());
        let operations = voiced.map(|slide| {
            let mut next = slide.clone();
            silence(&mut next);
            Operation::ReplaceSlide(Box::new(next))
        });
        let label = Phrase::new("Удаление закадрового голоса", "Clear narrations");
        SlidesTransaction::new(label, operations.collect())
    }
}

/// Убирает со слайда голос вместе с его запуском.
fn silence(slide: &mut Slide) {
    let own = slide.shapes.iter().filter(|shape| shape.is_narration());
    let own: Vec<_> = own.map(|shape| shape.id).collect();
    slide.shapes.retain(|shape| !own.contains(&shape.id));
    slide.effects.retain(|effect| !own.contains(&effect.shape));
}
