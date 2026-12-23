//! Диаграммы, записанные текстом. Разбор возвращает диаграмму целиком или
//! ничего: частично понятая схема ввела бы читателя в заблуждение.

mod model;
mod parse;

pub use model::{
    Block, Diagram, Direction, End, Flow, Group, Link, Message, Node, NodeShape, Note, NoteSide,
    Pie, Sequence, Step, Stroke,
};
pub use parse::parse;
