//! Вёрстка диаграммы. Пакет получает размеры подписей и возвращает фигуры с
//! местами. Шрифтов и окна он не знает.

mod flow;
mod order;
mod pie;
mod scene;
mod sequence;
mod spread;

use ro_diagrams::Diagram;

pub use scene::{Anchor, Item, Outline, Paint, Point, Rect, Scene};

/// Размер подписи: ширина и высота при обычном кегле.
pub type Measure<'a> = &'a mut dyn FnMut(&str) -> (f32, f32);

/// `None` — схема слишком запутана, чтобы разложить её без задержки.
pub fn layout(diagram: &Diagram, measure: Measure<'_>) -> Option<Scene> {
    Some(match diagram {
        Diagram::Flow(flow) => flow::layout(flow, measure)?,
        Diagram::Sequence(sequence) => sequence::layout(sequence, measure),
        Diagram::Pie(pie) => pie::layout(pie, measure),
    })
}
