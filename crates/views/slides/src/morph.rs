//! Превращение: какие фигуры двух слайдов считать одной и той же.

use std::collections::HashMap;

use egui::{Vec2, vec2};
use ro_slides::{EMU_PER_POINT, Shape, ShapeId, Slide};

use crate::pose::Pose;

/// Пары фигур: номер на новом слайде и фигура прежнего. Имя с `!!` в начале
/// PowerPoint тоже считает явной просьбой соединить фигуры.
pub(crate) fn pairs<'a>(old: &'a Slide, new: &Slide) -> HashMap<ShapeId, &'a Shape> {
    let mut free: Vec<&Shape> = old.shapes.iter().collect();
    let mut output = HashMap::new();
    let likeness: [fn(&Shape, &Shape) -> bool; 3] = [
        |a, b| a.name.starts_with("!!") && a.name == b.name,
        |a, b| a.id == b.id && a.kind == b.kind && a.name == b.name,
        |a, b| {
            let is_same = a.name == b.name && a.kind == b.kind;
            is_same && a.holder == b.holder && a.resource == b.resource
        },
    ];
    for is_alike in likeness {
        for shape in &new.shapes {
            if output.contains_key(&shape.id) {
                continue;
            }
            if let Some(at) = free.iter().position(|known| is_alike(known, shape)) {
                output.insert(shape.id, free.remove(at));
            }
        }
    }
    output
}

/// Поза новой фигуры на доле `share` пути от места прежней.
pub(crate) fn between(from: &Shape, to: &Shape, share: f32, page: Vec2) -> Pose {
    let smooth = share * share * (3.0 - 2.0 * share);
    let left = 1.0 - smooth;
    let points = |emu: i64| (emu as f64 / EMU_PER_POINT as f64) as f32;
    let middle = |shape: &Shape| {
        let frame = &shape.frame;
        vec2(
            points(frame.x) + points(frame.width) / 2.0,
            points(frame.y) + points(frame.height) / 2.0,
        )
    };
    let ratio = |a: i64, b: i64| match b > 0 {
        true => a as f32 / b as f32,
        false => 1.0,
    };
    let size = vec2(
        ratio(from.frame.width, to.frame.width),
        ratio(from.frame.height, to.frame.height),
    );
    // Поворот идёт по короткому пути.
    let turn = (from.frame.rotation - to.frame.rotation) as f32 / 60_000.0;
    let turn = (turn + 180.0).rem_euclid(360.0) - 180.0;
    let mut pose = Pose {
        shift: (middle(from) - middle(to)) / page * left,
        scale: Vec2::splat(1.0) + (size - Vec2::splat(1.0)) * left,
        turn: turn * left,
        ..Pose::default()
    };
    // Цвет заливки переходит вместе с местом.
    let colors = (from.look.fill.color(), to.look.fill.color());
    if let (Some(before), Some(after)) = colors
        && before != after
    {
        pose.fill = Some((before.clone(), f64::from(left)));
    }
    pose
}
