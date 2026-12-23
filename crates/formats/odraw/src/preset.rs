//! Готовые фигуры: номер двоичного формата, имя в стандарте и пересчёт
//! величин, которыми меняют форму.

use std::collections::HashMap;
use std::sync::OnceLock;

use ro_shapes::Geometry;

use crate::path::custom;
use crate::{Shape, id};

/// Сторона координат двоичных фигур.
pub(crate) const SIDE: f64 = 21_600.0;

fn names() -> &'static HashMap<u16, &'static str> {
    static KNOWN: OnceLock<HashMap<u16, &'static str>> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let lines = include_str!("presets.tsv").lines();
        lines
            .filter_map(|line| {
                let (kind, name) = line.split_once('\t')?;
                Some((kind.parse().ok()?, name))
            })
            .collect()
    })
}

/// Имя готовой фигуры по номеру.
pub fn preset_of(kind: u16) -> Option<&'static str> {
    names().get(&kind).copied()
}

/// Стороны фигуры относительно меньшей из них.
struct Ratio {
    width: f64,
    height: f64,
}

/// Величины фигуры в записи стандарта. Пусто — обычная форма.
fn adjust(shape: &Shape, ratio: &Ratio) -> Vec<f64> {
    let own = |at: u16| shape.properties.signed(id::ADJUST + at).map(f64::from);
    let first = |usual: f64| own(0).unwrap_or(usual) / SIDE;
    let second = |usual: f64| own(1).unwrap_or(usual) / SIDE;
    if (0..8).all(|at| own(at).is_none()) {
        return Vec::new();
    }
    let (wide, tall) = (ratio.width, ratio.height);
    match shape.kind {
        // Выноски хранят точки в обратном порядке.
        41..=52 | 178..=181 => {
            let count = match shape.kind {
                42 | 45 | 48 | 51 => 6,
                43 | 46 | 49 | 52 => 8,
                _ => 4,
            };
            let all: Option<Vec<f64>> = (0..count).rev().map(own).collect();
            let all = all.unwrap_or_default();
            all.into_iter().map(|value| value / SIDE).collect()
        }
        2 | 5 | 10 | 11 | 16 | 21 | 23 | 34 | 38 | 57 | 84 | 97 | 98 | 183 | 184 | 185 | 186 => {
            vec![first(0.0)]
        }
        7..=9 => vec![first(5400.0) * wide],
        22 | 85 | 86 => vec![first(5400.0) * tall],
        87 | 88 => vec![first(1800.0) * tall, second(10_800.0)],
        15 | 55 => vec![(1.0 - first(16_200.0)) * wide],
        13 => vec![1.0 - 2.0 * second(5400.0), (1.0 - first(16_200.0)) * wide],
        66 => vec![1.0 - 2.0 * second(5400.0), first(5400.0) * wide],
        67 => vec![1.0 - 2.0 * second(5400.0), (1.0 - first(16_200.0)) * tall],
        68 => vec![1.0 - 2.0 * second(5400.0), first(5400.0) * tall],
        69 => vec![1.0 - 2.0 * second(5400.0), first(4320.0) * wide],
        70 => vec![1.0 - 2.0 * first(5400.0), second(4320.0) * tall],
        61..=63 | 106 => vec![first(1400.0) - 0.5, second(25_920.0) - 0.5],
        64 | 188 => vec![first(2809.0), second(10_800.0) - 0.5],
        65 => vec![1.0 - first(18_900.0)],
        96 => vec![first(17_520.0) - 16_515.0 / SIDE],
        58..=60 | 92 | 187 => vec![0.5 - first(2700.0)],
        _ => Vec::new(),
    }
}

/// Форма фигуры и нужно ли перевернуть её сверху вниз. `size` — ширина и
/// высота в любых единицах.
pub fn geometry(shape: &Shape, size: (f64, f64)) -> (Geometry, bool) {
    if (shape.kind == 0 || shape.kind == 100)
        && let Some(own) = custom(&shape.properties)
    {
        return (own, false);
    }
    let Some(name) = preset_of(shape.kind) else {
        return (Geometry::default(), false);
    };
    let least = size.0.min(size.1).max(1.0);
    let ratio = Ratio {
        width: size.0 / least,
        height: size.1 / least,
    };
    let known = Geometry::preset(name).adjustments();
    let own = adjust(shape, &ratio);
    let changed = known.iter().zip(own).filter_map(|((name, usual), value)| {
        let value = (value * 100_000.0).round() as i64;
        // Обе записи округляют обычное значение по-своему.
        ((value - usual).abs() > 5).then(|| (name.clone(), value))
    });
    let geometry = Geometry::Preset {
        name: name.to_owned(),
        adjust: changed.collect(),
    };
    // В двоичном формате трапеция стоит широкой стороной вверх.
    (geometry, shape.kind == 8)
}
