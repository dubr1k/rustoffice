//! Вставка фигуры, надписи или схемы на лист и в документ. У слайда свои действия.

use ro_sheets::figures::{Art, Diagram, DiagramKind, Figure, FigureChange};
use ro_sheets::shapes::Geometry;

#[derive(Debug, Clone, PartialEq)]
pub enum FigureAction {
    /// Готовая фигура по имени DrawingML.
    Shape(&'static str),
    Arrow,
    TextBox,
    /// Схема SmartArt.
    Diagram(DiagramKind),
    /// Правка выбранной фигуры документа. На листе фигуру называет её номер.
    Change(Box<FigureChange>),
}

impl FigureAction {
    /// Новый объект. `size` — кегль в сотых долях пункта.
    pub(super) fn art(&self, size: u32) -> Option<Art> {
        let figure = match self {
            Self::Shape(name) => Figure::new(Geometry::preset(name), size),
            Self::Arrow => Figure::arrow(size),
            Self::TextBox => Figure::text_box(size),
            Self::Diagram(kind) => return Some(Diagram::new(*kind).into()),
            Self::Change(_) => return None,
        };
        Some(figure.into())
    }
}
