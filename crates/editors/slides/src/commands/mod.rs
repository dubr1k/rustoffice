//! Составляют транзакции. Презентация при этом не меняется.

mod animation;
mod charts;
mod clip;
mod comments;
mod follow;
mod group;
mod imported;
mod merges;
mod pages;
mod picture;
mod recordings;
mod sections;
mod shapes;
mod shows;
mod slides;
mod tables;
mod text;

pub use clip::Clip;
pub use pages::HolderKind;
pub use shapes::{Edge, Order};
