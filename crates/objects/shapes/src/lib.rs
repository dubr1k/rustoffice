//! Вид фигур DrawingML без привязки к файлу и экрану.
//!
//! Цвет хранит ссылку на тему, поэтому смена темы меняет всё, что на неё
//! опирается. Геометрия — готовая фигура стандарта или контур из файла — задана
//! формулами и вычисляется под нужный размер.

mod change;
mod color;
mod correction;
mod crop;
mod effects;
mod geometry;
mod look;
mod picture;
mod solid;

pub use change::LookChange;
pub use color::{Base, Change, Color, ColorChange, Rgba, Slot, Theme};
pub use correction::Correction;
pub use crop::{CropFrame, CropRule};
pub use effects::{Effects, Glow, Reflection, Shadow};
pub use geometry::{
    Definition, Figure, Geometry, Guide, Handle, HandleAxis, Outline, PathDefinition, Segment,
    Shade, Step, preset_names,
};
pub use look::{
    Arrow, ArrowKind, Backdrop, Crop, Dash, Fill, Gradient, GradientKind, Line, Look, Stop, Tone,
};
pub use picture::{PictureFit, corner_scale, picture_extension, raster_resource};
pub use solid::{Bevel, CAMERAS, Camera, Light, Solid, View};
