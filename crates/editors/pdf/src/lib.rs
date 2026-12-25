//! Редактор PDF. Координаты — пункты от левого верхнего угла видимой страницы
//! с учётом её поворота. Перевод в систему координат файла делает адаптер.

mod bookmark;
mod commands;
mod content;
mod field;
mod geometry;
mod joint;
mod link;
mod mark;
mod model;
mod operation;
mod page;
mod paragraph;
mod picture;
mod signature;

pub use bookmark::{Bookmark, BookmarkId, BookmarkStep};
pub use commands::{
    Caption, Dimension, Echo, LineChange, LinkAddress, LinkEdit, MarkStyle, Numbering, PageLabel,
    Reach,
};
pub use content::{ImageEdit, LineEdit, Part};
pub use field::{Field, FieldId, FieldKind, FieldOption, Widget};
pub use geometry::{PageView, Point, Rect};
pub use link::{Destination, Link, LinkTarget};
pub use mark::{Body, Frame, Ink, Lines, Strip, TextBox, TextLine, curve};
pub use model::{
    Annotation, AnnotationId, AnnotationKind, Document, DrawingScale, OcrLayer, OcrWord, Page,
    Selection, TextFragment,
};
pub use operation::{EditError, Operation};
pub use page::{Import, PagePlace, PageSource};
pub use paragraph::{Paragraph, ParagraphFont};
pub use picture::Picture;
pub use ro_properties as properties;
pub use signature::{Coverage, Integrity, Signature};

pub type PdfSession = ro_session::Session<Document>;
pub type PdfTransaction = ro_session::Transaction<Document>;
