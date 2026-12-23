//! Вид фигур слайда в любой миг показа.
//!
//! Пакет получает эффекты из модели презентации и время, а возвращает числа:
//! сдвиг, размер, поворот, непрозрачность и видимые части. Окна, файлов и
//! часов он не знает, поэтому показ проверяется тестами без экрана.

mod formula;
mod mask;
mod player;
mod schedule;
mod sheet;
mod space;
mod state;
mod transition;

pub use mask::{Area, mask};
pub use player::{Act, Cue, Look, Moved, Passage, Piece, Player, settled};
pub use schedule::{Schedule, Step};
pub use sheet::Sheet;
pub use state::{Place, State, Tint};
pub use transition::{Frame, Layer, frame};
