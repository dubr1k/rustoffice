//! Вид LaTeX: исходник и собранные страницы. Строки, каретку и отмену ведёт
//! общий редактор исходника, язык даёт раскраску и отступы. Страницы рисует вид
//! Writer, править их нельзя.

mod map;
mod view;

pub use map::{PageMap, PagePlace};
pub use view::{LatexShown, LatexView, Mode, Paper};
