//! Редактор документов.
//!
//! Модель — список абзацев в порядке чтения. Абзац в ячейке таблицы знает своё
//! место, поэтому адресация, поиск и правка одинаковы в тексте и в таблицах.

mod band;
mod bookmark;
mod chart;
mod commands;
mod comment;
mod compare;
mod control;
mod document;
mod equation;
mod error;
mod field;
mod float;
mod format;
mod joint;
mod layout;
mod link;
mod list;
mod note;
mod numbering;
mod operation;
mod paragraph;
mod picture;
mod position;
mod protection;
mod review;
mod section;
mod shape;
mod sizing;
mod sources;
mod spacing;
mod statistics;
mod style;
mod table;
mod tabs;

pub use band::{Band, BandPlace, PageNumber, Story, close_band, open_band};
pub use bookmark::{Bookmark, BookmarkEdit};
pub use chart::EmbeddedChart;
pub use commands::{FormatChange, Match};
pub use comment::{Comment, CommentEdit, CommentRange};
pub use compare::{Compared, Comparison, Losses, ReadResource};
pub use control::{
    Binding, CheckBox, Choice, Control, ControlEdit, ControlKind, ControlSort, ControlValue,
    DateField, PlacedControl,
};
pub use document::{CellMargins, Document, Note, NoteKind, PageSetup, Table};
pub use equation::EquationPlace;
pub use error::EditError;
pub use field::{
    Caption, CaptionKind, Code, ContentsKind, Field, FieldEdit, FieldKind, FieldPart, IndexMark,
    MergeRecord, PageCounter, PageNumbers, PlaceKind, ReferencePlace, ReferenceTarget,
    ReferenceView, SourceEdit, Surroundings,
};
pub use float::{Base, EMU, Float, Shift};
pub use format::{
    Alignment, Fill, LineSpacing, Link, PageRule, ParagraphEdges, ParagraphFormat, RevisionKind,
    RevisionMark, TextFormat,
};
pub use layout::LayoutEdit;
pub use list::{ListEdit, ListPreset};
pub use note::{NoteContent, NoteEdit};
pub use numbering::{List, ListLevel, NumberStyle, Numbering};
pub use operation::Operation;
pub use paragraph::{
    Fragment, InlineObject, ListMark, OBJECT, ObjectKind, Paragraph, ParagraphId, Place, Run,
};
pub use picture::{ImageWrap, PictureLook};
pub use position::{Position, Selection};
pub use protection::{Protection, ProtectionMode};
pub use review::{ReviewScope, ReviewView, Revised};
pub use ro_charts as charts;
pub use ro_comments::{CommentError, CommentId, Remark, Signature, Thread, ThreadEdit};
pub use ro_equations::{Equation, EquationError};
pub use ro_figures as figures;
pub use ro_properties as properties;
pub use ro_protection::{Algorithm, Lock, Owner};
pub use ro_shapes::{self as shapes, Theme};
pub use section::{Column, Columns, Section, SectionStart};
pub use shape::EmbeddedShape;
pub use sources::{Authors, Entry, Person, Source, SourceField, SourceKind, SourceStyle, Sources};
pub use spacing::ParagraphSpacing;
pub use statistics::TextStatistics;
pub use style::{Style, StyleChange, StyleEdit, StyleKind, StyleLook, resolve_styles};
pub use table::{
    Axis, BorderSide, BorderStyle, CellAlign, CellArea, CellLook, CellPlace, CellsContent, Edge,
    Edges, LineContent, StyleParts, TableBorders, TableContent, TableEdges, TableLine, TablePart,
    TableStyle,
};

pub use tabs::{TabKind, TabLeader, TabStop};

pub type WriterSession = ro_session::Session<Document>;
pub type WriterTransaction = ro_session::Transaction<Document>;
