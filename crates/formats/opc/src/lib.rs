//! Контейнер Open Packaging Conventions для DOCX, XLSX и PPTX.
//!
//! Пакет хранит исходный архив целиком. При записи нетронутые части копируются
//! в сжатом виде, поэтому их содержимое не может измениться.

mod content_types;
mod error;
mod family;
mod package;
mod read;
mod relationships;
mod write;

pub use error::OpcError;
pub use family::Family;
pub use package::{Package, PackageTraits};
pub use relationships::{Relationship, TargetMode, part_for as relationships_part};
pub use write::build as build_archive;

/// Пространства имён OOXML в варианте Transitional.
pub mod ns {
    pub const CONTENT_TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
    pub const PACKAGE_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    pub const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    pub const SHEET: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    pub const SLIDE: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
    pub const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
    pub const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
    pub const MATH: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
}
