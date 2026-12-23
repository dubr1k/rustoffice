//! Геометрия слайда в пунктах.

mod guides;
mod scene;

pub use guides::{Guide, Snap, snap};
pub use scene::{Placed, Rect, handle_at, place, resize};
