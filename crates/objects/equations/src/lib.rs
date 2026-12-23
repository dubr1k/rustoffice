//! Уравнения в документах.
//!
//! Уравнение хранится деревом и записывается строкой по правилам LaTeX:
//! `\frac{a_1}{b+c}`. Поддержана часть языка, которую можно без потерь
//! перевести в дерево и обратно. Команды из текста не выполняются.

mod error;
mod model;
mod parse;
mod print;
mod symbols;

pub use error::EquationError;
pub use model::{Equation, Node, Placement, Row, Style};
pub use symbols::{is_limit_name, is_operator, usual_placement};
