//! Цвета, фигуры и размеры в записи запросов.

use ro_i18n::{Phrase, tr};
use ro_slides::shapes::{
    CAMERAS, Color, Dash, Fill, Geometry, Look, LookChange, Slot, preset_names,
};
use ro_slides::{EMU_PER_POINT, Frame};
use serde_json::{Map, Value, json};

use crate::formatting::parse_color;
use crate::{CommandError, ErrorCode, ShapeEffects};

pub(crate) fn points(value: i64) -> f64 {
    (value as f64 / EMU_PER_POINT as f64 * 100.0).round() / 100.0
}

pub(crate) fn emu(value: f64) -> i64 {
    (value * EMU_PER_POINT as f64).round() as i64
}

pub(crate) fn frame([x, y, width, height]: [f64; 4]) -> Frame {
    Frame::new(emu(x), emu(y), emu(width), emu(height))
}

/// `#RRGGBB` или имя цвета темы: `accent1`, `tx1`, `bg1`.
pub(crate) fn color(text: &str) -> Result<Color, CommandError> {
    match Slot::parse(text) {
        Some(slot) => Ok(Color::theme(slot)),
        None => parse_color(text).map(Color::rgb),
    }
}

/// Цвет заливки или `none`.
pub(crate) fn fill(text: &str) -> Result<Fill, CommandError> {
    match text {
        "none" => Ok(Fill::None),
        text => color(text).map(Fill::Solid),
    }
}

pub(crate) fn dash(text: &str) -> Result<Dash, CommandError> {
    Dash::parse(text).ok_or_else(|| {
        let names: Vec<&str> = Dash::ALL.into_iter().map(Dash::name).collect();
        let names = names.join(", ");
        CommandError::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "нет штриха «{text}». Доступны: {names}",
                "there is no dash \"{text}\". Available: {names}"
            )
        })
    })
}

/// Готовая фигура. Короткие имена понятнее имён стандарта.
pub(crate) fn geometry(name: &str) -> Result<Geometry, CommandError> {
    let known = match name {
        "rectangle" => "rect",
        "round_rectangle" => "roundRect",
        "star" => "star5",
        "arrow" => "straightConnector1",
        other => other,
    };
    match preset_names().contains(&known) {
        true => Ok(Geometry::preset(known)),
        false => Err(CommandError::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "нет фигуры «{name}». Подходят имена DrawingML, например rect, roundRect, ellipse, triangle, rightArrow, star5",
                "there is no shape \"{name}\". Use DrawingML names such as rect, roundRect, ellipse, triangle, rightArrow, star5"
            )
        })),
    }
}

pub(crate) fn width(value: f64) -> Result<i64, CommandError> {
    match (0.0..=1584.0).contains(&value) {
        true => Ok(emu(value)),
        false => Err(CommandError::invalid(&Phrase::new(
            "толщина линии от 0 до 1584 пунктов",
            "line width must be between 0 and 1584 points",
        ))),
    }
}

/// Размер из запроса, его предел в пунктах и правка с ним.
type Size = (Option<f64>, f64, fn(i64) -> LookChange);

/// Правки из запроса. Пустой запрос — ошибка.
pub(crate) fn effects(wanted: &ShapeEffects) -> Result<Vec<LookChange>, CommandError> {
    let mut output = Vec::new();
    let glow = wanted.glow.as_deref().map(|name| match name {
        "none" => Ok(None),
        name => color(name).map(Some),
    });
    output.extend(wanted.shadow.map(LookChange::Shadow));
    output.extend(glow.transpose()?.map(LookChange::Glow));
    output.extend(wanted.reflection.map(LookChange::Reflection));
    let sizes: [Size; 4] = [
        (wanted.glow_size, 150.0, LookChange::GlowSize),
        (wanted.soft_edge, 100.0, LookChange::SoftEdge),
        (wanted.bevel, 100.0, LookChange::Bevel),
        (wanted.depth, 1000.0, LookChange::Depth),
    ];
    for (value, limit, make) in sizes {
        let Some(value) = value else { continue };
        if !(0.0..=limit).contains(&value) {
            return Err(CommandError::invalid(&Phrase::new(
                "размер эффекта в пунктах: до 100 у краёв и скоса, до 150 у свечения, до 1000 у глубины",
                "effect size in points: up to 100 for edges and bevel, 150 for glow, 1000 for depth",
            )));
        }
        output.push(make(emu(value)));
    }
    if let Some(name) = &wanted.camera {
        if !CAMERAS.contains(&name.as_str()) {
            return Err(CommandError::invalid(&Phrase::new(
                "неизвестный вид камеры, список есть в capabilities",
                "unknown camera, see the list in capabilities",
            )));
        }
        output.push(LookChange::Camera(name.clone()));
    }
    if output.is_empty() {
        return Err(CommandError::invalid(&Phrase::new(
            "не указан ни один эффект",
            "no effect is given",
        )));
    }
    Ok(output)
}

/// Эффекты фигуры для чтения. `None` — их нет.
pub(crate) fn effects_value(look: &Look) -> Option<Value> {
    let mut output = Map::new();
    let effects = &look.effects;
    if effects.shadow.is_some() {
        output.insert("shadow".into(), true.into());
    }
    if let Some(glow) = &effects.glow {
        output.insert("glow_size".into(), json!(points(glow.radius)));
    }
    if effects.reflection.is_some() {
        output.insert("reflection".into(), true.into());
    }
    let mut size = |name: &str, value: i64| {
        if value > EMU_PER_POINT / 100 {
            output.insert(name.into(), json!(points(value)));
        }
    };
    size("soft_edge", effects.soft_edge);
    if let Some(solid) = &look.solid {
        size("bevel", solid.top.as_ref().map_or(0, |bevel| bevel.width));
        size("depth", solid.depth);
        output.insert("camera".into(), solid.camera.preset.clone().into());
    }
    (!output.is_empty()).then(|| output.into())
}
