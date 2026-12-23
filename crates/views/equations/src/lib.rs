//! Формула на странице: дроби, индексы, корни, матрицы.
//!
//! Вёрстка состоит из блоков. У каждого есть ширина и размах вверх и вниз от
//! базовой линии, поэтому части складываются без знания друг о друге.

mod block;
mod build;
mod inline;
mod sign;
mod text;

pub use block::Drawing;
pub use build::draw;
pub use inline::{fit, origin, room};
