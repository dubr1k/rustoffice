//! Части DrawingML, общие для DOCX, XLSX и PPTX.

pub mod chart;
pub mod children;
mod color;
pub mod diagram;
pub mod effects;
pub mod figure;
mod fill;
pub mod look;
pub mod picture;
pub mod solid;
mod styles;
mod theme;

pub use color::{Theme, parse_hex, tinted};
pub use fill::Palette;
pub use styles::{Styles, color_map};
pub use theme::{THEME_TYPE, theme_xml, usual_theme_xml};
