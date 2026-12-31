//! Вид листа: сетка с закреплёнными областями, строка формул и правка ячеек.
//!
//! В листе больше миллиона строк, поэтому прокрутка считается в числах
//! двойной точности, а рисуются только видимые ячейки.

mod bars;
mod border;
mod choice;
mod comment;
mod edit;
mod formula;
mod grid;
mod highlight;
mod icons;
mod keys;
mod lane;
mod link;
mod multi;
mod objects;
mod pages;
mod picture;
mod pointer;
mod slicer;
mod tab_menu;
mod tabs;
mod text;
mod view;
mod wrap;
mod writing;

pub use border::line as border_line;
pub use icons::paint_icon;
pub use pages::{SheetNames, SheetPages};
pub use view::{SheetsShown, SheetsView};

pub use formula::library::function_library;
