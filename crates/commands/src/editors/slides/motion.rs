//! Анимация и переходы слайдов.

use ro_i18n::{Language, Phrase, tr};
use ro_slides::{
    EMU_PER_POINT, Effect, EffectClass, FOREVER, Gap, Lettering, Part, Presentation, Preset, Route,
    Selection, ShapeId, Slide, SlideId, Start, TextUnit, Transition, TransitionKind, presets,
    variant_code,
};
use serde_json::{Value, json};

use super::super::message;
use super::address::{Spot, shape, slide, spot};
use super::objects::Deck;
use crate::edit::{EffectStart, TextStep};
use crate::{Change, CommandError, Edit, ErrorCode};

/// Наибольшее время в секундах. Больше PowerPoint не принимает.
const LONGEST: f64 = 3600.0;

pub(super) fn apply(
    scratch: &mut Deck,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    match edit {
        Edit::AddEffect { .. } => add(scratch, edit, language),
        Edit::ClearEffects { at } => clear(scratch, at, language),
        _ => transition(scratch, edit, language),
    }
}

fn milliseconds(seconds: f64) -> Result<u32, CommandError> {
    match (0.0..=LONGEST).contains(&seconds) {
        true => Ok((seconds * 1000.0).round() as u32),
        false => Err(CommandError::invalid(&Phrase::new(
            "время задаётся в секундах от 0 до 3600",
            "time is given in seconds from 0 to 3600",
        ))),
    }
}

/// Сообщает, какие имена допустимы.
fn unknown(what: Phrase, wanted: &str, known: &[String]) -> CommandError {
    let known = known.join(", ");
    CommandError::with(ErrorCode::InvalidRequest, |language| {
        let what = what.get(language);
        tr!(
            language,
            "{what}: «{wanted}» нет. Доступны: {known}",
            "{what}: \"{wanted}\" is unknown. Available: {known}"
        )
    })
}

fn add(scratch: &mut Deck, edit: &Edit, language: Language) -> Result<Vec<Change>, CommandError> {
    let Edit::AddEffect {
        at,
        effect,
        option,
        start,
        duration,
        delay,
        by_paragraph,
        by_text,
        interval,
        trigger,
        path,
        smooth,
    } = edit
    else {
        return Ok(Vec::new());
    };
    let (slide, shape) = shape(scratch.model(), at)?;
    let trigger = trigger.as_deref();
    let trigger = trigger.map(|trigger| starter(scratch.model(), slide, trigger));
    let trigger = trigger.transpose()?;
    let preset = Preset::by_code(effect).ok_or_else(|| {
        let known: Vec<String> = presets().iter().map(|own| own.code.to_owned()).collect();
        unknown(Phrase::new("эффект", "effect"), effect, &known)
    })?;
    let variant = match option {
        None => None,
        Some(option) => Some(preset.variant(option).ok_or_else(|| {
            let known = preset.variants.iter().map(|(_, name)| variant_code(*name));
            let known: Vec<String> = known.collect();
            unknown(Phrase::new("вариант", "option"), option, &known)
        })?),
    };
    let route = route(scratch.model(), preset, path, *smooth)?;
    let letters = lettering(*by_text, *interval)?;
    let duration = duration.map(milliseconds).transpose()?;
    let delay = delay.map(milliseconds).transpose()?;
    let model = scratch.model();
    let first = model.slide(slide).map_or(0, |slide| slide.effects.len());
    let added = model.add_effect(slide, &[shape], preset, variant, *by_paragraph);
    let added = added.map_err(|error| message(&error))?;
    scratch.commit(added)?;
    let count = scratch
        .model()
        .slide(slide)
        .map_or(0, |slide| slide.effects.len());
    for index in first..count {
        let tuned = scratch.model().change_effect(slide, index, |effect| {
            // Абзацы идут по одному, поэтому запуск относится к первому.
            if let Some(start) = start.filter(|_| index == first) {
                effect.start = match start {
                    EffectStart::Click => Start::Click,
                    EffectStart::With => Start::With,
                    EffectStart::After => Start::After,
                };
            }
            if let Some(duration) = duration {
                effect.set_duration(duration);
            }
            if let Some(delay) = delay {
                effect.delay = delay;
            }
            if let Some(route) = &route {
                effect.set_route(route);
            }
            effect.letters = letters;
        });
        scratch.commit(tuned.map_err(|error| message(&error))?)?;
        if trigger.is_some() {
            let started = scratch.model().set_trigger(slide, index, trigger);
            scratch.commit(started.map_err(|error| message(&error))?)?;
        }
    }
    Ok(vec![Change {
        at: at.clone(),
        after: preset.name.get(language).to_owned(),
        ..Change::default()
    }])
}

/// Фигура, щелчок по которой запускает эффект. Она лежит на том же слайде.
fn starter(deck: &Presentation, own: SlideId, at: &str) -> Result<ShapeId, CommandError> {
    let (slide, shape) = shape(deck, at)?;
    match slide == own {
        true => Ok(shape),
        false => Err(CommandError::invalid(&Phrase::new(
            "эффект запускает только фигура того же слайда",
            "only a shape on the same slide can start the effect",
        ))),
    }
}

/// Свой путь. Готовым эффектам точки не нужны.
fn route(
    deck: &Presentation,
    preset: &Preset,
    path: &[[f64; 2]],
    is_smooth: bool,
) -> Result<Option<Route>, CommandError> {
    if preset.is_custom() == path.is_empty() {
        return Err(CommandError::invalid(&Phrase::new(
            "path задаётся вместе с эффектом custom_path и только с ним",
            "path goes with the custom_path effect and only with it",
        )));
    }
    if path.is_empty() {
        return Ok(None);
    }
    let share = |value: f64, whole: i64| value * EMU_PER_POINT as f64 / whole.max(1) as f64;
    let points = path.iter();
    let points = points.map(|[x, y]| (share(*x, deck.width), share(*y, deck.height)));
    let points: Vec<_> = points.collect();
    let route = Route::through(&points, is_smooth);
    route.map(Some).ok_or_else(|| {
        CommandError::invalid(&Phrase::new(
            "путь не уходит от середины фигуры",
            "the path never leaves the middle of the shape",
        ))
    })
}

fn lettering(
    by_text: Option<TextStep>,
    interval: Option<f64>,
) -> Result<Option<Lettering>, CommandError> {
    let interval = interval.map(milliseconds).transpose()?;
    let Some(step) = by_text else {
        return match interval {
            None => Ok(None),
            Some(_) => Err(CommandError::invalid(&Phrase::new(
                "interval задаётся вместе с by_text",
                "interval goes with by_text",
            ))),
        };
    };
    let own = Lettering::new(match step {
        TextStep::Word => TextUnit::Word,
        TextStep::Letter => TextUnit::Letter,
    });
    Ok(Some(Lettering {
        gap: interval.map_or(own.gap, Gap::Time),
        ..own
    }))
}

fn clear(scratch: &mut Deck, at: &str, language: Language) -> Result<Vec<Change>, CommandError> {
    let (slide, only) = match spot(scratch.model(), at)? {
        Spot::Slide(slide) => (slide, None),
        _ => {
            let (slide, shape) = shape(scratch.model(), at)?;
            (slide, Some(shape))
        }
    };
    let mut removed = 0;
    loop {
        let known = scratch.model().slide(slide);
        let known = known.map_err(|error| message(&error))?;
        let mut effects = known.effects.iter();
        let next = effects.position(|effect| only.is_none_or(|shape| effect.shape == shape));
        let Some(index) = next else { break };
        let edit = scratch.model().remove_effect(slide, index);
        scratch.commit(edit.map_err(|error| message(&error))?)?;
        removed += 1;
    }
    Ok(vec![Change {
        at: at.to_owned(),
        before: tr!(language, "эффектов: {removed}", "effects: {removed}"),
        after: tr!(language, "эффектов: 0", "effects: 0"),
        ..Change::default()
    }])
}

fn transition(
    scratch: &mut Deck,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let Edit::SetTransition {
        at,
        transition,
        option,
        duration,
        after,
        on_click,
    } = edit
    else {
        return Ok(Vec::new());
    };
    let slide = slide(scratch.model(), at)?;
    let kind = match transition.as_str() {
        "none" => None,
        code => {
            let mut known = TransitionKind::ALL.into_iter();
            let known = known.find(|kind| kind.title().0 == code).ok_or_else(|| {
                let all = TransitionKind::ALL.iter();
                let all: Vec<String> = all.map(|kind| kind.title().0.to_owned()).collect();
                unknown(Phrase::new("переход", "transition"), code, &all)
            })?;
            let own = TransitionKind::parse(code, option.as_deref()).ok_or_else(|| {
                let options = known.options().into_iter().map(|(code, ..)| code);
                let options: Vec<String> = options.collect();
                let wanted = option.as_deref().unwrap_or_default();
                unknown(Phrase::new("вариант", "option"), wanted, &options)
            })?;
            Some(own)
        }
    };
    let usual = Transition::default();
    let own = Transition {
        kind,
        duration: match duration {
            Some(duration) => milliseconds(*duration)?.max(10),
            // Без эффекта длительность в файл не пишется.
            None if kind.is_none() => 500,
            None => usual.duration,
        },
        on_click: on_click.unwrap_or(true),
        after: after.map(milliseconds).transpose()?,
        ..usual
    };
    let is_empty = own.kind.is_none() && own.after.is_none() && own.on_click;
    let own = (!is_empty).then_some(own);
    let name = |deck: &Presentation| {
        let known = deck.slide(slide).ok();
        let kind = known.and_then(|slide| slide.transition.as_ref()?.kind);
        let none = language.pick("нет", "none");
        kind.map_or(none, |kind| kind.title().1.get(language))
            .to_owned()
    };
    let before = name(scratch.model());
    let edit = scratch.model().set_transition(slide, own, false);
    let edit = edit.map_err(|error| message(&error))?;
    scratch.commit(edit.select(Selection::slide(slide)))?;
    Ok(vec![Change {
        at: at.clone(),
        before,
        after: name(scratch.model()),
        ..Change::default()
    }])
}

/// Переход слайда для ответа `read`.
pub(super) fn transition_value(slide: &Slide) -> Option<Value> {
    let own = slide.transition.as_ref()?;
    let mut value = json!({"on_click": own.on_click});
    if let Some(kind) = own.kind {
        value["transition"] = json!(kind.title().0);
        value["duration"] = json!(f64::from(own.duration) / 1000.0);
        if let Some((option, ..)) = kind.option() {
            value["option"] = json!(option);
        }
    }
    if let Some(after) = own.after {
        value["after"] = json!(f64::from(after) / 1000.0);
        if !own.steps.is_empty() {
            let steps = own.steps.iter().map(|at| f64::from(*at) / 1000.0);
            value["steps"] = json!(steps.collect::<Vec<f64>>());
        }
    }
    Some(value)
}

/// Эффекты слайда по порядку для ответа `read`.
pub(super) fn effects_value(deck: &Presentation, slide: &Slide) -> Option<Value> {
    let known = slide.effects.iter().filter(|effect| slide.plays(effect));
    let known: Vec<Value> = known
        .map(|effect| effect_value(deck, slide, effect))
        .collect();
    (!known.is_empty()).then(|| json!(known))
}

fn effect_value(deck: &Presentation, slide: &Slide, effect: &Effect) -> Value {
    let class = match effect.class {
        EffectClass::Entrance => "entrance",
        EffectClass::Emphasis => "emphasis",
        EffectClass::Exit => "exit",
        EffectClass::Path => "motion",
        EffectClass::Media => "media",
    };
    let preset = effect.preset();
    let start = match effect.start {
        Start::Click => "click",
        Start::With => "with",
        Start::After => "after",
    };
    let mut value = json!({
        "at": format!("{}/{}", slide.id, effect.shape),
        "class": class,
        "start": start,
    });
    if let Some(preset) = preset {
        value["effect"] = json!(preset.code);
        let mut variants = preset.variants.iter();
        if let Some((_, name)) = variants.find(|(own, _)| *own == effect.variant) {
            value["option"] = json!(variant_code(*name));
        }
    }
    let duration = effect.duration();
    if duration > 0 && duration != FOREVER {
        value["duration"] = json!(f64::from(duration) / 1000.0);
    }
    if effect.delay > 0 {
        value["delay"] = json!(f64::from(effect.delay) / 1000.0);
    }
    if let Part::Paragraphs(from, to) = effect.part {
        value["paragraphs"] = json!([from + 1, to + 1]);
    }
    if let Some(letters) = effect.letters {
        value["by_text"] = json!(match letters.unit {
            TextUnit::Word => "word",
            TextUnit::Letter => "letter",
        });
        let wait = letters.wait(duration).round();
        value["interval"] = json!(wait / 1000.0);
    }
    if let Some(route) = effect.route() {
        // Узлы в пунктах от середины фигуры, как в запросе. Начало известно.
        let points = |share: f64, whole: i64| {
            let points = share * whole as f64 / EMU_PER_POINT as f64;
            (points * 10.0).round() / 10.0
        };
        let knots = route.knots().into_iter().skip(1);
        let knots = knots.map(|(x, y)| [points(x, deck.width), points(y, deck.height)]);
        value["path"] = json!(knots.collect::<Vec<_>>());
    }
    if let Some(trigger) = effect.trigger {
        value["trigger"] = json!(format!("{}/{trigger}", slide.id));
    }
    value
}
