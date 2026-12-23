//! Номер готовой фигуры и её величины в двоичной записи.

use std::collections::HashMap;
use std::sync::OnceLock;

use ro_shapes::Geometry;

use super::Table;
use crate::id;
use crate::preset::{SIDE, preset_of};

/// Последний номер готовой фигуры.
const LAST: u16 = 202;

fn numbers() -> &'static HashMap<&'static str, u16> {
    static KNOWN: OnceLock<HashMap<&'static str, u16>> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let mut output = HashMap::new();
        for kind in 1..=LAST {
            if let Some(name) = preset_of(kind) {
                output.entry(name).or_insert(kind);
            }
        }
        output
    })
}

/// Номер готовой фигуры. `None` — такой нет или её величины записаны иначе:
/// тогда фигуру повторит собственный контур.
pub(super) fn kind(geometry: &Geometry, size: (f64, f64), table: &mut Table) -> Option<u16> {
    let Geometry::Preset { name, adjust } = geometry else {
        return None;
    };
    let kind = *numbers().get(name.as_str())?;
    if adjust.is_empty() {
        return Some(kind);
    }
    let all = geometry.adjustments();
    let share = |at: usize| all.get(at).map(|(_, value)| *value as f64 / 100_000.0);
    let least = size.0.min(size.1).max(1.0);
    let (wide, tall) = (size.0 / least, size.1 / least);
    // Действия обратны тем, что стоят в чтении.
    let own: Vec<f64> = match kind {
        2 | 5 | 10 | 11 | 16 | 21 | 23 | 34 | 38 | 57 | 84 | 97 | 98 | 183..=186 => {
            vec![share(0)?]
        }
        7..=9 => vec![share(0)? / wide],
        22 | 85 | 86 => vec![share(0)? / tall],
        87 | 88 => vec![share(0)? / tall, share(1)?],
        15 | 55 => vec![1.0 - share(0)? / wide],
        13 => vec![1.0 - share(1)? / wide, (1.0 - share(0)?) / 2.0],
        66 | 69 => vec![share(1)? / wide, (1.0 - share(0)?) / 2.0],
        67 => vec![1.0 - share(1)? / tall, (1.0 - share(0)?) / 2.0],
        68 => vec![share(1)? / tall, (1.0 - share(0)?) / 2.0],
        61..=63 | 106 => vec![share(0)? + 0.5, share(1)? + 0.5],
        65 => vec![1.0 - share(0)?],
        58..=60 | 92 | 187 => vec![0.5 - share(0)?],
        _ => return None,
    };
    for (value, at) in own.into_iter().zip(id::ADJUST..) {
        table.signed(at, (value * SIDE).round() as i64);
    }
    Some(kind)
}
