//! Геометрия слайда в пунктах.

mod guides;
mod scene;

pub use guides::{Alignments, Guide, Snap, snap};
pub use scene::{Placed, Rect, handle_at, place, resize};
